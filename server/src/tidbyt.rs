use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use image::{ImageFormat, RgbImage};
use serde::Deserialize;
use serde_json::json;
use std::io::Cursor;
use std::path::PathBuf;

const TIDBYT_LOCAL_BASE: &str = "http://127.0.0.1:8790";
const TRONBYT_LOCAL_API: &str = "http://127.0.0.1:8788/v0/devices";

#[derive(Deserialize)]
struct TronbytConfig {
    enabled: Option<bool>,
    device_id: String,
    api_key: String,
}

/// Encodes a 64x32 RGB pixel buffer to lossless WebP and pushes it once
/// (`installationID: ""`) to the local Tronbyt server without altering `penguin`.
pub async fn push_doodle_rgb(client: &reqwest::Client, rgb: &[u8]) -> Result<()> {
    let img = RgbImage::from_raw(64, 32, rgb.to_vec())
        .context("Invalid 64x32 RGB buffer")?;
    let mut webp = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut webp, ImageFormat::WebP)
        .context("Failed encoding 64x32 WebP")?;
    let webp_bytes = webp.into_inner();
    if webp_bytes.len() > 460_000 {
        bail!("WebP exceeds Tidbyt firmware buffer");
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/aahan".to_string());
    let cfg_path = PathBuf::from(home).join(".config/callybox/tronbyt.json");
    let raw = std::fs::read_to_string(&cfg_path)
        .with_context(|| format!("Failed reading {}", cfg_path.display()))?;
    let cfg: TronbytConfig = serde_json::from_str(&raw).context("Invalid tronbyt.json")?;
    if !cfg.enabled.unwrap_or(false) {
        bail!("Local Tronbyt backend is disabled");
    }
    if cfg.device_id.is_empty()
        || !cfg
            .device_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        bail!("Invalid Tronbyt device_id");
    }

    let url = format!("{TRONBYT_LOCAL_API}/{}/push", cfg.device_id);
    let payload = json!({
        "deviceID": cfg.device_id,
        "image": base64::engine::general_purpose::STANDARD.encode(&webp_bytes),
        "installationID": "",
        "background": false
    });

    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", cfg.api_key))
        .json(&payload)
        .send()
        .await
        .context("Tronbyt push request failed")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("Tronbyt rejected push ({status}): {text}");
    }
    Ok(())
}

pub async fn proxy_state(client: &reqwest::Client) -> Response {
    proxy_fixed_path(client, "/state.json", "application/json; charset=utf-8", "no-store").await
}

pub async fn proxy_display(client: &reqwest::Client, versioned: bool) -> Response {
    let cache = if versioned {
        "public, max-age=3600"
    } else {
        "no-store"
    };
    proxy_fixed_path(client, "/screen.webp", "image/webp", cache).await
}

async fn proxy_fixed_path(
    client: &reqwest::Client,
    path: &str,
    default_ct: &'static str,
    cache_control: &'static str,
) -> Response {
    let url = format!("{TIDBYT_LOCAL_BASE}{path}");
    let resp = match client.get(&url).send().await {
        Ok(r) => r,
        Err(_) => {
            return (
                StatusCode::BAD_GATEWAY,
                [(header::CACHE_CONTROL, "no-store")],
                "Tidbyt viewer unreachable",
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .cloned()
        .unwrap_or_else(|| HeaderValue::from_static(default_ct));

    let body = match resp.bytes().await {
        Ok(b) => b,
        Err(_) => {
            return (StatusCode::BAD_GATEWAY, "Failed reading Tidbyt response").into_response();
        }
    };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache_control);

    if status == StatusCode::OK {
        builder = builder.header("X-Robots-Tag", "noindex, nofollow");
    }

    builder
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
