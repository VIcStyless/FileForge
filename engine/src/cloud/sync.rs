//! Folder sync between this device and FileForge Cloud.
//!
//! Three-way comparison per file: the state saved after the last successful
//! sync, the local folder now and the remote tree now.
//!
//! | local            | remote           | action                                   |
//! |------------------|------------------|------------------------------------------|
//! | changed          | unchanged        | upload (new remote version)              |
//! | unchanged        | changed          | download                                 |
//! | changed          | changed          | same bytes → link; else **conflict**     |
//! | deleted          | unchanged        | move remote to cloud trash               |
//! | unchanged        | deleted          | move local to the system trash           |
//! | deleted/changed  | changed/deleted  | keep the surviving change (no data loss) |
//!
//! Conflicts never overwrite: the local copy is renamed
//! `name (conflicto DEVICE AAAA-MM-DD HHMM).ext` and uploaded too, and the remote
//! version is downloaded under the original name. Every finished action is saved
//! immediately, so a paused, cancelled or interrupted sync resumes safely.
//! Modes: `two_way`, `upload` (cloud mirrors this folder), `download`.

use super::jobs::{download_file, ensure_folder, upload_file};
use super::{resolve, Api};
use crate::config;
use crate::ops::{Ctx, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pair {
    pub id: String,
    pub local: String,
    pub remote_id: String,
    pub remote_name: String,
    pub mode: String,
    pub auto: bool,
    pub paused: bool,
    pub excludes: Vec<String>,
    pub last_sync_ms: Option<u64>,
    /// never | syncing | synced | conflicts | error | offline
    pub last_status: String,
    pub last_error: Option<String>,
    pub last_summary: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    size: u64,
    mtime: u64,
    sha256: String,
    remote_id: String,
    version: String,
}

fn dir() -> PathBuf {
    let d = config::data_dir().join("sync");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn pairs() -> Vec<Pair> {
    std::fs::read(dir().join("pairs.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_pairs(p: &[Pair]) -> Result<(), String> {
    let path = dir().join("pairs.json");
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(p).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}

fn update_pair(id: &str, f: impl FnOnce(&mut Pair)) {
    let mut all = pairs();
    if let Some(p) = all.iter_mut().find(|p| p.id == id) {
        f(p);
        let _ = save_pairs(&all);
    }
}

fn load_state(id: &str) -> BTreeMap<String, Entry> {
    std::fs::read(dir().join(format!("{id}.state.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_state(id: &str, s: &BTreeMap<String, Entry>) {
    let path = dir().join(format!("{id}.state.json"));
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec(s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

fn log(pair: &str, action: &str, path: &str, detail: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir().join("log.jsonl")) {
        let _ = writeln!(f, "{}", json!({ "ts": crate::jobs::now_ms(), "pair": pair, "action": action, "path": path, "detail": detail }));
    }
}

fn glob(pat: &str, name: &str) -> bool {
    // '*' only; case-insensitive.
    let (p, n) = (pat.to_lowercase(), name.to_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == n;
    }
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        match n[pos..].find(part) {
            Some(k) if i > 0 || k == 0 => pos += k + part.len(),
            _ => return false,
        }
    }
    parts.last().map(|l| l.is_empty() || n.ends_with(l)).unwrap_or(true)
}

fn ignored(name: &str, excludes: &[String]) -> bool {
    name.starts_with(".fileforge")
        || name.ends_with(".fileforge-tmp")
        || name.ends_with(".fileforge-part")
        || matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".directory")
        || name.starts_with("~$")
        || name.starts_with(".~lock.")
        || excludes.iter().any(|e| glob(e, name))
}

struct Local {
    size: u64,
    mtime: u64,
}

fn scan(root: &Path, excludes: &[String]) -> (BTreeMap<String, Local>, BTreeSet<String>) {
    let mut files = BTreeMap::new();
    let mut dirs = BTreeSet::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((d, rel)) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if ignored(&name, excludes) {
                continue;
            }
            let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    dirs.insert(r.clone());
                    stack.push((e.path(), r));
                }
                Ok(t) if t.is_file() => {
                    if let Ok(m) = e.metadata() {
                        let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                        files.insert(r, Local { size: m.len(), mtime });
                    }
                }
                _ => {}
            }
        }
    }
    (files, dirs)
}

fn conflict_name(rel: &str, device: &str) -> String {
    let p = Path::new(rel);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M");
    let clean: String = device.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == ' ').collect();
    let name = format!("{stem} (conflicto {clean} {stamp}){ext}");
    match p.parent().map(|x| x.to_string_lossy().to_string()).filter(|x| !x.is_empty()) {
        Some(parent) => format!("{parent}/{name}"),
        None => name,
    }
}

struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn lock(id: &str) -> Result<Lock, String> {
    let p = dir().join(format!("{id}.lock"));
    if let Ok(m) = p.metadata() {
        let age = m.modified().ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(0);
        if age < 1800 {
            return Err("Esta carpeta ya se está sincronizando (otra ventana o la CLI)".into());
        }
        let _ = std::fs::remove_file(&p);
    }
    std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(|_| "Sincronización en curso".to_string())?;
    Ok(Lock(p))
}

fn sha(p: &Path) -> Result<String, String> {
    crate::ops::sha256_file(p)
}

#[derive(Default)]
struct Summary {
    uploaded: u64,
    downloaded: u64,
    deleted_remote: u64,
    deleted_local: u64,
    conflicts: u64,
    errors: u64,
    unchanged: u64,
    bytes_up: u64,
    bytes_down: u64,
}

enum Act {
    Up(String),
    Down(String),
    DelRemote(String),
    DelLocal(String),
    Conflict(String),
    Link(String),
    Forget(String),
}

pub fn run_pair(api: &Api, pair: &Pair, ctx: &Ctx) -> Result<Value, String> {
    let _lock = lock(&pair.id)?;
    let root = PathBuf::from(&pair.local);
    if !root.is_dir() {
        return Err(format!("La carpeta local no existe: {}", root.display()));
    }
    let device = super::load().device_name;
    let mode = if pair.mode.is_empty() { "two_way" } else { pair.mode.as_str() };
    ctx.message(format!("{}: comparando…", pair.remote_name));
    let (local, local_dirs) = scan(&root, &pair.excludes);
    let tree = api.get(&format!("/nodes/{}/tree", pair.remote_id))?;
    let mut rdirs: BTreeMap<String, String> = BTreeMap::new();
    let mut remote: BTreeMap<String, Value> = BTreeMap::new();
    for it in tree["items"].as_array().into_iter().flatten() {
        let rel = it["path"].as_str().unwrap_or("").to_string();
        if rel.is_empty() || crate::ops::archive::safe_rel(Path::new(&rel)).is_none() {
            continue;
        }
        if rel.split('/').any(|n| ignored(n, &pair.excludes)) {
            continue;
        }
        if it["is_dir"].as_bool() == Some(true) {
            rdirs.insert(rel, it["id"].as_str().unwrap_or("").to_string());
        } else {
            remote.insert(rel, it.clone());
        }
    }
    let mut state = load_state(&pair.id);
    let mut acts: Vec<Act> = vec![];
    let keys: BTreeSet<String> = local.keys().chain(remote.keys()).chain(state.keys()).cloned().collect();
    let mut sum = Summary::default();
    for k in keys {
        ctx.check()?;
        let s_owned = state.get(&k).cloned();
        let (l, r, s) = (local.get(&k), remote.get(&k), s_owned.as_ref());
        let rver = r.map(|r| r["version_id"].as_str().unwrap_or("").to_string());
        let local_changed = match (l, s) {
            (Some(l), Some(s)) => {
                if l.size == s.size && l.mtime == s.mtime {
                    false
                } else {
                    // Touched but maybe identical: compare content before calling it a change.
                    let h = sha(&root.join(&k)).unwrap_or_default();
                    if h == s.sha256 {
                        if let Some(e) = state.get_mut(&k) {
                            e.mtime = l.mtime;
                        }
                        false
                    } else {
                        true
                    }
                }
            }
            (Some(_), None) => true,
            (None, Some(_)) => true, // deleted
            (None, None) => false,
        };
        let remote_changed = match (&rver, s) {
            (Some(v), Some(s)) => *v != s.version,
            (Some(_), None) => true,
            (None, Some(_)) => true,
            (None, None) => false,
        };
        let act = match (l.is_some(), r.is_some(), s.is_some()) {
            (true, true, false) => {
                let lh = sha(&root.join(&k)).unwrap_or_default();
                if Some(lh.as_str()) == r.unwrap()["sha256"].as_str() { Some(Act::Link(k.clone())) } else { Some(Act::Conflict(k.clone())) }
            }
            (true, false, false) => Some(Act::Up(k.clone())),
            (false, true, false) => Some(Act::Down(k.clone())),
            (false, false, true) => Some(Act::Forget(k.clone())),
            (true, true, true) => match (local_changed, remote_changed) {
                (false, false) => None,
                (true, false) => Some(Act::Up(k.clone())),
                (false, true) => Some(Act::Down(k.clone())),
                (true, true) => {
                    let lh = sha(&root.join(&k)).unwrap_or_default();
                    if Some(lh.as_str()) == r.unwrap()["sha256"].as_str() { Some(Act::Link(k.clone())) } else { Some(Act::Conflict(k.clone())) }
                }
            },
            (false, true, true) => if remote_changed { Some(Act::Down(k.clone())) } else { Some(Act::DelRemote(k.clone())) },
            (true, false, true) => if local_changed { Some(Act::Up(k.clone())) } else { Some(Act::DelLocal(k.clone())) },
            (false, false, false) => None,
        };
        // One-way modes: the source side always wins.
        let act = match (mode, act) {
            ("upload", Some(Act::Down(k))) => if l.is_none() && s.is_some() { Some(Act::DelRemote(k)) } else if l.is_none() { None } else { Some(Act::Up(k)) },
            ("upload", Some(Act::DelLocal(k))) => Some(Act::Up(k)),
            ("upload", Some(Act::Conflict(k))) => Some(Act::Up(k)),
            ("download", Some(Act::Up(k))) => if r.is_none() && s.is_some() { Some(Act::DelLocal(k)) } else if r.is_none() { None } else { Some(Act::Conflict(k)) },
            ("download", Some(Act::DelRemote(k))) => Some(Act::Down(k)),
            (_, a) => a,
        };
        match act {
            Some(a) => acts.push(a),
            None => sum.unchanged += 1,
        }
    }

    // Folder structure first (both directions where allowed).
    let ensure_remote_dir = |rel: &str, rdirs: &mut BTreeMap<String, String>| -> Result<String, String> {
        if rel.is_empty() {
            return Ok(pair.remote_id.clone());
        }
        let mut cur = pair.remote_id.clone();
        let mut acc = String::new();
        for seg in rel.split('/') {
            acc = if acc.is_empty() { seg.to_string() } else { format!("{acc}/{seg}") };
            cur = match rdirs.get(&acc) {
                Some(id) => id.clone(),
                None => {
                    let id = ensure_folder(api, Some(&cur), seg)?;
                    rdirs.insert(acc.clone(), id.clone());
                    id
                }
            };
        }
        Ok(cur)
    };
    if mode != "download" {
        for d in &local_dirs {
            if !rdirs.contains_key(d) {
                if let Err(e) = ensure_remote_dir(d, &mut rdirs) {
                    ctx.error(&root.join(d), e);
                }
            }
        }
    }
    if mode != "upload" {
        for d in rdirs.keys() {
            let _ = std::fs::create_dir_all(root.join(d));
        }
    }

    let total: u64 = acts
        .iter()
        .map(|a| match a {
            Act::Up(k) => local.get(k).map(|l| l.size).unwrap_or(0),
            Act::Down(k) => remote.get(k).and_then(|r| r["size"].as_u64()).unwrap_or(0),
            Act::Conflict(k) => local.get(k).map(|l| l.size).unwrap_or(0) + remote.get(k).and_then(|r| r["size"].as_u64()).unwrap_or(0),
            _ => 0,
        })
        .sum();
    let mut done = 0u64;
    let parent_of = |k: &str| Path::new(k).parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    let n_acts = acts.len();
    for (i, a) in acts.into_iter().enumerate() {
        ctx.check()?;
        let res: Result<(), String> = (|| match &a {
            Act::Up(k) => {
                let p = root.join(k);
                ctx.set_current(&p, format!("↑ {k} ({}/{n_acts})", i + 1));
                let parent = ensure_remote_dir(&parent_of(k), &mut rdirs)?;
                let name = Path::new(k).file_name().unwrap().to_string_lossy().to_string();
                let size = p.metadata().map(|m| m.len()).unwrap_or(0);
                let node = upload_file(api, &p, Some(&parent), Some(&name), "version", ctx, done, total)?;
                let m = p.metadata().map_err(|e| e.to_string())?;
                state.insert(k.clone(), Entry {
                    size: m.len(),
                    mtime: m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0),
                    sha256: node["sha256"].as_str().unwrap_or("").to_string(),
                    remote_id: node["id"].as_str().unwrap_or("").to_string(),
                    version: node["version_id"].as_str().unwrap_or("").to_string(),
                });
                sum.uploaded += 1;
                sum.bytes_up += size;
                done += size;
                log(&pair.id, "upload", k, "");
                Ok(())
            }
            Act::Down(k) => {
                let r = remote.get(k).unwrap();
                let p = root.join(k);
                ctx.set_current(&p, format!("↓ {k} ({}/{n_acts})", i + 1));
                let name = Path::new(k).file_name().unwrap().to_string_lossy().to_string();
                let size = r["size"].as_u64().unwrap_or(0);
                let path = download_file(api, r["id"].as_str().unwrap_or(""), p.parent().unwrap(), Some(&name), true, ctx, done, total)?;
                let m = path.metadata().map_err(|e| e.to_string())?;
                state.insert(k.clone(), Entry {
                    size: m.len(),
                    mtime: m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0),
                    sha256: r["sha256"].as_str().unwrap_or("").to_string(),
                    remote_id: r["id"].as_str().unwrap_or("").to_string(),
                    version: r["version_id"].as_str().unwrap_or("").to_string(),
                });
                sum.downloaded += 1;
                sum.bytes_down += size;
                done += size;
                log(&pair.id, "download", k, "");
                Ok(())
            }
            Act::DelRemote(k) => {
                if let Some(id) = state.get(k).map(|s| s.remote_id.clone()).filter(|s| !s.is_empty()) {
                    match api.delete(&format!("/nodes/{id}")) {
                        Ok(_) => {}
                        Err(e) if e.starts_with("[notfound]") => {}
                        Err(e) => return Err(e),
                    }
                }
                state.remove(k);
                sum.deleted_remote += 1;
                log(&pair.id, "delete_remote", k, "a la papelera de la nube");
                Ok(())
            }
            Act::DelLocal(k) => {
                let p = root.join(k);
                if p.exists() {
                    if crate::ops::fsops::to_trash(std::slice::from_ref(&p)).is_err() {
                        std::fs::remove_file(&p).map_err(|e| e.to_string())?;
                    }
                }
                state.remove(k);
                sum.deleted_local += 1;
                log(&pair.id, "delete_local", k, "a la papelera del sistema");
                Ok(())
            }
            Act::Link(k) => {
                let (l, r) = (local.get(k).unwrap(), remote.get(k).unwrap());
                state.insert(k.clone(), Entry {
                    size: l.size,
                    mtime: l.mtime,
                    sha256: r["sha256"].as_str().unwrap_or("").to_string(),
                    remote_id: r["id"].as_str().unwrap_or("").to_string(),
                    version: r["version_id"].as_str().unwrap_or("").to_string(),
                });
                sum.unchanged += 1;
                Ok(())
            }
            Act::Forget(k) => {
                state.remove(k);
                Ok(())
            }
            Act::Conflict(k) => {
                let p = root.join(k);
                let r = remote.get(k).unwrap();
                let cname = conflict_name(k, &device);
                let cpath = crate::ops::unique_path(&root.join(&cname));
                ctx.set_current(&p, format!("⚠ conflicto: {k}"));
                std::fs::rename(&p, &cpath).map_err(|e| e.to_string())?;
                // 1) keep this device's version as a separate file (local + cloud)
                let parent = ensure_remote_dir(&parent_of(k), &mut rdirs)?;
                let cfile = cpath.file_name().unwrap().to_string_lossy().to_string();
                let up = upload_file(api, &cpath, Some(&parent), Some(&cfile), "rename", ctx, done, total)?;
                let crel = cpath.strip_prefix(&root).map(|x| x.to_string_lossy().replace('\\', "/")).unwrap_or(cname.clone());
                let cm = cpath.metadata().map_err(|e| e.to_string())?;
                state.insert(crel, Entry {
                    size: cm.len(),
                    mtime: cm.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0),
                    sha256: up["sha256"].as_str().unwrap_or("").to_string(),
                    remote_id: up["id"].as_str().unwrap_or("").to_string(),
                    version: up["version_id"].as_str().unwrap_or("").to_string(),
                });
                // 2) the cloud's version takes the original name
                let name = Path::new(k).file_name().unwrap().to_string_lossy().to_string();
                let path = download_file(api, r["id"].as_str().unwrap_or(""), p.parent().unwrap(), Some(&name), true, ctx, done, total)?;
                let m = path.metadata().map_err(|e| e.to_string())?;
                state.insert(k.clone(), Entry {
                    size: m.len(),
                    mtime: m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0),
                    sha256: r["sha256"].as_str().unwrap_or("").to_string(),
                    remote_id: r["id"].as_str().unwrap_or("").to_string(),
                    version: r["version_id"].as_str().unwrap_or("").to_string(),
                });
                sum.conflicts += 1;
                log(&pair.id, "conflict", k, &format!("copia local conservada como {cfile}"));
                Ok(())
            }
        })();
        if let Err(e) = res {
            if ctx.cancelled() {
                save_state(&pair.id, &state);
                return Err(e);
            }
            if e.starts_with("[offline]") || e.starts_with("[auth]") {
                save_state(&pair.id, &state);
                return Err(e);
            }
            let path = match &a {
                Act::Up(k) | Act::Down(k) | Act::DelRemote(k) | Act::DelLocal(k) | Act::Conflict(k) | Act::Link(k) | Act::Forget(k) => k.clone(),
            };
            log(&pair.id, "error", &path, &e);
            ctx.error(&root.join(&path), e);
            sum.errors += 1;
        }
        save_state(&pair.id, &state);
    }
    save_state(&pair.id, &state);
    Ok(json!({
        "uploaded": sum.uploaded, "downloaded": sum.downloaded, "deleted_remote": sum.deleted_remote,
        "deleted_local": sum.deleted_local, "conflicts": sum.conflicts, "errors": sum.errors,
        "unchanged": sum.unchanged, "bytes_up": sum.bytes_up, "bytes_down": sum.bytes_down,
    }))
}

/// `cloud.sync` job: one pair (`options.pair_id`) or every active pair.
pub fn job(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let api = Api::current()?;
    let only = req.opt_str("pair_id");
    let list: Vec<Pair> = pairs().into_iter().filter(|p| only.as_deref().map(|o| o == p.id).unwrap_or(!p.paused)).collect();
    if list.is_empty() {
        return Err("No hay carpetas configuradas para sincronizar".into());
    }
    let mut results = vec![];
    for p in &list {
        ctx.check()?;
        update_pair(&p.id, |x| x.last_status = "syncing".into());
        let r = run_pair(&api, p, ctx);
        let (status, err, summary) = match &r {
            Ok(s) if s["conflicts"].as_u64().unwrap_or(0) > 0 => ("conflicts", None, s.clone()),
            Ok(s) if s["errors"].as_u64().unwrap_or(0) > 0 => ("error", Some("Algunos archivos fallaron".to_string()), s.clone()),
            Ok(s) => ("synced", None, s.clone()),
            Err(e) if ctx.cancelled() => ("paused", Some(e.clone()), Value::Null),
            Err(e) if e.starts_with("[offline]") => ("offline", Some(e.clone()), Value::Null),
            Err(e) => ("error", Some(e.clone()), Value::Null),
        };
        update_pair(&p.id, |x| {
            x.last_status = status.into();
            x.last_error = err.clone();
            if !summary.is_null() {
                x.last_summary = summary.clone();
                x.last_sync_ms = Some(crate::jobs::now_ms());
            }
        });
        results.push(json!({ "pair": p.id, "name": p.remote_name, "status": status, "summary": summary, "error": err }));
        if let Some(s) = summary.as_object() {
            let moved = ["uploaded", "downloaded", "deleted_remote", "deleted_local", "conflicts"].iter().map(|k| s.get(*k).and_then(|v| v.as_u64()).unwrap_or(0)).sum::<u64>();
            if moved > 0 {
                ctx.output_remote(None, format!("sync:{}", p.remote_name), s.get("bytes_up").and_then(|v| v.as_u64()).unwrap_or(0) + s.get("bytes_down").and_then(|v| v.as_u64()).unwrap_or(0), String::new());
            }
        }
        if let Err(e) = r {
            if ctx.cancelled() {
                return Err(e);
            }
            ctx.error(Path::new(&p.local), e);
        }
    }
    ctx.result(json!(results));
    let changed = results.iter().filter(|r| r["summary"].is_object()).count();
    ctx.message(format!("{changed}/{} carpeta(s) sincronizadas", results.len()));
    Ok(())
}

pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    match method {
        "cloud.sync.pairs" => Ok(json!({ "pairs": pairs() })),
        "cloud.sync.add" => {
            let api = Api::current()?;
            let local = args["local"].as_str().ok_or("Falta la carpeta local")?;
            let lp = PathBuf::from(local);
            if !lp.is_dir() {
                return Err(format!("No existe la carpeta {local}"));
            }
            let remote = match args["remote_id"].as_str().filter(|s| !s.is_empty()) {
                Some(id) => api.get(&format!("/nodes/{id}"))?["node"].clone(),
                None => {
                    let path = args["remote_path"].as_str().map(str::to_string).unwrap_or_else(|| format!("/{}", lp.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or("Sync".into())));
                    match resolve(&api, &path) {
                        Ok(Some(n)) => n,
                        Ok(None) => return Err("Elige una carpeta, no la raíz".into()),
                        Err(_) => {
                            // mkdir -p
                            let mut parent: Option<String> = None;
                            for seg in path.split('/').filter(|s| !s.is_empty()) {
                                parent = Some(ensure_folder(&api, parent.as_deref(), seg)?);
                            }
                            api.get(&format!("/nodes/{}", parent.ok_or("Ruta remota vacía")?))?["node"].clone()
                        }
                    }
                }
            };
            if remote["is_dir"].as_bool() != Some(true) {
                return Err("El destino en la nube debe ser una carpeta".into());
            }
            let mut all = pairs();
            let canon = lp.canonicalize().unwrap_or(lp.clone()).display().to_string();
            if all.iter().any(|p| p.local == canon && p.remote_id == remote["id"].as_str().unwrap_or("")) {
                return Err("Esa pareja de carpetas ya existe".into());
            }
            let pair = Pair {
                id: format!("p{}", crate::jobs::now_ms()),
                local: canon,
                remote_id: remote["id"].as_str().unwrap_or("").into(),
                remote_name: remote["name"].as_str().unwrap_or("").into(),
                mode: args["mode"].as_str().unwrap_or("two_way").into(),
                auto: args["auto"].as_bool().unwrap_or(false),
                paused: false,
                excludes: args["excludes"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                last_sync_ms: None,
                last_status: "never".into(),
                last_error: None,
                last_summary: Value::Null,
            };
            all.push(pair.clone());
            save_pairs(&all)?;
            Ok(serde_json::to_value(pair).unwrap())
        }
        "cloud.sync.remove" => {
            let id = args["id"].as_str().ok_or("Falta id")?;
            let mut all = pairs();
            all.retain(|p| p.id != id);
            save_pairs(&all)?;
            let _ = std::fs::remove_file(dir().join(format!("{id}.state.json")));
            Ok(json!({ "pairs": all }))
        }
        "cloud.sync.update" => {
            let id = args["id"].as_str().ok_or("Falta id")?;
            let mut found = false;
            update_pair(id, |p| {
                found = true;
                if let Some(v) = args["auto"].as_bool() {
                    p.auto = v;
                }
                if let Some(v) = args["paused"].as_bool() {
                    p.paused = v;
                }
                if let Some(v) = args["mode"].as_str() {
                    p.mode = v.into();
                }
                if let Some(v) = args["excludes"].as_array() {
                    p.excludes = v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
                }
            });
            if !found {
                return Err("No existe esa carpeta sincronizada".into());
            }
            Ok(json!({ "pairs": pairs() }))
        }
        "cloud.sync.log" => {
            let limit = args["limit"].as_u64().unwrap_or(200) as usize;
            let all = std::fs::read_to_string(dir().join("log.jsonl")).unwrap_or_default();
            Ok(json!({ "items": all.lines().rev().take(limit).filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect::<Vec<_>>() }))
        }
        other => Err(format!("Método desconocido: {other}")),
    }
}
