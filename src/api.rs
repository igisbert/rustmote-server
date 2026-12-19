use std::{collections::HashMap, net::SocketAddr, sync::Arc};

use axum::{
    Json,
    extract::{ConnectInfo, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect},
};

use crate::config::search_icon_item;
use crate::icons::{icon_svg, resolve_icon_key};
use crate::search::{build_search_url, fetch_youtube_results};
use crate::state::{App, ok, token_is_set};
pub(crate) async fn index(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    // First run on this PC: send the owner to choose a token.
    if !token_is_set(&a.token.lock().unwrap()) && addr.ip().is_loopback() {
        return Redirect::to("/setup").into_response();
    }
    Html(include_str!("../web/index.html")).into_response()
}

pub(crate) async fn items(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let v: Vec<_> = a
        .items
        .lock()
        .unwrap()
        .iter()
        .map(|i| {
            serde_json::json!({
                "name": i.name,
                "icon": resolve_icon_key(i, &a.custom_icons),
                "iconSvg": icon_svg(i, &a.custom_icons),
            })
        })
        .collect();
    Json(v).into_response()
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
