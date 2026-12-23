use std::{collections::HashMap, sync::Arc};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::constants::*;
use crate::state::{App, ok};
pub(crate) fn primary_monitor() -> Option<xcap::Monitor> {
    let all = xcap::Monitor::all().ok()?;
    all.iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .cloned()
        .or_else(|| all.into_iter().next())
}

// Real primary-monitor size, so the client can offer resolution presets
// relative to it instead of fixed widths that may upscale or duplicate.
pub(crate) async fn screen_info(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match primary_monitor() {
        Some(mon) => {
            let (width, height) = (mon.width().unwrap_or(0), mon.height().unwrap_or(0));
            if width == 0 || height == 0 {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            Json(serde_json::json!({ "width": width, "height": height })).into_response()
        }
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(crate) async fn screen_stream(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // w=0 means native resolution (no scaling); default 1920 (1080p)
    let max_w: u32 = match q.get("w").and_then(|v| v.parse::<u32>().ok()) {
        Some(0) => 0,
        Some(w) => w.clamp(SCREEN_MIN_WIDTH, SCREEN_MAX_WIDTH),
        None => SCREEN_DEFAULT_WIDTH,
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(
        SCREEN_CHANNEL_CAPACITY,
    );
    tokio::task::spawn_blocking(move || {
        let Some(mon) = primary_monitor() else {
            return;
        };
        let mut jpeg_buf: Vec<u8> = Vec::with_capacity(SCREEN_JPEG_BUFFER_CAPACITY);
        loop {
            if tx.is_closed() {
                break;
            }
            if let Ok(cap) = mon.capture_image() {
                let w = cap.width();
                let h = cap.height();
                if let Some(rgba) = image::RgbaImage::from_raw(w, h, cap.into_raw()) {
                    let dyn_img = image::DynamicImage::ImageRgba8(rgba);
                    let scaled = if max_w > 0 && w > max_w {
                        let new_h = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
                        dyn_img.resize_exact(max_w, new_h, image::imageops::FilterType::Nearest)
                    } else {
                        dyn_img
                    };
                    let rgb = scaled.to_rgb8();
                    jpeg_buf.clear();
                    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                        &mut jpeg_buf,
                        SCREEN_JPEG_QUALITY,
                    );
                    if enc.encode_image(&rgb).is_ok() {
                        let header = format!(
                            "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                            jpeg_buf.len()
                        );
                        let mut frame = Vec::with_capacity(header.len() + jpeg_buf.len() + 2);
                        frame.extend_from_slice(header.as_bytes());
                        frame.extend_from_slice(&jpeg_buf);
                        frame.extend_from_slice(b"\r\n");
                        if tx.blocking_send(Ok(Bytes::from(frame))).is_err() {
                            break;
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(SCREEN_FRAME_INTERVAL_MS));
        }
    });

    let stream = tokio_stream::wrappers::ReceiverStream::new(rx);
    Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "multipart/x-mixed-replace; boundary=frame",
        )
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .body(Body::from_stream(stream))
        .unwrap()
}
