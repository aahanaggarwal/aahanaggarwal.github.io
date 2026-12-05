use crate::r2::process_photo_to_webp;
use crate::smtp::send_otp_email;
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
    * { box-sizing: border-box; }
    body {
      background: #0a0a0a;
      color: #00ff41;
      font-family: "Fira Code", monospace;
      margin: 0;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 1.5rem;
    }
    body::before {
      content: " ";
      position: fixed;
      inset: 0;
      background: linear-gradient(rgba(18,16,16,0) 50%, rgba(0,0,0,0.25) 50%);
      background-size: 100% 2px;
      pointer-events: none;
    }
    .card {
      width: 100%;
      max-width: 420px;
      border: 1px solid #00ff41;
      box-shadow: 0 0 24px rgba(0, 255, 65, 0.25);
      padding: 2rem;
      background: rgba(10, 10, 10, 0.96);
      position: relative;
      z-index: 1;
    }
    h1 {
      margin: 0 0 0.4rem 0;
      font-size: 1.5rem;
      letter-spacing: 0.1em;
      text-shadow: 0 0 10px rgba(0, 255, 65, 0.7);
    }
    .sub { opacity: 0.65; font-size: 0.85rem; margin: 0 0 1.5rem 0; }
    label { display: block; font-size: 0.8rem; opacity: 0.8; margin-bottom: 0.35rem; letter-spacing: 0.08em; }
    input {
      width: 100%;
      background: rgba(0, 255, 65, 0.05);
      border: 1px solid #00ff41;
      color: #00ff41;
      font-family: inherit;
      font-size: 0.95rem;
      padding: 0.6rem 0.75rem;
      margin-bottom: 1rem;
      outline: none;
    }
    input#code {
      font-size: 1.4rem;
      letter-spacing: 0.45em;
      text-align: center;
    }
    input:focus {
      background: rgba(0, 255, 65, 0.12);
      box-shadow: 0 0 10px rgba(0, 255, 65, 0.4);
    }
    button {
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
    }
    button:hover:not(:disabled) {
      background: #00ff41;
      color: #0a0a0a;
      box-shadow: 0 0 15px rgba(0, 255, 65, 0.7);
    }
    button:disabled { opacity: 0.4; cursor: not-allowed; }
    .link-btn {
      margin-top: 0.75rem;
      border: none;
      font-size: 0.8rem;
      padding: 0.35rem;
      opacity: 0.75;
    }
    .link-btn:hover { background: transparent; color: #00ff41; box-shadow: none; text-decoration: underline; opacity: 1; }
    #login-status { margin-top: 1rem; font-size: 0.85rem; min-height: 1.2em; }
    .err { color: #ff5555; }
    .back { display: inline-block; margin-top: 1.25rem; font-size: 0.85rem; color: #00ff41; opacity: 0.75; text-decoration: none; }
    .back:hover { opacity: 1; text-decoration: underline; }
    [hidden] { display: none !important; }
  </style>
</head>
<body>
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
    <a class="back" href="/">&lt;&lt; Return to aahan.dev</a>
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
