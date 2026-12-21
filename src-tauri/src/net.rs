//! HTTP client and the parallel, verified download engine.
use futures_util::{stream, StreamExt};
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("ComputerLauncher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .build()
            .expect("http client")
    })
}

#[derive(Clone, Debug)]
pub struct Dl {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

pub fn sha1_hex(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(data);
    hex(&h.finalize())
}

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// True when the file is already there with the expected size (and hash for small files without size).
fn present(d: &Dl) -> bool {
    match std::fs::metadata(&d.path) {
        Ok(m) if m.is_file() => match (d.size, &d.sha1) {
            (Some(s), _) => m.len() == s,
            (None, Some(h)) => std::fs::read(&d.path).map(|b| &sha1_hex(&b) == h).unwrap_or(false),
            (None, None) => true,
        },
        _ => false,
    }
}

async fn fetch(d: &Dl, done: &AtomicU64) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400 * attempt)).await;
        }
        match fetch_once(d, done).await {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(format!("{} : {last}", d.url))
}

async fn fetch_once(d: &Dl, done: &AtomicU64) -> Result<(), String> {
    let r = client().get(&d.url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status()));
    }
    let mut body = Vec::with_capacity(d.size.unwrap_or(0) as usize);
    let mut s = r.bytes_stream();
    while let Some(chunk) = s.next().await {
        let c = chunk.map_err(|e| e.to_string())?;
        done.fetch_add(c.len() as u64, Ordering::Relaxed);
        body.extend_from_slice(&c);
    }
    if let Some(h) = &d.sha1 {
        if &sha1_hex(&body) != h {
            done.fetch_sub(body.len() as u64, Ordering::Relaxed);
            return Err("empreinte SHA-1 incorrecte".into());
        }
    }
    write_atomic(&d.path, &body)
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let tmp = path.with_extension(format!("part{}", rand::random::<u32>()));
    std::fs::write(&tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// Progress shared with the UI: bytes done / bytes to fetch.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

/// Downloads every missing file, 24 at a time. Files already present are skipped without a request.
pub async fn download_all(items: Vec<Dl>, progress: Arc<Progress>) -> Result<(), String> {
    let missing: Vec<Dl> = tokio::task::spawn_blocking(move || items.into_iter().filter(|d| !present(d)).collect())
        .await
        .map_err(|e| e.to_string())?;
    progress.total.fetch_add(missing.iter().map(|d| d.size.unwrap_or(0)).sum(), Ordering::Relaxed);
    let results: Vec<Result<(), String>> = stream::iter(missing)
        .map(|d| {
            let p = progress.clone();
            async move { fetch(&d, &p.done).await }
        })
        .buffer_unordered(24)
        .collect()
        .await;
    results.into_iter().collect()
}

pub async fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let r = client().get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {} ({url})", r.status()));
    }
    let b = r.bytes().await.map_err(|e| e.to_string())?;
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b);
    serde_json::from_slice(b).map_err(|e| e.to_string())
}

/// JSON from the cache when its hash matches, else from the network (then cached).
pub async fn cached_json(url: &str, path: &Path, sha1: Option<&str>) -> Result<serde_json::Value, String> {
    if let Ok(b) = std::fs::read(path) {
        if sha1.map_or(true, |h| sha1_hex(&b) == h) {
            if let Ok(v) = serde_json::from_slice(&b) {
                return Ok(v);
            }
        }
    }
    let r = client().get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {} ({url})", r.status()));
    }
    let b = r.bytes().await.map_err(|e| e.to_string())?;
    let v = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    write_atomic(path, &b)?;
    Ok(v)
}
