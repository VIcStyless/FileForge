//! File-manager operations with progress and cancel: copy, move, delete.
//!
//! Conflicts never overwrite silently: `options.conflict` = rename (default,
//! "name (1).ext") | skip | overwrite. Moves inside one volume are instant
//! renames; across volumes they copy, verify the size and then remove the source.
//! Deletes go to the system trash unless `options.permanent` is true.

use super::{unique_path, Ctx, Request};
use serde_json::json;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

fn tree_size(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|r| r.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn is_inside(child: &Path, parent: &Path) -> bool {
    let c = child.canonicalize().unwrap_or_else(|_| child.to_path_buf());
    let p = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
    c.starts_with(&p)
}

fn copy_file(src: &Path, dst: &Path, ctx: &Ctx, done: &mut u64, total: u64) -> Result<(), String> {
    let tmp = dst.with_file_name(format!(".{}.fileforge-tmp", dst.file_name().unwrap_or_default().to_string_lossy()));
    let res = (|| -> Result<(), String> {
        let mut r = BufReader::with_capacity(1 << 20, File::open(src).map_err(|e| format!("{}: {e}", src.display()))?);
        let mut w = BufWriter::with_capacity(1 << 20, File::create(&tmp).map_err(|e| format!("{}: {e}", dst.display()))?);
        let mut buf = vec![0u8; 1 << 20];
        loop {
            ctx.check()?;
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            *done += n as u64;
            ctx.bytes(*done, total);
        }
        w.flush().map_err(|e| e.to_string())?;
        drop(w);
        if let Ok(m) = std::fs::metadata(src) {
            let _ = std::fs::set_permissions(&tmp, m.permissions());
            if let Ok(t) = m.modified() {
                let _ = File::options().write(true).open(&tmp).and_then(|f| f.set_modified(t));
            }
        }
        std::fs::rename(&tmp, dst).map_err(|e| e.to_string())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

fn copy_tree(src: &Path, dst: &Path, ctx: &Ctx, done: &mut u64, total: u64) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let target = std::fs::read_link(src).map_err(|e| e.to_string())?;
            return std::os::unix::fs::symlink(target, dst).map_err(|e| e.to_string());
        }
        #[cfg(not(unix))]
        return copy_file(src, dst, ctx, done, total);
    }
    if meta.is_dir() {
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        let mut entries: Vec<PathBuf> = std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries {
            ctx.check()?;
            copy_tree(&e, &dst.join(e.file_name().unwrap()), ctx, done, total)?;
        }
        Ok(())
    } else {
        ctx.set_current(src, format!("Copiando {}", src.file_name().unwrap_or_default().to_string_lossy()));
        copy_file(src, dst, ctx, done, total)
    }
}

/// `fs.copy` / `fs.move`: inputs → `output_dir`.
pub fn copy(req: &Request, ctx: &Ctx, mv: bool) -> Result<(), String> {
    let dest_dir = req.output_dir.clone().ok_or("Falta la carpeta de destino")?;
    let conflict = req.opt_str("conflict").unwrap_or_else(|| "rename".into());
    let total: u64 = req.inputs.iter().map(|p| tree_size(p)).sum();
    let mut done = 0u64;
    let n = req.inputs.len();
    for (i, src) in req.inputs.iter().enumerate() {
        ctx.check()?;
        let name = src.file_name().ok_or("Ruta no válida")?;
        let mut dst = dest_dir.join(name);
        if src.is_dir() && is_inside(&dest_dir, src) {
            ctx.error(src, "No se puede copiar o mover una carpeta dentro de sí misma");
            continue;
        }
        if mv && src.parent().map(|p| p == dest_dir.as_path()).unwrap_or(false) {
            continue; // moving onto itself: nothing to do
        }
        if dst.exists() {
            match conflict.as_str() {
                "skip" => {
                    ctx.message(format!("Omitido (ya existe): {}", name.to_string_lossy()));
                    done += tree_size(src);
                    continue;
                }
                "overwrite" if !src.is_dir() && !(dst.is_dir()) => {}
                _ => dst = unique_path(&dst),
            }
        }
        ctx.set_current(src, format!("{}/{}", i + 1, n));
        let res = if mv {
            match std::fs::rename(src, &dst) {
                Ok(()) => {
                    done += tree_size(&dst);
                    ctx.bytes(done, total);
                    Ok(())
                }
                Err(_) => {
                    // Different volume: copy, check, then remove the original.
                    copy_tree(src, &dst, ctx, &mut done, total).and_then(|_| {
                        if tree_size(&dst) != tree_size(src) {
                            return Err("El tamaño copiado no coincide; el original se conserva".into());
                        }
                        if src.is_dir() { std::fs::remove_dir_all(src) } else { std::fs::remove_file(src) }.map_err(|e| e.to_string())
                    })
                }
            }
        } else {
            copy_tree(src, &dst, ctx, &mut done, total)
        };
        match res {
            Ok(()) => {
                let bytes = tree_size(&dst);
                ctx.output_remote(Some(src), dst.display().to_string(), bytes, String::new());
            }
            Err(e) => {
                if ctx.cancelled() {
                    if !mv {
                        let _ = if dst.is_dir() { std::fs::remove_dir_all(&dst) } else { std::fs::remove_file(&dst) };
                    }
                    return Err(e);
                }
                ctx.error(src, e);
            }
        }
    }
    ctx.result(json!({ "bytes": total }));
    Ok(())
}

/// Move to the OS trash (recoverable). Returns false when no trash exists here.
pub fn to_trash(paths: &[PathBuf]) -> Result<(), String> {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    {
        trash::delete_all(paths).map_err(|e| format!("No se pudo enviar a la papelera: {e}"))
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = paths;
        Err("Este sistema no tiene papelera".into())
    }
}

pub fn delete(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let permanent = req.opt_bool("permanent");
    let n = req.inputs.len();
    for (i, p) in req.inputs.iter().enumerate() {
        ctx.check()?;
        ctx.set_current(p, format!("{}/{}", i + 1, n));
        let size = tree_size(p);
        let r = if permanent {
            if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string())
        } else {
            to_trash(std::slice::from_ref(p))
        };
        match r {
            Ok(()) => ctx.output_remote(Some(p), if permanent { "eliminado".into() } else { "papelera".into() }, size, String::new()),
            Err(e) => ctx.error(p, e),
        }
        ctx.file_progress(i, n, 1.0);
    }
    Ok(())
}
