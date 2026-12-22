use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    pub(crate) items: Vec<Item>,
    #[serde(default = "default_searches")]
    pub(crate) searches: Vec<SearchTarget>,
}
fn default_true() -> bool {
    true
}

pub(crate) fn persist_config(app: &App) -> Result<(), String> {
    let cfg = Config {
        token: app.token.lock().unwrap().clone(),
        port: app.port.lock().unwrap().clone(),
        volume_sync: app.volume_sync.load(std::sync::atomic::Ordering::Relaxed),
        items: app.items.lock().unwrap().clone(),
        searches: app.searches.lock().unwrap().clone(),
    };
    let text = toml::to_string(&cfg).map_err(|e| e.to_string())?;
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
            name: "Amazon Prime Video".into(),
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

// The config file lives next to the .exe when there is one (so a released
// exe keeps its settings beside it); during `cargo run` the project-root
// config.toml is found via the working directory.
pub(crate) fn load_config() -> (Config, PathBuf) {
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
            volume_sync: true,
            items: default_items(),
            searches: default_searches(),
        },
        path,
    )
}

pub(crate) fn search_icon_item(s: &SearchTarget) -> Item {
    Item {
        name: s.name.clone(),
        icon: s.icon.clone(),
        url: Some(s.url_template.clone()),
        cmd: None,
    }
}
