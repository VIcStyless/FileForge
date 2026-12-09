//! Cloud transfer jobs: chunked resumable uploads, resumable downloads and
//! "convert a cloud file" (download → convert locally → upload/save).
//!
//! Uploads go in parts (8 MiB+) straight to object storage through signed URLs.
//! Each finished part is remembered on the server; if a job is paused
//! (cancelled) or the connection drops, running the same upload again asks the
//! server which parts it already has and continues from there. Files are never
//! read fully into memory: one part at a time.

use super::{enc, resolve, Api};
use crate::config;
use crate::ops::{self, Ctx, Request};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

fn resume_file() -> PathBuf {
    config::data_dir().join("uploads-resume.json")
}

fn resume_load() -> serde_json::Map<String, Value> {
    std::fs::read(resume_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn resume_save(m: &serde_json::Map<String, Value>) {
    let _ = std::fs::write(resume_file(), serde_json::to_vec_pretty(m).unwrap_or_default());
}

fn mtime_ms(p: &Path) -> u64 {
    p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn retry<T>(ctx: &Ctx, mut f: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    let mut last = String::new();
    for attempt in 0..4 {
        ctx.check()?;
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if e.starts_with("[auth]") || e.starts_with("[quota]") || e.starts_with("[conflict]") || e.starts_with("[notfound]") => return Err(e),
            Err(e) => {
                last = e;
                std::thread::sleep(std::time::Duration::from_millis(500 * (1 << attempt)));
            }
        }
    }
    Err(last)
}

/// Upload one local file. `base`/`total` place its bytes inside a bigger job.
#[allow(clippy::too_many_arguments)]
pub fn upload_file(api: &Api, path: &Path, parent: Option<&str>, name: Option<&str>, on_conflict: &str, ctx: &Ctx, base: u64, total: u64) -> Result<Value, String> {
    let size = path.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
    let name = name.map(str::to_string).unwrap_or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let mime = ops::inspect::detect(path).map(|d| d.mime).unwrap_or_else(|_| "application/octet-stream".into());
    let key = format!("{}|{}|{}|{}|{}|{}", api.base, path.display(), size, mtime_ms(path), parent.unwrap_or("root"), name);

    // Resume an earlier attempt of exactly this file when the server still has it.
    let mut resume = resume_load();
    let mut done_parts: HashMap<u64, String> = HashMap::new();
    let mut plan: Option<Value> = None;
    if let Some(prev) = resume.get(&key) {
        if let Some(id) = prev["upload_id"].as_str() {
            if let Ok(st) = api.get(&format!("/uploads/{id}")) {
                for p in st["parts_done"].as_array().into_iter().flatten() {
                    if let (Some(n), Some(e)) = (p["part_number"].as_u64(), p["etag"].as_str()) {
                        done_parts.insert(n, e.to_string());
                    }
                }
                plan = Some(prev.clone());
                ctx.message(format!("Reanudando ({} partes ya en el servidor)", done_parts.len()));
            }
        }
    }
    let plan = match plan {
        Some(p) => p,
        None => {
            let r = retry(ctx, || api.post("/uploads", json!({ "parent_id": parent, "name": name, "size": size, "mime": mime, "on_conflict": on_conflict })))?;
            let p = json!({ "upload_id": r["upload_id"], "part_size": r["part_size"], "part_count": r["part_count"], "created_ms": crate::jobs::now_ms() });
            resume.insert(key.clone(), p.clone());
            resume_save(&resume);
            p
        }
    };
    let upload_id = plan["upload_id"].as_str().ok_or("Respuesta de subida no válida")?.to_string();
    let part_size = plan["part_size"].as_u64().unwrap_or(8 << 20).max(1);
    let part_count = plan["part_count"].as_u64().unwrap_or(0);

    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut parts: Vec<Value> = vec![];
    let mut urls: HashMap<u64, String> = HashMap::new();
    let mut sent = 0u64;
    let mut buf = vec![0u8; part_size.min(size.max(1)) as usize];
    for pn in 1..=part_count {
        ctx.check()?;
        let len = part_size.min(size - (pn - 1) * part_size) as usize;
        f.read_exact(&mut buf[..len]).map_err(|e| format!("Lectura: {e}"))?;
        hasher.update(&buf[..len]);
        if let Some(etag) = done_parts.get(&pn) {
            parts.push(json!({ "part_number": pn, "etag": etag }));
            sent += len as u64;
            ctx.bytes(base + sent, total);
            continue;
        }
        if !urls.contains_key(&pn) {
            let batch: Vec<u64> = (pn..=part_count).filter(|n| !done_parts.contains_key(n)).take(32).collect();
            let r = retry(ctx, || api.post(&format!("/uploads/{upload_id}/parts"), json!({ "part_numbers": batch })))?;
            for u in r["urls"].as_array().into_iter().flatten() {
                if let (Some(n), Some(url)) = (u["part_number"].as_u64(), u["url"].as_str()) {
                    urls.insert(n, url.to_string());
                }
            }
        }
        let url = urls.remove(&pn).ok_or("El servidor no devolvió la URL de la parte")?;
        let body = &buf[..len];
        let etag = retry(ctx, || {
            let mut resp = api.agent().put(&url).header("Content-Type", "application/octet-stream").send(body).map_err(|e| format!("[offline] {e}"))?;
            let st = resp.status().as_u16();
            if !(200..300).contains(&st) {
                let t = resp.body_mut().read_to_string().unwrap_or_default();
                return Err(format!("[http {st}] Error subiendo la parte {pn}: {}", t.chars().take(200).collect::<String>()));
            }
            Ok(resp.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or("").to_string())
        })?;
        parts.push(json!({ "part_number": pn, "etag": etag }));
        sent += len as u64;
        ctx.bytes(base + sent, total);
    }
    let sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let node = retry(ctx, || api.post(&format!("/uploads/{upload_id}/complete"), json!({ "parts": parts, "sha256": sha })))?;
    resume.remove(&key);
    resume_save(&resume);
    Ok(node)
}

/// Create (or reuse) a remote folder by name inside `parent`.
pub fn ensure_folder(api: &Api, parent: Option<&str>, name: &str) -> Result<String, String> {
    match api.post("/folders", json!({ "parent_id": parent, "name": name })) {
        Ok(n) => Ok(n["id"].as_str().unwrap_or("").to_string()),
        Err(e) if e.starts_with("[conflict]") => {
            let q = parent.map(|p| p.to_string()).unwrap_or_else(|| "root".into());
            let list = api.get(&format!("/nodes?parent={q}"))?;
            list["items"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|n| n["is_dir"].as_bool() == Some(true) && n["name"].as_str().map(|s| s.eq_ignore_ascii_case(name)).unwrap_or(false))
                .and_then(|n| n["id"].as_str().map(str::to_string))
                .ok_or(e)
        }
        Err(e) => Err(e),
    }
}

/// Download a file node into `dest` (a folder). Resumes `.part` files with Range.
pub fn download_file(api: &Api, node_id: &str, dest_dir: &Path, rename_to: Option<&str>, overwrite: bool, ctx: &Ctx, base: u64, total: u64) -> Result<PathBuf, String> {
    let info = retry(ctx, || api.get(&format!("/nodes/{node_id}/download")))?;
    let name = rename_to.map(str::to_string).unwrap_or_else(|| info["name"].as_str().unwrap_or("archivo").to_string());
    if name.contains('/') || name.contains('\\') || name == ".." {
        return Err("Nombre de archivo no válido".into());
    }
    let size = info["size"].as_u64().unwrap_or(0);
    let expect = info["sha256"].as_str().map(str::to_string);
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let final_path = if overwrite { dest_dir.join(&name) } else { ops::unique_path(&dest_dir.join(&name)) };
    let part = dest_dir.join(format!(".{name}.{}.fileforge-part", &node_id[..8.min(node_id.len())]));
    let mut have = part.metadata().map(|m| m.len()).unwrap_or(0);
    if have > size {
        have = 0;
    }
    let mut hasher = Sha256::new();
    let res = retry(ctx, || {
        // Hash what we already have so the final checksum covers the whole file.
        hasher = Sha256::new();
        let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(&part).map_err(|e| e.to_string())?;
        have = f.metadata().map(|m| m.len()).unwrap_or(0).min(size);
        f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let mut existing = (&mut f).take(have);
        std::io::copy(&mut existing, &mut HashWriter(&mut hasher)).map_err(|e| e.to_string())?;
        if have == size && size > 0 {
            return Ok(());
        }
        // Fresh signed URL on every attempt (they expire after a few minutes).
        let url = api.get(&format!("/nodes/{node_id}/download"))?["url"].as_str().unwrap_or("").to_string();
        let mut req = api.agent().get(&url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut resp = req.call().map_err(|e| format!("[offline] {e}"))?;
        let st = resp.status().as_u16();
        if st == 200 && have > 0 {
            // Server ignored Range: start over.
            f.set_len(0).map_err(|e| e.to_string())?;
            have = 0;
            hasher = Sha256::new();
        } else if !(200..300).contains(&st) {
            return Err(format!("[http {st}] Descarga rechazada"));
        }
        let mut r = resp.body_mut().as_reader();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            ctx.check()?;
            let n = r.read(&mut buf).map_err(|e| format!("[offline] {e}"))?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            hasher.update(&buf[..n]);
            have += n as u64;
            ctx.bytes(base + have, total);
        }
        f.flush().map_err(|e| e.to_string())?;
        if have != size {
            return Err(format!("[offline] Descarga incompleta ({have}/{size} bytes)"));
        }
        Ok(())
    });
    res?;
    let sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(e) = expect.filter(|e| !e.is_empty()) {
        if e != sha {
            let _ = std::fs::remove_file(&part);
            return Err("La suma SHA-256 no coincide: descarga descartada".into());
        }
    }
    if overwrite && final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part, &final_path).map_err(|e| e.to_string())?;
    Ok(final_path)
}

struct HashWriter<'a>(&'a mut Sha256);
impl Write for HashWriter<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn tree_size(p: &Path) -> u64 {
    if p.is_dir() {
        std::fs::read_dir(p).map(|r| r.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0)
    } else {
        p.metadata().map(|m| m.len()).unwrap_or(0)
    }
}

/// `cloud.upload`: local files/folders → remote folder (`parent_id` or `remote_path`).
pub fn upload(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let api = Api::current()?;
    let parent: Option<String> = match req.opt_str("remote_path") {
        Some(p) => resolve(&api, &p)?.and_then(|n| n["id"].as_str().map(str::to_string)),
        None => req.opt_str("parent_id").filter(|p| p != "root" && !p.is_empty()),
    };
    let on_conflict = req.opt_str("on_conflict").unwrap_or_else(|| "rename".into());
    let total: u64 = req.inputs.iter().map(|p| tree_size(p)).sum();
    let mut done = 0u64;
    for input in &req.inputs {
        ctx.check()?;
        let mut stack: Vec<(PathBuf, Option<String>)> = vec![(input.clone(), parent.clone())];
        while let Some((p, par)) = stack.pop() {
            ctx.check()?;
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if p.is_dir() {
                match ensure_folder(&api, par.as_deref(), &name) {
                    Ok(id) => {
                        let mut kids: Vec<PathBuf> = std::fs::read_dir(&p).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
                        kids.sort();
                        for k in kids.into_iter().rev() {
                            stack.push((k, Some(id.clone())));
                        }
                    }
                    Err(e) => ctx.error(&p, e),
                }
                continue;
            }
            ctx.set_current(&p, format!("Subiendo {name}"));
            let size = p.metadata().map(|m| m.len()).unwrap_or(0);
            match upload_file(&api, &p, par.as_deref(), None, &on_conflict, ctx, done, total) {
                Ok(node) => ctx.output_remote(Some(&p), format!("cloud:{}", node["name"].as_str().unwrap_or(&name)), size, node["sha256"].as_str().unwrap_or("").to_string()),
                Err(e) => {
                    if ctx.cancelled() {
                        return Err(e);
                    }
                    if e.starts_with("[auth]") || e.starts_with("[offline]") {
                        return Err(e);
                    }
                    ctx.error(&p, e)
                }
            }
            done += size;
        }
    }
    Ok(())
}

/// `cloud.download`: options.node_ids (or remote_paths) → `output_dir` (folders recursively).
pub fn download(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let api = Api::current()?;
    let dest = req.output_dir.clone().or_else(|| directories::UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf))).ok_or("Falta la carpeta de destino")?;
    let overwrite = req.opt_bool("overwrite");
    let mut nodes: Vec<Value> = vec![];
    for id in req.options["node_ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
        nodes.push(api.get(&format!("/nodes/{id}"))?["node"].clone());
    }
    for p in req.options["remote_paths"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
        match resolve(&api, p)? {
            Some(n) => nodes.push(n),
            None => return Err("Para descargar todo usa la carpeta raíz como destino de sincronización".into()),
        }
    }
    if nodes.is_empty() {
        return Err("No hay nada que descargar".into());
    }
    // Expand folders into (node, relative dir) pairs.
    let mut files: Vec<(Value, PathBuf)> = vec![];
    for n in &nodes {
        if n["is_dir"].as_bool() == Some(true) {
            let id = n["id"].as_str().unwrap_or("");
            let root = PathBuf::from(n["name"].as_str().unwrap_or("carpeta"));
            let tree = api.get(&format!("/nodes/{id}/tree"))?;
            std::fs::create_dir_all(dest.join(&root)).map_err(|e| e.to_string())?;
            for it in tree["items"].as_array().into_iter().flatten() {
                let rel = it["path"].as_str().unwrap_or("");
                let Some(safe) = ops::archive::safe_rel(Path::new(rel)) else { continue };
                if it["is_dir"].as_bool() == Some(true) {
                    std::fs::create_dir_all(dest.join(&root).join(&safe)).map_err(|e| e.to_string())?;
                } else {
                    files.push((it.clone(), root.join(safe.parent().unwrap_or(Path::new("")))));
                }
            }
        } else {
            files.push((n.clone(), PathBuf::new()));
        }
    }
    let total: u64 = files.iter().map(|(n, _)| n["size"].as_u64().unwrap_or(0)).sum();
    let mut done = 0u64;
    for (n, rel) in files {
        ctx.check()?;
        let name = n["name"].as_str().unwrap_or("archivo");
        let fake = PathBuf::from(format!("cloud:{name}"));
        ctx.set_current(&fake, format!("Descargando {name}"));
        let size = n["size"].as_u64().unwrap_or(0);
        match download_file(&api, n["id"].as_str().unwrap_or(""), &dest.join(&rel), None, overwrite, ctx, done, total) {
            Ok(p) => ctx.output(Some(&fake), p, true)?,
            Err(e) => {
                if ctx.cancelled() || e.starts_with("[auth]") {
                    return Err(e);
                }
                ctx.error(&fake, e)
            }
        }
        done += size;
    }
    Ok(())
}

/// `cloud.convert`: options { node_id | remote_path, to, convert: {…}, save: cloud|local|both,
/// parent_id (cloud destination, default: same folder), dest_dir (local) }.
pub fn convert(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let api = Api::current()?;
    let node = match req.opt_str("node_id") {
        Some(id) => api.get(&format!("/nodes/{id}"))?["node"].clone(),
        None => resolve(&api, &req.opt_str("remote_path").ok_or("Falta node_id")?)?.ok_or("Elige un archivo")?,
    };
    if node["is_dir"].as_bool() == Some(true) {
        return Err("Para convertir una carpeta, descárgala o sincronízala primero".into());
    }
    let to = req.opt_str("to").ok_or("Falta el formato de destino")?;
    let save = req.opt_str("save").unwrap_or_else(|| "cloud".into());
    let work = config::temp_dir("cloudconv")?;
    let id = node["id"].as_str().unwrap_or("").to_string();
    let size = node["size"].as_u64().unwrap_or(0);

    ctx.message("Descargando de la nube…");
    let local_in = download_file(&api, &id, &work.path().join("in"), None, true, ctx, 0, size.max(1) * 3)?;
    ctx.check()?;
    let (op, mut opts) = ops::route(&local_in, &to)?;
    if let Some(extra) = req.options.get("convert").and_then(|v| v.as_object()) {
        for (k, v) in extra {
            opts[k] = v.clone();
        }
    }
    ctx.message(format!("Convirtiendo a {to} en este dispositivo…"));
    let sub = Request { op: op.clone(), inputs: vec![local_in.clone()], output_dir: Some(work.path().join("out")), output: None, options: opts };
    sub.validate()?;
    let child = ctx.child(&op);
    ops::execute(&sub, &child)?;
    let st = child.snapshot();
    if st.outputs.is_empty() {
        return Err(st.errors.first().map(|e| e.error.clone()).unwrap_or_else(|| "La conversión no generó archivos".into()));
    }
    ctx.progress(0.66);
    let parent = req.opt_str("parent_id").or_else(|| node["parent_id"].as_str().map(str::to_string));
    let outs: Vec<PathBuf> = st.outputs.iter().map(|o| PathBuf::from(&o.path)).collect();
    let up_total: u64 = outs.iter().map(|p| p.metadata().map(|m| m.len()).unwrap_or(0)).sum();
    let mut up_done = 0u64;
    let fake_in = PathBuf::from(format!("cloud:{}", node["name"].as_str().unwrap_or("")));
    for out in outs {
        ctx.check()?;
        if save == "cloud" || save == "both" {
            ctx.message("Subiendo el resultado a la nube…");
            let n = upload_file(&api, &out, parent.as_deref(), None, "rename", ctx, up_done, up_total)?;
            ctx.output_remote(Some(&fake_in), format!("cloud:{}", n["name"].as_str().unwrap_or("")), n["size"].as_u64().unwrap_or(0), n["sha256"].as_str().unwrap_or("").to_string());
        }
        if save == "local" || save == "both" {
            let dest = req.opt_str("dest_dir").map(PathBuf::from).or_else(|| req.output_dir.clone()).or_else(|| directories::UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf))).ok_or("Falta la carpeta local")?;
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            let target = ops::unique_path(&dest.join(out.file_name().unwrap()));
            std::fs::copy(&out, &target).map_err(|e| e.to_string())?;
            ctx.output(Some(&fake_in), target, true)?;
        }
        up_done += out.metadata().map(|m| m.len()).unwrap_or(0);
    }
    ctx.message(format!("Convertido a {to}"));
    Ok(())
}

pub fn quote(s: &str) -> String {
    enc(s)
}
