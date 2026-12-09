//! Utility tools: hashes and checksum verification, QR codes, bulk rename,
//! file/folder comparison, folder size analysis and metadata removal.

use super::{per_file, unique_path, Ctx, Request, TempOutput};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const HASHES: &[&str] = &["md5", "sha1", "sha256", "sha512", "blake3", "crc32"];

enum Hasher {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha512(sha2::Sha512),
    Blake3(Box<blake3::Hasher>),
    Crc32(crc32fast::Hasher),
}

impl Hasher {
    fn new(name: &str) -> Option<Hasher> {
        use sha2::Digest;
        Some(match name {
            "md5" => Hasher::Md5(md5::Md5::new()),
            "sha1" => Hasher::Sha1(sha1::Sha1::new()),
            "sha256" => Hasher::Sha256(sha2::Sha256::new()),
            "sha512" => Hasher::Sha512(sha2::Sha512::new()),
            "blake3" => Hasher::Blake3(Box::new(blake3::Hasher::new())),
            "crc32" => Hasher::Crc32(crc32fast::Hasher::new()),
            _ => return None,
        })
    }
    fn update(&mut self, b: &[u8]) {
        use sha2::Digest;
        match self {
            Hasher::Md5(h) => h.update(b),
            Hasher::Sha1(h) => h.update(b),
            Hasher::Sha256(h) => h.update(b),
            Hasher::Sha512(h) => h.update(b),
            Hasher::Blake3(h) => {
                h.update(b);
            }
            Hasher::Crc32(h) => h.update(b),
        }
    }
    fn hex(self) -> String {
        use sha2::Digest;
        let bytes: Vec<u8> = match self {
            Hasher::Md5(h) => h.finalize().to_vec(),
            Hasher::Sha1(h) => h.finalize().to_vec(),
            Hasher::Sha256(h) => h.finalize().to_vec(),
            Hasher::Sha512(h) => h.finalize().to_vec(),
            Hasher::Blake3(h) => h.finalize().as_bytes().to_vec(),
            Hasher::Crc32(h) => h.finalize().to_be_bytes().to_vec(),
        };
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Stream a file once through several hashers. `progress(done)` is called per chunk.
pub fn hash_file(path: &Path, algos: &[&str], mut progress: Option<&mut dyn FnMut(u64) -> bool>) -> Result<Value, String> {
    let mut hs: Vec<(String, Hasher)> = algos.iter().filter_map(|a| Hasher::new(a).map(|h| (a.to_string(), h))).collect();
    if hs.is_empty() {
        return Err(format!("Algoritmos válidos: {}", HASHES.join(", ")));
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        for (_, h) in hs.iter_mut() {
            h.update(&buf[..n]);
        }
        done += n as u64;
        if let Some(p) = progress.as_mut() {
            if !p(done) {
                return Err("cancelado".into());
            }
        }
    }
    let mut m = serde_json::Map::new();
    for (name, h) in hs.drain(..) {
        m.insert(name, json!(h.hex()));
    }
    Ok(Value::Object(m))
}

fn files_under(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack: Vec<PathBuf> = inputs.iter().rev().cloned().collect();
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            v.sort();
            stack.extend(v.into_iter().rev());
        } else if p.is_file() {
            out.push(p);
        }
    }
    out
}

/// `tools.hash`: hashes of every input (folders recursively). Option `write_sums`
/// also writes a `SHA256SUMS`-style file next to the first input.
pub fn hash_job(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let algos: Vec<String> = req.options.get("algorithms").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_lowercase)).collect()).unwrap_or_else(|| vec!["sha256".into()]);
    let algos_ref: Vec<&str> = algos.iter().map(String::as_str).collect();
    let files = files_under(&req.inputs);
    let total: u64 = files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
    let mut base = 0u64;
    let mut results = vec![];
    for f in &files {
        ctx.check()?;
        ctx.set_current(f, format!("Calculando {}", algos.join(", ")));
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        let mut cb = |d: u64| {
            ctx.bytes(base + d, total);
            !ctx.cancelled()
        };
        match hash_file(f, &algos_ref, Some(&mut cb)) {
            Ok(h) => results.push(json!({ "path": f.display().to_string(), "size": size, "hashes": h })),
            Err(e) => {
                ctx.check()?;
                ctx.error(f, e)
            }
        }
        base += size;
    }
    if req.opt_bool("write_sums") && !results.is_empty() {
        let algo = algos[0].clone();
        let dir = req.output_dir.clone().unwrap_or_else(|| req.inputs[0].parent().unwrap_or(Path::new(".")).to_path_buf());
        let target = dir.join(format!("{}SUMS", algo.to_uppercase()));
        let mut s = String::new();
        for r in &results {
            let p = PathBuf::from(r["path"].as_str().unwrap());
            let rel = p.strip_prefix(&dir).map(|x| x.to_path_buf()).unwrap_or(p.clone());
            s += &format!("{}  {}\n", r["hashes"][&algo].as_str().unwrap_or(""), rel.display().to_string().replace('\\', "/"));
        }
        let out = TempOutput::new(unique_path(&target));
        std::fs::write(&out.tmp, s).map_err(|e| e.to_string())?;
        let path = out.commit()?;
        ctx.output(None, path, true)?;
    }
    ctx.result(json!({ "algorithms": algos, "files": results }));
    ctx.message(format!("{} archivo(s) analizados", files.len()));
    Ok(())
}

/// `tools.verify`: either `options.expected` (+ `algorithm`) for one input, or a
/// checksum file (`SHA256SUMS`, `*.sha256`, `*.md5`…) as input.
pub fn verify_job(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let mut checks: Vec<(PathBuf, String, String)> = vec![]; // (file, algo, expected)
    if let Some(exp) = req.opt_str("expected") {
        let exp = exp.trim().to_lowercase();
        let algo = req.opt_str("algorithm").unwrap_or_else(|| match exp.len() {
            8 => "crc32".into(),
            32 => "md5".into(),
            40 => "sha1".into(),
            128 => "sha512".into(),
            _ => "sha256".into(),
        });
        let f = req.inputs.first().ok_or("Falta el archivo a verificar")?;
        checks.push((f.clone(), algo, exp));
    } else {
        for sums in &req.inputs {
            let text = std::fs::read_to_string(sums).map_err(|e| e.to_string())?;
            let name = sums.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let dir = sums.parent().unwrap_or(Path::new("."));
            for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
                let Some((h, f)) = line.split_once(char::is_whitespace) else { continue };
                let h = h.trim().to_lowercase();
                let f = f.trim().trim_start_matches('*');
                let algo = if name.contains("md5") {
                    "md5"
                } else if name.contains("sha1") {
                    "sha1"
                } else if name.contains("sha512") {
                    "sha512"
                } else if name.contains("b3") || name.contains("blake3") {
                    "blake3"
                } else {
                    match h.len() {
                        32 => "md5",
                        40 => "sha1",
                        128 => "sha512",
                        _ => "sha256",
                    }
                };
                checks.push((dir.join(f), algo.to_string(), h));
            }
        }
    }
    if checks.is_empty() {
        return Err("No hay sumas que verificar".into());
    }
    let total: u64 = checks.iter().filter_map(|c| c.0.metadata().ok()).map(|m| m.len()).sum();
    let (mut base, mut ok, mut bad) = (0u64, 0, 0);
    let mut rows = vec![];
    for (f, algo, exp) in &checks {
        ctx.check()?;
        ctx.set_current(f, format!("Verificando {algo}"));
        let mut cb = |d: u64| {
            ctx.bytes(base + d, total);
            !ctx.cancelled()
        };
        let got = hash_file(f, &[algo.as_str()], Some(&mut cb)).map(|v| v[algo.as_str()].as_str().unwrap_or("").to_string());
        let (status, actual) = match got {
            Ok(a) if &a == exp => {
                ok += 1;
                ("ok", a)
            }
            Ok(a) => {
                bad += 1;
                ctx.error(f, format!("{algo} no coincide"));
                ("mismatch", a)
            }
            Err(e) => {
                ctx.check()?;
                bad += 1;
                ctx.error(f, e.clone());
                ("missing", String::new())
            }
        };
        rows.push(json!({ "path": f.display().to_string(), "algorithm": algo, "expected": exp, "actual": actual, "status": status }));
        base += f.metadata().map(|m| m.len()).unwrap_or(0);
    }
    ctx.result(json!({ "ok": ok, "failed": bad, "checks": rows }));
    ctx.message(if bad == 0 { format!("{ok} archivo(s) íntegros") } else { format!("{bad} archivo(s) con errores") });
    Ok(())
}

// ------------------------------------------------------------------- QR ----

/// QR code as PNG (base64) and SVG. Options: text, size (px), margin (modules), ecc (L/M/Q/H), fg/bg (#rrggbb).
pub fn qr(args: &Value) -> Result<Value, String> {
    let text = args["text"].as_str().filter(|t| !t.is_empty()).ok_or("Falta el texto del QR")?;
    let ecc = match args["ecc"].as_str().unwrap_or("M") {
        "L" => qrcode::EcLevel::L,
        "Q" => qrcode::EcLevel::Q,
        "H" => qrcode::EcLevel::H,
        _ => qrcode::EcLevel::M,
    };
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), ecc).map_err(|e| format!("No cabe en un QR: {e}"))?;
    let w = code.width();
    let colors = code.to_colors();
    let margin = args["margin"].as_u64().unwrap_or(4) as usize;
    let size = args["size"].as_u64().unwrap_or(512).clamp(64, 4096) as usize;
    let parse = |s: Option<&str>, d: [u8; 3]| -> [u8; 3] {
        s.and_then(|s| {
            let s = s.trim_start_matches('#');
            (s.len() == 6).then(|| [u8::from_str_radix(&s[0..2], 16).ok(), u8::from_str_radix(&s[2..4], 16).ok(), u8::from_str_radix(&s[4..6], 16).ok()])
        })
        .and_then(|c| Some([c[0]?, c[1]?, c[2]?]))
        .unwrap_or(d)
    };
    let fg = parse(args["fg"].as_str(), [0, 0, 0]);
    let bg = parse(args["bg"].as_str(), [255, 255, 255]);
    let modules = w + 2 * margin;
    let scale = (size / modules).max(1);
    let px = modules * scale;
    let mut img = image::RgbImage::from_pixel(px as u32, px as u32, image::Rgb(bg));
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {modules} {modules}\" shape-rendering=\"crispEdges\"><rect width=\"100%\" height=\"100%\" fill=\"#{:02x}{:02x}{:02x}\"/><path fill=\"#{:02x}{:02x}{:02x}\" d=\"", bg[0], bg[1], bg[2], fg[0], fg[1], fg[2]);
    for y in 0..w {
        for x in 0..w {
            if colors[y * w + x] == qrcode::Color::Dark {
                svg += &format!("M{} {}h1v1h-1z", x + margin, y + margin);
                for dy in 0..scale {
                    for dx in 0..scale {
                        img.put_pixel(((x + margin) * scale + dx) as u32, ((y + margin) * scale + dy) as u32, image::Rgb(fg));
                    }
                }
            }
        }
    }
    svg += "\"/></svg>";
    let mut png = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(img).write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let png = png.into_inner();
    let mut out = json!({ "modules": w, "pixels": px, "png_base64": base64::engine::general_purpose::STANDARD.encode(&png), "svg": svg });
    if let Some(dest) = args["save"].as_str().filter(|s| !s.is_empty()) {
        let dest = unique_path(Path::new(dest));
        if dest.extension().map(|e| e.eq_ignore_ascii_case("svg")).unwrap_or(false) {
            std::fs::write(&dest, out["svg"].as_str().unwrap()).map_err(|e| e.to_string())?;
        } else {
            std::fs::write(&dest, &png).map_err(|e| e.to_string())?;
        }
        out["saved"] = json!(dest.display().to_string());
    }
    Ok(out)
}

// ---------------------------------------------------------- bulk rename ----

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compute new names. Options: find, replace, regex (bool), case (lower|upper|title),
/// template (tokens {name} {ext} {n} {date}), start, pad, keep_ext (default true).
pub fn rename_plan(args: &Value) -> Result<Vec<Value>, String> {
    let paths: Vec<PathBuf> = args["paths"].as_array().ok_or("Falta paths")?.iter().filter_map(|p| p.as_str().map(PathBuf::from)).collect();
    let find = args["find"].as_str().unwrap_or("");
    let replace = args["replace"].as_str().unwrap_or("");
    let re = if args["regex"].as_bool().unwrap_or(false) && !find.is_empty() {
        Some(regex::Regex::new(find).map_err(|e| format!("Expresión regular no válida: {e}"))?)
    } else {
        None
    };
    let template = args["template"].as_str().unwrap_or("");
    let start = args["start"].as_u64().unwrap_or(1);
    let pad = args["pad"].as_u64().unwrap_or(2) as usize;
    let case = args["case"].as_str().unwrap_or("");
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut taken: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let sources: std::collections::HashSet<PathBuf> = paths.iter().cloned().collect();
    let mut out = vec![];
    for (i, p) in paths.iter().enumerate() {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let ext = p.extension().map(|s| s.to_string_lossy().to_string());
        let mut name = if let Some(re) = &re {
            re.replace_all(&stem, replace).to_string()
        } else if !find.is_empty() {
            stem.replace(find, replace)
        } else {
            stem.clone()
        };
        if !template.is_empty() {
            let n = format!("{:0pad$}", start + i as u64, pad = pad);
            name = template.replace("{name}", &name).replace("{n}", &n).replace("{date}", &date).replace("{ext}", ext.as_deref().unwrap_or(""));
        }
        name = match case {
            "lower" => name.to_lowercase(),
            "upper" => name.to_uppercase(),
            "title" => title_case(&name),
            _ => name,
        };
        let new_name = match &ext {
            Some(e) if !template.contains("{ext}") => format!("{name}.{e}"),
            _ => name.clone(),
        };
        let invalid = new_name.is_empty() || new_name.contains('/') || new_name.contains('\\') || new_name == "." || new_name == "..";
        let target = p.with_file_name(&new_name);
        let conflict = invalid || taken.contains(&target) || (target.exists() && !sources.contains(&target) && target != *p);
        taken.insert(target.clone());
        out.push(json!({ "from": p.display().to_string(), "to": target.display().to_string(), "name": new_name, "changed": target != *p, "conflict": conflict }));
    }
    Ok(out)
}

/// Apply a plan in two phases (temp names first) so swaps like a↔b work.
pub fn rename_apply(args: &Value) -> Result<Value, String> {
    let plan = rename_plan(args)?;
    if let Some(c) = plan.iter().find(|p| p["conflict"].as_bool() == Some(true)) {
        return Err(format!("Conflicto de nombres: {}", c["name"].as_str().unwrap_or("")));
    }
    let moves: Vec<(PathBuf, PathBuf)> = plan.iter().filter(|p| p["changed"].as_bool() == Some(true)).map(|p| (PathBuf::from(p["from"].as_str().unwrap()), PathBuf::from(p["to"].as_str().unwrap()))).collect();
    let mut temps = vec![];
    for (i, (from, _)) in moves.iter().enumerate() {
        let tmp = from.with_file_name(format!(".fileforge-rename-{}-{i}", std::process::id()));
        std::fs::rename(from, &tmp).map_err(|e| format!("{}: {e}", from.display()))?;
        temps.push(tmp);
    }
    for ((_, to), tmp) in moves.iter().zip(&temps) {
        std::fs::rename(tmp, to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(json!({ "renamed": moves.len(), "plan": plan }))
}

// -------------------------------------------------------------- compare ----

pub fn compare(a: &Path, b: &Path) -> Result<Value, String> {
    if a.is_dir() && b.is_dir() {
        let list = |root: &Path| -> BTreeMap<String, u64> {
            files_under(&[root.to_path_buf()])
                .into_iter()
                .filter_map(|p| {
                    let rel = p.strip_prefix(root).ok()?.display().to_string().replace('\\', "/");
                    Some((rel, p.metadata().map(|m| m.len()).unwrap_or(0)))
                })
                .collect()
        };
        let (la, lb) = (list(a), list(b));
        let only_a: Vec<&String> = la.keys().filter(|k| !lb.contains_key(*k)).collect();
        let only_b: Vec<&String> = lb.keys().filter(|k| !la.contains_key(*k)).collect();
        let mut different = vec![];
        let mut same = 0;
        for (k, sa) in &la {
            if let Some(sb) = lb.get(k) {
                let eq = sa == sb && hash_file(&a.join(k), &["blake3"], None).ok() == hash_file(&b.join(k), &["blake3"], None).ok();
                if eq {
                    same += 1;
                } else {
                    different.push(k.clone());
                }
            }
        }
        return Ok(json!({ "kind": "folders", "identical": only_a.is_empty() && only_b.is_empty() && different.is_empty(), "only_a": only_a, "only_b": only_b, "different": different, "same": same }));
    }
    if !a.is_file() || !b.is_file() {
        return Err("Compara dos archivos o dos carpetas".into());
    }
    let (sa, sb) = (a.metadata().map(|m| m.len()).unwrap_or(0), b.metadata().map(|m| m.len()).unwrap_or(0));
    let ha = hash_file(a, &["sha256"], None)?["sha256"].as_str().unwrap_or("").to_string();
    let hb = hash_file(b, &["sha256"], None)?["sha256"].as_str().unwrap_or("").to_string();
    let mut v = json!({ "kind": "files", "identical": ha == hb, "size_a": sa, "size_b": sb, "sha256_a": ha, "sha256_b": hb });
    if ha != hb && sa < 4 << 20 && sb < 4 << 20 {
        if let (Ok(ta), Ok(tb)) = (std::fs::read_to_string(a), std::fs::read_to_string(b)) {
            let diff = similar::TextDiff::from_lines(&ta, &tb);
            v["similarity"] = json!((diff.ratio() * 1000.0).round() / 10.0);
            let unified = diff.unified_diff().context_radius(3).header(&a.display().to_string(), &b.display().to_string()).to_string();
            v["diff"] = json!(unified.lines().take(2000).collect::<Vec<_>>().join("\n"));
        }
    }
    Ok(v)
}

// ------------------------------------------------------- size analysis ----

pub fn du_job(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let (mut files, mut dirs, mut bytes) = (0u64, 0u64, 0u64);
    let mut by_ext: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut largest: Vec<(u64, String)> = vec![];
    let mut children: BTreeMap<String, u64> = BTreeMap::new();
    for root in &req.inputs {
        let mut stack = vec![(root.clone(), None::<String>)];
        while let Some((d, top)) = stack.pop() {
            ctx.check()?;
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let Ok(t) = e.file_type() else { continue };
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                let top = top.clone().unwrap_or_else(|| name.clone());
                if t.is_dir() {
                    dirs += 1;
                    stack.push((p, Some(top)));
                } else if t.is_file() {
                    let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                    files += 1;
                    bytes += len;
                    let ext = p.extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_else(|| "(sin extensión)".into());
                    let x = by_ext.entry(ext).or_default();
                    x.0 += len;
                    x.1 += 1;
                    *children.entry(top).or_default() += len;
                    if largest.len() < 25 || len > largest.last().map(|l| l.0).unwrap_or(0) {
                        largest.push((len, p.display().to_string()));
                        largest.sort_by(|a, b| b.0.cmp(&a.0));
                        largest.truncate(25);
                    }
                    if files % 500 == 0 {
                        ctx.message(format!("{files} archivos · {}", crate::ops::tools::human(bytes)));
                    }
                }
            }
        }
    }
    let mut exts: Vec<_> = by_ext.into_iter().map(|(k, (b, c))| json!({ "ext": k, "bytes": b, "count": c })).collect();
    exts.sort_by(|a, b| b["bytes"].as_u64().cmp(&a["bytes"].as_u64()));
    exts.truncate(30);
    let mut kids: Vec<_> = children.into_iter().map(|(k, b)| json!({ "name": k, "bytes": b })).collect();
    kids.sort_by(|a, b| b["bytes"].as_u64().cmp(&a["bytes"].as_u64()));
    kids.truncate(40);
    ctx.result(json!({
        "files": files, "folders": dirs, "bytes": bytes, "by_extension": exts, "children": kids,
        "largest": largest.iter().map(|(b, p)| json!({ "path": p, "bytes": b })).collect::<Vec<_>>(),
    }));
    ctx.message(format!("{files} archivos, {dirs} carpetas, {}", human(bytes)));
    Ok(())
}

pub fn human(b: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", units[i]) }
}

// ------------------------------------------------------ strip metadata ----

/// JPEG: drop APP1 (EXIF/XMP), APP13 (IPTC/Photoshop) and COM segments, losslessly.
pub fn strip_jpeg(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("No es un JPEG".into());
    }
    let mut out = vec![0xFF, 0xD8];
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return Err("JPEG corrupto".into());
        }
        let marker = data[i + 1];
        if marker == 0xD9 {
            out.extend_from_slice(&data[i..i + 2]);
            return Ok(out);
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            out.extend_from_slice(&data[i..i + 2]);
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        let end = i + 2 + len;
        if end > data.len() {
            return Err("JPEG truncado".into());
        }
        if marker == 0xDA {
            out.extend_from_slice(&data[i..]); // start of scan: copy the rest verbatim
            return Ok(out);
        }
        let drop = marker == 0xE1 || marker == 0xED || marker == 0xFE || (0xE3..=0xEC).contains(&marker);
        if !drop {
            out.extend_from_slice(&data[i..end]);
        }
        i = end;
    }
    Ok(out)
}

/// PNG: drop tEXt, zTXt, iTXt, eXIf and tIME chunks (pixels untouched).
pub fn strip_png(data: &[u8]) -> Result<Vec<u8>, String> {
    const SIG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if !data.starts_with(SIG) {
        return Err("No es un PNG".into());
    }
    let mut out = SIG.to_vec();
    let mut i = 8;
    while i + 12 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let kind = &data[i + 4..i + 8];
        let end = i + 12 + len;
        if end > data.len() {
            return Err("PNG truncado".into());
        }
        if !matches!(kind, b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"tIME") {
            out.extend_from_slice(&data[i..end]);
        }
        i = end;
        if kind == b"IEND" {
            break;
        }
    }
    Ok(out)
}

/// `meta.strip`: write `name (sin metadatos).ext`, or replace the original with `in_place`.
pub fn strip_job(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let in_place = req.opt_bool("in_place");
    per_file(req, ctx, |_, input| {
        let data = std::fs::read(input).map_err(|e| e.to_string())?;
        let before = super::inspect::exif(input).as_array().map(|a| a.len()).unwrap_or(0);
        let ext = super::ext_of(input);
        let cleaned = match ext.as_str() {
            "jpg" | "jpeg" => strip_jpeg(&data)?,
            "png" => strip_png(&data)?,
            "webp" | "tiff" | "tif" | "bmp" | "gif" => {
                // Re-encode losslessly: the image crate writes no metadata.
                let img = super::image_ops::open_limited(input)?;
                let mut c = std::io::Cursor::new(vec![]);
                let fmt = image::ImageFormat::from_extension(&ext).ok_or("Formato no soportado")?;
                if ext == "webp" {
                    image::DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut c)).map_err(|e| e.to_string())?;
                } else {
                    img.write_to(&mut c, fmt).map_err(|e| e.to_string())?;
                }
                c.into_inner()
            }
            _ => return Err(format!("Eliminar metadatos no está disponible para .{ext} (JPEG, PNG, WebP, TIFF, BMP, GIF)")),
        };
        let target = if in_place {
            input.to_path_buf()
        } else {
            let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("archivo");
            let dir = req.output_dir.clone().unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")).to_path_buf());
            unique_path(&dir.join(format!("{stem} (sin metadatos).{}", input.extension().and_then(|s| s.to_str()).unwrap_or(&ext))))
        };
        let tmp = target.with_file_name(format!(".{}.fileforge-tmp", target.file_name().unwrap().to_string_lossy()));
        std::fs::write(&tmp, &cleaned).map_err(|e| e.to_string())?;
        if !super::image_ops::verify(&tmp, image::ImageFormat::from_extension(&ext)) {
            let _ = std::fs::remove_file(&tmp);
            return Err("El resultado no pasó la verificación".into());
        }
        std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        let after = super::inspect::exif(&target).as_array().map(|a| a.len()).unwrap_or(0);
        ctx.message(format!("EXIF: {before} → {after} campos"));
        ctx.output(Some(input), target, true)
    })
}
