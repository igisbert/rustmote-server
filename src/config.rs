use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MESSAGEBOX_STYLE, MessageBoxW},
    core::PCWSTR,
};

use crate::constants::DEFAULT_PORT;
use crate::state::App;

#[derive(Deserialize, Serialize, Clone)]
pub(crate) struct Item {
    pub(crate) name: String,
    pub(crate) icon: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cmd: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(crate) struct SearchTarget {
    pub(crate) name: String,
    pub(crate) icon: String,
    pub(crate) url_template: String,
    #[serde(default)]
    pub(crate) results_in_mobile: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Config {
    pub(crate) token: String,
    pub(crate) port: u16,
    #[serde(default = "default_true")]
    pub(crate) volume_sync: bool,
    #[serde(default)]
    pub(crate) tls_enabled: bool,
    pub(crate) items: Vec<Item>,
    #[serde(default = "default_searches")]
    pub(crate) searches: Vec<SearchTarget>,
}
fn default_true() -> bool {
    true
}

pub(crate) fn config_text(app: &App) -> Result<String, String> {
    let cfg = Config {
        token: app.token.lock().unwrap().clone(),
        port: app.port.lock().unwrap().clone(),
        volume_sync: app.volume_sync.load(std::sync::atomic::Ordering::Relaxed),
        tls_enabled: app.tls_enabled.load(std::sync::atomic::Ordering::Relaxed),
        items: app.items.lock().unwrap().clone(),
        searches: app.searches.lock().unwrap().clone(),
    };
    toml::to_string(&cfg).map_err(|e| e.to_string())
}

pub(crate) fn persist_config(app: &App) -> Result<(), String> {
    let text = config_text(app)?;
    if let Some(parent) = app.config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&app.config_path, text).map_err(|e| e.to_string())
}
pub(crate) fn default_searches() -> Vec<SearchTarget> {
    vec![
        SearchTarget {
            name: "YouTube".into(),
            icon: "youtube".into(),
            url_template: "https://www.youtube.com/results?search_query={q}".into(),
            results_in_mobile: true,
        },
        SearchTarget {
            name: "Prime Video".into(),
            icon: "amazon-prime-video".into(),
            url_template: "https://www.primevideo.com/search/ref=atv_nb_sr?phrase={q}".into(),
            results_in_mobile: false,
        },
    ]
}
pub(crate) fn default_items() -> Vec<Item> {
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

// Final install folder: %USERPROFILE%\.rustmote holds the released build's
// config.toml and icons/. During development the project-root copies found
// next to the exe / in the working directory still win over a fresh folder,
// so `cargo run` keeps using the repo's config.toml.
pub(crate) fn home_data_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|home| home.join(".rustmote"))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

fn warn_box(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let style: MESSAGEBOX_STYLE = MB_OK | MB_ICONWARNING;
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            windows::core::w!("Rustmote"),
            style,
        );
    }
}

pub(crate) fn load_config() -> (Config, PathBuf) {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = home_data_dir() {
        candidates.push(home.join("config.toml"));
    }
    if let Some(exe) = exe_dir() {
        candidates.push(exe.join("config.toml"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("config.toml"));
    }
    for path in &candidates {
        if path.exists() {
            let parsed = std::fs::read_to_string(path)
                .ok()
                .and_then(|text| toml::from_str::<Config>(&text).ok());
            match parsed {
                Some(cfg) => return (cfg, path.clone()),
                None => {
                    // Corrupt/hand-edited config must not take the whole app
                    // down (invisible in release builds): keep one backup
                    // (never overwrite an existing one) and warn visibly,
                    // then fall through to the next candidate / defaults.
                    eprintln!("warning: ignoring unreadable config {}", path.display());
                    let backup = path.with_extension("toml.bak");
                    let backup_note = if backup.exists() {
                        "Se conserva la copia de seguridad anterior."
                    } else if std::fs::copy(path, &backup).is_ok() {
                        "Se ha guardado una copia de seguridad (.bak)."
                    } else {
                        "No se pudo guardar copia de seguridad."
                    };
                    warn_box(&format!(
                        "La configuración en\n{}\nno se pudo leer.\n\n{backup_note}\nRustmote seguirá con valores por defecto.",
                        path.display()
                    ));
                }
            }
        }
    }
    // First run anywhere: create the install folder and keep settings there.
    let path = home_data_dir()
        .map(|home| {
            let _ = std::fs::create_dir_all(&home);
            home.join("config.toml")
        })
        .or_else(|| candidates.last().cloned())
        .unwrap_or_else(|| PathBuf::from("config.toml"));
    (
        Config {
            token: String::new(),
            port: DEFAULT_PORT,
            volume_sync: true,
            tls_enabled: false,
            items: default_items(),
            searches: default_searches(),
        },
        path,
    )
}

// One resolver for the icons/ folder, shared by startup loading and the
// /setup "open folder" button: the data dir's icons/ first, then the
// exe's / cwd's icons/ (development), else the data dir's (to be created).
pub(crate) fn resolve_icons_dir(data_dir: &Path) -> PathBuf {
    let mut candidates = vec![data_dir.join("icons")];
    if let Some(exe) = exe_dir() {
        candidates.push(exe.join("icons"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("icons"));
    }
    candidates
        .iter()
        .find(|d| d.is_dir())
        .cloned()
        .unwrap_or_else(|| data_dir.join("icons"))
}

pub(crate) fn search_icon_item(s: &SearchTarget) -> Item {
    Item {
        name: s.name.clone(),
        icon: s.icon.clone(),
        url: Some(s.url_template.clone()),
        cmd: None,
    }
}
