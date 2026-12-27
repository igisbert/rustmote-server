use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    process::Command,
    sync::Arc,
};

// The release exe has no console; without this flag Windows flashes a
// temporary console window for every console child process we spawn.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use axum::{
    extract::{
        Query, State,
        ws::{Message, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use enigo::{Axis, Button, Coordinate, Direction, Key, Keyboard, Mouse};
use serde::Deserialize;

use crate::screen::primary_monitor;
use crate::search::build_search_url;
use crate::state::{App, ok};
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(crate) enum Msg {
    Move {
        dx: i32,
        dy: i32,
    },
    Click {
        b: String,
    },
    Drag {
        down: bool,
    },
    Ping,
    Scroll {
        dy: i32,
        #[serde(default)]
        ctrl: bool,
    },
    Text {
        s: String,
    },
    Key {
        k: String,
    },
    Launch {
        i: usize,
    },
    #[serde(rename = "search_open")]
    SearchOpen {
        i: usize,
        q: String,
    },
    #[serde(rename = "open_url")]
    OpenUrl {
        url: String,
    },
    #[serde(rename = "tap_screen")]
    TapScreen {
        rx: f64,
        ry: f64,
        #[serde(default)]
        right: bool,
    },
    Power {
        a: String,
    },
}

// Browser WebSockets always carry Origin; a native client (Android
// OkHttp) sends none and is allowed. When present, the Origin authority
// must match the Host header exactly.
fn ws_origin_ok(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "http" | "https" | "ws" | "wss")
        || authority.contains('/')
        || authority.contains('@')
    {
        return false;
    }
    authority.eq_ignore_ascii_case(host)
}

pub(crate) async fn ws(
    w: WebSocketUpgrade,
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !ws_origin_ok(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    w.on_upgrade(move |mut s| async move {
        let mut rx = a.events.subscribe();
        let mut offers = a.file_offers.subscribe();
        loop {
            tokio::select! {
                incoming = s.recv() => {
                    match incoming {
                        Some(Ok(Message::Text(t))) => {
                            match serde_json::from_str::<Msg>(&t) {
                                Ok(Msg::Ping) => {
                                    if s.send(Message::Text("{\"t\":\"pong\"}".into()))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                                Ok(m) => handle(m, &a),
                                Err(_) => {}
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    }
                }
                ev = rx.recv() => {
                    let msg = match ev {
                        Ok("sync") => Some("{\"t\":\"sync\"}"),
                        Ok("bt_on") => Some("{\"t\":\"bluetooth\",\"on\":true}"),
                        Ok("bt_off") => Some("{\"t\":\"bluetooth\",\"on\":false}"),
                        Ok("volume") => Some("{\"t\":\"volume\"}"),
                        _ => None,
                    };
                    if let Some(m) = msg {
                        if s.send(Message::Text(m.into())).await.is_err() {
                            break;
                        }
                    }
                }
                offer = offers.recv() => {
                    if let Ok(msg) = offer {
                        if s.send(Message::Text(msg)).await.is_err() {
                            break;
                        }
                    }
                }
            }
        }
        // Never leave the left button stuck down if the phone disconnects
        // mid-drag.
        {
            let mut e = a.enigo.lock().unwrap();
            let mut drag = a.drag_held.lock().unwrap();
            if *drag {
                let _ = e.button(Button::Left, Direction::Release);
                *drag = false;
            }
        }
    })
}

fn handle(m: Msg, a: &App) {
    // The enigo lock is taken only inside the arms that actually inject
    // input, and dropped before any I/O-adjacent work (process launches,
    // monitor enumeration) so a slow launch never freezes the mouse.
    match m {
        Msg::Move { dx, dy } => {
            let mut e = a.enigo.lock().unwrap();
            let _ = e.move_mouse(dx, dy, Coordinate::Rel);
        }
        Msg::Click { b } => {
            let btn = match b.as_str() {
                "right" => Button::Right,
                "middle" => Button::Middle,
                _ => Button::Left,
            };
            let mut e = a.enigo.lock().unwrap();
            let _ = e.button(btn, Direction::Click);
        }
        Msg::Ping => {} // respondido en el bucle ws (pong)
        Msg::Drag { down } => {
            let dir = if down {
                Direction::Press
            } else {
                Direction::Release
            };
            {
                let mut e = a.enigo.lock().unwrap();
                let _ = e.button(Button::Left, dir);
            }
            *a.drag_held.lock().unwrap() = down;
        }
        Msg::Scroll { dy, ctrl } => {
            let mut e = a.enigo.lock().unwrap();
            if ctrl {
                let _ = e.key(Key::Control, Direction::Press);
                let _ = e.scroll(dy, Axis::Vertical);
                let _ = e.key(Key::Control, Direction::Release);
            } else {
                let _ = e.scroll(dy, Axis::Vertical);
            }
        }
        Msg::Text { s } => {
            let mut e = a.enigo.lock().unwrap();
            let _ = e.text(&s);
        }
        Msg::Key { k } => {
            let mut e = a.enigo.lock().unwrap();
            // Two-key combos: hold the modifier, tap the key, release.
            // Win+Tab abre la Vista de tareas y se queda abierta sola:
            // sin modificadores retenidos no hay estado que desincronizar.
            // (back/fwd are the browser history shortcuts Alt+Left/Right.)
            // Zoom in vía VK_OEM_PLUS directo: Unicode('=') caía en la tecla
            // "0=" del layout ES (enigo descarta el estado Shift de VkKeyScan),
            // y Ctrl+Shift+0 no es ningún comando de zoom en el navegador.
            if k == "zoomin" {
                let _ = e.key(Key::Control, Direction::Press);
                let _ = e.key(Key::OEMPlus, Direction::Click);
                let _ = e.key(Key::Control, Direction::Release);
                return;
            }
            let combo = match k.as_str() {
                "back" => Some((Key::Alt, Key::LeftArrow)),
                "fwd" => Some((Key::Alt, Key::RightArrow)),
                "altf4" => Some((Key::Alt, Key::F4)),
                "ctrlw" => Some((Key::Control, Key::Unicode('w'))),
                "ctrlt" => Some((Key::Control, Key::Unicode('t'))),
                "wintab" => Some((Key::Meta, Key::Tab)),
                "ctrlpgdn" => Some((Key::Control, Key::PageDown)),
                "ctrlx" => Some((Key::Control, Key::Unicode('x'))),
                "ctrlc" => Some((Key::Control, Key::Unicode('c'))),
                "ctrlv" => Some((Key::Control, Key::Unicode('v'))),
                "zoomout" => Some((Key::Control, Key::Unicode('-'))),
                "zoomreset" => Some((Key::Control, Key::Unicode('0'))),
                "winl" => Some((Key::Meta, Key::Unicode('l'))),
                "wind" => Some((Key::Meta, Key::Unicode('d'))),
                "nextvid" => Some((Key::Shift, Key::Unicode('n'))),
                // Shift+punto físico, no el carácter '>' (enigo lo resolvía mal)
                "speed" => Some((Key::Shift, Key::Unicode('.'))),
                "speeddown" => Some((Key::Shift, Key::Unicode(','))),
                _ => None,
            };
            if let Some((modifier, key)) = combo {
                let _ = e.key(modifier, Direction::Press);
                let _ = e.key(key, Direction::Click);
                let _ = e.key(modifier, Direction::Release);
                return;
            }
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
                "up" => Key::UpArrow,
                "down" => Key::DownArrow,
                "tab" => Key::Tab,
                "f5" => Key::F5,
                "f11" => Key::F11,
                "f" => Key::Unicode('f'),
                "m" => Key::Unicode('m'),
                "j" => Key::Unicode('j'),
                "l" => Key::Unicode('l'),
                "t" => Key::Unicode('t'),
                "i" => Key::Unicode('i'),
                "c" => Key::Unicode('c'),
                "delete" => Key::Delete,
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
                    // Strip any surrounding quotes left over from older
                    // configs, then: real paths (with \ or /) go through
                    // ShellExecute, which handles spaces; bare command
                    // names (spotify.exe) go through the resolver (App Paths,
                    // PATH, usual folders) and fall back to start.
                    let c = c.trim();
                    let c = c
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .unwrap_or(c);
                    if c.contains('\\') || c.contains('/') {
                        let _ = open::that(c);
                    } else if let Some(p) = crate::programs::resolve_bare(c) {
                        let _ = open::that(&p);
                    } else {
                        // No shell involved: ShellExecute treats the value as
                        // a plain program name, so metacharacters in a
                        // hand-edited config cannot inject extra commands.
                        let _ = open::that(c);
                    }
                }
            }
        }
        Msg::SearchOpen { i, q } => {
            let query = q.trim();
            if !query.is_empty() {
                let found = a.searches.lock().unwrap().get(i).cloned();
                if let Some(s) = found {
                    let url = build_search_url(&s.url_template, query);
                    let _ = open::that(&url);
                }
            }
        }
        Msg::OpenUrl { url } => {
            let u = url.trim();
            if u.starts_with("http://") || u.starts_with("https://") {
                let _ = open::that(u);
            }
        }
        Msg::TapScreen { rx, ry, right } => {
            if let Some(mon) = primary_monitor() {
                if let (Ok(mx), Ok(my), Ok(mw), Ok(mh)) =
                    (mon.x(), mon.y(), mon.width(), mon.height())
                {
                    let abs_x = mx + (rx.clamp(0.0, 1.0) * mw as f64).round() as i32;
                    let abs_y = my + (ry.clamp(0.0, 1.0) * mh as f64).round() as i32;
                    let mut e = a.enigo.lock().unwrap();
                    let _ = e.move_mouse(abs_x, abs_y, Coordinate::Abs);
                    let btn = if right { Button::Right } else { Button::Left };
                    let _ = e.button(btn, Direction::Click);
                }
            }
        }
        Msg::Power { a: act } => {
            let _ = match act.as_str() {
                "shutdown" => Command::new("shutdown")
                    .args(["/s", "/t", "0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn(),
                "restart" => Command::new("shutdown")
                    .args(["/r", "/t", "0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn(),
                "sleep" => Command::new("rundll32")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn(),
                _ => return,
            };
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_origin_ok_cases() {
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            for (k, v) in pairs {
                h.insert(
                    axum::http::HeaderName::from_static(k),
                    axum::http::HeaderValue::from_str(v).unwrap(),
                );
            }
            h
        };
        // No Origin (Android OkHttp): allowed
        assert!(ws_origin_ok(&headers(&[("host", "192.168.1.103:48173")])));
        // Same-origin browser (http and https pages)
        assert!(ws_origin_ok(&headers(&[
            ("host", "192.168.1.103:48173"),
            ("origin", "http://192.168.1.103:48173"),
        ])));
        assert!(ws_origin_ok(&headers(&[
            ("host", "192.168.1.103:48174"),
            ("origin", "https://192.168.1.103:48174"),
        ])));
        // Cross-site page trying to open the socket with the token
        assert!(!ws_origin_ok(&headers(&[
            ("host", "192.168.1.103:48174"),
            ("origin", "https://evil.example"),
        ])));
        // Opaque origin and missing Host are rejected
        assert!(!ws_origin_ok(&headers(&[
            ("host", "127.0.0.1:48173"),
            ("origin", "null"),
        ])));
        assert!(!ws_origin_ok(&headers(&[("origin", "http://127.0.0.1:48173")])));
    }

    #[test]
    fn msg_deserializes_move_click_and_keys() {
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"move","dx":5,"dy":-2}"#),
            Ok(Msg::Move { dx: 5, dy: -2 })
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"click","b":"right"}"#),
            Ok(Msg::Click { .. })
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"click","b":"middle"}"#),
            Ok(Msg::Click { .. })
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"drag","down":true}"#),
            Ok(Msg::Drag { down: true })
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"key","k":"altf4"}"#),
            Ok(Msg::Key { .. })
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"key","k":"wintab"}"#),
            Ok(Msg::Key { k } ) if k == "wintab"
        ));
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"key","k":"ctrlt"}"#),
            Ok(Msg::Key { k } ) if k == "ctrlt"
        ));
        for k in [
            "j",
            "l",
            "t",
            "i",
            "c",
            "speed",
            "speeddown",
            "ctrlpgdn",
            "ctrlx",
            "ctrlc",
            "ctrlv",
            "zoomin",
            "zoomout",
            "zoomreset",
            "winl",
            "wind",
            "nextvid",
            "delete",
        ] {
            let json = format!(r#"{{"t":"key","k":"{k}"}}"#);
            assert!(matches!(
                serde_json::from_str::<Msg>(&json),
                Ok(Msg::Key { .. })
            ));
        }
    }

    #[test]
    fn msg_ping_deserializes() {
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"ping"}"#),
            Ok(Msg::Ping)
        ));
    }

    #[test]
    fn msg_tap_screen_right_defaults_to_false() {
        assert!(matches!(
            serde_json::from_str::<Msg>(r#"{"t":"tap_screen","rx":0.5,"ry":0.25}"#),
            Ok(Msg::TapScreen { right: false, .. })
        ));
    }

    #[test]
    fn msg_rejects_unknown_tag() {
        assert!(serde_json::from_str::<Msg>(r#"{"t":"nope"}"#).is_err());
    }
}
