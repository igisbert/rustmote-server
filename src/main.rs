use axum::{
    extract::{ws::*, ConnectInfo, Form, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect},
    routing::get,
    Json, Router,
};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
};

const DEFAULT_PORT: u16 = 48173;

#[derive(Deserialize, Serialize, Clone)]
struct Item {
    name: String,
    icon: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cmd: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Config {
    token: String,
    port: u16,
    items: Vec<Item>,
}

struct App {
    items: Vec<Item>,
    // Mutable so the local setup page can change the token without a restart.
    token: Mutex<String>,
    port: Mutex<u16>,
    bound_port: u16,
    config_path: PathBuf,
    enigo: Mutex<Enigo>,
}

#[derive(Deserialize)]
struct SetupForm {
    token: String,
    port: u16,
}

fn token_is_set(token: &str) -> bool {
    !token.is_empty() && !token.starts_with("pon-aqui")
}

fn default_items() -> Vec<Item> {
    vec![
        Item {
            name: "YouTube".into(),
            icon: "▶️".into(),
            url: Some("https://youtube.com".into()),
            cmd: None,
        },
        Item {
            name: "Spotify".into(),
            icon: "🎵".into(),
            url: None,
            cmd: Some("spotify.exe".into()),
        },
        Item {
            name: "Netflix".into(),
            icon: "🎬".into(),
            url: Some("https://netflix.com".into()),
            cmd: None,
        },
    ]
}

// The config file lives next to the .exe when there is one (so a released
// exe keeps its settings beside it); during `cargo run` the project-root
// config.toml is found via the working directory.
fn load_config() -> (Config, PathBuf) {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        candidates.push(exe.join("config.toml"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("config.toml"));
    }
    for path in &candidates {
        if path.exists() {
            let cfg: Config =
                toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            return (cfg, path.clone());
        }
    }
    let path = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("config.toml"));
    (
        Config {
            token: String::new(),
            port: DEFAULT_PORT,
            items: default_items(),
        },
        path,
    )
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
    let (cfg, config_path) = load_config();
    let port = cfg.port;
    let app = Arc::new(App {
        items: cfg.items,
        token: Mutex::new(cfg.token),
        port: Mutex::new(port),
        bound_port: port,
        config_path,
        enigo: Mutex::new(Enigo::new(&Settings::default()).unwrap()),
    });

    // Local setup page: only reachable from this PC (loopback), where the
    // owner picks the token and scans the QR shown on that same page.
    // The terminal never prints the QR: when this runs from the system
    // tray there is no terminal to look at.
    println!("Configuración en este PC: http://127.0.0.1:{port}/setup");

    let router = Router::new()
        .route("/", get(index))
        .route("/setup", get(setup_form).post(setup_save))
        .route("/api/items", get(items))
        .route("/ws", get(ws))
        .with_state(app);

    let l = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.unwrap();
    axum::serve(l, router.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap();
}

fn ok(app: &App, q: &HashMap<String, String>) -> bool {
    let token = app.token.lock().unwrap();
    token_is_set(&token) && q.get("t") == Some(&*token)
}

// QR for the phone as an HTML block, rendered on the setup page itself:
// that page is where the token is chosen, so it is the first place that
// can know a valid mobile URL. Uses the port the server is actually
// listening on; after a port change + restart it regenerates there.
fn qr_section(app: &App) -> String {
    let token = app.token.lock().unwrap().clone();
    if !token_is_set(&token) {
        return String::new();
    }
    let Ok(ip) = local_ip_address::local_ip() else {
        return String::new();
    };
    let url = format!("http://{ip}:{}/?t={token}", app.bound_port);
    let Ok(qr) = qrcode::QrCode::new(&url) else {
        return String::new();
    };
    let art = qr
        .render::<qrcode::render::unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    format!(
        "<section class=\"qr\"><h2>QR para el móvil</h2><pre>{art}</pre>\
         <p>En el móvil, en la misma Wi-Fi, abre:<br><a href=\"{url}\">{url}</a></p></section>"
    )
}

async fn index(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    // First run on this PC: send the owner to choose a token.
    if !token_is_set(&a.token.lock().unwrap()) && addr.ip().is_loopback() {
        return Redirect::to("/setup").into_response();
    }
    Html(include_str!("../web/index.html")).into_response()
}

async fn setup_form(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let is_set = token_is_set(&a.token.lock().unwrap());
    let (state, required) = if is_set {
        ("Token ya configurado: déjalo vacío para no cambiarlo.", "")
    } else {
        ("Sin token todavía: elige uno y el QR aparecerá aquí mismo.", "required")
    };
    let html = include_str!("../web/setup.html")
        .replace("__STATE__", state)
        .replace("__REQUIRED__", required)
        .replace("__QR__", &qr_section(&a))
        .replace("__PORT__", &a.port.lock().unwrap().to_string());
    Html(html).into_response()
}

async fn setup_save(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<SetupForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if form.port < 1024 {
        return (StatusCode::BAD_REQUEST, "El puerto debe estar entre 1024 y 65535.").into_response();
    }
    let entered = form.token.trim();
    let token = if entered.is_empty() {
        let current = a.token.lock().unwrap().clone();
        if token_is_set(&current) {
            current
        } else {
            return (StatusCode::BAD_REQUEST, "Elige un token de al menos 4 caracteres.").into_response();
        }
    } else if entered.len() >= 4
        && entered.len() <= 128
        && entered
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        entered.to_string()
    } else {
        return (
            StatusCode::BAD_REQUEST,
            "Token no válido: de 4 a 128 caracteres, solo letras, números y . _ -",
        )
            .into_response();
    };

    let saved = Config {
        token: token.clone(),
        port: form.port,
        items: a.items.clone(),
    };
    let text = match toml::to_string(&saved) {
        Ok(t) => t,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if std::fs::write(&a.config_path, text).is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "No se pudo guardar config.toml junto al programa.",
        )
            .into_response();
    }
    *a.token.lock().unwrap() = token.clone();
    *a.port.lock().unwrap() = form.port;

    let restart = if form.port != a.bound_port {
        "El puerto cambió: reinicia el programa para usar el puerto nuevo; al volver a abrir esta página verás el QR actualizado."
    } else {
        "Ya puedes usar el token nuevo desde el móvil, sin reiniciar."
    };
    let qr = qr_section(&a);
    Html(format!(
        "<!doctype html><html lang=\"es\"><meta charset=\"utf-8\"><title>Mando — guardado</title>\
         <style>body{{font-family:system-ui;background:#161513;color:#ece7dd;display:grid;place-items:center;min-height:100dvh;margin:0;padding:20px}}\
         .qr{{text-align:center}} .qr pre{{display:inline-block;background:#ece7dd;color:#161513;padding:16px;border-radius:12px;\
         font-family:ui-monospace,Consolas,monospace;font-size:10px;line-height:1;overflow-x:auto}} a{{color:#d9a441}}</style>\
         <body><main><h1>Guardado</h1><p>Token: <code>{token}</code></p><p>Puerto guardado: {}</p><p>{restart}</p>{qr}\
         <p><a href=\"/setup\">Volver a configuración</a></p></main></body></html>",
        form.port
    ))
    .into_response()
}

async fn items(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let v: Vec<_> = a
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
            if let Some(it) = a.items.get(i) {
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
