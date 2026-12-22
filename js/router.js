import { pauseCircuit, resumeCircuit } from "./circuit.js";
import { initDecryptEffects } from "./effects.js";
import { closeAllDropdowns, updateActiveNav } from "./nav.js";

let currentCleanup = null;
let navSeq = 0;
const htmlCache = new Map();

function syncPageStyles(cssListAttr) {
  const desired = (cssListAttr || "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);

  document.querySelectorAll("link[data-page-css]").forEach((link) => {
    if (!desired.includes(link.getAttribute("href"))) {
      link.remove();
    }
  });

  const existing = new Set(
    Array.from(document.querySelectorAll('link[rel="stylesheet"]')).map((l) =>
      l.getAttribute("href")
    )
  );

  for (const href of desired) {
    if (!existing.has(href)) {
      const link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = href;
      link.dataset.pageCss = "1";
      document.head.appendChild(link);
    }
  }
}

function syncBodyState(contentEl) {
  const shouldPause = contentEl?.dataset.pauseCircuit === "true";
  if (shouldPause) {
    pauseCircuit();
  } else {
    resumeCircuit();
  }

  document.body.classList.toggle(
    "no-scroll",
    contentEl?.dataset.bodyClass === "no-scroll"
  );
}

async function mountRouteModule(pageKey, mySeq) {
  let mod = null;
  switch (pageKey) {
    case "home":
      mod = await import("./home.js");
      break;
    case "pics":
      mod = await import("./pics.js");
      break;
    case "graph":
      mod = await import("./graph.js");
      break;
    case "tidbyt":
      mod = await import("./tidbyt.js");
      break;
    case "guestbook":
      mod = await import("./guestbook.js");
      break;
    case "pong":
      mod = await import("/pong/main.js");
      break;
    case "sand":
      mod = await import("/sand/main.js");
      break;
    case "sand2":
      mod = await import("/sand2/main.js");
      break;
    case "tron":
      mod = await import("/tron/main.js");
      break;
    case "mirror":
      mod = await import("/mirror/main.js?v=2");
      break;
    default:
      return;
  }

  if (navSeq !== mySeq) return;
  const maybeCleanup = await mod.run();
  if (navSeq !== mySeq) {
    if (typeof maybeCleanup === "function") maybeCleanup();
    else if (typeof mod.cleanup === "function") mod.cleanup();
    return;
  }

  if (typeof maybeCleanup === "function") {
    currentCleanup = maybeCleanup;
  } else if (typeof mod.cleanup === "function") {
    currentCleanup = () => mod.cleanup();
  }
}

function resolveFetchUrl(pathname) {
  if (pathname === "/" || pathname.endsWith("/")) return `${pathname}index.html`;
  if (pathname.endsWith(".html")) return pathname;
  return `${pathname}/index.html`;
}

function isSpaUrl(url) {
  if (url.origin !== window.location.origin) return false;
  if (
    url.pathname.startsWith("/api/") ||
    url.pathname.startsWith("/private/") ||
    url.pathname.endsWith(".pdf")
  ) {
    return false;
  }
  return true;
}

function prefetchRoute(pathname) {
  const fetchUrl = resolveFetchUrl(pathname);
  if (htmlCache.has(fetchUrl)) return;
  const pending = fetch(fetchUrl)
    .then((res) => (res.ok ? res.text() : null))
    .catch(() => null);
  htmlCache.set(fetchUrl, pending);
}

async function fetchPageHtml(pathname) {
  const fetchUrl = resolveFetchUrl(pathname);
  if (htmlCache.has(fetchUrl)) {
    const cached = await htmlCache.get(fetchUrl);
    if (cached !== null) return cached;
    htmlCache.delete(fetchUrl);
  }
  let res = await fetch(fetchUrl);
  if (!res.ok) {
    res = await fetch("/404.html");
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return res.text();
  }
  const text = await res.text();
  htmlCache.set(fetchUrl, Promise.resolve(text));
  return text;
}

async function handleLocation(isInitial = false) {
  const mySeq = ++navSeq;
  const pathname = window.location.pathname;

  if (currentCleanup) {
    try {
      currentCleanup();
    } catch (err) {
      console.error("Page cleanup failed:", err);
    }
    currentCleanup = null;
  }

  closeAllDropdowns();
  updateActiveNav(pathname);

  const contentEl = document.getElementById("content");
  if (isInitial) {
    syncBodyState(contentEl);
    await mountRouteModule(contentEl?.dataset.page || "", mySeq);
    window.dispatchEvent(
      new CustomEvent("aahan:routechange", {
        detail: {
          pageKey: contentEl?.dataset.page || "",
          pathname: window.location.pathname,
          title: document.title,
        },
      })
    );
    return;
  }

  try {
    const html = await fetchPageHtml(pathname);
    if (mySeq !== navSeq) return;

    const doc = new DOMParser().parseFromString(html, "text/html");
    const nextContent = doc.getElementById("content");
    if (!nextContent || !contentEl) {
      window.location.reload();
      return;
    }

    syncPageStyles(nextContent.dataset.pageCss);
    contentEl.className = nextContent.className;
    contentEl.dataset.page = nextContent.dataset.page || "";
    contentEl.dataset.pauseCircuit = nextContent.dataset.pauseCircuit || "";
    contentEl.dataset.bodyClass = nextContent.dataset.bodyClass || "";
    contentEl.dataset.pageCss = nextContent.dataset.pageCss || "";
    contentEl.innerHTML = nextContent.innerHTML;
    document.title = doc.title;

    syncBodyState(contentEl);
    initDecryptEffects(contentEl);
    if (!window.location.hash) {
      window.scrollTo(0, 0);
    }

    await mountRouteModule(contentEl.dataset.page, mySeq);
    if (mySeq === navSeq) {
      window.dispatchEvent(
        new CustomEvent("aahan:routechange", {
          detail: {
            pageKey: contentEl.dataset.page || "",
            pathname: window.location.pathname,
            title: document.title,
          },
        })
      );
    }
  } catch (err) {
    console.error("Navigation failed:", err);
    window.location.reload();
  }
}

export async function navigateTo(target) {
  let url;
  try {
    url = new URL(target, window.location.origin);
  } catch {
    return false;
  }
  if (!isSpaUrl(url)) {
    window.location.assign(url.href);
    return true;
  }

  let cleanPath = url.pathname;
  if (cleanPath.endsWith("/index.html")) {
    cleanPath = cleanPath.slice(0, -"index.html".length);
  }
  const nextUrl = cleanPath + url.search + url.hash;
  const samePathAndSearch =
    cleanPath === window.location.pathname && url.search === window.location.search;

  if (nextUrl === window.location.pathname + window.location.search + window.location.hash) {
    closeAllDropdowns();
    return true;
  }

  window.history.pushState({}, "", nextUrl);
  if (samePathAndSearch) {
    closeAllDropdowns();
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    return true;
  }

  await handleLocation(false);
  return true;
}

export function initRouter() {
  window.HAS_SPA_ROUTER = true;

  // 0ms perceived navigation: warm HTML cache on pointer hover / focus (respects Save-Data)
  const warmLink = (e) => {
    if (navigator.connection?.saveData) return;
    const link = e.target?.closest?.("a");
    if (!link) return;
    const href = link.getAttribute("href");
    if (!href || href.startsWith("#")) return;
    try {
      const url = new URL(link.href);
      if (isSpaUrl(url)) prefetchRoute(url.pathname);
    } catch {
      // Ignore malformed hrefs
    }
  };
  document.addEventListener("pointerenter", warmLink, { capture: true, passive: true });
  document.addEventListener("focusin", warmLink, { passive: true });

  document.addEventListener("click", (e) => {
    const link = e.target.closest("a");
    if (!link) return;
    const href = link.getAttribute("href");
    if (!href || href.startsWith("#")) return;
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
    if (link.hasAttribute("download") || link.getAttribute("target") === "_blank") return;

    let url;
    try {
      url = new URL(link.href);
    } catch {
      return;
    }
    if (!isSpaUrl(url)) return;

    e.preventDefault();
    let cleanPath = url.pathname;
    if (cleanPath.endsWith("/index.html")) {
      cleanPath = cleanPath.slice(0, -"index.html".length);
    }
    const nextUrl = cleanPath + url.search + url.hash;
    if (nextUrl === window.location.pathname + window.location.search + window.location.hash) {
      closeAllDropdowns();
      return;
    }

    window.history.pushState({}, "", nextUrl);
    handleLocation(false);
  });

  window.addEventListener("popstate", () => handleLocation(false));
  handleLocation(true);
}
