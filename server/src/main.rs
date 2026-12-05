mod guestbook;
mod private;
mod r2;
mod tidbyt;
mod vitals;

use anyhow::Result;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json};
use axum::routing::{delete, get, post};
use axum::Router;
use guestbook::GuestbookStore;
use private::{LoginLimiter, UserAccount};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use vitals::{read_uptime_secs, VitalsReader};

#[derive(Debug, Clone, Deserialize)]
pub struct BoxConfig {
    #[serde(default = "default_listen")]
    pub listen_addr: String,
    #[serde(default)]
    pub origin_secret: String,
    #[serde(default)]
    pub users: Vec<UserAccount>,
}

fn default_listen() -> String {
    "127.0.0.1:8780".to_string()
}

impl Default for BoxConfig {
    fn default() -> Self {
        Self {
            listen_addr: default_listen(),
            origin_secret: String::new(),
            users: Vec::new(),
        }
    }
}

pub struct AppState {
    pub config: BoxConfig,
    pub vitals: VitalsReader,
    pub guestbook: GuestbookStore,
    pub login_limiter: LoginLimiter,
    pub http: reqwest::Client,
}

#[derive(Deserialize)]
struct GuestbookPostBody {
    #[serde(default)]
    name: String,
    message: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("convert-photo") && args.len() == 4 {
        let raw = std::fs::read(&args[1])?;
        let encoded = r2::process_photo_to_webp(&raw)?;
        std::fs::write(&args[2], &encoded.thumb_webp)?;
        std::fs::write(&args[3], &encoded.full_webp)?;
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("hash-password-file") && args.len() == 2 {
        let pw = std::fs::read_to_string(&args[1])?;
        let pw = pw.trim_end_matches(&['\r', '\n'][..]);
        if pw.len() < 8 {
            anyhow::bail!("Passphrase must be at least 8 characters.");
        }
        println!("{}", private::hash_password(pw)?);
        return Ok(());
    }

    let _ = rustls_rustcrypto::provider().install_default();

    let config_path = std::env::var("AAHAN_BOX_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join(".config/aahan-box/config.json")
        });

    let config: BoxConfig = if config_path.is_file() {
        let raw = std::fs::read_to_string(&config_path)?;
        serde_json::from_str(&raw)?
    } else {
        BoxConfig::default()
    };

    let data_dir = std::env::var("AAHAN_BOX_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join(".local/share/aahan-box")
        });
    std::fs::create_dir_all(&data_dir)?;

    let guestbook = GuestbookStore::open(&data_dir.join("guestbook.json"))?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;

    let addr: SocketAddr = config.listen_addr.parse()?;
    let state = Arc::new(AppState {
        config,
        vitals: VitalsReader::new(),
        guestbook,
        login_limiter: LoginLimiter::new(),
        http,
    });

    let app = Router::new()
        .route("/api/ping", get(api_ping))
        .route("/api/vitals", get(api_vitals))
        .route("/api/tidbyt/state.json", get(api_tidbyt_state))
        .route("/api/tidbyt/display.webp", get(api_tidbyt_display))
        .route("/api/guestbook", get(api_guestbook_list).post(api_guestbook_post))
        .route("/private", get(private::hub_page))
        .route("/private/", get(private::hub_page))
        .route("/private/login", get(private::login_page).post(private::login_submit))
        .route("/private/logout", post(private::logout))
        .route("/private/api/guestbook/{id}", delete(private::delete_guestbook))
        .route("/private/api/pics/convert", post(private::convert_photo_webp))
        .layer(DefaultBodyLimit::max(30 * 1024 * 1024))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("aahan-box listening on http://{addr}");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn api_ping() -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    Json(json!({
        "ok": true,
        "host": "callybox",
        "uptime_secs": read_uptime_secs(),
        "server_time_ms": now_ms
    }))
}

async fn api_vitals(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.vitals.read())
}

async fn api_tidbyt_state(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    tidbyt::proxy_state(&state.http).await
}

async fn api_tidbyt_display(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    tidbyt::proxy_display(&state.http, params.contains_key("v")).await
}

async fn api_guestbook_list(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.guestbook.list(50) {
        Ok(entries) => (StatusCode::OK, Json(json!({ "entries": entries }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_guestbook_post(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<GuestbookPostBody>,
) -> impl IntoResponse {
    let client_ip = headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("local");

    match state.guestbook.insert(client_ip, &body.name, &body.message) {
        Ok(entry) => (StatusCode::CREATED, Json(json!({ "entry": entry }))).into_response(),
        Err(e) => {
            let msg = e.to_string();
            let status = if msg.contains("Rate limit") {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(json!({ "error": msg }))).into_response()
        }
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
