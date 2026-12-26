use std::{
    collections::HashMap,
    net::SocketAddr,
    os::windows::process::CommandExt,
    process::Command,
    sync::Arc,
    time::{Duration, SystemTime},
};

// The release exe has no console; without this flag Windows flashes a
// temporary console window for every console child process we spawn.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use axum::{
    Json,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect},
};

use serde::Deserialize;

use crate::audio;
use crate::bluetooth;
use crate::config::search_icon_item;
use crate::icons::{icon_svg, resolve_icon_key};
use crate::search::{build_search_url, fetch_youtube_results};
use crate::state::{App, ok, token_is_set};
pub(crate) async fn manifest(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    // Only echo the token into start_url when it is the configured one;
    // an invalid/absent token gets a plain "/" start (the app's own
    // re-pairing screen handles the rest).
    let start_url = if ok(&a, &q) {
        format!("/?t={}", q.get("t").unwrap())
    } else {
        "/".to_string()
    };
    let body = serde_json::json!({
        "name": "Rustmote",
        "short_name": "Rustmote",
        "start_url": start_url,
        "scope": "/",
        "display": "standalone",
        "background_color": "#000000",
        "theme_color": "#000000",
        "icons": [
            { "src": "/assets/icons/icon-192.png", "sizes": "192x192", "type": "image/png" },
            { "src": "/assets/icons/icon-512.png", "sizes": "512x512", "type": "image/png" },
            { "src": "/assets/icons/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" },
        ],
    })
    .to_string();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        "application/manifest+json; charset=utf-8".parse().unwrap(),
    );
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    (headers, axum::body::Body::from(body)).into_response()
}

pub(crate) async fn index(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    // First run on this PC: send the owner to choose a token.
    if !token_is_set(&a.token.lock().unwrap()) && addr.ip().is_loopback() {
        return Redirect::to("/setup").into_response();
    }
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    // NOTE: no upgrade-insecure-requests CSP here — over plain HTTP it would
    // upgrade every subresource to HTTPS on this same (plain) port and
    // break all assets. build_router adds it only on the TLS listener.
    let manifest_href = if ok(&a, &q) {
        format!("/manifest.webmanifest?t={}", q.get("t").unwrap())
    } else {
        "/manifest.webmanifest".to_string()
    };
    let html = include_str!("../web/index.html")
        .replace("__MANIFEST_HREF__", &crate::icons::html_escape(&manifest_href));
    (headers, Html(html)).into_response()
}

pub(crate) async fn items(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // Clone first, then do the (potentially slow) exe-icon extraction off
    // the lock and off the async runtime's blocking path.
    let items = a.items.lock().unwrap().clone();
    let custom_icons = a.custom_icons.clone();
    let v = tokio::task::spawn_blocking(move || {
        items
            .iter()
            .map(|i| {
                let icon_key = resolve_icon_key(i, &custom_icons);
                // El PNG del ejecutable solo entra si no hay icono de marca/manual:
                // lo de la carpeta icons/ siempre manda sobre lo extraído.
                let exe_icon = matches!(icon_key.as_str(), "generic-web" | "generic-app")
                    && i.cmd
                        .as_deref()
                        .is_some_and(|c| crate::programs::exe_icon_png(c).is_some());
                serde_json::json!({
                    "name": i.name,
                    "icon": icon_key,
                    "iconSvg": icon_svg(i, &custom_icons),
                    "exeIcon": exe_icon,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    Json(v).into_response()
}

// Icono PNG extraído del ejecutable de un atajo con comando.
// Sin icono disponible (o atajo web) responde 404 y el móvil usa el SVG.
pub(crate) async fn item_icon(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let idx = match q.get("i").and_then(|v| v.parse::<usize>().ok()) {
        Some(i) => i,
        None => return StatusCode::BAD_REQUEST.into_response(),
    };
    let cmd = a
        .items
        .lock()
        .unwrap()
        .get(idx)
        .and_then(|it| it.cmd.clone());
    let Some(cmd) = cmd else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::task::spawn_blocking(move || crate::programs::exe_icon_png(&cmd)).await {
        Ok(Some(bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, "image/png"),
                (axum::http::header::CACHE_CONTROL, "no-store"),
            ],
            bytes.to_vec(),
        )
            .into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn searches_list(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let v: Vec<_> = a
        .searches
        .lock()
        .unwrap()
        .iter()
        .map(|s| {
            let item = search_icon_item(s);
            serde_json::json!({
                "name": s.name,
                "icon": resolve_icon_key(&item, &a.custom_icons),
                "iconSvg": icon_svg(&item, &a.custom_icons),
                "resultsInMobile": s.results_in_mobile,
                "direct": s.url_template.contains("{slug}") && !s.url_template.contains("{q}"),
            })
        })
        .collect();
    Json(v).into_response()
}

pub(crate) async fn search_exec(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let idx = match q.get("i").and_then(|v| v.parse::<usize>().ok()) {
        Some(i) => i,
        None => return StatusCode::BAD_REQUEST.into_response(),
    };
    let query = q.get("q").map(|s| s.trim()).unwrap_or("");
    if query.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let target = a.searches.lock().unwrap().get(idx).cloned();
    let Some(target) = target else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if target.results_in_mobile {
        match fetch_youtube_results(&a.http, query).await {
            Ok(results) => {
                Json(serde_json::json!({ "mode": "results", "results": results })).into_response()
            }
            Err(err) => {
                let fallback_url = build_search_url(&target.url_template, query);
                Json(serde_json::json!({ "mode": "error", "error": err, "fallbackUrl": fallback_url })).into_response()
            }
        }
    } else {
        let url = build_search_url(&target.url_template, query);
        let _ = open::that(&url);
        Json(serde_json::json!({ "mode": "opened", "url": url })).into_response()
    }
}

// ── Audio: dispositivos de salida y volumen (COM en spawn_blocking) ──

#[derive(Deserialize)]
pub(crate) struct AudioSetForm {
    pub(crate) id: String,
}

#[derive(Deserialize)]
pub(crate) struct VolumeForm {
    pub(crate) level: f32,
}

// ── Bluetooth del PC ──

#[derive(Deserialize)]
pub(crate) struct BluetoothForm {
    pub(crate) on: bool,
}

pub(crate) async fn bluetooth_state(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match tokio::task::spawn_blocking(bluetooth::get_state).await {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn bluetooth_set(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    Json(form): Json<BluetoothForm>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match tokio::task::spawn_blocking(move || bluetooth::set(form.on)).await {
        Ok(Ok(())) => StatusCode::OK.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn audio_state(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match tokio::task::spawn_blocking(audio::get_state).await {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn audio_set_default(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    Json(form): Json<AudioSetForm>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match tokio::task::spawn_blocking(move || audio::set_default(&form.id)).await {
        Ok(Ok(())) => StatusCode::OK.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn audio_set_volume(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    Json(form): Json<VolumeForm>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match tokio::task::spawn_blocking(move || audio::set_volume(form.level)).await {
        Ok(Ok(())) => StatusCode::OK.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

// ── Apagado programado: shutdown /s /t N nativo de Windows (cancelable con /a) ──

fn epoch_secs(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Deserialize)]
pub(crate) struct ScheduleForm {
    pub(crate) minutes: u64,
}

pub(crate) async fn power_schedule_get(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let now = SystemTime::now();
    let mut stored = a.shutdown_at.lock().unwrap();
    if let Some(at) = *stored {
        if at <= now {
            *stored = None;
        }
    }
    Json(serde_json::json!({
        "shutdown_at": stored.map(epoch_secs),
        "server_now": epoch_secs(now),
    }))
    .into_response()
}

pub(crate) async fn power_schedule_set(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    Json(form): Json<ScheduleForm>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !(1..=1440).contains(&form.minutes) {
        return (StatusCode::BAD_REQUEST, "Minutos fuera de rango (1-1440).").into_response();
    }
    let seconds = form.minutes * 60;
    let seconds_str = seconds.to_string();
    let result = tokio::task::spawn_blocking(move || {
        Command::new("shutdown")
            .args(["/s", "/t", &seconds_str])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    })
    .await;
    match result {
        Ok(Ok(out)) if out.status.success() => {
            let now = SystemTime::now();
            let at = now + Duration::from_secs(seconds);
            *a.shutdown_at.lock().unwrap() = Some(at);
            Json(serde_json::json!({
                "shutdown_at": epoch_secs(at),
                "server_now": epoch_secs(now),
            }))
            .into_response()
        }
        Ok(Ok(out)) => {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let text = if detail.is_empty() {
                format!("shutdown.exe devolvió el código {}", out.status)
            } else {
                detail
            };
            (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
        }
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) async fn power_schedule_cancel(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let result = tokio::task::spawn_blocking(move || {
        Command::new("shutdown")
            .args(["/a"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    })
    .await;
    match result {
        Ok(Ok(out)) if out.status.success() => {
            *a.shutdown_at.lock().unwrap() = None;
            StatusCode::OK.into_response()
        }
        Ok(Ok(out)) => {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let text = if detail.is_empty() {
                format!("shutdown.exe devolvió el código {}", out.status)
            } else {
                detail
            };
            (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
        }
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}
