use crate::r2::process_photo_to_webp;
use crate::AppState;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

const SESSION_COOKIE: &str = "aahan_session";
const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;
const MAX_LOGIN_FAILS: usize = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(900);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Shared,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserAccount {
    pub email: String,
    pub role: Role,
    pub password_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUser {
    pub email: String,
    pub role: Role,
    pub exp: i64,
}

pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_locked(&self, ip: &str) -> bool {
        let Ok(mut map) = self.attempts.lock() else {
            return true;
        };
        let now = Instant::now();
        let entry = map.entry(ip.to_string()).or_default();
        entry.retain(|t| now.duration_since(*t) < LOGIN_WINDOW);
        entry.len() >= MAX_LOGIN_FAILS
    }

    pub fn record_failure(&self, ip: &str) {
        if let Ok(mut map) = self.attempts.lock() {
            let now = Instant::now();
            let entry = map.entry(ip.to_string()).or_default();
            entry.retain(|t| now.duration_since(*t) < LOGIN_WINDOW);
            entry.push(now);
        }
    }

    pub fn clear(&self, ip: &str) {
        if let Ok(mut map) = self.attempts.lock() {
            map.remove(ip);
        }
    }
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("Argon2 hash failed: {e}"))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn sign_session(user: &AuthUser, secret: &str) -> anyhow::Result<String> {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let payload_b64 = b64.encode(serde_json::to_vec(user)?);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())?;
    mac.update(payload_b64.as_bytes());
    let sig_b64 = b64.encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{sig_b64}"))
}

pub fn verify_session(token: &str, secret: &str) -> Option<AuthUser> {
    if secret.is_empty() {
        return None;
    }
    let (payload_b64, sig_b64) = token.split_once('.')?;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let provided_sig = b64.decode(sig_b64).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(payload_b64.as_bytes());
    let expected_sig = mac.finalize().into_bytes();
    if provided_sig.len() != expected_sig.len()
        || !bool::from(provided_sig.ct_eq(expected_sig.as_slice()))
    {
        return None;
    }
    let payload_bytes = b64.decode(payload_b64).ok()?;
    let user: AuthUser = serde_json::from_slice(&payload_bytes).ok()?;
    let now = chrono::Utc::now().timestamp();
    if user.exp < now {
        return None;
    }
    Some(user)
}

fn verify_origin_secret(headers: &HeaderMap, state: &AppState) -> bool {
    let expected = state.config.origin_secret.as_bytes();
    if expected.is_empty() {
        return false;
    }
    let provided = headers
        .get("x-aahan-origin-secret")
        .and_then(|v| v.to_str().ok())
        .map(str::as_bytes)
        .unwrap_or(&[]);
    provided.len() == expected.len() && bool::from(provided.ct_eq(expected))
}

fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn authenticate(headers: &HeaderMap, state: &AppState) -> Result<AuthUser, StatusCode> {
    if !verify_origin_secret(headers, state) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    if let Some(tok) = read_cookie(headers, SESSION_COOKIE) {
        if let Some(user) = verify_session(&tok, &state.config.origin_secret) {
            return Ok(user);
        }
    }

    Err(StatusCode::UNAUTHORIZED)
}

pub async fn login_page(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    if authenticate(&headers, &state).is_ok() {
        return Redirect::to("/private/").into_response();
    }

    let configured = !state.config.users.is_empty();
    let notice = if configured {
        ""
    } else {
        r#"<p class="err">No local passphrase configured yet.</p>"#
    };

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Authenticate - aahan.dev</title>
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Fira+Code:wght@400;600&display=swap" />
  <style>
    * {{ box-sizing: border-box; }}
    body {{
      background: #0a0a0a;
      color: #00ff41;
      font-family: "Fira Code", monospace;
      margin: 0;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 1.5rem;
    }}
    body::before {{
      content: " ";
      position: fixed;
      inset: 0;
      background: linear-gradient(rgba(18,16,16,0) 50%, rgba(0,0,0,0.25) 50%);
      background-size: 100% 2px;
      pointer-events: none;
    }}
    .card {{
      width: 100%;
      max-width: 420px;
      border: 1px solid #00ff41;
      box-shadow: 0 0 24px rgba(0, 255, 65, 0.25);
      padding: 2rem;
      background: rgba(10, 10, 10, 0.96);
      position: relative;
      z-index: 1;
    }}
    h1 {{
      margin: 0 0 0.4rem 0;
      font-size: 1.5rem;
      letter-spacing: 0.1em;
      text-shadow: 0 0 10px rgba(0, 255, 65, 0.7);
    }}
    .sub {{ opacity: 0.65; font-size: 0.85rem; margin: 0 0 1.5rem 0; }}
    label {{ display: block; font-size: 0.8rem; opacity: 0.8; margin-bottom: 0.35rem; letter-spacing: 0.08em; }}
    input {{
      width: 100%;
      background: rgba(0, 255, 65, 0.05);
      border: 1px solid #00ff41;
      color: #00ff41;
      font-family: inherit;
      font-size: 0.95rem;
      padding: 0.6rem 0.75rem;
      margin-bottom: 1rem;
      outline: none;
    }}
    input:focus {{
      background: rgba(0, 255, 65, 0.12);
      box-shadow: 0 0 10px rgba(0, 255, 65, 0.4);
    }}
    button {{
      width: 100%;
      background: transparent;
      border: 2px solid #00ff41;
      color: #00ff41;
      font-family: inherit;
      font-size: 0.95rem;
      font-weight: 600;
      letter-spacing: 0.12em;
      padding: 0.7rem 1rem;
      cursor: pointer;
    }}
    button:hover:not(:disabled) {{
      background: #00ff41;
      color: #0a0a0a;
      box-shadow: 0 0 15px rgba(0, 255, 65, 0.7);
    }}
    button:disabled {{ opacity: 0.4; cursor: not-allowed; }}
    #login-status {{ margin-top: 1rem; font-size: 0.85rem; min-height: 1.2em; }}
    .err {{ color: #ff5555; }}
    .back {{ display: inline-block; margin-top: 1.25rem; font-size: 0.85rem; color: #00ff41; opacity: 0.75; text-decoration: none; }}
    .back:hover {{ opacity: 1; text-decoration: underline; }}
  </style>
</head>
<body>
  <main class="card">
    <h1>// AUTHENTICATE</h1>
    <p class="sub">AAHAN.DEV PRIVATE TERMINAL</p>
    {notice}
    <form id="login-form">
      <label for="email">IDENTITY</label>
      <input id="email" name="email" type="email" value="aahan.aggarwal99@gmail.com" autocomplete="username" required />
      <label for="password">PASSPHRASE</label>
      <input id="password" name="password" type="password" autocomplete="current-password" autofocus required />
      <button type="submit" {disabled}>[ ENTER ]</button>
      <div id="login-status" role="status" aria-live="polite"></div>
    </form>
    <a class="back" href="/">&lt;&lt; Return to aahan.dev</a>
  </main>
  <script>
    const form = document.getElementById("login-form");
    const st = document.getElementById("login-status");
    form.addEventListener("submit", async (e) => {{
      e.preventDefault();
      st.textContent = "VERIFYING...";
      st.className = "";
      try {{
        const res = await fetch("/private/login", {{
          method: "POST",
          headers: {{ "Content-Type": "application/json" }},
          body: JSON.stringify({{
            email: document.getElementById("email").value.trim(),
            password: document.getElementById("password").value
          }})
        }});
        const data = await res.json().catch(() => ({{}}));
        if (!res.ok) {{
          st.className = "err";
          st.textContent = data.error || "ACCESS DENIED";
          return;
        }}
        st.textContent = "ACCESS GRANTED.";
        window.location.replace("/private/");
      }} catch {{
        st.className = "err";
        st.textContent = "CONNECTION ERROR";
      }}
    }});
  </script>
</body>
</html>"#,
        disabled = if configured { "" } else { "disabled" },
    );

    Html(html).into_response()
}

#[derive(Deserialize)]
pub struct LoginBody {
    email: String,
    password: String,
}

pub async fn login_submit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
    }

    let client_ip = headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("local")
        .to_string();

    if state.login_limiter.is_locked(&client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "Too many attempts. Locked for 15 minutes." })),
        )
            .into_response();
    }

    let email = body.email.trim().to_lowercase();
    let matched = state
        .config
        .users
        .iter()
        .find(|u| u.email.eq_ignore_ascii_case(&email))
        .cloned();

    let password = body.password;
    let verified = match matched {
        Some(acc) => {
            let hash = acc.password_hash.clone();
            let ok = tokio::task::spawn_blocking(move || verify_password(&password, &hash))
                .await
                .unwrap_or(false);
            if ok {
                Some(acc)
            } else {
                None
            }
        }
        None => None,
    };

    let Some(account) = verified else {
        state.login_limiter.record_failure(&client_ip);
        tokio::time::sleep(Duration::from_millis(400)).await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid credentials." })),
        )
            .into_response();
    };

    state.login_limiter.clear(&client_ip);
    let user = AuthUser {
        email: account.email.to_lowercase(),
        role: account.role,
        exp: chrono::Utc::now().timestamp() + SESSION_TTL_SECS,
    };
    let Ok(token) = sign_session(&user, &state.config.origin_secret) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Session signing failed" })),
        )
            .into_response();
    };

    let cookie = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; Secure; SameSite=Lax; Path=/private; Max-Age={SESSION_TTL_SECS}"
    );
    let mut resp = (StatusCode::OK, Json(json!({ "ok": true }))).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

pub async fn logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    let cookie = format!(
        "{SESSION_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/private; Max-Age=0"
    );
    let mut resp = Redirect::to("/private/login").into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

pub async fn hub_page(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    let user = match authenticate(&headers, &state) {
        Ok(u) => u,
        Err(_) => return Redirect::to("/private/login").into_response(),
    };

    let is_owner = user.role == Role::Owner;
    let vitals = state.vitals.read();
    let entries = state.guestbook.list(30).unwrap_or_default();

    let owner_sections = if is_owner {
        let mut gb_rows = String::new();
        for e in &entries {
            gb_rows.push_str(&format!(
                r#"<li data-id="{id}"><span>[{date}] {name}: {msg}</span> <button type="button" class="del-gb" data-id="{id}">[DEL]</button></li>"#,
                id = e.id,
                date = escape_html(&e.created_at[..e.created_at.len().min(10)]),
                name = escape_html(&e.name),
                msg = escape_html(&e.message),
            ));
        }
        if gb_rows.is_empty() {
            gb_rows.push_str("<li>No transmissions.</li>");
        }

        format!(
            r#"
  <section class="panel">
    <h2>// Photo Upload (Cloudflare R2)</h2>
    <p class="meta">Converts to Q85 JPEG (800px thumb + 2400px full, EXIF stripped) · Hard 5 GB free-tier cap</p>
    <form id="r2-upload-form">
      <div class="row">
        <label for="album-name">ALBUM</label>
        <input id="album-name" name="album" type="text" placeholder="e.g. tokyo-2026" required />
      </div>
      <div class="row">
        <label for="photo-files">PHOTOS</label>
        <input id="photo-files" name="photos" type="file" accept="image/*" multiple required />
      </div>
      <button type="submit">[ UPLOAD TO R2 ]</button>
      <div id="upload-status" role="status"></div>
    </form>
  </section>

  <section class="panel">
    <h2>// Guestbook Moderation</h2>
    <ul id="gb-mod-list">{gb_rows}</ul>
  </section>

  <section class="panel">
    <h2>// Callybox Vitals</h2>
    <p>CPU: {cpu:.1}% · LOAD: {load:.2} · RAM: {used:.1}/{total:.1} GB · UP: {up_h}h</p>
  </section>
"#,
            cpu = vitals.cpu_pct,
            load = vitals.load_1m,
            used = vitals.mem_used_gb,
            total = vitals.mem_total_gb,
            up_h = vitals.uptime_secs / 3600,
        )
    } else {
        String::new()
    };

    let role_label = if is_owner { "OWNER" } else { "SHARED" };
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Private Hub - aahan.dev</title>
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Fira+Code:wght@400;600&display=swap" />
  <style>
    body {{ background:#0a0a0a; color:#00ff41; font-family:"Fira Code",monospace; margin:0; padding:2rem; max-width:900px; margin-inline:auto; }}
    a {{ color:#00ff41; }}
    .topbar {{ display:flex; justify-content:space-between; align-items:center; flex-wrap:wrap; gap:1rem; }}
    .panel {{ border:1px solid #00ff41; padding:1rem 1.25rem; margin-top:1.5rem; box-shadow: 0 0 12px rgba(0,255,65,0.15); }}
    .row {{ display:flex; gap:0.75rem; align-items:center; margin-bottom:0.75rem; flex-wrap:wrap; }}
    input, button {{ background:#0a0a0a; color:#00ff41; border:1px solid #00ff41; font-family:inherit; padding:0.4rem 0.7rem; }}
    button:hover:not(:disabled) {{ background:#00ff41; color:#0a0a0a; cursor:pointer; }}
    button:disabled {{ opacity:0.4; }}
    .meta {{ opacity:0.75; font-size:0.9em; }}
    ul {{ list-style:none; padding:0; }}
    li {{ margin:0.4rem 0; display:flex; justify-content:space-between; gap:1rem; }}
  </style>
</head>
<body>
  <header class="topbar">
    <div>
      <h1>// PRIVATE HUB</h1>
      <p class="meta">SIGNED IN: {email} · ROLE: {role_label} · <a href="/">Back to aahan.dev</a></p>
    </div>
    <form method="POST" action="/private/logout">
      <button type="submit">[ SIGN OUT ]</button>
    </form>
  </header>

  <section class="panel">
    <h2>// Shared</h2>
    <ul>
      <li><a href="/tidbyt/">Live Tidbyt Display</a></li>
      <li><a href="/pics/">Pictures</a></li>
      <li><a href="/guestbook/">Guestbook</a></li>
    </ul>
  </section>
  {owner_sections}
  <script>
    const form = document.getElementById("r2-upload-form");
    if (form) {{
      form.addEventListener("submit", async (e) => {{
        e.preventDefault();
        const st = document.getElementById("upload-status");
        st.textContent = "UPLOADING & OPTIMIZING PHOTOS...";
        const fd = new FormData(form);
        try {{
          const res = await fetch("/private/api/pics/upload", {{ method: "POST", body: fd }});
          const data = await res.json();
          if (!res.ok) throw new Error(data.error || "Upload failed");
          st.textContent = "UPLOADED " + data.uploaded + " PHOTO(S) TO " + data.album + " (R2 TOTAL: " + data.total_mb + " MB)";
          form.reset();
        }} catch (err) {{
          st.textContent = "ERROR: " + err.message;
        }}
      }});
    }}
    document.querySelectorAll(".del-gb").forEach((btn) => {{
      btn.addEventListener("click", async () => {{
        const id = btn.dataset.id;
        const res = await fetch("/private/api/guestbook/" + id, {{ method: "DELETE" }});
        if (res.ok) btn.closest("li")?.remove();
      }});
    }});
  </script>
</body>
</html>"#,
        email = escape_html(&user.email),
    );

    Html(html).into_response()
}

pub async fn delete_guestbook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let user = match authenticate(&headers, &state) {
        Ok(u) => u,
        Err(code) => return (code, Json(json!({ "error": "unauthorized" }))).into_response(),
    };
    if user.role != Role::Owner {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "owner only" }))).into_response();
    }
    match state.guestbook.delete(id) {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": id }))).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn convert_photo_webp(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let user = match authenticate(&headers, &state) {
        Ok(u) => u,
        Err(code) => return (code, Json(json!({ "error": "unauthorized" }))).into_response(),
    };
    if user.role != Role::Owner {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "owner only" }))).into_response();
    }
    if body.is_empty() || body.len() > 25 * 1024 * 1024 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "image must be between 1 byte and 25 MB" })),
        )
            .into_response();
    }

    let raw = body.to_vec();
    let encoded = match tokio::task::spawn_blocking(move || process_photo_to_webp(&raw)).await {
        Ok(Ok(e)) => e,
        Ok(Err(e)) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "conversion task failed" })),
            )
                .into_response();
        }
    };

    let b64 = base64::engine::general_purpose::STANDARD;
    (
        StatusCode::OK,
        Json(json!({
            "thumb_b64": b64.encode(&encoded.thumb_webp),
            "full_b64": b64.encode(&encoded.full_webp),
            "thumb_bytes": encoded.thumb_webp.len(),
            "full_bytes": encoded.full_webp.len()
        })),
    )
        .into_response()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_argon2_password() {
        let hash = hash_password("correct-horse-battery-staple").unwrap();
        assert!(verify_password("correct-horse-battery-staple", &hash));
        assert!(!verify_password("wrong-password", &hash));
    }

    #[test]
    fn signs_and_verifies_hmac_session() {
        let user = AuthUser {
            email: "aahan.aggarwal99@gmail.com".into(),
            role: Role::Owner,
            exp: chrono::Utc::now().timestamp() + 3600,
        };
        let token = sign_session(&user, "test-secret").unwrap();
        let parsed = verify_session(&token, "test-secret").unwrap();
        assert_eq!(parsed.email, user.email);
        assert_eq!(parsed.role, Role::Owner);
        assert!(verify_session(&token, "wrong-secret").is_none());
    }
}
