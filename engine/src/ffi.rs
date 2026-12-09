//! C ABI used by the Flutter app through `dart:ffi`.
//!
//! Every function returns a heap string with JSON that the caller must release
//! with [`ff_free`]. No function blocks: jobs run on engine threads and the UI
//! polls `ff_jobs`. Nothing here may panic across the boundary.

use crate::{calls, config, jobs, ops};
use std::ffi::{c_char, CStr, CString};

fn out(v: serde_json::Value) -> *mut c_char {
    CString::new(v.to_string()).unwrap_or_default().into_raw()
}

fn arg(p: *const c_char) -> Result<String, String> {
    if p.is_null() {
        return Err("null".into());
    }
    unsafe { CStr::from_ptr(p) }.to_str().map(str::to_string).map_err(|e| e.to_string())
}

fn guard(f: impl FnOnce() -> serde_json::Value) -> *mut c_char {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => out(v),
        Err(_) => out(serde_json::json!({ "error": "panic en el motor" })),
    }
}

/// Release a string returned by any `ff_*` function.
///
/// # Safety
/// `p` must be null or a pointer returned by this library, freed only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ff_free(p: *mut c_char) {
    if !p.is_null() {
        unsafe { drop(CString::from_raw(p)) };
    }
}

/// `{"version", "ops": [{id, label}], "image_formats", "media_presets", "ffmpeg": {...}, "config": {...}}`
#[unsafe(no_mangle)]
pub extern "C" fn ff_info() -> *mut c_char {
    guard(|| {
        serde_json::json!({
            "version": crate::VERSION,
            "ops": ops::OPS.iter().map(|(id, label)| serde_json::json!({"id": id, "label": label})).collect::<Vec<_>>(),
            "image_formats": ops::image_ops::FORMATS,
            "media_presets": ops::media::PRESETS.iter().map(|p| serde_json::json!({"id": p.id, "label": p.label, "video": p.video, "ext": p.ext})).collect::<Vec<_>>(),
            "ffmpeg": ops::media::capabilities(),
            "config": config::get(),
            "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        })
    })
}

/// Replace the runtime configuration (JSON of [`config::Config`]).
///
/// # Safety
/// `json` must be null or a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ff_set_config(json: *const c_char) -> *mut c_char {
    guard(|| match arg(json).and_then(|s| serde_json::from_str::<config::Config>(&s).map_err(|e| e.to_string())) {
        Ok(c) => {
            config::set(c);
            serde_json::json!({ "ok": true, "config": config::get() })
        }
        Err(e) => serde_json::json!({ "error": e }),
    })
}

/// Enqueue a job. Returns `{"id": n}` or `{"error": "..."}`.
///
/// # Safety
/// `json` must be null or a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ff_submit(json: *const c_char) -> *mut c_char {
    guard(|| {
        let req = match arg(json).and_then(|s| serde_json::from_str::<ops::Request>(&s).map_err(|e| e.to_string())) {
            Ok(r) => r,
            Err(e) => return serde_json::json!({ "error": format!("Petición no válida: {e}") }),
        };
        match jobs::submit(req) {
            Ok(id) => serde_json::json!({ "id": id }),
            Err(e) => serde_json::json!({ "error": e }),
        }
    })
}

/// Status of every job the engine still holds.
#[unsafe(no_mangle)]
pub extern "C" fn ff_jobs() -> *mut c_char {
    guard(|| serde_json::to_value(jobs::all()).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "C" fn ff_cancel(id: u64) -> bool {
    std::panic::catch_unwind(|| jobs::cancel(id)).unwrap_or(false)
}

#[unsafe(no_mangle)]
pub extern "C" fn ff_forget(id: u64) -> bool {
    std::panic::catch_unwind(|| jobs::forget(id)).unwrap_or(false)
}

/// Synchronous call: `method` with JSON `args` → `{"ok": true, "data": …}` or
/// `{"ok": false, "error": "…"}`. May block (network, hashing): call it from a
/// background isolate/thread, never from the UI thread.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ff_call(method: *const c_char, args: *const c_char) -> *mut c_char {
    guard(|| {
        let m = match arg(method) {
            Ok(m) => m,
            Err(e) => return serde_json::json!({ "ok": false, "error": e }),
        };
        let a: serde_json::Value = arg(args).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::Value::Null);
        match calls::call(&m, &a) {
            Ok(v) => serde_json::json!({ "ok": true, "data": v }),
            Err(e) => serde_json::json!({ "ok": false, "error": e }),
        }
    })
}
