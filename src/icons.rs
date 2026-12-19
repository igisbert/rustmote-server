use std::path::PathBuf;

use crate::config::Item;

pub(crate) struct CustomIcon {
    pub(crate) key: String,
    // The whole <svg>…</svg> from the file, verbatim: its root carries
    // the fill/stroke that give the icon its color.
    pub(crate) svg: String,
}
pub(crate) fn normalize_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub(crate) fn custom_key_for(item: &Item, custom: &[CustomIcon]) -> Option<String> {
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

pub(crate) fn resolve_icon_key(item: &Item, custom: &[CustomIcon]) -> String {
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

pub(crate) fn icon_svg(item: &Item, custom: &[CustomIcon]) -> String {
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

pub(crate) fn icon_is_allowed(icon: &str, custom: &[CustomIcon]) -> bool {
    icon.is_empty()
        || matches!(icon, "generic-web" | "generic-app")
        || custom.iter().any(|c| c.key == icon)
}

pub(crate) fn selected_icon_value(item: &Item, custom: &[CustomIcon]) -> String {
    let raw = item.icon.trim();
    if icon_is_allowed(raw, custom) && !raw.is_empty() {
        return raw.to_string();
    }
    if let Some(key) = custom_key_for(item, custom) {
        return key;
    }
    String::new()
}

pub(crate) fn icon_options_html(selected: &str, custom: &[CustomIcon]) -> String {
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

pub(crate) fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
// User icon files live in an icons/ folder (next to the .exe for a
// released build, project root during `cargo run` — same rule as config).
// Drop {key}.svg files there, restart, and they appear in /setup.
pub(crate) fn load_custom_icons() -> Vec<CustomIcon> {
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
#[cfg(test)]
mod tests {
    use super::*;

    fn custom(key: &str) -> CustomIcon {
        CustomIcon {
            key: key.into(),
            svg: "<svg></svg>".into(),
        }
    }

    fn item(name: &str, icon: &str, url: Option<&str>) -> Item {
        Item {
            name: name.into(),
            icon: icon.into(),
            url: url.map(Into::into),
            cmd: None,
        }
    }

    #[test]
    fn normalize_key_keeps_only_lowercase_alphanumerics() {
        assert_eq!(normalize_key(" HBO-Max! "), "hbomax");
        assert_eq!(normalize_key(""), "");
    }

    #[test]
    fn resolve_icon_key_prefers_explicit_custom_key() {
        let custom = vec![custom("hbomax")];
        assert_eq!(
            resolve_icon_key(&item("Whatever", "hbomax", None), &custom),
            "hbomax"
        );
    }

    #[test]
    fn resolve_icon_key_falls_back_to_generic_by_kind() {
        assert_eq!(
            resolve_icon_key(&item("X", "", Some("https://example.com")), &[]),
            "generic-web"
        );
        assert_eq!(resolve_icon_key(&item("X", "", None), &[]), "generic-app");
    }

    #[test]
    fn icon_is_allowed_accepts_known_keys_only() {
        let custom = vec![custom("youtube")];
        assert!(icon_is_allowed("", &custom));
        assert!(icon_is_allowed("generic-web", &custom));
        assert!(icon_is_allowed("youtube", &custom));
        assert!(!icon_is_allowed("../evil", &custom));
    }

    #[test]
    fn html_escape_escapes_all_special_chars() {
        assert_eq!(
            html_escape("<a & \"b\" 'c'>"),
            "&lt;a &amp; &quot;b&quot; &#39;c&#39;&gt;"
        );
    }
}
