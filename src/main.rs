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

struct CustomIcon {
    key: String,
    inner: String,
}

struct App {
    // Mutable so the local setup page can add/edit/remove launchers live.
    items: Mutex<Vec<Item>>,
    // User-supplied SVGs from the icons/ folder, loaded at startup.
    // A file here (e.g. hbomax.svg) overrides the built-in registry.
    custom_icons: Vec<CustomIcon>,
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
// (name, icon key, kind, value) — mostly URLs, which work on any PC.
// Icon keys are resolved against BRAND_ICONS below; "" means automatic.
const PRESETS: &[(&str, &str, &str, &str)] = &[
    ("YouTube", "youtube", "url", "https://youtube.com"),
    ("Google", "google", "url", "https://www.google.com"),
    ("Netflix", "netflix", "url", "https://netflix.com"),
    ("Spotify", "spotify", "url", "https://open.spotify.com"),
    ("Twitch", "twitch", "url", "https://twitch.tv"),
    ("Disney+", "", "url", "https://www.disneyplus.com"),
    ("Prime Video", "", "url", "https://www.primevideo.com"),
    ("Max", "max", "url", "https://www.max.com"),
    ("ChatGPT", "chatgpt", "url", "https://chatgpt.com"),
    ("VLC", "vlc", "cmd", "vlc.exe"),
    ("Steam", "steam", "url", "steam://open/main"),
    ("Discord", "discord", "url", "https://discord.com/app"),
];

// Brand launcher icons: official Simple Icons paths (CC0), tinted with
// each brand's color (Steam/Max need overrides to show on black).
// Anything unknown falls back to a generic Lucide globe / app-window.
struct BrandIcon {
    key: &'static str,
    label: &'static str,
    color: &'static str,
    domains: &'static [&'static str],
    path: &'static str,
}

const BRAND_ICONS: &[BrandIcon] = &[
    BrandIcon { key: "youtube", label: "YouTube", color: "#ff0000", domains: &["youtube.com", "youtu.be"], path: "M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z" },
    BrandIcon { key: "google", label: "Google", color: "#4285f4", domains: &["google."], path: "M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z" },
    BrandIcon { key: "netflix", label: "Netflix", color: "#e50914", domains: &["netflix.com"], path: "m5.398 0 8.348 23.602c2.346.059 4.856.398 4.856.398L10.113 0H5.398zm8.489 0v9.172l4.715 13.33V0h-4.715zM5.398 1.5V24c1.873-.225 2.81-.312 4.715-.398V14.83L5.398 1.5z" },
    BrandIcon { key: "spotify", label: "Spotify", color: "#1db954", domains: &["spotify.com"], path: "M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02zm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2zm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z" },
    BrandIcon { key: "twitch", label: "Twitch", color: "#9146ff", domains: &["twitch.tv"], path: "M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z" },
    BrandIcon { key: "max", label: "Max", color: "#002be7", domains: &["max.com", "hbomax.com"], path: "M1.769 0A1.77 1.77 0 0 0 0 1.769V22.23A1.77 1.77 0 0 0 1.769 24H22.23A1.77 1.77 0 0 0 24 22.231V1.77A1.77 1.77 0 0 0 22.231 0zm12.485 3.28a4.301 4.301 0 0 1 4.3 4.302 4.301 4.301 0 0 1-1.993 3.63 6.085 6.085 0 0 1 1.054 3.422 6.085 6.085 0 0 1-6.085 6.085 6.085 0 0 1-6.085-6.085 6.085 6.085 0 0 1 4.66-5.916 4.301 4.301 0 0 1-.152-1.136 4.301 4.301 0 0 1 4.301-4.301zm0 1.849a2.453 2.453 0 0 0-2.453 2.453 2.453 2.453 0 0 0 2.453 2.453 2.453 2.453 0 0 0 2.453-2.453 2.453 2.453 0 0 0-2.453-2.453zm-2.724 5.268a4.237 4.237 0 0 0-4.237 4.237 4.237 4.237 0 0 0 4.237 4.237 4.237 4.237 0 0 0 4.237-4.237 4.237 4.237 0 0 0-4.237-4.237zm.032 2.54a1.781 1.781 0 1 1 0 3.562 1.781 1.781 0 0 1 0 3.562Z" },
    BrandIcon { key: "chatgpt", label: "ChatGPT", color: "#10a37f", domains: &["chatgpt.com", "openai.com"], path: "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z" },
    BrandIcon { key: "vlc", label: "VLC", color: "#ff7a00", domains: &[], path: "M12.0319 0c-.8823 0-1.0545.136-1.0545.136-.1738.056-.3556.255-.4105.43L9.683 3.3808c.4729.1729 1.3222.4266 2.2337.4266 1.0987 0 2.017-.3494 2.3763-.5075L13.4352.566c-.055-.1755-.237-.3707-.4067-.4374 0 0-.1142-.1286-.9966-.1286zm3.5645 7.455c-.3601.34-1.3276.9373-3.6797.9373-2.2929 0-3.189-.5678-3.5213-.9113l-1.3887 4.4227c.2272.3614 1.2539 1.5594 4.8847 1.5594 3.7569 0 4.8539-1.3467 5.0649-1.6737zm-8.5897 4.4487l-1.0025 3.1922H4.3428c-.2486 0-.5097.1932-.5826.4315l-2.334 7.6317a.3962.3962 0 0 0-.0169.1537c-.0008.0053-.002.0099-.002.016 0 .0839.0233.226.0233.226.0322.2456.2612.4452.5098.4452h20.1192c.2487 0 .4768-.1994.5098-.4453 0 0 .0234-.142.0234-.226a.0245.0245 0 0 0-.0025-.01.3201.3201 0 0 0 .0024-.0313.4096.4096 0 0 0-.019-.1282l-2.3339-7.6318c-.0729-.2383-.334-.4314-.5826-.4314h-1.6636l.2005.6391c-.2407.4854-1.4886 2.38-6.3027 2.38-4.6003 0-5.8288-1.73-6.1107-2.3072z" },
    BrandIcon { key: "steam", label: "Steam", color: "#66c0f4", domains: &["steam."], path: "M11.979 0C5.678 0 .511 4.86.022 11.037l6.432 2.658c.545-.371 1.203-.59 1.912-.59.063 0 .125.004.188.006l2.861-4.142V8.91c0-2.495 2.028-4.524 4.524-4.524 2.494 0 4.524 2.031 4.524 4.527s-2.03 4.525-4.524 4.525h-.105l-4.076 2.911c0 .052.004.105.004.159 0 1.875-1.515 3.396-3.39 3.396-1.635 0-3.016-1.173-3.331-2.727L.436 15.27C1.862 20.307 6.486 24 11.979 24c6.627 0 11.999-5.373 11.999-12S18.605 0 11.979 0zM7.54 18.21l-1.473-.61c.262.543.714.999 1.314 1.25 1.297.539 2.793-.076 3.332-1.375.263-.63.264-1.319.005-1.949s-.75-1.121-1.377-1.383c-.624-.26-1.29-.249-1.878-.03l1.523.63c.956.4 1.409 1.5 1.009 2.455-.397.957-1.497 1.41-2.454 1.012H7.54zm11.415-9.303c0-1.662-1.353-3.015-3.015-3.015-1.665 0-3.015 1.353-3.015 3.015 0 1.665 1.35 3.015 3.015 3.015 1.663 0 3.015-1.35 3.015-3.015zm-5.273-.005c0-1.252 1.013-2.266 2.265-2.266 1.249 0 2.266 1.014 2.266 2.266 0 1.251-1.017 2.265-2.266 2.265-1.253 0-2.265-1.014-2.265-2.265z" },
    BrandIcon { key: "discord", label: "Discord", color: "#5865f2", domains: &["discord."], path: "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.4189 0 1.3332-.946 2.4189-2.1568 2.4189Z" },
];

const GENERIC_WEB: &str =
    "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"#a1a4a5\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20\"/><path d=\"M2 12h20\"/></svg>";
const GENERIC_APP: &str =
    "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"#a1a4a5\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><rect x=\"2\" y=\"4\" width=\"20\" height=\"16\" rx=\"2\"/><path d=\"M14 4v4\"/><path d=\"M18 4v4\"/><path d=\"M2 8h20\"/></svg>";

fn normalize_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn brand_for(item: &Item) -> Option<&'static BrandIcon> {
    let icon = normalize_key(&item.icon);
    for b in BRAND_ICONS {
        if icon == normalize_key(b.key) || icon == normalize_key(b.label) {
            return Some(b);
        }
    }
    let url = item.url.as_deref().unwrap_or("").to_lowercase();
    for b in BRAND_ICONS {
        if b.domains.iter().any(|d| url.contains(d)) {
            return Some(b);
        }
    }
    let cmd = item.cmd.as_deref().unwrap_or("").to_lowercase();
    if cmd.contains("vlc") {
        return BRAND_ICONS.iter().find(|b| b.key == "vlc");
    }
    let name = normalize_key(&item.name);
    for b in BRAND_ICONS {
        if name.contains(&normalize_key(b.key)) || name.contains(&normalize_key(b.label)) {
            return Some(b);
        }
    }
    None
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
            && (name == stem
                || (stem.len() >= 4 && (name.contains(&stem) || url.contains(&stem))))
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
    if let Some(b) = brand_for(item) {
        return b.key.to_string();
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
            return format!(
                "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">{}</svg>",
                c.inner
            );
        }
    }
    match brand_for(item) {
        Some(b) => format!(
            "<svg viewBox=\"0 0 24 24\" fill=\"{}\" aria-hidden=\"true\"><path d=\"{}\"/></svg>",
            b.color, b.path
        ),
        None if resolve_icon_key(item, custom) == "generic-app" => GENERIC_APP.to_string(),
        None => GENERIC_WEB.to_string(),
    }
}

fn icon_is_allowed(icon: &str, custom: &[CustomIcon]) -> bool {
    icon.is_empty()
        || matches!(icon, "generic-web" | "generic-app")
        || BRAND_ICONS.iter().any(|b| b.key == icon)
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
    match brand_for(item) {
        Some(b) => b.key.to_string(),
        None => String::new(),
    }
}

fn icon_options_html(selected: &str, custom: &[CustomIcon]) -> String {
    let mut out = format!(
        "<option value=\"\"{}>Automático (según nombre/URL)</option>",
        if selected.is_empty() { " selected" } else { "" }
    );
    for b in BRAND_ICONS {
        out += &format!(
            "<option value=\"{}\"{}>{}</option>",
            b.key,
            if selected == b.key { " selected" } else { "" },
            b.label
        );
    }
    for c in custom {
        // A custom file with a built-in key replaces that option's icon;
        // the value is the same either way, so skip the duplicate.
        if BRAND_ICONS.iter().any(|b| normalize_key(b.key) == normalize_key(&c.key)) {
            continue;
        }
        out += &format!(
            "<option value=\"{}\"{}>{} (propio, icons/)</option>",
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
                icon_svg(it, &app.custom_icons),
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
            let preview = Item {
                name: (*name).to_string(),
                icon: (*icon).to_string(),
                url: if *kind == "url" { Some((*value).to_string()) } else { None },
                cmd: if *kind == "cmd" { Some((*value).to_string()) } else { None },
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

// User icon files live in an icons/ folder (next to the .exe for a
// released build, project root during `cargo run` — same rule as config).
// Drop {key}.svg files there, restart, and they appear in /setup.
fn load_custom_icons() -> Vec<CustomIcon> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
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
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
                && p.is_file()
        })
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
        let inner = match (text.find("<svg"), text.rfind("</svg>")) {
            (Some(start), Some(end)) if end > start => {
                let after_tag = text[start..].find('>').map(|i| start + i + 1);
                match after_tag {
                    Some(inner_start) if inner_start < end => {
                        text[inner_start..end].trim().to_string()
                    }
                    _ => continue,
                }
            }
            _ => text.trim().to_string(),
        };
        if !inner.is_empty() {
            icons.push(CustomIcon {
                key: stem.to_lowercase(),
                inner,
            });
        }
    }
    icons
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
    let custom_icons = load_custom_icons();
    if !custom_icons.is_empty() {
        let keys: Vec<&str> = custom_icons.iter().map(|c| c.key.as_str()).collect();
        println!("Iconos propios cargados (icons/): {}", keys.join(", "));
    }
    let app = Arc::new(App {
        items: Mutex::new(cfg.items),
        custom_icons,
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
        .replace("__ICON_OPTIONS__", &item_icon)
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
        .map(|i| serde_json::json!({
            "name": i.name,
            "icon": resolve_icon_key(i, &a.custom_icons),
            "iconSvg": icon_svg(i, &a.custom_icons),
        }))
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
