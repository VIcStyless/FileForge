//! Conversion operations. Each op reads local files and writes local files —
//! nothing ever leaves the machine.

pub mod archive;
pub mod data;
pub mod image_ops;
pub mod media;
pub mod pdf;

use crate::jobs::{FileError, OutputInfo, Status};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Deserialize)]
pub struct Request {
    pub op: String,
    #[serde(default)]
    pub inputs: Vec<PathBuf>,
    /// Folder for outputs. Defaults to each input's own folder.
    #[serde(default)]
    pub output_dir: Option<PathBuf>,
    /// Output file for ops that produce a single file from many inputs.
    #[serde(default)]
    pub output: Option<PathBuf>,
    #[serde(default)]
    pub options: serde_json::Value,
}

/// Every operation the engine knows, with a short description (exposed to the UI).
pub const OPS: &[(&str, &str)] = &[
    ("image.convert", "Convertir/redimensionar imágenes (PNG, JPEG, WebP, AVIF, BMP, GIF, TIFF, ICO, TGA, QOI)"),
    ("media.convert", "Audio y vídeo con FFmpeg (MP3, AAC, Opus, FLAC, WAV, MP4, WebM, GIF, extraer audio)"),
    ("pdf.merge", "Unir varios PDF en uno"),
    ("pdf.split", "Separar un PDF en páginas"),
    ("pdf.from_images", "Crear un PDF a partir de imágenes"),
    ("archive.zip", "Comprimir archivos y carpetas en ZIP"),
    ("archive.tar_gz", "Comprimir archivos y carpetas en TAR.GZ"),
    ("archive.extract", "Extraer ZIP, TAR, TAR.GZ y GZ"),
    ("data.convert", "CSV ↔ JSON, Markdown → HTML"),
];

impl Request {
    pub fn validate(&self) -> Result<(), String> {
        if !OPS.iter().any(|(n, _)| *n == self.op) {
            return Err(format!("Operación desconocida: {}", self.op));
        }
        if self.inputs.is_empty() {
            return Err("No hay archivos de entrada".into());
        }
        for i in &self.inputs {
            if !i.exists() {
                return Err(format!("No existe: {}", i.display()));
            }
        }
        if let Some(d) = &self.output_dir {
            std::fs::create_dir_all(d).map_err(|e| format!("No se puede crear {}: {e}", d.display()))?;
        }
        Ok(())
    }

    pub fn opt_str(&self, key: &str) -> Option<String> {
        self.options.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    pub fn opt_u64(&self, key: &str) -> Option<u64> {
        self.options.get(key).and_then(|v| v.as_u64())
    }

    pub fn opt_bool(&self, key: &str) -> bool {
        self.options.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// Where an output derived from `input` should go, with a new extension.
    pub fn out_path_for(&self, input: &Path, ext: &str) -> PathBuf {
        let dir = self
            .output_dir
            .clone()
            .unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
        unique_path(&dir.join(format!("{stem}.{ext}")))
    }

    /// Output for "many inputs → one file" ops.
    pub fn single_output(&self, default_name: &str) -> PathBuf {
        if let Some(o) = &self.output {
            return unique_path(o);
        }
        let dir = self
            .output_dir
            .clone()
            .or_else(|| self.inputs[0].parent().map(Path::to_path_buf))
            .unwrap_or_default();
        unique_path(&dir.join(default_name))
    }
}

/// `name.ext` → `name (1).ext` … until a free name is found. Never overwrite user files.
pub fn unique_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let dir = p.parent().unwrap_or(Path::new(""));
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    let ext = p.extension().and_then(|s| s.to_str());
    for n in 1.. {
        let name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let c = dir.join(name);
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

/// A file being written. Data goes to a hidden temp file next to the target and
/// is only renamed into place by [`TempOutput::commit`]; on error, cancel or
/// panic the temp file is deleted in `Drop`.
pub struct TempOutput {
    pub target: PathBuf,
    pub tmp: PathBuf,
    committed: bool,
}

impl TempOutput {
    pub fn new(target: PathBuf) -> Self {
        let name = target.file_name().and_then(|s| s.to_str()).unwrap_or("out");
        let tmp = target.with_file_name(format!(".{name}.fileforge-tmp"));
        TempOutput { target, tmp, committed: false }
    }

    pub fn commit(mut self) -> Result<PathBuf, String> {
        let meta = std::fs::metadata(&self.tmp).map_err(|e| format!("Salida no creada: {e}"))?;
        if meta.len() == 0 {
            return Err("La salida está vacía".into());
        }
        // Re-check: another job may have taken the name meanwhile.
        let target = unique_path(&self.target);
        std::fs::rename(&self.tmp, &target).map_err(|e| format!("No se pudo guardar: {e}"))?;
        self.committed = true;
        Ok(target)
    }
}

impl Drop for TempOutput {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

pub fn sha256_file(p: &Path) -> Result<String, String> {
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Shared state passed to every op: progress reporting and cancellation.
pub struct Ctx {
    status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
}

impl Ctx {
    pub fn new(status: Arc<Mutex<Status>>, cancel: Arc<AtomicBool>) -> Self {
        Ctx { status, cancel }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.cancelled() {
            Err("cancelado".into())
        } else {
            Ok(())
        }
    }

    pub fn progress(&self, p: f64) {
        let mut s = self.status.lock().unwrap();
        s.progress = p.clamp(0.0, 1.0).max(s.progress.min(0.999));
    }

    /// Progress inside file `i` of `n`.
    pub fn file_progress(&self, i: usize, n: usize, frac: f64) {
        self.progress((i as f64 + frac.clamp(0.0, 1.0)) / n.max(1) as f64);
    }

    pub fn set_current(&self, name: &Path, msg: impl Into<String>) {
        let mut s = self.status.lock().unwrap();
        s.current = Some(name.display().to_string());
        s.message = msg.into();
    }

    pub fn output(&self, input: Option<&Path>, path: PathBuf, verified: bool) -> Result<(), String> {
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let sha256 = sha256_file(&path)?;
        self.status.lock().unwrap().outputs.push(OutputInfo {
            input: input.map(|p| p.display().to_string()),
            path: path.display().to_string(),
            bytes,
            sha256,
            verified,
        });
        Ok(())
    }

    /// An extracted folder: size is the sum of its files, no single hash.
    pub fn output_dir_entry(&self, input: &Path, dir: &Path, verified: bool) {
        fn size(p: &Path) -> u64 {
            if p.is_dir() {
                std::fs::read_dir(p).map(|r| r.filter_map(|e| e.ok()).map(|e| size(&e.path())).sum()).unwrap_or(0)
            } else {
                p.metadata().map(|m| m.len()).unwrap_or(0)
            }
        }
        self.status.lock().unwrap().outputs.push(OutputInfo {
            input: Some(input.display().to_string()),
            path: dir.display().to_string(),
            bytes: size(dir),
            sha256: String::new(),
            verified,
        });
    }

    pub fn error(&self, input: &Path, error: impl Into<String>) {
        self.status.lock().unwrap().errors.push(FileError { input: input.display().to_string(), error: error.into() });
    }
}

/// Run `f` for each input, isolating failures per file.
pub fn per_file(req: &Request, ctx: &Ctx, mut f: impl FnMut(usize, &Path) -> Result<(), String>) -> Result<(), String> {
    let n = req.inputs.len();
    for (i, input) in req.inputs.iter().enumerate() {
        ctx.check()?;
        ctx.set_current(input, format!("{}/{}", i + 1, n));
        if let Err(e) = f(i, input) {
            if ctx.cancelled() {
                return Err(e);
            }
            ctx.error(input, e);
        }
        ctx.file_progress(i, n, 1.0);
    }
    Ok(())
}

pub fn execute(req: &Request, ctx: &Ctx) -> Result<(), String> {
    match req.op.as_str() {
        "image.convert" => image_ops::convert(req, ctx),
        "media.convert" => media::convert(req, ctx),
        "pdf.merge" => pdf::merge(req, ctx),
        "pdf.split" => pdf::split(req, ctx),
        "pdf.from_images" => pdf::from_images(req, ctx),
        "archive.zip" => archive::zip_create(req, ctx),
        "archive.tar_gz" => archive::tar_gz_create(req, ctx),
        "archive.extract" => archive::extract(req, ctx),
        "data.convert" => data::convert(req, ctx),
        other => Err(format!("Operación desconocida: {other}")),
    }
}
