//! PDF operations with lopdf (pure Rust).

use super::{image_ops, per_file, Ctx, Request, TempOutput};
use image::codecs::jpeg::JpegEncoder;
use image::DynamicImage;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::Path;

pub fn verify(path: &Path) -> bool {
    Document::load(path).map(|d| !d.get_pages().is_empty()).unwrap_or(false)
}

fn save(doc: &mut Document, out: &TempOutput) -> Result<(), String> {
    doc.compress();
    doc.save(&out.tmp).map(|_| ()).map_err(|e| format!("No se pudo escribir el PDF: {e}"))
}

/// Merge all input PDFs (in order) into one document.
pub fn merge(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let n = req.inputs.len();
    let mut max_id = 1;
    let mut page_order: Vec<(ObjectId, Object)> = Vec::new();
    let mut objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    for (i, input) in req.inputs.iter().enumerate() {
        ctx.check()?;
        ctx.set_current(input, format!("Leyendo {}/{}", i + 1, n));
        let mut doc = Document::load(input).map_err(|e| format!("{}: no es un PDF válido ({e})", input.display()))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, id) in doc.get_pages() {
            let page = doc.get_object(id).map_err(|e| e.to_string())?.to_owned();
            page_order.push((id, page));
        }
        objects.extend(doc.objects);
        ctx.file_progress(i, n + 1, 1.0);
    }

    let mut out_doc = Document::with_version("1.5");
    let mut catalog: Option<(ObjectId, Object)> = None;
    let mut pages_root: Option<(ObjectId, Object)> = None;

    for (id, obj) in objects {
        match obj.type_name().unwrap_or(b"") {
            b"Catalog" => {
                if catalog.is_none() {
                    catalog = Some((id, obj));
                }
            }
            b"Pages" => {
                if let Ok(dict) = obj.as_dict() {
                    let mut dict = dict.clone();
                    if let Some((_, Object::Dictionary(old))) = &pages_root {
                        dict.extend(old);
                    }
                    let keep = pages_root.as_ref().map(|(k, _)| *k).unwrap_or(id);
                    pages_root = Some((keep, Object::Dictionary(dict)));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                out_doc.objects.insert(id, obj);
            }
        }
    }
    let (pages_id, pages_obj) = pages_root.ok_or("Ningún PDF tiene páginas")?;
    let (catalog_id, catalog_obj) = catalog.ok_or("PDF sin catálogo")?;

    for (id, obj) in &page_order {
        if let Ok(dict) = obj.as_dict() {
            let mut dict = dict.clone();
            dict.set("Parent", pages_id);
            out_doc.objects.insert(*id, Object::Dictionary(dict));
        }
    }
    if let Ok(dict) = pages_obj.as_dict() {
        let mut dict = dict.clone();
        dict.set("Count", page_order.len() as u32);
        dict.set("Kids", page_order.iter().map(|(id, _)| Object::Reference(*id)).collect::<Vec<_>>());
        out_doc.objects.insert(pages_id, Object::Dictionary(dict));
    }
    if let Ok(dict) = catalog_obj.as_dict() {
        let mut dict = dict.clone();
        dict.set("Pages", pages_id);
        dict.remove(b"Outlines");
        out_doc.objects.insert(catalog_id, Object::Dictionary(dict));
    }
    out_doc.trailer.set("Root", catalog_id);
    out_doc.max_id = out_doc.objects.len() as u32;
    out_doc.renumber_objects();

    ctx.check()?;
    let out = TempOutput::new(req.single_output("merged.pdf"));
    save(&mut out_doc, &out)?;
    let ok = verify(&out.tmp);
    if !ok {
        return Err("El PDF unido no pasó la verificación".into());
    }
    let path = out.commit()?;
    ctx.output(None, path, ok)
}

/// One PDF per page: `name-p1.pdf`, `name-p2.pdf`…
pub fn split(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let n = req.inputs.len();
    per_file(req, ctx, |i, input| {
        let doc = Document::load(input).map_err(|e| format!("No es un PDF válido: {e}"))?;
        let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
        let total = pages.len();
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("page").to_string();
        for (k, page) in pages.iter().enumerate() {
            ctx.check()?;
            let mut one = doc.clone();
            let others: Vec<u32> = pages.iter().copied().filter(|p| p != page).collect();
            one.delete_pages(&others);
            one.prune_objects();
            let target = req.out_path_for(&input.with_file_name(format!("{stem}-p{page}.pdf")), "pdf");
            let out = TempOutput::new(target);
            save(&mut one, &out)?;
            let ok = verify(&out.tmp);
            if !ok {
                return Err(format!("La página {page} no pasó la verificación"));
            }
            let path = out.commit()?;
            ctx.output(Some(input), path, ok)?;
            ctx.file_progress(i, n, (k + 1) as f64 / total as f64);
        }
        Ok(())
    })
}

/// Build a PDF with one page per image (page size = image size at 96 dpi).
pub fn from_images(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let n = req.inputs.len();
    let quality = req.opt_u64("quality").unwrap_or(90).clamp(30, 100) as u8;
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = vec![];

    for (i, input) in req.inputs.iter().enumerate() {
        ctx.check()?;
        ctx.set_current(input, format!("{}/{}", i + 1, n));
        let img = match image_ops::open_limited(input) {
            Ok(img) => img,
            Err(e) => {
                ctx.error(input, e);
                continue;
            }
        };
        let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
        let (w, h) = (rgb.width(), rgb.height());
        let mut jpeg = Vec::new();
        rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, quality)).map_err(|e| e.to_string())?;

        let img_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => w as i64, "Height" => h as i64,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg,
        ));
        let (pw, ph) = (w as f32 * 0.75, h as f32 * 0.75);
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new("cm", vec![pw.into(), 0.into(), 0.into(), ph.into(), 0.into(), 0.into()]),
                Operation::new("Do", vec!["Im0".into()]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().map_err(|e| e.to_string())?));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
        });
        kids.push(page_id.into());
        ctx.file_progress(i, n + 1, 1.0);
    }
    if kids.is_empty() {
        return Err("Ninguna imagen se pudo leer".into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);

    ctx.check()?;
    let out = TempOutput::new(req.single_output("images.pdf"));
    save(&mut doc, &out)?;
    let ok = verify(&out.tmp);
    if !ok {
        return Err("El PDF generado no pasó la verificación".into());
    }
    let path = out.commit()?;
    ctx.output(None, path, ok)
}
