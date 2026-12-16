use axum::{
    extract::{ws::*, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use serde::Deserialize;
use std::{
    collections::HashMap,
    process::Command,
    sync::{Arc, Mutex},
};

#[derive(Deserialize, Clone)]
struct Item {
    name: String,
    icon: String,
    url: Option<String>,
    cmd: Option<String>,
}

#[derive(Deserialize)]
struct Config {
    token: String,
    port: u16,
    items: Vec<Item>,
}

struct App {
    cfg: Config,
    enigo: Mutex<Enigo>,
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Msg {
    Move { dx: i32, dy: i32 },
    Click { b: String },
    Scroll { dy: i32 },
    Text { s: String },
    Key { k: String },
    Launch { i: usize },
    Power { a: String },
}

#[tokio::main]
async fn main() {
    let cfg: Config =
        toml::from_str(&std::fs::read_to_string("config.toml").unwrap()).unwrap();
    let port = cfg.port;
    let app = Arc::new(App {
        cfg,
        enigo: Mutex::new(Enigo::new(&Settings::default()).unwrap()),
    });

    // QR + URL en consola para abrirla rápido desde el móvil
    let url = format!(
        "http://{}:{}/?t={}",
        local_ip_address::local_ip().unwrap(),
        port,
        app.cfg.token
    );
    qrcode::QrCode::new(&url)
        .unwrap()
        .render::<qrcode::render::unicode::Dense1x2>()
        .build()
        .lines()
        .for_each(|l| println!("{l}"));
    println!("{url}");

    let router = Router::new()
        .route("/", get(|| async { Html(include_str!("../web/index.html")) }))
        .route("/api/items", get(items))
        .route("/ws", get(ws))
        .with_state(app);

    let l = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.unwrap();
    axum::serve(l, router).await.unwrap();
}

fn ok(app: &App, q: &HashMap<String, String>) -> bool {
    q.get("t") == Some(&app.cfg.token)
}

async fn items(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let v: Vec<_> = a
        .cfg
        .items
        .iter()
        .map(|i| serde_json::json!({ "name": i.name, "icon": i.icon }))
        .collect();
    Json(v).into_response()
}

async fn ws(
    w: WebSocketUpgrade,
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    w.on_upgrade(move |mut s| async move {
        while let Some(Ok(Message::Text(t))) = s.recv().await {
            if let Ok(m) = serde_json::from_str::<Msg>(&t) {
                handle(m, &a);
            }
        }
    })
}

fn handle(m: Msg, a: &App) {
    let mut e = a.enigo.lock().unwrap();
    match m {
        Msg::Move { dx, dy } => {
            let _ = e.move_mouse(dx, dy, Coordinate::Rel);
        }
        Msg::Click { b } => {
            let btn = if b == "right" { Button::Right } else { Button::Left };
            let _ = e.button(btn, Direction::Click);
        }
        Msg::Scroll { dy } => {
            let _ = e.scroll(dy, Axis::Vertical);
        }
        Msg::Text { s } => {
            let _ = e.text(&s);
        }
        Msg::Key { k } => {
            let key = match k.as_str() {
                "playpause" => Key::MediaPlayPause,
                "next" => Key::MediaNextTrack,
                "prev" => Key::MediaPrevTrack,
                "volup" => Key::VolumeUp,
                "voldown" => Key::VolumeDown,
                "mute" => Key::VolumeMute,
                "enter" => Key::Return,
                "backspace" => Key::Backspace,
                "space" => Key::Space,
                "esc" => Key::Escape,
                "left" => Key::LeftArrow,
                "right" => Key::RightArrow,
                "f" => Key::Unicode('f'),
                _ => return,
            };
            let _ = e.key(key, Direction::Click);
        }
        Msg::Launch { i } => {
            if let Some(it) = a.cfg.items.get(i) {
                if let Some(u) = &it.url {
                    let _ = open::that(u);
                } else if let Some(c) = &it.cmd {
                    let _ = Command::new("cmd").args(["/C", "start", "", c]).spawn();
                }
            }
        }
        Msg::Power { a: act } => {
            let _ = match act.as_str() {
                "shutdown" => Command::new("shutdown").args(["/s", "/t", "0"]).spawn(),
                "sleep" => Command::new("rundll32")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .spawn(),
                _ => return,
            };
        }
    }
}
