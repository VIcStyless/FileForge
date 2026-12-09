//! Share links. Files are private by default; a link is a random 256-bit token
//! (only its SHA-256 is stored), optionally with a password (Argon2id),
//! expiry and download limit, revocable at any time. Downloads go through a
//! short-lived signed storage URL, never through a permanent public object.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::files::{get_owned, Node, NODE_COLS};
use crate::util::{self, sha256_hex};
use crate::{client_ip, AppState};
use axum::extract::{ConnectInfo, Form, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct NewShare {
    node_id: Uuid,
    password: Option<String>,
    expires_in_hours: Option<i64>,
    max_downloads: Option<i32>,
}

pub async fn create(State(st): State<AppState>, u: AuthUser, Json(b): Json<NewShare>) -> ApiResult<(StatusCode, Json<Value>)> {
    let n = get_owned(&st, u.id, b.node_id).await?;
    let token = util::token("ffl_");
    let pw_hash = match b.password.filter(|p| !p.is_empty()) {
        Some(p) => {
            if p.chars().count() < 4 {
                return Err(ApiError::bad("La contraseña del enlace debe tener al menos 4 caracteres"));
            }
            Some(tokio::task::spawn_blocking(move || util::hash_password(&p)).await.map_err(ApiError::internal)?)
        }
        None => None,
    };
    let expires = b.expires_in_hours.filter(|h| *h > 0).map(|h| Utc::now() + Duration::hours(h.min(24 * 365)));
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO shares (id, owner_id, node_id, token_hash, password_hash, expires_at, max_downloads) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(id)
        .bind(u.id)
        .bind(n.id)
        .bind(sha256_hex(&token))
        .bind(&pw_hash)
        .bind(expires)
        .bind(b.max_downloads.filter(|m| *m > 0))
        .execute(&st.db)
        .await?;
    crate::files::log(&st, u.id, Some(n.id), "share", &n.name, None, Some(&u.device)).await;
    let url = format!("{}/s/{token}", st.cfg.public_url);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "share": { "id": id, "node_id": n.id, "name": n.name, "is_dir": n.is_dir, "expires_at": expires, "max_downloads": b.max_downloads, "has_password": pw_hash.is_some() }, "token": token, "url": url })),
    ))
}

pub async fn list(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(Uuid, Uuid, String, bool, DateTime<Utc>, Option<DateTime<Utc>>, Option<i32>, i32, bool, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT s.id, s.node_id, n.name, n.is_dir, s.created_at, s.expires_at, s.max_downloads, s.downloads, s.password_hash IS NOT NULL, s.revoked_at
           FROM shares s JOIN nodes n ON n.id = s.node_id WHERE s.owner_id = $1 ORDER BY s.created_at DESC",
    )
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let now = Utc::now();
    Ok(Json(json!({ "items": rows.into_iter().map(|r| json!({
        "id": r.0, "node_id": r.1, "name": r.2, "is_dir": r.3, "created_at": r.4, "expires_at": r.5,
        "max_downloads": r.6, "downloads": r.7, "has_password": r.8, "revoked": r.9.is_some(),
        "active": r.9.is_none() && r.5.map(|e| e > now).unwrap_or(true) && r.6.map(|m| r.7 < m).unwrap_or(true),
    })).collect::<Vec<_>>() })))
}

pub async fn revoke(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    let n = sqlx::query("UPDATE shares SET revoked_at = now() WHERE id = $1 AND owner_id = $2 AND revoked_at IS NULL").bind(id).bind(u.id).execute(&st.db).await?.rows_affected();
    if n == 0 {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

struct Shared {
    id: Uuid,
    owner: Uuid,
    node: Node,
    password_hash: Option<String>,
    expires_at: Option<DateTime<Utc>>,
}

/// Resolve a token to a live share, checking revocation, expiry, limits and password.
async fn open(st: &AppState, token: &str, password: Option<&str>, ip: Option<String>) -> ApiResult<Shared> {
    if !st.limiter.check(format!("share:{}", ip.unwrap_or_default()), 60, std::time::Duration::from_secs(60)) {
        return Err(ApiError::too_many());
    }
    let row: Option<(Uuid, Uuid, Uuid, Option<String>, Option<DateTime<Utc>>, Option<i32>, i32, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id, owner_id, node_id, password_hash, expires_at, max_downloads, downloads, revoked_at FROM shares WHERE token_hash = $1")
            .bind(sha256_hex(token))
            .fetch_optional(&st.db)
            .await?;
    let gone = || ApiError::new(StatusCode::GONE, "share_gone", "Este enlace no existe, caducó o fue revocado");
    let r = row.ok_or_else(gone)?;
    if r.7.is_some() || r.4.map(|e| e < Utc::now()).unwrap_or(false) || r.5.map(|m| r.6 >= m).unwrap_or(false) {
        return Err(gone());
    }
    let node = get_owned(st, r.1, r.2).await.map_err(|_| gone())?;
    if let Some(h) = &r.3 {
        let pw = password.unwrap_or("").to_string();
        let h2 = h.clone();
        let ok = !pw.is_empty() && tokio::task::spawn_blocking(move || util::verify_password(&pw, &h2)).await.unwrap_or(false);
        if !ok {
            return Err(ApiError::new(StatusCode::UNAUTHORIZED, "password_required", "Este enlace necesita contraseña"));
        }
    }
    Ok(Shared { id: r.0, owner: r.1, node, password_hash: r.3, expires_at: r.4 })
}

async fn shared_files(st: &AppState, s: &Shared) -> ApiResult<Vec<Value>> {
    if !s.node.is_dir {
        return Ok(vec![json!({ "id": s.node.id, "path": s.node.name, "size": s.node.size })]);
    }
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "WITH RECURSIVE t AS (SELECT id, is_dir, size, name::text AS path FROM nodes WHERE parent_id = $1 AND deleted_at IS NULL
            UNION ALL SELECT n.id, n.is_dir, n.size, t.path || '/' || n.name FROM nodes n JOIN t ON n.parent_id = t.id WHERE n.deleted_at IS NULL AND t.is_dir)
         SELECT id, path, size FROM t WHERE NOT is_dir ORDER BY path LIMIT 5000",
    )
    .bind(s.node.id)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|r| json!({ "id": r.0, "path": r.1, "size": r.2 })).collect())
}

/// Signed URL for the shared file (or a file inside the shared folder).
async fn signed_download(st: &AppState, s: &Shared, node_id: Option<Uuid>) -> ApiResult<(String, String, i64)> {
    let target = match node_id {
        None if !s.node.is_dir => s.node.clone(),
        None => return Err(ApiError::bad("Elige un archivo de la carpeta")),
        Some(id) => {
            // Must be inside the shared tree.
            let inside: Option<(Uuid,)> = sqlx::query_as(
                "WITH RECURSIVE a AS (SELECT id, parent_id FROM nodes WHERE id = $1 AND deleted_at IS NULL UNION ALL SELECT n.id, n.parent_id FROM nodes n JOIN a ON n.id = a.parent_id) SELECT id FROM a WHERE id = $2",
            )
            .bind(id)
            .bind(s.node.id)
            .fetch_optional(&st.db)
            .await?;
            if inside.is_none() {
                return Err(ApiError::forbidden("Ese archivo no forma parte del enlace"));
            }
            sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL AND NOT is_dir"))).bind(id).bind(s.owner).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?
        }
    };
    let (key,): (String,) = sqlx::query_as("SELECT storage_key FROM versions WHERE id = $1").bind(target.version_id).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    // Count the download atomically against the limit.
    let n = sqlx::query("UPDATE shares SET downloads = downloads + 1 WHERE id = $1 AND (max_downloads IS NULL OR downloads < max_downloads)").bind(s.id).execute(&st.db).await?.rows_affected();
    if n == 0 {
        return Err(ApiError::new(StatusCode::GONE, "share_gone", "Se alcanzó el límite de descargas"));
    }
    Ok((st.storage.get_url(&key, &target.name, std::time::Duration::from_secs(300)), target.name, target.size))
}

#[derive(Deserialize)]
pub struct PwQuery {
    password: Option<String>,
}

pub async fn public_info(State(st): State<AppState>, ConnectInfo(ci): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(token): Path<String>, Query(q): Query<PwQuery>) -> ApiResult<Json<Value>> {
    let s = open(&st, &token, q.password.as_deref(), client_ip(&headers, Some(ci), st.cfg.trust_fly)).await?;
    let files = shared_files(&st, &s).await?;
    Ok(Json(json!({ "name": s.node.name, "is_dir": s.node.is_dir, "size": s.node.size, "expires_at": s.expires_at, "files": files, "protected": s.password_hash.is_some() })))
}

#[derive(Deserialize)]
pub struct DlBody {
    password: Option<String>,
    node_id: Option<Uuid>,
}

pub async fn public_download(State(st): State<AppState>, ConnectInfo(ci): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(token): Path<String>, Json(b): Json<DlBody>) -> ApiResult<Json<Value>> {
    let s = open(&st, &token, b.password.as_deref(), client_ip(&headers, Some(ci), st.cfg.trust_fly)).await?;
    let (url, name, size) = signed_download(&st, &s, b.node_id).await?;
    Ok(Json(json!({ "url": url, "name": name, "size": size })))
}

// ---- minimal HTML page for people without the app --------------------------

fn human(b: i64) -> String {
    let mut v = b as f64;
    let u = ["B", "KB", "MB", "GB", "TB"];
    let mut i = 0;
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", u[i]) }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(title: &str, body: &str, status: StatusCode) -> Response {
    let html = format!(
        r#"<!DOCTYPE html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex"><title>{t} · FileForge</title>
<style>:root{{color-scheme:light dark;--a:#6d3df0}}body{{font-family:'Segoe UI Variable','Segoe UI',system-ui,sans-serif;margin:0;min-height:100vh;display:grid;place-items:center;background:linear-gradient(135deg,#efeaff,#fff3e8)}}
@media(prefers-color-scheme:dark){{body{{background:linear-gradient(135deg,#1b1530,#22170f)}}.c{{background:rgba(32,30,40,.82)!important;color:#eee}}li{{border-color:#3a3744!important}}input{{background:#1d1b24;color:#eee}}}}
.c{{background:rgba(255,255,255,.82);backdrop-filter:blur(24px);border-radius:16px;box-shadow:0 8px 32px rgba(0,0,0,.12);padding:28px;width:min(560px,92vw)}}h1{{font-size:20px;margin:0 0 4px}}.m{{opacity:.7;font-size:13px;margin-bottom:18px}}
button{{background:var(--a);color:#fff;border:0;border-radius:8px;padding:9px 16px;font-size:14px;cursor:pointer}}input{{border:1px solid #ccc;border-radius:8px;padding:9px;font-size:14px;width:60%}}
ul{{list-style:none;padding:0;margin:0;max-height:50vh;overflow:auto}}li{{display:flex;justify-content:space-between;align-items:center;gap:8px;padding:8px 0;border-bottom:1px solid #eee;font-size:14px}}form{{margin:0}}.b{{font-weight:600;color:var(--a);letter-spacing:.3px;font-size:12px;margin-bottom:14px}}</style></head>
<body><main class="c"><div class="b">FILEFORGE · ENLACE COMPARTIDO</div>{body}</main></body></html>"#,
        t = esc(title)
    );
    let mut r = (status, Html(html)).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; form-action 'self' https:; base-uri 'none'; frame-ancestors 'none'".parse().unwrap());
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    r
}

async fn render(st: &AppState, token: &str, password: Option<String>, ip: Option<String>) -> Response {
    match open(st, token, password.as_deref(), ip).await {
        Ok(s) => {
            let files = shared_files(st, &s).await.unwrap_or_default();
            let pw_field = password.as_deref().map(|p| format!("<input type=hidden name=password value=\"{}\">", esc(p))).unwrap_or_default();
            let items: String = files
                .iter()
                .map(|f| {
                    let id = if s.node.is_dir { format!("<input type=hidden name=node_id value=\"{}\">", f["id"].as_str().unwrap_or("")) } else { String::new() };
                    format!(
                        "<li><span>{} <small style=opacity:.6>{}</small></span><form method=post action=\"/s/{}/download\">{pw_field}{id}<button>Descargar</button></form></li>",
                        esc(f["path"].as_str().unwrap_or("")),
                        human(f["size"].as_i64().unwrap_or(0)),
                        esc(token)
                    )
                })
                .collect();
            let exp = s.expires_at.map(|e| format!(" · caduca {}", e.format("%d/%m/%Y %H:%M UTC"))).unwrap_or_default();
            page(&s.node.name, &format!("<h1>{}</h1><div class=m>{}{exp}</div><ul>{items}</ul>", esc(&s.node.name), if s.node.is_dir { format!("Carpeta · {} archivos", files.len()) } else { human(s.node.size) }), StatusCode::OK)
        }
        Err(e) if e.code == "password_required" => page(
            "Enlace protegido",
            &format!("<h1>Enlace protegido</h1><div class=m>{}Introduce la contraseña para ver el contenido.</div><form method=post action=\"/s/{}\"><input type=password name=password autofocus required> <button>Abrir</button></form>", if password.is_some() { "Contraseña incorrecta. " } else { "" }, esc(token)),
            StatusCode::UNAUTHORIZED,
        ),
        Err(e) => page("No disponible", &format!("<h1>No disponible</h1><div class=m>{}</div>", esc(&e.message)), e.status),
    }
}

pub async fn page_get(State(st): State<AppState>, ConnectInfo(ci): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(token): Path<String>) -> Response {
    render(&st, &token, None, client_ip(&headers, Some(ci), st.cfg.trust_fly)).await
}

#[derive(Deserialize)]
pub struct PwForm {
    password: Option<String>,
    node_id: Option<Uuid>,
}

pub async fn page_post(State(st): State<AppState>, ConnectInfo(ci): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(token): Path<String>, Form(f): Form<PwForm>) -> Response {
    render(&st, &token, f.password, client_ip(&headers, Some(ci), st.cfg.trust_fly)).await
}

pub async fn page_download(State(st): State<AppState>, ConnectInfo(ci): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(token): Path<String>, Form(f): Form<PwForm>) -> Response {
    let ip = client_ip(&headers, Some(ci), st.cfg.trust_fly);
    match open(&st, &token, f.password.as_deref(), ip.clone()).await {
        Ok(s) => match signed_download(&st, &s, f.node_id).await {
            Ok((url, _, _)) => Redirect::to(&url).into_response(),
            Err(e) => page("No disponible", &format!("<h1>No disponible</h1><div class=m>{}</div>", esc(&e.message)), e.status),
        },
        Err(_) => render(&st, &token, f.password, ip).await,
    }
}
