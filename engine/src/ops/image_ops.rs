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

pub const FORMATS: &[&str] = &["png", "jpeg", "webp", "avif", "bmp", "gif", "tiff", "ico", "tga", "qoi", "svg"];

fn is_svg(path: &Path) -> bool {
    let ext = super::ext_of(path);
    if ext == "svg" || ext == "svgz" {
        return true;
    }
    let mut head = [0u8; 512];
    let n = File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    let s = String::from_utf8_lossy(&head[..n]);
    s.trim_start().starts_with("<svg") || (s.trim_start().starts_with("<?xml") && s.contains("<svg"))
}

/// Rasterize an SVG. `target` (w, h) scales it to fit; otherwise intrinsic size.
pub fn render_svg(path: &Path, target: Option<(u32, u32)>) -> Result<DynamicImage, String> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(&data, &opt, &Default::default()).map_err(|e| format!("SVG no válido: {e}"))?;
    let size = tree.size();
    let (sw, sh) = (size.width().max(1.0), size.height().max(1.0));
    let scale = match target {
        Some((w, h)) => (w as f32 / sw).min(h as f32 / sh),
        None => 1.0,
    };
    let (w, h) = (((sw * scale).round() as u32).clamp(1, 16384), ((sh * scale).round() as u32).clamp(1, 16384));
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("SVG demasiado grande")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pm.as_mut());
    let mut rgba = image::RgbaImage::new(w, h);
    for (i, px) in pm.pixels().iter().enumerate() {
        let c = px.demultiply();
        rgba.put_pixel(i as u32 % w, i as u32 / w, image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]));
    }
    Ok(DynamicImage::ImageRgba8(rgba))
}

pub fn open_limited(path: &Path) -> Result<DynamicImage, String> {
    if is_svg(path) {
        return render_svg(path, None);
    }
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
    let format = match format.as_str() { "jpg" => "jpeg".to_string(), "tif" => "tiff".to_string(), f => f.to_string() };
    if !FORMATS.contains(&format.as_str()) {
        return Err(format!("Formato de imagen no soportado: {format}"));
    }
    let quality = req.opt_u64("quality").unwrap_or(85).clamp(1, 100) as u8;
    let lossless = req.opt_bool("lossless");
    // Exact size (`width`/`height` + `mode` fit|exact|fill) or "no larger than" (`max_*`).
    let want_w = req.opt_u64("width").map(|v| v as u32);
    let want_h = req.opt_u64("height").map(|v| v as u32);
    let mode = req.opt_str("mode").unwrap_or_else(|| "fit".into());
    let max_w = req.opt_u64("max_width").map(|v| v as u32);
    let max_h = req.opt_u64("max_height").map(|v| v as u32);
    let n = req.inputs.len();

    per_file(req, ctx, |i, input| {
        let mut img = if is_svg(input) && (want_w.is_some() || want_h.is_some()) {
            render_svg(input, Some((want_w.unwrap_or(u32::MAX / 2), want_h.unwrap_or(u32::MAX / 2))))?
        } else {
            open_limited(input)?
        };
        ctx.file_progress(i, n, 0.35);
        ctx.check()?;

        if want_w.is_some() || want_h.is_some() {
            let (w0, h0) = (img.width() as f64, img.height() as f64);
            let w = want_w.unwrap_or_else(|| (w0 * want_h.unwrap() as f64 / h0).round() as u32).max(1);
            let h = want_h.unwrap_or_else(|| (h0 * want_w.unwrap() as f64 / w0).round() as u32).max(1);
            img = match mode.as_str() {
                "exact" => img.resize_exact(w, h, FilterType::Lanczos3),
                "fill" => img.resize_to_fill(w, h, FilterType::Lanczos3),
                _ => img.resize(w, h, FilterType::Lanczos3),
            };
        } else if max_w.is_some() || max_h.is_some() {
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

        let ext = match format.as_str() { "jpeg" => "jpg", f => f };
        let out = TempOutput::new(req.out_path_for(input, ext));
        {
            let mut w = BufWriter::new(File::create(&out.tmp).map_err(|e| e.to_string())?);
            let r = match format.as_str() {
                "jpeg" => DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(JpegEncoder::new_with_quality(&mut w, quality)),
                "webp" if lossless || quality >= 100 => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(WebPEncoder::new_lossless(&mut w)),
                "webp" => {
                    let rgba = img.to_rgba8();
                    let mem = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height()).encode(quality as f32);
                    std::io::Write::write_all(&mut w, &mem).map_err(|e| image::ImageError::IoError(e))
                }
                "avif" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(AvifEncoder::new_with_speed_quality(&mut w, 6, quality)),
                "png" => {
                    use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
                    let ct = if req.opt_bool("optimize") || quality < 85 { CompressionType::Best } else { CompressionType::Default };
                    img.write_with_encoder(PngEncoder::new_with_quality(&mut w, ct, PngFilter::Adaptive))
                }
                "svg" => {
                    // SVG container with the raster embedded (no vectorization).
                    let mut png = std::io::Cursor::new(vec![]);
                    img.write_to(&mut png, ImageFormat::Png).and_then(|_| {
                        use base64::Engine;
                        let b64 = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
                        let svg = format!(
                            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><image width=\"{w}\" height=\"{h}\" href=\"data:image/png;base64,{b64}\"/></svg>\n",
                            w = img.width(),
                            h = img.height()
                        );
                        std::io::Write::write_all(&mut w, svg.as_bytes()).map_err(image::ImageError::IoError)
                    })
                }
                "gif" | "ico" | "qoi" | "tga" => DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut w, ImageFormat::from_extension(ext).unwrap()),
                "bmp" | "tiff" => img.write_to(&mut w, ImageFormat::from_extension(ext).unwrap()),
                _ => unreachable!(),
            };
            r.map_err(|e| format!("No se pudo codificar {format}: {e}"))?;
            std::io::Write::flush(&mut w).map_err(|e| e.to_string())?;
        }
        ctx.check()?;
        let ok = if format == "svg" { is_svg(&out.tmp) && render_svg(&out.tmp, Some((64, 64))).is_ok() } else { verify(&out.tmp, ImageFormat::from_extension(ext)) };
        if !ok {
            return Err("La imagen generada no pasó la verificación".into());
        }
        let path = out.commit()?;
        ctx.output(Some(input), path, ok)
    })
}
