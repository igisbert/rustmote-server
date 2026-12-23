use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU16}},
    time::SystemTime,
};

use crate::config::{Item, SearchTarget};
use crate::constants::PLACEHOLDER_TOKEN_PREFIX;
use crate::icons::CustomIcon;

pub(crate) enum ControlCommand {
    RefreshListeners,
}

pub(crate) struct App {
    // Mutable so the local setup page can add/edit/remove launchers live.
    pub(crate) items: Mutex<Vec<Item>>,
    // Quick-search platforms shown in the mobile Accesos screen.
    pub(crate) searches: Mutex<Vec<SearchTarget>>,
    // User-supplied SVGs from the icons/ folder, loaded at startup.
    // Every launcher icon is one of these files (e.g. hbomax.svg).
    pub(crate) custom_icons: Vec<CustomIcon>,
    // Mutable so the local setup page can change the token without a restart.
    pub(crate) token: Mutex<String>,
    pub(crate) port: Mutex<u16>,
    pub(crate) bound_port: u16,
    pub(crate) config_path: PathBuf,
    pub(crate) icons_dir: PathBuf,
    pub(crate) enigo: Mutex<enigo::Enigo>,
    // True while the left button is locked down by the drag toggle.
    pub(crate) drag_held: Mutex<bool>,
    // Instant (epoch) of a shutdown scheduled through the API, if any.
    pub(crate) shutdown_at: Mutex<Option<SystemTime>>,
    // Polling de volumen activo, configurable en /setup sin reiniciar.
    pub(crate) volume_sync: Arc<AtomicBool>,
    // HTTPS listener on (applied by restarting listeners via ControlCommand).
    pub(crate) tls_enabled: Arc<AtomicBool>,
    pub(crate) tls_port: u16,
    // Port actually bound by the TLS listener (may differ from tls_port if
    // the derived port was taken and the next free one was used).
    pub(crate) tls_bound_port: AtomicU16,
    pub(crate) control: tokio::sync::mpsc::UnboundedSender<ControlCommand>,
    pub(crate) http: reqwest::Client,
    pub(crate) events: tokio::sync::broadcast::Sender<&'static str>,
    // Dynamic messages (file offers) pushed to connected mobile clients.
    pub(crate) file_offers: tokio::sync::broadcast::Sender<String>,
    // PC->mobile transfer sessions: id -> stored file paths (until expiry).
    pub(crate) sent_files: Mutex<HashMap<String, Vec<PathBuf>>>,
}

pub(crate) fn token_is_set(token: &str) -> bool {
    !token.is_empty() && !token.starts_with(PLACEHOLDER_TOKEN_PREFIX)
}

pub(crate) fn ok(app: &App, q: &HashMap<String, String>) -> bool {
    let token = app.token.lock().unwrap();
    token_is_set(&token) && q.get("t") == Some(&*token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_set_rejects_empty_and_placeholder() {
        assert!(!token_is_set(""));
        assert!(!token_is_set("pon-aqui-un-token-largo-y-aleatorio"));
        assert!(token_is_set("s3cret"));
    }
}
