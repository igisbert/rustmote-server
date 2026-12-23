use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use tokio::io::AsyncWriteExt;
use tokio_stream::StreamExt;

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
    let mut file = match tokio::fs::File::create(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(_) => {
                let _ = tokio::fs::remove_file(&path).await;
                return StatusCode::BAD_REQUEST.into_response();
            }
        };
        if file.write_all(&bytes).await.is_err() {
            let _ = tokio::fs::remove_file(&path).await;
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    if file.flush().await.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let saved = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Json(serde_json::json!({ "saved": saved })).into_response()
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
    fn sanitize_rejects_names_that_could_escape_or_corrupt() {
        assert_eq!(sanitize_filename(".."), None);
        assert_eq!(sanitize_filename(""), None);
        assert_eq!(sanitize_filename("a%3Ab.txt"), None);
    }
}
