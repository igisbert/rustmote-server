use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
};

use axum::{
    Json,
    extract::{ConnectInfo, Form, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect},
};
use serde::Deserialize;

use crate::config::{
    Config, Item, SearchTarget, config_text, persist_config, search_icon_item,
};
use crate::constants::*;
use crate::icons::{
    CustomIcon, html_escape, icon_is_allowed, icon_options_html, icon_svg, selected_icon_value,
};
use crate::presets::{PRESETS, SEARCH_PRESETS};
use crate::state::{App, ControlCommand, token_is_set};

// CSRF guard for loopback POSTs (see prompt_server.md §Lote 1.1):
// - peer must be loopback and Host must be a literal loopback name
//   (kills DNS-rebinding, where Host would be the attacker's domain);
// - if the request carries Origin it must match the Host exactly
//   (a cross-site form/fetch always sends the attacker's origin);
// - else if Sec-Fetch-Site is present it must be same-origin;
// - no Origin/Sec-Fetch-Site at all (our own --send client, curl) passes:
//   a non-browser local caller is already trusted code on this machine.
fn loopback_host<'a>(addr: &SocketAddr, headers: &'a HeaderMap) -> Option<&'a str> {
    if !addr.ip().is_loopback() {
        return None;
    }
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok())?;
    let host_name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').map(|(name, _)| name).unwrap_or(host)
    };
    matches!(
        host_name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
    .then_some(host)
}

pub(crate) fn loopback_csrf_ok(addr: &SocketAddr, headers: &HeaderMap) -> bool {
    let Some(host) = loopback_host(addr, headers) else {
        return false;
    };
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        return origin == format!("http://{host}") || origin == format!("https://{host}");
    }
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return site == "same-origin";
    }
    true
}

// Read-only variant for GET pages (e.g. /setup itself, whose HTML embeds
// the token in the pairing QR): same loopback-Host requirement, but a
// direct browser navigation carries Sec-Fetch-Site: none and no Origin,
// which the POST helper would reject.
pub(crate) fn loopback_read_ok(addr: &SocketAddr, headers: &HeaderMap) -> bool {
    let Some(host) = loopback_host(addr, headers) else {
        return false;
    };
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        return origin == format!("http://{host}") || origin == format!("https://{host}");
    }
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return matches!(site, "same-origin" | "none");
    }
    true
}
#[derive(Deserialize)]
pub(crate) struct SetupForm {
    token: String,
    port: u16,
}

#[derive(Deserialize)]
pub(crate) struct ItemForm {
    index: String,
    name: String,
    icon: String,
    // Optional on purpose: the form starts with nothing selected and
    // saving without choosing must produce our own error message.
    kind: Option<String>,
    value: String,
}

#[derive(Deserialize)]
pub(crate) struct IndexForm {
    index: usize,
}

#[derive(Deserialize)]
pub(crate) struct SearchForm {
    // Vacío al añadir; índice al editar (serde default para los presets quick).
    #[serde(default)]
    index: String,
    name: String,
    icon: String,
    url_template: String,
    #[serde(default)]
    results_in_mobile: bool,
}

fn validate_item(form: &ItemForm, custom: &[CustomIcon]) -> Result<Item, String> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN || name.chars().any(char::is_control)
    {
        return Err("El nombre no es válido (1-60 caracteres).".into());
    }
    let icon = form.icon.trim();
    if !icon_is_allowed(icon, custom) {
        return Err("Elige un icono de la lista (o Automático).".into());
    }
    let icon = icon.to_string();
    let value = form.value.trim();
    if value.is_empty()
        || value.chars().count() > MAX_VALUE_LEN
        || value.chars().any(char::is_control)
    {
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
            // Shell metacharacters have no place in a launch command: the
            // value goes to ShellExecute (never a shell), and rejecting
            // them here keeps hand-edited configs honest too.
            if unquoted
                .chars()
                .any(|c| matches!(c, '&' | '|' | '^' | '%' | '"' | '<' | '>') || c.is_control())
            {
                return Err(
                    "El comando contiene caracteres no permitidos (& | ^ % \" < >)."
                        .into(),
                );
            }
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
        return "<p class=\"note\">Sin atajos todavía: añade el primero aquí abajo.</p>".into();
    }
    let total = items.len();
    items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (kind, value) = match (&it.url, &it.cmd) {
                (Some(u), _) => ("Web", u.as_str()),
                (_, Some(c)) => ("Programa", c.as_str()),
                _ => ("—", ""),
            };
            let up_dis = if i == 0 { " disabled" } else { "" };
            let down_dis = if i + 1 >= total { " disabled" } else { "" };
            format!(
                "<div class=\"item-row\"><div class=\"item-info\"><strong>{} {}</strong><span class=\"meta\">{kind}: {}</span></div>\
                 <div class=\"item-actions\"><a href=\"/setup?edit={i}#acceso-form\">Editar</a>\
                 <form method=\"post\" action=\"/setup/item/move\" class=\"move-form\">\
                 <input type=\"hidden\" name=\"index\" value=\"{i}\">\
                 <button type=\"submit\" name=\"dir\" value=\"up\" aria-label=\"Subir\" title=\"Subir\"{up_dis}><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"m18 15-6-6-6 6\"/></svg></button>\
                 <button type=\"submit\" name=\"dir\" value=\"down\" aria-label=\"Bajar\" title=\"Bajar\"{down_dis}><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"m6 9 6 6 6-6\"/></svg></button>\
                 </form>\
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

fn validate_search(form: &SearchForm, custom: &[CustomIcon]) -> Result<SearchTarget, String> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN || name.chars().any(char::is_control)
    {
        return Err("El nombre no es válido (1-60 caracteres).".into());
    }
    let icon = form.icon.trim();
    if !icon_is_allowed(icon, custom) {
        return Err("Elige un icono de la lista (o Automático).".into());
    }
    let tpl = form.url_template.trim();
    if tpl.is_empty() || tpl.chars().count() > MAX_VALUE_LEN || tpl.chars().any(char::is_control) {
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
    let total = searches.len();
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
            let up_dis = if i == 0 { " disabled" } else { "" };
            let down_dis = if i + 1 >= total { " disabled" } else { "" };
            format!(
                "<div class=\"item-row\"><div class=\"item-info\"><strong>{} {}</strong><span class=\"meta\">{mode}: {}</span></div>\
                 <div class=\"item-actions\"><a href=\"/setup?editsearch={i}#buscador-form\">Editar</a>\
                 <form method=\"post\" action=\"/setup/search/move\" class=\"move-form\">\
                 <input type=\"hidden\" name=\"index\" value=\"{i}\">\
                 <button type=\"submit\" name=\"dir\" value=\"up\" aria-label=\"Subir\" title=\"Subir\"{up_dis}><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"m18 15-6-6-6 6\"/></svg></button>\
                 <button type=\"submit\" name=\"dir\" value=\"down\" aria-label=\"Bajar\" title=\"Bajar\"{down_dis}><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"m6 9 6 6 6-6\"/></svg></button>\
                 </form>\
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
    let tls_on = app.tls_enabled.load(Ordering::Relaxed);
    let (scheme, qr_port) = if tls_on {
        (
            "https",
            app.tls_bound_port.load(Ordering::Relaxed),
        )
    } else {
        ("http", app.bound_port.load(Ordering::Relaxed))
    };
    let url = format!("{scheme}://{ip}:{qr_port}/?t={token}");
    let Ok(qr) = qrcode::QrCode::new(&url) else {
        return String::new();
    };
    let art = qr
        .render::<qrcode::render::unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    let badge = if tls_on {
        format!(
            "<p><span class=\"https-badge\"><svg viewBox=\"0 0 24 24\" width=\"13\" height=\"13\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><rect x=\"3\" y=\"11\" width=\"18\" height=\"11\" rx=\"2\"/><path d=\"M7 11V7a5 5 0 0 1 10 0v4\"/></svg>HTTPS activo · puerto {}</span></p>",
            app.tls_bound_port.load(Ordering::Relaxed)
        )
    } else {
        String::new()
    };
    format!(
        "<section class=\"qr\"><h2>QR para el móvil</h2>{badge}<pre>{art}</pre>\
         <p>En el móvil, en la misma Wi-Fi, abre:<br><a href=\"{url}\">{url}</a></p>\
         <button type=\"button\" class=\"copy-url\" id=\"copy-url\">Copiar enlace</button></section>"
    )
}

fn server_info_section(app: &App) -> String {
    format!(
        "<div class=\"server-info\">\
         <p><span>Config:</span> <code>{}</code></p>\
         <p><span>Puerto en escucha:</span> {}</p>\
         <p><span>Iconos cargados:</span> {} en <code>{}</code></p>\
         </div>",
        html_escape(&app.config_path.display().to_string()),
        app.bound_port.load(Ordering::Relaxed),
        app.custom_icons.len(),
        html_escape(&app.icons_dir.display().to_string()),
    )
}

pub(crate) async fn setup_form(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let is_set = token_is_set(&a.token.lock().unwrap());
    let (state, required) = if is_set {
        (
            "Token ya configurado: déjalo vacío para no cambiarlo. Ojo: si escribes uno nuevo, los móviles ya abiertos o con la app instalada dejarán de funcionar hasta abrir el QR nuevo o introducir el nuevo token en el móvil.",
            "",
        )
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
            "Editar atajo".to_string(),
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
            "Añadir atajo".to_string(),
            "Añadir atajo".to_string(),
            String::new(),
        ),
    };
    let editing_search = q
        .get("editsearch")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| a.searches.lock().unwrap().get(i).cloned().map(|s| (i, s)));
    let (
        search_edit_index,
        search_name,
        search_icon_options,
        search_url,
        search_results,
        search_form_title,
        search_submit,
        cancel_search_edit,
    ) = match &editing_search {
        Some((i, s)) => (
            i.to_string(),
            html_escape(&s.name),
            icon_options_html(
                &selected_icon_value(&search_icon_item(s), &a.custom_icons),
                &a.custom_icons,
            ),
            html_escape(&s.url_template),
            if s.results_in_mobile { "true" } else { "false" },
            "Editar buscador".to_string(),
            "Guardar cambios".to_string(),
            "<a class=\"cancel\" href=\"/setup#buscadores\">Cancelar edición</a>".to_string(),
        ),
        None => (
            String::new(),
            String::new(),
            icon_options_html("", &a.custom_icons),
            String::new(),
            "false",
            "Añadir buscador".to_string(),
            "Añadir buscador".to_string(),
            String::new(),
        ),
    };
    // User-controlled values go in last so they can't collide with placeholders.
    let html = include_str!("../web/setup.html")
        .replace("__STATE__", state)
        .replace("__REQUIRED__", required)
        .replace("__SERVER_INFO__", &server_info_section(&a))
        .replace("__QR__", &qr_section(&a))
        .replace("__HTTPS_CONTENT__", &https_section(&a))
        .replace("__PORT__", &a.port.lock().unwrap().to_string())
        .replace(
            "__AUTOSTART_CHECKED__",
            if crate::autostart::is_enabled() {
                "true"
            } else {
                "false"
            },
        )
        .replace(
            "__VOLUME_SYNC_CHECKED__",
            if a.volume_sync.load(Ordering::Relaxed) {
                "true"
            } else {
                "false"
            },
        )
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
        .replace("__SEARCH_EDIT_INDEX__", &search_edit_index)
        .replace("__SEARCH_NAME__", &search_name)
        .replace("__SEARCH_ICON_OPTIONS__", &search_icon_options)
        .replace("__SEARCH_URL__", &search_url)
        .replace("__SEARCH_RESULTS_IN_MOBILE__", &search_results)
        .replace("__SEARCH_FORM_TITLE__", &search_form_title)
        .replace("__SEARCH_SUBMIT__", &search_submit)
        .replace("__CANCEL_SEARCH_EDIT__", &cancel_search_edit)
        .replace("__SEARCHES__", &searches_html(&a))
        .replace("__SEARCH_PRESETS__", &search_presets_html(&a));
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(html),
    )
        .into_response()
}

// Full styled page (same sheets as /setup) so a validation error does not
// drop the user on a bare unstyled page right when they are already lost.
fn error_page(status: StatusCode, msg: &str) -> axum::response::Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Html(format!(
            "<!doctype html><html lang=\"es\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
             <title>Rustmote</title>\
             <link rel=\"stylesheet\" href=\"/assets/tokens.css\">\
             <link rel=\"stylesheet\" href=\"/assets/base.css\">\
             <link rel=\"stylesheet\" href=\"/assets/setup.css\"></head>\
             <body><header class=\"topbar\"><img class=\"brand-icon\" src=\"/assets/rustmote.svg\" alt=\"\" width=\"32\" height=\"32\"><h1>RUSTMOTE</h1></header>\
             <main><h2>No se pudo guardar</h2><p class=\"error-msg\">{}</p>\
             <p><a class=\"back-link\" href=\"/setup#accesos\">Volver a configuración</a></p>\
             </main></body></html>",
            html_escape(msg)
        )),
    )
        .into_response()
}

fn bad_request(msg: &str) -> axum::response::Response {
    error_page(StatusCode::BAD_REQUEST, msg)
}

fn persist_or_500(a: &App, backup: Vec<Item>) -> axum::response::Response {
    match persist_config(a) {
        Ok(()) => {
            let _ = a.events.send("sync");
            Redirect::to("/setup#accesos").into_response()
        }
        Err(_) => {
            *a.items.lock().unwrap() = backup;
            error_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar config.toml junto al programa.",
            )
        }
    }
}

// A browser alone cannot reveal a chosen file's real path, so the
// dialog is opened here, by the server running on this same PC.
pub(crate) async fn pick_exe(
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

pub(crate) async fn item_save(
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
            _ => return bad_request("Ese atajo ya no existe."),
        }
    }
    drop(items);
    persist_or_500(&a, backup)
}

pub(crate) async fn item_delete(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<IndexForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut items = a.items.lock().unwrap();
    if form.index >= items.len() {
        return bad_request("Ese atajo ya no existe.");
    }
    let backup = items.clone();
    items.remove(form.index);
    drop(items);
    persist_or_500(&a, backup)
}

pub(crate) async fn item_quick(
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
            error_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar config.toml junto al programa.",
            )
        }
    }
}

pub(crate) async fn search_save(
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
    let raw_index = form.index.trim();
    if raw_index.is_empty() {
        searches.push(target);
    } else {
        match raw_index.parse::<usize>() {
            Ok(i) if i < searches.len() => searches[i] = target,
            _ => return bad_request("Ese buscador ya no existe."),
        }
    }
    drop(searches);
    persist_searches_or_500(&a, backup)
}

#[derive(Deserialize)]
pub(crate) struct MoveForm {
    index: usize,
    dir: String,
}

pub(crate) async fn item_move(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<MoveForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut items = a.items.lock().unwrap();
    if form.index >= items.len() {
        return bad_request("Ese atajo ya no existe.");
    }
    let backup = items.clone();
    match form.dir.as_str() {
        "up" if form.index > 0 => items.swap(form.index, form.index - 1),
        "down" if form.index + 1 < items.len() => items.swap(form.index, form.index + 1),
        "up" | "down" => {}
        _ => return bad_request("Movimiento no válido."),
    }
    drop(items);
    persist_or_500(&a, backup)
}

pub(crate) async fn search_move(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<MoveForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut searches = a.searches.lock().unwrap();
    if form.index >= searches.len() {
        return bad_request("Ese buscador ya no existe.");
    }
    let backup = searches.clone();
    match form.dir.as_str() {
        "up" if form.index > 0 => searches.swap(form.index, form.index - 1),
        "down" if form.index + 1 < searches.len() => searches.swap(form.index, form.index + 1),
        "up" | "down" => {}
        _ => return bad_request("Movimiento no válido."),
    }
    drop(searches);
    persist_searches_or_500(&a, backup)
}

pub(crate) async fn search_delete(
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

pub(crate) async fn search_quick(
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

pub(crate) async fn setup_save(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<SetupForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if form.port < MIN_PORT {
        return bad_request(&format!("El puerto debe estar entre {MIN_PORT} y 65535."));
    }
    let entered = form.token.trim();
    let token = if entered.is_empty() {
        let current = a.token.lock().unwrap().clone();
        if token_is_set(&current) {
            current
        } else {
            return bad_request(&format!(
                "Elige un token de al menos {MIN_TOKEN_LEN} caracteres."
            ));
        }
    } else if entered.len() >= MIN_TOKEN_LEN
        && entered.len() <= MAX_TOKEN_LEN
        && entered
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        entered.to_string()
    } else {
        return bad_request(&format!(
            "Token no válido: de {MIN_TOKEN_LEN} a {MAX_TOKEN_LEN} caracteres, solo letras, números y . _ -"
        ));
    };

    let saved = Config {
        token: token.clone(),
        port: form.port,
        volume_sync: a.volume_sync.load(Ordering::Relaxed),
        tls_enabled: a.tls_enabled.load(Ordering::Relaxed),
        items: a.items.lock().unwrap().clone(),
        searches: a.searches.lock().unwrap().clone(),
    };
    let text = match toml::to_string(&saved) {
        Ok(t) => t,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if std::fs::write(&a.config_path, text).is_err() {
        return error_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "No se pudo guardar config.toml junto al programa.",
        );
    }
    *a.token.lock().unwrap() = token.clone();
    *a.port.lock().unwrap() = form.port;

    // Como el resto de guardados de /setup: volver a la página, donde el
    // QR y el aviso de reinicio por puerto ya están a la vista.
    Redirect::to("/setup#conexion").into_response()
}

// Catálogo de programas instalados para el buscador de /setup (loopback).
pub(crate) async fn setup_apps(
    State(_a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    match tokio::task::spawn_blocking(crate::programs::catalog).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(crate) struct VolumeSyncForm {
    volume_sync: bool,
}

// Interruptor standalone de sincronización de volumen: aplica al instante
// y se guarda en config.toml sin pasar por el formulario de conexión.
pub(crate) async fn volume_sync_set(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<VolumeSyncForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let previous = a.volume_sync.swap(form.volume_sync, Ordering::Relaxed);
    match persist_config(&a) {
        Ok(()) => StatusCode::OK.into_response(),
        Err(_) => {
            a.volume_sync.store(previous, Ordering::Relaxed);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// Config backup download (loopback only: the file contains the token).
pub(crate) async fn config_export(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    match config_text(&a) {
        Ok(text) => axum::response::Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/toml; charset=utf-8")
            .header(
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"rustmote-config.toml\"",
            )
            .body(axum::body::Body::from(text))
            .unwrap()
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

// Opens the icons/ folder in this PC's file explorer (loopback only), the
// same folder the server loaded custom icons from at startup.
pub(crate) async fn open_icons_dir(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if std::fs::create_dir_all(&a.icons_dir).is_ok() {
        let _ = std::process::Command::new("explorer")
            .arg(&a.icons_dir)
            .spawn();
    }
    Redirect::to("/setup#accesos").into_response()
}

#[derive(Deserialize)]
pub(crate) struct AutostartForm {
    autostart: bool,
}

// Autostart switch: applies at once via the HKCU Run key (see autostart.rs).
pub(crate) async fn autostart_set(
    State(_a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<AutostartForm>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    match crate::autostart::set_enabled(form.autostart) {
        Ok(()) => StatusCode::OK.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

// ── HTTPS (optional local CA, generated in-app; HTTP always stays on) ──

fn https_section(app: &App) -> String {
    let status = crate::tls::tls_status(app);
    let mut html = String::new();
    if status.enabled && status.has_certs {
        html.push_str(&format!(
            "<p><strong>HTTPS activo</strong> en el puerto {}. HTTP sigue funcionando en el {}. Certificado válido para: {}.</p>",
            status.bound_port,
            app.bound_port.load(Ordering::Relaxed),
            html_escape(&status.covered_ips.join(", "))
        ));
        if !status.ip_covered {
            html.push_str(&format!(
                "<p class=\"note\">Ojo: la IP actual del PC es {} y no está en el certificado. Regenera el certificado del servidor (la CA no cambia; el móvil no tiene que reinstalar nada).</p>",
                html_escape(&status.primary_ip)
            ));
        }
        html.push_str(
            "<form method=\"post\" action=\"/setup/https/regenerate\"><button type=\"submit\">Regenerar certificado del servidor</button></form>\
             <form method=\"post\" action=\"/setup/https/deactivate\"><button type=\"submit\">Desactivar HTTPS</button></form>",
        );
    } else if status.enabled {
        html.push_str(
            "<p><strong>HTTPS marcado como activo, pero faltan los certificados.</strong> Pulsa «Activar HTTPS» para generarlos.</p>",
        );
        html.push_str(
            "<form method=\"post\" action=\"/setup/https/activate\"><button type=\"submit\">Generar certificado y activar HTTPS</button></form>",
        );
    } else {
        html.push_str(
            "<p>Sin HTTPS, el navegador marca el mando como «No seguro» y no se puede instalar como aplicación (PWA). Al activar HTTPS se genera una autoridad local (CA) propia de este PC: solo hay que instalar su certificado una vez en el móvil. HTTP seguirá funcionando igual.</p>\
             <form method=\"post\" action=\"/setup/https/activate\"><button type=\"submit\">Activar HTTPS</button></form>",
        );
    }
    if status.has_certs {
        let ca_url = format!(
            "http://{}:{}/setup/https/ca.crt",
            status.primary_ip,
            app.bound_port.load(Ordering::Relaxed)
        );
        let ca_qr = qrcode::QrCode::new(&ca_url)
            .map(|qr| {
                let svg = qr.render::<qrcode::render::svg::Color>().build();
                let svg = svg.split_once("?>").map(|(_, rest)| rest).unwrap_or(&svg);
                format!("<div class=\"ca-qr\">{svg}</div>")
            })
            .unwrap_or_default();
        html.push_str(&format!(
            "<p>En el móvil, abre este enlace para descargar e instalar el certificado:<br><code class=\"ca-url\">{}</code></p>\
             <p><a href=\"/setup/https/ca.crt\" download>Descargar certificado CA (para el móvil)</a> · <button type=\"button\" id=\"copy-ca-url\" class=\"copy-ca\" data-url=\"{}\">Copiar enlace</button></p>\
             {ca_qr}",
            html_escape(&ca_url),
            html_escape(&ca_url),
        ));
    }
    html.push_str(
        "<details><summary>Cómo instalar el certificado en el móvil</summary>\
         <p><strong>Android:</strong> abre el enlace de descarga del certificado en el móvil con Chrome, tócalo y elige <em>Instalar certificado → CA</em> (nombre «Rustmote»). Si no se abre el instalador, descárgalo primero y ábrelo desde Descargas.</p>\
         <p><strong>iPhone:</strong> abre el enlace en Safari y pulsa <em>Instalar</em> en el perfil que aparece; después ve a Ajustes → General → Información → <em>Confianza de certificados</em> y activa Rustmote. Luego Chrome/Safari ya no avisará.</p>\
         <p>Después, abre el enlace HTTPS de la sección Conexión (el QR ya apunta a HTTPS) — sin avisos. En Firefox Android puede no confiar en la CA instalada: usa Chrome para este paso.</p>\
         </details>",
    );
    html
}

pub(crate) async fn https_activate(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ensured = {
        let app = a.clone();
        tokio::task::spawn_blocking(move || crate::tls::ensure_certs(&app, false)).await
    };
    if let Err(e) = ensured.map_err(|e| e.to_string()).and_then(|r| r) {
        return error_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("No se pudo generar el certificado: {e}"),
        );
    }
    a.tls_enabled.store(true, Ordering::Relaxed);
    match persist_config(&a) {
        Ok(()) => {
            let _ = a.control.send(ControlCommand::RefreshListeners);
            Redirect::to("/setup#https").into_response()
        }
        Err(_) => {
            a.tls_enabled.store(false, Ordering::Relaxed);
            error_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar la configuración.",
            )
        }
    }
}

pub(crate) async fn https_deactivate(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    a.tls_enabled.store(false, Ordering::Relaxed);
    match persist_config(&a) {
        Ok(()) => {
            let _ = a.control.send(ControlCommand::RefreshListeners);
            Redirect::to("/setup#https").into_response()
        }
        Err(_) => {
            a.tls_enabled.store(true, Ordering::Relaxed);
            error_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo guardar la configuración.",
            )
        }
    }
}

pub(crate) async fn https_regenerate(
    State(a): State<Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ensured = {
        let app = a.clone();
        tokio::task::spawn_blocking(move || crate::tls::ensure_certs(&app, true)).await
    };
    match ensured.map_err(|e| e.to_string()).and_then(|r| r) {
        Ok(_) => {
            let _ = a.control.send(ControlCommand::RefreshListeners);
            Redirect::to("/setup#https").into_response()
        }
        Err(e) => error_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("No se pudo regenerar el certificado: {e}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_form(kind: Option<&str>, value: &str) -> ItemForm {
        ItemForm {
            index: String::new(),
            name: "Test".into(),
            icon: String::new(),
            kind: kind.map(Into::into),
            value: value.into(),
        }
    }

    fn search_form(url_template: &str) -> SearchForm {
        SearchForm {
            index: String::new(),
            name: "Test".into(),
            icon: String::new(),
            url_template: url_template.into(),
            results_in_mobile: false,
        }
    }

    #[test]
    fn csrf_guard_allows_same_origin_and_browserless_clients() {
        let addr: SocketAddr = "127.0.0.1:1234".parse().unwrap();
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
        // Legitimate /setup form (same-origin Origin + loopback Host)
        assert!(loopback_csrf_ok(
            &addr,
            &headers(&[
                ("host", "127.0.0.1:48173"),
                ("origin", "http://127.0.0.1:48173"),
            ])
        ));
        // Our own --send client: Host only, no browser headers
        assert!(loopback_csrf_ok(
            &addr,
            &headers(&[("host", "127.0.0.1:48173")])
        ));
        // Cross-site POST: attacker Origin
        assert!(!loopback_csrf_ok(
            &addr,
            &headers(&[
                ("host", "127.0.0.1:48173"),
                ("origin", "https://evil.example"),
            ])
        ));
        // DNS rebinding: Host is the attacker's domain
        assert!(!loopback_csrf_ok(
            &addr,
            &headers(&[
                ("host", "evil.example:48173"),
                ("origin", "http://evil.example:48173"),
            ])
        ));
        // Non-loopback peer never passes
        let remote: SocketAddr = "192.168.1.50:1234".parse().unwrap();
        assert!(!loopback_csrf_ok(
            &remote,
            &headers(&[("host", "127.0.0.1:48173")])
        ));
    }

    #[test]
    fn read_guard_allows_direct_navigation_but_not_rebinding() {
        let addr: SocketAddr = "127.0.0.1:1234".parse().unwrap();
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
        // Address-bar navigation to /setup: no Origin, Sec-Fetch-Site: none
        assert!(loopback_read_ok(
            &addr,
            &headers(&[
                ("host", "127.0.0.1:48173"),
                ("sec-fetch-site", "none"),
            ])
        ));
        // Same-origin fetch (e.g. /setup/apps from the page itself)
        assert!(loopback_read_ok(
            &addr,
            &headers(&[
                ("host", "localhost:48173"),
                ("origin", "http://localhost:48173"),
                ("sec-fetch-site", "same-origin"),
            ])
        ));
        // DNS rebinding: attacker domain as Host
        assert!(!loopback_read_ok(
            &addr,
            &headers(&[
                ("host", "evil.example:48173"),
                ("sec-fetch-site", "none"),
            ])
        ));
        // Cross-site fetch from a loopback URL typed by another origin
        assert!(!loopback_read_ok(
            &addr,
            &headers(&[
                ("host", "127.0.0.1:48173"),
                ("origin", "https://evil.example"),
            ])
        ));
    }

    #[test]
    fn validate_item_accepts_https_url() {
        let item = validate_item(&item_form(Some("url"), "https://example.com"), &[]).unwrap();
        assert_eq!(item.url.as_deref(), Some("https://example.com"));
        assert!(item.cmd.is_none());
    }

    #[test]
    fn validate_item_rejects_non_web_scheme_for_urls() {
        assert!(validate_item(&item_form(Some("url"), "ftp://example.com"), &[]).is_err());
        assert!(validate_item(&item_form(Some("url"), "steam://open/main"), &[]).is_ok());
    }

    #[test]
    fn validate_item_strips_quotes_from_cmd_paths() {
        let item = validate_item(&item_form(Some("cmd"), "\"C:\\Apps\\app.exe\""), &[]).unwrap();
        assert_eq!(item.cmd.as_deref(), Some("C:\\Apps\\app.exe"));
    }

    #[test]
    fn validate_item_rejects_missing_kind_and_unknown_icon() {
        assert!(validate_item(&item_form(None, "https://example.com"), &[]).is_err());
        let mut form = item_form(Some("url"), "https://example.com");
        form.icon = "not-a-real-icon".into();
        assert!(validate_item(&form, &[]).is_err());
    }

    #[test]
    fn validate_search_requires_placeholder() {
        assert!(validate_search(&search_form("https://example.com/s"), &[]).is_err());
        assert!(validate_search(&search_form("https://example.com/s?q={q}"), &[]).is_ok());
        assert!(validate_search(&search_form("https://example.com/@{slug}"), &[]).is_ok());
    }

    #[test]
    fn validate_search_forces_mobile_results_for_youtube_search() {
        let target = validate_search(
            &search_form("https://www.youtube.com/results?search_query={q}"),
            &[],
        )
        .unwrap();
        assert!(target.results_in_mobile);
    }
}
