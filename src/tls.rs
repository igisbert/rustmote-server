use std::{net::IpAddr, path::PathBuf};

use axum::{
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::state::App;

pub(crate) fn tls_port_for(port: u16) -> u16 {
    port.checked_add(1).unwrap_or(8443)
}

pub(crate) fn tls_dir(app: &App) -> PathBuf {
    let base = app.config_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    base.join("tls")
}

fn ca_cert_path(app: &App) -> PathBuf {
    tls_dir(app).join("ca.crt")
}

fn ca_key_path(app: &App) -> PathBuf {
    tls_dir(app).join("ca.key")
}

fn server_cert_path(app: &App) -> PathBuf {
    tls_dir(app).join("server.crt")
}

fn server_key_path(app: &App) -> PathBuf {
    tls_dir(app).join("server.key")
}

fn meta_path(app: &App) -> PathBuf {
    tls_dir(app).join("meta.json")
}

pub(crate) fn cert_paths(app: &App) -> (PathBuf, PathBuf) {
    (server_cert_path(app), server_key_path(app))
}

pub(crate) fn has_certs(app: &App) -> bool {
    server_cert_path(app).exists()
        && server_key_path(app).exists()
        && ca_cert_path(app).exists()
        && ca_key_path(app).exists()
}

#[derive(Serialize, Deserialize, Default)]
struct TlsMeta {
    ips: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct TlsStatus {
    pub enabled: bool,
    pub has_certs: bool,
    pub bound_port: u16,
    pub primary_ip: String,
    pub covered_ips: Vec<String>,
    pub ip_covered: bool,
}

/// First bindable TLS port at or after `base`, returned **already bound**
/// so the caller hands the live listener to the TLS server — no
/// bind-drop-rebind window where another process could take the port.
pub(crate) fn find_tls_listener(base: u16) -> Option<(u16, std::net::TcpListener)> {
    (0..=20).find_map(|i| {
        let candidate = base.checked_add(i)?;
        std::net::TcpListener::bind(("0.0.0.0", candidate))
            .ok()
            .map(|listener| (candidate, listener))
    })
}

pub(crate) fn primary_ip() -> String {
    local_ip_address::local_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

fn hostname() -> Option<String> {
    std::env::var("COMPUTERNAME").ok().and_then(|name| {
        let name = name.trim().to_string();
        let valid = !name.is_empty()
            && name.len() <= 63
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        valid.then_some(name)
    })
}

fn sans() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for san in ["localhost", "127.0.0.1", &primary_ip()] {
        if !out.iter().any(|s| s == san) {
            out.push(san.to_string());
        }
    }
    if let Some(host) = hostname() {
        if !out.contains(&host) {
            out.push(host);
        }
    }
    out
}

fn validity(days: i32) -> (OffsetDateTime, OffsetDateTime) {
    let now = OffsetDateTime::now_utc();
    let day = Duration::days(1).checked_mul(days).unwrap_or(Duration::days(1));
    (
        now.checked_sub(Duration::days(1)).unwrap_or(now),
        now.checked_add(day).unwrap_or(now),
    )
}

fn write_meta(app: &App) -> Result<(), String> {
    let ips: Vec<String> = sans()
        .into_iter()
        .filter(|s| s.parse::<IpAddr>().is_ok())
        .collect();
    let text = serde_json::to_string(&TlsMeta { ips }).map_err(|e| e.to_string())?;
    std::fs::write(meta_path(app), text).map_err(|e| e.to_string())
}

fn generate_server_with_issuer(
    app: &App,
    issuer: &Issuer<'_, KeyPair>,
) -> Result<(), String> {
    let mut params = CertificateParams::new(sans()).map_err(|e| e.to_string())?;
    params.distinguished_name.push(
        DnType::CommonName,
        hostname()
            .unwrap_or_else(|| primary_ip()),
    );
    params.use_authority_key_identifier_extension = true;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let (not_before, not_after) = validity(825);
    params.not_before = not_before;
    params.not_after = not_after;

    let key_pair = KeyPair::generate().map_err(|e| e.to_string())?;
    let cert = params
        .signed_by(&key_pair, issuer)
        .map_err(|e| e.to_string())?;
    std::fs::write(server_cert_path(app), cert.pem()).map_err(|e| e.to_string())?;
    std::fs::write(server_key_path(app), key_pair.serialize_pem()).map_err(|e| e.to_string())
}

fn generate_ca_and_server(app: &App) -> Result<(), String> {
    let mut ca_params =
        CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.distinguished_name.push(DnType::CommonName, "Rustmote Local CA");
    ca_params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
    ];
    let (not_before, not_after) = validity(3650);
    ca_params.not_before = not_before;
    ca_params.not_after = not_after;

    let ca_key = KeyPair::generate().map_err(|e| e.to_string())?;
    let ca_cert = ca_params
        .self_signed(&ca_key)
        .map_err(|e| e.to_string())?;
    std::fs::write(ca_cert_path(app), ca_cert.pem()).map_err(|e| e.to_string())?;
    std::fs::write(ca_key_path(app), ca_key.serialize_pem()).map_err(|e| e.to_string())?;

    let issuer = Issuer::new(ca_params, ca_key);
    generate_server_with_issuer(app, &issuer)
}

/// Ensures a CA + server certificate exist, optionally regenerating only
/// the server certificate (same CA, so phones keep trusting it).
pub(crate) fn ensure_certs(app: &App, regenerate_server: bool) -> Result<TlsStatus, String> {
    std::fs::create_dir_all(tls_dir(app)).map_err(|e| e.to_string())?;
    let ca_exists = ca_cert_path(app).exists() && ca_key_path(app).exists();
    let server_exists = server_cert_path(app).exists() && server_key_path(app).exists();

    if !ca_exists {
        generate_ca_and_server(app)?;
    } else if regenerate_server || !server_exists {
        let ca_pem = std::fs::read_to_string(ca_cert_path(app)).map_err(|e| e.to_string())?;
        let ca_key_pem =
            std::fs::read_to_string(ca_key_path(app)).map_err(|e| e.to_string())?;
        let ca_key = KeyPair::from_pem(&ca_key_pem).map_err(|e| e.to_string())?;
        let issuer =
            Issuer::from_ca_cert_pem(&ca_pem, ca_key).map_err(|e| e.to_string())?;
        generate_server_with_issuer(app, &issuer)?;
    }
    write_meta(app)?;
    Ok(tls_status(app))
}

pub(crate) fn tls_status(app: &App) -> TlsStatus {
    let covered_ips: Vec<String> = std::fs::read_to_string(meta_path(app))
        .ok()
        .and_then(|text| serde_json::from_str::<TlsMeta>(&text).ok())
        .map(|meta| meta.ips)
        .unwrap_or_default();
    let primary = primary_ip();
    let ip_covered = primary == "127.0.0.1" || covered_ips.iter().any(|ip| ip == &primary);
    TlsStatus {
        enabled: app
            .tls_enabled
            .load(std::sync::atomic::Ordering::Relaxed),
        has_certs: has_certs(app),
        bound_port: app
            .tls_bound_port
            .load(std::sync::atomic::Ordering::Relaxed),
        primary_ip: primary,
        covered_ips,
        ip_covered,
    }
}

/// Public half of the local CA for phones to install as a trusted root.
/// No auth on purpose: the certificate itself is public; the private key
/// never leaves this PC.
pub(crate) async fn ca_download(State(a): State<std::sync::Arc<App>>) -> impl IntoResponse {
    let path = ca_cert_path(&a);
    match std::fs::read(&path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/x-x509-ca-cert")
            .header(
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"rustmote-ca.crt\"",
            )
            .body(axum::body::Body::from(bytes))
            .unwrap()
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
