//! Object storage behind the API. Clients never see storage credentials: they
//! get short-lived signed URLs for each upload part and each download.
//!
//! * `S3`: any S3-compatible service (Tigris on Fly.io, AWS, R2, MinIO). URLs
//!   are presigned (SigV4) and go straight to the bucket.
//! * `Local`: files on disk (development, tests, small self-hosted installs).
//!   URLs point to this server's `/blob/{token}` with an HMAC-signed token.

use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use futures_util::StreamExt;
use hmac::{KeyInit, Mac};
use rusty_s3::S3Action;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use uuid::Uuid;

pub enum Storage {
    Local { root: PathBuf, public_url: String, key: Vec<u8> },
    S3 { bucket: rusty_s3::Bucket, creds: rusty_s3::Credentials, agent: ureq::Agent },
}

#[derive(Serialize, Deserialize)]
struct BlobClaims {
    k: String,
    m: String,
    #[serde(default)]
    u: Option<Uuid>,
    #[serde(default)]
    p: Option<u32>,
    e: i64,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    l: Option<u64>,
}

pub struct Part {
    pub number: u32,
    pub etag: String,
    pub size: u64,
}

fn content_disposition(name: &str) -> String {
    let ascii: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || " ._-()".contains(c) { c } else { '_' }).collect();
    let enc: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{enc}")
}

impl Storage {
    pub fn from_env(public_url: &str) -> Result<Storage, String> {
        let kind = std::env::var("STORAGE").unwrap_or_else(|_| if std::env::var("BUCKET_NAME").is_ok() { "s3".into() } else { "local".into() });
        if kind == "s3" {
            let endpoint = std::env::var("AWS_ENDPOINT_URL_S3").unwrap_or_else(|_| "https://fly.storage.tigris.dev".into());
            let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "auto".into());
            let name = std::env::var("BUCKET_NAME").map_err(|_| "Falta BUCKET_NAME")?;
            let key = std::env::var("AWS_ACCESS_KEY_ID").map_err(|_| "Falta AWS_ACCESS_KEY_ID")?;
            let secret = std::env::var("AWS_SECRET_ACCESS_KEY").map_err(|_| "Falta AWS_SECRET_ACCESS_KEY")?;
            let url = url::Url::parse(&endpoint).map_err(|e| e.to_string())?;
            let bucket = rusty_s3::Bucket::new(url, rusty_s3::UrlStyle::Path, name, region).map_err(|e| e.to_string())?;
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(120))).build().into();
            return Ok(Storage::S3 { bucket, creds: rusty_s3::Credentials::new(key, secret), agent });
        }
        let root = PathBuf::from(std::env::var("STORAGE_DIR").unwrap_or_else(|_| "./data/storage".into()));
        std::fs::create_dir_all(root.join("blobs")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(root.join("uploads")).map_err(|e| e.to_string())?;
        let key = match std::env::var("SIGNING_KEY") {
            Ok(k) if k.len() >= 32 => k.into_bytes(),
            _ => crate::util::random_bytes::<32>().to_vec(),
        };
        Ok(Storage::Local { root, public_url: public_url.trim_end_matches('/').to_string(), key })
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Storage::Local { .. } => "local",
            Storage::S3 { .. } => "s3",
        }
    }

    fn sign_local(key: &[u8], claims: &BlobClaims) -> String {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let payload = b64.encode(serde_json::to_vec(claims).unwrap());
        let mut mac = hmac::Hmac::<Sha256>::new_from_slice(key).unwrap();
        mac.update(payload.as_bytes());
        format!("{payload}.{}", b64.encode(mac.finalize().into_bytes()))
    }

    fn verify_local(&self, token: &str) -> Option<BlobClaims> {
        let Storage::Local { key, .. } = self else { return None };
        let (payload, sig) = token.split_once('.')?;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut mac = hmac::Hmac::<Sha256>::new_from_slice(key).ok()?;
        mac.update(payload.as_bytes());
        mac.verify_slice(&b64.decode(sig).ok()?).ok()?;
        let c: BlobClaims = serde_json::from_slice(&b64.decode(payload).ok()?).ok()?;
        (c.e >= chrono::Utc::now().timestamp()).then_some(c)
    }

    fn blob_path(root: &std::path::Path, key: &str) -> PathBuf {
        root.join("blobs").join(key.replace('/', "_"))
    }

    async fn s3<F>(&self, f: F) -> Result<(u16, String, HeaderMap), String>
    where
        F: FnOnce(&rusty_s3::Bucket, &rusty_s3::Credentials, &ureq::Agent) -> Result<(u16, String, HeaderMap), String> + Send + 'static,
    {
        let Storage::S3 { bucket, creds, agent } = self else { return Err("not s3".into()) };
        let (b, c, a) = (bucket.clone(), creds.clone(), agent.clone());
        tokio::task::spawn_blocking(move || f(&b, &c, &a)).await.map_err(|e| e.to_string())?
    }

    /// Start a multipart upload; returns the S3 upload id (None for local storage).
    pub async fn begin(&self, key: &str) -> ApiResult<Option<String>> {
        match self {
            Storage::Local { .. } => Ok(None),
            Storage::S3 { .. } => {
                let key = key.to_string();
                let (st, body, _) = self
                    .s3(move |b, c, a| {
                        let url = b.create_multipart_upload(Some(c), &key).sign(Duration::from_secs(300));
                        let mut r = a.post(url.as_str()).send_empty().map_err(|e| e.to_string())?;
                        Ok((r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default(), HeaderMap::new()))
                    })
                    .await
                    .map_err(ApiError::internal)?;
                if st != 200 {
                    return Err(ApiError::internal(format!("S3 create multipart {st}: {body}")));
                }
                let r = rusty_s3::actions::CreateMultipartUpload::parse_response(&body).map_err(ApiError::internal)?;
                Ok(Some(r.upload_id().to_string()))
            }
        }
    }

    pub fn part_url(&self, key: &str, s3_id: Option<&str>, upload: Uuid, part: u32, max_len: u64) -> String {
        match self {
            Storage::Local { public_url, key: k, .. } => {
                let c = BlobClaims { k: key.into(), m: "put".into(), u: Some(upload), p: Some(part), e: chrono::Utc::now().timestamp() + 3600, n: None, l: Some(max_len) };
                format!("{public_url}/blob/{}", Self::sign_local(k, &c))
            }
            Storage::S3 { bucket, creds, .. } => bucket.upload_part(Some(creds), key, part as u16, s3_id.unwrap_or("")).sign(Duration::from_secs(3600)).to_string(),
        }
    }

    pub async fn parts(&self, key: &str, s3_id: Option<&str>, upload: Uuid) -> ApiResult<Vec<Part>> {
        match self {
            Storage::Local { root, .. } => {
                let dir = root.join("uploads").join(upload.to_string());
                let mut out = vec![];
                if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
                    while let Ok(Some(e)) = rd.next_entry().await {
                        let name = e.file_name().to_string_lossy().to_string();
                        if let Some(n) = name.strip_suffix(".part").and_then(|n| n.parse::<u32>().ok()) {
                            let etag = tokio::fs::read_to_string(dir.join(format!("{n}.etag"))).await.unwrap_or_default();
                            let size = e.metadata().await.map(|m| m.len()).unwrap_or(0);
                            if !etag.is_empty() {
                                out.push(Part { number: n, etag, size });
                            }
                        }
                    }
                }
                out.sort_by_key(|p| p.number);
                Ok(out)
            }
            Storage::S3 { .. } => {
                let (key, id) = (key.to_string(), s3_id.unwrap_or("").to_string());
                let (st, body, _) = self
                    .s3(move |b, c, a| {
                        let url = b.list_parts(Some(c), &key, &id).sign(Duration::from_secs(300));
                        let mut r = a.get(url.as_str()).call().map_err(|e| e.to_string())?;
                        Ok((r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default(), HeaderMap::new()))
                    })
                    .await
                    .map_err(ApiError::internal)?;
                if st != 200 {
                    return Ok(vec![]);
                }
                let r = rusty_s3::actions::ListParts::parse_response(&body).map_err(ApiError::internal)?;
                Ok(r.parts.into_iter().map(|p| Part { number: p.number as u32, etag: p.etag, size: p.size }).collect())
            }
        }
    }

    /// Join the parts into the final object. `parts` must be 1..=n in order.
    pub async fn complete(&self, key: &str, s3_id: Option<&str>, upload: Uuid, parts: &[(u32, String)], size: u64) -> ApiResult<()> {
        match self {
            Storage::Local { root, .. } => {
                let dir = root.join("uploads").join(upload.to_string());
                let dest = Self::blob_path(root, key);
                let tmp = dest.with_extension("tmp");
                let mut out = tokio::fs::File::create(&tmp).await.map_err(ApiError::internal)?;
                let mut total = 0u64;
                for (n, etag) in parts {
                    let stored = tokio::fs::read_to_string(dir.join(format!("{n}.etag"))).await.unwrap_or_default();
                    if stored.trim_matches('"') != etag.trim_matches('"') {
                        let _ = tokio::fs::remove_file(&tmp).await;
                        return Err(ApiError::bad(format!("La parte {n} no coincide (ETag)")));
                    }
                    let mut f = tokio::fs::File::open(dir.join(format!("{n}.part"))).await.map_err(|_| ApiError::bad(format!("Falta la parte {n}")))?;
                    total += tokio::io::copy(&mut f, &mut out).await.map_err(ApiError::internal)?;
                }
                out.flush().await.map_err(ApiError::internal)?;
                drop(out);
                if total != size {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    return Err(ApiError::bad(format!("Tamaño final {total} ≠ declarado {size}")));
                }
                tokio::fs::rename(&tmp, &dest).await.map_err(ApiError::internal)?;
                let _ = tokio::fs::remove_dir_all(&dir).await;
                Ok(())
            }
            Storage::S3 { .. } => {
                if parts.is_empty() {
                    // Zero-byte file: plain PUT.
                    let key = key.to_string();
                    let (st, body, _) = self
                        .s3(move |b, c, a| {
                            let url = b.put_object(Some(c), &key).sign(Duration::from_secs(300));
                            let mut r = a.put(url.as_str()).send(&[][..]).map_err(|e| e.to_string())?;
                            Ok((r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default(), HeaderMap::new()))
                        })
                        .await
                        .map_err(ApiError::internal)?;
                    if st != 200 {
                        return Err(ApiError::internal(format!("S3 put {st}: {body}")));
                    }
                    return Ok(());
                }
                let (key2, id) = (key.to_string(), s3_id.unwrap_or("").to_string());
                let etags: Vec<String> = parts.iter().map(|p| p.1.clone()).collect();
                let (st, body, _) = self
                    .s3(move |b, c, a| {
                        let action = b.complete_multipart_upload(Some(c), &key2, &id, etags.iter().map(String::as_str));
                        let url = action.sign(Duration::from_secs(300));
                        let xml = action.body();
                        let mut r = a.post(url.as_str()).send(xml.as_bytes()).map_err(|e| e.to_string())?;
                        Ok((r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default(), HeaderMap::new()))
                    })
                    .await
                    .map_err(ApiError::internal)?;
                if st != 200 || body.contains("<Error>") {
                    return Err(ApiError::bad(format!("El almacenamiento rechazó la subida ({st})")));
                }
                match self.head(key).await? {
                    Some(n) if n == size => Ok(()),
                    Some(n) => Err(ApiError::bad(format!("Tamaño final {n} ≠ declarado {size}"))),
                    None => Err(ApiError::internal("objeto ausente tras completar")),
                }
            }
        }
    }

    pub async fn abort(&self, key: &str, s3_id: Option<&str>, upload: Uuid) {
        match self {
            Storage::Local { root, .. } => {
                let _ = tokio::fs::remove_dir_all(root.join("uploads").join(upload.to_string())).await;
            }
            Storage::S3 { .. } => {
                let (key, id) = (key.to_string(), s3_id.unwrap_or("").to_string());
                if id.is_empty() {
                    return;
                }
                let _ = self
                    .s3(move |b, c, a| {
                        let url = b.abort_multipart_upload(Some(c), &key, &id).sign(Duration::from_secs(300));
                        let r = a.delete(url.as_str()).call().map_err(|e| e.to_string())?;
                        Ok((r.status().as_u16(), String::new(), HeaderMap::new()))
                    })
                    .await;
            }
        }
    }

    pub async fn head(&self, key: &str) -> ApiResult<Option<u64>> {
        match self {
            Storage::Local { root, .. } => Ok(tokio::fs::metadata(Self::blob_path(root, key)).await.ok().map(|m| m.len())),
            Storage::S3 { .. } => {
                let key = key.to_string();
                let (st, _, h) = self
                    .s3(move |b, c, a| {
                        let url = b.head_object(Some(c), &key).sign(Duration::from_secs(300));
                        let r = a.head(url.as_str()).call().map_err(|e| e.to_string())?;
                        let mut h = HeaderMap::new();
                        if let Some(v) = r.headers().get("content-length") {
                            h.insert(header::CONTENT_LENGTH, v.clone());
                        }
                        Ok((r.status().as_u16(), String::new(), h))
                    })
                    .await
                    .map_err(ApiError::internal)?;
                Ok((st == 200).then(|| h.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0)))
            }
        }
    }

    pub fn get_url(&self, key: &str, filename: &str, ttl: Duration) -> String {
        match self {
            Storage::Local { public_url, key: k, .. } => {
                let c = BlobClaims { k: key.into(), m: "get".into(), u: None, p: None, e: chrono::Utc::now().timestamp() + ttl.as_secs() as i64, n: Some(filename.into()), l: None };
                format!("{public_url}/blob/{}", Self::sign_local(k, &c))
            }
            Storage::S3 { bucket, creds, .. } => {
                let mut a = bucket.get_object(Some(creds), key);
                a.query_mut().insert("response-content-disposition", content_disposition(filename));
                a.sign(ttl).to_string()
            }
        }
    }

    pub async fn delete(&self, key: &str) {
        match self {
            Storage::Local { root, .. } => {
                let _ = tokio::fs::remove_file(Self::blob_path(root, key)).await;
            }
            Storage::S3 { .. } => {
                let key = key.to_string();
                let _ = self
                    .s3(move |b, c, a| {
                        let url = b.delete_object(Some(c), &key).sign(Duration::from_secs(300));
                        let r = a.delete(url.as_str()).call().map_err(|e| e.to_string())?;
                        Ok((r.status().as_u16(), String::new(), HeaderMap::new()))
                    })
                    .await;
            }
        }
    }
}

// ---- local blob endpoint (signed tokens) -----------------------------------

pub async fn blob_put(State(st): State<AppState>, AxPath(token): AxPath<String>, body: Body) -> Result<Response, ApiError> {
    let c = st.storage.verify_local(&token).filter(|c| c.m == "put").ok_or_else(|| ApiError::forbidden("Firma no válida o caducada"))?;
    let Storage::Local { root, .. } = &st.storage else { return Err(ApiError::not_found()) };
    let (Some(u), Some(p)) = (c.u, c.p) else { return Err(ApiError::bad("Token incompleto")) };
    let max = c.l.unwrap_or(64 << 20);
    let dir = root.join("uploads").join(u.to_string());
    tokio::fs::create_dir_all(&dir).await.map_err(ApiError::internal)?;
    let tmp = dir.join(format!("{p}.tmp-{}", Uuid::new_v4()));
    let mut f = tokio::fs::File::create(&tmp).await.map_err(ApiError::internal)?;
    let mut stream = body.into_data_stream();
    let mut hasher = md5::Md5::new();
    let mut n = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::bad(e.to_string()))?;
        n += chunk.len() as u64;
        if n > max {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "La parte supera el tamaño permitido"));
        }
        md5::Digest::update(&mut hasher, &chunk);
        f.write_all(&chunk).await.map_err(ApiError::internal)?;
    }
    f.flush().await.map_err(ApiError::internal)?;
    drop(f);
    let etag = format!("\"{}\"", hex::encode(md5::Digest::finalize(hasher)));
    tokio::fs::rename(&tmp, dir.join(format!("{p}.part"))).await.map_err(ApiError::internal)?;
    tokio::fs::write(dir.join(format!("{p}.etag")), &etag).await.map_err(ApiError::internal)?;
    Ok((StatusCode::OK, [(header::ETAG, etag)]).into_response())
}

pub async fn blob_get(State(st): State<AppState>, AxPath(token): AxPath<String>, headers: HeaderMap) -> Result<Response, ApiError> {
    let c = st.storage.verify_local(&token).filter(|c| c.m == "get").ok_or_else(|| ApiError::forbidden("Firma no válida o caducada"))?;
    let Storage::Local { root, .. } = &st.storage else { return Err(ApiError::not_found()) };
    let path = Storage::blob_path(root, &c.k);
    let mut f = tokio::fs::File::open(&path).await.map_err(|_| ApiError::not_found())?;
    let len = f.metadata().await.map_err(ApiError::internal)?.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|r| r.strip_prefix("bytes=")).and_then(|r| {
        let (a, b) = r.split_once('-')?;
        let start: u64 = a.parse().ok()?;
        let end: u64 = if b.is_empty() { len.saturating_sub(1) } else { b.parse().ok()? };
        (start < len && start <= end).then_some((start, end.min(len - 1)))
    });
    let name = c.n.unwrap_or_else(|| "archivo".into());
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, content_disposition(&name))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-store");
    let (start, count) = match range {
        Some((s, e)) => {
            builder = builder.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {s}-{e}/{len}"));
            (s, e - s + 1)
        }
        None => (0, len),
    };
    f.seek(std::io::SeekFrom::Start(start)).await.map_err(ApiError::internal)?;
    let stream = tokio_util::io::ReaderStream::new(f.take(count));
    builder.header(header::CONTENT_LENGTH, count).body(Body::from_stream(stream)).map_err(ApiError::internal)
}

pub fn new_key(owner: Uuid) -> String {
    format!("u/{owner}/{}", Uuid::new_v4())
}
