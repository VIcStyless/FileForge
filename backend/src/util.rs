//! Tokens, password hashing, validation and rate limiting.

use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS random generator");
    b
}

/// URL-safe random token with a prefix (`ffs_` sessions, `ffl_` share links).
pub fn token(prefix: &str) -> String {
    format!("{prefix}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>()))
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

const ARGON_M: u32 = 19 * 1024;
const ARGON_T: u32 = 2;
const ARGON_P: u32 = 1;

fn argon(m: u32, t: u32, p: u32) -> argon2::Argon2<'static> {
    let params = argon2::Params::new(m, t, p, Some(32)).expect("argon2 params");
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
}

/// Argon2id (OWASP parameters) in PHC string format.
pub fn hash_password(pw: &str) -> String {
    let salt = random_bytes::<16>();
    let mut out = [0u8; 32];
    argon(ARGON_M, ARGON_T, ARGON_P).hash_password_into(pw.as_bytes(), &salt, &mut out).expect("argon2");
    let b64 = base64::engine::general_purpose::STANDARD_NO_PAD;
    format!("$argon2id$v=19$m={ARGON_M},t={ARGON_T},p={ARGON_P}${}${}", b64.encode(salt), b64.encode(out))
}

pub fn verify_password(pw: &str, phc: &str) -> bool {
    let parts: Vec<&str> = phc.split('$').collect();
    if parts.len() != 6 || parts[1] != "argon2id" {
        return false;
    }
    let mut m = 0;
    let mut t = 0;
    let mut p = 0;
    for kv in parts[3].split(',') {
        match kv.split_once('=') {
            Some(("m", v)) => m = v.parse().unwrap_or(0),
            Some(("t", v)) => t = v.parse().unwrap_or(0),
            Some(("p", v)) => p = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    let b64 = base64::engine::general_purpose::STANDARD_NO_PAD;
    let (Ok(salt), Ok(expected)) = (b64.decode(parts[4]), b64.decode(parts[5])) else { return false };
    if m == 0 || t == 0 || p == 0 || expected.len() != 32 {
        return false;
    }
    let mut out = [0u8; 32];
    if argon(m, t, p).hash_password_into(pw.as_bytes(), &salt, &mut out).is_err() {
        return false;
    }
    // Constant-time comparison.
    out.iter().zip(expected.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// A valid hash of a random password: verifying against it costs the same as a
/// real check, so "unknown email" and "wrong password" take the same time.
pub static DUMMY_HASH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| hash_password("fileforge-dummy-password"));

pub fn valid_email(e: &str) -> bool {
    let e = e.trim();
    e.len() <= 254 && e.split_once('@').map(|(a, d)| !a.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.')).unwrap_or(false) && !e.contains(char::is_whitespace)
}

/// File/folder names: no separators, no control characters, not "." or "..".
pub fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n == "." || n == ".." {
        return Err("Nombre no válido".into());
    }
    if n.chars().count() > 255 {
        return Err("El nombre es demasiado largo (máx. 255)".into());
    }
    if n.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err("El nombre no puede contener / \\ ni caracteres de control".into());
    }
    Ok(n.to_string())
}

/// `name (1).ext`, `name (2).ext`…
pub fn numbered(name: &str, n: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Fixed-window limiter keyed by (bucket, client).
pub struct Limiter {
    map: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Limiter {
    pub fn new() -> Self {
        Limiter { map: Mutex::new(HashMap::new()) }
    }
    pub fn check(&self, key: String, limit: u32, window: Duration) -> bool {
        let mut m = self.map.lock().unwrap();
        if m.len() > 50_000 {
            m.retain(|_, v| v.0.elapsed() < Duration::from_secs(3600));
        }
        let e = m.entry(key).or_insert((Instant::now(), 0));
        if e.0.elapsed() > window {
            *e = (Instant::now(), 0);
        }
        e.1 += 1;
        e.1 <= limit
    }
}

pub fn recovery_code() -> String {
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let b = random_bytes::<8>();
    let s: String = b.iter().map(|x| A[(*x as usize) % A.len()] as char).collect();
    format!("{}-{}", &s[..4], &s[4..])
}
