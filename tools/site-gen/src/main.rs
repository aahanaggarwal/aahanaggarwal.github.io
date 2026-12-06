use anyhow::{bail, Context, Result};
use lightningcss::stylesheet::{ParserOptions, PrinterOptions, StyleSheet};
use minify_html::{minify, Cfg};
use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_minifier::{CompressOptions, Minifier, MinifierOptions};
use oxc_parser::Parser;
use oxc_span::SourceType;
use rayon::prelude::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const DIST_DIR: &str = "dist";

struct PageSpec<'a> {
    out_path: &'a str,
    fragment_path: &'a str,
    title: &'a str,
    description: &'a str,
    page_key: &'a str,
    pause_circuit: bool,
    body_class: &'a str,
    extra_css: Vec<String>,
}

#[derive(Deserialize)]
struct Sand2BuildRecord {
    inputs: BTreeMap<String, String>,
    outputs: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct PicsIndex {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    albums: Vec<Album>,
}

#[derive(Deserialize)]
struct Album {
    name: String,
    images: Vec<String>,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("build") => {
            let skip_sand2_check = args.iter().any(|a| a == "--skip-sand2-check");
            build_site(skip_sand2_check)
        }
        Some("serve") => {
            let port: u16 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(8000);
            serve_dist(port)
        }
        Some(other) => bail!("Unknown subcommand '{other}'. Usage: site-gen [build [--skip-sand2-check] | serve [port]]"),
    }
}

fn build_site(skip_sand2_check: bool) -> Result<()> {
    let start = std::time::Instant::now();
    if !skip_sand2_check {
        verify_sand2_artifacts()?;
    }

    println!("Building aahan.dev into {DIST_DIR}/...");
    if Path::new(DIST_DIR).exists() {
        fs::remove_dir_all(DIST_DIR).context("Failed to clean dist/")?;
    }
    fs::create_dir_all(format!("{DIST_DIR}/assets"))?;

    // 1. Content-hash & minify stylesheets + core JS modules
    let sand2_hash = sand2_bundle_hash()?;
    let main_css_href = build_hashed_css(Path::new("style.css"), "style")?;
    let sand2_css_href = build_hashed_css(Path::new("sand2/style.css"), "sand2")?;
    let main_js_href = build_hashed_js_dir(Path::new("js"), &sand2_hash)?;

    // 2. Render static fragment pages
    let pages = [
        PageSpec {
            out_path: "index.html",
            fragment_path: "site/pages/home.html",
            title: "Aahan Aggarwal",
            description: "Aahan Aggarwal's personal website featuring bio, pictures, and interactive experiments.",
            page_key: "home",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "graph/index.html",
            fragment_path: "site/pages/graph.html",
            title: "Graph - Aahan Aggarwal",
            description: "Interactive implicit equation grapher powered by Rust and WebAssembly.",
            page_key: "graph",
            pause_circuit: true,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "sand/index.html",
            fragment_path: "site/pages/sand.html",
            title: "Physics Sandbox - Aahan Aggarwal",
            description: "Cellular automaton falling sand simulation in Rust and WebAssembly.",
            page_key: "sand",
            pause_circuit: true,
            body_class: "no-scroll",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "sand2/index.html",
            fragment_path: "site/pages/sand2.html",
            title: "Sand Game 2 - Aahan Aggarwal",
            description: "A Lean-defined simulation of matter, heat, phases and chemical reactions in WebAssembly.",
            page_key: "sand2",
            pause_circuit: true,
            body_class: "",
            extra_css: vec![sand2_css_href],
        },
        PageSpec {
            out_path: "pong/index.html",
            fragment_path: "site/pages/pong.html",
            title: "Pong - Aahan Aggarwal",
            description: "Retro Pong powered by Rust and WebAssembly.",
            page_key: "pong",
            pause_circuit: true,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "tron/index.html",
            fragment_path: "site/pages/tron.html",
            title: "Tron - Aahan Aggarwal",
            description: "Multiplayer Tron light cycles powered by Rust/WASM and Cloudflare Durable Objects.",
            page_key: "tron",
            pause_circuit: true,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "tidbyt/index.html",
            fragment_path: "site/pages/tidbyt.html",
            title: "Tidbyt - Aahan Aggarwal",
            description: "Live 64x32 Tidbyt display streamed from callybox.",
            page_key: "tidbyt",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "guestbook/index.html",
            fragment_path: "site/pages/guestbook.html",
            title: "Guestbook - Aahan Aggarwal",
            description: "Terminal signal log backed by callybox.",
            page_key: "guestbook",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "mirror/index.html",
            fragment_path: "site/pages/mirror.html",
            title: "Mirror - Aahan Aggarwal",
            description: "Real-time Rust and WebAssembly CRT webcam filter.",
            page_key: "mirror",
            pause_circuit: true,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "404.html",
            fragment_path: "site/pages/404.html",
            title: "404 - Signal Lost",
            description: "Page not found.",
            page_key: "404",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
    ];

    for page in &pages {
        let fragment = fs::read_to_string(page.fragment_path)
            .with_context(|| format!("Failed to read fragment {}", page.fragment_path))?;
        let html_doc = render_shell(
            page.title,
            page.description,
            &main_css_href,
            &main_js_href,
            &page.extra_css,
            page.page_key,
            page.pause_circuit,
            page.body_class,
            &fragment,
        );
        write_minified_html(&Path::new(DIST_DIR).join(page.out_path), &html_doc)?;
    }

    // 3. Pre-render Pics gallery from pics/index.json
    build_pics(&main_css_href, &main_js_href)?;

    // 4. Minify JS modules & copy static / WASM assets in parallel
    let asset_files = collect_asset_files()?;
    asset_files
        .par_iter()
        .try_for_each(|rel_path| process_asset(rel_path, &sand2_hash))?;

    // 5. Write Cloudflare Pages _headers
    write_cf_headers()?;

    println!(
        "Built {} pages + {} assets in {:.2?}",
        pages.len() + 1,
        asset_files.len(),
        start.elapsed()
    );
    Ok(())
}

fn verify_sand2_artifacts() -> Result<()> {
    let record_text =
        fs::read_to_string("sand2/build.json").context("Missing sand2/build.json")?;
    let record: Sand2BuildRecord =
        serde_json::from_str(&record_text).context("Invalid sand2/build.json")?;

    let mut actual_lean = BTreeSet::new();
    let lean_dir = Path::new("wasm/sand2/lean/Sand2");
    if lean_dir.is_dir() {
        for entry in fs::read_dir(lean_dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("lean") {
                actual_lean.insert(path.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let recorded_lean: BTreeSet<String> = record
        .inputs
        .keys()
        .filter(|k| k.starts_with("wasm/sand2/lean/Sand2/"))
        .cloned()
        .collect();
    if actual_lean != recorded_lean {
        bail!("Sand Game 2 Lean source inventory changed. Rebuild generated artifacts.");
    }

    for (name, expected) in record.inputs.iter().chain(record.outputs.iter()) {
        let path = Path::new(name);
        if !path.is_file() {
            bail!("Sand Game 2 artifact missing: {name}");
        }
        let digest = sha256_hex(&fs::read(path)?);
        if &digest != expected {
            bail!(
                "Sand Game 2 artifact mismatch: {name}. Run ./dev.sh --sand2-only --no-serve and commit rebuilt artifacts."
            );
        }
    }

    println!("Sand Game 2 artifacts verified.");
    Ok(())
}

fn build_hashed_css(src: &Path, stem: &str) -> Result<String> {
    let content = fs::read_to_string(src)
        .with_context(|| format!("Failed to read CSS {}", src.display()))?;
    let stylesheet = StyleSheet::parse(&content, ParserOptions::default())
        .map_err(|e| anyhow::anyhow!("Failed to parse CSS {}: {}", src.display(), e))?;
    let minified = stylesheet.to_css(PrinterOptions {
        minify: true,
        ..PrinterOptions::default()
    })?;
    let hash = &sha256_hex(minified.code.as_bytes())[..8];
    let file_name = format!("{stem}.{hash}.css");
    let dest = Path::new(DIST_DIR).join("assets").join(&file_name);
    fs::write(&dest, minified.code)?;
    Ok(format!("/assets/{file_name}"))
}

fn sand2_bundle_hash() -> Result<String> {
    let mut hasher = Sha256::new();
    for path in [
        "sand2/main.js",
        "sand2/bridge.js",
        "sand2/worker.js",
        "sand2/engine.js",
        "sand2/pkg/sand2.wasm",
    ] {
        let bytes = fs::read(path)
            .with_context(|| format!("Failed to read {path} for Sand 2 cache busting"))?;
        hasher.update(path.as_bytes());
        hasher.update([0u8]);
        hasher.update(&bytes);
    }
    let digest = hasher.finalize();
    let mut hash = String::with_capacity(8);
    for b in &digest[..4] {
        hash.push_str(&format!("{b:02x}"));
    }
    Ok(hash)
}

fn build_hashed_js_dir(src_dir: &Path, sand2_hash: &str) -> Result<String> {
    let mut paths: Vec<PathBuf> = fs::read_dir(src_dir)
        .with_context(|| format!("Failed to read JS dir {}", src_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("js"))
        .collect();
    paths.sort();

    let mut minified_files: Vec<(String, Vec<u8>)> = Vec::with_capacity(paths.len());
    let mut hasher = Sha256::new();
    for path in &paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid JS file name")?
            .to_string();
        let mut out = minify_js_bytes(path)?;
        if name == "router.js" {
            let text = String::from_utf8(out).context("Non-UTF8 minified router.js")?;
            out = text
                .replace("/sand2/main.js", &format!("/sand2/main.js?v={sand2_hash}"))
                .into_bytes();
        }
        hasher.update(name.as_bytes());
        hasher.update([0u8]);
        hasher.update(&out);
        minified_files.push((name, out));
    }

    let digest = hasher.finalize();
    let mut hash = String::with_capacity(8);
    for b in &digest[..4] {
        hash.push_str(&format!("{b:02x}"));
    }

    let out_dir = Path::new(DIST_DIR).join("assets").join("js").join(&hash);
    fs::create_dir_all(&out_dir)?;
    for (name, bytes) in minified_files {
        fs::write(out_dir.join(name), bytes)?;
    }

    Ok(format!("/assets/js/{hash}/main.js"))
}

#[allow(clippy::too_many_arguments)]
fn render_shell(
    title: &str,
    description: &str,
    main_css_href: &str,
    main_js_href: &str,
    extra_css: &[String],
    page_key: &str,
    pause_circuit: bool,
    body_class: &str,
    content_html: &str,
) -> String {
    let mut extra_links = String::new();
    for href in extra_css {
        extra_links.push_str(&format!(
            r#"<link rel="stylesheet" href="{}" data-page-css="1" />"#,
            escape_attr(href)
        ));
    }

    let body_classes = if body_class.is_empty() {
        "crt".to_string()
    } else {
        format!("crt {body_class}")
    };

    let page_css_attr = extra_css.join(",");
    let pause_attr = if pause_circuit { "true" } else { "false" };

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{title}</title>
  <meta name="description" content="{description}" />
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link rel="stylesheet" href="{main_css}" />
  {extra_links}
  <link rel="icon" href="/favicon.ico" type="image/x-icon" />
</head>
<body class="{body_classes}">
  <nav id="top-nav" aria-label="Primary">
    <div class="nav-logo"><a href="/"><span class="nav-logo-dot" aria-hidden="true"></span>AAHAN.DEV</a></div>
    <ul>
      <li><a href="/">Home</a></li>
      <li><a href="/pics/">Pics</a></li>
      <li class="dropdown">
        <button type="button" class="dropbtn" aria-expanded="false" aria-haspopup="true">Tools <span class="drop-caret" aria-hidden="true">▾</span></button>
        <div class="dropdown-content">
          <a href="/graph/"><span>Graph</span><span class="nav-tag">WASM</span></a>
          <a href="/sand/"><span>Sand</span><span class="nav-tag">WASM</span></a>
          <a href="/sand2/"><span>Sand 2</span><span class="nav-tag">LEAN</span></a>
          <a href="/pong/"><span>Pong</span><span class="nav-tag">WASM</span></a>
          <a href="/tron/"><span>Tron</span><span class="nav-tag">LIVE</span></a>
          <a href="/mirror/"><span>Mirror</span><span class="nav-tag">WASM</span></a>
          <a href="/tidbyt/"><span>Tidbyt</span><span class="nav-tag">BOX</span></a>
          <a href="/guestbook/"><span>Guestbook</span><span class="nav-tag">BOX</span></a>
        </div>
      </li>
    </ul>
  </nav>
  <canvas id="circuit"></canvas>
  <div id="cursor"></div>
  <div id="cursor-ring"></div>
  <div id="content" data-page="{page_key}" data-pause-circuit="{pause_attr}" data-body-class="{body_class}" data-page-css="{page_css_attr}">
    {content_html}
  </div>
  <div id="hud-vitals" hidden></div>
  <div id="hud-coords">X: 0000 Y: 0000</div>
  <button id="hud-ping" type="button" hidden title="Toggle callybox telemetry"></button>
  <div id="hud-right">
    <button id="hud-crt" type="button" title="Toggle CRT scanlines">CRT: ON</button>
    <span id="hud-timer">SESSION: 00:00:00</span>
  </div>
  <script type="module" src="{main_js}"></script>
</body>
</html>"#,
        title = escape_html(title),
        description = escape_attr(description),
        main_css = escape_attr(main_css_href),
        main_js = escape_attr(main_js_href),
        extra_links = extra_links,
        body_classes = escape_attr(&body_classes),
        page_key = escape_attr(page_key),
        pause_attr = pause_attr,
        body_class = escape_attr(body_class),
        page_css_attr = escape_attr(&page_css_attr),
        content_html = content_html,
    )
}

fn build_pics(main_css_href: &str, main_js_href: &str) -> Result<()> {
    let raw = fs::read_to_string("pics/index.json").context("Missing pics/index.json")?;
    let mut data: PicsIndex = serde_json::from_str(&raw).context("Invalid pics/index.json")?;

    data.albums.sort_by(|a, b| {
        let ya = extract_year(&a.name);
        let yb = extract_year(&b.name);
        match (ya, yb) {
            (Some(a), Some(b)) => b.cmp(&a),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    });

    let total_photos: usize = data.albums.iter().map(|a| a.images.len()).sum();
    let mut gallery = String::new();
    for album in &data.albums {
        let count = album.images.len();
        gallery.push_str(&format!(
            r#"<details data-album="{name}"><summary><span class="album-title"><span class="album-chevron" aria-hidden="true">▸</span><span>{name}</span></span><span class="album-count">{count} PHOTOS</span></summary><div class="album-images">"#,
            name = escape_html(&album.name),
        ));
        for file in &album.images {
            let (thumb, full) = if data.base_url == "/media" {
                (format!("/media/thumbs/{file}"), format!("/media/full/{file}"))
            } else {
                let src = if file.starts_with("http") {
                    file.clone()
                } else if !data.base_url.is_empty() {
                    format!("{}/{}", data.base_url.trim_end_matches('/'), file)
                } else {
                    format!("/pics/{}/{}", album.name, file)
                };
                (src.clone(), src)
            };
            gallery.push_str(&format!(
                r#"<div class="ascii-container"><img loading="lazy" decoding="async" crossorigin="anonymous" src="{thumb}" data-full-src="{full}" data-album="{album_attr}" alt="{alt}" /><canvas class="ascii-canvas"></canvas></div>"#,
                thumb = escape_attr(&thumb),
                full = escape_attr(&full),
                album_attr = escape_attr(&album.name),
                alt = escape_attr(&format!("{} - {}", album.name, file)),
            ));
        }
        gallery.push_str("</div></details>");
    }

    let fragment = format!(
        r#"<div class="page-shell">
  <header class="page-header">
    <h1><span class="glitch decrypt-effect">Pictures</span></h1>
    <span class="page-meta">{albums} ALBUMS · {total_photos} PHOTOS</span>
  </header>
  <main><div id="gallery">{gallery}</div></main>
</div>
<div id="modal" role="dialog" aria-modal="true" aria-label="Photo viewer">
  <button id="close-modal" class="modal-btn" type="button" aria-label="Close">&times;</button>
  <button id="modal-prev" class="modal-btn" type="button" aria-label="Previous photo">&lt;</button>
  <img id="modal-img" alt="" />
  <button id="modal-next" class="modal-btn" type="button" aria-label="Next photo">&gt;</button>
  <div id="modal-caption"></div>
</div>"#,
        albums = data.albums.len(),
    );

    let html_doc = render_shell(
        "Pictures - Aahan Aggarwal",
        "Photo albums by Aahan Aggarwal.",
        main_css_href,
        main_js_href,
        &[],
        "pics",
        false,
        "",
        &fragment,
    );
    write_minified_html(Path::new("dist/pics/index.html"), &html_doc)
}

fn collect_asset_files() -> Result<Vec<PathBuf>> {
    let static_files = ["favicon.ico", "resume.pdf", "pics/index.json", "sand2/build.json"];
    let mut files: Vec<PathBuf> = static_files
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();

    let asset_dirs = ["graph/pkg", "sand", "sand2", "pong", "tron", "mirror"];
    for dir in asset_dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if matches!(ext, "js" | "wasm") && !name.starts_with('.') {
                files.push(path.to_path_buf());
            }
        }
    }

    Ok(files)
}

fn process_asset(rel_path: &Path, sand2_hash: &str) -> Result<()> {
    let dest = Path::new(DIST_DIR).join(rel_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let ext = rel_path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let name = rel_path.file_name().and_then(|s| s.to_str()).unwrap_or("");

    if ext == "js" && !name.contains(".min.") {
        let rewrite = match rel_path.to_str() {
            Some("sand2/main.js") => Some(("./bridge.js", format!("./bridge.js?v={sand2_hash}"))),
            Some("sand2/bridge.js") => Some(("./worker.js", format!("./worker.js?v={sand2_hash}"))),
            Some("sand2/worker.js") => Some(("./engine.js", format!("./engine.js?v={sand2_hash}"))),
            Some("sand2/engine.js") => Some(("./pkg/sand2.wasm", format!("./pkg/sand2.wasm?v={sand2_hash}"))),
            _ => None,
        };
        if let Some((from, to)) = rewrite {
            let minified = String::from_utf8(minify_js_bytes(rel_path)?)
                .with_context(|| format!("Non-UTF8 minified {}", rel_path.display()))?;
            fs::write(&dest, minified.replace(from, &to))?;
            Ok(())
        } else {
            minify_js_file(rel_path, &dest)
        }
    } else {
        fs::copy(rel_path, &dest)?;
        Ok(())
    }
}

fn write_minified_html(dest: &Path, html_src: &str) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let cfg = Cfg {
        minify_js: true,
        minify_css: true,
        keep_comments: false,
        ..Cfg::default()
    };
    let out = minify(html_src.as_bytes(), &cfg);
    fs::write(dest, out)?;
    Ok(())
}

fn minify_js_bytes(src: &Path) -> Result<Vec<u8>> {
    let source_text = fs::read_to_string(src)?;
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(src)
        .unwrap_or_default()
        .with_module(true);

    let ret = Parser::new(&allocator, &source_text, source_type).parse();
    if !ret.errors.is_empty() {
        eprintln!("Warning: JS parse error in {}, copying raw", src.display());
        return Ok(source_text.as_bytes().to_vec());
    }

    let mut program = ret.program;
    Minifier::new(MinifierOptions {
        mangle: true,
        compress: CompressOptions {
            drop_console: false,
            ..CompressOptions::default()
        },
    })
    .build(&allocator, &mut program);

    let minified = Codegen::new()
        .with_options(CodegenOptions {
            minify: true,
            ..CodegenOptions::default()
        })
        .build(&program);

    Ok(minified.source_text.into_bytes())
}

fn minify_js_file(src: &Path, dest: &Path) -> Result<()> {
    let bytes = minify_js_bytes(src)?;
    fs::write(dest, bytes)?;
    Ok(())
}

fn write_cf_headers() -> Result<()> {
    let headers = "\
/*
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  X-Frame-Options: SAMEORIGIN

/assets/*
  Cache-Control: public, max-age=31536000, immutable

/*.wasm
  Cache-Control: public, max-age=0, must-revalidate
";
    fs::write(Path::new(DIST_DIR).join("_headers"), headers)?;
    Ok(())
}

fn extract_year(name: &str) -> Option<u32> {
    let suffix = name.rsplit('-').next()?;
    if suffix.len() == 4 && suffix.chars().all(|c| c.is_ascii_digit()) {
        suffix.parse().ok()
    } else {
        None
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(input: &str) -> String {
    escape_html(input).replace('"', "&quot;")
}

// --- Zero-dependency Rust static dev server ---

fn serve_dist(port: u16) -> Result<()> {
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).with_context(|| format!("Failed to bind {addr}"))?;
    println!("Serving {DIST_DIR}/ at http://{addr}/ (no-cache)");

    for stream in listener.incoming().flatten() {
        std::thread::spawn(|| {
            let _ = handle_http(stream);
        });
    }
    Ok(())
}

fn handle_http(mut stream: TcpStream) -> Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut headers_raw = Vec::new();
    let mut content_length: usize = 0;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
        headers_raw.push(line.clone());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");

    // Proxy /api/* and /private* to local aahan-box (127.0.0.1:8780) during local dev
    if raw_target.starts_with("/api/") || raw_target == "/private" || raw_target.starts_with("/private/") {
        let mut req_body = vec![0u8; content_length];
        if content_length > 0 {
            reader.read_exact(&mut req_body)?;
        }
        return proxy_local_box(&mut stream, method, raw_target, &headers_raw, &req_body);
    }

    // Proxy /media/* same-origin from live R2 CDN during local dev so /pics/ images
    // and crossorigin="anonymous" ASCII hover canvases both work with zero CORS issues
    if raw_target.starts_with("/media/") {
        let url = format!("https://aahan.dev{raw_target}");
        let output = std::process::Command::new("curl")
            .args(["-fsSL", &url])
            .output();
        return match output {
            Ok(out) if out.status.success() => {
                let mime = if raw_target.ends_with(".json") {
                    "application/json; charset=utf-8"
                } else if raw_target.ends_with(".webp") {
                    "image/webp"
                } else {
                    "image/jpeg"
                };
                write_response(&mut stream, 200, mime, &out.stdout, method == "HEAD")
            }
            _ => write_response(&mut stream, 404, "text/plain", b"Media not found", method == "HEAD"),
        };
    }

    if method != "GET" && method != "HEAD" {
        return write_response(&mut stream, 405, "text/plain", b"Method Not Allowed", method == "HEAD");
    }

    let req_path = raw_target.split('?').next().unwrap_or("/");
    let clean_rel = sanitize_url_path(req_path);
    let base = Path::new(DIST_DIR);
    let candidate = base.join(&clean_rel);

    let (status, file_path) = if candidate.is_file() {
        (200, candidate)
    } else if candidate.join("index.html").is_file() {
        (200, candidate.join("index.html"))
    } else {
        (404, base.join("404.html"))
    };

    let body = fs::read(&file_path).unwrap_or_else(|_| b"Not Found".to_vec());
    let mime = mime_for_path(&file_path);
    write_response(&mut stream, status, mime, &body, method == "HEAD")
}

fn proxy_local_box(
    client: &mut TcpStream,
    method: &str,
    target: &str,
    headers_raw: &[String],
    req_body: &[u8],
) -> Result<()> {
    let Ok(mut upstream) = TcpStream::connect("127.0.0.1:8780") else {
        return write_response(
            client,
            503,
            "application/json; charset=utf-8",
            br#"{"ok":false,"error":"local aahan-box offline"}"#,
            method == "HEAD",
        );
    };

    let origin_secret = std::env::var("HOME")
        .ok()
        .and_then(|h| fs::read_to_string(Path::new(&h).join(".config/aahan-box/config.json")).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("origin_secret")?.as_str().map(String::from))
        .unwrap_or_default();

    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:8780\r\nConnection: close\r\n");
    if !origin_secret.is_empty() {
        req.push_str(&format!("x-aahan-origin-secret: {origin_secret}\r\n"));
    }
    for h in headers_raw {
        let lower = h.to_ascii_lowercase();
        if lower.starts_with("host:") || lower.starts_with("connection:") {
            continue;
        }
        req.push_str(h);
    }
    req.push_str("\r\n");
    upstream.write_all(req.as_bytes())?;
    if !req_body.is_empty() {
        upstream.write_all(req_body)?;
    }
    upstream.flush()?;

    let mut resp_bytes = Vec::new();
    upstream.read_to_end(&mut resp_bytes)?;
    client.write_all(&resp_bytes)?;
    Ok(())
}

fn sanitize_url_path(req_path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in Path::new(req_path.trim_start_matches('/')).components() {
        if let Component::Normal(seg) = comp {
            out.push(seg);
        }
    }
    out
}

fn mime_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store, no-cache, must-revalidate\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !head_only {
        stream.write_all(body)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_album_year() {
        assert_eq!(extract_year("chicago-2018"), Some(2018));
        assert_eq!(extract_year("grand-canyon-2021"), Some(2021));
        assert_eq!(extract_year("misc"), None);
    }

    #[test]
    fn sanitizes_traversal_paths() {
        assert_eq!(sanitize_url_path("/../../etc/passwd"), PathBuf::from("etc/passwd"));
    }
}
