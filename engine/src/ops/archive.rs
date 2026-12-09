//! ZIP / TAR.GZ creation and extraction, streamed (constant memory).

use super::{per_file, unique_path, Ctx, Request, TempOutput};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;

/// All files under the inputs, with the name they get inside the archive.
fn collect(inputs: &[PathBuf]) -> Result<Vec<(PathBuf, String)>, String> {
    let mut out = vec![];
    for input in inputs {
        let base = input.parent().unwrap_or(Path::new(""));
        let mut stack = vec![input.clone()];
        while let Some(p) = stack.pop() {
            if p.is_dir() {
                let mut entries: Vec<PathBuf> =
                    std::fs::read_dir(&p).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).collect();
                entries.sort();
                stack.extend(entries.into_iter().rev());
            } else if p.is_file() {
                let rel = p.strip_prefix(base).unwrap_or(&p);
                let name = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
                out.push((p, name));
            }
        }
    }
    if out.is_empty() {
        return Err("No hay archivos que comprimir".into());
    }
    Ok(out)
}

/// Copy while reporting progress by bytes and honouring cancel.
fn copy_progress(r: &mut impl Read, w: &mut impl Write, ctx: &Ctx, done: &mut u64, total: u64) -> Result<(), String> {
    let mut buf = vec![0u8; 1 << 16];
    loop {
        ctx.check()?;
        let n = r.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        *done += n as u64;
        ctx.progress(*done as f64 / total.max(1) as f64 * 0.98);
    }
}

pub fn verify_zip(path: &Path) -> bool {
    File::open(path).ok().and_then(|f| zip::ZipArchive::new(BufReader::new(f)).ok()).map(|z| !z.is_empty()).unwrap_or(false)
}

pub fn verify_tar_gz(path: &Path) -> bool {
    let Ok(f) = File::open(path) else { return false };
    let mut a = tar::Archive::new(GzDecoder::new(BufReader::new(f)));
    a.entries().map(|mut e| e.all(|x| x.is_ok())).unwrap_or(false)
}

fn default_name(req: &Request, ext: &str) -> String {
    let stem = if req.inputs.len() == 1 {
        req.inputs[0].file_stem().and_then(|s| s.to_str()).unwrap_or("archive").to_string()
    } else {
        "archivos".to_string()
    };
    format!("{stem}.{ext}")
}

pub fn zip_create(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let files = collect(&req.inputs)?;
    let total: u64 = files.iter().map(|(p, _)| p.metadata().map(|m| m.len()).unwrap_or(0)).sum();
    let level = req.opt_u64("level").unwrap_or(6).clamp(0, 9) as i64;
    let out = TempOutput::new(req.single_output(&default_name(req, "zip")));
    {
        let mut zw = zip::ZipWriter::new(BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?));
        let opts = SimpleFileOptions::default()
            .compression_method(if level == 0 { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated })
            .compression_level(if level == 0 { None } else { Some(level) })
            .large_file(total > u32::MAX as u64);
        let mut done = 0u64;
        for (path, name) in &files {
            ctx.set_current(path, format!("Comprimiendo {name}"));
            zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
            let mut f = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
            copy_progress(&mut f, &mut zw, ctx, &mut done, total)?;
        }
        zw.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
    }
    let ok = verify_zip(&out.tmp);
    if !ok {
        return Err("El ZIP no pasó la verificación".into());
    }
    let path = out.commit()?;
    ctx.output(None, path, ok)
}

pub fn tar_gz_create(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let files = collect(&req.inputs)?;
    let total: u64 = files.iter().map(|(p, _)| p.metadata().map(|m| m.len()).unwrap_or(0)).sum();
    let out = TempOutput::new(req.single_output(&default_name(req, "tar.gz")));
    {
        let gz = GzEncoder::new(BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?), Compression::default());
        let mut tw = tar::Builder::new(gz);
        let mut done = 0u64;
        for (path, name) in &files {
            ctx.check()?;
            ctx.set_current(path, format!("Comprimiendo {name}"));
            tw.append_path_with_name(path, name).map_err(|e| e.to_string())?;
            done += path.metadata().map(|m| m.len()).unwrap_or(0);
            ctx.progress(done as f64 / total.max(1) as f64 * 0.98);
        }
        tw.into_inner().map_err(|e| e.to_string())?.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
    }
    let ok = verify_tar_gz(&out.tmp);
    if !ok {
        return Err("El TAR.GZ no pasó la verificación".into());
    }
    let path = out.commit()?;
    ctx.output(None, path, ok)
}

/// Reject absolute paths and `..` (zip-slip).
fn safe_rel(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

pub fn extract(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let n = req.inputs.len();
    per_file(req, ctx, |i, input| {
        let name = input.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        let stem = name
            .trim_end_matches(".tar.gz")
            .trim_end_matches(".tgz")
            .trim_end_matches(".zip")
            .trim_end_matches(".tar")
            .trim_end_matches(".gz")
            .to_string();
        let parent = req.output_dir.clone().unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());

        if name.ends_with(".gz") && !name.ends_with(".tar.gz") {
            // Plain gzip → single file.
            let out = TempOutput::new(unique_path(&parent.join(&stem)));
            let total = input.metadata().map(|m| m.len()).unwrap_or(1);
            let mut r = GzDecoder::new(BufReader::new(File::open(input).map_err(|e| e.to_string())?));
            let mut w = BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?);
            let mut done = 0;
            copy_progress(&mut r, &mut w, ctx, &mut done, total * 3)?;
            w.flush().map_err(|e| e.to_string())?;
            drop(w);
            let path = out.commit()?;
            return ctx.output(Some(input), path, true);
        }

        // Extract into a temp folder, then rename into place.
        let dest = unique_path(&parent.join(&stem));
        let tmp_dir = parent.join(format!(".{stem}.fileforge-tmp"));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let res = (|| -> Result<usize, String> {
            let mut count = 0;
            if name.ends_with(".zip") {
                let mut z = zip::ZipArchive::new(BufReader::new(File::open(input).map_err(|e| e.to_string())?))
                    .map_err(|e| format!("ZIP no válido: {e}"))?;
                let len = z.len();
                for k in 0..len {
                    ctx.check()?;
                    let mut entry = z.by_index(k).map_err(|e| e.to_string())?;
                    let Some(rel) = entry.enclosed_name().and_then(|p| safe_rel(&p)) else { continue };
                    let target = tmp_dir.join(rel);
                    if entry.is_dir() {
                        std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                    } else {
                        if let Some(p) = target.parent() {
                            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                        }
                        let mut w = BufWriter::new(File::create(&target).map_err(|e| e.to_string())?);
                        io::copy(&mut entry, &mut w).map_err(|e| e.to_string())?;
                        count += 1;
                    }
                    ctx.file_progress(i, n, (k + 1) as f64 / len as f64 * 0.98);
                }
            } else if name.ends_with(".tar") || name.ends_with(".tar.gz") || name.ends_with(".tgz") {
                let f = BufReader::new(File::open(input).map_err(|e| e.to_string())?);
                let reader: Box<dyn Read> = if name.ends_with(".tar") { Box::new(f) } else { Box::new(GzDecoder::new(f)) };
                let mut a = tar::Archive::new(reader);
                for entry in a.entries().map_err(|e| e.to_string())? {
                    ctx.check()?;
                    let mut entry = entry.map_err(|e| format!("TAR no válido: {e}"))?;
                    let path = entry.path().map_err(|e| e.to_string())?.to_path_buf();
                    if safe_rel(&path).is_none() {
                        continue;
                    }
                    // unpack_in refuses paths escaping tmp_dir as well.
                    if entry.unpack_in(&tmp_dir).map_err(|e| e.to_string())? && entry.header().entry_type().is_file() {
                        count += 1;
                    }
                }
            } else {
                return Err("Formato de archivo comprimido no reconocido (zip, tar, tar.gz, tgz, gz)".into());
            }
            Ok(count)
        })();
        match res {
            Ok(_) => {
                std::fs::rename(&tmp_dir, &dest).map_err(|e| e.to_string())?;
                let bytes_ok = dest.is_dir();
                ctx.output_dir_entry(input, &dest, bytes_ok);
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                Err(e)
            }
        }
    })
}
