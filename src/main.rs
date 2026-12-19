use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{ConnectInfo, Form, Query, State, ws::*},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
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

#[derive(Deserialize, Serialize, Clone)]
struct SearchTarget {
    name: String,
    icon: String,
    url_template: String,
    #[serde(default)]
    results_in_mobile: bool,
}

#[derive(Deserialize, Serialize)]
struct Config {
    token: String,
    port: u16,
    items: Vec<Item>,
    #[serde(default = "default_searches")]
    searches: Vec<SearchTarget>,
}

struct CustomIcon {
    key: String,
    // The whole <svg>…</svg> from the file, verbatim: its root carries
    // the fill/stroke that give the icon its color.
    svg: String,
}

struct App {
    // Mutable so the local setup page can add/edit/remove launchers live.
    items: Mutex<Vec<Item>>,
    // Quick-search platforms shown in the mobile Accesos screen.
    searches: Mutex<Vec<SearchTarget>>,
    // User-supplied SVGs from the icons/ folder, loaded at startup.
    // Every launcher icon is one of these files (e.g. hbomax.svg).
    custom_icons: Vec<CustomIcon>,
    // Mutable so the local setup page can change the token without a restart.
    token: Mutex<String>,
    port: Mutex<u16>,
    bound_port: u16,
    config_path: PathBuf,
    enigo: Mutex<Enigo>,
    http: reqwest::Client,
    events: tokio::sync::broadcast::Sender<&'static str>,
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
    // Optional on purpose: the form starts with nothing selected and
    // saving without choosing must produce our own error message.
    kind: Option<String>,
    value: String,
}

#[derive(Deserialize)]
struct IndexForm {
    index: usize,
}

#[derive(Deserialize)]
struct SearchForm {
    name: String,
    icon: String,
    url_template: String,
    #[serde(default)]
    results_in_mobile: bool,
}

// One-click search platform suggestions shown on /setup.
// (name, icon key, url_template with {q}, results_in_mobile)
// Only services with a working web search route belong here: Disney+,
// HBO Max, Hulu and Paramount+ 404 (or land on a marketing page), so
// they are launcher-only presets (PRESETS) or gone.
const SEARCH_PRESETS: &[(&str, &str, &str, bool)] = &[
    (
        "YouTube",
        "youtube",
        "https://www.youtube.com/results?search_query={q}",
        true,
    ),
    (
        "YouTube (@canal)",
        "youtube",
        "https://www.youtube.com/@{slug}",
        false,
    ),
    (
        "Prime Video",
        "amazon-prime-video",
        "https://www.primevideo.com/search/ref=atv_nb_sr?phrase={q}",
        false,
    ),
    (
        "Netflix",
        "netflix",
        "https://www.netflix.com/search?q={q}",
        false,
    ),
    (
        "Apple TV",
        "appletv",
        "https://tv.apple.com/search?term={q}",
        false,
    ),
    (
        "Movistar+",
        "movistar",
        "https://www.movistarplus.es/buscador?q={q}",
        false,
    ),
    (
        "RTVE",
        "rtve",
        "https://www.rtve.es/play/buscador/?query={q}",
        false,
    ),
    (
        "3Cat",
        "3cat",
        "https://www.3cat.cat/3cat/cercador/?cerca={q}",
        false,
    ),
    (
        "Atresplayer",
        "antena3",
        "https://www.atresplayer.com/buscador?q={q}",
        false,
    ),
    (
        "Twitch (canal)",
        "twitch",
        "https://www.twitch.tv/{slug}",
        false,
    ),
    (
        "Twitch (buscar)",
        "twitch",
        "https://www.twitch.tv/search?term={q}",
        false,
    ),
    ("Kick (canal)", "kick", "https://kick.com/{slug}", false),
    (
        "Spotify",
        "spotify",
        "https://open.spotify.com/search/{q}",
        false,
    ),
    (
        "Google",
        "google",
        "https://www.google.com/search?q={q}",
        false,
    ),
];

// One-click launcher suggestions shown only on the PC setup page.
// (name, icon key, kind, value) — mostly URLs, which work on any PC.
// Icon keys name a file in icons/; "" means automatic (by name/URL).
const PRESETS: &[(&str, &str, &str, &str)] = &[
    ("YouTube", "youtube", "url", "https://www.youtube.com"),
    ("Google", "google", "url", "https://www.google.com"),
    ("Netflix", "netflix", "url", "https://www.netflix.com"),
    ("Spotify", "spotify", "url", "https://open.spotify.com"),
    ("Twitch", "twitch", "url", "https://www.twitch.tv"),
    (
        "Disney+",
        "disney-plus",
        "url",
        "https://www.disneyplus.com",
    ),
    (
        "Prime Video",
        "amazon-prime-video",
        "url",
        "https://www.primevideo.com",
    ),
    // Max was rebranded back to HBO Max; www.max.com is only a marketing
    // page, so the player URL is the single entry. Hulu (US-only, now
    // folded into Disney+) and Paramount+ (closed in Spain) are gone.
    ("HBO Max", "hbomax", "url", "https://play.hbomax.com"),
    ("Apple TV", "appletv", "url", "https://tv.apple.com"),
    (
        "Movistar+",
        "movistar",
        "url",
        "https://www.movistarplus.es",
    ),
    ("RTVE", "rtve", "url", "https://www.rtve.es/play/"),
    ("3Cat", "3cat", "url", "https://www.3cat.cat"),
    (
        "Atresplayer",
        "antena3",
        "url",
        "https://www.atresplayer.com",
    ),
    ("Kick", "kick", "url", "https://kick.com"),
    ("ChatGPT", "chatgpt", "url", "https://chatgpt.com"),
    ("VLC", "vlc", "cmd", "vlc.exe"),
    ("Steam", "steam", "url", "steam://open/main"),
    ("Discord", "discord", "url", "https://discord.com/app"),
];

fn normalize_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn custom_key_for(item: &Item, custom: &[CustomIcon]) -> Option<String> {
    let icon = normalize_key(&item.icon);
    if !icon.is_empty() {
        for c in custom {
            if normalize_key(&c.key) == icon {
                return Some(c.key.clone());
            }
        }
    }
    let name = normalize_key(&item.name);
    let url = normalize_key(item.url.as_deref().unwrap_or(""));
    for c in custom {
        let stem = normalize_key(&c.key);
        if !stem.is_empty()
            && (name == stem || (stem.len() >= 4 && (name.contains(&stem) || url.contains(&stem))))
        {
            return Some(c.key.clone());
        }
    }
    None
}

fn resolve_icon_key(item: &Item, custom: &[CustomIcon]) -> String {
    if let Some(key) = custom_key_for(item, custom) {
        return key;
    }
    let raw = item.icon.trim();
    if raw == "generic-web" || raw == "generic-app" {
        return raw.to_string();
    }
    if item.url.is_some() {
        "generic-web".into()
    } else {
        "generic-app".into()
    }
}

fn icon_svg(item: &Item, custom: &[CustomIcon]) -> String {
    if let Some(key) = custom_key_for(item, custom) {
        if let Some(c) = custom.iter().find(|c| c.key == key) {
            return if c.svg.trim_start().starts_with("<svg") {
                c.svg.clone()
            } else {
                format!(
                    "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">{}</svg>",
                    c.svg
                )
            };
        }
    }
    // Generic fallbacks are files too (generic-web.svg / generic-app.svg);
    // if the user deleted them, render an empty placeholder slot.
    let generic_key = resolve_icon_key(item, custom);
    if let Some(c) = custom.iter().find(|c| c.key == generic_key) {
        return if c.svg.trim_start().starts_with("<svg") {
            c.svg.clone()
        } else {
            format!(
                "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">{}</svg>",
                c.svg
            )
        };
    }
    "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"></svg>".to_string()
}

fn icon_is_allowed(icon: &str, custom: &[CustomIcon]) -> bool {
    icon.is_empty()
        || matches!(icon, "generic-web" | "generic-app")
        || custom.iter().any(|c| c.key == icon)
}

fn selected_icon_value(item: &Item, custom: &[CustomIcon]) -> String {
    let raw = item.icon.trim();
    if icon_is_allowed(raw, custom) && !raw.is_empty() {
        return raw.to_string();
    }
    if let Some(key) = custom_key_for(item, custom) {
        return key;
    }
    String::new()
}

fn icon_options_html(selected: &str, custom: &[CustomIcon]) -> String {
    let mut out = format!(
        "<option value=\"\"{}>Automático (según nombre/URL)</option>",
        if selected.is_empty() { " selected" } else { "" }
    );
    for c in custom {
        // The generic files get their own labelled options below.
        if matches!(c.key.as_str(), "generic-web" | "generic-app") {
            continue;
        }
        out += &format!(
            "<option value=\"{}\"{}>{}</option>",
            c.key,
            if selected == c.key { " selected" } else { "" },
            c.key
        );
    }
    for (value, label) in [
        ("generic-web", "Genérico · web"),
        ("generic-app", "Genérico · programa"),
    ] {
        out += &format!(
            "<option value=\"{value}\"{selected}>{label}</option>",
            selected = if selected == value { " selected" } else { "" }
        );
    }
    out
}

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
        searches: app.searches.lock().unwrap().clone(),
    };
    let text = toml::to_string(&cfg).map_err(|e| e.to_string())?;
    std::fs::write(&app.config_path, text).map_err(|e| e.to_string())
}

fn validate_item(form: &ItemForm, custom: &[CustomIcon]) -> Result<Item, String> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("El nombre no es válido (1-60 caracteres).".into());
    }
    let icon = form.icon.trim();
    if !icon_is_allowed(icon, custom) {
        return Err("Elige un icono de la lista (o Automático).".into());
    }
    let icon = icon.to_string();
    let value = form.value.trim();
    if value.is_empty() || value.chars().count() > 500 || value.chars().any(char::is_control) {
        return Err("La URL o el comando no es válido.".into());
    }
    match form.kind.as_deref() {
        Some("url") => {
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
        Some("cmd") => {
            // Picker/manual paths must be stored bare: surrounding
            // quotes corrupt the launch (cmd would see \"C:\Program…).
            let unquoted = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            Ok(Item {
                name: name.into(),
                icon,
                url: None,
                cmd: Some(unquoted.to_string()),
            })
        }
        _ => Err(
            "Te falta elegir el tipo: marca si es una web (URL) o un programa (comando).".into(),
        ),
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
                 <form method=\"post\" action=\"/setup/item/delete\" class=\"delete-form\">\
                 <input type=\"hidden\" name=\"index\" value=\"{i}\">\
                 <button type=\"submit\" class=\"delete\">Borrar</button>\
                 <span class=\"confirm-actions\">\
                 <button type=\"submit\" class=\"confirm-btn confirm-yes\" aria-label=\"Confirmar borrado\" title=\"Borrar\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M20 6 9 17l-5-5\"/></svg></button>\
                 <button type=\"button\" class=\"confirm-btn confirm-no\" aria-label=\"Cancelar borrado\" title=\"Cancelar\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M18 6 6 18\"/><path d=\"m6 6 12 12\"/></svg></button>\
                 </span></form></div></div>",
                icon_svg(it, &app.custom_icons),
                html_escape(&it.name),
                html_escape(value)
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
            let preview = Item {
                name: (*name).to_string(),
                icon: (*icon).to_string(),
                url: if *kind == "url" {
                    Some((*value).to_string())
                } else {
                    None
                },
                cmd: if *kind == "cmd" {
                    Some((*value).to_string())
                } else {
                    None
                },
            };
            let svg = icon_svg(&preview, &app.custom_icons);
            if exists {
                format!("<button type=\"button\" disabled>{svg} {name} ✓</button>")
            } else {
                format!(
                    "<form method=\"post\" action=\"/setup/item/quick\">\
                     <input type=\"hidden\" name=\"index\" value=\"\">\
                     <input type=\"hidden\" name=\"name\" value=\"{}\">\
                     <input type=\"hidden\" name=\"icon\" value=\"{}\">\
                     <input type=\"hidden\" name=\"kind\" value=\"{kind}\">\
                     <input type=\"hidden\" name=\"value\" value=\"{}\">\
                     <button type=\"submit\">+ {svg} {name}</button></form>",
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

fn search_icon_item(s: &SearchTarget) -> Item {
    Item {
        name: s.name.clone(),
        icon: s.icon.clone(),
        url: Some(s.url_template.clone()),
        cmd: None,
    }
}

fn validate_search(form: &SearchForm, custom: &[CustomIcon]) -> Result<SearchTarget, String> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("El nombre no es válido (1-60 caracteres).".into());
    }
    let icon = form.icon.trim();
    if !icon_is_allowed(icon, custom) {
        return Err("Elige un icono de la lista (o Automático).".into());
    }
    let tpl = form.url_template.trim();
    if tpl.is_empty() || tpl.chars().count() > 500 || tpl.chars().any(char::is_control) {
        return Err("La URL de búsqueda no es válida.".into());
    }
    if !(tpl.starts_with("http://") || tpl.starts_with("https://")) {
        return Err("La URL de búsqueda debe empezar por https:// o http://.".into());
    }
    if !tpl.contains("{q}") && !tpl.contains("{slug}") {
        return Err("La URL debe incluir {q} (búsqueda) o {slug} (canal directo).".into());
    }
    let auto_yt = tpl.contains("youtube.com/results");
    Ok(SearchTarget {
        name: name.into(),
        icon: icon.into(),
        url_template: tpl.into(),
        results_in_mobile: form.results_in_mobile || auto_yt,
    })
}

fn searches_html(app: &App) -> String {
    let searches = app.searches.lock().unwrap().clone();
    if searches.is_empty() {
        return "<p class=\"note\">Sin buscadores todavía: añade uno abajo.</p>".into();
    }
    searches
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mode = if s.results_in_mobile {
                "Resultados en el móvil"
            } else {
                "Abre búsqueda en el PC"
            };
            let icon = icon_svg(&search_icon_item(s), &app.custom_icons);
            format!(
                "<div class=\"item-row\"><div><strong>{} {}</strong><span class=\"meta\">{mode}: {}</span></div>\
                 <div class=\"item-actions\">\
                 <form method=\"post\" action=\"/setup/search/delete\" class=\"delete-form\">\
                 <input type=\"hidden\" name=\"index\" value=\"{i}\">\
                 <button type=\"submit\" class=\"delete\">Borrar</button>\
                 <span class=\"confirm-actions\">\
                 <button type=\"submit\" class=\"confirm-btn confirm-yes\" aria-label=\"Confirmar borrado\" title=\"Borrar\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M20 6 9 17l-5-5\"/></svg></button>\
                 <button type=\"button\" class=\"confirm-btn confirm-no\" aria-label=\"Cancelar borrado\" title=\"Cancelar\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M18 6 6 18\"/><path d=\"m6 6 12 12\"/></svg></button>\
                 </span></form></div></div>",
                icon,
                html_escape(&s.name),
                html_escape(&s.url_template)
            )
        })
        .collect()
}

fn search_presets_html(app: &App) -> String {
    let searches = app.searches.lock().unwrap();
    SEARCH_PRESETS
        .iter()
        .map(|(name, icon, tpl, in_mobile)| {
            let exists = searches
                .iter()
                .any(|s| s.name == *name && s.url_template == *tpl);
            let preview = Item {
                name: (*name).to_string(),
                icon: (*icon).to_string(),
                url: Some((*tpl).to_string()),
                cmd: None,
            };
            let svg = icon_svg(&preview, &app.custom_icons);
            if exists {
                format!("<button type=\"button\" disabled>{svg} {name} ✓</button>")
            } else {
                format!(
                    "<form method=\"post\" action=\"/setup/search/quick\">\
                     <input type=\"hidden\" name=\"name\" value=\"{}\">\
                     <input type=\"hidden\" name=\"icon\" value=\"{}\">\
                     <input type=\"hidden\" name=\"url_template\" value=\"{}\">\
                     <input type=\"hidden\" name=\"results_in_mobile\" value=\"{in_mobile}\">\
                     <button type=\"submit\">+ {svg} {name}</button></form>",
                    html_escape(name),
                    html_escape(icon),
                    html_escape(tpl)
                )
            }
        })
        .collect()
}

fn default_searches() -> Vec<SearchTarget> {
    vec![
        SearchTarget {
            name: "YouTube".into(),
            icon: "youtube".into(),
            url_template: "https://www.youtube.com/results?search_query={q}".into(),
            results_in_mobile: true,
        },
        SearchTarget {
            name: "Amazon Prime Video".into(),
            icon: "amazon-prime-video".into(),
            url_template: "https://www.primevideo.com/search/ref=atv_nb_sr?phrase={q}".into(),
            results_in_mobile: false,
        },
    ]
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn slug_encode(s: &str) -> String {
    let cleaned: String = s
        .trim()
        .trim_start_matches('@')
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    url_encode(&cleaned)
}

fn build_search_url(tpl: &str, query: &str) -> String {
    tpl.replace("{q}", &url_encode(query))
        .replace("{slug}", &slug_encode(query))
}

#[derive(Serialize)]
struct SearchResultItem {
    title: String,
    channel: String,
    duration: String,
    thumbnail: String,
    url: String,
}

async fn fetch_youtube_results(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<SearchResultItem>, String> {
    let url = format!(
        "https://www.youtube.com/results?search_query={}&sp=CAI%3D&hl=es&gl=ES",
        url_encode(query)
    );
    let html = client
        .get(&url)
        .header(
            reqwest::header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        )
        .header(reqwest::header::ACCEPT_LANGUAGE, "es-ES,es;q=0.9,en;q=0.8")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    let marker = "var ytInitialData = ";
    let start = html
        .find(marker)
        .map(|i| i + marker.len())
        .or_else(|| {
            html.find("ytInitialData = ")
                .map(|i| i + "ytInitialData = ".len())
        })
        .ok_or_else(|| "No se pudo leer la respuesta de YouTube.".to_string())?;
    let rest = &html[start..];
    let end = rest
        .find(";</script>")
        .ok_or_else(|| "Formato inesperado en YouTube.".to_string())?;
    let data: serde_json::Value = serde_json::from_str(&rest[..end]).map_err(|e| e.to_string())?;

    let mut results = Vec::new();
    let sections = data
        .pointer(
            "/contents/twoColumnSearchResultsRenderer/primaryContents/sectionListRenderer/contents",
        )
        .and_then(|v| v.as_array());
    let Some(sections) = sections else {
        return Ok(results);
    };

    for section in sections {
        let Some(items) = section
            .pointer("/itemSectionRenderer/contents")
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for item in items {
            let Some(vr) = item.get("videoRenderer") else {
                continue;
            };
            let Some(vid) = vr.get("videoId").and_then(|v| v.as_str()) else {
                continue;
            };
            let title = vr
                .pointer("/title/runs/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("Sin título")
                .to_string();
            let channel = vr
                .pointer("/ownerText/runs/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let duration = vr
                .pointer("/lengthText/simpleText")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let thumbnail = vr
                .pointer("/thumbnail/thumbnails")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.last())
                .and_then(|t| t.get("url"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            results.push(SearchResultItem {
                title,
                channel,
                duration,
                thumbnail,
                url: format!("https://www.youtube.com/watch?v={vid}"),
            });
            if results.len() >= 8 {
                return Ok(results);
            }
        }
    }
    Ok(results)
}

fn default_items() -> Vec<Item> {
    vec![
        Item {
            name: "YouTube".into(),
            icon: "youtube".into(),
            url: Some("https://youtube.com".into()),
            cmd: None,
        },
        Item {
            name: "Spotify".into(),
            icon: "spotify".into(),
            url: None,
            cmd: Some("spotify.exe".into()),
        },
        Item {
            name: "Netflix".into(),
            icon: "netflix".into(),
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
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        candidates.push(exe.join("config.toml"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("config.toml"));
    }
    for path in &candidates {
        if path.exists() {
            let cfg: Config = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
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
            searches: default_searches(),
        },
        path,
    )
}

// User icon files live in an icons/ folder (next to the .exe for a
// released build, project root during `cargo run` — same rule as config).
// Drop {key}.svg files there, restart, and they appear in /setup.
fn load_custom_icons() -> Vec<CustomIcon> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        candidates.push(exe.join("icons"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("icons"));
    }
    let Some(dir) = candidates.iter().find(|d| d.is_dir()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg")) && p.is_file())
        .collect();
    files.sort();
    let mut icons: Vec<CustomIcon> = Vec::new();
    for path in files {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let svg = match (text.find("<svg"), text.rfind("</svg>")) {
            (Some(start), Some(end)) if end > start => text[start..end + 6].trim().to_string(),
            _ => text.trim().to_string(),
        };
        if !svg.is_empty() {
            icons.push(CustomIcon {
                key: stem.to_lowercase(),
                svg,
            });
        }
    }
    icons
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Msg {
    Move {
        dx: i32,
        dy: i32,
    },
    Click {
        b: String,
    },
    Scroll {
        dy: i32,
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

#[tokio::main]
async fn main() {
    let (cfg, config_path) = load_config();
    let port = cfg.port;
    let custom_icons = load_custom_icons();
    if !custom_icons.is_empty() {
        let keys: Vec<&str> = custom_icons.iter().map(|c| c.key.as_str()).collect();
        println!("Iconos propios cargados (icons/): {}", keys.join(", "));
    }
    let (events, _) = tokio::sync::broadcast::channel(16);
    let app = Arc::new(App {
        items: Mutex::new(cfg.items),
        searches: Mutex::new(cfg.searches),
        custom_icons,
        token: Mutex::new(cfg.token),
        port: Mutex::new(port),
        bound_port: port,
        config_path,
        enigo: Mutex::new(Enigo::new(&Settings::default()).unwrap()),
        http: reqwest::Client::new(),
        events,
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
        .route("/setup/search", post(search_save))
        .route("/setup/search/delete", post(search_delete))
        .route("/setup/search/quick", post(search_quick))
        .route("/setup/pick-exe", post(pick_exe))
        .route("/api/items", get(items))
        .route("/api/searches", get(searches_list))
        .route("/api/search", get(search_exec))
        .route("/api/screen", get(screen_stream))
        .route("/ws", get(ws))
        .with_state(app);

    let l = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .unwrap();
    axum::serve(
        l,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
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
        (
            "Sin token todavía: elige uno y el QR aparecerá aquí mismo.",
            "required",
        )
    };
    let editing = q
        .get("edit")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| a.items.lock().unwrap().get(i).cloned().map(|it| (i, it)));
    let (
        edit_index,
        item_name,
        item_icon,
        item_value,
        url_checked,
        cmd_checked,
        form_title,
        form_submit,
        cancel_edit,
    ) = match &editing {
        Some((i, it)) => (
            i.to_string(),
            html_escape(&it.name),
            icon_options_html(&selected_icon_value(it, &a.custom_icons), &a.custom_icons),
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
            icon_options_html("", &a.custom_icons),
            String::new(),
            "",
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
        .replace("__ICON_OPTIONS__", &item_icon)
        .replace("__ITEM_VALUE__", &item_value)
        .replace("__ITEMS__", &items_html(&a))
        .replace("__PRESETS__", &presets_html(&a))
        .replace("__SEARCHES__", &searches_html(&a))
        .replace("__SEARCH_PRESETS__", &search_presets_html(&a));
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
        Ok(()) => {
            let _ = a.events.send("sync");
            Redirect::to("/setup#accesos").into_response()
        }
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

// A browser alone cannot reveal a chosen file's real path, so the
// dialog is opened here, by the server running on this same PC.
async fn pick_exe(
    State(_a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let picked = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Elige el programa (.exe)")
            .add_filter("Programas ejecutables", &["exe"])
            .pick_file()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten();
    Json(serde_json::json!({ "path": picked })).into_response()
}

async fn item_save(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<ItemForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let item = match validate_item(&form, &a.custom_icons) {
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
    let item = match validate_item(&form, &a.custom_icons) {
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

fn persist_searches_or_500(a: &App, backup: Vec<SearchTarget>) -> axum::response::Response {
    match persist_config(a) {
        Ok(()) => {
            let _ = a.events.send("sync");
            Redirect::to("/setup#buscadores").into_response()
        }
        Err(_) => {
            *a.searches.lock().unwrap() = backup;
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar config.toml junto al programa.",
            )
                .into_response()
        }
    }
}

async fn search_save(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<SearchForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let target = match validate_search(&form, &a.custom_icons) {
        Ok(t) => t,
        Err(e) => return bad_request(&e),
    };
    let mut searches = a.searches.lock().unwrap();
    let backup = searches.clone();
    searches.push(target);
    drop(searches);
    persist_searches_or_500(&a, backup)
}

async fn search_delete(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<IndexForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut searches = a.searches.lock().unwrap();
    if form.index >= searches.len() {
        return bad_request("Ese buscador ya no existe.");
    }
    let backup = searches.clone();
    searches.remove(form.index);
    drop(searches);
    persist_searches_or_500(&a, backup)
}

async fn search_quick(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<SearchForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let target = match validate_search(&form, &a.custom_icons) {
        Ok(t) => t,
        Err(e) => return bad_request(&e),
    };
    let mut searches = a.searches.lock().unwrap();
    let exists = searches
        .iter()
        .any(|s| s.name == target.name && s.url_template == target.url_template);
    if exists {
        return Redirect::to("/setup#buscadores").into_response();
    }
    let backup = searches.clone();
    searches.push(target);
    drop(searches);
    persist_searches_or_500(&a, backup)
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
        return (
            StatusCode::BAD_REQUEST,
            "El puerto debe estar entre 1024 y 65535.",
        )
            .into_response();
    }
    let entered = form.token.trim();
    let token = if entered.is_empty() {
        let current = a.token.lock().unwrap().clone();
        if token_is_set(&current) {
            current
        } else {
            return (
                StatusCode::BAD_REQUEST,
                "Elige un token de al menos 4 caracteres.",
            )
                .into_response();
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
        searches: a.searches.lock().unwrap().clone(),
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

async fn searches_list(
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

async fn search_exec(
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

fn primary_monitor() -> Option<xcap::Monitor> {
    let all = xcap::Monitor::all().ok()?;
    all.iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .cloned()
        .or_else(|| all.into_iter().next())
}

async fn screen_stream(
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // w=0 means native resolution (no scaling); default 1920 (1080p)
    let max_w: u32 = match q.get("w").and_then(|v| v.parse::<u32>().ok()) {
        Some(0) => 0,
        Some(w) => w.clamp(640, 3840),
        None => 1920,
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(2);
    tokio::task::spawn_blocking(move || {
        let Some(mon) = primary_monitor() else {
            return;
        };
        let mut jpeg_buf: Vec<u8> = Vec::with_capacity(128 * 1024);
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
                    let mut enc =
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 70);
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
            std::thread::sleep(std::time::Duration::from_millis(30));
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

async fn ws(
    w: WebSocketUpgrade,
    State(a): State<Arc<App>>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !ok(&a, &q) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    w.on_upgrade(move |mut s| async move {
        let mut rx = a.events.subscribe();
        loop {
            tokio::select! {
                incoming = s.recv() => {
                    match incoming {
                        Some(Ok(Message::Text(t))) => {
                            if let Ok(m) = serde_json::from_str::<Msg>(&t) {
                                handle(m, &a);
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    }
                }
                ev = rx.recv() => {
                    if matches!(ev, Ok("sync")) {
                        if s.send(Message::Text("{\"t\":\"sync\"}".into())).await.is_err() {
                            break;
                        }
                    }
                }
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
            let btn = if b == "right" {
                Button::Right
            } else {
                Button::Left
            };
            let _ = e.button(btn, Direction::Click);
        }
        Msg::Scroll { dy } => {
            let _ = e.scroll(dy, Axis::Vertical);
        }
        Msg::Text { s } => {
            let _ = e.text(&s);
        }
        Msg::Key { k } => {
            // Two-key combos: hold the modifier, tap the key, release.
            // (back/fwd are the browser history shortcuts Alt+Left/Right.)
            let combo = match k.as_str() {
                "back" => Some((Key::Alt, Key::LeftArrow)),
                "fwd" => Some((Key::Alt, Key::RightArrow)),
                "altf4" => Some((Key::Alt, Key::F4)),
                "ctrlw" => Some((Key::Control, Key::Unicode('w'))),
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
                    // names (spotify.exe) keep the PATH lookup via start.
                    let c = c.trim();
                    let c = c
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .unwrap_or(c);
                    if c.contains('\\') || c.contains('/') {
                        let _ = open::that(c);
                    } else {
                        let _ = Command::new("cmd").args(["/C", "start", "", c]).spawn();
                    }
                }
            }
        }
        Msg::SearchOpen { i, q } => {
            let query = q.trim();
            if !query.is_empty() {
                if let Some(s) = a.searches.lock().unwrap().get(i).cloned() {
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
                    let _ = e.move_mouse(abs_x, abs_y, Coordinate::Abs);
                    let btn = if right { Button::Right } else { Button::Left };
                    let _ = e.button(btn, Direction::Click);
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
