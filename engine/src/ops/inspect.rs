//! Format detection (magic bytes first, then content, then extension) and the
//! metadata viewer behind `fileforge info` and the app's Properties panel.

use super::{ext_of, media, AUDIO_EXT, VIDEO_EXT};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
pub struct Detection {
    pub mime: String,
    pub ext: String,
    /// image | audio | video | document | spreadsheet | presentation | archive | data | text | code | folder | other
    pub kind: String,
    pub description: String,
    /// magic | content | extension
    pub by: String,
    /// The file's extension disagrees with its real content.
    pub mismatch: bool,
}

pub fn kind_for_ext(ext: &str) -> &'static str {
    match ext {
        e if super::IMAGE_IN.contains(&e) || ["heic", "heif", "psd", "raw", "cr2", "nef", "dng"].contains(&e) => "image",
        e if AUDIO_EXT.contains(&e) => "audio",
        e if VIDEO_EXT.contains(&e) => "video",
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "text" | "md" | "markdown" | "html" | "htm" | "epub" => "document",
        "xlsx" | "xls" | "xlsm" | "ods" | "csv" | "tsv" => "spreadsheet",
        "pptx" | "ppt" | "odp" => "presentation",
        "zip" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "tbz2" | "xz" | "txz" | "rar" | "zst" | "tar.gz" | "tar.bz2" | "tar.xz" => "archive",
        "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "sql" => "data",
        "rs" | "dart" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "java" | "go" | "kt" | "swift" | "sh" | "css" => "code",
        _ => "other",
    }
}

fn describe(kind: &str, ext: &str) -> String {
    let k = match kind {
        "image" => "Imagen",
        "audio" => "Audio",
        "video" => "Vídeo",
        "document" => "Documento",
        "spreadsheet" => "Hoja de cálculo",
        "presentation" => "Presentación",
        "archive" => "Archivo comprimido",
        "data" => "Datos",
        "text" => "Texto",
        "code" => "Código fuente",
        "folder" => "Carpeta",
        _ => "Archivo",
    };
    if ext.is_empty() { k.to_string() } else { format!("{k} {}", ext.to_uppercase()) }
}

fn head(path: &Path, n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    match std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)) {
        Ok(k) => {
            buf.truncate(k);
            buf
        }
        Err(_) => vec![],
    }
}

fn looks_text(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    if bytes.contains(&0) {
        return false;
    }
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        // A multi-byte char may be cut at the end of the sample.
        Err(e) => e.valid_up_to() + 4 >= bytes.len(),
    }
}

pub fn detect(path: &Path) -> Result<Detection, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.is_dir() {
        return Ok(Detection { mime: "inode/directory".into(), ext: String::new(), kind: "folder".into(), description: "Carpeta".into(), by: "content".into(), mismatch: false });
    }
    let file_ext = ext_of(path);
    let sample = head(path, 8192);
    if let Some(t) = infer::get(&sample) {
        let mut ext = t.extension().to_string();
        let mime = t.mime_type().to_string();
        // Office files are ZIPs: trust a matching extension over the container type.
        if ext == "zip" && ["docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "jar", "apk"].contains(&file_ext.as_str()) {
            ext = file_ext.clone();
        }
        if ext == "gz" && file_ext == "tar.gz" || ext == "bz2" && file_ext == "tar.bz2" || ext == "xz" && file_ext == "tar.xz" {
            ext = file_ext.clone();
        }
        let mut kind = kind_for_ext(&ext).to_string();
        if kind == "other" {
            kind = match t.matcher_type() {
                infer::MatcherType::Image => "image",
                infer::MatcherType::Audio => "audio",
                infer::MatcherType::Video => "video",
                infer::MatcherType::Archive => "archive",
                infer::MatcherType::Doc => "document",
                infer::MatcherType::Text => "text",
                _ => "other",
            }
            .into();
        }
        let same = |a: &str, b: &str| a == b || matches!((a, b), ("jpg", "jpeg") | ("jpeg", "jpg") | ("tif", "tiff") | ("tiff", "tif") | ("m4a", "mp4") | ("mp4", "m4a") | ("m4v", "mp4") | ("oga", "ogg") | ("opus", "ogg") | ("tgz", "tar.gz") | ("mpg", "mpeg"));
        let mismatch = !file_ext.is_empty() && !same(&file_ext, &ext) && kind_for_ext(&file_ext) != kind;
        return Ok(Detection { description: describe(&kind, &ext), mime, ext, kind, by: "magic".into(), mismatch });
    }
    if looks_text(&sample) {
        let s = String::from_utf8_lossy(&sample);
        let t = s.trim_start();
        let (ext, mime) = if t.starts_with("<svg") || (t.starts_with("<?xml") && s.contains("<svg")) {
            ("svg", "image/svg+xml")
        } else if t.starts_with("<!DOCTYPE html") || t.starts_with("<!doctype html") || t.starts_with("<html") {
            ("html", "text/html")
        } else if t.starts_with("<?xml") {
            ("xml", "application/xml")
        } else if (t.starts_with('{') || t.starts_with('[')) && serde_json::from_str::<Value>(&String::from_utf8_lossy(&head(path, 4 << 20))).is_ok() {
            ("json", "application/json")
        } else if t.starts_with("{\\rtf") {
            ("rtf", "application/rtf")
        } else if !file_ext.is_empty() && kind_for_ext(&file_ext) != "other" {
            (file_ext.as_str(), "text/plain")
        } else {
            ("txt", "text/plain")
        };
        let mut kind = kind_for_ext(ext).to_string();
        if kind == "other" || ext == "txt" {
            kind = "text".into();
        }
        let mime = match ext {
            "md" | "markdown" => "text/markdown",
            "csv" => "text/csv",
            _ => mime,
        };
        return Ok(Detection { mime: mime.into(), ext: ext.to_string(), description: describe(&kind, ext), kind, by: "content".into(), mismatch: false });
    }
    let kind = kind_for_ext(&file_ext).to_string();
    Ok(Detection { mime: "application/octet-stream".into(), description: describe(&kind, &file_ext), ext: file_ext, kind, by: "extension".into(), mismatch: false })
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64)
}

/// Everything we can tell about a path without modifying it.
pub fn info(path: &Path, with_hashes: bool) -> Result<Value, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let det = detect(path)?;
    let mut v = json!({
        "path": path.display().to_string(),
        "name": path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        "size": meta.len(),
        "is_dir": meta.is_dir(),
        "is_symlink": meta.file_type().is_symlink(),
        "readonly": meta.permissions().readonly(),
        "modified_ms": ms(meta.modified()),
        "created_ms": ms(meta.created()),
        "accessed_ms": ms(meta.accessed()),
        "detect": det,
    });
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        v["mode"] = json!(format!("{:o}", meta.mode() & 0o7777));
        v["uid"] = json!(meta.uid());
        v["gid"] = json!(meta.gid());
    }
    if meta.is_dir() {
        let (mut files, mut dirs, mut bytes) = (0u64, 0u64, 0u64);
        let mut stack = vec![path.to_path_buf()];
        while let Some(d) = stack.pop() {
            if files + dirs > 200_000 {
                break;
            }
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                match e.file_type() {
                    Ok(t) if t.is_dir() => {
                        dirs += 1;
                        stack.push(e.path());
                    }
                    Ok(t) if t.is_file() => {
                        files += 1;
                        bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                    _ => {}
                }
            }
        }
        v["folder"] = json!({ "files": files, "folders": dirs, "bytes": bytes });
        return Ok(v);
    }
    match det.kind.as_str() {
        "image" => {
            if let Ok(r) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()) {
                let fmt = r.format().map(|f| format!("{f:?}"));
                if let Ok((w, h)) = r.into_dimensions() {
                    v["image"] = json!({ "width": w, "height": h, "format": fmt, "megapixels": (w as f64 * h as f64 / 1e6 * 100.0).round() / 100.0 });
                }
            }
            if det.ext == "svg" {
                if let Ok(data) = std::fs::read(path) {
                    if let Ok(t) = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default(), &Default::default()) {
                        v["image"] = json!({ "width": t.size().width(), "height": t.size().height(), "format": "SVG (vectorial)" });
                    }
                }
            }
            v["exif"] = exif(path);
        }
        "audio" | "video" => {
            if let Some(p) = probe(path) {
                v["media"] = p;
            }
        }
        "archive" => {
            if let Ok(l) = super::archive::list(path) {
                let entries = l["entries"].as_array().map(|a| a.len()).unwrap_or(0);
                v["archive"] = json!({ "entries": entries, "uncompressed": l["total_size"], "format": l["format"] });
            }
        }
        _ => {}
    }
    if det.ext == "pdf" {
        if let Ok(doc) = lopdf::Document::load(path) {
            let mut pdf = json!({ "pages": doc.get_pages().len(), "version": doc.version, "encrypted": doc.is_encrypted() });
            if let Ok(info) = doc.trailer.get(b"Info").and_then(|o| o.as_reference()).and_then(|id| doc.get_dictionary(id)) {
                for (k, name) in [(b"Title".as_slice(), "title"), (b"Author", "author"), (b"Creator", "creator"), (b"Producer", "producer")] {
                    if let Ok(lopdf::Object::String(bytes, _)) = info.get(k) {
                        pdf[name] = json!(String::from_utf8_lossy(bytes).trim_matches('\0').to_string());
                    }
                }
            }
            v["pdf"] = pdf;
        }
    }
    if matches!(det.kind.as_str(), "text" | "code" | "data") || ["md", "txt", "csv", "html", "json", "svg"].contains(&det.ext.as_str()) {
        if meta.len() < 32 << 20 {
            if let Ok(s) = std::fs::read_to_string(path) {
                v["text"] = json!({
                    "lines": s.lines().count(),
                    "words": s.split_whitespace().count(),
                    "chars": s.chars().count(),
                    "encoding": "UTF-8",
                    "line_endings": if s.contains("\r\n") { "CRLF" } else { "LF" },
                });
            }
        }
    }
    if with_hashes && meta.is_file() {
        v["hashes"] = super::tools::hash_file(path, &["md5", "sha1", "sha256", "blake3", "crc32"], None)?;
    }
    Ok(v)
}

/// EXIF fields as `[{tag, ifd, value}]` (empty when the file has none).
pub fn exif(path: &Path) -> Value {
    let Ok(f) = std::fs::File::open(path) else { return json!([]) };
    let mut r = std::io::BufReader::new(f);
    match exif::Reader::new().read_from_container(&mut r) {
        Ok(ex) => Value::Array(
            ex.fields()
                .take(200)
                .map(|f| json!({ "tag": f.tag.to_string(), "ifd": format!("{}", f.ifd_num), "value": f.display_value().with_unit(&ex).to_string() }))
                .collect(),
        ),
        Err(_) => json!([]),
    }
}

/// Short ffprobe summary: duration, bitrate, container and streams.
pub fn probe(path: &Path) -> Option<Value> {
    let fp = media::ffprobe()?;
    let out = std::process::Command::new(fp)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let j: Value = serde_json::from_slice(&out.stdout).ok()?;
    let f = &j["format"];
    let streams: Vec<Value> = j["streams"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| {
                    let fps = s["avg_frame_rate"].as_str().and_then(|r| {
                        let (a, b) = r.split_once('/')?;
                        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                        (b > 0.0).then(|| (a / b * 100.0).round() / 100.0)
                    });
                    json!({
                        "type": s["codec_type"], "codec": s["codec_name"], "profile": s["profile"],
                        "width": s["width"], "height": s["height"], "fps": fps,
                        "sample_rate": s["sample_rate"], "channels": s["channels"], "bit_rate": s["bit_rate"],
                        "language": s["tags"]["language"],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(json!({
        "format": f["format_long_name"],
        "duration": f["duration"].as_str().and_then(|d| d.parse::<f64>().ok()),
        "bit_rate": f["bit_rate"].as_str().and_then(|d| d.parse::<u64>().ok()),
        "title": f["tags"]["title"], "artist": f["tags"]["artist"], "album": f["tags"]["album"],
        "streams": streams,
    }))
}
