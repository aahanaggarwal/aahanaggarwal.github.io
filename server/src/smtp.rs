use anyhow::{bail, Context, Result};
use base64::Engine;
use rustls::RootCertStore;
use rustls_pki_types::ServerName;
use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

#[derive(Deserialize)]
struct SmtpConfig {
    status: String,
    smtp_host: String,
    smtp_port: u16,
    smtp_username: String,
    smtp_password: String,
}

/// Sends a single-use 6-digit OTP email via STARTTLS (certificate-verified)
/// using the existing callybox SMTP2GO config outside the repo.
pub async fn send_otp_email(config_path: &Path, to_email: &str, code: &str) -> Result<()> {
    if to_email.contains('\r') || to_email.contains('\n') || !to_email.contains('@') {
        bail!("Invalid recipient address");
    }

    let raw = std::fs::read_to_string(config_path)
        .with_context(|| format!("Failed to read SMTP config {}", config_path.display()))?;
    let cfg: SmtpConfig = serde_json::from_str(&raw).context("Invalid SMTP config JSON")?;
    if cfg.status != "ready" {
        bail!("SMTP config is not ready");
    }

    let fut = send_starttls(&cfg, to_email, code);
    tokio::time::timeout(Duration::from_secs(25), fut)
        .await
        .context("SMTP timeout")?
}

async fn send_starttls(cfg: &SmtpConfig, to_email: &str, code: &str) -> Result<()> {
    let addr = format!("{}:{}", cfg.smtp_host, cfg.smtp_port);
    let tcp = TcpStream::connect(&addr)
        .await
        .with_context(|| format!("Failed connecting to SMTP {addr}"))?;

    let mut plain = BufReader::new(tcp);
    expect_code(&mut plain, "220").await?;
    send_cmd(&mut plain, "EHLO aahan.dev").await?;
    expect_code(&mut plain, "250").await?;
    send_cmd(&mut plain, "STARTTLS").await?;
    expect_code(&mut plain, "220").await?;

    let tcp = plain.into_inner();
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls_cfg = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(tls_cfg));
    let server_name = ServerName::try_from(cfg.smtp_host.clone())
        .map_err(|_| anyhow::anyhow!("Invalid SMTP host"))?;
    let tls_stream = connector
        .connect(server_name, tcp)
        .await
        .context("STARTTLS handshake failed")?;

    let mut tls = BufReader::new(tls_stream);
    send_cmd(&mut tls, "EHLO aahan.dev").await?;
    expect_code(&mut tls, "250").await?;

    let auth_raw = format!("\0{}\0{}", cfg.smtp_username, cfg.smtp_password);
    let auth_b64 = base64::engine::general_purpose::STANDARD.encode(auth_raw.as_bytes());
    send_cmd(&mut tls, &format!("AUTH PLAIN {auth_b64}")).await?;
    expect_code(&mut tls, "235").await?;

    send_cmd(&mut tls, "MAIL FROM:<me@aahan.dev>").await?;
    expect_code(&mut tls, "250").await?;
    send_cmd(&mut tls, &format!("RCPT TO:<{to_email}>")).await?;
    expect_code(&mut tls, "250").await?;
    send_cmd(&mut tls, "DATA").await?;
    expect_code(&mut tls, "354").await?;

    let date = chrono::Utc::now().to_rfc2822();
    let msg = format!(
        "From: aahan.dev <me@aahan.dev>\r\n\
         To: <{to_email}>\r\n\
         Subject: Your aahan.dev login code: {code}\r\n\
         Date: {date}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         Your one-time login code for aahan.dev/private is:\r\n\
         \r\n\
         {code}\r\n\
         \r\n\
         This code expires in 10 minutes and can only be used once.\r\n\
         If you didn't request this, you can safely ignore this email.\r\n\
         .\r\n"
    );
    tls.get_mut().write_all(msg.as_bytes()).await?;
    tls.get_mut().flush().await?;
    expect_code(&mut tls, "250").await?;

    let _ = send_cmd(&mut tls, "QUIT").await;
    Ok(())
}

async fn send_cmd<S>(stream: &mut BufReader<S>, cmd: &str) -> Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    stream.get_mut().write_all(cmd.as_bytes()).await?;
    stream.get_mut().write_all(b"\r\n").await?;
    stream.get_mut().flush().await?;
    Ok(())
}

async fn expect_code<S>(reader: &mut BufReader<S>, expected: &str) -> Result<()>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            bail!("SMTP connection closed unexpectedly");
        }
        let bytes = line.as_bytes();
        if bytes.len() < 4 {
            bail!("Malformed SMTP response");
        }
        let code = &line[..3];
        if code != expected {
            bail!("SMTP expected {expected}, got {code}");
        }
        if bytes[3] == b' ' {
            return Ok(());
        }
    }
}
