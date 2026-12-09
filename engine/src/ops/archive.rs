//! Archives: create ZIP / 7Z / TAR / TAR.GZ / TAR.BZ2 / TAR.XZ, extract those plus
//! single-file GZ / BZ2 / XZ, list contents and test integrity. Everything is
//! streamed (constant memory).
//!
//! Extraction safety: entries with absolute paths or `..` are skipped (zip-slip),
//! symlinks and hard links are never created, everything lands in a hidden temp
//! folder first, and a decompression-bomb guard stops extractions whose output
//! grows absurdly beyond the archive size.

use super::{per_file, unique_path, Ctx, Request, TempOutput};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;

/// All files (and empty folders) under the inputs, with the name they get inside the archive.
fn collect(inputs: &[PathBuf]) -> Result<Vec<(PathBuf, String, bool)>, String> {
    let mut out = vec![];
    for input in inputs {
        let base = input.parent().unwrap_or(Path::new(""));
        let mut stack = vec![input.clone()];
        while let Some(p) = stack.pop() {
            let rel = p.strip_prefix(base).unwrap_or(&p);
            let name = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
            if p.is_dir() {
                let mut entries: Vec<PathBuf> = std::fs::read_dir(&p).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).collect();
                if entries.is_empty() {
                    out.push((p.clone(), name, true));
                }
                entries.sort();
                stack.extend(entries.into_iter().rev());
            } else if p.is_file() {
                out.push((p, name, false));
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
        ctx.bytes(*done, total);
    }
}

/// A reader that reports progress and stops on cancel (for writers that pull data).
struct ProgressReader<'a, R> {
    inner: R,
    ctx: &'a Ctx,
    done: &'a mut u64,
    total: u64,
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctx.cancelled() {
            return Err(io::Error::other("cancelado"));
        }
        let n = self.inner.read(buf)?;
        *self.done += n as u64;
        self.ctx.bytes(*self.done, self.total);
        Ok(n)
    }
}

pub fn verify_zip(path: &Path) -> bool {
    File::open(path).ok().and_then(|f| zip::ZipArchive::new(BufReader::new(f)).ok()).map(|z| !z.is_empty()).unwrap_or(false)
}

pub fn verify_tar_gz(path: &Path) -> bool {
    test_archive(path).map(|v| v["ok"].as_bool() == Some(true)).unwrap_or(false)
}

fn default_name(req: &Request, ext: &str) -> String {
    let stem = if req.inputs.len() == 1 {
        let p = &req.inputs[0];
        if p.is_dir() { p.file_name() } else { p.file_stem() }.and_then(|s| s.to_str()).unwrap_or("archive").to_string()
    } else {
        "archivos".to_string()
    };
    format!("{stem}.{ext}")
}

pub fn zip_create(req: &Request, ctx: &Ctx) -> Result<(), String> {
    create_format(req, ctx, "zip")
}

pub fn tar_gz_create(req: &Request, ctx: &Ctx) -> Result<(), String> {
    create_format(req, ctx, "tar.gz")
}

pub fn create(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let f = req.opt_str("format").unwrap_or_else(|| "zip".into()).to_lowercase();
    let f = match f.as_str() {
        "tgz" => "tar.gz".to_string(),
        "tbz2" => "tar.bz2".to_string(),
        "txz" => "tar.xz".to_string(),
        o => o.to_string(),
    };
    create_format(req, ctx, &f)
}

fn create_format(req: &Request, ctx: &Ctx, format: &str) -> Result<(), String> {
    if !["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz"].contains(&format) {
        return Err(format!("Formato no soportado: {format} (zip, 7z, tar, tar.gz, tar.bz2, tar.xz)"));
    }
    let files = collect(&req.inputs)?;
    let total: u64 = files.iter().map(|(p, _, _)| p.metadata().map(|m| m.len()).unwrap_or(0)).sum();
    let level = req.opt_u64("level").unwrap_or(6).clamp(0, 9) as u32;
    let out = TempOutput::new(req.single_output(&default_name(req, format)));
    let mut done = 0u64;
    match format {
        "zip" => {
            let mut zw = zip::ZipWriter::new(BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?));
            let opts = SimpleFileOptions::default()
                .compression_method(if level == 0 { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated })
                .compression_level(if level == 0 { None } else { Some(level as i64) })
                .large_file(total > u32::MAX as u64);
            for (path, name, is_dir) in &files {
                ctx.set_current(path, format!("Comprimiendo {name}"));
                if *is_dir {
                    zw.add_directory(name.as_str(), opts).map_err(|e| e.to_string())?;
                    continue;
                }
                zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
                let mut f = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
                copy_progress(&mut f, &mut zw, ctx, &mut done, total)?;
            }
            zw.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
        }
        "7z" => {
            let mut sz = sevenz_rust2::ArchiveWriter::create(&out.tmp).map_err(|e| e.to_string())?;
            for (path, name, is_dir) in &files {
                ctx.check()?;
                ctx.set_current(path, format!("Comprimiendo {name}"));
                let entry = sevenz_rust2::ArchiveEntry::from_path(path, name.clone());
                if *is_dir {
                    sz.push_archive_entry::<File>(entry, None).map_err(|e| e.to_string())?;
                } else {
                    let f = File::open(path).map_err(|e| e.to_string())?;
                    let r = ProgressReader { inner: BufReader::new(f), ctx, done: &mut done, total };
                    sz.push_archive_entry(entry, Some(r)).map_err(|e| if ctx.cancelled() { "cancelado".to_string() } else { e.to_string() })?;
                }
            }
            sz.finish().map_err(|e| e.to_string())?;
        }
        _ => {
            let file = BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?);
            let w: Box<dyn Write> = match format {
                "tar" => Box::new(file),
                "tar.gz" => Box::new(GzEncoder::new(file, Compression::new(level))),
                "tar.bz2" => Box::new(bzip2::write::BzEncoder::new(file, bzip2::Compression::new(level.max(1)))),
                _ => Box::new(liblzma::write::XzEncoder::new(file, level)),
            };
            let mut tw = tar::Builder::new(w);
            tw.follow_symlinks(false);
            for (path, name, is_dir) in &files {
                ctx.check()?;
                ctx.set_current(path, format!("Comprimiendo {name}"));
                if *is_dir {
                    tw.append_dir(name, path).map_err(|e| e.to_string())?;
                    continue;
                }
                let f = File::open(path).map_err(|e| e.to_string())?;
                let meta = f.metadata().map_err(|e| e.to_string())?;
                let mut header = tar::Header::new_gnu();
                header.set_metadata(&meta);
                header.set_size(meta.len());
                header.set_cksum();
                let r = ProgressReader { inner: BufReader::new(f), ctx, done: &mut done, total };
                tw.append_data(&mut header, name, r).map_err(|e| if ctx.cancelled() { "cancelado".to_string() } else { e.to_string() })?;
            }
            let mut inner = tw.into_inner().map_err(|e| e.to_string())?;
            inner.flush().map_err(|e| e.to_string())?;
            drop(inner); // finishes the compressor stream
        }
    }
    ctx.message("Verificando…");
    let check = test_archive_as(&out.tmp, format)?;
    let ok = check["ok"].as_bool() == Some(true);
    if !ok {
        return Err(format!("El archivo {format} no pasó la verificación: {}", check["error"].as_str().unwrap_or("")));
    }
    let path = out.commit()?;
    ctx.output(None, path, ok)
}

/// Reject absolute paths and `..` (zip-slip).
pub fn safe_rel(p: &Path) -> Option<PathBuf> {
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

/// What kind of archive a file is (by name, then by magic bytes).
pub fn archive_kind(path: &Path) -> Option<&'static str> {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    let by_name = [
        (".tar.gz", "tar.gz"),
        (".tgz", "tar.gz"),
        (".tar.bz2", "tar.bz2"),
        (".tbz2", "tar.bz2"),
        (".tar.xz", "tar.xz"),
        (".txz", "tar.xz"),
        (".tar", "tar"),
        (".zip", "zip"),
        (".7z", "7z"),
        (".gz", "gz"),
        (".bz2", "bz2"),
        (".xz", "xz"),
    ];
    for (suffix, k) in by_name {
        if name.ends_with(suffix) {
            return Some(k);
        }
    }
    let mut buf = [0u8; 262];
    let mut f = File::open(path).ok()?;
    let n = f.read(&mut buf).ok()?;
    if n >= 262 && &buf[257..262] == b"ustar" {
        return Some("tar");
    }
    let mut head = [0u8; 8];
    head.copy_from_slice(&buf[..8.min(n)].iter().copied().chain(std::iter::repeat(0)).take(8).collect::<Vec<u8>>());
    match head {
        [b'P', b'K', 3, 4, ..] => Some("zip"),
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => Some("7z"),
        [0x1f, 0x8b, ..] => Some("gz"),
        [b'B', b'Z', b'h', ..] => Some("bz2"),
        [0xFD, b'7', b'z', b'X', b'Z', 0, ..] => Some("xz"),
        _ => None,
    }
}

fn stream_reader(path: &Path, kind: &str) -> Result<Box<dyn Read>, String> {
    let f = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    Ok(match kind {
        "tar" => Box::new(f),
        "tar.gz" | "gz" => Box::new(flate2::read::MultiGzDecoder::new(f)),
        "tar.bz2" | "bz2" => Box::new(bzip2::read::MultiBzDecoder::new(f)),
        "tar.xz" | "xz" => Box::new(liblzma::read::XzDecoder::new_multi_decoder(f)),
        _ => return Err(format!("Formato sin flujo: {kind}")),
    })
}

/// Decompression-bomb guard: abort when output is huge and wildly larger than the archive.
struct Bomb {
    limit: u64,
    written: u64,
}

impl Bomb {
    fn new(archive: &Path, req: Option<&Request>) -> Bomb {
        let size = archive.metadata().map(|m| m.len()).unwrap_or(0);
        let explicit = req.and_then(|r| r.opt_u64("max_bytes"));
        Bomb { limit: explicit.unwrap_or_else(|| (size.saturating_mul(2000)).max(4 << 30)), written: 0 }
    }
    fn add(&mut self, n: u64) -> Result<(), String> {
        self.written += n;
        if self.written > self.limit {
            Err(format!("Extracción detenida: supera {} (posible bomba de descompresión; usa max_bytes para ampliar el límite)", super::tools::human(self.limit)))
        } else {
            Ok(())
        }
    }
}

fn write_entry(r: &mut dyn Read, target: &Path, ctx: &Ctx, bomb: &mut Bomb) -> Result<u64, String> {
    if let Some(p) = target.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let mut w = BufWriter::new(File::create(target).map_err(|e| e.to_string())?);
    let mut buf = vec![0u8; 1 << 16];
    let mut n_total = 0u64;
    loop {
        ctx.check()?;
        let n = r.read(&mut buf).map_err(|e| format!("Datos corruptos: {e}"))?;
        if n == 0 {
            break;
        }
        bomb.add(n as u64)?;
        w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        n_total += n as u64;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(n_total)
}

pub fn extract(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let n = req.inputs.len();
    per_file(req, ctx, |i, input| {
        let kind = archive_kind(input).ok_or("Formato de archivo comprimido no reconocido (zip, 7z, tar, tar.gz, tar.bz2, tar.xz, gz, bz2, xz)")?;
        let name = input.file_name().and_then(|s| s.to_str()).unwrap_or("archivo").to_string();
        let lower = name.to_lowercase();
        let mut stem = name.clone();
        for suf in [".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar", ".zip", ".7z", ".gz", ".bz2", ".xz"] {
            if lower.ends_with(suf) {
                stem = name[..name.len() - suf.len()].to_string();
                break;
            }
        }
        let parent = req.output_dir.clone().unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());
        let mut bomb = Bomb::new(input, Some(req));
        let archive_size = input.metadata().map(|m| m.len()).unwrap_or(1);

        if ["gz", "bz2", "xz"].contains(&kind) {
            // Single compressed file.
            let out = TempOutput::new(unique_path(&parent.join(&stem)));
            let mut r = stream_reader(input, kind)?;
            write_entry(&mut r, &out.tmp, ctx, &mut bomb)?;
            let path = out.commit()?;
            return ctx.output(Some(input), path, true);
        }

        let dest = unique_path(&parent.join(&stem));
        let tmp_dir = parent.join(format!(".{stem}.fileforge-tmp"));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let mut skipped = 0usize;
        let res = (|| -> Result<usize, String> {
            let mut count = 0;
            match kind {
                "zip" => {
                    let mut z = zip::ZipArchive::new(BufReader::new(File::open(input).map_err(|e| e.to_string())?)).map_err(|e| format!("ZIP no válido: {e}"))?;
                    let len = z.len();
                    for k in 0..len {
                        ctx.check()?;
                        let mut entry = z.by_index(k).map_err(|e| e.to_string())?;
                        let Some(rel) = entry.enclosed_name().and_then(|p| safe_rel(&p)) else {
                            skipped += 1;
                            continue;
                        };
                        if entry.is_symlink() {
                            skipped += 1;
                            continue;
                        }
                        let target = tmp_dir.join(rel);
                        if entry.is_dir() {
                            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                        } else {
                            write_entry(&mut entry, &target, ctx, &mut bomb)?;
                            count += 1;
                        }
                        ctx.file_progress(i, n, (k + 1) as f64 / len.max(1) as f64 * 0.98);
                    }
                }
                "7z" => {
                    let mut ar = sevenz_rust2::ArchiveReader::open(input, sevenz_rust2::Password::empty()).map_err(|e| format!("7Z no válido: {e}"))?;
                    let mut err: Option<String> = None;
                    ar.for_each_entries(|entry, reader| {
                        if ctx.cancelled() {
                            err = Some("cancelado".into());
                            return Ok(false);
                        }
                        let Some(rel) = safe_rel(Path::new(entry.name())) else {
                            skipped += 1;
                            return Ok(true);
                        };
                        let target = tmp_dir.join(rel);
                        if entry.is_directory() {
                            let _ = std::fs::create_dir_all(&target);
                        } else {
                            match write_entry(reader, &target, ctx, &mut bomb) {
                                Ok(_) => count += 1,
                                Err(e) => {
                                    err = Some(e);
                                    return Ok(false);
                                }
                            }
                        }
                        Ok(true)
                    })
                    .map_err(|e| format!("7Z corrupto: {e}"))?;
                    if let Some(e) = err {
                        return Err(e);
                    }
                }
                _ => {
                    let reader = stream_reader(input, kind)?;
                    let mut a = tar::Archive::new(reader);
                    for entry in a.entries().map_err(|e| e.to_string())? {
                        ctx.check()?;
                        let mut entry = entry.map_err(|e| format!("TAR no válido: {e}"))?;
                        let path = entry.path().map_err(|e| e.to_string())?.to_path_buf();
                        let et = entry.header().entry_type();
                        let Some(rel) = safe_rel(&path) else {
                            skipped += 1;
                            continue;
                        };
                        if et.is_dir() {
                            std::fs::create_dir_all(tmp_dir.join(rel)).map_err(|e| e.to_string())?;
                        } else if et.is_file() || et == tar::EntryType::Continuous || et == tar::EntryType::GNUSparse {
                            write_entry(&mut entry, &tmp_dir.join(rel), ctx, &mut bomb)?;
                            count += 1;
                        } else {
                            skipped += 1; // symlinks, hard links, devices: never created
                        }
                        ctx.bytes(entry.raw_file_position().min(archive_size), archive_size);
                    }
                }
            }
            Ok(count)
        })();
        match res {
            Ok(count) => {
                // A single top-level folder inside → use it directly (no "x/x/" nesting).
                let top: Vec<PathBuf> = std::fs::read_dir(&tmp_dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
                let dest = if top.len() == 1 && top[0].is_dir() {
                    let d = unique_path(&parent.join(top[0].file_name().unwrap()));
                    std::fs::rename(&top[0], &d).map_err(|e| e.to_string())?;
                    let _ = std::fs::remove_dir(&tmp_dir);
                    d
                } else {
                    std::fs::rename(&tmp_dir, &dest).map_err(|e| e.to_string())?;
                    dest
                };
                ctx.output_dir_entry(input, &dest, dest.is_dir());
                ctx.message(if skipped > 0 { format!("{count} archivos extraídos, {skipped} entradas inseguras omitidas") } else { format!("{count} archivos extraídos") });
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                Err(e)
            }
        }
    })
}

/// Entries of an archive without extracting it.
pub fn list(path: &Path) -> Result<Value, String> {
    let kind = archive_kind(path).ok_or("No es un archivo comprimido reconocido")?;
    let mut entries = vec![];
    let mut total = 0u64;
    match kind {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?)).map_err(|e| format!("ZIP no válido: {e}"))?;
            for k in 0..z.len().min(100_000) {
                let e = z.by_index_raw(k).map_err(|e| e.to_string())?;
                total += e.size();
                entries.push(json!({ "name": e.name().map(|s| s.to_string()).unwrap_or_default(), "size": e.size(), "compressed": e.compressed_size(), "is_dir": e.is_dir(), "method": format!("{:?}", e.compression()), "crc32": format!("{:08x}", e.crc32()) }));
            }
        }
        "7z" => {
            let ar = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty()).map_err(|e| format!("7Z no válido: {e}"))?;
            for e in ar.archive().files.iter().take(100_000) {
                total += e.size();
                entries.push(json!({ "name": e.name(), "size": e.size(), "compressed": Value::Null, "is_dir": e.is_directory() }));
            }
        }
        "gz" | "bz2" | "xz" => {
            let mut r = stream_reader(path, kind)?;
            let n = io::copy(&mut r, &mut io::sink()).map_err(|e| e.to_string())?;
            total = n;
            let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            entries.push(json!({ "name": name, "size": n, "compressed": path.metadata().map(|m| m.len()).unwrap_or(0), "is_dir": false }));
        }
        _ => {
            let mut a = tar::Archive::new(stream_reader(path, kind)?);
            for e in a.entries().map_err(|e| e.to_string())?.take(100_000) {
                let e = e.map_err(|e| format!("TAR no válido: {e}"))?;
                let size = e.header().size().unwrap_or(0);
                total += size;
                entries.push(json!({
                    "name": e.path().map(|p| p.display().to_string()).unwrap_or_default(),
                    "size": size, "compressed": Value::Null, "is_dir": e.header().entry_type().is_dir(),
                    "type": format!("{:?}", e.header().entry_type()),
                    "safe": e.path().ok().and_then(|p| safe_rel(&p)).is_some(),
                }));
            }
        }
    }
    Ok(json!({ "format": kind, "count": entries.len(), "total_size": total, "archive_size": path.metadata().map(|m| m.len()).unwrap_or(0), "entries": entries }))
}

/// Read every entry to the end so CRCs / stream checksums get verified.
pub fn test_archive(path: &Path) -> Result<Value, String> {
    let kind = archive_kind(path).ok_or("No es un archivo comprimido reconocido")?;
    test_archive_as(path, kind)
}

pub fn test_archive_as(path: &Path, kind: &str) -> Result<Value, String> {
    let mut count = 0u64;
    let mut bytes = 0u64;
    let r: Result<(), String> = (|| {
        match kind {
            "zip" => {
                let mut z = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
                for k in 0..z.len() {
                    let mut e = z.by_index(k).map_err(|e| e.to_string())?;
                    bytes += io::copy(&mut e, &mut io::sink()).map_err(|err| format!("{}: {err}", e.name().map(|s| s.to_string()).unwrap_or_default()))?;
                    count += 1;
                }
            }
            "7z" => {
                let mut ar = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty()).map_err(|e| e.to_string())?;
                ar.for_each_entries(|_, r| {
                    bytes += io::copy(r, &mut io::sink())?;
                    count += 1;
                    Ok(true)
                })
                .map_err(|e| e.to_string())?;
            }
            "gz" | "bz2" | "xz" => {
                bytes = io::copy(&mut stream_reader(path, kind)?, &mut io::sink()).map_err(|e| e.to_string())?;
                count = 1;
            }
            _ => {
                let mut a = tar::Archive::new(stream_reader(path, kind)?);
                for e in a.entries().map_err(|e| e.to_string())? {
                    let mut e = e.map_err(|e| e.to_string())?;
                    bytes += io::copy(&mut e, &mut io::sink()).map_err(|e| e.to_string())?;
                    count += 1;
                }
                // Drain the compressor to its end so its trailer checksum is checked.
                io::copy(&mut a.into_inner(), &mut io::sink()).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    Ok(match r {
        Ok(()) => json!({ "ok": count > 0, "format": kind, "entries": count, "bytes": bytes, "error": if count == 0 { "Archivo vacío" } else { "" } }),
        Err(e) => json!({ "ok": false, "format": kind, "entries": count, "bytes": bytes, "error": e }),
    })
}

pub fn test(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let mut results = vec![];
    per_file(req, ctx, |_, input| {
        let r = test_archive(input)?;
        let ok = r["ok"].as_bool() == Some(true);
        results.push(json!({ "path": input.display().to_string(), "result": r.clone() }));
        if ok {
            Ok(())
        } else {
            Err(format!("Dañado: {}", r["error"].as_str().unwrap_or("")))
        }
    })?;
    let bad = results.iter().filter(|r| r["result"]["ok"].as_bool() != Some(true)).count();
    ctx.message(if bad == 0 { format!("{} archivo(s) íntegros", results.len()) } else { format!("{bad} archivo(s) dañados") });
    ctx.result(json!(results));
    Ok(())
}
