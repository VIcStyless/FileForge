//! FileForge Cloud client: session storage, REST API, chunked transfers and sync.
//!
//! The same code serves the CLI (`fileforge cloud …`) and the apps (through
//! `ff_call("cloud.*")` and `cloud.*` jobs), so a desktop machine shares one
//! session between both. Storage credentials never reach the client: the
//! server hands out short-lived signed URLs for each part/download.

pub mod jobs;
pub mod sync;

use crate::config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

/// Production server (Fly.io). Override with `FILEFORGE_SERVER` or `fileforge cloud server URL`.
pub const DEFAULT_SERVER: &str = "https://fileforge-cloud.fly.dev";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub server: String,
    pub token: Option<String>,
    pub session_id: Option<String>,
    pub user: Value,
    pub device_name: String,
}

fn session_path() -> PathBuf {
    config::data_dir().join("cloud.json")
}

pub fn hostname() -> String {
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(h) = std::env::var(var) {
            if !h.trim().is_empty() {
                return h.trim().to_string();
            }
        }
    }
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{} device", std::env::consts::OS))
}

pub fn load() -> Session {
    let mut s: Session = std::fs::read(session_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Ok(env) = std::env::var("FILEFORGE_SERVER") {
        if !env.is_empty() {
            s.server = env;
        }
    }
    if s.server.is_empty() {
        s.server = DEFAULT_SERVER.into();
    }
    if let Ok(t) = std::env::var("FILEFORGE_TOKEN") {
        if !t.is_empty() {
            s.token = Some(t);
        }
    }
    if s.device_name.is_empty() {
        s.device_name = hostname();
    }
    s.server = s.server.trim_end_matches('/').to_string();
    s
}

/// Persist the session with owner-only permissions (the token is a bearer secret).
pub fn save(s: &Session) -> Result<(), String> {
    let path = session_path();
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(&data).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&tmp, &data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// Public view of the session (never includes the token).
pub fn session_info() -> Value {
    let s = load();
    json!({ "server": s.server, "logged_in": s.token.is_some(), "user": s.user, "device_name": s.device_name, "session_id": s.session_id })
}

pub struct Api {
    pub base: String,
    token: Option<String>,
    agent: ureq::Agent,
}

/// Errors are strings with a category prefix the CLI maps to exit codes:
/// `[auth]`, `[offline]`, `[conflict]`, `[notfound]`, `[quota]`, `[http NNN]`.
pub fn agent() -> ureq::Agent {
    // TLS via rustls + ring (portable to Android/iOS, no system OpenSSL).
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .user_agent(format!("FileForge/{} ({})", crate::VERSION, std::env::consts::OS))
        .build()
        .into()
}

impl Api {
    pub fn new(server: &str, token: Option<String>) -> Api {
        Api { base: server.trim_end_matches('/').to_string(), token, agent: agent() }
    }

    /// The logged-in API, or an `[auth]` error.
    pub fn current() -> Result<Api, String> {
        let s = load();
        match s.token {
            Some(t) => Ok(Api::new(&s.server, Some(t))),
            None => Err("[auth] No has iniciado sesión en FileForge Cloud (fileforge login)".into()),
        }
    }

    pub fn anon() -> Api {
        Api::new(&load().server, None)
    }

    pub fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let url = if path.starts_with("http") { path.to_string() } else { format!("{}/api/v1{}", self.base, path) };
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let res = match method {
            "GET" | "DELETE" => {
                let mut r = if method == "GET" { self.agent.get(&url) } else { self.agent.delete(&url) };
                if let Some(a) = &auth {
                    r = r.header("Authorization", a);
                }
                r.call()
            }
            _ => {
                let mut r = match method {
                    "POST" => self.agent.post(&url),
                    "PUT" => self.agent.put(&url),
                    _ => self.agent.patch(&url),
                };
                if let Some(a) = &auth {
                    r = r.header("Authorization", a);
                }
                r.send_json(body.cloned().unwrap_or(json!({})))
            }
        };
        let mut resp = res.map_err(|e| format!("[offline] Sin conexión con {}: {e}", self.base))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().with_config().limit(64 << 20).read_to_string().unwrap_or_default();
        let v: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text.chars().take(300).collect::<String>() })) };
        if (200..300).contains(&status) {
            return Ok(v);
        }
        let msg = v["error"]["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"));
        let code = v["error"]["code"].as_str().unwrap_or("");
        Err(match (status, code) {
            (401, _) => format!("[auth] {msg}"),
            (409, _) => format!("[conflict] {msg}"),
            (404, _) => format!("[notfound] {msg}"),
            (_, "quota_exceeded") | (413, _) => format!("[quota] {msg}"),
            (429, _) => format!("[ratelimit] {msg}"),
            _ => format!("[http {status}] {msg}"),
        })
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        self.call("GET", path, None)
    }
    pub fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.call("POST", path, Some(&body))
    }
    pub fn patch(&self, path: &str, body: Value) -> Result<Value, String> {
        self.call("PATCH", path, Some(&body))
    }
    pub fn delete(&self, path: &str) -> Result<Value, String> {
        self.call("DELETE", path, None)
    }

    pub fn agent(&self) -> &ureq::Agent {
        &self.agent
    }
}

pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Resolve "/Docs/a.pdf" (or a node id) to a node; `None` = the root folder.
pub fn resolve(api: &Api, path_or_id: &str) -> Result<Option<Value>, String> {
    let p = path_or_id.trim();
    if p.is_empty() || p == "/" || p == "root" {
        return Ok(None);
    }
    if p.len() == 36 && p.chars().filter(|c| *c == '-').count() == 4 && !p.contains('/') {
        return Ok(Some(api.get(&format!("/nodes/{p}"))?["node"].clone()));
    }
    let p = if p.starts_with('/') { p.to_string() } else { format!("/{p}") };
    let r = api.get(&format!("/resolve?path={}", enc(&p)))?;
    if r["node"].is_null() {
        return Err(format!("[notfound] No existe en la nube: {p}"));
    }
    Ok(Some(r["node"].clone()))
}

fn shares_cache() -> PathBuf {
    config::data_dir().join("shares.json")
}

/// `ff_call("cloud.*")` and the CLI's cloud commands.
pub fn call(method: &str, args: &Value) -> Result<Value, String> {
    let s = |k: &str| args[k].as_str().unwrap_or("").to_string();
    match method {
        "cloud.session" => Ok(session_info()),
        "cloud.set_server" => {
            let mut sess = load();
            let url = s("server");
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err("La URL del servidor debe empezar por https://".into());
            }
            if url.trim_end_matches('/') != sess.server {
                sess.token = None; // a token is only valid on the server that issued it
                sess.user = Value::Null;
            }
            sess.server = url.trim_end_matches('/').to_string();
            save(&sess)?;
            Ok(session_info())
        }
        "cloud.health" => {
            let api = Api::anon();
            let start = std::time::Instant::now();
            let mut r = api.call("GET", &format!("{}/healthz", api.base), None)?;
            r["latency_ms"] = json!(start.elapsed().as_millis() as u64);
            Ok(r)
        }
        "cloud.register" | "cloud.login" => {
            let mut sess = load();
            if let Some(server) = args["server"].as_str().filter(|v| !v.is_empty()) {
                sess.server = server.trim_end_matches('/').to_string();
            }
            let api = Api::new(&sess.server, None);
            let device = args["device_name"].as_str().filter(|d| !d.is_empty()).map(str::to_string).unwrap_or_else(|| sess.device_name.clone());
            let mut body = json!({ "email": s("email"), "password": s("password"), "device_name": device, "platform": std::env::consts::OS });
            if method == "cloud.register" {
                body["display_name"] = json!(s("display_name"));
            }
            let r = api.post(if method == "cloud.register" { "/auth/register" } else { "/auth/login" }, body)?;
            sess.token = r["token"].as_str().map(str::to_string);
            sess.session_id = r["session_id"].as_str().map(str::to_string);
            sess.user = r["user"].clone();
            sess.device_name = device;
            save(&sess)?;
            let mut out = session_info();
            if let Some(codes) = r.get("recovery_codes") {
                out["recovery_codes"] = codes.clone();
            }
            Ok(out)
        }
        "cloud.logout" => {
            let mut sess = load();
            if sess.token.is_some() {
                let _ = Api::current().and_then(|a| a.post("/auth/logout", json!({})));
            }
            sess.token = None;
            sess.session_id = None;
            sess.user = Value::Null;
            save(&sess)?;
            Ok(session_info())
        }
        "cloud.recover" => Api::anon().post("/auth/recover", json!({ "email": s("email"), "recovery_code": s("recovery_code"), "new_password": s("new_password") })),
        "cloud.api" => {
            // Generic authenticated call used by the app for the REST surface.
            let api = Api::current()?;
            let m = args["method"].as_str().unwrap_or("GET").to_uppercase();
            let path = s("path");
            if !path.starts_with('/') {
                return Err("La ruta debe empezar por /".into());
            }
            let r = api.call(&m, &path, args.get("body"));
            if let Err(e) = &r {
                if e.starts_with("[auth]") && path != "/auth/password" {
                    // Session revoked or expired elsewhere: forget it locally.
                    let mut sess = load();
                    sess.token = None;
                    let _ = save(&sess);
                }
            }
            r
        }
        "cloud.resolve" => Ok(json!({ "node": resolve(&Api::current()?, &s("path"))? })),
        "cloud.share" => {
            let api = Api::current()?;
            let mut body = json!({ "node_id": s("node_id") });
            for k in ["password", "expires_in_hours", "max_downloads"] {
                if !args[k].is_null() && args[k] != json!("") {
                    body[k] = args[k].clone();
                }
            }
            let r = api.post("/shares", body)?;
            let mut cache: serde_json::Map<String, Value> = std::fs::read(shares_cache()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            if let (Some(id), Some(url)) = (r["share"]["id"].as_str(), r["url"].as_str()) {
                cache.insert(id.to_string(), json!(url));
                let _ = std::fs::write(shares_cache(), serde_json::to_vec_pretty(&cache).unwrap_or_default());
            }
            Ok(r)
        }
        "cloud.shares" => {
            let mut r = Api::current()?.get("/shares")?;
            let cache: serde_json::Map<String, Value> = std::fs::read(shares_cache()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            if let Some(items) = r["items"].as_array_mut() {
                for it in items {
                    if let Some(u) = it["id"].as_str().and_then(|id| cache.get(id)) {
                        it["url"] = u.clone();
                    }
                }
            }
            Ok(r)
        }
        m if m.starts_with("cloud.sync.") => sync::call(m, args),
        other => Err(format!("Método desconocido: {other}")),
    }
}
