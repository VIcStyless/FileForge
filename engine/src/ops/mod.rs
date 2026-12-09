//! Conversion operations. Each op reads local files and writes local files —
//! nothing ever leaves the machine.

pub mod archive;
pub mod data;
pub mod docs;
pub mod fsops;
pub mod image_ops;
pub mod inspect;
pub mod media;
pub mod pdf;
pub mod tools;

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
    ("doc.convert", "Documentos: DOCX, ODT, RTF, PDF, TXT, MD, HTML, XLSX, ODS, CSV, PPTX"),
    ("media.frames", "Extraer fotogramas de un vídeo (PNG/JPEG)"),
    ("archive.create", "Crear ZIP, 7Z, TAR, TAR.GZ, TAR.BZ2 o TAR.XZ"),
    ("archive.test", "Verificar la integridad de archivos comprimidos"),
    ("tools.hash", "Calcular hashes (MD5, SHA-1, SHA-256, SHA-512, BLAKE3, CRC32)"),
    ("tools.verify", "Verificar sumas de comprobación"),
    ("tools.du", "Analizar el tamaño de carpetas"),
    ("meta.strip", "Eliminar metadatos (EXIF, XMP, IPTC, texto)"),
    ("fs.copy", "Copiar archivos y carpetas"),
    ("fs.move", "Mover archivos y carpetas"),
    ("fs.delete", "Enviar a la papelera o eliminar"),
    ("cloud.upload", "Subir a Cloud Drive"),
    ("cloud.download", "Descargar de Cloud Drive"),
    ("cloud.sync", "Sincronizar carpetas con Cloud Drive"),
    ("cloud.convert", "Convertir un archivo de Cloud Drive"),
];

/// Ops that take their sources from `options` instead of local inputs.
const NO_LOCAL_INPUT: &[&str] = &["cloud.download", "cloud.sync", "cloud.convert", "tools.verify"];

impl Request {
    pub fn validate(&self) -> Result<(), String> {
        if !OPS.iter().any(|(n, _)| *n == self.op) {
            return Err(format!("Operación desconocida: {}", self.op));
        }
        if self.inputs.is_empty() && !NO_LOCAL_INPUT.contains(&self.op.as_str()) {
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

    pub fn opt_f64(&self, key: &str) -> Option<f64> {
        self.options.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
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
    meter: Mutex<(std::time::Instant, u64)>,
}

impl Ctx {
    pub fn new(status: Arc<Mutex<Status>>, cancel: Arc<AtomicBool>) -> Self {
        Ctx { status, cancel, meter: Mutex::new((std::time::Instant::now(), 0)) }
    }

    /// A context with its own private status (used to run one op inside another).
    pub fn child(&self, op: &str) -> Ctx {
        Ctx::new(Arc::new(Mutex::new(Status::blank(op))), self.cancel.clone())
    }

    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Report bytes processed; also drives `progress` and a smoothed `rate`.
    pub fn bytes(&self, done: u64, total: u64) {
        let mut m = self.meter.lock().unwrap();
        let dt = m.0.elapsed().as_secs_f64();
        let mut s = self.status.lock().unwrap();
        if dt >= 0.25 || done < m.1 {
            let inst = done.saturating_sub(m.1) as f64 / dt.max(0.001);
            s.rate = if s.rate == 0.0 { inst } else { s.rate * 0.6 + inst * 0.4 };
            *m = (std::time::Instant::now(), done);
        }
        s.bytes_done = done;
        s.bytes_total = total;
        if total > 0 {
            let p = (done as f64 / total as f64).clamp(0.0, 0.999);
            s.progress = p.max(s.progress.min(0.999));
        }
    }

    pub fn result(&self, v: serde_json::Value) {
        self.status.lock().unwrap().result = v;
    }

    pub fn message(&self, m: impl Into<String>) {
        self.status.lock().unwrap().message = m.into();
    }

    /// Record an output that is not a local file (e.g. a cloud node).
    pub fn output_remote(&self, input: Option<&Path>, label: String, bytes: u64, sha256: String) {
        self.status.lock().unwrap().outputs.push(OutputInfo {
            input: input.map(|p| p.display().to_string()),
            path: label,
            bytes,
            sha256,
            verified: true,
        });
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
        "doc.convert" => docs::convert(req, ctx),
        "media.frames" => media::frames(req, ctx),
        "archive.create" => archive::create(req, ctx),
        "archive.test" => archive::test(req, ctx),
        "tools.hash" => tools::hash_job(req, ctx),
        "tools.verify" => tools::verify_job(req, ctx),
        "tools.du" => tools::du_job(req, ctx),
        "meta.strip" => tools::strip_job(req, ctx),
        "fs.copy" => fsops::copy(req, ctx, false),
        "fs.move" => fsops::copy(req, ctx, true),
        "fs.delete" => fsops::delete(req, ctx),
        "cloud.upload" => crate::cloud::jobs::upload(req, ctx),
        "cloud.download" => crate::cloud::jobs::download(req, ctx),
        "cloud.sync" => crate::cloud::sync::job(req, ctx),
        "cloud.convert" => crate::cloud::jobs::convert(req, ctx),
        other => Err(format!("Operación desconocida: {other}")),
    }
}

pub fn ext_of(p: &Path) -> String {
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    for multi in ["tar.gz", "tar.bz2", "tar.xz"] {
        if name.ends_with(&format!(".{multi}")) {
            return multi.into();
        }
    }
    p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase()
}

pub const IMAGE_IN: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "ico", "tga", "qoi", "pnm", "ppm", "pgm", "pbm", "hdr", "exr", "svg", "svgz", "avif"];
pub const IMAGE_OUT: &[&str] = &["png", "jpg", "jpeg", "webp", "avif", "gif", "bmp", "tiff", "ico", "tga", "qoi", "svg"];
pub const AUDIO_EXT: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "oga", "opus", "wma", "aiff", "aif", "amr"];
pub const VIDEO_EXT: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "mpeg", "mpg", "m4v", "wmv", "flv", "3gp", "ts", "mts"];
pub const DOC_IN: &[&str] = &["md", "markdown", "txt", "text", "html", "htm", "docx", "odt", "rtf", "pptx", "pdf", "doc", "ppt", "odp", "xlsx", "xls", "xlsm", "ods", "csv", "tsv", "json"];
pub const DOC_OUT: &[&str] = &["pdf", "docx", "odt", "rtf", "txt", "html", "md", "xlsx", "csv", "json", "doc", "pptx"];
pub const ARCHIVE_OUT: &[&str] = &["zip", "7z", "tar", "tar.gz", "tgz", "tar.bz2", "tar.xz"];
pub const ARCHIVE_IN: &[&str] = &["zip", "7z", "tar", "tar.gz", "tgz", "gz", "tar.bz2", "tbz2", "bz2", "tar.xz", "txz", "xz"];

/// Pick the op (and its options) that turns `input` into format `to`.
/// This is the single routing table used by the CLI (`fileforge convert`) and the app.
pub fn route(input: &Path, to: &str) -> Result<(String, serde_json::Value), String> {
    let to = to.trim_start_matches('.').to_lowercase();
    let to = match to.as_str() { "jpeg" => "jpg".to_string(), "tif" => "tiff".to_string(), "htm" => "html".to_string(), "markdown" => "md".to_string(), "tgz" => "tar.gz".to_string(), o => o.to_string() };
    let src = if input.is_dir() { "dir".to_string() } else { ext_of(input) };
    let src = if src.is_empty() { inspect::detect(input).map(|d| d.ext).unwrap_or_default() } else { src };
    let j = |op: &str, v: serde_json::Value| Ok((op.to_string(), v));
    if ARCHIVE_OUT.contains(&to.as_str()) {
        return j("archive.create", serde_json::json!({ "format": to }));
    }
    let is_img = IMAGE_IN.contains(&src.as_str());
    let is_audio = AUDIO_EXT.contains(&src.as_str());
    let is_video = VIDEO_EXT.contains(&src.as_str());
    if is_img && to != "pdf" && IMAGE_OUT.contains(&to.as_str()) {
        return j("image.convert", serde_json::json!({ "format": if to == "jpg" { "jpeg" } else { to.as_str() } }));
    }
    if is_img && to == "pdf" {
        return j("pdf.from_images", serde_json::json!({}));
    }
    if is_video && (to == "png" || to == "jpg") {
        return j("media.frames", serde_json::json!({ "format": to }));
    }
    if (is_audio || is_video) && media::PRESETS.iter().any(|p| p.id == to) {
        let preset = media::PRESETS.iter().find(|p| p.id == to).unwrap();
        if preset.video && is_audio {
            return Err(format!("No se puede convertir audio a vídeo ({to})"));
        }
        return j("media.convert", serde_json::json!({ "preset": to }));
    }
    if (src == "csv" && to == "json") || (src == "json" && to == "csv") {
        return j("data.convert", serde_json::json!({ "to": to }));
    }
    if src == "pdf" && (to == "png" || to == "jpg") {
        return j("doc.convert", serde_json::json!({ "format": to }));
    }
    if DOC_IN.contains(&src.as_str()) && DOC_OUT.contains(&to.as_str()) {
        return j("doc.convert", serde_json::json!({ "format": to }));
    }
    Err(format!("No hay conversión de .{src} a .{to} (consulta `fileforge formats`)"))
}

/// Formats a given input can become (for pickers in the app and `fileforge formats`).
pub fn targets_for(input: &Path) -> Vec<String> {
    let mut all: Vec<&str> = vec![];
    all.extend(IMAGE_OUT);
    all.extend(media::PRESETS.iter().map(|p| p.id));
    all.extend(DOC_OUT);
    all.extend(["png", "jpg"]);
    all.extend(ARCHIVE_OUT);
    let mut out: Vec<String> = vec![];
    for t in all {
        if !out.iter().any(|o| o == t) && route(input, t).is_ok() && ext_of(input) != t {
            out.push(t.to_string());
        }
    }
    out
}

/// Human-readable conversion matrix with the backend each conversion uses.
pub fn formats() -> serde_json::Value {
    let ff = media::ffmpeg().is_some();
    let lo = docs::soffice().is_some();
    let ppm = docs::pdftoppm().is_some();
    serde_json::json!({
        "image": { "in": IMAGE_IN, "out": IMAGE_OUT, "backend": "native (image, resvg, libwebp, rav1e)", "available": true },
        "audio": { "in": AUDIO_EXT, "out": media::PRESETS.iter().filter(|p| !p.video).map(|p| p.id).collect::<Vec<_>>(), "backend": "ffmpeg", "available": ff },
        "video": { "in": VIDEO_EXT, "out": media::PRESETS.iter().filter(|p| p.video).map(|p| p.id).collect::<Vec<_>>(), "extra": ["png/jpg (fotogramas)", "extraer audio"], "backend": "ffmpeg", "available": ff },
        "document": { "in": DOC_IN, "out": DOC_OUT, "backend": "native (texto y estructura) + LibreOffice (alta fidelidad)", "available": true, "libreoffice": lo },
        "pdf": { "ops": ["unir", "separar", "imágenes → PDF", "PDF → TXT/MD/HTML/DOCX", "PDF → PNG/JPG (pdftoppm)"], "pdftoppm": ppm },
        "archive": { "create": ARCHIVE_OUT, "extract": ARCHIVE_IN, "backend": "native (zip, tar, flate2, bzip2, liblzma, sevenz)", "available": true },
        "data": { "in": ["csv", "json", "md"], "out": ["json", "csv", "html"], "available": true },
    })
}
