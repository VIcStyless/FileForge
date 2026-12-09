use super::{per_file, Ctx, Request, TempOutput};
use crate::config;
use image::codecs::avif::AvifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

pub const FORMATS: &[&str] = &["png", "jpeg", "webp", "avif", "bmp", "gif", "tiff", "ico", "tga", "qoi"];

pub fn open_limited(path: &Path) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(config::get().max_image_alloc_mb * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|e| format!("No se pudo leer la imagen: {e}"))
}

/// Re-open the written file and parse its header: proves it is a valid image.
pub fn verify(path: &Path, hint: Option<ImageFormat>) -> bool {
    // AVIF is encode-only in the image crate (no dav1d): check the ISO-BMFF brand.
    if let Ok(mut f) = File::open(path) {
        let mut head = [0u8; 12];
        if std::io::Read::read_exact(&mut f, &mut head).is_ok() && &head[4..8] == b"ftyp" && (&head[8..12] == b"avif" || &head[8..12] == b"avis") {
            return f.metadata().map(|m| m.len() > 64).unwrap_or(false);
        }
    }
    ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .map(|mut r| {
            if r.format().is_none() {
                if let Some(h) = hint {
                    r.set_format(h);
                }
            }
            r
        })
        .and_then(|r| r.into_dimensions().ok())
        .map(|(w, h)| w > 0 && h > 0)
        .unwrap_or(false)
}

pub fn convert(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let format = req.opt_str("format").unwrap_or_else(|| "png".into()).to_lowercase();
    let format = if format == "jpg" { "jpeg".to_string() } else { format };
    if !FORMATS.contains(&format.as_str()) {
        return Err(format!("Formato de imagen no soportado: {format}"));
    }
    let quality = req.opt_u64("quality").unwrap_or(85).clamp(1, 100) as u8;
    let max_w = req.opt_u64("max_width").map(|v| v as u32);
    let max_h = req.opt_u64("max_height").map(|v| v as u32);
    let n = req.inputs.len();

    per_file(req, ctx, |i, input| {
        let mut img = open_limited(input)?;
        ctx.file_progress(i, n, 0.35);
        ctx.check()?;

        if max_w.is_some() || max_h.is_some() {
            let w = max_w.unwrap_or(u32::MAX).min(img.width());
            let h = max_h.unwrap_or(u32::MAX).min(img.height());
            if w < img.width() || h < img.height() {
                img = img.resize(w, h, FilterType::Lanczos3);
            }
        }
        if format == "ico" && (img.width() > 256 || img.height() > 256) {
            img = img.resize(256, 256, FilterType::Lanczos3);
        }
        ctx.file_progress(i, n, 0.6);
        ctx.check()?;

        let ext = if format == "jpeg" { "jpg" } else { format.as_str() };
        let out = TempOutput::new(req.out_path_for(input, ext));
        {
            let mut w = BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?);
            let r = match format.as_str() {
                "jpeg" => DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(JpegEncoder::new_with_quality(&mut w, quality)),
                "webp" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(WebPEncoder::new_lossless(&mut w)),
                "avif" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(AvifEncoder::new_with_speed_quality(&mut w, 6, quality)),
                "gif" | "ico" | "qoi" | "tga" => DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut w, ImageFormat::from_extension(ext).unwrap()),
                "bmp" | "tiff" | "png" => img.write_to(&mut w, ImageFormat::from_extension(ext).unwrap()),
                _ => unreachable!(),
            };
            r.map_err(|e| format!("No se pudo codificar {format}: {e}"))?;
            std::io::Write::flush(&mut w).map_err(|e| e.to_string())?;
        }
        ctx.check()?;
        let ok = verify(&out.tmp, ImageFormat::from_extension(ext));
        if !ok {
            return Err("La imagen generada no pasó la verificación".into());
        }
        let path = out.commit()?;
        ctx.output(Some(input), path, ok)
    })
}
