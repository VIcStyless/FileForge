//! FileForge Cloud API.
//!
//! Environment:
//! * `DATABASE_URL` (required) — PostgreSQL.
//! * `PUBLIC_URL` — e.g. https://fileforge-cloud.fly.dev (share links, local blob URLs).
//! * `STORAGE` = s3 | local. S3: `BUCKET_NAME`, `AWS_ENDPOINT_URL_S3`, `AWS_REGION`,
//!   `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` (set by `fly storage create`).
//!   Local: `STORAGE_DIR`, `SIGNING_KEY`.
//! * `DEFAULT_QUOTA_MB` (2048), `MAX_FILE_MB` (2048), `ALLOW_REGISTRATION` (true),
//!   `TRUST_FLY_CLIENT_IP` (true on Fly), `PORT` (8080).

mod auth;
mod error;
mod files;
mod shares;
mod storage;
mod uploads;
mod util;

use axum::extract::{DefaultBodyLimit, MatchedPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::json;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Config {
    pub public_url: String,
    pub default_quota: i64,
    pub max_file: i64,
    pub allow_registration: bool,
    pub trust_fly: bool,
}

pub struct Inner {
    pub db: PgPool,
    pub storage: storage::Storage,
    pub cfg: Config,
    pub limiter: util::Limiter,
}

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// Client IP: Fly's edge header when running on Fly (it overwrites any
/// client-supplied value), otherwise the TCP peer.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>, trust_fly: bool) -> Option<String> {
    if trust_fly {
        if let Some(ip) = headers.get("fly-client-ip").and_then(|v| v.to_str().ok()) {
            return Some(ip.to_string());
        }
    }
    peer.map(|p| p.ip().to_string())
}

fn env_i64(k: &str, d: i64) -> i64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

async fn health(State(st): State<AppState>) -> Response {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.db).await.is_ok();
    let body = Json(json!({ "status": if db_ok { "ok" } else { "degraded" }, "version": VERSION, "db": db_ok, "storage": st.storage.kind() }));
    if db_ok { body.into_response() } else { (axum::http::StatusCode::SERVICE_UNAVAILABLE, body).into_response() }
}

async fn index() -> Html<&'static str> {
    Html(concat!(
        "<!DOCTYPE html><html lang=es><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>FileForge Cloud</title>",
        "<style>body{font-family:'Segoe UI',system-ui,sans-serif;display:grid;place-items:center;min-height:100vh;margin:0;background:linear-gradient(135deg,#efeaff,#fff3e8)}main{background:#fffc;border-radius:16px;padding:32px;max-width:520px;box-shadow:0 8px 32px #0002}h1{margin:0 0 8px}code{background:#eee;padding:2px 6px;border-radius:6px}</style>",
        "<main><h1>FileForge Cloud</h1><p>API privada de almacenamiento y sincronización de FileForge.</p>",
        "<p>Usa la app de FileForge (Windows, macOS, Linux, Android, iOS) o la CLI: <code>fileforge login</code>.</p>",
        "<p><a href='https://github.com/VIcStyless/FileForge'>github.com/VIcStyless/FileForge</a> · <a href='/healthz'>estado</a></p></main></html>"
    ))
}

/// Request log (method, route template, status, latency — never tokens, paths
/// with share tokens or bodies) plus security headers.
async fn log_and_headers(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let route = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_string()).unwrap_or_else(|| "(sin ruta)".into());
    let start = Instant::now();
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000"));
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if route != "/healthz" {
        tracing::info!("{method} {route} {} {}ms", res.status().as_u16(), start.elapsed().as_millis());
    }
    res
}

/// Housekeeping: expired sessions and uploads, trash older than 30 days.
async fn janitor(st: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(1800));
    loop {
        tick.tick().await;
        let _ = sqlx::query("DELETE FROM sessions WHERE expires_at < now()").execute(&st.db).await;
        let stale: Vec<(uuid::Uuid, String, Option<String>)> = sqlx::query_as("SELECT id, storage_key, s3_upload_id FROM uploads WHERE expires_at < now() LIMIT 500").fetch_all(&st.db).await.unwrap_or_default();
        for (id, key, s3) in stale {
            st.storage.abort(&key, s3.as_deref(), id).await;
            let _ = sqlx::query("DELETE FROM uploads WHERE id = $1").bind(id).execute(&st.db).await;
        }
        let old: Vec<(uuid::Uuid, uuid::Uuid)> = sqlx::query_as("SELECT owner_id, id FROM nodes WHERE deleted_at < now() - interval '30 days' AND trashed_with = id LIMIT 500").fetch_all(&st.db).await.unwrap_or_default();
        for (owner, id) in old {
            let _ = files::purge_tree(&st, owner, id).await;
        }
        let _ = sqlx::query("DELETE FROM activity WHERE created_at < now() - interval '180 days'").execute(&st.db).await;
    }
}

fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/sessions", get(auth::sessions))
        .route("/auth/sessions/{id}", delete(auth::revoke))
        .route("/auth/sessions/revoke-others", post(auth::revoke_others))
        .route("/auth/password", post(auth::change_password))
        .route("/auth/recover", post(auth::recover))
        .route("/auth/recovery-codes", post(auth::new_recovery_codes))
        .route("/me", get(auth::me).patch(auth::update_me))
        .route("/me/delete", post(auth::delete_me))
        .route("/nodes", get(files::list))
        .route("/nodes/{id}", get(files::get_node).patch(files::update).delete(files::trash))
        .route("/nodes/{id}/tree", get(files::tree))
        .route("/nodes/{id}/copy", post(files::copy))
        .route("/nodes/{id}/restore", post(files::restore))
        .route("/nodes/{id}/download", get(files::download))
        .route("/nodes/{id}/versions", get(files::versions))
        .route("/nodes/{id}/versions/{vid}/restore", post(files::restore_version))
        .route("/folders", post(files::mkdir))
        .route("/trash", get(files::trash_list).delete(files::empty_trash))
        .route("/trash/{id}", delete(files::purge))
        .route("/search", get(files::search))
        .route("/recent", get(files::recent))
        .route("/favorites", get(files::favorites))
        .route("/quota", get(files::quota))
        .route("/activity", get(files::activity))
        .route("/resolve", get(files::resolve))
        .route("/uploads", post(uploads::create).get(uploads::list))
        .route("/uploads/{id}", get(uploads::status).delete(uploads::abort))
        .route("/uploads/{id}/parts", post(uploads::part_urls))
        .route("/uploads/{id}/complete", post(uploads::complete))
        .route("/shares", get(shares::list).post(shares::create))
        .route("/shares/{id}", delete(shares::revoke))
        .route("/public/shares/{token}", get(shares::public_info))
        .route("/public/shares/{token}/download", post(shares::public_download))
        .layer(DefaultBodyLimit::max(1 << 20));
    Router::new()
        .nest("/api/v1", api)
        .route("/", get(index))
        .route("/healthz", get(health))
        .route("/s/{token}", get(shares::page_get).post(shares::page_post))
        .route("/s/{token}/download", post(shares::page_download))
        .route("/blob/{token}", get(storage::blob_get).put(storage::blob_put).layer(DefaultBodyLimit::disable()))
        .layer(middleware::from_fn(log_and_headers))
        .with_state(state)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()))
        .with_target(false)
        .init();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL es obligatorio");
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let public_url = std::env::var("PUBLIC_URL").unwrap_or_else(|_| format!("http://127.0.0.1:{port}")).trim_end_matches('/').to_string();
    // The database may be waking up (scale-to-zero): retry for ~60 s.
    let mut attempt = 0;
    let db = loop {
        match PgPoolOptions::new().max_connections(env_i64("DB_MAX_CONNECTIONS", 8) as u32).acquire_timeout(Duration::from_secs(15)).connect(&db_url).await {
            Ok(p) => break p,
            Err(e) if attempt < 20 => {
                attempt += 1;
                tracing::warn!("base de datos no disponible (intento {attempt}): {e}");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            Err(e) => panic!("no se pudo conectar a la base de datos: {e}"),
        }
    };
    sqlx::migrate!("./migrations").run(&db).await.expect("migraciones");
    let storage = storage::Storage::from_env(&public_url).expect("configuración de almacenamiento");
    tracing::info!("FileForge Cloud {VERSION} · almacenamiento {} · {public_url}", storage.kind());
    let cfg = Config {
        public_url,
        default_quota: env_i64("DEFAULT_QUOTA_MB", 2048) << 20,
        max_file: env_i64("MAX_FILE_MB", 2048) << 20,
        allow_registration: std::env::var("ALLOW_REGISTRATION").map(|v| v != "false").unwrap_or(true),
        trust_fly: std::env::var("TRUST_FLY_CLIENT_IP").map(|v| v == "true").unwrap_or_else(|_| std::env::var("FLY_APP_NAME").is_ok()),
    };
    let state = AppState(Arc::new(Inner { db, storage, cfg, limiter: util::Limiter::new() }));
    tokio::spawn(janitor(state.clone()));
    let app = router(state);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.expect("puerto");
    tracing::info!("escuchando en :{port}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("servidor");
}
