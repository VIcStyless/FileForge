//! Audio/video through the FFmpeg executable. The engine drives ffmpeg as a
//! child process: progress comes from `-progress pipe:1` (real media time
//! against the duration ffprobe reports) and cancel kills the process.

use super::{per_file, Ctx, Request, TempOutput};
use crate::config;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[cfg(windows)]
const EXE: &str = ".exe";
#[cfg(not(windows))]
const EXE: &str = "";

pub struct Preset {
    pub id: &'static str,
    pub ext: &'static str,
    pub muxer: &'static str,
    pub video: bool,
    pub label: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset { id: "mp3", ext: "mp3", muxer: "mp3", video: false, label: "MP3 (VBR alta calidad)" },
    Preset { id: "m4a", ext: "m4a", muxer: "ipod", video: false, label: "AAC 192 kbps (.m4a)" },
    Preset { id: "opus", ext: "opus", muxer: "opus", video: false, label: "Opus 128 kbps" },
    Preset { id: "flac", ext: "flac", muxer: "flac", video: false, label: "FLAC sin pérdida" },
    Preset { id: "wav", ext: "wav", muxer: "wav", video: false, label: "WAV PCM 16 bits" },
    Preset { id: "mp4", ext: "mp4", muxer: "mp4", video: true, label: "MP4 H.264 + AAC" },
    Preset { id: "webm", ext: "webm", muxer: "webm", video: true, label: "WebM VP9 + Opus" },
    Preset { id: "mkv", ext: "mkv", muxer: "matroska", video: true, label: "MKV (remux sin recodificar)" },
    Preset { id: "gif", ext: "gif", muxer: "gif", video: true, label: "GIF animado (paleta optimizada)" },
];

/// Hardware H.264 encoders tried (in order) before falling back to libx264.
#[cfg(target_os = "macos")]
const HW_H264: &[&str] = &["h264_videotoolbox"];
#[cfg(target_os = "windows")]
const HW_H264: &[&str] = &["h264_nvenc", "h264_qsv", "h264_amf"];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const HW_H264: &[&str] = &["h264_nvenc", "h264_qsv"];

fn find_tool(name: &str, configured: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = configured.filter(|p| p.is_file()) {
        return Some(p);
    }
    let file = format!("{name}{EXE}");
    // Bundled next to the app executable (Windows/Linux bundles) or in macOS Resources.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for c in [dir.join(&file), dir.join("ffmpeg").join(&file), dir.join("../Resources").join(&file)] {
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // GUI apps on macOS do not inherit the shell PATH: add Homebrew/MacPorts.
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].iter().map(PathBuf::from));
    dirs.into_iter().map(|d| d.join(&file)).find(|c| c.is_file())
}

pub fn ffmpeg() -> Option<PathBuf> {
    find_tool("ffmpeg", config::get().ffmpeg_path)
}

pub fn ffprobe() -> Option<PathBuf> {
    let cfg = config::get();
    find_tool("ffprobe", cfg.ffprobe_path.clone()).or_else(|| {
        // Same folder as a configured ffmpeg.
        cfg.ffmpeg_path
            .and_then(|p| p.parent().map(|d| d.join(format!("ffprobe{EXE}"))))
            .filter(|p| p.is_file())
    })
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// `{"ffmpeg": path|null, "version": "...", "hw_encoders": [...]}`
pub fn capabilities() -> serde_json::Value {
    let Some(ff) = ffmpeg() else {
        return serde_json::json!({ "ffmpeg": null, "ffprobe": ffprobe(), "version": null, "hw_encoders": [] });
    };
    let version = quiet(Command::new(&ff).arg("-version"))
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::to_string));
    let encoders = quiet(Command::new(&ff).args(["-hide_banner", "-encoders"]))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let hw: Vec<&str> = HW_H264.iter().copied().filter(|e| encoders.contains(e)).collect();
    serde_json::json!({ "ffmpeg": ff, "ffprobe": ffprobe(), "version": version, "hw_encoders": hw })
}

pub fn probe_duration(input: &Path) -> Option<f64> {
    let probe = ffprobe()?;
    let o = quiet(Command::new(probe).args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"]).arg(input))
        .output()
        .ok()?;
    String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok().filter(|d| *d > 0.0)
}

/// Re-open the result with ffprobe: it must contain at least one stream.
pub fn verify(path: &Path) -> bool {
    let Some(probe) = ffprobe() else { return false };
    quiet(Command::new(probe).args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"]).arg(path))
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

fn codec_args(preset: &Preset, h264: &str, max_height: Option<u64>, crf: u64) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let scale = max_height.map(|h| format!("scale=-2:'min({h},ih)'"));
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match preset.id {
        "mp3" => a.extend(s(&["-vn", "-c:a", "libmp3lame", "-q:a", "2"])),
        "m4a" => a.extend(s(&["-vn", "-c:a", "aac", "-b:a", "192k"])),
        "opus" => a.extend(s(&["-vn", "-c:a", "libopus", "-b:a", "128k"])),
        "flac" => a.extend(s(&["-vn", "-c:a", "flac"])),
        "wav" => a.extend(s(&["-vn", "-c:a", "pcm_s16le"])),
        "mkv" => a.extend(s(&["-map", "0", "-c", "copy"])),
        "mp4" => {
            a.extend(s(&["-c:v", h264]));
            if h264 == "libx264" {
                a.extend(["-preset".into(), "medium".into(), "-crf".into(), crf.to_string()]);
            } else {
                a.extend(s(&["-b:v", "6M"]));
            }
            if let Some(f) = &scale {
                a.extend(["-vf".into(), f.clone()]);
            }
            a.extend(s(&["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]));
        }
        "webm" => {
            a.extend(["-c:v".into(), "libvpx-vp9".into(), "-crf".into(), (crf + 9).to_string()]);
            a.extend(s(&["-b:v", "0", "-row-mt", "1", "-c:a", "libopus", "-b:a", "128k"]));
            if let Some(f) = &scale {
                a.extend(["-vf".into(), f.clone()]);
            }
        }
        "gif" => {
            let h = max_height.unwrap_or(480);
            a.extend([
                "-vf".into(),
                format!("fps=12,scale=-2:'min({h},ih)':flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer"),
                "-loop".into(),
                "0".into(),
            ]);
        }
        _ => {}
    }
    a
}

/// Run one ffmpeg command, reporting progress; returns stderr tail on error.
fn run_ffmpeg(ff: &Path, args: &[String], duration: Option<f64>, ctx: &Ctx, i: usize, n: usize) -> Result<(), String> {
    let mut child = quiet(Command::new(ff).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
        .spawn()
        .map_err(|e| format!("No se pudo iniciar ffmpeg: {e}"))?;

    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    loop {
        if ctx.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("cancelado".into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let (Some(v), Some(d)) = (line.strip_prefix("out_time_us="), duration) {
                    if let Ok(us) = v.trim().parse::<f64>() {
                        ctx.file_progress(i, n, (us / 1e6 / d).min(0.99));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = err_reader.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        let tail: Vec<&str> = err.lines().rev().take(4).collect();
        Err(format!("ffmpeg falló: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" | ")))
    }
}

pub fn convert(req: &Request, ctx: &Ctx) -> Result<(), String> {
    let ff = ffmpeg().ok_or("FFmpeg no está instalado o no se encuentra (configura la ruta en Ajustes)")?;
    let preset_id = req.opt_str("preset").unwrap_or_else(|| "mp3".into());
    let preset = PRESETS.iter().find(|p| p.id == preset_id).ok_or(format!("Preset desconocido: {preset_id}"))?;
    let max_height = req.opt_u64("max_height");
    let crf = req.opt_u64("crf").unwrap_or(23).clamp(14, 40);
    let hw = req.opt_bool("hardware");
    let threads = config::get().ffmpeg_threads;
    let n = req.inputs.len();

    let mut encoders: Vec<String> = vec![];
    if preset.id == "mp4" && hw {
        if let Some(list) = capabilities()["hw_encoders"].as_array() {
            encoders.extend(list.iter().filter_map(|v| v.as_str().map(str::to_string)));
        }
    }
    encoders.push("libx264".into());

    per_file(req, ctx, |i, input| {
        let duration = probe_duration(input);
        let out = TempOutput::new(req.out_path_for(input, preset.ext));
        let mut last_err = String::new();
        for enc in &encoders {
            let mut args: Vec<String> = ["-y", "-hide_banner", "-nostdin", "-loglevel", "error", "-progress", "pipe:1", "-nostats"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            if hw && preset.video {
                args.extend(["-hwaccel".into(), "auto".into()]);
            }
            args.extend(["-i".into(), input.display().to_string()]);
            if threads > 0 {
                args.extend(["-threads".into(), threads.to_string()]);
            }
            args.extend(codec_args(preset, enc, max_height, crf));
            args.extend(["-f".into(), preset.muxer.into(), out.tmp.display().to_string()]);
            ctx.set_current(input, format!("{}/{} · {}", i + 1, n, if preset.id == "mp4" { enc.as_str() } else { preset.label }));
            match run_ffmpeg(&ff, &args, duration, ctx, i, n) {
                Ok(()) => {
                    last_err.clear();
                    break;
                }
                Err(e) => {
                    ctx.check()?;
                    last_err = e; // try the next encoder (hardware → software)
                }
            }
        }
        if !last_err.is_empty() {
            return Err(last_err);
        }
        let ok = verify(&out.tmp);
        if !ok {
            return Err("El archivo generado no pasó la verificación con ffprobe".into());
        }
        let path = out.commit()?;
        ctx.output(Some(input), path, ok)
    })
}
