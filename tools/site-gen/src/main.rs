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

    // 1. Content-hash & minify stylesheets + core JS modules + copy self-hosted fonts & shelf covers
    let sand2_hash = sand2_bundle_hash()?;
    let pics_index = load_sorted_pics_index()?;
    copy_fonts()?;
    copy_covers()?;
    let main_css_href = build_hashed_css(Path::new("style.css"), "style")?;
    let sand2_css_href = build_hashed_css(Path::new("sand2/style.css"), "sand2")?;
    let main_js_href = build_hashed_js_dir(Path::new("js"), &sand2_hash)?;
    let photo_shelf_html = render_home_photo_shelf(&pics_index);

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
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "sand/index.html",
            fragment_path: "site/pages/sand.html",
            title: "Physics Sandbox - Aahan Aggarwal",
            description: "Cellular automaton falling sand simulation in Rust and WebAssembly.",
            page_key: "sand",
            pause_circuit: false,
            body_class: "no-scroll",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "sand2/index.html",
            fragment_path: "site/pages/sand2.html",
            title: "Sand Game 2 - Aahan Aggarwal",
            description: "A Lean-defined simulation of matter, heat, phases and chemical reactions in WebAssembly.",
            page_key: "sand2",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![sand2_css_href],
        },
        PageSpec {
            out_path: "pong/index.html",
            fragment_path: "site/pages/pong.html",
            title: "Pong - Aahan Aggarwal",
            description: "Retro Pong powered by Rust and WebAssembly.",
            page_key: "pong",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        },
        PageSpec {
            out_path: "tron/index.html",
            fragment_path: "site/pages/tron.html",
            title: "Tron - Aahan Aggarwal",
            description: "Multiplayer Tron light cycles powered by Rust/WASM and Cloudflare Durable Objects.",
            page_key: "tron",
            pause_circuit: false,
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
            pause_circuit: false,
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
        let mut fragment = fs::read_to_string(page.fragment_path)
            .with_context(|| format!("Failed to read fragment {}", page.fragment_path))?;
        if page.page_key == "home" {
            fragment = fragment.replace("<!--PHOTO_SHELF-->", &photo_shelf_html);
        }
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
    build_pics(&main_css_href, &main_js_href, &pics_index)?;

    // 4. Minify JS modules & copy static / WASM assets in parallel
    let asset_files = collect_asset_files()?;
    asset_files
        .par_iter()
        .try_for_each(|rel_path| process_asset(rel_path, &sand2_hash))?;

    // 5. Generate agent discovery artifacts (llms.txt, /.well-known/ard.json, robots.txt) & Cloudflare _headers
    write_llms_txt(&pages, &pics_index)?;
    write_ard_manifest()?;
    write_robots_txt()?;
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

    let js_dir = main_js_href.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut module_preloads = String::new();
    if !js_dir.is_empty() {
        for m in [
            "circuit.js",
            "effects.js",
            "hud.js",
            "nav.js",
            "router.js",
            "sfx.js",
            "webmcp.js",
        ] {
            module_preloads.push_str(&format!(
                r#"<link rel="modulepreload" href="{js_dir}/{m}" />"#
            ));
        }
        if page_key == "home" {
            module_preloads.push_str(&format!(
                r#"<link rel="modulepreload" href="{js_dir}/home.js" />"#
            ));
        }
    }

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{title}</title>
  <meta name="description" content="{description}" />
  <link rel="ard" href="/.well-known/ard.json" type="application/json" />
  <link rel="alternate" type="text/markdown" title="LLM site guide" href="/llms.txt" />
  <link rel="preload" as="font" type="font/woff2" href="/assets/fonts/fira-code-latin.woff2" crossorigin />
  <link rel="preload" as="font" type="font/woff2" href="/assets/fonts/instrument-serif-regular-latin.woff2" crossorigin />
  <link rel="preload" as="font" type="font/woff2" href="/assets/fonts/instrument-serif-italic-latin.woff2" crossorigin />
  <link rel="stylesheet" href="{main_css}" />
  {extra_links}
  {module_preloads}
  <link rel="icon" href="/favicon.ico" type="image/x-icon" />
</head>
<body class="{body_classes}">
  <svg width="0" height="0" style="position:absolute" aria-hidden="true">
    <defs>
      <filter id="chemHalftone" color-interpolation-filters="sRGB">
        <feColorMatrix type="matrix" values="0.09 0.16 0.03 0 0 0.34 0.68 0.14 0 0 0.12 0.24 0.06 0 0 0 0 0 1 0" result="mono" />
        <feComponentTransfer in="mono">
          <feFuncR type="discrete" tableValues="0.02 0.06 0.14 0.28" />
          <feFuncG type="discrete" tableValues="0.04 0.24 0.56 0.92" />
          <feFuncB type="discrete" tableValues="0.03 0.11 0.26 0.44" />
        </feComponentTransfer>
      </filter>
    </defs>
  </svg>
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
      <li><a href="/private/">Private</a></li>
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
  <button id="hud-ping" type="button" hidden aria-label="Toggle callybox telemetry" title="Toggle callybox telemetry"></button>
  <div id="hud-right">
    <span id="hud-timer">SESSION 00:00:00</span>
  </div>
  <script type="module" src="{main_js}"></script>
</body>
</html>"#,
        title = escape_html(title),
        description = escape_attr(description),
        main_css = escape_attr(main_css_href),
        main_js = escape_attr(main_js_href),
        extra_links = extra_links,
        module_preloads = module_preloads,
        body_classes = escape_attr(&body_classes),
        page_key = escape_attr(page_key),
        pause_attr = pause_attr,
        body_class = escape_attr(body_class),
        page_css_attr = escape_attr(&page_css_attr),
        content_html = content_html,
    )
}

fn copy_fonts() -> Result<()> {
    let src = Path::new("fonts");
    if !src.is_dir() {
        return Ok(());
    }
    let dest_dir = Path::new(DIST_DIR).join("assets").join("fonts");
    fs::create_dir_all(&dest_dir)?;
    for entry in fs::read_dir(src)? {
        let path = entry?.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("woff2") {
            let name = path.file_name().context("Invalid font filename")?;
            fs::copy(&path, dest_dir.join(name))?;
        }
    }
    Ok(())
}

fn copy_covers() -> Result<()> {
    let src = Path::new("covers");
    if !src.is_dir() {
        return Ok(());
    }
    let dest_dir = Path::new(DIST_DIR).join("assets").join("covers");
    fs::create_dir_all(&dest_dir)?;
    for entry in fs::read_dir(src)? {
        let path = entry?.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("webp") {
            let name = path.file_name().context("Invalid cover filename")?;
            fs::copy(&path, dest_dir.join(name))?;
        }
    }
    Ok(())
}

fn format_album_title(slug: &str) -> (String, String) {
    let parts: Vec<&str> = slug.split('-').collect();
    let (place_parts, yr) = if let Some(last) = parts.last() {
        if last.len() == 4 && last.chars().all(|c| c.is_ascii_digit()) {
            (&parts[..parts.len() - 1], (*last).to_string())
        } else {
            (&parts[..], String::new())
        }
    } else {
        (&parts[..], String::new())
    };
    let place = place_parts
        .iter()
        .map(|w| {
            if *w == "dc" {
                "D.C.".to_string()
            } else if *w == "tromso" {
                "Tromsø".to_string()
            } else {
                let mut ch = w.chars();
                match ch.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    (place, yr)
}

fn load_sorted_pics_index() -> Result<PicsIndex> {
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
    Ok(data)
}

fn render_home_photo_shelf(data: &PicsIndex) -> String {
    // Cohesive flat matte archival bookcloth palette (zero gradients) + natural height variation
    let cloths = ["#090f0b", "#0d1610", "#080d0a", "#101a13", "#0a120d", "#0c150f"];
    let heights = [322, 304, 330, 312, 298, 326, 316, 302, 328, 308, 318, 296, 324];
    let default_open = data
        .albums
        .iter()
        .position(|a| a.name == "india-2023")
        .unwrap_or(0);

    let mut out = String::from(r#"<div class="library-stage" id="photo-shelf">"#);
    for (i, album) in data.albums.iter().enumerate() {
        let (place, yr) = format_album_title(&album.name);
        let short_yr = if yr.len() == 4 { format!("’{}", &yr[2..]) } else { yr.clone() };
        let count = album.images.len();
        let spine_w = (40 + count).clamp(44, 58);
        let book_h = heights[i % heights.len()];
        let cloth = cloths[i % cloths.len()];
        let first_img = album.images.first().map(|s| s.as_str()).unwrap_or("");
        let swatch_local = format!("covers/{}-swatch.webp", album.name);
        let cover_local = format!("covers/{}.webp", album.name);
        let swatch_src = if Path::new(&swatch_local).is_file() {
            format!("/assets/covers/{}-swatch.webp", album.name)
        } else {
            format!("/media/thumbs/{first_img}")
        };
        let cover_src = if Path::new(&cover_local).is_file() {
            format!("/assets/covers/{}.webp", album.name)
        } else {
            format!("/media/thumbs/{first_img}")
        };
        let r2_fallback = format!("https://aahan.dev/media/thumbs/{first_img}");
        let is_open = i == default_open;
        let open_cls = if is_open { " open" } else { "" };
        let expanded = if is_open { "true" } else { "false" };
        let blank_gif = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
        let (cov_img_attrs, loupe_attrs) = if is_open {
            (
                format!(
                    r#"src="{c}" width="252" height="250" fetchpriority="high" decoding="async""#,
                    c = escape_attr(&cover_src)
                ),
                format!(
                    r#"style="background-image:url('{c}')""#,
                    c = escape_attr(&cover_src)
                ),
            )
        } else {
            (
                format!(
                    r#"src="{blank_gif}" data-cover-src="{c}" width="252" height="250" decoding="async""#,
                    c = escape_attr(&cover_src)
                ),
                format!(r#"data-loupe-src="{c}""#, c = escape_attr(&cover_src)),
            )
        };

        out.push_str(&format!(
            r#"<article class="book{open_cls}" data-album="{slug}" data-interactive="1" aria-expanded="{expanded}" style="--spine-w:{spine_w}px;--book-h:{book_h}px;--cloth:{cloth}"><div class="book-body"><div class="book-spine"><span class="spine-cap">{idx:02}</span><div class="spine-swatch"><img src="{swatch}" data-r2-fallback="{fb}" alt="" width="58" height="22" loading="lazy" decoding="async" /></div><span class="spine-title">{place}</span><span class="spine-foot">{short_yr}</span></div><div class="book-cover"><div class="cov-head"><span class="cov-title">{place}</span><span class="cov-yr">{yr}</span></div><div class="cov-plate"><img class="cov-img" {cov_img_attrs} data-r2-fallback="{fb}" alt="{slug}" /><div class="cov-screen"></div><div class="cov-loupe" {loupe_attrs} data-r2-fallback="{fb}"></div></div><div class="cov-foot"><span>{count} frames</span><a href="/pics/#{slug}">/pics/ →</a></div></div></div></article>"#,
            idx = i + 1,
            slug = escape_attr(&album.name),
            place = escape_html(&place),
            yr = escape_html(&yr),
            short_yr = escape_html(&short_yr),
            swatch = escape_attr(&swatch_src),
            fb = escape_attr(&r2_fallback),
        ));
    }
    out.push_str("</div>");
    out
}

fn build_pics(main_css_href: &str, main_js_href: &str, data: &PicsIndex) -> Result<()> {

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
    <h1>Pictures</h1>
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

fn build_llms_txt(pages: &[PageSpec<'_>], pics: &PicsIndex) -> String {
    let total_photos: usize = pics.albums.iter().map(|a| a.images.len()).sum();
    let mut out = String::new();
    out.push_str("# Aahan Aggarwal (aahan.dev)\n\n");
    out.push_str(
        "> Personal website of Aahan Aggarwal, Frontier Engineer at Augur (previously Meta and Purdue CS). Features travel photography, Rust/WebAssembly/Lean interactive experiments, and live hardware and guestbook widgets backed by callybox.\n\n",
    );
    out.push_str(
        "Contact: me@aahan.dev. Resume: https://aahan.dev/resume.pdf. Machine-readable agent capabilities are published in the ARD manifest at https://aahan.dev/.well-known/ard.json, and browser-based AI agents can invoke structured WebMCP tools directly via `document.modelContext` / `navigator.modelContext` on any page.\n\n",
    );

    out.push_str("## Profile & Gallery\n");
    out.push_str("- [Home](https://aahan.dev/): Bio, current role at Augur, past roles at Meta (Glean code search/indexing, Mobile GraphQL Runtime, AR/VR Release Infrastructure), Purdue CS degrees, and interactive photo shelf.\n");
    out.push_str(&format!(
        "- [Pictures](https://aahan.dev/pics/): {} travel photography albums ({} photos) with lightbox viewer and ASCII hover mode.\n",
        pics.albums.len(),
        total_photos
    ));
    out.push_str("- [Resume](https://aahan.dev/resume.pdf): PDF resume for Aahan Aggarwal.\n\n");

    out.push_str("## Interactive Experiments\n");
    for page in pages {
        if matches!(
            page.page_key,
            "graph" | "sand" | "sand2" | "pong" | "tron" | "mirror"
        ) {
            let route = format!("/{}/", page.page_key);
            let label = page
                .title
                .split(" - ")
                .next()
                .unwrap_or(page.title);
            out.push_str(&format!(
                "- [{label}](https://aahan.dev{route}): {}\n",
                page.description
            ));
        }
    }
    out.push('\n');

    out.push_str("## Live Widgets & Public APIs\n");
    out.push_str("- [Tidbyt](https://aahan.dev/tidbyt/): Live 64x32 LED Tidbyt display streamed from callybox.\n");
    out.push_str("- [Guestbook](https://aahan.dev/guestbook/): Public terminal signal log backed by callybox; also exposes declarative WebMCP form attributes.\n");
    out.push_str("- [Callybox Ping API](https://aahan.dev/api/ping): `GET` JSON health check and server uptime.\n");
    out.push_str("- [Callybox Vitals API](https://aahan.dev/api/vitals): `GET` JSON live CPU, load average, memory, temperature, and uptime telemetry.\n");
    out.push_str("- [Tidbyt State API](https://aahan.dev/api/tidbyt/state.json): `GET` JSON display state, frame version, and device freshness timestamps.\n");
    out.push_str("- [Tidbyt Frame Image](https://aahan.dev/api/tidbyt/display.webp): `GET` live 64x32 WebP image currently shown on the Tidbyt.\n");
    out.push_str("- [Guestbook API](https://aahan.dev/api/guestbook): `GET` recent entries or `POST` `{ \"name\": \"...\", \"message\": \"...\" }` (name max 40 chars, message max 280 chars; rate-limited).\n");
    out.push_str("- [Photo Albums Index](https://aahan.dev/pics/index.json): `GET` JSON catalog of photo albums and image paths.\n\n");

    out.push_str("## Agent Interfaces\n");
    out.push_str("- [ARD Manifest](https://aahan.dev/.well-known/ard.json): Agentic Resource Discovery v1.0 catalog describing machine-readable docs, APIs, and browser WebMCP capabilities.\n");
    out.push_str("- [WebMCP Site Tools](https://aahan.dev/): Browser-native imperative tools (`get_site_info`, `navigate_to_page`, `list_photo_albums`, `get_callybox_status`, `get_tidbyt_status`, `read_guestbook`, `sign_guestbook`, plus page-scoped `plot_graph_equation` on `/graph/` and `set_sand2_experiment` on `/sand2/`). Mutating guestbook writes require explicit human confirmation.\n\n");

    out.push_str("## Optional\n");
    out.push_str("- [GitHub](https://github.com/aahanaggarwal/): Open-source repositories and site source (`aahanaggarwal/aahanaggarwal.github.io`).\n");
    out.push_str("- [LinkedIn](https://www.linkedin.com/in/aahanaggarwal99/): Professional profile.\n");
    out.push_str("- [X / Twitter](https://twitter.com/aahanaggarwal): Social profile.\n");
    out.push_str("- [Instagram](https://www.instagram.com/aahan.aggarwal99/): Photography and updates.\n");
    if !pics.albums.is_empty() {
        let album_links: Vec<String> = pics
            .albums
            .iter()
            .map(|a| {
                let (place, yr) = format_album_title(&a.name);
                let title = if yr.is_empty() {
                    place
                } else {
                    format!("{place} {yr}")
                };
                format!("[{title}](https://aahan.dev/pics/#{}) ({})", a.name, a.images.len())
            })
            .collect();
        out.push_str(&format!("- Photo Albums: {}\n", album_links.join(", ")));
    }
    out
}

fn write_llms_txt(pages: &[PageSpec<'_>], pics: &PicsIndex) -> Result<()> {
    let content = build_llms_txt(pages, pics);
    fs::write(Path::new(DIST_DIR).join("llms.txt"), content)?;
    Ok(())
}

fn build_ard_manifest_json() -> serde_json::Value {
    serde_json::json!({
        "specVersion": "1.0",
        "host": {
            "displayName": "Aahan Aggarwal (aahan.dev)",
            "identifier": "did:web:aahan.dev",
            "documentationUrl": "https://aahan.dev/llms.txt"
        },
        "entries": [
            {
                "identifier": "urn:air:aahan.dev:docs:llms-txt",
                "displayName": "aahan.dev LLM Site Guide",
                "type": "text/markdown",
                "url": "https://aahan.dev/llms.txt",
                "description": "Concise Markdown index of Aahan Aggarwal's bio, experience, travel photography, Rust/WASM/Lean interactive experiments, and public callybox APIs.",
                "capabilities": [
                    "site_overview",
                    "bio",
                    "projects_index",
                    "api_documentation"
                ],
                "representativeQueries": [
                    "Who is Aahan Aggarwal and where does he work?",
                    "What interactive WebAssembly projects are on aahan.dev?",
                    "What public APIs and endpoints does aahan.dev expose?"
                ]
            },
            {
                "identifier": "urn:air:aahan.dev:webmcp:site-tools",
                "displayName": "aahan.dev Browser WebMCP Tools",
                "type": "text/html",
                "url": "https://aahan.dev/",
                "description": "Client-side WebMCP tools registered via document.modelContext / navigator.modelContext for SPA navigation, site info, photo album browsing, live callybox and Tidbyt status, guestbook reading/signing (with user confirmation), equation plotting on /graph/, and Sand Game 2 control on /sand2/.",
                "capabilities": [
                    "get_site_info",
                    "navigate_to_page",
                    "list_photo_albums",
                    "get_callybox_status",
                    "get_tidbyt_status",
                    "read_guestbook",
                    "sign_guestbook",
                    "plot_graph_equation",
                    "set_sand2_experiment"
                ],
                "representativeQueries": [
                    "Navigate to the Sand Game 2 experiment on aahan.dev",
                    "Check if callybox is online and what is on Aahan's Tidbyt",
                    "Read recent messages in Aahan's guestbook or sign it",
                    "Plot an implicit equation on aahan.dev/graph"
                ]
            },
            {
                "identifier": "urn:air:aahan.dev:api:guestbook",
                "displayName": "aahan.dev Guestbook Signal Log API",
                "type": "application/json",
                "url": "https://aahan.dev/api/guestbook",
                "description": "Public JSON endpoint for reading recent transmissions (GET) or posting a new message (POST with name up to 40 chars and message up to 280 chars) to the callybox guestbook.",
                "capabilities": [
                    "read_guestbook",
                    "sign_guestbook"
                ],
                "representativeQueries": [
                    "Read the latest entries in Aahan's guestbook",
                    "Leave a message in the aahan.dev guestbook"
                ]
            },
            {
                "identifier": "urn:air:aahan.dev:api:callybox-vitals",
                "displayName": "Callybox Live Telemetry API",
                "type": "application/json",
                "url": "https://aahan.dev/api/vitals",
                "description": "Public read-only JSON telemetry from Aahan's home server (callybox), including CPU usage, load average, RAM usage, uptime, and temperature.",
                "capabilities": [
                    "callybox_vitals",
                    "server_telemetry"
                ],
                "representativeQueries": [
                    "Is callybox online right now?",
                    "What are callybox's current CPU, RAM, and uptime stats?"
                ]
            },
            {
                "identifier": "urn:air:aahan.dev:data:photo-albums",
                "displayName": "aahan.dev Photo Albums Index",
                "type": "application/json",
                "url": "https://aahan.dev/pics/index.json",
                "description": "JSON catalog of Aahan Aggarwal's travel photo albums and image paths hosted under /media/.",
                "capabilities": [
                    "list_photo_albums",
                    "browse_photos"
                ],
                "representativeQueries": [
                    "What travel photo albums are on aahan.dev?",
                    "List photos from Aahan's Japan 2024 or Tromso 2026 album"
                ]
            }
        ]
    })
}

fn write_ard_manifest() -> Result<()> {
    let manifest = build_ard_manifest_json();
    let well_known = Path::new(DIST_DIR).join(".well-known");
    fs::create_dir_all(&well_known)?;
    let mut rendered = serde_json::to_string_pretty(&manifest)?;
    rendered.push('\n');
    fs::write(well_known.join("ard.json"), rendered)?;
    Ok(())
}

fn build_robots_txt() -> &'static str {
    "\
User-agent: *
Allow: /
Disallow: /private/

# Agentic Resource Discovery (ARD) & LLM site guide
Agentmap: https://aahan.dev/.well-known/ard.json
# LLMs: https://aahan.dev/llms.txt
"
}

fn write_robots_txt() -> Result<()> {
    fs::write(Path::new(DIST_DIR).join("robots.txt"), build_robots_txt())?;
    Ok(())
}

fn write_cf_headers() -> Result<()> {
    let headers = "\
/*
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  X-Frame-Options: SAMEORIGIN
  Strict-Transport-Security: max-age=31536000; includeSubDomains
  Cross-Origin-Opener-Policy: same-origin
  Link: </.well-known/ard.json>; rel=\"ard\", </llms.txt>; rel=\"alternate\"; type=\"text/markdown\"
  Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' wss://tron-rooms.aahan-aggarwal99.workers.dev; worker-src 'self' blob:; media-src 'self' blob:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'

/llms.txt
  Content-Type: text/markdown; charset=utf-8
  Cache-Control: public, max-age=3600

/.well-known/ard.json
  Content-Type: application/json; charset=utf-8
  Access-Control-Allow-Origin: *
  Cache-Control: public, max-age=3600

/robots.txt
  Content-Type: text/plain; charset=utf-8
  Cache-Control: public, max-age=3600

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
    let host = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1".to_string());
    let addr = format!("{host}:{port}");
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
    if path.file_name().and_then(|n| n.to_str()) == Some("llms.txt") {
        return "text/markdown; charset=utf-8";
    }
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "md" => "text/markdown; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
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

    #[test]
    fn mime_types_for_agent_files() {
        assert_eq!(mime_for_path(Path::new("dist/llms.txt")), "text/markdown; charset=utf-8");
        assert_eq!(mime_for_path(Path::new("dist/robots.txt")), "text/plain; charset=utf-8");
        assert_eq!(
            mime_for_path(Path::new("dist/.well-known/ard.json")),
            "application/json; charset=utf-8"
        );
    }

    #[test]
    fn ard_manifest_follows_spec() {
        let manifest = build_ard_manifest_json();
        assert_eq!(manifest["specVersion"], "1.0");
        assert_eq!(manifest["host"]["identifier"], "did:web:aahan.dev");
        let entries = manifest["entries"].as_array().expect("entries array");
        assert!(!entries.is_empty());
        for entry in entries {
            let id = entry["identifier"].as_str().expect("identifier");
            assert!(id.starts_with("urn:air:aahan.dev:"), "invalid URN: {id}");
            assert!(!entry["displayName"].as_str().unwrap_or("").is_empty());
            assert!(!entry["type"].as_str().unwrap_or("").is_empty());
            assert!(entry["url"].as_str().unwrap_or("").starts_with("https://aahan.dev/"));
            assert!(entry.get("data").is_none());
            assert!(entry.get("inline").is_none());
            let queries = entry["representativeQueries"].as_array().expect("representativeQueries");
            assert!(queries.len() >= 2);
        }
    }

    #[test]
    fn llms_txt_follows_spec() {
        let pages = [PageSpec {
            out_path: "graph/index.html",
            fragment_path: "site/pages/graph.html",
            title: "Graph - Aahan Aggarwal",
            description: "Interactive implicit equation grapher powered by Rust and WebAssembly.",
            page_key: "graph",
            pause_circuit: false,
            body_class: "",
            extra_css: vec![],
        }];
        let pics = PicsIndex {
            base_url: "/media".to_string(),
            albums: vec![Album {
                name: "japan-2024".to_string(),
                images: vec!["japan-2024/1.jpg".to_string()],
            }],
        };
        let txt = build_llms_txt(&pages, &pics);
        assert!(txt.starts_with("# Aahan Aggarwal (aahan.dev)\n\n> "));
        assert_eq!(txt.lines().filter(|l| l.starts_with("# ")).count(), 1);
        assert!(txt.contains("https://aahan.dev/.well-known/ard.json"));
        assert!(txt.contains("[Graph](https://aahan.dev/graph/)"));
        assert!(txt.contains("Japan 2024"));
    }

    #[test]
    fn robots_txt_advertises_ard() {
        let robots = build_robots_txt();
        assert!(robots.contains("Allow: /"));
        assert!(robots.contains("Disallow: /private/"));
        assert!(robots.contains("Agentmap: https://aahan.dev/.well-known/ard.json"));
    }
}
