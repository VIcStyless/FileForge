//! Synchronous request/response calls shared by the C ABI (`ff_call`) and the CLI.
//! Long work never goes through here: it becomes a job (see [`crate::jobs`]).

use crate::{cloud, config, jobs, ops};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn path_arg(args: &Value, key: &str) -> Result<PathBuf, String> {
    args[key].as_str().filter(|s| !s.is_empty()).map(PathBuf::from).ok_or(format!("Falta '{key}'"))
}

/// Diagnostics for `fileforge doctor` and the app's About panel.
pub fn doctor() -> Value {
    let tool = |p: Option<PathBuf>, arg: &str| -> Value {
        match p {
            Some(p) => {
                let v = std::process::Command::new(&p).arg(arg).stdin(std::process::Stdio::null()).output().ok().map(|o| {
                    let s = String::from_utf8_lossy(if o.stdout.is_empty() { &o.stderr } else { &o.stdout }).to_string();
                    s.lines().next().unwrap_or("").chars().take(90).collect::<String>()
                });
                json!({ "found": true, "path": p.display().to_string(), "version": v })
            }
            None => json!({ "found": false }),
        }
    };
    let data = config::data_dir();
    let writable = std::fs::write(data.join(".probe"), b"ok").and_then(|_| std::fs::remove_file(data.join(".probe"))).is_ok();
    json!({
        "version": crate::VERSION,
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "data_dir": data.display().to_string(), "data_dir_writable": writable,
        "temp_dir": config::temp_root().display().to_string(),
        "ffmpeg": tool(ops::media::ffmpeg(), "-version"),
        "ffprobe": tool(ops::media::ffprobe(), "-version"),
        "libreoffice": tool(ops::docs::soffice(), "--version"),
        "pdftoppm": tool(ops::docs::pdftoppm(), "-v"),
        "pdftotext": tool(ops::docs::pdftotext(), "-v"),
        "cloud": cloud::session_info(),
    })
}

/// Remove FileForge's own temp folders and stale partial files it left behind.
pub fn clean_temp() -> Value {
    let root = config::temp_root();
    let mut removed = 0u64;
    let mut bytes = 0u64;
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let p = e.path();
        let size = if p.is_dir() {
            fn sz(p: &Path) -> u64 {
                std::fs::read_dir(p).map(|r| r.flatten().map(|e| if e.path().is_dir() { sz(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum()).unwrap_or(0)
            }
            sz(&p)
        } else {
            p.metadata().map(|m| m.len()).unwrap_or(0)
        };
        let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
        if ok {
            removed += 1;
            bytes += size;
        }
    }
    json!({ "removed": removed, "bytes": bytes, "dir": root.display().to_string() })
}

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "version" => Ok(json!({ "version": crate::VERSION })),
        "doctor" => Ok(doctor()),
        "formats" => Ok(ops::formats()),
        "detect" => serde_json::to_value(ops::inspect::detect(&path_arg(args, "path")?)?).map_err(|e| e.to_string()),
        "info" => ops::inspect::info(&path_arg(args, "path")?, args["hashes"].as_bool().unwrap_or(false)),
        "targets" => {
            let paths: Vec<PathBuf> = args["paths"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(PathBuf::from)).collect()).unwrap_or_default();
            // Formats every selected file can become.
            let mut common: Option<Vec<String>> = None;
            for p in &paths {
                let t = ops::targets_for(p);
                common = Some(match common {
                    None => t,
                    Some(c) => c.into_iter().filter(|x| t.contains(x)).collect(),
                });
            }
            Ok(json!({ "targets": common.unwrap_or_default() }))
        }
        "route" => {
            let (op, options) = ops::route(&path_arg(args, "path")?, args["to"].as_str().unwrap_or(""))?;
            Ok(json!({ "op": op, "options": options }))
        }
        "archive.list" => ops::archive::list(&path_arg(args, "path")?),
        "archive.test" => ops::archive::test_archive(&path_arg(args, "path")?),
        "hash" => {
            let algos: Vec<String> = args["algorithms"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_else(|| vec!["sha256".into()]);
            let refs: Vec<&str> = algos.iter().map(String::as_str).collect();
            ops::tools::hash_file(&path_arg(args, "path")?, &refs, None)
        }
        "qr" => ops::tools::qr(args),
        "rename.preview" => Ok(json!({ "plan": ops::tools::rename_plan(args)? })),
        "rename.apply" => ops::tools::rename_apply(args),
        "compare" => ops::tools::compare(&path_arg(args, "a")?, &path_arg(args, "b")?),
        "exif" => Ok(ops::inspect::exif(&path_arg(args, "path")?)),
        "history.list" => Ok(json!({ "items": jobs::history_list(args["limit"].as_u64().unwrap_or(500) as usize) })),
        "history.clear" => Ok(json!({ "cleared": jobs::history_clear() })),
        "clean_temp" => Ok(clean_temp()),
        "trash" => {
            let paths: Vec<PathBuf> = args["paths"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(PathBuf::from)).collect()).unwrap_or_default();
            ops::fsops::to_trash(&paths)?;
            Ok(json!({ "trashed": paths.len() }))
        }
        m if m.starts_with("cloud.") => cloud::call(m, args),
        other => Err(format!("Método desconocido: {other}")),
    }
}
