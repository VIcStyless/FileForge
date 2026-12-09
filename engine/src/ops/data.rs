//! Structured data: CSV ↔ JSON, Markdown → HTML.

use super::{per_file, Ctx, Request, TempOutput};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

fn ext(p: &Path) -> String {
    p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase()
}

fn csv_to_json(input: &Path, out: &Path) -> Result<(), String> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_path(input).map_err(|e| e.to_string())?;
    let headers: Vec<String> = rdr.headers().map_err(|e| e.to_string())?.iter().map(str::to_string).collect();
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| format!("CSV no válido: {e}"))?;
        let mut obj = serde_json::Map::new();
        for (k, v) in headers.iter().zip(rec.iter()) {
            obj.insert(k.clone(), serde_json::Value::String(v.to_string()));
        }
        rows.push(serde_json::Value::Object(obj));
    }
    let w = BufWriter::new(File::create(out).map_err(|e| e.to_string())?);
    serde_json::to_writer_pretty(w, &rows).map_err(|e| e.to_string())
}

fn json_to_csv(input: &Path, out: &Path) -> Result<(), String> {
    let v: serde_json::Value =
        serde_json::from_reader(BufReader::new(File::open(input).map_err(|e| e.to_string())?)).map_err(|e| format!("JSON no válido: {e}"))?;
    let rows = v.as_array().ok_or("El JSON debe ser una lista de objetos")?;
    let mut headers: Vec<String> = vec![];
    for r in rows {
        for k in r.as_object().ok_or("Cada elemento debe ser un objeto")?.keys() {
            if !headers.contains(k) {
                headers.push(k.clone());
            }
        }
    }
    let mut w = csv::Writer::from_path(out).map_err(|e| e.to_string())?;
    w.write_record(&headers).map_err(|e| e.to_string())?;
    for r in rows {
        let o = r.as_object().unwrap();
        let rec: Vec<String> = headers
            .iter()
            .map(|h| match o.get(h) {
                None | Some(serde_json::Value::Null) => String::new(),
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
            })
            .collect();
        w.write_record(&rec).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())
}

fn md_to_html(input: &Path, out: &Path) -> Result<(), String> {
    let md = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
    let mut body = String::new();
    let opts = pulldown_cmark::Options::ENABLE_TABLES
        | pulldown_cmark::Options::ENABLE_STRIKETHROUGH
        | pulldown_cmark::Options::ENABLE_TASKLISTS
        | pulldown_cmark::Options::ENABLE_FOOTNOTES;
    pulldown_cmark::html::push_html(&mut body, pulldown_cmark::Parser::new_ext(&md, opts));
    let title = input.file_stem().and_then(|s| s.to_str()).unwrap_or("Documento");
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    let mut f = BufWriter::new(File::create(out).map_err(|e| e.to_string())?);
    write!(
        f,
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
<title>{title}</title><style>body{{font-family:system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;line-height:1.6}}\
pre,code{{background:#f3f3f3;border-radius:4px}}pre{{padding:1rem;overflow:auto}}table{{border-collapse:collapse}}td,th{{border:1px solid #ccc;padding:.3rem .6rem}}</style>\
</head><body>\n{body}</body></html>\n"
    )
    .map_err(|e| e.to_string())
}

pub fn verify(path: &Path, to: &str) -> bool {
    match to {
        "json" => File::open(path).ok().map(|f| serde_json::from_reader::<_, serde_json::Value>(BufReader::new(f)).is_ok()).unwrap_or(false),
        "csv" => csv::Reader::from_path(path).map(|mut r| r.records().all(|x| x.is_ok())).unwrap_or(false),
        _ => std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false),
    }
}

pub fn convert(req: &Request, ctx: &Ctx) -> Result<(), String> {
    per_file(req, ctx, |_, input| {
        let from = ext(input);
        let to = match (from.as_str(), req.opt_str("to").as_deref()) {
            ("csv", None | Some("json")) => "json",
            ("json", None | Some("csv")) => "csv",
            ("md" | "markdown", None | Some("html")) => "html",
            (f, t) => return Err(format!("Conversión no soportada: {f} → {}", t.unwrap_or("?"))),
        };
        let out = TempOutput::new(req.out_path_for(input, to));
        match to {
            "json" => csv_to_json(input, &out.tmp)?,
            "csv" => json_to_csv(input, &out.tmp)?,
            _ => md_to_html(input, &out.tmp)?,
        }
        let ok = verify(&out.tmp, to);
        if !ok {
            return Err("La salida no pasó la verificación".into());
        }
        let path = out.commit()?;
        ctx.output(Some(input), path, ok)
    })
}
