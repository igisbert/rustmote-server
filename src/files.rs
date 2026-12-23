use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{ConnectInfo, Path as AxumPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

use crate::state::{App, ok};

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// The client sends the name percent-encoded in X-Filename. Keep only the
// final component and reject anything that could escape the target folder
// or confuse the filesystem (Windows-reserved characters, controls).
fn sanitize_filename(raw: &str) -> Option<String> {
    let decoded = percent_decode(raw.trim());
    // Last path segment only, split by hand: Path::file_name would quietly
    // accept drive-relative names like "a:b.txt" as "b.txt".
    let name = decoded.rsplit(['\\', '/']).next()?.trim().to_string();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        None
    } else {
        Some(name)
    }
}

fn downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|home| home.join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("Downloads"))
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    };
    for n in 1.. {
        let file = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let path = dir.join(&file);
        if !path.exists() {
            return path;
        }
    }
    candidate
}

async fn write_body(path: &Path, body: Body) -> Result<(), StatusCode> {
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(_) => {
                let _ = tokio::fs::remove_file(path).await;
                return Err(StatusCode::BAD_REQUEST);
            }
        };
        if file.write_all(&bytes).await.is_err() {
            let _ = tokio::fs::remove_file(path).await;
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    }
    file.flush()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub(crate) async fn receive_file(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Body,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(raw_name) = headers.get("x-filename").and_then(|v| v.to_str().ok()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(name) = sanitize_filename(raw_name) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let dir = downloads_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let path = unique_path(&dir, &name);
    if let Err(status) = write_body(&path, body).await {
        return status.into_response();
    }
    let saved = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Json(serde_json::json!({ "saved": saved })).into_response()
}

// ── PC -> mobile send sessions (created from the loopback Server page) ──

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);
const SESSION_TTL: Duration = Duration::from_secs(600);

fn new_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{nanos:x}-{}", SESSION_COUNTER.fetch_add(1, Ordering::Relaxed))
}

fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn session_dir(app: &App, id: &str) -> PathBuf {
    let base = app.config_path.parent().unwrap_or_else(|| Path::new("."));
    base.join("tmp").join("transfers").join(id)
}

fn schedule_session_cleanup(app: Arc<App>, id: String) {
    tokio::spawn(async move {
        tokio::time::sleep(SESSION_TTL).await;
        app.sent_files.lock().unwrap().remove(&id);
        let _ = tokio::fs::remove_dir_all(session_dir(&app, &id)).await;
    });
}

pub(crate) async fn send_session_create(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = new_session_id();
    let dir = session_dir(&a, &id);
    if std::fs::create_dir_all(&dir).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    a.sent_files.lock().unwrap().insert(id.clone(), Vec::new());
    schedule_session_cleanup(a, id.clone());
    Json(serde_json::json!({ "id": id })).into_response()
}

pub(crate) async fn send_session_append(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    body: Body,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !valid_session_id(&id) || !a.sent_files.lock().unwrap().contains_key(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(raw_name) = headers.get("x-filename").and_then(|v| v.to_str().ok()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(name) = sanitize_filename(raw_name) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let dir = session_dir(&a, &id);
    let path = unique_path(&dir, &name);
    if let Err(status) = write_body(&path, body).await {
        return status.into_response();
    }
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut sessions = a.sent_files.lock().unwrap();
    let files = sessions.get_mut(&id).unwrap();
    files.push(path);
    let index = files.len() - 1;
    Json(serde_json::json!({ "index": index, "name": name, "size": size })).into_response()
}

pub(crate) async fn send_session_commit(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !valid_session_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let files: Vec<(String, u64)> = {
        let sessions = a.sent_files.lock().unwrap();
        let Some(paths) = sessions.get(&id) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        if paths.is_empty() {
            return StatusCode::BAD_REQUEST.into_response();
        }
        paths
            .iter()
            .map(|p| {
                (
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                )
            })
            .collect()
    };
    let from = std::env::var("COMPUTERNAME")
        .ok()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Tu ordenador".to_string());
    let offer = serde_json::json!({
        "t": "file_offer",
        "id": id,
        "from": from,
        "files": files.iter().enumerate().map(|(index, (name, size))| {
            serde_json::json!({ "index": index, "name": name, "size": size })
        }).collect::<Vec<_>>(),
    })
    .to_string();
    let delivered = a.file_offers.receiver_count();
    if delivered > 0 {
        let _ = a.file_offers.send(offer);
    }
    Json(serde_json::json!({ "delivered": delivered, "count": files.len() })).into_response()
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) async fn send_file_download(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    AxumPath((id, index)): AxumPath<(String, usize)>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !valid_session_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let path = {
        let sessions = a.sent_files.lock().unwrap();
        sessions
            .get(&id)
            .and_then(|files| files.get(index).cloned())
    };
    let Some(path) = path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(2);
    tokio::spawn(async move {
        let mut file = file;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match file.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(Ok(Bytes::copy_from_slice(&buf[..n]))).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename*=UTF-8''{}", percent_encode(&name)),
        )
        .body(Body::from_stream(ReceiverStream::new(rx)))
        .unwrap()
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_only_the_final_component() {
        assert_eq!(sanitize_filename("foto.jpg"), Some("foto.jpg".into()));
        assert_eq!(sanitize_filename("../../evil.txt"), Some("evil.txt".into()));
        assert_eq!(
            sanitize_filename(r"C:\Users\x\foto%20(1).jpg"),
            Some("foto (1).jpg".into())
        );
    }

    #[test]
    fn session_ids_are_hex_and_dash_only() {
        assert!(valid_session_id(&new_session_id()));
        assert!(!valid_session_id("../evil"));
        assert!(!valid_session_id(""));
    }

    #[test]
    fn sanitize_rejects_names_that_could_escape_or_corrupt() {
        assert_eq!(sanitize_filename(".."), None);
        assert_eq!(sanitize_filename(""), None);
        assert_eq!(sanitize_filename("a%3Ab.txt"), None);
    }
}
