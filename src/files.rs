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
use windows::{
    Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
    },
    core::PCWSTR,
};

use crate::state::{App, ok};

fn percent_decode(s: &str) -> String {
    fn hex_val(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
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

async fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !tokio::fs::try_exists(&candidate).await.unwrap_or(false) {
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
        if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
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
    if tokio::fs::create_dir_all(&dir).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let path = unique_path(&dir, &name).await;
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

fn transfers_root(app: &App) -> PathBuf {
    let base = app.config_path.parent().unwrap_or_else(|| Path::new("."));
    base.join("tmp").join("transfers")
}

fn session_dir(app: &App, id: &str) -> PathBuf {
    transfers_root(app).join(id)
}

// No in-memory session survives a restart, so any transfer files left on
// disk are stale by definition: wipe the whole area at startup.
pub(crate) async fn cleanup_stale_transfers(app: &Arc<App>) {
    let dir = transfers_root(app);
    let _ = tokio::task::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
    })
    .await;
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
    if tokio::fs::create_dir_all(&dir).await.is_err() {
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
    let path = unique_path(&dir, &name).await;
    if let Err(status) = write_body(&path, body).await {
        return status.into_response();
    }
    let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
    let mut sessions = a.sent_files.lock().unwrap();
    // The session may have expired (10 min TTL) while a large upload was
    // still streaming in: fail cleanly instead of panicking on unwrap.
    let Some(files) = sessions.get_mut(&id) else {
        // No await here while the guard exists (keeps the handler future
        // Send); the orphan file is reclaimed by the TTL/startup cleanup.
        return StatusCode::NOT_FOUND.into_response();
    };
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
    let paths: Vec<PathBuf> = {
        let sessions = a.sent_files.lock().unwrap();
        let Some(paths) = sessions.get(&id) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        if paths.is_empty() {
            return StatusCode::BAD_REQUEST.into_response();
        }
        paths.clone()
    };
    let mut files: Vec<(String, u64)> = Vec::with_capacity(paths.len());
    for p in &paths {
        files.push((
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            tokio::fs::metadata(p).await.map(|m| m.len()).unwrap_or(0),
        ));
    }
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
    let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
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

// ── Explorer "Send to" mode: rustmote.exe --send <file> ──
// Runs as a thin client against the already-running tray server (starting
// it first if needed), uploads the single file as a one-file session and
// commits it. One invocation = one file; packs go through the Server page.

pub(crate) fn notify(text: &str, error: bool) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let style: MESSAGEBOX_STYLE = if error {
        MB_OK | MB_ICONERROR
    } else {
        MB_OK | MB_ICONINFORMATION
    };
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            windows::core::w!("Rustmote"),
            style,
        );
    }
}

fn decode_chunked(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let Some(line_end) = bytes[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = String::from_utf8_lossy(&bytes[pos..pos + line_end]).trim().to_string();
        let Ok(size) = usize::from_str_radix(&line, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let start = pos + line_end + 2;
        let end = (start + size).min(bytes.len());
        out.extend_from_slice(&bytes[start..end]);
        pos = end + 2;
    }
    out
}

async fn http_post(
    port: u16,
    path: &str,
    filename: Option<&str>,
    file: Option<&Path>,
) -> Result<(u16, String), String> {
    use tokio::net::TcpStream;
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|e| e.to_string())?;
    let size = match file {
        Some(p) => std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
        None => 0,
    };
    let mut head = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {size}\r\nConnection: close\r\n"
    );
    if let Some(name) = filename {
        head.push_str(&format!("X-Filename: {}\r\n", percent_encode(name)));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(p) = file {
        let mut src = tokio::fs::File::open(p)
            .await
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = src.read(&mut buf).await.map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            stream
                .write_all(&buf[..n])
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .await
        .map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "respuesta inválida".to_string())?;
    let head_text = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u16 = head_text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_bytes = &raw[split + 4..];
    let body = if head_text.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        String::from_utf8_lossy(&decode_chunked(body_bytes)).into_owned()
    } else {
        String::from_utf8_lossy(body_bytes).into_owned()
    };
    Ok((status, body))
}

// Explorer's SendTo does not always substitute "%1" in the shortcut
// arguments: it can pass the literal token and append the real path
// after it (observed: --send "%1" C:\...\foto.jpg). Pick the argument
// that actually is a file; fall back to the last one for the error path.
pub(crate) fn pick_send_path(args: &[String]) -> Option<&str> {
    args.iter()
        .find(|p| Path::new(p).is_file())
        .or_else(|| args.last())
        .map(|s| s.as_str())
}

pub(crate) async fn send_one_from_explorer(raw_path: &str) {
    let path = Path::new(raw_path);
    if !path.is_file() {
        notify(&format!("Ese archivo ya no existe:\n{raw_path}"), true);
        return;
    }
    let Some(name) = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
    else {
        notify("No se pudo leer el nombre del archivo.", true);
        return;
    };
    let (cfg, _) = crate::config::load_config();
    let port = cfg.port;

    // Create the session, starting the tray server first if it is not up.
    let mut session_id: Option<String> = None;
    let mut spawned = false;
    for _ in 0..40 {
        match http_post(port, "/api/files/send/sessions", None, None).await {
            Ok((status, body)) if (200..300).contains(&status) => {
                session_id = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("id")?.as_str().map(|s| s.to_string()));
                break;
            }
            Ok(_) => break, // server up but not ours/an old build: do not spawn over it
            Err(_) => {
                if !spawned {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    spawned = true;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
    let Some(id) = session_id else {
        notify("No se pudo arrancar Rustmote para enviar el archivo.", true);
        return;
    };

    let append_path = format!("/api/files/send/sessions/{id}/files");
    match http_post(port, &append_path, Some(&name), Some(path)).await {
        Ok((status, _)) if (200..300).contains(&status) => {}
        _ => {
            notify("No se pudo subir el archivo a Rustmote.", true);
            return;
        }
    }

    let commit_path = format!("/api/files/send/sessions/{id}/commit");
    match http_post(port, &commit_path, None, None).await {
        Ok((status, body)) if (200..300).contains(&status) => {
            let delivered = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("delivered")?.as_u64())
                .unwrap_or(0);
            if delivered == 0 {
                notify(
                    "Archivo preparado, pero el móvil no está conectado.\nAbre la app en el móvil y vuelve a enviarlo.",
                    false,
                );
            }
        }
        _ => notify("No se pudo entregar el archivo al móvil.", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_multibyte_and_bad_escapes() {
        assert_eq!(percent_decode("Jos%C3%A9"), "José");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("á"), "á");
    }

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
    fn pick_send_path_ignores_literal_percent_1_token() {
        let file = std::env::temp_dir().join("rustmote-pick-send-test.txt");
        std::fs::write(&file, b"x").unwrap();
        let real = file.to_string_lossy().into_owned();
        let args = vec!["%1".to_string(), real.clone()];
        let picked = pick_send_path(&args);
        let _ = std::fs::remove_file(&file);
        assert_eq!(picked, Some(real.as_str()));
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
