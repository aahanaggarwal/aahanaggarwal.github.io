import { navigateTo } from "./router.js";

const SITE_PAGES = [
  { path: "/", key: "home", title: "Home", description: "Bio, experience at Augur/Meta/Purdue, photo shelf, and links." },
  { path: "/pics/", key: "pics", title: "Pictures", description: "Travel photography albums with lightbox viewer and ASCII hover." },
  { path: "/graph/", key: "graph", title: "Graph", description: "Interactive implicit equation grapher in Rust and WebAssembly." },
  { path: "/sand/", key: "sand", title: "Physics Sandbox", description: "Cellular automaton falling sand simulation in Rust and WebAssembly." },
  { path: "/sand2/", key: "sand2", title: "Sand Game 2", description: "Lean-verified physics and chemistry simulation in WebAssembly." },
  { path: "/pong/", key: "pong", title: "Pong", description: "Retro Pong powered by Rust and WebAssembly." },
  { path: "/tron/", key: "tron", title: "Tron", description: "Multiplayer Tron light cycles powered by Rust/WASM and Cloudflare Durable Objects." },
  { path: "/mirror/", key: "mirror", title: "Mirror", description: "Real-time 100% local Rust/WASM CRT webcam filter." },
  { path: "/tidbyt/", key: "tidbyt", title: "Tidbyt", description: "Live 64x32 LED Tidbyt display streamed from callybox." },
  { path: "/guestbook/", key: "guestbook", title: "Guestbook", description: "Public terminal signal log backed by callybox." },
];

const SAND2_SCENES = {
  empty: "0",
  dam_break: "1",
  heat_and_phase: "2",
  combustion: "3",
  density_separation: "4",
  acid_and_limestone: "5",
  gas_mixing: "6",
  gunpowder: "7",
  molten_iron: "8",
  communicating_vessels: "9",
  fuel_rich_methane: "10",
};

const SAND2_VIEWS = {
  materials: "0",
  temperature: "1",
  pressure: "2",
};

function getModelContext() {
  if (typeof document !== "undefined" && document.modelContext) {
    return document.modelContext;
  }
  if (typeof navigator !== "undefined" && navigator.modelContext) {
    return navigator.modelContext;
  }
  return null;
}

function textResult(payload) {
  return {
    content: [
      {
        type: "text",
        text: typeof payload === "string" ? payload : JSON.stringify(payload, null, 2),
      },
    ],
  };
}

function formatAlbumTitle(slug) {
  const parts = String(slug).split("-");
  const last = parts[parts.length - 1];
  const hasYear = /^\d{4}$/.test(last);
  const year = hasYear ? last : "";
  const placeParts = hasYear ? parts.slice(0, -1) : parts;
  const place = placeParts
    .map((w) => {
      if (w === "dc") return "D.C.";
      if (w === "tromso") return "Tromsø";
      return w ? w[0].toUpperCase() + w.slice(1) : "";
    })
    .join(" ");
  return { place, year };
}

function extractYear(name) {
  const m = String(name).match(/-(\d{4})$/);
  return m ? parseInt(m[1], 10) : -1;
}

function registerToolSafe(mc, def, signal) {
  if (!mc || typeof mc.registerTool !== "function") return null;
  try {
    if (signal) {
      mc.registerTool(def, { signal });
    } else {
      mc.registerTool(def);
    }
    return def.name;
  } catch {
    try {
      mc.registerTool(def);
      return def.name;
    } catch (err) {
      console.warn(`WebMCP registerTool failed for ${def.name}:`, err);
      return null;
    }
  }
}

function unregisterToolSafe(mc, name) {
  if (!mc || !name || typeof mc.unregisterTool !== "function") return;
  try {
    mc.unregisterTool(name);
  } catch {
    // Ignore if already unregistered via AbortSignal
  }
}

async function confirmWithUser(client, message) {
  const ask = () => Promise.resolve(window.confirm(message));
  if (client && typeof client.requestUserInteraction === "function") {
    return Boolean(await client.requestUserInteraction(ask));
  }
  return Boolean(await ask());
}

function buildSiteTools() {
  return [
    {
      name: "get_site_info",
      description:
        "Return structured information about Aahan Aggarwal and aahan.dev, including bio, work history, contact/resume links, social links, available pages, and the currently active page.",
      inputSchema: {
        type: "object",
        properties: {},
      },
      annotations: { readOnlyHint: true },
      execute: async () => {
        const contentEl = document.getElementById("content");
        return textResult({
          owner: "Aahan Aggarwal",
          site: "https://aahan.dev",
          present: "Frontier Engineer at Augur (https://augur.ml)",
          past: [
            "Software Engineer on Code Search and Indexing at Meta (Glean)",
            "Software Engineer on Mobile GraphQL Runtime at Meta",
            "Software Engineer on Release Infrastructure for AR/VR devices at Meta",
            "Master's in CS @ Purdue University",
            "Bachelor's in CS @ Purdue University",
          ],
          contact: {
            email: "me@aahan.dev",
            resume: "https://aahan.dev/resume.pdf",
            github: "https://github.com/aahanaggarwal/",
            linkedin: "https://www.linkedin.com/in/aahanaggarwal99/",
            twitter: "https://twitter.com/aahanaggarwal",
            instagram: "https://www.instagram.com/aahan.aggarwal99/",
          },
          agentResources: {
            llmsTxt: "https://aahan.dev/llms.txt",
            ardManifest: "https://aahan.dev/.well-known/ard.json",
          },
          currentPage: {
            path: window.location.pathname,
            hash: window.location.hash,
            pageKey: contentEl?.dataset.page || "",
            title: document.title,
          },
          pages: SITE_PAGES,
        });
      },
    },
    {
      name: "navigate_to_page",
      description:
        "Navigate the aahan.dev single-page app to a public page without a full reload. Optionally pass a hash fragment (for example, an album slug like 'japan-2024' when navigating to '/pics/').",
      inputSchema: {
        type: "object",
        properties: {
          page: {
            type: "string",
            enum: SITE_PAGES.map((p) => p.path),
            description: "Target page path on aahan.dev.",
          },
          hash: {
            type: "string",
            description: "Optional URL hash fragment without leading '#', e.g. 'japan-2024' for /pics/.",
          },
        },
        required: ["page"],
      },
      annotations: { readOnlyHint: false },
      execute: async ({ page, hash }) => {
        const allowed = SITE_PAGES.find((p) => p.path === page);
        if (!allowed) {
          return textResult({ ok: false, error: `Unknown page: ${page}` });
        }
        const cleanHash = typeof hash === "string" && hash.trim() ? `#${hash.trim().replace(/^#/, "")}` : "";
        const target = `${allowed.path}${cleanHash}`;
        await navigateTo(target);
        return textResult({
          ok: true,
          path: window.location.pathname,
          hash: window.location.hash,
          pageKey: document.getElementById("content")?.dataset.page || allowed.key,
          title: document.title,
        });
      },
    },
    {
      name: "list_photo_albums",
      description:
        "List travel photography albums on aahan.dev sorted newest first, or inspect the full image list for a specific album slug.",
      inputSchema: {
        type: "object",
        properties: {
          album: {
            type: "string",
            description: "Optional album slug (e.g. 'japan-2024', 'tromso-2026') to return its photo URLs.",
          },
        },
      },
      annotations: { readOnlyHint: true },
      execute: async ({ album } = {}) => {
        let manifest = null;
        for (const url of ["/media/index.json", "/pics/index.json"]) {
          try {
            const res = await fetch(url, { cache: "no-store" });
            if (res.ok) {
              manifest = await res.json();
              if (Array.isArray(manifest?.albums)) break;
            }
          } catch {
            // Try fallback
          }
        }
        if (!manifest || !Array.isArray(manifest.albums)) {
          return textResult({ ok: false, error: "Photo album manifest unavailable." });
        }

        const baseUrl = manifest.base_url || "/media";
        const albums = [...manifest.albums]
          .sort((a, b) => extractYear(b.name) - extractYear(a.name))
          .map((a) => {
            const { place, year } = formatAlbumTitle(a.name);
            return {
              slug: a.name,
              title: year ? `${place} ${year}` : place,
              year: year || null,
              count: Array.isArray(a.images) ? a.images.length : 0,
              pageUrl: `${window.location.origin}/pics/#${a.name}`,
              images: a.images || [],
            };
          });

        if (album) {
          const needle = String(album).trim().toLowerCase();
          const match = albums.find(
            (a) => a.slug.toLowerCase() === needle || a.title.toLowerCase() === needle
          );
          if (!match) {
            return textResult({
              ok: false,
              error: `Album '${album}' not found.`,
              availableSlugs: albums.map((a) => a.slug),
            });
          }
          const photos = match.images.map((file) => {
            if (baseUrl === "/media") {
              return {
                file,
                thumbUrl: `${window.location.origin}/media/thumbs/${file}`,
                fullUrl: `${window.location.origin}/media/full/${file}`,
              };
            }
            const src = file.startsWith("http")
              ? file
              : `${window.location.origin}${baseUrl.replace(/\/$/, "")}/${file}`;
            return { file, thumbUrl: src, fullUrl: src };
          });
          return textResult({
            ok: true,
            album: {
              slug: match.slug,
              title: match.title,
              year: match.year,
              count: match.count,
              pageUrl: match.pageUrl,
              photos,
            },
          });
        }

        const totalPhotos = albums.reduce((sum, a) => sum + a.count, 0);
        return textResult({
          ok: true,
          albumCount: albums.length,
          totalPhotos,
          albums: albums.map(({ images, ...summary }) => summary),
        });
      },
    },
    {
      name: "get_callybox_status",
      description:
        "Check live health, latency, uptime, and optional CPU/load/RAM/temperature telemetry from Aahan's callybox home server.",
      inputSchema: {
        type: "object",
        properties: {
          include_vitals: {
            type: "boolean",
            description: "Whether to also fetch detailed /api/vitals telemetry (defaults to true).",
          },
        },
      },
      annotations: { readOnlyHint: true },
      execute: async ({ include_vitals = true } = {}) => {
        const t0 = performance.now();
        try {
          const pingRes = await fetch("/api/ping", { cache: "no-store" });
          if (!pingRes.ok) throw new Error(`HTTP ${pingRes.status}`);
          const ping = await pingRes.json();
          const rttMs = Math.max(1, Math.round(performance.now() - t0));

          let vitals = null;
          if (include_vitals) {
            try {
              const vRes = await fetch("/api/vitals", { cache: "no-store" });
              if (vRes.ok) vitals = await vRes.json();
            } catch {
              vitals = null;
            }
          }

          return textResult({
            ok: true,
            online: true,
            rttMs,
            ping,
            vitals,
          });
        } catch (err) {
          return textResult({
            ok: false,
            online: false,
            error: `Callybox offline or unreachable (${err.message}).`,
          });
        }
      },
    },
    {
      name: "get_tidbyt_status",
      description:
        "Fetch the live status, freshness timestamps, version, and current 64x32 frame URL of Aahan's Tidbyt LED display.",
      inputSchema: {
        type: "object",
        properties: {},
      },
      annotations: { readOnlyHint: true },
      execute: async () => {
        try {
          const res = await fetch("/api/tidbyt/state.json", { cache: "no-store" });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const state = await res.json();
          const framePath = state.version
            ? `/api/tidbyt/display.webp?v=${encodeURIComponent(state.version)}`
            : "/api/tidbyt/display.webp";
          return textResult({
            ok: true,
            state,
            displayImageUrl: `${window.location.origin}${framePath}`,
            pageUrl: `${window.location.origin}/tidbyt/`,
          });
        } catch (err) {
          return textResult({
            ok: false,
            error: `Tidbyt status unavailable (${err.message}).`,
          });
        }
      },
    },
    {
      name: "read_guestbook",
      description:
        "Read recent public transmissions from the aahan.dev guestbook backed by callybox.",
      inputSchema: {
        type: "object",
        properties: {
          limit: {
            type: "integer",
            minimum: 1,
            maximum: 50,
            description: "Maximum number of recent entries to return (1-50, default 20).",
          },
        },
      },
      annotations: { readOnlyHint: true },
      execute: async ({ limit = 20 } = {}) => {
        const clamped = Math.min(50, Math.max(1, Number.isFinite(limit) ? Math.floor(limit) : 20));
        try {
          const res = await fetch("/api/guestbook", { cache: "no-store" });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          const allEntries = Array.isArray(data.entries) ? data.entries : [];
          return textResult({
            ok: true,
            totalReturned: Math.min(clamped, allEntries.length),
            entries: allEntries.slice(0, clamped),
          });
        } catch (err) {
          return textResult({
            ok: false,
            error: `Guestbook unavailable (${err.message}).`,
          });
        }
      },
    },
    {
      name: "sign_guestbook",
      description:
        "Post a new public message to the aahan.dev guestbook. Always prompts the human user for explicit confirmation before submitting.",
      inputSchema: {
        type: "object",
        properties: {
          name: {
            type: "string",
            maxLength: 40,
            description: "Optional callsign or author name (max 40 chars; defaults to 'anonymous').",
          },
          message: {
            type: "string",
            minLength: 1,
            maxLength: 280,
            description: "Public guestbook message to post (required, max 280 chars).",
          },
        },
        required: ["message"],
      },
      annotations: {
        readOnlyHint: false,
        consequentialHint: true,
      },
      execute: async ({ name, message }, client) => {
        const cleanMessage = String(message || "").trim().slice(0, 280);
        const cleanName = String(name || "").trim().slice(0, 40) || "anonymous";
        if (!cleanMessage) {
          return textResult({ ok: false, error: "Message cannot be empty." });
        }

        const confirmed = await confirmWithUser(
          client,
          `Post to the public aahan.dev guestbook?\n\nCallsign: ${cleanName}\nMessage: ${cleanMessage}`
        );
        if (!confirmed) {
          return textResult({
            ok: false,
            cancelled: true,
            reason: "User declined guestbook submission.",
          });
        }

        try {
          const res = await fetch("/api/guestbook", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ name: cleanName, message: cleanMessage }),
          });
          const data = await res.json().catch(() => ({}));
          if (!res.ok) {
            throw new Error(data.error || `HTTP ${res.status}`);
          }
          window.dispatchEvent(new CustomEvent("aahan:guestbook-updated"));
          return textResult({
            ok: true,
            entry: data.entry || { name: cleanName, message: cleanMessage },
          });
        } catch (err) {
          return textResult({
            ok: false,
            error: `Failed to post guestbook entry (${err.message}).`,
          });
        }
      },
    },
  ];
}

function buildRouteTools(pageKey) {
  if (pageKey === "graph") {
    return [
      {
        name: "plot_graph_equation",
        description:
          "Plot an implicit or explicit math equation (such as 'x^2 + y^2 = 25' or 'y = sin(x)') on the active /graph/ WASM grapher.",
        inputSchema: {
          type: "object",
          properties: {
            equation: {
              type: "string",
              description: "Equation string in x and y, e.g. 'x^2 + y^2 = 25' or 'y = sin(a * x)'.",
            },
            clear_existing: {
              type: "boolean",
              description: "If true, clear existing equations before plotting this one.",
            },
          },
          required: ["equation"],
        },
        annotations: { readOnlyHint: false },
        execute: async ({ equation, clear_existing = false }) => {
          const eq = String(equation || "").trim();
          const eqList = document.getElementById("equation-list");
          const addBtn = document.getElementById("add-equation");
          if (!eqList) {
            return textResult({ ok: false, error: "Graph equation list is not mounted." });
          }

          if (clear_existing) {
            const deleteBtns = Array.from(eqList.querySelectorAll(".btn-delete"));
            deleteBtns.slice(1).forEach((btn) => btn.click());
            const firstInput = eqList.querySelector(".equation-input");
            if (firstInput) {
              firstInput.value = "";
              firstInput.dispatchEvent(new Event("input", { bubbles: true }));
            }
          }

          let targetInput = Array.from(eqList.querySelectorAll(".equation-input")).find(
            (input) => input.value.trim() === ""
          );
          if (!targetInput && addBtn) {
            addBtn.click();
            const inputs = eqList.querySelectorAll(".equation-input");
            targetInput = inputs[inputs.length - 1];
          }
          if (!targetInput) {
            return textResult({ ok: false, error: "Could not find an equation input field." });
          }

          targetInput.value = eq;
          targetInput.dispatchEvent(new Event("input", { bubbles: true }));
          const activeEquations = Array.from(eqList.querySelectorAll(".equation-input"))
            .map((i) => i.value.trim())
            .filter(Boolean);
          return textResult({ ok: true, plotted: eq, activeEquations });
        },
      },
    ];
  }

  if (pageKey === "sand2") {
    return [
      {
        name: "set_sand2_experiment",
        description:
          "Switch the active Sand Game 2 preset experiment, visualization mode (materials/temperature/pressure), or play/pause state on /sand2/.",
        inputSchema: {
          type: "object",
          properties: {
            scene: {
              type: "string",
              enum: Object.keys(SAND2_SCENES),
              description: "Preset experiment to load.",
            },
            view: {
              type: "string",
              enum: Object.keys(SAND2_VIEWS),
              description: "Visualization view mode.",
            },
            paused: {
              type: "boolean",
              description: "Set true to pause the simulation or false to resume playback.",
            },
          },
        },
        annotations: { readOnlyHint: false },
        execute: async ({ scene, view, paused } = {}) => {
          const sceneEl = document.getElementById("s2-scene");
          const viewEl = document.getElementById("s2-view");
          const playBtn = document.getElementById("s2-play");
          const playLabel = document.getElementById("s2-play-label");
          if (!sceneEl || !viewEl || !playBtn) {
            return textResult({ ok: false, error: "Sand Game 2 controls are not mounted." });
          }

          if (scene && Object.prototype.hasOwnProperty.call(SAND2_SCENES, scene)) {
            sceneEl.value = SAND2_SCENES[scene];
            sceneEl.dispatchEvent(new Event("change", { bubbles: true }));
          }
          if (view && Object.prototype.hasOwnProperty.call(SAND2_VIEWS, view)) {
            viewEl.value = SAND2_VIEWS[view];
            viewEl.dispatchEvent(new Event("change", { bubbles: true }));
          }
          if (typeof paused === "boolean" && playLabel) {
            const currentlyPaused = playLabel.textContent?.trim().toLowerCase() === "play";
            if (currentlyPaused !== paused) {
              playBtn.click();
            }
          }

          return textResult({
            ok: true,
            scene: sceneEl.options[sceneEl.selectedIndex]?.text || sceneEl.value,
            view: viewEl.options[viewEl.selectedIndex]?.text || viewEl.value,
            paused: playLabel?.textContent?.trim().toLowerCase() === "play",
          });
        },
      },
    ];
  }

  return [];
}

export function initWebMcp() {
  const mc = getModelContext();
  if (!mc) return;

  for (const tool of buildSiteTools()) {
    registerToolSafe(mc, tool);
  }

  let routeAbort = null;
  let routeToolNames = [];
  let currentRouteKey = null;

  const syncRouteTools = (pageKey) => {
    if (pageKey === currentRouteKey) return;
    currentRouteKey = pageKey;

    if (routeAbort) {
      routeAbort.abort();
      routeAbort = null;
    }
    for (const name of routeToolNames) {
      unregisterToolSafe(mc, name);
    }
    routeToolNames = [];

    const tools = buildRouteTools(pageKey);
    if (!tools.length) return;

    routeAbort = new AbortController();
    for (const tool of tools) {
      const registered = registerToolSafe(mc, tool, routeAbort.signal);
      if (registered) routeToolNames.push(registered);
    }
  };

  window.addEventListener("aahan:routechange", (e) => {
    syncRouteTools(e.detail?.pageKey || "");
  });

  const initialPage = document.getElementById("content")?.dataset.page || "";
  syncRouteTools(initialPage);
}
