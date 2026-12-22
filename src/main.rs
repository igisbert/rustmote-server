use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    routing::{get, post},
};
use enigo::{Enigo, Settings};

mod api;
mod audio;
mod bluetooth;
mod config;
mod constants;
mod icons;
mod input;
mod presets;
mod programs;
mod screen;
mod search;
mod setup;
mod state;
mod web;

use api::{
    audio_set_default, audio_set_volume, audio_state, bluetooth_set, bluetooth_state, index,
    item_icon, items, power_schedule_cancel, power_schedule_get, power_schedule_set, search_exec,
    searches_list,
};
use config::load_config;
use constants::EVENTS_CHANNEL_CAPACITY;
use icons::load_custom_icons;
use input::ws;
use screen::screen_stream;
use setup::{
    item_delete, item_move, item_quick, item_save, pick_exe, search_delete, search_move,
    search_quick, search_save, setup_apps, setup_form, setup_save, volume_sync_set,
};
use state::App;

#[tokio::main]
async fn main() {
    let (cfg, config_path) = load_config();
    let port = cfg.port;
    let custom_icons = load_custom_icons();
    if !custom_icons.is_empty() {
        let keys: Vec<&str> = custom_icons.iter().map(|c| c.key.as_str()).collect();
        println!("Iconos propios cargados (icons/): {}", keys.join(", "));
    }
    let (events, _) = tokio::sync::broadcast::channel(EVENTS_CHANNEL_CAPACITY);
    let app = Arc::new(App {
        items: Mutex::new(cfg.items),
        searches: Mutex::new(cfg.searches),
        custom_icons,
        token: Mutex::new(cfg.token),
        port: Mutex::new(port),
        bound_port: port,
        config_path,
        enigo: Mutex::new(Enigo::new(&Settings::default()).unwrap()),
        drag_held: Mutex::new(false),
        shutdown_at: Mutex::new(None),
        volume_sync: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(cfg.volume_sync)),
        http: reqwest::Client::new(),
        events,
    });

    bluetooth::watch(app.events.clone());
    audio::watch_volume(app.events.clone(), app.volume_sync.clone());

    // Local setup page: only reachable from this PC (loopback), where the
    // owner picks the token and scans the QR shown on that same page.
    // The terminal never prints the QR: when this runs from the system
    // tray there is no terminal to look at.
    println!("Configuración en este PC: http://127.0.0.1:{port}/setup");

    let router = Router::new()
        .route("/", get(index))
        .route("/setup", get(setup_form).post(setup_save))
        .route("/setup/volume-sync", post(volume_sync_set))
        .route("/setup/item", post(item_save))
        .route("/setup/item/delete", post(item_delete))
        .route("/setup/item/quick", post(item_quick))
        .route("/setup/item/move", post(item_move))
        .route("/setup/search", post(search_save))
        .route("/setup/search/delete", post(search_delete))
        .route("/setup/search/quick", post(search_quick))
        .route("/setup/search/move", post(search_move))
        .route("/setup/pick-exe", post(pick_exe))
        .route("/setup/apps", get(setup_apps))
        .route("/api/items", get(items))
        .route("/api/item-icon", get(item_icon))
        .route("/api/searches", get(searches_list))
        .route("/api/search", get(search_exec))
        .route("/api/screen", get(screen_stream))
        .route("/api/audio", get(audio_state))
        .route("/api/audio/default", post(audio_set_default))
        .route("/api/audio/volume", post(audio_set_volume))
        .route("/api/bluetooth", get(bluetooth_state).post(bluetooth_set))
        .route(
            "/api/power/schedule",
            get(power_schedule_get).post(power_schedule_set),
        )
        .route("/api/power/cancel", post(power_schedule_cancel))
        .route("/ws", get(ws))
        .route("/assets/tokens.css", get(web::tokens_css))
        .route("/assets/base.css", get(web::base_css))
        .route("/assets/index.css", get(web::index_css))
        .route("/assets/setup.css", get(web::setup_css))
        .route("/assets/js/setup.js", get(web::setup_js))
        .route("/assets/js/connection.js", get(web::connection_js))
        .route("/assets/js/screen.js", get(web::screen_js))
        .route("/assets/js/touchpad.js", get(web::touchpad_js))
        .route("/assets/js/apps.js", get(web::apps_js))
        .route("/assets/js/control.js", get(web::control_js))
        .route("/assets/js/index.js", get(web::index_js))
        .route("/assets/js/settings.js", get(web::settings_js))
        .route("/assets/js/media.js", get(web::media_js))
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
