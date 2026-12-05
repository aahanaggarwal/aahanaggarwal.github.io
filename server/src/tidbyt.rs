use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

const TIDBYT_LOCAL_BASE: &str = "http://127.0.0.1:8790";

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
