use axum::{
    extract::{ws::*, ConnectInfo, Form, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect},
    routing::{get, post},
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
    // Mutable so the local setup page can add/edit/remove launchers live.
    items: Mutex<Vec<Item>>,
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

#[derive(Deserialize)]
struct ItemForm {
    index: String,
    name: String,
    icon: String,
    kind: String,
    value: String,
}

#[derive(Deserialize)]
struct IndexForm {
    index: usize,
}

// One-click launcher suggestions shown only on the PC setup page.
// (name, icon, kind, value) — mostly URLs, which work on any PC.
const PRESETS: &[(&str, &str, &str, &str)] = &[
    ("YouTube", "▶️", "url", "https://youtube.com"),
    ("Netflix", "🎬", "url", "https://netflix.com"),
    ("Spotify", "🎵", "url", "https://open.spotify.com"),
    ("Twitch", "🟣", "url", "https://twitch.tv"),
    ("Disney+", "✨", "url", "https://www.disneyplus.com"),
    ("Prime Video", "🎞️", "url", "https://www.primevideo.com"),
    ("Max", "🎭", "url", "https://www.max.com"),
    ("ChatGPT", "🤖", "url", "https://chatgpt.com"),
    ("VLC", "🎞️", "cmd", "vlc.exe"),
    ("Steam", "🎮", "url", "steam://open/main"),
];

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn persist_config(app: &App) -> Result<(), String> {
    let cfg = Config {
        token: app.token.lock().unwrap().clone(),
        port: app.port.lock().unwrap().clone(),
        items: app.items.lock().unwrap().clone(),
    };
    let text = toml::to_string(&cfg).map_err(|e| e.to_string())?;
    std::fs::write(&app.config_path, text).map_err(|e| e.to_string())
}

fn validate_item(form: &ItemForm) -> Result<Item, String> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("El nombre no es válido (1-60 caracteres).".into());
    }
    let icon = form.icon.trim();
    let icon = if icon.is_empty() {
        "🔗".to_string()
    } else if icon.chars().count() > 8
        || icon
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | '&' | '"' | '\''))
    {
        return Err("El icono no es válido (un emoji o símbolo corto).".into());
    } else {
        icon.to_string()
    };
    let value = form.value.trim();
    if value.is_empty() || value.chars().count() > 500 || value.chars().any(char::is_control) {
        return Err("La URL o el comando no es válido.".into());
    }
    match form.kind.as_str() {
        "url" => {
            if !(value.starts_with("http://")
                || value.starts_with("https://")
                || value.starts_with("steam://"))
            {
                return Err("La URL debe empezar por https:// (o steam://).".into());
            }
            Ok(Item {
                name: name.into(),
                icon,
                url: Some(value.into()),
                cmd: None,
            })
        }
        "cmd" => Ok(Item {
            name: name.into(),
            icon,
            url: None,
            cmd: Some(value.into()),
        }),
        _ => Err("Tipo no válido.".into()),
    }
}

fn items_html(app: &App) -> String {
    let items = app.items.lock().unwrap().clone();
    if items.is_empty() {
        return "<p class=\"note\">Sin accesos todavía: añade el primero aquí abajo.</p>".into();
    }
    items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (kind, value) = match (&it.url, &it.cmd) {
                (Some(u), _) => ("Web", u.as_str()),
                (_, Some(c)) => ("Programa", c.as_str()),
                _ => ("—", ""),
            };
            format!(
                "<div class=\"item-row\"><div><strong>{} {}</strong><span class=\"meta\">{kind}: {}</span></div>\
                 <div class=\"item-actions\"><a href=\"/setup?edit={i}#acceso-form\">Editar</a>\
                 <form method=\"post\" action=\"/setup/item/delete\" onsubmit=\"return confirm('¿Borrar {}?')\">\
                 <input type=\"hidden\" name=\"index\" value=\"{i}\"><button type=\"submit\" class=\"delete\">Borrar</button></form></div></div>",
                html_escape(&it.icon),
                html_escape(&it.name),
                html_escape(value),
                html_escape(&it.name)
            )
        })
        .collect()
}

fn presets_html(app: &App) -> String {
    let items = app.items.lock().unwrap();
    PRESETS
        .iter()
        .map(|(name, icon, kind, value)| {
            let exists = items.iter().any(|it| {
                &it.name == name
                    && match kind {
                        &"url" => it.url.as_deref() == Some(*value),
                        _ => it.cmd.as_deref() == Some(*value),
                    }
            });
            if exists {
                format!("<button type=\"button\" disabled>{icon} {name} ✓</button>")
            } else {
                format!(
                    "<form method=\"post\" action=\"/setup/item/quick\">\
                     <input type=\"hidden\" name=\"index\" value=\"\">\
                     <input type=\"hidden\" name=\"name\" value=\"{}\">\
                     <input type=\"hidden\" name=\"icon\" value=\"{}\">\
                     <input type=\"hidden\" name=\"kind\" value=\"{kind}\">\
                     <input type=\"hidden\" name=\"value\" value=\"{}\">\
                     <button type=\"submit\">+ {icon} {name}</button></form>",
                    html_escape(name),
                    html_escape(icon),
                    html_escape(value)
                )
            }
        })
        .collect()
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
        items: Mutex::new(cfg.items),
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
        .route("/setup/item", post(item_save))
        .route("/setup/item/delete", post(item_delete))
        .route("/setup/item/quick", post(item_quick))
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
    Query(q): Query<HashMap<String, String>>,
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
    let editing = q
        .get("edit")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| a.items.lock().unwrap().get(i).cloned().map(|it| (i, it)));
    let (edit_index, item_name, item_icon, item_value, url_checked, cmd_checked, form_title, form_submit, cancel_edit) =
        match &editing {
            Some((i, it)) => (
                i.to_string(),
                html_escape(&it.name),
                html_escape(&it.icon),
                html_escape(it.url.as_deref().or(it.cmd.as_deref()).unwrap_or("")),
                if it.url.is_some() { "checked" } else { "" },
                if it.cmd.is_some() { "checked" } else { "" },
                "Editar acceso".to_string(),
                "Guardar cambios".to_string(),
                "<a class=\"cancel\" href=\"/setup#accesos\">Cancelar edición</a>".to_string(),
            ),
            None => (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "checked",
                "",
                "Añadir acceso".to_string(),
                "Añadir acceso".to_string(),
                String::new(),
            ),
        };
    // User-controlled values go in last so they can't collide with placeholders.
    let html = include_str!("../web/setup.html")
        .replace("__STATE__", state)
        .replace("__REQUIRED__", required)
        .replace("__QR__", &qr_section(&a))
        .replace("__PORT__", &a.port.lock().unwrap().to_string())
        .replace("__FORM_TITLE__", &form_title)
        .replace("__FORM_SUBMIT__", &form_submit)
        .replace("__CANCEL_EDIT__", &cancel_edit)
        .replace("__URL_CHECKED__", url_checked)
        .replace("__CMD_CHECKED__", cmd_checked)
        .replace("__EDIT_INDEX__", &edit_index)
        .replace("__ITEM_NAME__", &item_name)
        .replace("__ITEM_ICON__", &item_icon)
        .replace("__ITEM_VALUE__", &item_value)
        .replace("__ITEMS__", &items_html(&a))
        .replace("__PRESETS__", &presets_html(&a));
    Html(html).into_response()
}

fn bad_request(msg: &str) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        Html(format!(
            "{msg} <p><a href=\"/setup#accesos\">Volver a configuración</a></p>"
        )),
    )
        .into_response()
}

fn persist_or_500(a: &App, backup: Vec<Item>) -> axum::response::Response {
    match persist_config(a) {
        Ok(()) => Redirect::to("/setup#accesos").into_response(),
        Err(_) => {
            *a.items.lock().unwrap() = backup;
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar config.toml junto al programa.",
            )
                .into_response()
        }
    }
}

async fn item_save(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<ItemForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let item = match validate_item(&form) {
        Ok(it) => it,
        Err(e) => return bad_request(&e),
    };
    let mut items = a.items.lock().unwrap();
    let backup = items.clone();
    let raw_index = form.index.trim();
    if raw_index.is_empty() {
        items.push(item);
    } else {
        match raw_index.parse::<usize>() {
            Ok(i) if i < items.len() => items[i] = item,
            _ => return bad_request("Ese acceso ya no existe."),
        }
    }
    drop(items);
    persist_or_500(&a, backup)
}

async fn item_delete(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<IndexForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut items = a.items.lock().unwrap();
    if form.index >= items.len() {
        return bad_request("Ese acceso ya no existe.");
    }
    let backup = items.clone();
    items.remove(form.index);
    drop(items);
    persist_or_500(&a, backup)
}

async fn item_quick(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<ItemForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let item = match validate_item(&form) {
        Ok(it) => it,
        Err(e) => return bad_request(&e),
    };
    let mut items = a.items.lock().unwrap();
    let exists = items
        .iter()
        .any(|it| it.name == item.name && it.url == item.url && it.cmd == item.cmd);
    if exists {
        return Redirect::to("/setup#accesos").into_response();
    }
    let backup = items.clone();
    items.push(item);
    drop(items);
    persist_or_500(&a, backup)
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
        items: a.items.lock().unwrap().clone(),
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
         <style>body{{font-family:system-ui;background:#000000;color:#f0f0f0;display:grid;place-items:center;min-height:100dvh;margin:0;padding:20px}}\
         .qr{{text-align:center}} .qr pre{{display:inline-block;background:#f0f0f0;color:#000000;padding:18px;border-radius:16px;\
         font-family:ui-monospace,Consolas,monospace;font-size:10px;line-height:1;overflow-x:auto}} a{{color:#9281f7;text-underline-offset:3px}}</style>\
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
        .lock()
        .unwrap()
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
            let found = a.items.lock().unwrap().get(i).cloned();
            if let Some(it) = &found {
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
