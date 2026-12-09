use fileforge_engine::jobs::{self, State, Status};
use fileforge_engine::ops::Request;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(op: &str, inputs: &[&Path], out_dir: &Path, options: serde_json::Value) -> Status {
    let req: Request = serde_json::from_value(serde_json::json!({
        "op": op,
        "inputs": inputs,
        "output_dir": out_dir,
        "options": options,
    }))
    .unwrap();
    let id = jobs::submit(req).expect("submit");
    jobs::wait(id, |_| {}).unwrap()
}

fn png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255]));
    let p = dir.join(name);
    img.save(&p).unwrap();
    p
}

fn assert_done(s: &Status) {
    assert_eq!(s.state, State::Done, "{s:#?}");
    assert!(s.outputs.iter().all(|o| o.verified && o.bytes > 0), "{s:#?}");
    assert_eq!(s.progress, 1.0);
}

fn no_temp_files(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().to_string();
        assert!(!n.contains("fileforge-tmp"), "temp file left behind: {n}");
    }
}

#[test]
fn image_convert_all_formats_and_resize() {
    let d = tempfile::tempdir().unwrap();
    let src = png(d.path(), "pic.png", 640, 480);
    for fmt in ["jpeg", "webp", "avif", "bmp", "gif", "tiff", "ico", "tga", "qoi", "png"] {
        let s = run("image.convert", &[&src], d.path(), serde_json::json!({"format": fmt, "max_width": 320, "quality": 80}));
        assert_done(&s);
        let out = &s.outputs[0].path;
        if fmt == "avif" {
            continue; // the image crate cannot decode AVIF; the engine checks its header
        }
        let (w, h) = image::image_dimensions(out).unwrap();
        if fmt == "ico" {
            assert!(w <= 256 && h <= 256);
        } else {
            assert_eq!((w, h), (320, 240), "{fmt}");
        }
    }
    // png → png must not overwrite the source.
    assert!(d.path().join("pic (1).png").exists());
    no_temp_files(d.path());
}

#[test]
fn image_corrupt_input_reports_error() {
    let d = tempfile::tempdir().unwrap();
    let bad = d.path().join("bad.png");
    std::fs::write(&bad, b"not an image").unwrap();
    let good = png(d.path(), "good.png", 10, 10);
    let s = run("image.convert", &[&bad, &good], d.path(), serde_json::json!({"format": "jpeg"}));
    assert_eq!(s.state, State::Partial);
    assert_eq!(s.outputs.len(), 1);
    assert_eq!(s.errors.len(), 1);
    no_temp_files(d.path());
}

#[test]
fn pdf_from_images_merge_split() {
    let d = tempfile::tempdir().unwrap();
    let a = png(d.path(), "a.png", 200, 300);
    let b = png(d.path(), "b.png", 300, 200);
    let s = run("pdf.from_images", &[&a, &b], d.path(), serde_json::json!({}));
    assert_done(&s);
    let pdf1 = PathBuf::from(&s.outputs[0].path);
    assert_eq!(lopdf::Document::load(&pdf1).unwrap().get_pages().len(), 2);

    let s = run("pdf.merge", &[&pdf1, &pdf1], d.path(), serde_json::json!({}));
    assert_done(&s);
    let merged = PathBuf::from(&s.outputs[0].path);
    assert_eq!(lopdf::Document::load(&merged).unwrap().get_pages().len(), 4);

    let s = run("pdf.split", &[&merged], d.path(), serde_json::json!({}));
    assert_done(&s);
    assert_eq!(s.outputs.len(), 4);
    for o in &s.outputs {
        assert_eq!(lopdf::Document::load(&o.path).unwrap().get_pages().len(), 1);
    }
    no_temp_files(d.path());
}

#[test]
fn zip_and_targz_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("docs");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(folder.join("a.txt"), "hola").unwrap();
    std::fs::write(folder.join("sub/b.txt"), vec![b'x'; 200_000]).unwrap();
    let out = d.path().join("out");

    let cases = [
        ("archive.zip", serde_json::json!({})),
        ("archive.tar_gz", serde_json::json!({})),
        ("archive.create", serde_json::json!({ "format": "7z" })),
        ("archive.create", serde_json::json!({ "format": "tar" })),
        ("archive.create", serde_json::json!({ "format": "tar.bz2" })),
        ("archive.create", serde_json::json!({ "format": "tar.xz" })),
    ];
    for (op, opts) in cases {
        let s = run(op, &[&folder], &out, opts.clone());
        assert_done(&s);
        let arc = PathBuf::from(&s.outputs[0].path);
        let listed = fileforge_engine::ops::archive::list(&arc).unwrap();
        assert_eq!(listed["count"].as_u64().unwrap() >= 2, true, "{opts}");
        assert_eq!(fileforge_engine::ops::archive::test_archive(&arc).unwrap()["ok"], true, "{opts}");
        let x = run("archive.extract", &[&arc], &out, serde_json::json!({}));
        assert_done(&x);
        // A single top-level folder is extracted as-is (no "docs/docs" nesting).
        let root = PathBuf::from(&x.outputs[0].path);
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "hola", "{opts}");
        assert_eq!(std::fs::read(root.join("sub/b.txt")).unwrap().len(), 200_000, "{opts}");
    }
    no_temp_files(&out);
}

#[test]
fn zip_slip_is_blocked() {
    let d = tempfile::tempdir().unwrap();
    let evil = d.path().join("evil.zip");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&evil).unwrap());
        z.start_file("../../escaped.txt", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"x").unwrap();
        z.start_file("ok.txt", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"y").unwrap();
        z.finish().unwrap();
    }
    let out = d.path().join("x/y");
    let s = run("archive.extract", &[&evil], &out, serde_json::json!({}));
    assert_done(&s);
    assert!(!d.path().join("escaped.txt").exists());
    assert!(!d.path().join("x/escaped.txt").exists());
    assert!(PathBuf::from(&s.outputs[0].path).join("ok.txt").exists());
}

#[test]
fn data_conversions() {
    let d = tempfile::tempdir().unwrap();
    let csv = d.path().join("t.csv");
    std::fs::write(&csv, "name,qty\nmanzana,3\n\"pera, verde\",5\n").unwrap();
    let s = run("data.convert", &[&csv], d.path(), serde_json::json!({}));
    assert_done(&s);
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&s.outputs[0].path).unwrap()).unwrap();
    assert_eq!(json[1]["name"], "pera, verde");

    let s = run("data.convert", &[Path::new(&s.outputs[0].path)], d.path(), serde_json::json!({}));
    assert_done(&s);
    assert!(std::fs::read_to_string(&s.outputs[0].path).unwrap().contains("\"pera, verde\",5"));

    let md = d.path().join("readme.md");
    std::fs::write(&md, "# Hola\n\n| a | b |\n|---|---|\n| 1 | 2 |\n").unwrap();
    let s = run("data.convert", &[&md], d.path(), serde_json::json!({}));
    assert_done(&s);
    let html = std::fs::read_to_string(&s.outputs[0].path).unwrap();
    assert!(html.contains("<h1>Hola</h1>") && html.contains("<table>"));
}

fn have_ffmpeg() -> bool {
    fileforge_engine::ops::media::ffmpeg().is_some() && fileforge_engine::ops::media::ffprobe().is_some()
}

fn synth_video(dir: &Path, secs: u32) -> PathBuf {
    let p = dir.join("clip.mkv");
    let ok = Command::new(fileforge_engine::ops::media::ffmpeg().unwrap())
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=320x240:rate=25:duration={secs}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={secs}"))
        .args(["-c:v", "ffv1", "-c:a", "pcm_s16le", "-shortest"])
        .arg(&p)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    p
}

#[test]
fn media_presets() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg no disponible: prueba omitida");
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let clip = synth_video(d.path(), 2);
    for preset in ["mp3", "m4a", "opus", "flac", "wav", "mp4", "webm", "mkv", "gif"] {
        let s = run("media.convert", &[&clip], d.path(), serde_json::json!({"preset": preset, "max_height": 120}));
        assert_done(&s);
        assert!(s.outputs[0].path.ends_with(preset), "{preset}");
    }
    no_temp_files(d.path());
}

#[test]
fn media_cancel_kills_ffmpeg_and_cleans_up() {
    if !have_ffmpeg() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let clip = synth_video(d.path(), 40);
    let req: Request = serde_json::from_value(serde_json::json!({
        "op": "media.convert", "inputs": [clip], "output_dir": d.path(),
        "options": {"preset": "webm", "crf": 14}
    }))
    .unwrap();
    let id = jobs::submit(req).unwrap();
    // Wait for real progress, then cancel.
    let start = std::time::Instant::now();
    loop {
        let s = jobs::status(id).unwrap();
        if s.progress > 0.0 || start.elapsed().as_secs() > 20 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(jobs::status(id).unwrap().progress > 0.0, "no real progress reported");
    jobs::cancel(id);
    let s = jobs::wait(id, |_| {}).unwrap();
    assert_eq!(s.state, State::Cancelled);
    assert!(s.outputs.is_empty());
    no_temp_files(d.path());
    assert!(!d.path().join("clip.webm").exists());
}

#[test]
fn concurrency_limit_is_respected() {
    let mut c = fileforge_engine::config::get();
    c.max_concurrency = 1;
    fileforge_engine::config::set(c);
    let d = tempfile::tempdir().unwrap();
    let src = png(d.path(), "big.png", 1500, 1500);
    let ids: Vec<u64> = (0..3)
        .map(|_| {
            jobs::submit(serde_json::from_value(serde_json::json!({
                "op": "image.convert", "inputs": [src], "output_dir": d.path(), "options": {"format": "avif"}
            })).unwrap())
            .unwrap()
        })
        .collect();
    let mut max_running = 0;
    loop {
        let st: Vec<Status> = ids.iter().map(|i| jobs::status(*i).unwrap()).collect();
        max_running = max_running.max(st.iter().filter(|s| s.state == State::Running).count());
        if st.iter().all(|s| s.state.is_final()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Other tests run in parallel in this process and also take slots, so only
    // the upper bound is meaningful here.
    assert!(max_running <= 1, "max_running = {max_running}");
    let mut c = fileforge_engine::config::get();
    c.max_concurrency = 4;
    fileforge_engine::config::set(c);
}

#[test]
fn ffi_roundtrip() {
    use fileforge_engine::ffi::*;
    use std::ffi::{CStr, CString};
    let read = |p: *mut std::ffi::c_char| {
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().to_string();
        unsafe { ff_free(p) };
        serde_json::from_str::<serde_json::Value>(&s).unwrap()
    };
    let info = read(ff_info());
    assert!(info["ops"].as_array().unwrap().len() >= 9);
    let bad = CString::new("{nope").unwrap();
    assert!(read(unsafe { ff_submit(bad.as_ptr()) })["error"].is_string());
    let missing = CString::new(r#"{"op":"image.convert","inputs":["/no/such/file.png"]}"#).unwrap();
    assert!(read(unsafe { ff_submit(missing.as_ptr()) })["error"].as_str().unwrap().contains("No existe"));
    assert!(read(ff_jobs()).is_array());
}

#[test]
fn documents_native_pipeline() {
    let d = tempfile::tempdir().unwrap();
    let md = d.path().join("informe.md");
    std::fs::write(&md, "# Informe\n\nTexto con **negrita** y acentos: áéíóú ñ €.\n\n- uno\n- dos\n\n| a | b |\n|---|---|\n| 1 | 2 |\n").unwrap();
    let out = d.path().join("out");
    for to in ["pdf", "docx", "html", "txt", "rtf"] {
        let s = run("doc.convert", &[&md], &out, serde_json::json!({ "format": to, "engine": "native" }));
        assert_done(&s);
        assert!(s.outputs[0].verified, "{to}");
    }
    let pdf = out.join("informe.pdf");
    assert_eq!(lopdf::Document::load(&pdf).unwrap().get_pages().len(), 1);
    // DOCX written by us reads back with structure and text intact.
    let back = run("doc.convert", &[&out.join("informe.docx")], &d.path().join("back"), serde_json::json!({ "format": "md" }));
    assert_done(&back);
    let text = std::fs::read_to_string(&back.outputs[0].path).unwrap();
    assert!(text.contains("# Informe"), "{text}");
    assert!(text.contains("**negrita**"), "{text}");
    assert!(text.contains("- uno"), "{text}");
    assert!(!text.contains("•"), "{text}");
    // CSV -> XLSX -> JSON keeps types.
    let csv = d.path().join("datos.csv");
    std::fs::write(&csv, "nombre,edad\nAna,31\n").unwrap();
    let x = run("doc.convert", &[&csv], &out, serde_json::json!({ "format": "xlsx" }));
    assert_done(&x);
    let j = run("doc.convert", &[&PathBuf::from(&x.outputs[0].path)], &out, serde_json::json!({ "format": "json" }));
    assert_done(&j);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&j.outputs[0].path).unwrap()).unwrap();
    assert_eq!(v[0]["nombre"], "Ana");
    assert_eq!(v[0]["edad"], 31);
    no_temp_files(&out);
}

#[test]
fn routing_and_tools() {
    use fileforge_engine::ops;
    assert_eq!(ops::route(std::path::Path::new("/x/a.png"), "webp").unwrap().0, "image.convert");
    assert_eq!(ops::route(std::path::Path::new("/x/a.mp4"), "mp3").unwrap().0, "media.convert");
    assert_eq!(ops::route(std::path::Path::new("/x/a.docx"), "pdf").unwrap().0, "doc.convert");
    assert_eq!(ops::route(std::path::Path::new("/x/a.png"), "pdf").unwrap().0, "pdf.from_images");
    assert!(ops::route(std::path::Path::new("/x/a.mp3"), "mp4").is_err());
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("abc.txt");
    std::fs::write(&f, "abc").unwrap();
    let h = ops::tools::hash_file(&f, &["sha256", "md5", "crc32"], None).unwrap();
    assert_eq!(h["sha256"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(h["md5"], "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(h["crc32"], "352441c2");
    let qr = ops::tools::qr(&serde_json::json!({ "text": "FileForge" })).unwrap();
    assert!(qr["svg"].as_str().unwrap().starts_with("<svg"));
    let plan = ops::tools::rename_plan(&serde_json::json!({ "paths": [f], "template": "doc_{n}" })).unwrap();
    assert_eq!(plan[0]["name"], "doc_01.txt");
    let det = ops::inspect::detect(&f).unwrap();
    assert_eq!(det.kind, "text");
}
