//! Accounts and sessions. FileForge users are independent of any
//! infrastructure account: passwords are Argon2id hashes, sessions are random
//! bearer tokens of which only the SHA-256 is stored (revocable per device).

use crate::error::{ApiError, ApiResult};
use crate::util::{self, hash_password, sha256_hex, verify_password};
use crate::{client_ip, AppState};
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

const SESSION_DAYS: i64 = 30;

/// Authenticated caller (extracted from `Authorization: Bearer ffs_…`).
pub struct AuthUser {
    pub id: Uuid,
    pub session_id: Uuid,
    pub device: String,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| ApiError::unauthorized("Falta la sesión"))?;
        let row: Option<(Uuid, Uuid, String, DateTime<Utc>)> =
            sqlx::query_as("SELECT id, user_id, device_name, last_seen_at FROM sessions WHERE token_hash = $1 AND expires_at > now()")
                .bind(sha256_hex(token.trim()))
                .fetch_optional(&st.db)
                .await?;
        let (sid, uid, device, seen) = row.ok_or_else(|| ApiError::unauthorized("Sesión caducada o revocada"))?;
        let ip = client_ip(&parts.headers, parts.extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0), st.cfg.trust_fly);
        if !st.limiter.check(format!("api:{uid}"), 1200, std::time::Duration::from_secs(60)) {
            return Err(ApiError::too_many());
        }
        // Sliding expiry, written at most every 5 minutes.
        if Utc::now() - seen > Duration::minutes(5) {
            let _ = sqlx::query("UPDATE sessions SET last_seen_at = now(), expires_at = now() + make_interval(days => $2), ip = $3 WHERE id = $1")
                .bind(sid)
                .bind(SESSION_DAYS as i32)
                .bind(ip)
                .execute(&st.db)
                .await;
        }
        Ok(AuthUser { id: uid, session_id: sid, device })
    }
}

fn user_json(r: &sqlx::postgres::PgRow) -> Value {
    use sqlx::Row;
    json!({
        "id": r.get::<Uuid, _>("id"),
        "email": r.get::<String, _>("email"),
        "display_name": r.get::<String, _>("display_name"),
        "quota_bytes": r.get::<i64, _>("quota_bytes"),
        "used_bytes": r.get::<i64, _>("used_bytes"),
        "created_at": r.get::<DateTime<Utc>, _>("created_at"),
    })
}

const USER_COLS: &str = "id, email, display_name, quota_bytes, used_bytes, created_at";

async fn new_session(st: &AppState, user: Uuid, device: &str, platform: &str, headers: &HeaderMap, ip: Option<String>) -> ApiResult<(String, Uuid)> {
    let token = util::token("ffs_");
    let id = Uuid::new_v4();
    let ua: Option<String> = headers.get("user-agent").and_then(|v| v.to_str().ok()).map(|s| s.chars().take(200).collect());
    sqlx::query("INSERT INTO sessions (id, user_id, token_hash, device_name, platform, ip, user_agent, expires_at) VALUES ($1,$2,$3,$4,$5,$6,$7, now() + make_interval(days => $8))")
        .bind(id)
        .bind(user)
        .bind(sha256_hex(&token))
        .bind(device.chars().take(64).collect::<String>())
        .bind(platform.chars().take(24).collect::<String>())
        .bind(ip)
        .bind(ua)
        .bind(SESSION_DAYS as i32)
        .execute(&st.db)
        .await?;
    Ok((token, id))
}

#[derive(Deserialize)]
pub struct Credentials {
    email: String,
    password: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    device_name: Option<String>,
    #[serde(default)]
    platform: Option<String>,
}

fn check_password_policy(pw: &str) -> ApiResult<()> {
    if pw.chars().count() < 10 {
        return Err(ApiError::bad("La contraseña debe tener al menos 10 caracteres"));
    }
    if pw.len() > 512 {
        return Err(ApiError::bad("Contraseña demasiado larga"));
    }
    if pw.chars().all(|c| c == pw.chars().next().unwrap()) {
        return Err(ApiError::bad("Contraseña demasiado simple"));
    }
    Ok(())
}

pub async fn register(State(st): State<AppState>, ci: axum::extract::ConnectInfo<std::net::SocketAddr>, headers: HeaderMap, Json(c): Json<Credentials>) -> ApiResult<(StatusCode, Json<Value>)> {
    let ip = client_ip(&headers, Some(ci.0), st.cfg.trust_fly);
    if !st.limiter.check(format!("register:{}", ip.clone().unwrap_or_default()), 5, std::time::Duration::from_secs(3600)) {
        return Err(ApiError::too_many());
    }
    if !st.cfg.allow_registration {
        return Err(ApiError::forbidden("El registro está cerrado en este servidor"));
    }
    let email = c.email.trim().to_lowercase();
    if !util::valid_email(&email) {
        return Err(ApiError::bad("Correo no válido"));
    }
    check_password_policy(&c.password)?;
    let name = c.display_name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| email.split('@').next().unwrap_or("").to_string());
    let name: String = name.trim().chars().take(64).collect();
    let pw = c.password.clone();
    let hash = tokio::task::spawn_blocking(move || hash_password(&pw)).await.map_err(ApiError::internal)?;
    let codes: Vec<String> = (0..10).map(|_| util::recovery_code()).collect();
    let code_hashes: Vec<String> = codes.iter().map(|c| sha256_hex(c)).collect();
    let id = Uuid::new_v4();
    let r = sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO users (id, email, display_name, password_hash, quota_bytes, recovery_hashes) VALUES ($1,$2,$3,$4,$5,$6) RETURNING {USER_COLS}")))
        .bind(id)
        .bind(&email)
        .bind(&name)
        .bind(hash)
        .bind(st.cfg.default_quota)
        .bind(&code_hashes)
        .fetch_one(&st.db)
        .await
        .map_err(|e| match ApiError::from(e) {
            e if e.status == StatusCode::CONFLICT => ApiError::conflict("Ya existe una cuenta con ese correo"),
            e => e,
        })?;
    let device = c.device_name.unwrap_or_else(|| "Dispositivo".into());
    let (token, sid) = new_session(&st, id, &device, c.platform.as_deref().unwrap_or("unknown"), &headers, ip).await?;
    crate::files::log(&st, id, None, "register", &email, None, Some(&device)).await;
    tracing::info!("account created");
    Ok((StatusCode::CREATED, Json(json!({ "token": token, "session_id": sid, "user": user_json(&r), "recovery_codes": codes }))))
}

pub async fn login(State(st): State<AppState>, ci: axum::extract::ConnectInfo<std::net::SocketAddr>, headers: HeaderMap, Json(c): Json<Credentials>) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers, Some(ci.0), st.cfg.trust_fly);
    let email = c.email.trim().to_lowercase();
    if !st.limiter.check(format!("login-ip:{}", ip.clone().unwrap_or_default()), 20, std::time::Duration::from_secs(300))
        || !st.limiter.check(format!("login-mail:{email}"), 10, std::time::Duration::from_secs(300))
    {
        return Err(ApiError::too_many());
    }
    use sqlx::Row;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {USER_COLS}, password_hash FROM users WHERE lower(email) = $1"))).bind(&email).fetch_optional(&st.db).await?;
    let hash = row.as_ref().map(|r| r.get::<String, _>("password_hash")).unwrap_or_else(|| util::DUMMY_HASH.clone());
    let pw = c.password.clone();
    let ok = tokio::task::spawn_blocking(move || verify_password(&pw, &hash)).await.map_err(ApiError::internal)?;
    let Some(r) = row.filter(|_| ok) else {
        return Err(ApiError::unauthorized("Correo o contraseña incorrectos"));
    };
    let uid: Uuid = r.get("id");
    let device = c.device_name.unwrap_or_else(|| "Dispositivo".into());
    let (token, sid) = new_session(&st, uid, &device, c.platform.as_deref().unwrap_or("unknown"), &headers, ip).await?;
    crate::files::log(&st, uid, None, "login", &device, c.platform.as_deref(), Some(&device)).await;
    Ok(Json(json!({ "token": token, "session_id": sid, "user": user_json(&r) })))
}

pub async fn logout(State(st): State<AppState>, u: AuthUser) -> ApiResult<StatusCode> {
    sqlx::query("DELETE FROM sessions WHERE id = $1").bind(u.session_id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn sessions(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(Uuid, String, String, Option<String>, DateTime<Utc>, DateTime<Utc>, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, device_name, platform, ip, created_at, last_seen_at, expires_at FROM sessions WHERE user_id = $1 AND expires_at > now() ORDER BY last_seen_at DESC")
            .bind(u.id)
            .fetch_all(&st.db)
            .await?;
    Ok(Json(json!({ "sessions": rows.into_iter().map(|r| json!({
        "id": r.0, "device_name": r.1, "platform": r.2, "ip": r.3, "created_at": r.4, "last_seen_at": r.5, "expires_at": r.6, "current": r.0 == u.session_id,
    })).collect::<Vec<_>>() })))
}

pub async fn revoke(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    let n = sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&st.db).await?.rows_affected();
    if n == 0 {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn revoke_others(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let n = sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id <> $2").bind(u.id).bind(u.session_id).execute(&st.db).await?.rows_affected();
    Ok(Json(json!({ "revoked": n })))
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current_password: String,
    new_password: String,
}

pub async fn change_password(State(st): State<AppState>, u: AuthUser, Json(p): Json<PasswordChange>) -> ApiResult<Json<Value>> {
    if !st.limiter.check(format!("pwchange:{}", u.id), 10, std::time::Duration::from_secs(600)) {
        return Err(ApiError::too_many());
    }
    check_password_policy(&p.new_password)?;
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1").bind(u.id).fetch_one(&st.db).await?;
    let cur = p.current_password.clone();
    if !tokio::task::spawn_blocking(move || verify_password(&cur, &hash)).await.map_err(ApiError::internal)? {
        return Err(ApiError::forbidden("La contraseña actual no es correcta"));
    }
    let np = p.new_password.clone();
    let nh = tokio::task::spawn_blocking(move || hash_password(&np)).await.map_err(ApiError::internal)?;
    sqlx::query("UPDATE users SET password_hash = $2, password_changed_at = now() WHERE id = $1").bind(u.id).bind(nh).execute(&st.db).await?;
    let n = sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id <> $2").bind(u.id).bind(u.session_id).execute(&st.db).await?.rows_affected();
    crate::files::log(&st, u.id, None, "password", "Contraseña cambiada", None, Some(&u.device)).await;
    Ok(Json(json!({ "ok": true, "other_sessions_revoked": n })))
}

#[derive(Deserialize)]
pub struct Recover {
    email: String,
    recovery_code: String,
    new_password: String,
}

/// Account recovery with one of the single-use codes shown at registration.
pub async fn recover(State(st): State<AppState>, ci: axum::extract::ConnectInfo<std::net::SocketAddr>, headers: HeaderMap, Json(r): Json<Recover>) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers, Some(ci.0), st.cfg.trust_fly);
    let email = r.email.trim().to_lowercase();
    if !st.limiter.check(format!("recover-ip:{}", ip.unwrap_or_default()), 10, std::time::Duration::from_secs(3600)) || !st.limiter.check(format!("recover:{email}"), 5, std::time::Duration::from_secs(3600)) {
        return Err(ApiError::too_many());
    }
    check_password_policy(&r.new_password)?;
    let code_hash = sha256_hex(r.recovery_code.trim().to_uppercase().as_str());
    let row: Option<(Uuid, Vec<String>)> = sqlx::query_as("SELECT id, recovery_hashes FROM users WHERE lower(email) = $1").bind(&email).fetch_optional(&st.db).await?;
    let Some((uid, codes)) = row.filter(|(_, c)| c.contains(&code_hash)) else {
        return Err(ApiError::forbidden("Correo o código de recuperación incorrectos"));
    };
    let remaining: Vec<String> = codes.into_iter().filter(|c| *c != code_hash).collect();
    let np = r.new_password.clone();
    let nh = tokio::task::spawn_blocking(move || hash_password(&np)).await.map_err(ApiError::internal)?;
    sqlx::query("UPDATE users SET password_hash = $2, recovery_hashes = $3, password_changed_at = now() WHERE id = $1").bind(uid).bind(nh).bind(&remaining).execute(&st.db).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(uid).execute(&st.db).await?;
    crate::files::log(&st, uid, None, "recover", "Cuenta recuperada", None, None).await;
    Ok(Json(json!({ "ok": true, "remaining_codes": remaining.len() })))
}

#[derive(Deserialize)]
pub struct PasswordOnly {
    password: String,
}

pub async fn new_recovery_codes(State(st): State<AppState>, u: AuthUser, Json(p): Json<PasswordOnly>) -> ApiResult<Json<Value>> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1").bind(u.id).fetch_one(&st.db).await?;
    let pw = p.password.clone();
    if !tokio::task::spawn_blocking(move || verify_password(&pw, &hash)).await.map_err(ApiError::internal)? {
        return Err(ApiError::forbidden("Contraseña incorrecta"));
    }
    let codes: Vec<String> = (0..10).map(|_| util::recovery_code()).collect();
    let hashes: Vec<String> = codes.iter().map(|c| sha256_hex(c)).collect();
    sqlx::query("UPDATE users SET recovery_hashes = $2 WHERE id = $1").bind(u.id).bind(&hashes).execute(&st.db).await?;
    Ok(Json(json!({ "recovery_codes": codes })))
}

pub async fn me(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {USER_COLS} FROM users WHERE id = $1"))).bind(u.id).fetch_one(&st.db).await?;
    Ok(Json(json!({ "user": user_json(&r), "session_id": u.session_id, "device": u.device })))
}

#[derive(Deserialize)]
pub struct MePatch {
    display_name: Option<String>,
}

pub async fn update_me(State(st): State<AppState>, u: AuthUser, Json(p): Json<MePatch>) -> ApiResult<Json<Value>> {
    if let Some(n) = p.display_name {
        let n: String = n.trim().chars().take(64).collect();
        if n.is_empty() {
            return Err(ApiError::bad("El nombre no puede estar vacío"));
        }
        sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1").bind(u.id).bind(n).execute(&st.db).await?;
    }
    me(State(st), u).await
}

/// Delete the account and everything in it (files, versions, blobs, shares,
/// sessions). Requires the password.
pub async fn delete_me(State(st): State<AppState>, u: AuthUser, Json(p): Json<PasswordOnly>) -> ApiResult<Json<Value>> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1").bind(u.id).fetch_one(&st.db).await?;
    let pw = p.password.clone();
    if !tokio::task::spawn_blocking(move || verify_password(&pw, &hash)).await.map_err(ApiError::internal)? {
        return Err(ApiError::forbidden("Contraseña incorrecta"));
    }
    let keys: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT storage_key FROM versions WHERE owner_id = $1").bind(u.id).fetch_all(&st.db).await?;
    let ups: Vec<(Uuid, String, Option<String>)> = sqlx::query_as("SELECT id, storage_key, s3_upload_id FROM uploads WHERE owner_id = $1").bind(u.id).fetch_all(&st.db).await?;
    sqlx::query("DELETE FROM users WHERE id = $1").bind(u.id).execute(&st.db).await?;
    for (id, key, s3) in ups {
        st.storage.abort(&key, s3.as_deref(), id).await;
    }
    for (k,) in &keys {
        st.storage.delete(k).await;
    }
    tracing::info!("account deleted");
    Ok(Json(json!({ "deleted": true, "blobs": keys.len() })))
}
