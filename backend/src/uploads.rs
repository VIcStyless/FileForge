//! Resumable multipart uploads. The client declares the file, receives signed
//! URLs per part (straight to object storage), and completes; the server then
//! verifies the final size and creates the file or a new version atomically.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::files::{self, get_owned, parse_parent, Node, NODE_COLS};
use crate::util::clean_name;
use crate::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

const MIN_PART: i64 = 8 << 20;
const MAX_PARTS: i64 = 9000;

#[derive(Deserialize)]
pub struct NewUpload {
    parent_id: Option<String>,
    name: String,
    size: i64,
    mime: Option<String>,
    /// error | rename | version
    on_conflict: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Upload {
    id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    size: i64,
    mime: Option<String>,
    on_conflict: String,
    storage_key: String,
    s3_upload_id: Option<String>,
    part_size: i64,
    part_count: i32,
    expires_at: DateTime<Utc>,
}

const UPLOAD_COLS: &str = "id, parent_id, name, size, mime, on_conflict, storage_key, s3_upload_id, part_size, part_count, expires_at";

async fn get_upload(st: &AppState, owner: Uuid, id: Uuid) -> ApiResult<Upload> {
    sqlx::query_as::<_, Upload>(sqlx::AssertSqlSafe(format!("SELECT {UPLOAD_COLS} FROM uploads WHERE id = $1 AND owner_id = $2 AND expires_at > now()")))
        .bind(id)
        .bind(owner)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "upload_gone", "La subida no existe o caducó: vuelve a empezar"))
}

pub async fn create(State(st): State<AppState>, u: AuthUser, Json(b): Json<NewUpload>) -> ApiResult<(StatusCode, Json<Value>)> {
    if !st.limiter.check(format!("upload:{}", u.id), 600, std::time::Duration::from_secs(60)) {
        return Err(ApiError::too_many());
    }
    let name = clean_name(&b.name).map_err(ApiError::bad)?;
    if b.size < 0 {
        return Err(ApiError::bad("Tamaño no válido"));
    }
    if b.size > st.cfg.max_file {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", format!("El archivo supera el máximo de {} MB", st.cfg.max_file >> 20)));
    }
    let parent = parse_parent(&b.parent_id)?;
    if let Some(p) = parent {
        if !get_owned(&st, u.id, p).await?.is_dir {
            return Err(ApiError::bad("El destino no es una carpeta"));
        }
    }
    let on_conflict = b.on_conflict.unwrap_or_else(|| "error".into());
    if !["error", "rename", "version"].contains(&on_conflict.as_str()) {
        return Err(ApiError::bad("on_conflict: error | rename | version"));
    }
    // Early checks (repeated at completion, which is authoritative).
    let (used, quota): (i64, i64) = sqlx::query_as("SELECT used_bytes, quota_bytes FROM users WHERE id = $1").bind(u.id).fetch_one(&st.db).await?;
    if used + b.size > quota {
        return Err(ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "quota_exceeded", "No queda espacio suficiente en tu nube"));
    }
    let mut conn = st.db.acquire().await?;
    if on_conflict == "error" && files::name_taken(&mut conn, u.id, parent, &name).await?.is_some() {
        return Err(ApiError::conflict(format!("Ya existe «{name}» en esta carpeta")));
    }
    drop(conn);
    let part_size = (((b.size + MAX_PARTS - 1) / MAX_PARTS + (1 << 20) - 1) >> 20 << 20).max(MIN_PART);
    let part_count = if b.size == 0 { 0 } else { (b.size + part_size - 1) / part_size };
    let key = crate::storage::new_key(u.id);
    let s3_id = if part_count > 0 { st.storage.begin(&key).await? } else { None };
    let id = Uuid::new_v4();
    let expires: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO uploads (id, owner_id, parent_id, name, size, mime, on_conflict, storage_key, s3_upload_id, part_size, part_count, device, expires_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12, now() + interval '7 days') RETURNING expires_at",
    )
    .bind(id)
    .bind(u.id)
    .bind(parent)
    .bind(&name)
    .bind(b.size)
    .bind(b.mime.map(|m| m.chars().take(120).collect::<String>()))
    .bind(&on_conflict)
    .bind(&key)
    .bind(&s3_id)
    .bind(part_size)
    .bind(part_count as i32)
    .bind(&u.device)
    .fetch_one(&st.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "upload_id": id, "part_size": part_size, "part_count": part_count, "expires_at": expires }))))
}

#[derive(Deserialize)]
pub struct PartsReq {
    part_numbers: Vec<i64>,
}

pub async fn part_urls(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(b): Json<PartsReq>) -> ApiResult<Json<Value>> {
    let up = get_upload(&st, u.id, id).await?;
    if b.part_numbers.len() > 100 {
        return Err(ApiError::bad("Máximo 100 partes por petición"));
    }
    let mut urls = vec![];
    for n in b.part_numbers {
        if n < 1 || n > up.part_count as i64 {
            return Err(ApiError::bad(format!("Parte fuera de rango: {n}")));
        }
        let len = if n == up.part_count as i64 { up.size - (n - 1) * up.part_size } else { up.part_size };
        urls.push(json!({ "part_number": n, "size": len, "url": st.storage.part_url(&up.storage_key, up.s3_upload_id.as_deref(), up.id, n as u32, len as u64) }));
    }
    Ok(Json(json!({ "urls": urls, "expires_in": 3600 })))
}

pub async fn status(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let up = get_upload(&st, u.id, id).await?;
    let parts = st.storage.parts(&up.storage_key, up.s3_upload_id.as_deref(), up.id).await?;
    let done: Vec<Value> = parts.iter().map(|p| json!({ "part_number": p.number, "etag": p.etag, "size": p.size })).collect();
    let bytes: u64 = parts.iter().map(|p| p.size).sum();
    Ok(Json(json!({ "upload": { "id": up.id, "name": up.name, "size": up.size, "part_size": up.part_size, "part_count": up.part_count, "expires_at": up.expires_at }, "parts_done": done, "bytes_done": bytes })))
}

pub async fn list(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(Uuid, String, i64, DateTime<Utc>, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, name, size, created_at, expires_at FROM uploads WHERE owner_id = $1 AND expires_at > now() ORDER BY created_at DESC").bind(u.id).fetch_all(&st.db).await?;
    Ok(Json(json!({ "items": rows.into_iter().map(|r| json!({ "id": r.0, "name": r.1, "size": r.2, "created_at": r.3, "expires_at": r.4 })).collect::<Vec<_>>() })))
}

pub async fn abort(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    let up = get_upload(&st, u.id, id).await?;
    st.storage.abort(&up.storage_key, up.s3_upload_id.as_deref(), up.id).await;
    sqlx::query("DELETE FROM uploads WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PartDone {
    part_number: i64,
    etag: String,
}

#[derive(Deserialize)]
pub struct Complete {
    parts: Vec<PartDone>,
    sha256: Option<String>,
}

pub async fn complete(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(b): Json<Complete>) -> ApiResult<Json<Node>> {
    let up = get_upload(&st, u.id, id).await?;
    let mut parts: Vec<(u32, String)> = b.parts.iter().map(|p| (p.part_number as u32, p.etag.clone())).collect();
    parts.sort_by_key(|p| p.0);
    if parts.len() != up.part_count as usize || parts.iter().enumerate().any(|(i, p)| p.0 as usize != i + 1) {
        return Err(ApiError::bad(format!("Se esperaban {} partes consecutivas", up.part_count)));
    }
    let sha = b.sha256.filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())).map(|s| s.to_lowercase());
    st.storage.complete(&up.storage_key, up.s3_upload_id.as_deref(), up.id, &parts, up.size as u64).await?;

    let result: ApiResult<(Uuid, Vec<String>, bool)> = async {
        let mut tx = st.db.begin().await?;
        let (used, quota): (i64, i64) = sqlx::query_as("SELECT used_bytes, quota_bytes FROM users WHERE id = $1 FOR UPDATE").bind(u.id).fetch_one(&mut *tx).await?;
        if used + up.size > quota {
            return Err(ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "quota_exceeded", "No queda espacio suficiente en tu nube"));
        }
        if let Some(p) = up.parent_id {
            let alive: Option<(bool,)> = sqlx::query_as("SELECT is_dir FROM nodes WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL").bind(p).bind(u.id).fetch_optional(&mut *tx).await?;
            if alive.map(|a| a.0) != Some(true) {
                return Err(ApiError::conflict("La carpeta de destino ya no existe"));
            }
        }
        let existing = files::name_taken(&mut tx, u.id, up.parent_id, &up.name).await?;
        let (node_id, is_new) = match (existing, up.on_conflict.as_str()) {
            (Some(eid), "version") => {
                let (is_dir,): (bool,) = sqlx::query_as("SELECT is_dir FROM nodes WHERE id = $1").bind(eid).fetch_one(&mut *tx).await?;
                if is_dir {
                    return Err(ApiError::conflict("Existe una carpeta con ese nombre"));
                }
                (eid, false)
            }
            (Some(_), "error") => return Err(ApiError::conflict(format!("Ya existe «{}»", up.name))),
            (found, _) => {
                let name = if found.is_some() { files::free_name(&mut tx, u.id, up.parent_id, &up.name).await? } else { up.name.clone() };
                let nid = Uuid::new_v4();
                sqlx::query("INSERT INTO nodes (id, owner_id, parent_id, name, is_dir, mime) VALUES ($1,$2,$3,$4,false,$5)").bind(nid).bind(u.id).bind(up.parent_id).bind(&name).bind(&up.mime).execute(&mut *tx).await?;
                (nid, true)
            }
        };
        let stale = files::add_version(&mut tx, u.id, node_id, up.size, sha.as_deref(), &up.storage_key, &u.device).await?;
        sqlx::query("DELETE FROM uploads WHERE id = $1").bind(up.id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok((node_id, stale, is_new))
    }
    .await;
    match result {
        Ok((node_id, stale, is_new)) => {
            files::delete_unreferenced(&st, stale).await;
            let n = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE id = $1"))).bind(node_id).fetch_one(&st.db).await?;
            files::log(&st, u.id, Some(node_id), if is_new { "upload" } else { "new_version" }, &n.name, Some(&up.size.to_string()), Some(&u.device)).await;
            Ok(Json(n))
        }
        Err(e) => {
            // The object was written but could not be attached: don't leak it.
            st.storage.delete(&up.storage_key).await;
            sqlx::query("DELETE FROM uploads WHERE id = $1").bind(up.id).execute(&st.db).await?;
            Err(e)
        }
    }
}
