//! Document conversions.
//!
//! Native path (always available, every platform): readers for Markdown, text,
//! HTML, DOCX, ODT, PPTX, RTF, PDF, XLSX/XLS/ODS and CSV build a small document
//! model (headings, paragraphs with bold/italic/code runs, bullets, code blocks,
//! tables) and writers produce TXT, Markdown, HTML, DOCX, PDF, XLSX, CSV and JSON.
//! It keeps text and structure, not page layout.
//!
//! High-fidelity path: when LibreOffice (`soffice`) is installed, office
//! formats (DOCX/DOC/ODT/RTF/PPTX/XLSX… → PDF and between each other) go through
//! it in headless mode. `options.engine` = auto | native | libreoffice.

use super::{ext_of, per_file, Ctx, Request, TempOutput};
use crate::config;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, StringFormat};
use quick_xml::events::Event;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

// ---------------------------------------------------------------- model ----

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Clone, Debug)]
pub enum Block {
    Heading(u8, Vec<Run>),
    Para(Vec<Run>),
    Bullet(Vec<Run>),
    Code(String),
    Table(Vec<Vec<String>>),
    Rule,
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub title: Option<String>,
    pub blocks: Vec<Block>,
}

fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn run(t: impl Into<String>) -> Vec<Run> {
    vec![Run { text: t.into(), ..Default::default() }]
}

impl Doc {
    fn push_text_paras(&mut self, text: &str) {
        for para in text.replace("\r\n", "\n").split("\n\n") {
            let p = para.trim_matches('\n');
            if !p.trim().is_empty() {
                self.blocks.push(Block::Para(run(p)));
            }
        }
    }
}

// -------------------------------------------------------------- readers ----

pub fn read_md(src: &str) -> Doc {
    use pulldown_cmark::{Event as E, Options, Parser, Tag, TagEnd};
    let mut doc = Doc::default();
    let (mut bold, mut italic) = (false, false);
    let mut runs: Vec<Run> = vec![];
    let mut code: Option<String> = None;
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut cell = String::new();
    let mut item_depth = 0usize;
    let mut heading: Option<u8> = None;
    let push = |runs: &mut Vec<Run>, t: &str, b: bool, i: bool, c: bool| {
        if let Some(last) = runs.last_mut() {
            if last.bold == b && last.italic == i && last.code == c {
                last.text.push_str(t);
                return;
            }
        }
        runs.push(Run { text: t.to_string(), bold: b, italic: i, code: c });
    };
    for ev in Parser::new_ext(src, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match ev {
            E::Start(Tag::Heading { level, .. }) => heading = Some(level as u8),
            E::End(TagEnd::Heading(_)) => {
                let lvl = heading.take().unwrap_or(1);
                if doc.title.is_none() && lvl == 1 {
                    doc.title = Some(plain(&runs));
                }
                doc.blocks.push(Block::Heading(lvl, std::mem::take(&mut runs)));
            }
            E::Start(Tag::Item) => {
                if item_depth > 0 && !runs.is_empty() {
                    doc.blocks.push(Block::Bullet(std::mem::take(&mut runs)));
                }
                item_depth += 1;
            }
            E::End(TagEnd::Item) => {
                item_depth -= 1;
                if !runs.is_empty() {
                    doc.blocks.push(Block::Bullet(std::mem::take(&mut runs)));
                }
            }
            E::End(TagEnd::Paragraph) => {
                if item_depth == 0 && !runs.is_empty() {
                    doc.blocks.push(Block::Para(std::mem::take(&mut runs)));
                }
            }
            E::Start(Tag::CodeBlock(_)) => code = Some(String::new()),
            E::End(TagEnd::CodeBlock) => doc.blocks.push(Block::Code(code.take().unwrap_or_default().trim_end().to_string())),
            E::Start(Tag::Table(_)) => table = Some(vec![]),
            E::End(TagEnd::Table) => doc.blocks.push(Block::Table(table.take().unwrap_or_default())),
            E::Start(Tag::TableHead) | E::Start(Tag::TableRow) => {
                if let Some(t) = table.as_mut() {
                    t.push(vec![]);
                }
            }
            E::End(TagEnd::TableCell) => {
                if let Some(row) = table.as_mut().and_then(|t| t.last_mut()) {
                    row.push(std::mem::take(&mut cell));
                }
            }
            E::Start(Tag::Strong) => bold = true,
            E::End(TagEnd::Strong) => bold = false,
            E::Start(Tag::Emphasis) => italic = true,
            E::End(TagEnd::Emphasis) => italic = false,
            E::Text(t) => {
                if let Some(c) = code.as_mut() {
                    c.push_str(&t);
                } else if table.is_some() {
                    cell.push_str(&t);
                } else {
                    push(&mut runs, &t, bold, italic, false);
                }
            }
            E::Code(t) => {
                if table.is_some() {
                    cell.push_str(&t);
                } else {
                    push(&mut runs, &t, bold, italic, true);
                }
            }
            E::SoftBreak => push(&mut runs, " ", bold, italic, false),
            E::HardBreak => push(&mut runs, "\n", bold, italic, false),
            E::Rule => doc.blocks.push(Block::Rule),
            _ => {}
        }
    }
    if !runs.is_empty() {
        doc.blocks.push(Block::Para(runs));
    }
    doc
}

pub fn read_txt(src: &str) -> Doc {
    let mut d = Doc::default();
    d.push_text_paras(src);
    d
}

fn decode_entity(e: &str) -> Option<char> {
    Some(match e {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" | "#39" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "euro" => '€',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        e if e.starts_with("#x") || e.starts_with("#X") => char::from_u32(u32::from_str_radix(&e[2..], 16).ok()?)?,
        e if e.starts_with('#') => char::from_u32(e[1..].parse().ok()?)?,
        _ => return None,
    })
}

/// Tolerant HTML reader (tags we do not know are ignored, text is kept).
pub fn read_html(src: &str) -> Doc {
    let mut doc = Doc::default();
    let mut runs: Vec<Run> = vec![];
    let (mut bold, mut italic, mut code_inline) = (0i32, 0i32, 0i32);
    let mut skip = 0i32;
    let mut pre: Option<String> = None;
    let mut block: Option<Block> = None; // kind of the block being collected
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut cell: Option<String> = None;
    let mut title: Option<String> = None;
    let mut in_title = false;
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let flush = |doc: &mut Doc, runs: &mut Vec<Run>, block: &mut Option<Block>| {
        let text = plain(runs);
        if !text.trim().is_empty() {
            let mut rs = std::mem::take(runs);
            if let Some(f) = rs.first_mut() {
                f.text = f.text.trim_start().to_string();
            }
            if let Some(l) = rs.last_mut() {
                l.text = l.text.trim_end().to_string();
            }
            doc.blocks.push(match block.take() {
                Some(Block::Heading(l, _)) => Block::Heading(l, rs),
                Some(Block::Bullet(_)) => Block::Bullet(rs),
                _ => Block::Para(rs),
            });
        }
        runs.clear();
        *block = None;
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            let end = chars[i..].iter().position(|&x| x == '>').map(|p| i + p).unwrap_or(chars.len() - 1);
            let tag: String = chars[i + 1..end].iter().collect();
            i = end + 1;
            if tag.starts_with("!--") {
                if !tag.ends_with("--") {
                    let rest: String = chars[i..].iter().collect();
                    if let Some(p) = rest.find("-->") {
                        i += rest[..p + 3].chars().count();
                    }
                }
                continue;
            }
            let closing = tag.starts_with('/');
            let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
            match name.as_str() {
                "script" | "style" | "head" | "noscript" | "svg" => skip += if closing { -1 } else { 1 },
                "title" => in_title = !closing,
                "b" | "strong" => bold += if closing { -1 } else { 1 },
                "i" | "em" => italic += if closing { -1 } else { 1 },
                "code" if pre.is_none() => code_inline += if closing { -1 } else { 1 },
                "pre" => {
                    if closing {
                        doc.blocks.push(Block::Code(pre.take().unwrap_or_default().trim_end().to_string()));
                    } else {
                        flush(&mut doc, &mut runs, &mut block);
                        pre = Some(String::new());
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush(&mut doc, &mut runs, &mut block);
                    if !closing {
                        block = Some(Block::Heading(name[1..].parse().unwrap_or(1), vec![]));
                    }
                }
                "li" => {
                    flush(&mut doc, &mut runs, &mut block);
                    if !closing {
                        block = Some(Block::Bullet(vec![]));
                    }
                }
                "p" | "div" | "section" | "article" | "blockquote" | "ul" | "ol" | "header" | "footer" | "main" | "nav" => flush(&mut doc, &mut runs, &mut block),
                "br" => runs.push(Run { text: "\n".into(), ..Default::default() }),
                "hr" => {
                    flush(&mut doc, &mut runs, &mut block);
                    doc.blocks.push(Block::Rule);
                }
                "table" => {
                    flush(&mut doc, &mut runs, &mut block);
                    if closing {
                        if let Some(t) = table.take() {
                            doc.blocks.push(Block::Table(t));
                        }
                    } else {
                        table = Some(vec![]);
                    }
                }
                "tr" if !closing => {
                    if let Some(t) = table.as_mut() {
                        t.push(vec![]);
                    }
                }
                "td" | "th" => {
                    if closing {
                        if let (Some(t), Some(c)) = (table.as_mut(), cell.take()) {
                            if let Some(row) = t.last_mut() {
                                row.push(c.trim().to_string());
                            }
                        }
                    } else {
                        cell = Some(String::new());
                    }
                }
                _ => {}
            }
            continue;
        }
        // text
        let mut ch = c;
        let mut adv = 1;
        if c == '&' {
            if let Some(semi) = chars[i..].iter().take(12).position(|&x| x == ';') {
                let ent: String = chars[i + 1..i + semi].iter().collect();
                if let Some(d) = decode_entity(&ent) {
                    ch = d;
                    adv = semi + 1;
                }
            }
        }
        i += adv;
        if skip > 0 {
            continue;
        }
        if in_title {
            title.get_or_insert_with(String::new).push(ch);
            continue;
        }
        if let Some(p) = pre.as_mut() {
            p.push(ch);
            continue;
        }
        if let Some(c) = cell.as_mut() {
            c.push(if ch.is_whitespace() { ' ' } else { ch });
            continue;
        }
        let ch = if ch.is_whitespace() && ch != '\u{a0}' { ' ' } else { ch };
        if ch == ' ' && runs.last().map(|r| r.text.ends_with(' ') || r.text.ends_with('\n')).unwrap_or(true) {
            continue;
        }
        let (b, it, cd) = (bold > 0, italic > 0, code_inline > 0);
        match runs.last_mut() {
            Some(l) if l.bold == b && l.italic == it && l.code == cd => l.text.push(ch),
            _ => runs.push(Run { text: ch.to_string(), bold: b, italic: it, code: cd }),
        }
    }
    flush(&mut doc, &mut runs, &mut block);
    doc.title = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    doc
}

fn zip_text(path: &Path, member: &str) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("No es un paquete Office válido: {e}"))?;
    let mut m = z.by_name(member).map_err(|_| format!("Falta {member} en el paquete"))?;
    let mut s = String::new();
    m.read_to_string(&mut s).map_err(|e| e.to_string())?;
    Ok(s)
}

fn attr(e: &quick_xml::events::BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == key || a.key.local_name().as_ref() == key).map(|a| a.value.to_string())
}

/// DOCX: paragraphs, heading styles, lists, bold/italic runs, tabs and breaks.
pub fn read_docx(path: &Path) -> Result<Doc, String> {
    let xml = zip_text(path, "word/document.xml")?;
    let mut r = quick_xml::Reader::from_str(&xml);
    let mut doc = Doc::default();
    let mut runs: Vec<Run> = vec![];
    let (mut heading, mut bullet, mut in_t) = (None::<u8>, false, false);
    let (mut b, mut it) = (false, false);
    let mut in_rpr = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = e.local_name();
                match name.as_ref() {
                    "p" => {
                        runs.clear();
                        heading = None;
                        bullet = false;
                    }
                    "pStyle" => {
                        let v = attr(&e, "val").unwrap_or_default().to_lowercase();
                        if v == "title" {
                            heading = Some(1);
                        } else if let Some(n) = v.strip_prefix("heading").or_else(|| v.strip_prefix("título")).or_else(|| v.strip_prefix("titulo")) {
                            heading = Some(n.trim().parse().unwrap_or(1).clamp(1, 6));
                        } else if v.contains("list") {
                            bullet = true;
                        }
                    }
                    "numPr" => bullet = true,
                    "r" => {
                        b = false;
                        it = false;
                    }
                    "rPr" => in_rpr = true,
                    "b" if in_rpr => b = attr(&e, "val").map(|v| v != "0" && v != "false").unwrap_or(true),
                    "i" if in_rpr => it = attr(&e, "val").map(|v| v != "0" && v != "false").unwrap_or(true),
                    "t" => in_t = true,
                    "tab" => runs.push(Run { text: "\t".into(), bold: b, italic: it, code: false }),
                    "br" | "cr" => runs.push(Run { text: "\n".into(), ..Default::default() }),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "t" => in_t = false,
                "rPr" => in_rpr = false,
                "p" => {
                    let mut rs = std::mem::take(&mut runs);
                    if bullet {
                        // Our own DOCX writer prefixes "•  ": do not double it.
                        if let Some(f) = rs.first_mut() {
                            f.text = f.text.trim_start_matches(['•', '\u{a0}', ' ']).to_string();
                        }
                        rs.retain(|r| !r.text.is_empty());
                    }
                    if !plain(&rs).trim().is_empty() {
                        doc.blocks.push(match (heading, bullet) {
                            (Some(l), _) => Block::Heading(l, rs),
                            (None, true) => Block::Bullet(rs),
                            _ => Block::Para(rs),
                        });
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_t => {
                let text = t.xml10_content().to_string();
                match runs.last_mut() {
                    Some(l) if l.bold == b && l.italic == it && !l.code => l.text.push_str(&text),
                    _ => runs.push(Run { text, bold: b, italic: it, code: false }),
                }
            }
            Ok(Event::GeneralRef(e)) if in_t => {
                let name = e.xml10_content().to_string();
                if let Some(c) = decode_entity(&name).or_else(|| e.resolve_char_ref().ok().flatten()) {
                    runs.push(Run { text: c.to_string(), bold: b, italic: it, code: false });
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML no válido en el DOCX: {e}")),
            _ => {}
        }
    }
    doc.title = doc.blocks.iter().find_map(|b| if let Block::Heading(1, r) = b { Some(plain(r)) } else { None });
    Ok(doc)
}

/// ODT: text:h (with outline level), text:p, list items, spaces, tabs, breaks.
pub fn read_odt(path: &Path) -> Result<Doc, String> {
    let xml = zip_text(path, "content.xml")?;
    let mut r = quick_xml::Reader::from_str(&xml);
    let mut doc = Doc::default();
    let mut text = String::new();
    let mut stack: Vec<(String, Option<u8>)> = vec![];
    let mut list_depth = 0;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let n = e.local_name().as_ref().to_string();
                match n.as_str() {
                    "h" => stack.push(("h".into(), Some(attr(&e, "outline-level").and_then(|v| v.parse().ok()).unwrap_or(1)))),
                    "p" => stack.push(("p".into(), None)),
                    "list-item" => list_depth += 1,
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                "s" => text.push_str(&" ".repeat(attr(&e, "c").and_then(|v| v.parse().ok()).unwrap_or(1))),
                "tab" => text.push('\t'),
                "line-break" => text.push('\n'),
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "h" | "p" => {
                    let (kind, lvl) = stack.pop().unwrap_or(("p".into(), None));
                    if stack.is_empty() && !text.trim().is_empty() {
                        let t = std::mem::take(&mut text);
                        doc.blocks.push(if kind == "h" {
                            Block::Heading(lvl.unwrap_or(1), run(t))
                        } else if list_depth > 0 {
                            Block::Bullet(run(t))
                        } else {
                            Block::Para(run(t))
                        });
                    } else if stack.is_empty() {
                        text.clear();
                    }
                }
                "list-item" => list_depth -= 1,
                _ => {}
            },
            Ok(Event::Text(t)) if !stack.is_empty() => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(e)) if !stack.is_empty() => {
                if let Some(c) = decode_entity(&e.xml10_content()).or_else(|| e.resolve_char_ref().ok().flatten()) {
                    text.push(c);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML no válido en el ODT: {e}")),
            _ => {}
        }
    }
    Ok(doc)
}

/// PPTX: one heading per slide, then each text paragraph.
pub fn read_pptx(path: &Path) -> Result<Doc, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut slides: Vec<(u32, String)> = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .filter_map(|n| n.strip_prefix("ppt/slides/slide").and_then(|r| r.strip_suffix(".xml")).and_then(|k| k.parse().ok()).map(|k| (k, n.clone())))
        .collect();
    slides.sort();
    let mut doc = Doc::default();
    for (k, name) in slides {
        let mut xml = String::new();
        z.by_name(&name).map_err(|e| e.to_string())?.read_to_string(&mut xml).map_err(|e| e.to_string())?;
        doc.blocks.push(Block::Heading(2, run(format!("Diapositiva {k}"))));
        let mut r = quick_xml::Reader::from_str(&xml);
        let (mut para, mut in_t) = (String::new(), false);
        loop {
            match r.read_event() {
                Ok(Event::Start(e)) if e.local_name().as_ref() == "t" => in_t = true,
                Ok(Event::End(e)) => match e.local_name().as_ref() {
                    "t" => in_t = false,
                    "p" => {
                        if !para.trim().is_empty() {
                            doc.blocks.push(Block::Para(run(std::mem::take(&mut para))));
                        }
                        para.clear();
                    }
                    _ => {}
                },
                Ok(Event::Text(t)) if in_t => para.push_str(&t.xml10_content()),
                Ok(Event::Eof) => break,
                Err(e) => return Err(e.to_string()),
                _ => {}
            }
        }
    }
    Ok(doc)
}

/// Minimal RTF text extraction: groups, \par, \line, \tab, \'hh (cp1252) and \uN.
pub fn read_rtf(src: &str) -> Doc {
    let b = src.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut skip_depth: Vec<bool> = vec![false];
    let mut uc_skip = 0usize;
    while i < b.len() {
        let skipping = *skip_depth.last().unwrap_or(&false);
        match b[i] {
            b'{' => {
                skip_depth.push(skipping);
                i += 1;
                if b.get(i) == Some(&b'\\') && b.get(i + 1) == Some(&b'*') {
                    *skip_depth.last_mut().unwrap() = true;
                }
            }
            b'}' => {
                skip_depth.pop();
                if skip_depth.is_empty() {
                    skip_depth.push(false);
                }
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= b.len() {
                    break;
                }
                let c = b[i];
                if c == b'\'' && i + 2 < b.len() {
                    if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("3f"), 16) {
                        if !skipping && uc_skip == 0 {
                            out.push(cp1252(v));
                        }
                        uc_skip = uc_skip.saturating_sub(1);
                    }
                    i += 3;
                    continue;
                }
                if !c.is_ascii_alphabetic() {
                    if !skipping && matches!(c, b'\\' | b'{' | b'}') {
                        out.push(c as char);
                    }
                    i += 1;
                    continue;
                }
                let start = i;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &src[start..i];
                let nstart = i;
                if i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let num: Option<i32> = src[nstart..i].parse().ok();
                if i < b.len() && b[i] == b' ' {
                    i += 1;
                }
                match word {
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer" | "object" | "listtable" | "listoverridetable" | "rsidtbl" | "generator" | "xmlnstbl" | "themedata" | "datastore" | "latentstyles" => {
                        *skip_depth.last_mut().unwrap() = true
                    }
                    "par" | "line" if !skipping => out.push('\n'),
                    "tab" if !skipping => out.push('\t'),
                    "u" if !skipping => {
                        if let Some(n) = num {
                            let n = if n < 0 { n + 65536 } else { n } as u32;
                            if let Some(ch) = char::from_u32(n) {
                                out.push(ch);
                            }
                            uc_skip = 1;
                        }
                    }
                    _ => {}
                }
            }
            b'\r' | b'\n' => i += 1,
            c => {
                if !skipping {
                    if uc_skip > 0 {
                        uc_skip -= 1;
                    } else {
                        out.push(c as char);
                    }
                }
                i += 1;
            }
        }
    }
    let mut d = Doc::default();
    for line in out.split('\n') {
        if !line.trim().is_empty() {
            d.blocks.push(Block::Para(run(line.trim_end())));
        }
    }
    d
}

fn cp1252(v: u8) -> char {
    const HI: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    if (0x80..0xA0).contains(&v) { HI[(v - 0x80) as usize] } else { v as char }
}

pub fn read_pdf(path: &Path) -> Result<Doc, String> {
    let mut text = String::new();
    if let Some(p) = pdftotext() {
        if let Ok(o) = Command::new(p).arg("-layout").arg("-enc").arg("UTF-8").arg(path).arg("-").stdin(Stdio::null()).output() {
            if o.status.success() {
                text = String::from_utf8_lossy(&o.stdout).to_string();
            }
        }
    }
    if text.trim().is_empty() {
        let doc = Document::load(path).map_err(|e| format!("PDF no válido: {e}"))?;
        let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
        for p in pages {
            if let Ok(t) = doc.extract_text(&[p]) {
                text.push_str(&t);
                text.push_str("\n\n");
            }
        }
    }
    if text.trim().is_empty() {
        return Err("El PDF no contiene texto extraíble (¿es un escaneo? necesita OCR)".into());
    }
    let mut d = Doc::default();
    for page in text.split('\u{c}') {
        d.push_text_paras(page);
    }
    Ok(d)
}

pub fn read_table(path: &Path) -> Result<Vec<(String, Vec<Vec<String>>)>, String> {
    let ext = ext_of(path);
    if ext == "csv" || ext == "tsv" {
        let mut r = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(if ext == "tsv" { b'\t' } else { sniff_delim(path) })
            .from_path(path)
            .map_err(|e| e.to_string())?;
        let rows: Vec<Vec<String>> = r.records().filter_map(|r| r.ok()).map(|r| r.iter().map(str::to_string).collect()).collect();
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        return Ok(vec![(name, rows)]);
    }
    use calamine::Reader;
    let mut wb = calamine::open_workbook_auto(path).map_err(|e| format!("No se pudo abrir la hoja de cálculo: {e}"))?;
    let mut out = vec![];
    for name in wb.sheet_names() {
        let range = wb.worksheet_range(&name).map_err(|e| e.to_string())?;
        let rows = range.rows().map(|r| r.iter().map(|c| c.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>();
        out.push((name, rows));
    }
    Ok(out)
}

fn sniff_delim(path: &Path) -> u8 {
    let mut first = String::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = std::io::BufRead::read_line(&mut std::io::BufReader::new(f), &mut first);
    }
    let count = |c: char| first.matches(c).count();
    if count(';') > count(',') { b';' } else if count('\t') > count(',') { b'\t' } else { b',' }
}

pub fn read_any(path: &Path) -> Result<Doc, String> {
    let ext = ext_of(path);
    let text = || std::fs::read(path).map(|b| String::from_utf8_lossy(&b).to_string()).map_err(|e| e.to_string());
    Ok(match ext.as_str() {
        "md" | "markdown" => read_md(&text()?),
        "html" | "htm" | "xhtml" => read_html(&text()?),
        "docx" => read_docx(path)?,
        "odt" => read_odt(path)?,
        "pptx" => read_pptx(path)?,
        "rtf" => read_rtf(&text()?),
        "pdf" => read_pdf(path)?,
        "xlsx" | "xls" | "xlsm" | "ods" | "csv" | "tsv" => {
            let mut d = Doc::default();
            let sheets = read_table(path)?;
            let many = sheets.len() > 1;
            for (name, rows) in sheets {
                if many {
                    d.blocks.push(Block::Heading(2, run(name)));
                }
                d.blocks.push(Block::Table(rows));
            }
            d
        }
        "json" => {
            let v: serde_json::Value = serde_json::from_str(&text()?).map_err(|e| format!("JSON no válido: {e}"))?;
            Doc { title: None, blocks: vec![Block::Code(serde_json::to_string_pretty(&v).unwrap_or_default())] }
        }
        _ => read_txt(&text()?),
    })
}

// -------------------------------------------------------------- writers ----

fn md_runs(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| {
            let t = &r.text;
            if t.trim().is_empty() {
                return t.clone();
            }
            match (r.code, r.bold, r.italic) {
                (true, _, _) => format!("`{t}`"),
                (_, true, true) => format!("***{}***", t.trim()),
                (_, true, false) => format!("**{}**", t.trim()),
                (_, false, true) => format!("*{}*", t.trim()),
                _ => t.clone(),
            }
        })
        .collect()
}

pub fn write_md(d: &Doc) -> String {
    let mut s = String::new();
    for b in &d.blocks {
        match b {
            Block::Heading(l, r) => s += &format!("{} {}\n\n", "#".repeat(*l as usize), plain(r).trim()),
            Block::Para(r) => s += &format!("{}\n\n", md_runs(r).replace('\n', "  \n")),
            Block::Bullet(r) => s += &format!("- {}\n", md_runs(r)),
            Block::Code(c) => s += &format!("```\n{c}\n```\n\n"),
            Block::Rule => s += "---\n\n",
            Block::Table(rows) => {
                let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                for (i, row) in rows.iter().enumerate() {
                    let cells: Vec<String> = (0..w).map(|k| row.get(k).cloned().unwrap_or_default().replace('|', "\\|")).collect();
                    s += &format!("| {} |\n", cells.join(" | "));
                    if i == 0 {
                        s += &format!("|{}\n", " --- |".repeat(w));
                    }
                }
                s += "\n";
            }
        }
    }
    s.replace("\n\n- ", "\n\n- ").trim_end().to_string() + "\n"
}

pub fn write_txt(d: &Doc) -> String {
    let mut s = String::new();
    for b in &d.blocks {
        match b {
            Block::Heading(l, r) => {
                let t = plain(r);
                s += &format!("{t}\n{}\n\n", if *l <= 1 { "=" } else { "-" }.repeat(t.chars().count().min(80)));
            }
            Block::Para(r) => s += &format!("{}\n\n", plain(r)),
            Block::Bullet(r) => s += &format!("  • {}\n", plain(r)),
            Block::Code(c) => s += &format!("{}\n\n", c.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")),
            Block::Rule => s += &format!("{}\n\n", "─".repeat(40)),
            Block::Table(rows) => {
                for row in rows {
                    s += &format!("{}\n", row.join("\t"));
                }
                s += "\n";
            }
        }
    }
    s.trim_end().to_string() + "\n"
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn html_runs(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| {
            let mut t = esc(&r.text).replace('\n', "<br>");
            if r.code {
                t = format!("<code>{t}</code>");
            }
            if r.italic {
                t = format!("<em>{t}</em>");
            }
            if r.bold {
                t = format!("<strong>{t}</strong>");
            }
            t
        })
        .collect()
}

pub const HTML_CSS: &str = "body{font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;line-height:1.6;max-width:52rem;margin:2.5rem auto;padding:0 1.25rem;color:#1f1f24;background:#fff}\
h1,h2,h3{line-height:1.25}code,pre{font-family:ui-monospace,'Cascadia Code',Consolas,monospace;background:#f3f2f7;border-radius:6px}code{padding:.1em .35em}\
pre{padding:1rem;overflow:auto}table{border-collapse:collapse;margin:1rem 0}td,th{border:1px solid #d9d7e0;padding:.35rem .6rem;text-align:left}th{background:#f3f2f7}\
@media (prefers-color-scheme:dark){body{background:#17161c;color:#e9e7f0}code,pre,th{background:#26242e}td,th{border-color:#3a3744}}";

pub fn write_html(d: &Doc) -> String {
    let mut body = String::new();
    let mut in_list = false;
    for b in &d.blocks {
        let is_bullet = matches!(b, Block::Bullet(_));
        if is_bullet && !in_list {
            body += "<ul>\n";
            in_list = true;
        } else if !is_bullet && in_list {
            body += "</ul>\n";
            in_list = false;
        }
        match b {
            Block::Heading(l, r) => body += &format!("<h{l}>{}</h{l}>\n", html_runs(r)),
            Block::Para(r) => body += &format!("<p>{}</p>\n", html_runs(r)),
            Block::Bullet(r) => body += &format!("<li>{}</li>\n", html_runs(r)),
            Block::Code(c) => body += &format!("<pre><code>{}</code></pre>\n", esc(c)),
            Block::Rule => body += "<hr>\n",
            Block::Table(rows) => {
                body += "<table>\n";
                for (i, row) in rows.iter().enumerate() {
                    let tag = if i == 0 { "th" } else { "td" };
                    body += &format!("<tr>{}</tr>\n", row.iter().map(|c| format!("<{tag}>{}</{tag}>", esc(c))).collect::<String>());
                }
                body += "</table>\n";
            }
        }
    }
    if in_list {
        body += "</ul>\n";
    }
    let title = esc(d.title.as_deref().unwrap_or("Documento"));
    format!("<!DOCTYPE html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"generator\" content=\"FileForge\">\n<title>{title}</title>\n<style>{HTML_CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n")
}

fn xml_esc(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c as u32, 0..=8 | 11 | 12 | 14..=31))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn docx_runs(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        let mut rpr = String::new();
        if r.bold {
            rpr += "<w:b/>";
        }
        if r.italic {
            rpr += "<w:i/>";
        }
        if r.code {
            rpr += "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:shd w:val=\"clear\" w:fill=\"F3F2F7\"/>";
        }
        let rpr = if rpr.is_empty() { String::new() } else { format!("<w:rPr>{rpr}</w:rPr>") };
        for (i, part) in r.text.split('\n').enumerate() {
            if i > 0 {
                s += "<w:r><w:br/></w:r>";
            }
            for (k, seg) in part.split('\t').enumerate() {
                if k > 0 {
                    s += "<w:r><w:tab/></w:r>";
                }
                if !seg.is_empty() {
                    s += &format!("<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>", xml_esc(seg));
                }
            }
        }
    }
    s
}

pub fn write_docx(d: &Doc, out: &Path) -> Result<(), String> {
    let mut body = String::new();
    for b in &d.blocks {
        match b {
            Block::Heading(l, r) => body += &format!("<w:p><w:pPr><w:pStyle w:val=\"Heading{}\"/></w:pPr>{}</w:p>", (*l).clamp(1, 3), docx_runs(r)),
            Block::Para(r) => body += &format!("<w:p>{}</w:p>", docx_runs(r)),
            Block::Bullet(r) => body += &format!("<w:p><w:pPr><w:pStyle w:val=\"ListBullet\"/></w:pPr><w:r><w:t xml:space=\"preserve\">•\u{a0}\u{a0}</w:t></w:r>{}</w:p>", docx_runs(r)),
            Block::Code(c) => {
                for line in c.lines() {
                    body += &format!("<w:p><w:pPr><w:pStyle w:val=\"Code\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", xml_esc(line));
                }
            }
            Block::Rule => body += "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BBBBBB\"/></w:pBdr></w:pPr></w:p>",
            Block::Table(rows) => {
                let w = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                body += "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>";
                for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                    body += &format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/>");
                }
                body += "</w:tblBorders></w:tblPr><w:tblGrid>";
                for _ in 0..w {
                    body += "<w:gridCol/>";
                }
                body += "</w:tblGrid>";
                for (i, row) in rows.iter().enumerate() {
                    body += "<w:tr>";
                    for k in 0..w {
                        let t = row.get(k).cloned().unwrap_or_default();
                        let b = if i == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" };
                        body += &format!("<w:tc><w:p><w:r>{b}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>", xml_esc(&t));
                    }
                    body += "</w:tr>";
                }
                body += "</w:tbl><w:p/>";
            }
        }
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    let style = |id: &str, name: &str, size: u32, bold: bool, extra: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:before=\"240\" w:after=\"120\"/>{extra}</w:pPr><w:rPr>{}<w:sz w:val=\"{size}\"/></w:rPr></w:style>",
            if bold { "<w:b/>" } else { "" }
        )
    };
    let styles = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:lang w:val=\"es-ES\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"160\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>{}{}{}{}<w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"0\"/><w:shd w:val=\"clear\" w:fill=\"F3F2F7\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/><w:sz w:val=\"19\"/></w:rPr></w:style><w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/></w:style></w:styles>",
        style("Heading1", "heading 1", 36, true, "<w:outlineLvl w:val=\"0\"/>"),
        style("Heading2", "heading 2", 30, true, "<w:outlineLvl w:val=\"1\"/>"),
        style("Heading3", "heading 3", 26, true, "<w:outlineLvl w:val=\"2\"/>"),
        style("ListBullet", "List Bullet", 22, false, "<w:ind w:left=\"360\"/><w:spacing w:before=\"0\" w:after=\"60\"/>"),
    );
    let title = xml_esc(d.title.as_deref().unwrap_or(""));
    let files: [(&str, String); 6] = [
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>".into()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>".into()),
        ("word/_rels/document.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>".into()),
        ("docProps/core.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{title}</dc:title><dc:creator>FileForge</dc:creator></cp:coreProperties>")),
        ("word/styles.xml", styles),
        ("word/document.xml", document),
    ];
    let f = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, content) in files {
        z.start_file(name, opt).map_err(|e| e.to_string())?;
        z.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

// ---- PDF writer (standard Type1 fonts, no embedding, WinAnsi encoding) ----

/// Helvetica glyph widths for ASCII 32..=126 (1/1000 em).
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

#[derive(Clone, Copy, PartialEq)]
enum Font {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

impl Font {
    fn of(r: &Run) -> Font {
        match (r.code, r.bold, r.italic) {
            (true, _, _) => Font::Mono,
            (_, true, true) => Font::BoldItalic,
            (_, true, false) => Font::Bold,
            (_, false, true) => Font::Italic,
            _ => Font::Regular,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Font::Regular => "F1",
            Font::Bold => "F2",
            Font::Italic => "F3",
            Font::BoldItalic => "F4",
            Font::Mono => "F5",
        }
    }
    fn width(self, c: char, size: f32) -> f32 {
        let w = if self == Font::Mono {
            600.0
        } else {
            let base = if (' '..='~').contains(&c) { HELV[c as usize - 32] as f32 } else { 556.0 };
            if matches!(self, Font::Bold | Font::BoldItalic) { base * 1.06 } else { base }
        };
        w * size / 1000.0
    }
}

pub fn winansi(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c {
            '€' => 0x80,
            '‚' => 0x82,
            '„' => 0x84,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '™' => 0x99,
            '\t' => b' ',
            c if (c as u32) < 0x20 => b' ',
            c if (c as u32) < 0x80 || ((c as u32) >= 0xA0 && (c as u32) <= 0xFF) => c as u32 as u8,
            _ => b'?',
        })
        .collect()
}

struct Seg {
    x: f32,
    font: Font,
    size: f32,
    text: String,
}

struct PdfLayout {
    pages: Vec<Vec<(f32, Seg)>>, // (baseline y, segment)
    lines: Vec<(f32, f32, f32)>, // horizontal rules per current page index? kept simple: (page, y, x2)
    y: f32,
}

const PW: f32 = 595.0;
const PH: f32 = 842.0;
const MARGIN: f32 = 56.0;

impl PdfLayout {
    fn new() -> Self {
        PdfLayout { pages: vec![vec![]], lines: vec![], y: PH - MARGIN }
    }
    fn need(&mut self, h: f32) {
        if self.y - h < MARGIN + 14.0 {
            self.pages.push(vec![]);
            self.y = PH - MARGIN;
        }
    }
    /// Lay out runs as wrapped lines starting at `x0`.
    fn paragraph(&mut self, runs: &[Run], size: f32, x0: f32, force: Option<Font>, lead: f32) {
        let width = PW - MARGIN - x0;
        // Split into words keeping style; '\n' forces a line break.
        let mut words: Vec<(String, Font, bool)> = vec![]; // (text, font, newline_after)
        for r in runs {
            let f = force.unwrap_or(Font::of(r));
            for (li, line) in r.text.split('\n').enumerate() {
                if li > 0 {
                    if let Some(w) = words.last_mut() {
                        w.2 = true;
                    } else {
                        words.push((String::new(), f, true));
                    }
                }
                let mut cur = String::new();
                for c in line.chars() {
                    cur.push(c);
                    if c == ' ' {
                        words.push((std::mem::take(&mut cur), f, false));
                    }
                }
                if !cur.is_empty() {
                    words.push((cur, f, false));
                }
            }
        }
        let mut line: Vec<(String, Font)> = vec![];
        let mut lw = 0.0f32;
        let flush = |this: &mut PdfLayout, line: &mut Vec<(String, Font)>| {
            this.need(size * lead);
            this.y -= size * lead;
            let mut x = x0;
            let page = this.pages.last_mut().unwrap();
            for (t, f) in line.drain(..) {
                let w: f32 = t.chars().map(|c| f.width(c, size)).sum();
                page.push((this.y, Seg { x, font: f, size, text: t }));
                x += w;
            }
        };
        for (w, f, nl) in words {
            let ww: f32 = w.chars().map(|c| f.width(c, size)).sum();
            if lw + ww > width && !line.is_empty() {
                flush(self, &mut line);
                lw = 0.0;
            }
            // Very long words (URLs, hashes) are cut to fit.
            if ww > width {
                let mut part = String::new();
                let mut pw = 0.0;
                for c in w.chars() {
                    let cw = f.width(c, size);
                    if pw + cw > width {
                        line.push((std::mem::take(&mut part), f));
                        flush(self, &mut line);
                        pw = 0.0;
                    }
                    part.push(c);
                    pw += cw;
                }
                line.push((part, f));
                lw = pw;
            } else {
                line.push((w, f));
                lw += ww;
            }
            if nl {
                flush(self, &mut line);
                lw = 0.0;
            }
        }
        if !line.is_empty() {
            flush(self, &mut line);
        }
    }
}

pub fn write_pdf(d: &Doc, out: &Path) -> Result<(), String> {
    let mut l = PdfLayout::new();
    for b in &d.blocks {
        match b {
            Block::Heading(lvl, r) => {
                let size = match lvl { 1 => 20.0, 2 => 15.5, _ => 12.5 };
                l.need(size * 3.0);
                l.y -= size * 0.5;
                l.paragraph(r, size, MARGIN, Some(Font::Bold), 1.3);
                l.y -= size * 0.35;
            }
            Block::Para(r) => {
                l.paragraph(r, 10.5, MARGIN, None, 1.45);
                l.y -= 7.0;
            }
            Block::Bullet(r) => {
                let start_page = l.pages.len();
                let mut rs = vec![Run { text: "• ".into(), ..Default::default() }];
                rs.extend(r.iter().cloned());
                let _ = start_page;
                l.paragraph(&rs, 10.5, MARGIN + 12.0, None, 1.45);
                l.y -= 2.0;
            }
            Block::Code(c) => {
                for line in c.lines() {
                    l.paragraph(&run(if line.is_empty() { " " } else { line }), 9.0, MARGIN + 8.0, Some(Font::Mono), 1.35);
                }
                l.y -= 8.0;
            }
            Block::Rule => {
                l.need(14.0);
                l.y -= 7.0;
                let page = l.pages.len() as f32 - 1.0;
                l.lines.push((page, l.y, PW - MARGIN));
                l.y -= 7.0;
            }
            Block::Table(rows) => {
                let w = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                let col = (PW - 2.0 * MARGIN) / w as f32;
                for (i, row) in rows.iter().enumerate() {
                    l.need(14.0);
                    l.y -= 13.0;
                    let page_y = l.y;
                    let page = l.pages.last_mut().unwrap();
                    for k in 0..w {
                        let mut t = row.get(k).cloned().unwrap_or_default();
                        let f = if i == 0 { Font::Bold } else { Font::Regular };
                        let max = col - 6.0;
                        while t.chars().map(|c| f.width(c, 9.0)).sum::<f32>() > max && !t.is_empty() {
                            t.pop();
                        }
                        page.push((page_y, Seg { x: MARGIN + col * k as f32, font: f, size: 9.0, text: t }));
                    }
                }
                l.y -= 8.0;
            }
        }
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut font_ids = vec![];
    for base in ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier"] {
        font_ids.push(doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" }));
    }
    let resources = doc.add_object(dictionary! { "Font" => dictionary! {
        "F1" => font_ids[0], "F2" => font_ids[1], "F3" => font_ids[2], "F4" => font_ids[3], "F5" => font_ids[4],
    }});
    let total = l.pages.len();
    let mut kids: Vec<Object> = vec![];
    for (pi, segs) in l.pages.iter().enumerate() {
        let mut ops = vec![];
        for (pg, y, x2) in &l.lines {
            if *pg as usize == pi {
                ops.push(Operation::new("w", vec![0.6.into()]));
                ops.push(Operation::new("RG", vec![0.75.into(), 0.75.into(), 0.75.into()]));
                ops.push(Operation::new("m", vec![MARGIN.into(), (*y).into()]));
                ops.push(Operation::new("l", vec![(*x2).into(), (*y).into()]));
                ops.push(Operation::new("S", vec![]));
            }
        }
        ops.push(Operation::new("BT", vec![]));
        for (y, s) in segs {
            if s.text.trim().is_empty() {
                continue;
            }
            ops.push(Operation::new("Tf", vec![s.font.name().into(), s.size.into()]));
            ops.push(Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), s.x.into(), (*y).into()]));
            ops.push(Operation::new("Tj", vec![Object::String(winansi(&s.text), StringFormat::Literal)]));
        }
        // Footer: page number.
        let foot = format!("{} / {}", pi + 1, total);
        ops.push(Operation::new("Tf", vec!["F1".into(), 8.into()]));
        ops.push(Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), (PW / 2.0 - 10.0).into(), 28.into()]));
        ops.push(Operation::new("Tj", vec![Object::String(winansi(&foot), StringFormat::Literal)]));
        ops.push(Operation::new("ET", vec![]));
        let content = Content { operations: ops };
        let cid = doc.add_object(lopdf::Stream::new(dictionary! {}, content.encode().map_err(|e| e.to_string())?));
        let pid = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => cid, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), PW.into(), PH.into()],
        });
        kids.push(pid.into());
    }
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => total as i64 }));
    let info = doc.add_object(dictionary! {
        "Title" => Object::String(winansi(d.title.as_deref().unwrap_or("")), StringFormat::Literal),
        "Producer" => Object::String(b"FileForge".to_vec(), StringFormat::Literal),
    });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    doc.compress();
    doc.save(out).map(|_| ()).map_err(|e| format!("No se pudo escribir el PDF: {e}"))
}

fn table_of(d: &Doc) -> Vec<Vec<String>> {
    for b in &d.blocks {
        if let Block::Table(t) = b {
            return t.clone();
        }
    }
    // No table: one row per paragraph.
    d.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading(_, r) | Block::Para(r) | Block::Bullet(r) => Some(vec![plain(r)]),
            Block::Code(c) => Some(vec![c.clone()]),
            _ => None,
        })
        .collect()
}

pub fn write_xlsx(sheets: &[(String, Vec<Vec<String>>)], out: &Path) -> Result<(), String> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    for (name, rows) in sheets {
        let ws = wb.add_worksheet();
        let clean: String = name.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect();
        if !clean.trim().is_empty() {
            let _ = ws.set_name(clean);
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let (r, c) = (r as u32, c as u16);
                let res = match cell.trim().parse::<f64>() {
                    Ok(n) if r > 0 && !cell.trim().is_empty() && !cell.starts_with('0') || cell.trim() == "0" => ws.write_number(r, c, n.max(f64::MIN)).map(|_| ()),
                    _ => ws.write_string(r, c, cell).map(|_| ()),
                };
                res.map_err(|e| e.to_string())?;
            }
        }
    }
    wb.save(out).map_err(|e| format!("No se pudo escribir el XLSX: {e}"))
}

pub fn write_csv(rows: &[Vec<String>], out: &Path) -> Result<(), String> {
    let mut w = csv::WriterBuilder::new().flexible(true).from_path(out).map_err(|e| e.to_string())?;
    for r in rows {
        w.write_record(r).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())
}

pub fn rows_to_json(rows: &[Vec<String>]) -> serde_json::Value {
    let Some(head) = rows.first() else { return serde_json::json!([]) };
    serde_json::Value::Array(
        rows[1..]
            .iter()
            .map(|r| {
                let mut m = serde_json::Map::new();
                for (i, h) in head.iter().enumerate() {
                    let v = r.get(i).cloned().unwrap_or_default();
                    let val = v.parse::<i64>().map(serde_json::Value::from).or_else(|_| v.parse::<f64>().map(serde_json::Value::from)).unwrap_or(serde_json::Value::String(v));
                    m.insert(if h.is_empty() { format!("col{}", i + 1) } else { h.clone() }, val);
                }
                serde_json::Value::Object(m)
            })
            .collect(),
    )
}

// ------------------------------------------------------- external tools ----

fn which(names: &[&str], extra: &[&str]) -> Option<PathBuf> {
    let exe = if cfg!(windows) { ".exe" } else { "" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for n in names {
                let c = dir.join(format!("{n}{exe}"));
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    extra.iter().map(PathBuf::from).find(|p| p.is_file())
}

pub fn soffice() -> Option<PathBuf> {
    if let Some(p) = config::get().soffice_path.filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Some(p) = std::env::var_os("FILEFORGE_SOFFICE").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    which(
        &["soffice", "libreoffice"],
        &[
            "/Applications/LibreOffice.app/Contents/MacOS/soffice",
            "C:\\Program Files\\LibreOffice\\program\\soffice.exe",
            "C:\\Program Files (x86)\\LibreOffice\\program\\soffice.exe",
            "/opt/libreoffice/program/soffice",
            "/usr/lib/libreoffice/program/soffice",
        ],
    )
}

pub fn pdftoppm() -> Option<PathBuf> {
    which(&["pdftoppm"], &["/opt/homebrew/bin/pdftoppm", "/usr/local/bin/pdftoppm"])
}

pub fn pdftotext() -> Option<PathBuf> {
    which(&["pdftotext"], &["/opt/homebrew/bin/pdftotext", "/usr/local/bin/pdftotext"])
}

/// Run a child process with cancel support and a hard timeout.
fn run_child(mut cmd: Command, ctx: &Ctx, timeout: Duration) -> Result<(), String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    loop {
        if ctx.cancelled() || start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if ctx.cancelled() { "cancelado".into() } else { "Tiempo de espera agotado".into() });
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                if st.success() {
                    return Ok(());
                }
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                return Err(format!("falló ({st}): {}", err.lines().last().unwrap_or("")));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn libreoffice(input: &Path, to: &str, ctx: &Ctx) -> Result<PathBuf, String> {
    let so = soffice().ok_or("LibreOffice no está instalado")?;
    let work = config::temp_dir("lo")?;
    let profile = work.path().join("profile");
    let outdir = work.path().join("out");
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(so);
    let url = format!("file://{}", profile.display().to_string().replace('\\', "/").trim_start_matches('/').replace(' ', "%20"));
    let url = if url.starts_with("file:///") { url } else { url.replacen("file://", "file:///", 1) };
    cmd.arg(format!("-env:UserInstallation={url}")).args(["--headless", "--norestore", "--nolockcheck", "--convert-to", to, "--outdir"]).arg(&outdir).arg(input);
    run_child(cmd, ctx, Duration::from_secs(600)).map_err(|e| format!("LibreOffice {e}"))?;
    let produced = std::fs::read_dir(&outdir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.is_file()).ok_or("LibreOffice no generó ningún archivo")?;
    // Keep the temp dir alive by moving the file out of it first.
    let keep = config::temp_root().join(format!("lo-{}-{}", std::process::id(), produced.file_name().unwrap().to_string_lossy()));
    std::fs::rename(&produced, &keep).or_else(|_| std::fs::copy(&produced, &keep).map(|_| ())).map_err(|e| e.to_string())?;
    Ok(keep)
}

// ------------------------------------------------------------------ op ----

fn verify(path: &Path, to: &str) -> bool {
    let ok_len = std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
    ok_len
        && match to {
            "pdf" => Document::load(path).is_ok(),
            "docx" | "xlsx" | "pptx" | "odt" => std::fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some(),
            "json" => std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some(),
            "html" | "md" | "txt" | "csv" => std::fs::read(path).map(|b| std::str::from_utf8(&b).is_ok()).unwrap_or(false),
            _ => true,
        }
}

const OFFICE: &[&str] = &["docx", "doc", "odt", "rtf", "pptx", "ppt", "odp", "xlsx", "xls", "ods"];

pub fn convert(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let to = req.opt_str("format").or_else(|| req.opt_str("to")).ok_or("Falta el formato de destino")?.to_lowercase();
    let to = match to.as_str() { "htm" => "html".to_string(), "markdown" => "md".to_string(), "jpeg" => "jpg".to_string(), t => t.to_string() };
    let engine = req.opt_str("engine").unwrap_or_else(|| "auto".into());
    let n = req.inputs.len();
    per_file(req, ctx, |i, input| {
        let src = ext_of(input);
        if src == to {
            return Err(format!("El archivo ya es .{to}"));
        }
        ctx.file_progress(i, n, 0.1);
        // PDF pages → images (poppler).
        if src == "pdf" && (to == "png" || to == "jpg") {
            let bin = pdftoppm().ok_or("Para PDF → imagen hace falta pdftoppm (poppler-utils)")?;
            let work = config::temp_dir("pdfimg")?;
            let mut cmd = Command::new(bin);
            cmd.arg(if to == "png" { "-png" } else { "-jpeg" }).args(["-r", &req.opt_u64("dpi").unwrap_or(150).clamp(36, 600).to_string()]);
            if let Some(p) = req.opt_u64("page") {
                cmd.args(["-f", &p.to_string(), "-l", &p.to_string()]);
            }
            cmd.arg(input).arg(work.path().join("page"));
            run_child(cmd, ctx, Duration::from_secs(900)).map_err(|e| format!("pdftoppm {e}"))?;
            let mut pages: Vec<PathBuf> = std::fs::read_dir(work.path()).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
            pages.sort();
            if pages.is_empty() {
                return Err("pdftoppm no generó páginas".into());
            }
            let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
            for (k, p) in pages.iter().enumerate() {
                let name = format!("{stem}-{}.{to}", k + 1);
                let target = req.output_dir.clone().unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")).to_path_buf()).join(name);
                let out = TempOutput::new(super::unique_path(&target));
                std::fs::copy(p, &out.tmp).map_err(|e| e.to_string())?;
                let ok = super::image_ops::verify(&out.tmp, None);
                let path = out.commit()?;
                ctx.output(Some(input), path, ok)?;
            }
            return Ok(());
        }
        let use_lo = match engine.as_str() {
            "native" => false,
            "libreoffice" => true,
            _ => soffice().is_some() && (OFFICE.contains(&src.as_str()) || (src == "html" && to == "pdf")) && ["pdf", "docx", "odt", "rtf", "doc", "html", "txt", "xlsx", "csv", "pptx"].contains(&to.as_str()),
        };
        let out = TempOutput::new(req.out_path_for(input, &to));
        let mut note = "nativa";
        if use_lo {
            ctx.set_current(input, format!("{}/{} · LibreOffice", i + 1, n));
            let produced = libreoffice(input, &to, ctx)?;
            std::fs::rename(&produced, &out.tmp).or_else(|_| std::fs::copy(&produced, &out.tmp).map(|_| ())).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&produced);
            note = "LibreOffice";
        } else {
            if ["doc", "ppt", "odp"].contains(&src.as_str()) {
                return Err(format!(".{src} es un formato binario antiguo: instala LibreOffice para convertirlo"));
            }
            if to == "doc" || to == "pptx" || to == "odt" || to == "rtf" {
                if to == "rtf" {
                    let d = read_any(input)?;
                    std::fs::write(&out.tmp, write_rtf(&d)).map_err(|e| e.to_string())?;
                } else {
                    return Err(format!("Convertir a .{to} necesita LibreOffice instalado"));
                }
            } else {
                let tabular = ["xlsx", "xls", "xlsm", "ods", "csv", "tsv"].contains(&src.as_str());
                match to.as_str() {
                    "xlsx" if tabular => write_xlsx(&read_table(input)?, &out.tmp)?,
                    "csv" if tabular => write_csv(&read_table(input)?.into_iter().next().map(|s| s.1).unwrap_or_default(), &out.tmp)?,
                    "json" if tabular => std::fs::write(&out.tmp, serde_json::to_string_pretty(&rows_to_json(&read_table(input)?.into_iter().next().map(|s| s.1).unwrap_or_default())).unwrap()).map_err(|e| e.to_string())?,
                    _ => {
                        ctx.set_current(input, format!("{}/{} · leyendo", i + 1, n));
                        let mut d = read_any(input)?;
                        if d.title.is_none() {
                            d.title = input.file_stem().map(|s| s.to_string_lossy().to_string());
                        }
                        ctx.file_progress(i, n, 0.5);
                        ctx.check()?;
                        match to.as_str() {
                            "txt" => std::fs::write(&out.tmp, write_txt(&d)).map_err(|e| e.to_string())?,
                            "md" => std::fs::write(&out.tmp, write_md(&d)).map_err(|e| e.to_string())?,
                            "html" => std::fs::write(&out.tmp, write_html(&d)).map_err(|e| e.to_string())?,
                            "docx" => write_docx(&d, &out.tmp)?,
                            "pdf" => write_pdf(&d, &out.tmp)?,
                            "xlsx" => write_xlsx(&[("Hoja1".into(), table_of(&d))], &out.tmp)?,
                            "csv" => write_csv(&table_of(&d), &out.tmp)?,
                            "json" => std::fs::write(&out.tmp, serde_json::to_string_pretty(&rows_to_json(&table_of(&d))).unwrap()).map_err(|e| e.to_string())?,
                            other => return Err(format!("Destino no soportado: {other}")),
                        }
                    }
                }
            }
        }
        ctx.check()?;
        let ok = verify(&out.tmp, &to);
        if !ok {
            return Err(format!("La salida .{to} no pasó la verificación"));
        }
        let path = out.commit()?;
        ctx.message(format!("Conversión {note}"));
        ctx.output(Some(input), path, ok)
    })
}

pub fn write_rtf(d: &Doc) -> String {
    let enc = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '\\' => "\\\\".into(),
                '{' => "\\{".into(),
                '}' => "\\}".into(),
                '\n' => "\\line ".into(),
                '\t' => "\\tab ".into(),
                c if (c as u32) < 128 => c.to_string(),
                c => format!("\\u{}?", c as u32 as i16),
            })
            .collect()
    };
    let runs = |rs: &[Run]| -> String {
        rs.iter()
            .map(|r| {
                let mut t = enc(&r.text);
                if r.bold {
                    t = format!("{{\\b {t}}}");
                }
                if r.italic {
                    t = format!("{{\\i {t}}}");
                }
                if r.code {
                    t = format!("{{\\f1 {t}}}");
                }
                t
            })
            .collect()
    };
    let mut s = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fswiss Helvetica;}{\\f1\\fmodern Courier New;}}\\fs22\n");
    for b in &d.blocks {
        match b {
            Block::Heading(l, r) => s += &format!("{{\\pard\\sb240\\sa120\\b\\fs{} {}\\par}}\n", match l { 1 => 36, 2 => 30, _ => 26 }, runs(r)),
            Block::Para(r) => s += &format!("{{\\pard\\sa160 {}\\par}}\n", runs(r)),
            Block::Bullet(r) => s += &format!("{{\\pard\\li360\\sa60 \\u8226? {}\\par}}\n", runs(r)),
            Block::Code(c) => s += &format!("{{\\pard\\f1\\fs19 {}\\par}}\n", enc(c)),
            Block::Rule => s += "{\\pard\\brdrb\\brdrs\\brdrw10\\brsp20 \\par}\n",
            Block::Table(rows) => {
                for row in rows {
                    s += &format!("{{\\pard {}\\par}}\n", enc(&row.join("\t")));
                }
            }
        }
    }
    s + "}\n"
}
