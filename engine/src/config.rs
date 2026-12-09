use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

/// Runtime configuration, changed from the UI with `ff_set_config`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// How many jobs may run at the same time (1..=16).
    pub max_concurrency: usize,
    /// Explicit ffmpeg/ffprobe executables. When empty the engine looks next to
    /// the running executable first (bundled builds) and then on PATH.
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    /// Upper bound for memory a single decoded image may use, in MiB.
    pub max_image_alloc_mb: u64,
    /// Threads ffmpeg may use per job (0 = ffmpeg decides).
    pub ffmpeg_threads: u32,
    /// LibreOffice `soffice` executable for high-fidelity office conversions.
    pub soffice_path: Option<PathBuf>,
    /// Where history, transfers, sync state and the cloud session live.
    /// Desktop apps leave it empty so the CLI and the app share the same folder.
    pub data_dir: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        Config {
            max_concurrency: (cpus / 2).clamp(1, 4),
            ffmpeg_path: None,
            ffprobe_path: None,
            max_image_alloc_mb: 1024,
            ffmpeg_threads: 0,
            soffice_path: None,
            data_dir: None,
        }
    }
}

static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(|| RwLock::new(Config::default()));

pub fn get() -> Config {
    CONFIG.read().unwrap().clone()
}

pub fn set(mut c: Config) {
    c.max_concurrency = c.max_concurrency.clamp(1, 16);
    c.max_image_alloc_mb = c.max_image_alloc_mb.clamp(64, 16 * 1024);
    *CONFIG.write().unwrap() = c;
    crate::jobs::notify_config_changed();
}

/// Shared data folder (history, transfers, sync state, cloud session).
/// Order: explicit config → `FILEFORGE_HOME` → per-user platform folder.
pub fn data_dir() -> PathBuf {
    let d = get().data_dir.filter(|d| !d.as_os_str().is_empty()).or_else(|| {
        std::env::var_os("FILEFORGE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
    });
    let d = d.unwrap_or_else(|| {
        directories::ProjectDirs::from("dev", "fileforge", "FileForge")
            .map(|p| p.data_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("fileforge-data"))
    });
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Root for FileForge's own temporary folders (`fileforge clean-temp` empties it).
pub fn temp_root() -> PathBuf {
    let d = std::env::temp_dir().join("fileforge-tmp");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// A fresh private temp folder under [`temp_root`].
pub fn temp_dir(tag: &str) -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new().prefix(&format!("{tag}-")).tempdir_in(temp_root()).map_err(|e| e.to_string())
}
