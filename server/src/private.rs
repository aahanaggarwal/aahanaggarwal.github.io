use crate::r2::process_photo_to_webp;
use crate::smtp::send_otp_email;
use crate::tidbyt::push_doodle_rgb;
use crate::AppState;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

const SESSION_COOKIE: &str = "aahan_session";
const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;
const OTP_TTL: Duration = Duration::from_secs(600);
const MAX_OTP_SEND_PER_WINDOW: usize = 3;
const MAX_OTP_VERIFY_FAILS: usize = 5;
const RATE_WINDOW: Duration = Duration::from_secs(900);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Shared,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUser {
    pub email: String,
    pub role: Role,
    pub exp: i64,
}

struct PendingOtp {
    code_hash: [u8; 32],
    role: Role,
    expires_at: Instant,
    failed_attempts: usize,
}

pub struct OtpStore {
    pending: Mutex<HashMap<String, PendingOtp>>,
    send_limits: Mutex<HashMap<String, Vec<Instant>>>,
    verify_limits: Mutex<HashMap<String, Vec<Instant>>>,
}

impl OtpStore {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            send_limits: Mutex::new(HashMap::new()),
            verify_limits: Mutex::new(HashMap::new()),
        }
    }

    pub fn allow_send(&self, key: &str) -> bool {
        check_and_record(&self.send_limits, key, MAX_OTP_SEND_PER_WINDOW)
    }

    pub fn is_verify_locked(&self, ip: &str) -> bool {
        let Ok(mut map) = self.verify_limits.lock() else {
            return true;
        };
        let now = Instant::now();
        let hits = map.entry(ip.to_string()).or_default();
        hits.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        hits.len() >= MAX_OTP_VERIFY_FAILS
    }

    pub fn record_verify_fail(&self, ip: &str) {
        let _ = check_and_record(&self.verify_limits, ip, MAX_OTP_VERIFY_FAILS + 1);
    }

    pub fn clear_verify_fails(&self, ip: &str) {
        if let Ok(mut map) = self.verify_limits.lock() {
            map.remove(ip);
        }
    }

    pub fn issue(&self, email: &str, role: Role, secret: &str) -> String {
        let code_num = OsRng.next_u32() % 1_000_000;
        let code = format!("{code_num:06}");
        let code_hash = hash_otp(secret, email, &code);
        if let Ok(mut map) = self.pending.lock() {
            map.insert(
                email.to_string(),
                PendingOtp {
                    code_hash,
                    role,
                    expires_at: Instant::now() + OTP_TTL,
                    failed_attempts: 0,
                },
            );
        }
        code
    }

    pub fn verify_and_consume(&self, email: &str, code: &str, secret: &str) -> Option<Role> {
        let Ok(mut map) = self.pending.lock() else {
            return None;
        };
        let entry = map.get_mut(email)?;
        if Instant::now() > entry.expires_at {
            map.remove(email);
            return None;
        }
        let provided = hash_otp(secret, email, code);
        if bool::from(provided.ct_eq(&entry.code_hash)) {
            let role = entry.role.clone();
            map.remove(email);
            return Some(role);
        }
        entry.failed_attempts += 1;
        if entry.failed_attempts >= MAX_OTP_VERIFY_FAILS {
            map.remove(email);
        }
        None
    }
}

fn check_and_record(
    lock: &Mutex<HashMap<String, Vec<Instant>>>,
    key: &str,
    limit: usize,
) -> bool {
    let Ok(mut map) = lock.lock() else {
        return false;
    };
    let now = Instant::now();
    let hits = map.entry(key.to_string()).or_default();
    hits.retain(|t| now.duration_since(*t) < RATE_WINDOW);
    if hits.len() >= limit {
        return false;
    }
    hits.push(now);
    true
}

fn hash_otp(secret: &str, email: &str, code: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(secret.as_bytes());
    hasher.update(b":otp:");
    hasher.update(email.as_bytes());
    hasher.update(b":");
    hasher.update(code.as_bytes());
    hasher.finalize().into()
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

fn role_for_email(email: &str, state: &AppState) -> Option<Role> {
    if !state.config.owner_email.is_empty()
        && email.eq_ignore_ascii_case(&state.config.owner_email)
    {
        return Some(Role::Owner);
    }
    if state
        .config
        .shared_emails
        .iter()
        .any(|e| e.eq_ignore_ascii_case(email))
    {
        return Some(Role::Shared);
    }
    None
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
            // Re-check allowlist so removing an email revokes access immediately
            if role_for_email(&user.email, state).is_some() {
                return Ok(user);
            }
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

    let html = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Authenticate - aahan.dev</title>
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Fira+Code:wght@400;600&display=swap" />
  <style>
    :root {
      --bg: #050806;
      --accent: #00ff41;
      --accent-bright: #5cff8d;
      --cyan: #00f0ff;
      --glow: rgba(0, 255, 65, 0.65);
      --glow-subtle: rgba(0, 255, 65, 0.2);
      --text: #dcffe6;
      --text-strong: #f4fff7;
      --muted: #76a885;
      --border: rgba(0, 255, 65, 0.35);
      --border-strong: rgba(0, 255, 65, 0.75);
      --danger: #ff4d4d;
    }
    * { box-sizing: border-box; }
    body {
      background: var(--bg);
      color: var(--text);
      font-family: "Fira Code", ui-monospace, monospace;
      font-size: 18px;
      line-height: 1.7;
      margin: 0;
      min-height: 100vh;
      padding: 5.5rem clamp(1.5rem, 6vw, 5.5rem) 4rem;
    }
    body::before {
      content: "";
      position: fixed;
      inset: 0;
      background:
        repeating-linear-gradient(to bottom, transparent 0px, transparent 2px, rgba(0,0,0,0.24) 2px, rgba(0,0,0,0.24) 3px),
        linear-gradient(90deg, rgba(255,0,0,0.03), rgba(0,255,65,0.015), rgba(0,200,255,0.03));
      background-size: 100% 3px, 4px 100%;
      pointer-events: none;
      opacity: 0.72;
      z-index: 9990;
    }
    body::after {
      content: "";
      position: fixed;
      inset: 0;
      background: radial-gradient(ellipse at center, transparent 55%, rgba(0,0,0,0.62) 100%);
      pointer-events: none;
      z-index: 9991;
    }
    .topnav {
      position: fixed;
      top: 0; left: 0; right: 0;
      height: 58px;
      background: rgba(5, 8, 6, 0.85);
      backdrop-filter: blur(10px);
      border-bottom: 1px solid var(--border-strong);
      box-shadow: 0 4px 24px rgba(0,0,0,0.55), 0 1px 12px var(--glow-subtle);
      padding: 0 clamp(1.25rem, 4vw, 3rem);
      display: flex;
      justify-content: space-between;
      align-items: center;
      z-index: 1001;
    }
    .topnav a {
      color: var(--accent);
      font-weight: 700;
      font-size: 0.95rem;
      letter-spacing: 0.16em;
      text-decoration: none;
      text-shadow: 0 0 10px var(--glow-subtle);
    }
    .topnav a:hover { background: var(--accent); color: var(--bg); padding: 0.2rem 0.45rem; text-shadow: none; }
    .card {
      max-width: 640px;
      margin-top: 2rem;
      position: relative;
      z-index: 1;
    }
    h1 {
      margin: 0 0 0.5rem 0;
      font-size: clamp(2.4rem, 5.5vw, 3.8rem);
      text-transform: uppercase;
      letter-spacing: 0.06em;
      color: var(--accent);
      text-shadow: 0 0 18px var(--glow), 0 0 36px rgba(0, 255, 65, 0.25);
    }
    .sub { color: var(--muted); font-size: 0.95rem; letter-spacing: 0.14em; margin: 0 0 2.25rem 0; border-bottom: 1px solid var(--border-strong); padding-bottom: 0.8rem; }
    label { display: block; font-size: 0.9rem; color: var(--accent); margin-bottom: 0.5rem; letter-spacing: 0.12em; }
    input {
      width: 100%;
      background: rgba(0, 255, 65, 0.05);
      border: 1.5px solid var(--border-strong);
      color: var(--text-strong);
      font-family: inherit;
      font-size: 1.15rem;
      padding: 0.75rem 0.95rem;
      margin-bottom: 1.35rem;
      outline: none;
    }
    input#code {
      font-size: 1.8rem;
      letter-spacing: 0.5em;
      text-align: center;
      color: var(--accent);
    }
    input:focus {
      border-color: var(--accent);
      box-shadow: 0 0 16px var(--glow-subtle);
    }
    button {
      background: transparent;
      border: 2px solid var(--accent);
      color: var(--accent);
      font-family: inherit;
      font-size: 1rem;
      font-weight: 700;
      letter-spacing: 0.14em;
      padding: 0.75rem 1.75rem;
      cursor: pointer;
      transition: background-color 0.15s ease, color 0.15s ease, box-shadow 0.15s ease;
    }
    button:hover:not(:disabled) {
      background: var(--accent);
      color: var(--bg);
      box-shadow: 0 0 18px var(--glow);
    }
    button:disabled { opacity: 0.4; cursor: not-allowed; }
    .link-btn {
      margin-left: 1rem;
      border: none;
      font-size: 0.9rem;
      padding: 0.4rem;
      color: var(--muted);
    }
    .link-btn:hover { background: transparent; color: var(--accent); box-shadow: none; text-decoration: underline; }
    #login-status { margin-top: 1.25rem; font-size: 1rem; min-height: 1.4em; color: var(--accent-bright); }
    .err { color: var(--danger) !important; }
    [hidden] { display: none !important; }
  </style>
</head>
<body>
  <nav class="topnav">
    <a href="/">AAHAN.DEV</a>
    <a href="/">HOME</a>
  </nav>
  <main class="card">
    <h1>// AUTHENTICATE</h1>
    <p class="sub">AAHAN.DEV PRIVATE TERMINAL</p>

    <form id="email-form">
      <label for="email">EMAIL</label>
      <input id="email" name="email" type="email" placeholder="you@example.com" autocomplete="email" autofocus required />
      <button type="submit" id="send-btn">[ SEND CODE ]</button>
    </form>

    <form id="code-form" hidden>
      <label for="code">6-DIGIT CODE</label>
      <input id="code" name="code" type="text" inputmode="numeric" pattern="[0-9]{6}" maxlength="6" placeholder="000000" autocomplete="one-time-code" required />
      <button type="submit" id="verify-btn">[ VERIFY ]</button>
      <button type="button" class="link-btn" id="back-email">Use a different email</button>
    </form>

    <div id="login-status" role="status" aria-live="polite"></div>
  </main>
  <script>
    const emailForm = document.getElementById("email-form");
    const codeForm = document.getElementById("code-form");
    const emailInput = document.getElementById("email");
    const codeInput = document.getElementById("code");
    const sendBtn = document.getElementById("send-btn");
    const verifyBtn = document.getElementById("verify-btn");
    const st = document.getElementById("login-status");
    let activeEmail = "";

    emailForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      activeEmail = emailInput.value.trim();
      if (!activeEmail) return;
      sendBtn.disabled = true;
      st.className = "";
      st.textContent = "TRANSMITTING CODE...";
      try {
        const res = await fetch("/private/login/request", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email: activeEmail })
        });
        const data = await res.json().catch(() => ({}));
        if (!res.ok) {
          st.className = "err";
          st.textContent = data.error || "REQUEST FAILED";
          sendBtn.disabled = false;
          return;
        }
        emailForm.hidden = true;
        codeForm.hidden = false;
        codeInput.value = "";
        codeInput.focus();
        st.textContent = data.message || "CHECK YOUR EMAIL FOR A 6-DIGIT CODE.";
      } catch {
        st.className = "err";
        st.textContent = "CONNECTION ERROR";
      } finally {
        sendBtn.disabled = false;
      }
    });

    codeForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      const code = codeInput.value.replace(/\D/g, "");
      if (code.length !== 6) {
        st.className = "err";
        st.textContent = "ENTER ALL 6 DIGITS.";
        return;
      }
      verifyBtn.disabled = true;
      st.className = "";
      st.textContent = "VERIFYING...";
      try {
        const res = await fetch("/private/login/verify", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email: activeEmail, code })
        });
        const data = await res.json().catch(() => ({}));
        if (!res.ok) {
          st.className = "err";
          st.textContent = data.error || "INVALID CODE";
          verifyBtn.disabled = false;
          return;
        }
        st.textContent = "ACCESS GRANTED.";
        window.location.replace("/private/");
      } catch {
        st.className = "err";
        st.textContent = "CONNECTION ERROR";
        verifyBtn.disabled = false;
      }
    });

    document.getElementById("back-email").addEventListener("click", () => {
      codeForm.hidden = true;
      emailForm.hidden = false;
      st.textContent = "";
      emailInput.focus();
    });
  </script>
</body>
</html>"#;

    Html(html).into_response()
}

#[derive(Deserialize)]
pub struct OtpRequestBody {
    email: String,
}

#[derive(Deserialize)]
pub struct OtpVerifyBody {
    email: String,
    code: String,
}

pub async fn otp_request(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<OtpRequestBody>,
) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
    }

    let client_ip = headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("local");

    let email = body.email.trim().to_lowercase();
    if !email.contains('@') || email.len() > 254 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Enter a valid email address." })),
        )
            .into_response();
    }

    if !state.otp.allow_send(&format!("ip:{client_ip}"))
        || !state.otp.allow_send(&format!("email:{email}"))
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "Too many code requests. Wait 15 minutes." })),
        )
            .into_response();
    }

    if let Some(role) = role_for_email(&email, &state) {
        let code = state.otp.issue(&email, role, &state.config.origin_secret);
        let smtp_path = state.smtp_config_path.clone();
        let to_email = email.clone();
        if let Err(err) = send_otp_email(&smtp_path, &to_email, &code).await {
            eprintln!("OTP email delivery failed: {err}");
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": "Email delivery failed. Try again shortly." })),
            )
                .into_response();
        }
    } else {
        // Constant delay so unauthorized emails cannot be enumerated by timing
        tokio::time::sleep(Duration::from_millis(350)).await;
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "message": "If authorized, a 6-digit code was sent."
        })),
    )
        .into_response()
}

pub async fn otp_verify(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<OtpVerifyBody>,
) -> Response {
    if !verify_origin_secret(&headers, &state) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
    }

    let client_ip = headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("local");

    if state.otp.is_verify_locked(client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "Too many failed attempts. Locked for 15 minutes." })),
        )
            .into_response();
    }

    let email = body.email.trim().to_lowercase();
    let code: String = body.code.chars().filter(|c| c.is_ascii_digit()).collect();
    if code.len() != 6 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Enter a 6-digit code." })),
        )
            .into_response();
    }

    let Some(role) = state
        .otp
        .verify_and_consume(&email, &code, &state.config.origin_secret)
    else {
        state.otp.record_verify_fail(client_ip);
        tokio::time::sleep(Duration::from_millis(400)).await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid or expired code." })),
        )
            .into_response();
    };

    state.otp.clear_verify_fails(client_ip);
    let user = AuthUser {
        email,
        role,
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
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Private Hub - aahan.dev</title>
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Fira+Code:wght@400;600&display=swap" />
  <style>
    :root {{
      --bg: #050806;
      --accent: #00ff41;
      --glow: rgba(0, 255, 65, 0.65);
      --glow-subtle: rgba(0, 255, 65, 0.2);
      --text: #dcffe6;
      --text-strong: #f4fff7;
      --muted: #76a885;
      --border: rgba(0, 255, 65, 0.35);
      --border-strong: rgba(0, 255, 65, 0.75);
    }}
    * {{ box-sizing: border-box; }}
    body {{
      background: var(--bg);
      color: var(--text);
      font-family: "Fira Code", ui-monospace, monospace;
      font-size: 18px;
      line-height: 1.75;
      margin: 0;
      min-height: 100vh;
      padding: 5.5rem clamp(1.5rem, 6vw, 5.5rem) 4.5rem;
    }}
    body::before {{
      content: "";
      position: fixed;
      inset: 0;
      background:
        repeating-linear-gradient(to bottom, transparent 0px, transparent 2px, rgba(0,0,0,0.24) 2px, rgba(0,0,0,0.24) 3px),
        linear-gradient(90deg, rgba(255,0,0,0.03), rgba(0,255,65,0.015), rgba(0,200,255,0.03));
      background-size: 100% 3px, 4px 100%;
      pointer-events: none;
      opacity: 0.72;
      z-index: 9990;
    }}
    body::after {{
      content: "";
      position: fixed;
      inset: 0;
      background: radial-gradient(ellipse at center, transparent 55%, rgba(0,0,0,0.62) 100%);
      pointer-events: none;
      z-index: 9991;
    }}
    .topnav {{
      position: fixed;
      top: 0; left: 0; right: 0;
      height: 58px;
      background: rgba(5, 8, 6, 0.85);
      backdrop-filter: blur(10px);
      border-bottom: 1px solid var(--border-strong);
      box-shadow: 0 4px 24px rgba(0,0,0,0.55), 0 1px 12px var(--glow-subtle);
      padding: 0 clamp(1.25rem, 4vw, 3rem);
      display: flex;
      justify-content: space-between;
      align-items: center;
      z-index: 1001;
    }}
    .topnav a {{ color: var(--accent); font-weight: 700; font-size: 0.95rem; letter-spacing: 0.16em; text-decoration: none; }}
    .topnav a:hover {{ background: var(--accent); color: var(--bg); padding: 0.2rem 0.45rem; }}
    .wrap {{ max-width: 1020px; position: relative; z-index: 1; }}
    a {{ color: var(--accent); text-decoration: none; text-shadow: 0 0 8px var(--glow-subtle); padding: 0.05rem 0.15rem; }}
    a:hover {{ background: var(--accent); color: var(--bg); text-shadow: none; box-shadow: 0 0 14px var(--glow); }}
    h1 {{ margin: 0 0 0.5rem; color: var(--accent); font-size: clamp(2.4rem, 5.5vw, 3.8rem); text-transform: uppercase; letter-spacing: 0.06em; text-shadow: 0 0 18px var(--glow), 0 0 36px rgba(0,255,65,0.25); }}
    h2 {{ margin: 0 0 1.1rem; color: var(--accent); font-size: clamp(1.4rem, 2.6vw, 1.9rem); letter-spacing: 0.05em; border-bottom: 1px solid var(--border-strong); padding-bottom: 0.5rem; text-shadow: 0 0 10px var(--glow-subtle); }}
    .topbar {{ display:flex; justify-content:space-between; align-items:flex-end; flex-wrap:wrap; gap:1.25rem; margin-bottom:2.75rem; }}
    .panel {{ margin-bottom: 3rem; }}
    .row {{ display:flex; gap:1rem; align-items:center; margin-bottom:1rem; flex-wrap:wrap; max-width:720px; }}
    .row label {{ min-width:95px; font-size:0.9rem; letter-spacing:0.1em; color:var(--accent); }}
    input {{ flex:1; background:rgba(0,255,65,0.05); color:var(--text-strong); border:1.5px solid var(--border-strong); font-family:inherit; font-size:1rem; padding:0.6rem 0.85rem; outline:none; }}
    input:focus {{ border-color:var(--accent); box-shadow: 0 0 14px var(--glow-subtle); }}
    button {{ background:transparent; color:var(--accent); border:2px solid var(--accent); font-family:inherit; font-size:0.95rem; font-weight:700; letter-spacing:0.12em; padding:0.6rem 1.35rem; cursor:pointer; transition:all 0.15s ease; }}
    button:hover:not(:disabled) {{ background:var(--accent); color:var(--bg); box-shadow:0 0 16px var(--glow); }}
    button:disabled {{ opacity:0.4; }}
    .meta {{ color: var(--muted); font-size:0.98rem; margin:0 0 1rem 0; }}
    ul {{ list-style-type: ">> "; padding-left:1.8rem; margin:0; }}
    li {{ padding:0.35rem 0; display:flex; justify-content:space-between; align-items:center; gap:1rem; }}
    .del-gb {{ padding: 0.25rem 0.65rem; font-size: 0.8rem; border-width: 1.5px; }}
    .doodle-wrap {{ margin-top:1rem; display:flex; flex-direction:column; gap:1.1rem; }}
    .doodle-bezel {{ background: linear-gradient(155deg, #17201a 0%, #090d0a 100%); border:1.5px solid var(--border-strong); border-radius:10px; padding:1.15rem; max-width:720px; box-shadow: 0 20px 55px rgba(0,0,0,0.8), 0 0 28px var(--glow-subtle); }}
    #doodle-canvas {{ width:100%; height:auto; display:block; image-rendering:pixelated; touch-action:none; cursor:crosshair; border:2px solid #020402; }}
    .doodle-tools {{ display:flex; flex-direction:column; gap:0.85rem; max-width:720px; }}
    .doodle-palette {{ display:flex; flex-wrap:wrap; gap:0.55rem; }}
    .swatch {{ width:34px; height:34px; padding:0; border:2px solid rgba(255,255,255,0.25); }}
    .swatch.active {{ border-color:#fff; box-shadow:0 0 12px rgba(255,255,255,0.85); transform:scale(1.1); }}
    .doodle-actions {{ display:flex; flex-wrap:wrap; align-items:center; gap:0.85rem; }}
    .doodle-size-lbl {{ font-size:0.9rem; color:var(--accent); display:inline-flex; align-items:center; gap:0.5rem; }}
    select {{ background:#050806; color:var(--accent); border:1.5px solid var(--border-strong); font-family:inherit; font-size:0.95rem; padding:0.45rem 0.65rem; }}
    @media (max-width: 768px) {{
      body {{ font-size: 16px; padding: 4.5rem 1.1rem 3.5rem; }}
    }}
  </style>
</head>
<body>
  <nav class="topnav">
    <a href="/">AAHAN.DEV</a>
    <a href="/">HOME</a>
  </nav>
  <div class="wrap">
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

  <section class="panel">
    <h2>// Beam 64×32 Doodle to Physical Tidbyt</h2>
    <p class="meta">Draw on the 64×32 LED grid (left-click draw, right-click erase). Shows once on your desk Tidbyt, then returns to your normal dashboard.</p>
    <div class="doodle-wrap">
      <div class="doodle-bezel">
        <canvas id="doodle-canvas" width="640" height="320"></canvas>
      </div>
      <div class="doodle-tools">
        <div id="doodle-palette" class="doodle-palette"></div>
        <div class="doodle-actions">
          <label class="doodle-size-lbl">BRUSH <select id="doodle-brush"><option value="1" selected>1px</option><option value="2">2px</option><option value="3">3px</option></select></label>
          <button type="button" id="doodle-clear">[ CLEAR ]</button>
          <button type="button" id="doodle-beam">[ BEAM TO TIDBYT ]</button>
        </div>
        <div id="doodle-status" class="meta" role="status" aria-live="polite"></div>
      </div>
    </div>
  </section>
  {owner_sections}
  <script>
    // --- 64x32 Tidbyt Pixel Doodle ---
    (function initDoodle() {{
      const canvas = document.getElementById("doodle-canvas");
      const palEl = document.getElementById("doodle-palette");
      const statusEl = document.getElementById("doodle-status");
      if (!canvas || !palEl) return;
      const ctx = canvas.getContext("2d");
      const W = 64, H = 32, SCALE = 10;
      const pixels = new Uint8Array(W * H * 3); // RGB initialized to black
      const COLORS = [
        "#00ff41", "#00f0ff", "#ff2a85", "#ffb84d",
        "#ffffff", "#ff4444", "#a855f7", "#38bdf8",
        "#fde047", "#4ade80", "#fb923c", "#000000"
      ];
      let activeColor = [0, 255, 65];
      let drawing = false;
      let eraseMode = false;

      const hexToRgb = (hex) => [
        parseInt(hex.slice(1, 3), 16),
        parseInt(hex.slice(3, 5), 16),
        parseInt(hex.slice(5, 7), 16),
      ];

      COLORS.forEach((hex, i) => {{
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "swatch" + (i === 0 ? " active" : "");
        btn.style.background = hex;
        btn.title = hex === "#000000" ? "Eraser (Black)" : hex;
        btn.addEventListener("click", () => {{
          palEl.querySelectorAll(".swatch").forEach(b => b.classList.remove("active"));
          btn.classList.add("active");
          activeColor = hexToRgb(hex);
        }});
        palEl.appendChild(btn);
      }});

      const render = () => {{
        ctx.fillStyle = "#000";
        ctx.fillRect(0, 0, W * SCALE, H * SCALE);
        for (let y = 0; y < H; y++) {{
          for (let x = 0; x < W; x++) {{
            const o = (y * W + x) * 3;
            const r = pixels[o], g = pixels[o + 1], b = pixels[o + 2];
            if (r || g || b) {{
              ctx.fillStyle = `rgb(${{r}},${{g}},${{b}})`;
              ctx.fillRect(x * SCALE + 1, y * SCALE + 1, SCALE - 2, SCALE - 2);
            }} else {{
              ctx.fillStyle = "#0e1510";
              ctx.fillRect(x * SCALE + 1, y * SCALE + 1, SCALE - 2, SCALE - 2);
            }}
          }}
        }}
      }};

      const paintAt = (e) => {{
        const rect = canvas.getBoundingClientRect();
        const cx = Math.floor(((e.clientX - rect.left) / rect.width) * W);
        const cy = Math.floor(((e.clientY - rect.top) / rect.height) * H);
        const brush = parseInt(document.getElementById("doodle-brush").value, 10) || 1;
        const col = eraseMode ? [0, 0, 0] : activeColor;
        const r = Math.floor(brush / 2);
        for (let dy = -r; dy <= r; dy++) {{
          for (let dx = -r; dx <= r; dx++) {{
            const x = cx + dx, y = cy + dy;
            if (x >= 0 && x < W && y >= 0 && y < H) {{
              const o = (y * W + x) * 3;
              pixels[o] = col[0]; pixels[o + 1] = col[1]; pixels[o + 2] = col[2];
            }}
          }}
        }}
        render();
      }};

      canvas.addEventListener("contextmenu", (e) => e.preventDefault());
      canvas.addEventListener("pointerdown", (e) => {{
        e.preventDefault();
        canvas.setPointerCapture(e.pointerId);
        drawing = true;
        eraseMode = e.button === 2;
        paintAt(e);
      }});
      canvas.addEventListener("pointermove", (e) => {{ if (drawing) paintAt(e); }});
      canvas.addEventListener("pointerup", () => {{ drawing = false; }});
      canvas.addEventListener("pointercancel", () => {{ drawing = false; }});

      document.getElementById("doodle-clear").addEventListener("click", () => {{
        pixels.fill(0);
        render();
        statusEl.textContent = "CLEARED.";
      }});

      document.getElementById("doodle-beam").addEventListener("click", async () => {{
        statusEl.textContent = "BEAMING TO PHYSICAL TIDBYT...";
        let bin = "";
        for (let i = 0; i < pixels.length; i++) bin += String.fromCharCode(pixels[i]);
        try {{
          const res = await fetch("/private/api/tidbyt/doodle", {{
            method: "POST",
            headers: {{ "Content-Type": "application/json" }},
            body: JSON.stringify({{ rgb_b64: btoa(bin) }})
          }});
          const data = await res.json().catch(() => ({{}}));
          if (!res.ok) throw new Error(data.error || "Push failed");
          statusEl.textContent = "BEAMED! LOOK AT YOUR TIDBYT.";
        }} catch (err) {{
          statusEl.textContent = "ERROR: " + err.message;
        }}
      }});

      render();
    }})();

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
  </div>
</body>
</html>"##,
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

#[derive(Deserialize)]
pub struct DoodleBody {
    rgb_b64: String,
}

pub async fn push_tidbyt_doodle(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<DoodleBody>,
) -> impl IntoResponse {
    // Allowed for both Owner and Shared (e.g. you + girlfriend!)
    if let Err(code) = authenticate(&headers, &state) {
        return (code, Json(json!({ "error": "unauthorized" }))).into_response();
    }

    let rgb = match base64::engine::general_purpose::STANDARD.decode(&body.rgb_b64) {
        Ok(bytes) if bytes.len() == 64 * 32 * 3 => bytes,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "expected 64x32 RGB pixel buffer (6144 bytes)" })),
            )
                .into_response();
        }
    };

    match push_doodle_rgb(&state.http, &rgb).await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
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
    fn issues_verifies_and_consumes_single_use_otp() {
        let store = OtpStore::new();
        let code = store.issue("aahan.aggarwal99@gmail.com", Role::Owner, "sec");
        assert_eq!(code.len(), 6);
        assert!(store
            .verify_and_consume("aahan.aggarwal99@gmail.com", "000000", "sec")
            .is_none()
            || code == "000000");
        let role = store.verify_and_consume("aahan.aggarwal99@gmail.com", &code, "sec");
        assert_eq!(role, Some(Role::Owner));
        // Second use must fail
        assert!(store
            .verify_and_consume("aahan.aggarwal99@gmail.com", &code, "sec")
            .is_none());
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
