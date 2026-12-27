// Release builds run from the system tray (double-click / autostart) with
// no console window; debug builds keep it for println! debugging.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    response::IntoResponse,
    routing::{get, post},
};
use enigo::{Enigo, Settings};

mod api;
mod audio;
mod autostart;
mod bluetooth;
mod config;
mod constants;
mod files;
mod icons;
mod input;
mod presets;
mod programs;
mod screen;
mod search;
mod setup;
mod state;
mod tls;
mod tray;
mod web;

use api::{
    audio_set_default, audio_set_volume, audio_state, bluetooth_set, bluetooth_state, index,
    item_icon, items, manifest, power_schedule_cancel, power_schedule_get, power_schedule_set,
    search_exec, searches_list,
};
use config::{load_config, resolve_icons_dir};
use constants::EVENTS_CHANNEL_CAPACITY;
use icons::load_custom_icons;
use input::ws;
use screen::{screen_info, screen_stream};
use setup::{
    autostart_set, config_export, https_activate, https_deactivate, https_regenerate,
    item_delete, item_move, item_quick, item_save, open_icons_dir, pick_exe, search_delete,
    search_move, search_quick, search_save, setup_apps, setup_form, setup_save, volume_sync_set,
};
use state::App;

#[tokio::main]
async fn main() {
    // Explorer "Send to" helper: rustmote.exe --send <file> uploads that one
    // file to the running tray server and exits (no second tray/server).
    let mut args = std::env::args_os().skip(1);
    if args.next().map(|a| a == "--send").unwrap_or(false) {
        let rest: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
        if let Some(path) = files::pick_send_path(&rest) {
            files::send_one_from_explorer(path).await;
        }
        return;
    }

    let (cfg, config_path) = load_config();
    let port = cfg.port;
    let data_dir = config_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let icons_dir = resolve_icons_dir(&data_dir);
    let custom_icons = load_custom_icons(&icons_dir);
    if !custom_icons.is_empty() {
        let keys: Vec<&str> = custom_icons.iter().map(|c| c.key.as_str()).collect();
        println!("Iconos propios cargados (icons/): {}", keys.join(", "));
    }
    let (events, _) = tokio::sync::broadcast::channel(EVENTS_CHANNEL_CAPACITY);
    let (file_offers, _) = tokio::sync::broadcast::channel(16);
    let (control_tx, mut control_rx) = tokio::sync::mpsc::unbounded_channel::<state::ControlCommand>();
    let tls_port = tls::tls_port_for(port);
    // No panic in release (no console to see it): explain and exit clean.
    let enigo = match Enigo::new(&Settings::default()) {
        Ok(e) => e,
        Err(err) => {
            files::notify(
                &format!("No se pudo iniciar el control del ratón y el teclado:\n{err}\n\nRustmote se cerrará."),
                true,
            );
            return;
        }
    };
    let app = Arc::new(App {
        items: Mutex::new(cfg.items),
        searches: Mutex::new(cfg.searches),
        custom_icons,
        token: Mutex::new(cfg.token),
        port: Mutex::new(port),
        bound_port: std::sync::atomic::AtomicU16::new(port),
        config_path,
        icons_dir,
        enigo: Mutex::new(enigo),
        drag_held: Mutex::new(false),
        shutdown_at: Mutex::new(None),
        volume_sync: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(cfg.volume_sync)),
        tls_enabled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(cfg.tls_enabled)),
        tls_bound_port: std::sync::atomic::AtomicU16::new(tls_port),
        control: control_tx,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new()),
        events,
        file_offers,
        sent_files: Mutex::new(std::collections::HashMap::new()),
    });

    files::cleanup_stale_transfers(&app).await;

    bluetooth::watch(app.events.clone());
    audio::watch_volume(app.events.clone(), app.volume_sync.clone());

    // Local setup page: only reachable from this PC (loopback), where the
    // owner picks the token and scans the QR shown on that same page.
    // The terminal never prints the QR: when this runs from the system
    // tray there is no terminal to look at.
    println!("Configuración en este PC: http://127.0.0.1:{port}/setup");

    // System tray owns the lifecycle from here: it can start/stop the HTTP
    // server and quit the process, while this loop drives those actions.
    let (tray_tx, mut tray_rx) = tokio::sync::mpsc::unbounded_channel::<tray::TrayCommand>();
    let server_running = Arc::new(AtomicBool::new(false));
    let tray_running = server_running.clone();
    tokio::task::spawn_blocking(move || tray::run(tray_tx, tray_running));

    let mut server = start_server(app.clone(), *app.port.lock().unwrap()).await;
    server_running.store(server.is_some(), Ordering::Relaxed);

    loop {
        tokio::select! {
            maybe_cmd = tray_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    tray::TrayCommand::OpenSetup => {
                        if server.is_none() {
                            server = start_server(app.clone(), *app.port.lock().unwrap()).await;
                            server_running.store(server.is_some(), Ordering::Relaxed);
                        }
                        let _ = open::that(format!(
                            "http://127.0.0.1:{}/setup",
                            app.port.lock().unwrap()
                        ));
                    }
                    tray::TrayCommand::OpenFiles => {
                        if server.is_none() {
                            server = start_server(app.clone(), *app.port.lock().unwrap()).await;
                            server_running.store(server.is_some(), Ordering::Relaxed);
                        }
                        let _ = open::that(format!(
                            "http://127.0.0.1:{}/setup#archivos",
                            app.port.lock().unwrap()
                        ));
                    }
                    tray::TrayCommand::ToggleServer => {
                        if let Some(handle) = server.take() {
                            stop_server(handle).await;
                            server_running.store(false, Ordering::Relaxed);
                        } else {
                            server = start_server(app.clone(), *app.port.lock().unwrap()).await;
                            server_running.store(server.is_some(), Ordering::Relaxed);
                        }
                    }
                    tray::TrayCommand::Exit => {
                        if let Some(handle) = server.take() {
                            stop_server(handle).await;
                        }
                        server_running.store(false, Ordering::Relaxed);
                        break;
                    }
                }
            }
            ctrl = control_rx.recv() => {
                // In-process listener refresh (HTTPS on/off/regenerate):
                // only meaningful while the server is meant to be running.
                if matches!(ctrl, Some(state::ControlCommand::RefreshListeners)) && server.is_some() {
                    if let Some(handle) = server.take() {
                        stop_server(handle).await;
                    }
                    server = start_server(app.clone(), *app.port.lock().unwrap()).await;
                    server_running.store(server.is_some(), Ordering::Relaxed);
                }
            }
        }
    }
}

struct ServerHandle {
    shutdown: tokio::sync::watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<std::io::Result<()>>>,
}

async fn start_server(app: Arc<App>, port: u16) -> Option<ServerHandle> {
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    // Bind HTTP first and *report* failure visibly: a silently dead
    // listener behind a tray icon that says "running" is the worst state.
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
        Ok(l) => l,
        Err(e) => {
            files::notify(
                &format!(
                    "No se pudo abrir el puerto HTTP {port}:\n{e}\n\nPuede que ya esté en uso. El servidor no ha arrancado."
                ),
                true,
            );
            return None;
        }
    };
    app.bound_port.store(port, Ordering::Relaxed);

    let mut rx_http = shutdown_rx.clone();
    let http_router = build_router(app.clone(), false);
    let mut tasks = vec![tokio::spawn(async move {
        axum::serve(
            listener,
            http_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = rx_http.wait_for(|v| *v).await;
        })
        .await
    })];

    if app.tls_enabled.load(Ordering::Relaxed) {
        let ensured = {
            let app2 = app.clone();
            tokio::task::spawn_blocking(move || tls::ensure_certs(&app2, false)).await
        };
        if matches!(ensured, Ok(Ok(_))) && tls::has_certs(&app) {
            match tls::find_tls_listener(tls::tls_port_for(port)) {
                Some((tls_port, tls_listener)) => {
                    let (cert, key) = tls::cert_paths(&app);
                    match axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await {
                        Ok(config) => {
                            app.tls_bound_port.store(tls_port, Ordering::Relaxed);
                            let tls_router = build_router(app.clone(), true);
                            let mut rx_tls = shutdown_rx.clone();
                            tasks.push(tokio::spawn(async move {
                                let shutdown_handle = axum_server::Handle::new();
                                let server =
                                    axum_server::tls_rustls::from_tcp_rustls(tls_listener, config)
                                        .handle(shutdown_handle.clone());
                                tokio::spawn(async move {
                                    let _ = rx_tls.wait_for(|v| *v).await;
                                    shutdown_handle.graceful_shutdown(Some(Duration::from_secs(3)));
                                });
                                server
                                    .serve(
                                        tls_router
                                            .into_make_service_with_connect_info::<SocketAddr>(),
                                    )
                                    .await
                            }));
                        }
                        Err(e) => {
                            files::notify(
                                &format!("HTTPS no arrancó (certificado inválido):\n{e}\n\nEl HTTP sigue funcionando."),
                                true,
                            );
                        }
                    }
                }
                None => {
                    files::notify(
                        "HTTPS está activado, pero no se encontró ningún puerto libre cerca del configurado.\nEl HTTP sigue funcionando.",
                        true,
                    );
                }
            }
        } else {
            files::notify(
                "HTTPS está activado, pero no se pudieron preparar los certificados.\nEl HTTP sigue funcionando.",
                true,
            );
        }
    }

    Some(ServerHandle {
        shutdown: shutdown_tx,
        tasks,
    })
}

async fn stop_server(handle: ServerHandle) {
    let _ = handle.shutdown.send(true);
    for mut join in handle.tasks {
        // Graceful shutdown waits on open streams (e.g. screen MJPEG); do
        // not let a toggle from the tray hang forever on one.
        if tokio::time::timeout(std::time::Duration::from_secs(3), &mut join)
            .await
            .is_err()
        {
            join.abort();
        }
    }
}

// CSRF guard for state-changing loopback endpoints (see setup.rs).
// Browsers always send Origin/Sec-Fetch-Site on POSTs; our own --send
// client sends neither and passes on its loopback Host alone.
fn csrf_guarded(method: &axum::http::Method, path: &str) -> bool {
    // The CA certificate is public by design and downloaded from the LAN
    // by phones that are not loopback peers: never guard it.
    if path == "/setup/https/ca.crt" {
        return false;
    }
    (method == axum::http::Method::POST
        && (path == "/setup" || path.starts_with("/setup/") || path.starts_with("/api/files/send/")))
        || (method == axum::http::Method::GET
            && (path == "/setup" || path.starts_with("/setup/")))
}

async fn csrf_guard(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if !csrf_guarded(req.method(), req.uri().path()) {
        return next.run(req).await;
    }
    let is_get = req.method() == axum::http::Method::GET;
    let addr = req
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let ok = match addr {
        Some(addr) if is_get => setup::loopback_read_ok(&addr, req.headers()),
        Some(addr) => setup::loopback_csrf_ok(&addr, req.headers()),
        None => false,
    };
    if ok {
        next.run(req).await
    } else {
        axum::http::StatusCode::FORBIDDEN.into_response()
    }
}

fn build_router(app: Arc<App>, https: bool) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(web::service_worker))
        .route("/assets/icons/icon-192.png", get(web::icon_192))
        .route("/assets/icons/icon-512.png", get(web::icon_512))
        .route(
            "/assets/icons/icon-maskable-512.png",
            get(web::icon_maskable_512),
        )
        .route(
            "/assets/icons/apple-touch-icon.png",
            get(web::apple_touch_icon),
        )
        .route("/setup", get(setup_form).post(setup_save))
        .route("/setup/volume-sync", post(volume_sync_set))
        .route("/setup/autostart", post(autostart_set))
        .route("/setup/export", get(config_export))
        .route("/setup/open-icons", post(open_icons_dir))
        .route("/setup/https/activate", post(https_activate))
        .route("/setup/https/deactivate", post(https_deactivate))
        .route("/setup/https/regenerate", post(https_regenerate))
        .route("/setup/https/ca.crt", get(tls::ca_download))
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
        .route("/api/screen-info", get(screen_info))
        .route("/api/files/receive", post(files::receive_file))
        .route("/api/files/send/sessions", post(files::send_session_create))
        .route(
            "/api/files/send/sessions/:id/files",
            post(files::send_session_append),
        )
        .route(
            "/api/files/send/sessions/:id/commit",
            post(files::send_session_commit),
        )
        .route("/api/files/:id/:index", get(files::send_file_download))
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
        .route("/assets/rustmote.svg", get(web::rustmote_svg))
        .route("/assets/js/setup.js", get(web::setup_js))
        .route("/assets/js/connection.js", get(web::connection_js))
        .route("/assets/js/screen.js", get(web::screen_js))
        .route("/assets/js/touchpad.js", get(web::touchpad_js))
        .route("/assets/js/apps.js", get(web::apps_js))
        .route("/assets/js/control.js", get(web::control_js))
        .route("/assets/js/index.js", get(web::index_js))
        .route("/assets/js/settings.js", get(web::settings_js))
        .route("/assets/js/media.js", get(web::media_js))
        .layer(axum::middleware::from_fn(csrf_guard))
        // upgrade-insecure-requests must only go out over TLS: over plain
        // HTTP it upgrades every subresource to HTTPS on this same plain
        // port (ERR_SSL_PROTOCOL_ERROR on all assets). The TLS router gets
        // the header via middleware; the HTTP router never sends it.
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| async move {
                let mut res = next.run(req).await;
                if https {
                    res.headers_mut().insert(
                        axum::http::header::CONTENT_SECURITY_POLICY,
                        "upgrade-insecure-requests".parse().unwrap(),
                    );
                }
                res
            },
        ))
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csrf_guarded_paths_cover_setup_but_not_ca_download() {
        use axum::http::Method;
        // Reads that expose the token / mutate state must be guarded
        assert!(csrf_guarded(&Method::GET, "/setup"));
        assert!(csrf_guarded(&Method::GET, "/setup/apps"));
        assert!(csrf_guarded(&Method::GET, "/setup/export"));
        assert!(csrf_guarded(&Method::POST, "/setup"));
        assert!(csrf_guarded(&Method::POST, "/setup/item"));
        assert!(csrf_guarded(&Method::POST, "/api/files/send/sessions"));
        assert!(csrf_guarded(&Method::POST, "/api/files/send/sessions/abc/files"));
        // The public CA certificate must stay reachable from the LAN
        assert!(!csrf_guarded(&Method::GET, "/setup/https/ca.crt"));
        // Everything else is untouched
        assert!(!csrf_guarded(&Method::GET, "/"));
        assert!(!csrf_guarded(&Method::GET, "/assets/js/index.js"));
        assert!(!csrf_guarded(&Method::POST, "/api/files/receive"));
        assert!(!csrf_guarded(&Method::GET, "/ws"));
    }
}
