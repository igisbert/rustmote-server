use axum::{http::header, response::IntoResponse};

fn asset_bytes(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, content_type)],
        axum::body::Bytes::from_static(body),
    )
}

pub(crate) async fn icon_192() -> impl IntoResponse {
    asset_bytes("image/png", include_bytes!("../web/assets/icons/icon-192.png"))
}

pub(crate) async fn icon_512() -> impl IntoResponse {
    asset_bytes("image/png", include_bytes!("../web/assets/icons/icon-512.png"))
}

pub(crate) async fn icon_maskable_512() -> impl IntoResponse {
    asset_bytes(
        "image/png",
        include_bytes!("../web/assets/icons/icon-maskable-512.png"),
    )
}

pub(crate) async fn apple_touch_icon() -> impl IntoResponse {
    asset_bytes(
        "image/png",
        include_bytes!("../web/assets/icons/apple-touch-icon.png"),
    )
}

pub(crate) async fn service_worker() -> impl IntoResponse {
    let body = include_str!("../web/sw.js")
        .replace("__CACHE_VERSION__", env!("CARGO_PKG_VERSION"));
    (
        [
            (axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
}

fn asset(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
}

pub(crate) async fn tokens_css() -> impl IntoResponse {
    asset(
        "text/css; charset=utf-8",
        include_str!("../web/assets/tokens.css"),
    )
}

pub(crate) async fn base_css() -> impl IntoResponse {
    asset(
        "text/css; charset=utf-8",
        include_str!("../web/assets/base.css"),
    )
}

pub(crate) async fn index_css() -> impl IntoResponse {
    asset(
        "text/css; charset=utf-8",
        include_str!("../web/assets/index.css"),
    )
}

pub(crate) async fn setup_css() -> impl IntoResponse {
    asset(
        "text/css; charset=utf-8",
        include_str!("../web/assets/setup.css"),
    )
}

pub(crate) async fn rustmote_svg() -> impl IntoResponse {
    asset(
        "image/svg+xml; charset=utf-8",
        include_str!("../installer/rustmote.svg"),
    )
}

pub(crate) async fn setup_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/setup.js"),
    )
}

pub(crate) async fn connection_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/connection.js"),
    )
}

pub(crate) async fn screen_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/screen.js"),
    )
}

pub(crate) async fn touchpad_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/touchpad.js"),
    )
}

pub(crate) async fn apps_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/apps.js"),
    )
}

pub(crate) async fn control_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/control.js"),
    )
}

pub(crate) async fn index_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/index.js"),
    )
}

pub(crate) async fn media_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/media.js"),
    )
}

pub(crate) async fn settings_js() -> impl IntoResponse {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../web/assets/js/settings.js"),
    )
}
