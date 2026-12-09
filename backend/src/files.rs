//! Files and folders: listing, folders, move/rename/copy, trash and restore,
//! versions, search, recent, favorites, quota, activity, downloads.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::util::{clean_name, numbered};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

pub const MAX_VERSIONS: i64 = 10;
pub const NODE_COLS: &str = "id, parent_id, name, is_dir, size, mime, sha256, version_id, favorite, created_at, updated_at, deleted_at";

#[derive(sqlx::FromRow, Serialize, Clone, Debug)]
pub struct Node {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    pub mime: Option<String>,
    pub sha256: Option<String>,
    pub version_id: Option<Uuid>,
    pub favorite: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

pub async fn log(st: &AppState, owner: Uuid, node: Option<Uuid>, action: &str, name: &str, detail: Option<&str>, device: Option<&str>) {
    let _ = sqlx::query("INSERT INTO activity (owner_id, node_id, action, name, detail, device) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(owner)
        .bind(node)
        .bind(action)
        .bind(name.chars().take(300).collect::<String>())
        .bind(detail)
        .bind(device)
        .execute(&st.db)
        .await;
}

/// "root" / "" / null → None; otherwise a UUID.
pub fn parse_parent(p: &Option<String>) -> ApiResult<Option<Uuid>> {
    match p.as_deref() {
        None | Some("") | Some("root") | Some("null") => Ok(None),
        Some(s) => Uuid::parse_str(s).map(Some).map_err(|_| ApiError::bad("parent_id no válido")),
    }
}

pub async fn get_owned(st: &AppState, owner: Uuid, id: Uuid) -> ApiResult<Node> {
    sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL")))
        .bind(id)
        .bind(owner)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)
}

async fn ensure_folder(st: &AppState, owner: Uuid, parent: Option<Uuid>) -> ApiResult<()> {
    if let Some(p) = parent {
        let n = get_owned(st, owner, p).await?;
        if !n.is_dir {
            return Err(ApiError::bad("El destino no es una carpeta"));
        }
    }
    Ok(())
}

pub async fn path_of(st: &AppState, owner: Uuid, id: Option<Uuid>) -> ApiResult<Vec<Value>> {
    let Some(id) = id else { return Ok(vec![]) };
    let rows: Vec<(Uuid, String, i32)> = sqlx::query_as(
        "WITH RECURSIVE a AS (SELECT id, parent_id, name, 0 AS d FROM nodes WHERE id = $1 AND owner_id = $2
           UNION ALL SELECT n.id, n.parent_id, n.name, a.d + 1 FROM nodes n JOIN a ON n.id = a.parent_id)
         SELECT id, name, d FROM a ORDER BY d DESC",
    )
    .bind(id)
    .bind(owner)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|(id, name, _)| json!({ "id": id, "name": name })).collect())
}

pub async fn name_taken(db: &mut sqlx::PgConnection, owner: Uuid, parent: Option<Uuid>, name: &str) -> ApiResult<Option<Uuid>> {
    let r: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM nodes WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND lower(name) = lower($3) AND deleted_at IS NULL")
        .bind(owner)
        .bind(parent)
        .bind(name)
        .fetch_optional(db)
        .await?;
    Ok(r.map(|r| r.0))
}

pub async fn free_name(db: &mut sqlx::PgConnection, owner: Uuid, parent: Option<Uuid>, name: &str) -> ApiResult<String> {
    if name_taken(db, owner, parent, name).await?.is_none() {
        return Ok(name.to_string());
    }
    for n in 1..10_000 {
        let c = numbered(name, n);
        if name_taken(db, owner, parent, &c).await?.is_none() {
            return Ok(c);
        }
    }
    Err(ApiError::conflict("No hay un nombre libre"))
}

#[derive(Deserialize)]
pub struct ListQuery {
    parent: Option<String>,
    sort: Option<String>,
    order: Option<String>,
}

fn order_clause(sort: Option<&str>, order: Option<&str>) -> String {
    let dir = if order == Some("desc") { "DESC" } else { "ASC" };
    let col = match sort {
        Some("size") => "size",
        Some("updated") | Some("date") => "updated_at",
        Some("type") => "lower(substring(name from '\\.([^.]*)$')) NULLS FIRST, lower(name)",
        _ => "lower(name)",
    };
    format!("is_dir DESC, {col} {dir}, id")
}

pub async fn list(State(st): State<AppState>, u: AuthUser, Query(q): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let parent = parse_parent(&q.parent)?;
    let folder = match parent {
        Some(p) => {
            let n = get_owned(&st, u.id, p).await?;
            if !n.is_dir {
                return Err(ApiError::bad("No es una carpeta"));
            }
            Some(n)
        }
        None => None,
    };
    let items = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!(
        "SELECT {NODE_COLS} FROM nodes WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL ORDER BY {} LIMIT 10000",
        order_clause(q.sort.as_deref(), q.order.as_deref())
    )))
    .bind(u.id)
    .bind(parent)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({ "folder": folder, "path": path_of(&st, u.id, parent).await?, "items": items })))
}

pub async fn get_node(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let n = get_owned(&st, u.id, id).await?;
    let path = path_of(&st, u.id, Some(id)).await?;
    Ok(Json(json!({ "node": n, "path": path })))
}

/// All live descendants with their relative paths (sync and folder downloads).
pub async fn tree(State(st): State<AppState>, u: AuthUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let root = parse_parent(&Some(id))?;
    if let Some(r) = root {
        ensure_folder(&st, u.id, Some(r)).await?;
    }
    let rows = sqlx::query(
        "WITH RECURSIVE t AS (
            SELECT id, parent_id, name, is_dir, size, sha256, version_id, updated_at, name::text AS path, 1 AS depth
              FROM nodes WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL
            UNION ALL
            SELECT n.id, n.parent_id, n.name, n.is_dir, n.size, n.sha256, n.version_id, n.updated_at, t.path || '/' || n.name, t.depth + 1
              FROM nodes n JOIN t ON n.parent_id = t.id WHERE n.deleted_at IS NULL AND t.is_dir AND t.depth < 64)
         SELECT * FROM t ORDER BY path LIMIT 200000",
    )
    .bind(u.id)
    .bind(root)
    .fetch_all(&st.db)
    .await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"), "parent_id": r.get::<Option<Uuid>, _>("parent_id"),
                "name": r.get::<String, _>("name"), "path": r.get::<String, _>("path"),
                "is_dir": r.get::<bool, _>("is_dir"), "size": r.get::<i64, _>("size"),
                "sha256": r.get::<Option<String>, _>("sha256"), "version_id": r.get::<Option<Uuid>, _>("version_id"),
                "updated_at": r.get::<DateTime<Utc>, _>("updated_at"),
            })
        })
        .collect();
    Ok(Json(json!({ "root": root, "items": items })))
}

#[derive(Deserialize)]
pub struct NewFolder {
    parent_id: Option<String>,
    name: String,
}

pub async fn mkdir(State(st): State<AppState>, u: AuthUser, Json(b): Json<NewFolder>) -> ApiResult<(StatusCode, Json<Node>)> {
    let parent = parse_parent(&b.parent_id)?;
    ensure_folder(&st, u.id, parent).await?;
    let name = clean_name(&b.name).map_err(ApiError::bad)?;
    let n = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("INSERT INTO nodes (id, owner_id, parent_id, name, is_dir) VALUES ($1,$2,$3,$4,true) RETURNING {NODE_COLS}")))
        .bind(Uuid::new_v4())
        .bind(u.id)
        .bind(parent)
        .bind(&name)
        .fetch_one(&st.db)
        .await?;
    log(&st, u.id, Some(n.id), "mkdir", &name, None, Some(&u.device)).await;
    Ok((StatusCode::CREATED, Json(n)))
}

#[derive(Deserialize)]
pub struct Patch {
    name: Option<String>,
    parent_id: Option<String>,
    favorite: Option<bool>,
}

pub async fn update(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(p): Json<Patch>) -> ApiResult<Json<Node>> {
    let n = get_owned(&st, u.id, id).await?;
    let mut tx = st.db.begin().await?;
    let mut parent = n.parent_id;
    if p.parent_id.is_some() {
        parent = parse_parent(&p.parent_id)?;
        ensure_folder(&st, u.id, parent).await?;
        if let Some(dest) = parent {
            // No moving a folder into itself or its descendants.
            let cycle: Option<(Uuid,)> = sqlx::query_as(
                "WITH RECURSIVE a AS (SELECT id, parent_id FROM nodes WHERE id = $1 UNION ALL SELECT n.id, n.parent_id FROM nodes n JOIN a ON n.id = a.parent_id) SELECT id FROM a WHERE id = $2",
            )
            .bind(dest)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if cycle.is_some() {
                return Err(ApiError::bad("No se puede mover una carpeta dentro de sí misma"));
            }
        }
    }
    let name = match &p.name {
        Some(nm) => clean_name(nm).map_err(ApiError::bad)?,
        None => n.name.clone(),
    };
    let moved = parent != n.parent_id;
    if moved || name.to_lowercase() != n.name.to_lowercase() {
        if let Some(other) = name_taken(&mut tx, u.id, parent, &name).await? {
            if other != id {
                return Err(ApiError::conflict(format!("Ya existe «{name}» en el destino")));
            }
        }
    }
    let r = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!(
        "UPDATE nodes SET name = $3, parent_id = $4, favorite = COALESCE($5, favorite), updated_at = CASE WHEN $6 THEN now() ELSE updated_at END WHERE id = $1 AND owner_id = $2 RETURNING {NODE_COLS}"
    )))
    .bind(id)
    .bind(u.id)
    .bind(&name)
    .bind(parent)
    .bind(p.favorite)
    .bind(moved || name != n.name)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    if name != n.name {
        log(&st, u.id, Some(id), "rename", &name, Some(&n.name), Some(&u.device)).await;
    }
    if moved {
        log(&st, u.id, Some(id), "move", &name, None, Some(&u.device)).await;
    }
    Ok(Json(r))
}

#[derive(Deserialize)]
pub struct CopyBody {
    parent_id: Option<String>,
    name: Option<String>,
}

pub async fn copy(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(b): Json<CopyBody>) -> ApiResult<(StatusCode, Json<Node>)> {
    let src = get_owned(&st, u.id, id).await?;
    let dest = if b.parent_id.is_some() { parse_parent(&b.parent_id)? } else { src.parent_id };
    ensure_folder(&st, u.id, dest).await?;
    // Size of everything being copied (copies count towards the quota).
    let (bytes,): (i64,) = sqlx::query_as(
        "WITH RECURSIVE t AS (SELECT id, is_dir, size FROM nodes WHERE id = $1 UNION ALL SELECT n.id, n.is_dir, n.size FROM nodes n JOIN t ON n.parent_id = t.id WHERE n.deleted_at IS NULL)
         SELECT COALESCE(SUM(size), 0)::BIGINT FROM t WHERE NOT is_dir",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let mut tx = st.db.begin().await?;
    let (used, quota): (i64, i64) = sqlx::query_as("SELECT used_bytes, quota_bytes FROM users WHERE id = $1 FOR UPDATE").bind(u.id).fetch_one(&mut *tx).await?;
    if used + bytes > quota {
        return Err(ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "quota_exceeded", "No queda espacio en tu nube para la copia"));
    }
    let base = b.name.as_deref().map(clean_name).transpose().map_err(ApiError::bad)?.unwrap_or_else(|| src.name.clone());
    let name = free_name(&mut tx, u.id, dest, &base).await?;
    let mut queue: Vec<(Node, Option<Uuid>, String)> = vec![(src.clone(), dest, name)];
    let mut first: Option<Uuid> = None;
    while let Some((s, parent, nm)) = queue.pop() {
        let nid = Uuid::new_v4();
        first.get_or_insert(nid);
        if s.is_dir {
            sqlx::query("INSERT INTO nodes (id, owner_id, parent_id, name, is_dir) VALUES ($1,$2,$3,$4,true)").bind(nid).bind(u.id).bind(parent).bind(&nm).execute(&mut *tx).await?;
            let kids = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE parent_id = $1 AND deleted_at IS NULL"))).bind(s.id).fetch_all(&mut *tx).await?;
            for k in kids {
                let kn = k.name.clone();
                queue.push((k, Some(nid), kn));
            }
        } else {
            let v: Option<(String, i64, Option<String>)> = sqlx::query_as("SELECT storage_key, size, sha256 FROM versions WHERE id = $1").bind(s.version_id).fetch_optional(&mut *tx).await?;
            let Some((key, size, sha)) = v else { continue };
            let vid = Uuid::new_v4();
            sqlx::query("INSERT INTO nodes (id, owner_id, parent_id, name, is_dir, size, mime, sha256, version_id) VALUES ($1,$2,$3,$4,false,$5,$6,$7,$8)")
                .bind(nid)
                .bind(u.id)
                .bind(parent)
                .bind(&nm)
                .bind(size)
                .bind(&s.mime)
                .bind(&sha)
                .bind(vid)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO versions (id, node_id, owner_id, size, sha256, storage_key, device) VALUES ($1,$2,$3,$4,$5,$6,$7)")
                .bind(vid)
                .bind(nid)
                .bind(u.id)
                .bind(size)
                .bind(&sha)
                .bind(&key)
                .bind(&u.device)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("UPDATE users SET used_bytes = used_bytes + $2 WHERE id = $1").bind(u.id).bind(bytes).execute(&mut *tx).await?;
    tx.commit().await?;
    let n = get_owned(&st, u.id, first.unwrap()).await?;
    log(&st, u.id, Some(n.id), "copy", &n.name, Some(&src.name), Some(&u.device)).await;
    Ok((StatusCode::CREATED, Json(n)))
}

/// Move to trash (the node and everything inside). Recoverable for 30 days.
pub async fn trash(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let n = get_owned(&st, u.id, id).await?;
    let r = sqlx::query(
        "WITH RECURSIVE t AS (SELECT id FROM nodes WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            UNION ALL SELECT c.id FROM nodes c JOIN t ON c.parent_id = t.id WHERE c.deleted_at IS NULL)
         UPDATE nodes SET deleted_at = now(), trashed_with = $1 WHERE id IN (SELECT id FROM t)",
    )
    .bind(id)
    .bind(u.id)
    .execute(&st.db)
    .await?;
    log(&st, u.id, Some(id), "trash", &n.name, None, Some(&u.device)).await;
    Ok(Json(json!({ "trashed": r.rows_affected() })))
}

pub async fn restore(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Node>> {
    let mut tx = st.db.begin().await?;
    let n = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE id = $1 AND owner_id = $2 AND deleted_at IS NOT NULL AND trashed_with = $1")))
        .bind(id)
        .bind(u.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    // Parent gone or still in the trash → restore at the root.
    let mut parent = n.parent_id;
    if let Some(p) = parent {
        let alive: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM nodes WHERE id = $1 AND deleted_at IS NULL").bind(p).fetch_optional(&mut *tx).await?;
        if alive.is_none() {
            parent = None;
        }
    }
    let name = free_name(&mut tx, u.id, parent, &n.name).await?;
    sqlx::query("UPDATE nodes SET parent_id = $3, name = $4 WHERE id = $1 AND owner_id = $2").bind(id).bind(u.id).bind(parent).bind(&name).execute(&mut *tx).await?;
    sqlx::query("UPDATE nodes SET deleted_at = NULL, trashed_with = NULL WHERE owner_id = $1 AND trashed_with = $2").bind(u.id).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    log(&st, u.id, Some(id), "restore", &name, None, Some(&u.device)).await;
    Ok(Json(get_owned(&st, u.id, id).await?))
}

pub async fn trash_list(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {NODE_COLS}, (SELECT COALESCE(SUM(c.size),0)::BIGINT FROM nodes c WHERE c.trashed_with = n.id AND NOT c.is_dir) AS total
           FROM nodes n WHERE owner_id = $1 AND deleted_at IS NOT NULL AND trashed_with = id ORDER BY deleted_at DESC LIMIT 2000"
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({ "id": r.get::<Uuid, _>("id"), "name": r.get::<String, _>("name"), "is_dir": r.get::<bool, _>("is_dir"),
                    "size": r.get::<i64, _>("total"), "deleted_at": r.get::<Option<DateTime<Utc>>, _>("deleted_at"),
                    "parent_id": r.get::<Option<Uuid>, _>("parent_id"), "mime": r.get::<Option<String>, _>("mime") })
        })
        .collect();
    Ok(Json(json!({ "items": items, "retention_days": 30 })))
}

/// Delete a trashed tree for good: rows, quota and unreferenced blobs.
pub async fn purge_tree(st: &AppState, owner: Uuid, id: Uuid) -> ApiResult<i64> {
    let mut tx = st.db.begin().await?;
    let versions: Vec<(String, i64)> = sqlx::query_as(
        "SELECT v.storage_key, v.size FROM versions v JOIN nodes n ON n.id = v.node_id WHERE n.owner_id = $1 AND (n.trashed_with = $2 OR n.id = $2) AND n.deleted_at IS NOT NULL",
    )
    .bind(owner)
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let bytes: i64 = versions.iter().map(|v| v.1).sum();
    let n = sqlx::query("DELETE FROM nodes WHERE owner_id = $1 AND (trashed_with = $2 OR id = $2) AND deleted_at IS NOT NULL").bind(owner).bind(id).execute(&mut *tx).await?.rows_affected();
    if n == 0 {
        return Err(ApiError::not_found());
    }
    sqlx::query("UPDATE users SET used_bytes = GREATEST(used_bytes - $2, 0) WHERE id = $1").bind(owner).bind(bytes).execute(&mut *tx).await?;
    tx.commit().await?;
    delete_unreferenced(st, versions.into_iter().map(|v| v.0).collect()).await;
    Ok(bytes)
}

pub async fn delete_unreferenced(st: &AppState, keys: Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    for k in keys {
        if !seen.insert(k.clone()) {
            continue;
        }
        let still: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM versions WHERE storage_key = $1 LIMIT 1").bind(&k).fetch_optional(&st.db).await.unwrap_or(None);
        if still.is_none() {
            st.storage.delete(&k).await;
        }
    }
}

pub async fn purge(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let bytes = purge_tree(&st, u.id, id).await?;
    log(&st, u.id, None, "purge", &id.to_string(), None, Some(&u.device)).await;
    Ok(Json(json!({ "purged_bytes": bytes })))
}

pub async fn empty_trash(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let roots: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM nodes WHERE owner_id = $1 AND deleted_at IS NOT NULL AND trashed_with = id").bind(u.id).fetch_all(&st.db).await?;
    let mut total = 0;
    for (id,) in &roots {
        total += purge_tree(&st, u.id, *id).await.unwrap_or(0);
    }
    log(&st, u.id, None, "empty_trash", "Papelera vaciada", None, Some(&u.device)).await;
    Ok(Json(json!({ "purged_bytes": total, "count": roots.len() })))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
    limit: Option<i64>,
}

pub async fn search(State(st): State<AppState>, u: AuthUser, Query(q): Query<SearchQuery>) -> ApiResult<Json<Value>> {
    let term = q.q.trim().to_lowercase();
    if term.is_empty() {
        return Ok(Json(json!({ "items": [] })));
    }
    let pattern = format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let items = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE owner_id = $1 AND deleted_at IS NULL AND lower(name) LIKE $2 ESCAPE '\\' ORDER BY is_dir DESC, updated_at DESC LIMIT $3")))
        .bind(u.id)
        .bind(&pattern)
        .bind(q.limit.unwrap_or(200).clamp(1, 500))
        .fetch_all(&st.db)
        .await?;
    let ids: Vec<Uuid> = items.iter().map(|n| n.id).collect();
    let paths: Vec<(Uuid, String)> = sqlx::query_as(
        "WITH RECURSIVE a AS (SELECT id AS leaf, parent_id, name, 0 AS d FROM nodes WHERE id = ANY($1)
            UNION ALL SELECT a.leaf, n.parent_id, n.name, a.d + 1 FROM nodes n JOIN a ON n.id = a.parent_id)
         SELECT leaf, '/' || string_agg(name, '/' ORDER BY d DESC) FROM a GROUP BY leaf",
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let map: HashMap<Uuid, String> = paths.into_iter().collect();
    let out: Vec<Value> = items
        .into_iter()
        .map(|n| {
            let mut v = serde_json::to_value(&n).unwrap();
            v["path_text"] = json!(map.get(&n.id).cloned().unwrap_or_else(|| format!("/{}", n.name)));
            v
        })
        .collect();
    Ok(Json(json!({ "items": out })))
}

pub async fn recent(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let items = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE owner_id = $1 AND deleted_at IS NULL AND NOT is_dir ORDER BY updated_at DESC LIMIT 60")))
        .bind(u.id)
        .fetch_all(&st.db)
        .await?;
    Ok(Json(json!({ "items": items })))
}

pub async fn favorites(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let items = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE owner_id = $1 AND deleted_at IS NULL AND favorite ORDER BY is_dir DESC, lower(name)")))
        .bind(u.id)
        .fetch_all(&st.db)
        .await?;
    Ok(Json(json!({ "items": items })))
}

pub async fn quota(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let r = sqlx::query(
        "SELECT u.used_bytes, u.quota_bytes,
            (SELECT COUNT(*) FROM nodes WHERE owner_id = u.id AND deleted_at IS NULL AND NOT is_dir) AS files,
            (SELECT COUNT(*) FROM nodes WHERE owner_id = u.id AND deleted_at IS NULL AND is_dir) AS folders,
            (SELECT COALESCE(SUM(size),0)::BIGINT FROM nodes WHERE owner_id = u.id AND deleted_at IS NOT NULL AND NOT is_dir) AS trash_bytes,
            (SELECT COALESCE(SUM(v.size),0)::BIGINT FROM versions v JOIN nodes n ON n.id = v.node_id WHERE v.owner_id = u.id AND v.id <> n.version_id) AS versions_bytes
         FROM users u WHERE u.id = $1",
    )
    .bind(u.id)
    .fetch_one(&st.db)
    .await?;
    Ok(Json(json!({
        "used_bytes": r.get::<i64, _>("used_bytes"), "quota_bytes": r.get::<i64, _>("quota_bytes"),
        "files": r.get::<i64, _>("files"), "folders": r.get::<i64, _>("folders"),
        "trash_bytes": r.get::<i64, _>("trash_bytes"), "versions_bytes": r.get::<i64, _>("versions_bytes"),
        "max_file_bytes": st.cfg.max_file,
    })))
}

#[derive(Deserialize)]
pub struct Limit {
    limit: Option<i64>,
}

pub async fn activity(State(st): State<AppState>, u: AuthUser, Query(l): Query<Limit>) -> ApiResult<Json<Value>> {
    let rows: Vec<(i64, Option<Uuid>, String, String, Option<String>, Option<String>, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, node_id, action, name, detail, device, created_at FROM activity WHERE owner_id = $1 ORDER BY created_at DESC LIMIT $2")
            .bind(u.id)
            .bind(l.limit.unwrap_or(100).clamp(1, 500))
            .fetch_all(&st.db)
            .await?;
    Ok(Json(json!({ "items": rows.into_iter().map(|r| json!({ "id": r.0, "node_id": r.1, "action": r.2, "name": r.3, "detail": r.4, "device": r.5, "created_at": r.6 })).collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    version: Option<Uuid>,
}

pub async fn download(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Query(q): Query<DownloadQuery>) -> ApiResult<Json<Value>> {
    let n = get_owned(&st, u.id, id).await?;
    if n.is_dir {
        return Err(ApiError::bad("Las carpetas se descargan archivo a archivo (usa /tree)"));
    }
    let vid = q.version.or(n.version_id).ok_or_else(ApiError::not_found)?;
    let (key, size, sha): (String, i64, Option<String>) = sqlx::query_as("SELECT storage_key, size, sha256 FROM versions WHERE id = $1 AND node_id = $2 AND owner_id = $3")
        .bind(vid)
        .bind(id)
        .bind(u.id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let ttl = std::time::Duration::from_secs(600);
    Ok(Json(json!({ "url": st.storage.get_url(&key, &n.name, ttl), "name": n.name, "size": size, "sha256": sha, "expires_in": ttl.as_secs() })))
}

pub async fn versions(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let n = get_owned(&st, u.id, id).await?;
    let rows: Vec<(Uuid, i64, Option<String>, Option<String>, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, size, sha256, device, created_at FROM versions WHERE node_id = $1 AND owner_id = $2 ORDER BY created_at DESC").bind(id).bind(u.id).fetch_all(&st.db).await?;
    Ok(Json(json!({ "items": rows.into_iter().map(|r| json!({ "id": r.0, "size": r.1, "sha256": r.2, "device": r.3, "created_at": r.4, "current": Some(r.0) == n.version_id })).collect::<Vec<_>>() })))
}

pub async fn restore_version(State(st): State<AppState>, u: AuthUser, Path((id, vid)): Path<(Uuid, Uuid)>) -> ApiResult<Json<Node>> {
    let n = get_owned(&st, u.id, id).await?;
    let (key, size, sha): (String, i64, Option<String>) = sqlx::query_as("SELECT storage_key, size, sha256 FROM versions WHERE id = $1 AND node_id = $2 AND owner_id = $3")
        .bind(vid)
        .bind(id)
        .bind(u.id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut tx = st.db.begin().await?;
    let stale = add_version(&mut tx, u.id, id, size, sha.as_deref(), &key, &u.device).await?;
    tx.commit().await?;
    delete_unreferenced(&st, stale).await;
    log(&st, u.id, Some(id), "restore_version", &n.name, Some(&vid.to_string()), Some(&u.device)).await;
    Ok(Json(get_owned(&st, u.id, id).await?))
}

/// Attach new content to a file node; returns storage keys of pruned versions.
pub async fn add_version(tx: &mut sqlx::PgConnection, owner: Uuid, node: Uuid, size: i64, sha: Option<&str>, key: &str, device: &str) -> ApiResult<Vec<String>> {
    let vid = Uuid::new_v4();
    sqlx::query("INSERT INTO versions (id, node_id, owner_id, size, sha256, storage_key, device) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(vid)
        .bind(node)
        .bind(owner)
        .bind(size)
        .bind(sha)
        .bind(key)
        .bind(device)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE nodes SET version_id = $2, size = $3, sha256 = $4, updated_at = now() WHERE id = $1").bind(node).bind(vid).bind(size).bind(sha).execute(&mut *tx).await?;
    sqlx::query("UPDATE users SET used_bytes = used_bytes + $2 WHERE id = $1").bind(owner).bind(size).execute(&mut *tx).await?;
    // Keep the newest MAX_VERSIONS versions.
    let old: Vec<(Uuid, String, i64)> = sqlx::query_as("SELECT id, storage_key, size FROM versions WHERE node_id = $1 ORDER BY created_at DESC OFFSET $2").bind(node).bind(MAX_VERSIONS).fetch_all(&mut *tx).await?;
    let mut freed = 0;
    for (id, _, s) in &old {
        sqlx::query("DELETE FROM versions WHERE id = $1").bind(id).execute(&mut *tx).await?;
        freed += s;
    }
    if freed > 0 {
        sqlx::query("UPDATE users SET used_bytes = GREATEST(used_bytes - $2, 0) WHERE id = $1").bind(owner).bind(freed).execute(&mut *tx).await?;
    }
    Ok(old.into_iter().map(|o| o.1).collect())
}

#[derive(Deserialize)]
pub struct ResolveQuery {
    path: String,
}

pub async fn resolve(State(st): State<AppState>, u: AuthUser, Query(q): Query<ResolveQuery>) -> ApiResult<Json<Value>> {
    let mut cur: Option<Node> = None;
    for seg in q.path.split('/').filter(|s| !s.is_empty()) {
        let parent = cur.as_ref().map(|n| n.id);
        let n = sqlx::query_as::<_, Node>(sqlx::AssertSqlSafe(format!("SELECT {NODE_COLS} FROM nodes WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND lower(name) = lower($3) AND deleted_at IS NULL")))
            .bind(u.id)
            .bind(parent)
            .bind(seg)
            .fetch_optional(&st.db)
            .await?;
        match n {
            Some(n) => cur = Some(n),
            None => return Ok(Json(json!({ "node": null, "missing": seg }))),
        }
    }
    let path = path_of(&st, u.id, cur.as_ref().map(|n| n.id)).await?;
    Ok(Json(json!({ "node": cur, "path": path, "root": cur.is_none() })))
}
