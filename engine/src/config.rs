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
