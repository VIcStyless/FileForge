//! Job queue: every request becomes a job that waits for a free slot
//! (bounded by `Config::max_concurrency`), runs on its own thread, reports real
//! progress and can be cancelled at any time.

use crate::config;
use crate::ops::{self, Ctx, Request};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    Done,
    /// Finished, but at least one input failed.
    Partial,
    Failed,
    Cancelled,
}

impl State {
    pub fn is_final(self) -> bool {
        !matches!(self, State::Queued | State::Running)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct OutputInfo {
    pub input: Option<String>,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    /// The output was re-opened and parsed after writing.
    pub verified: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileError {
    pub input: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub id: u64,
    pub op: String,
    pub state: State,
    /// 0.0 ..= 1.0, computed from real work done (bytes, frames, media time).
    pub progress: f64,
    pub message: String,
    pub current: Option<String>,
    pub outputs: Vec<OutputInfo>,
    pub errors: Vec<FileError>,
    pub created_ms: u64,
    pub started_ms: Option<u64>,
    pub finished_ms: Option<u64>,
}

struct Job {
    status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
}

static JOBS: LazyLock<Mutex<HashMap<u64, Job>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// Number of jobs currently holding a slot.
static SLOTS: LazyLock<(Mutex<usize>, Condvar)> = LazyLock::new(|| (Mutex::new(0), Condvar::new()));

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(crate) fn notify_config_changed() {
    SLOTS.1.notify_all();
}

fn acquire_slot(cancel: &AtomicBool) -> bool {
    let (lock, cv) = &*SLOTS;
    let mut running = lock.lock().unwrap();
    loop {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        if *running < config::get().max_concurrency {
            *running += 1;
            return true;
        }
        running = cv.wait_timeout(running, std::time::Duration::from_millis(200)).unwrap().0;
    }
}

fn release_slot() {
    let (lock, cv) = &*SLOTS;
    *lock.lock().unwrap() -= 1;
    cv.notify_all();
}

/// Validate and enqueue a request. Returns the job id.
pub fn submit(req: Request) -> Result<u64, String> {
    req.validate()?;
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let status = Arc::new(Mutex::new(Status {
        id,
        op: req.op.clone(),
        state: State::Queued,
        progress: 0.0,
        message: "En cola".into(),
        current: None,
        outputs: vec![],
        errors: vec![],
        created_ms: now_ms(),
        started_ms: None,
        finished_ms: None,
    }));
    let cancel = Arc::new(AtomicBool::new(false));
    JOBS.lock().unwrap().insert(id, Job { status: status.clone(), cancel: cancel.clone() });

    std::thread::Builder::new()
        .name(format!("fileforge-job-{id}"))
        .spawn(move || run(req, status, cancel))
        .map_err(|e| e.to_string())?;
    Ok(id)
}

fn run(req: Request, status: Arc<Mutex<Status>>, cancel: Arc<AtomicBool>) {
    if !acquire_slot(&cancel) {
        finish(&status, State::Cancelled, "Cancelado antes de empezar".into());
        return;
    }
    {
        let mut s = status.lock().unwrap();
        s.state = State::Running;
        s.started_ms = Some(now_ms());
        s.message = "Procesando".into();
    }
    let ctx = Ctx::new(status.clone(), cancel.clone());
    // A panic inside a codec must never take the host app down.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops::execute(&req, &ctx)));
    release_slot();

    let (state, msg) = match result {
        Ok(Ok(())) => {
            let s = status.lock().unwrap();
            if cancel.load(Ordering::SeqCst) {
                (State::Cancelled, "Cancelado".to_string())
            } else if s.errors.is_empty() {
                (State::Done, format!("{} archivo(s) generados", s.outputs.len()))
            } else if s.outputs.is_empty() {
                (State::Failed, s.errors[0].error.clone())
            } else {
                (State::Partial, format!("{} correctos, {} con error", s.outputs.len(), s.errors.len()))
            }
        }
        Ok(Err(e)) if cancel.load(Ordering::SeqCst) => (State::Cancelled, format!("Cancelado ({e})")),
        Ok(Err(e)) => (State::Failed, e),
        Err(_) => (State::Failed, "Error interno del motor (panic)".to_string()),
    };
    finish(&status, state, msg);
}

fn finish(status: &Mutex<Status>, state: State, message: String) {
    let mut s = status.lock().unwrap();
    s.state = state;
    s.message = message;
    s.current = None;
    if state == State::Done || state == State::Partial {
        s.progress = 1.0;
    }
    s.finished_ms = Some(now_ms());
}

pub fn status(id: u64) -> Option<Status> {
    JOBS.lock().unwrap().get(&id).map(|j| j.status.lock().unwrap().clone())
}

pub fn all() -> Vec<Status> {
    let jobs = JOBS.lock().unwrap();
    let mut v: Vec<Status> = jobs.values().map(|j| j.status.lock().unwrap().clone()).collect();
    v.sort_by_key(|s| s.id);
    v
}

pub fn cancel(id: u64) -> bool {
    match JOBS.lock().unwrap().get(&id) {
        Some(j) => {
            j.cancel.store(true, Ordering::SeqCst);
            SLOTS.1.notify_all();
            true
        }
        None => false,
    }
}

/// Drop a finished job from memory (the UI keeps its own persistent history).
pub fn forget(id: u64) -> bool {
    let mut jobs = JOBS.lock().unwrap();
    let done = jobs.get(&id).map(|j| j.status.lock().unwrap().state.is_final()).unwrap_or(false);
    if done {
        jobs.remove(&id);
    }
    done
}

/// Block until the job reaches a final state (used by the CLI and tests).
pub fn wait(id: u64, mut on_tick: impl FnMut(&Status)) -> Option<Status> {
    loop {
        let s = status(id)?;
        on_tick(&s);
        if s.state.is_final() {
            return Some(s);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
