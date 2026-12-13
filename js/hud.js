import { emitCircuitPulse, setCircuitCursor } from "./circuit.js";
import { sfx } from "./sfx.js";

const startTime = Date.now();
const isFinePointer = () => window.matchMedia("(hover: hover) and (pointer: fine)").matches;

function updateSessionTimer() {
  if (document.hidden) return;
  const el = document.getElementById("hud-timer");
  if (!el) return;
  const elapsed = Math.floor((Date.now() - startTime) / 1000);
  const h = Math.floor(elapsed / 3600).toString().padStart(2, "0");
  const m = Math.floor((elapsed % 3600) / 60).toString().padStart(2, "0");
  const s = (elapsed % 60).toString().padStart(2, "0");
  el.textContent = `SESSION ${h}:${m}:${s}`;
}

function formatUptime(seconds) {
  if (typeof seconds !== "number" || !Number.isFinite(seconds)) return "";
  const d = Math.floor(seconds / 86400);
  const h = Math.floor((seconds % 86400) / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m`;
}

async function pollCallyboxPing() {
  const pingEl = document.getElementById("hud-ping");
  if (!pingEl || document.hidden) return;

  const t0 = performance.now();
  try {
    const res = await fetch("/api/ping", { cache: "no-store" });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const data = await res.json();
    const rtt = Math.max(1, Math.round(performance.now() - t0));
    const up = data.uptime_secs ? ` · UP ${formatUptime(data.uptime_secs)}` : "";
    pingEl.textContent = `CALLYBOX ${rtt}ms${up}`;
    pingEl.dataset.state = "online";
    pingEl.hidden = false;
  } catch {
    if (pingEl.dataset.state === "online") {
      pingEl.textContent = "CALLYBOX OFFLINE";
      pingEl.dataset.state = "offline";
    }
  }
}

async function toggleVitalsPanel() {
  const panel = document.getElementById("hud-vitals");
  if (!panel) return;
  sfx.click(1.06);
  const willShow = panel.hidden;
  panel.hidden = !willShow;
  if (!willShow) return;

  panel.textContent = "READING CALLYBOX TELEMETRY...";
  try {
    const res = await fetch("/api/vitals", { cache: "no-store" });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const v = await res.json();
    const items = [
      ["CPU", `${v.cpu_pct.toFixed(1)}%`],
      ["LOAD", v.load_1m.toFixed(2)],
      ["RAM", `${v.mem_used_gb.toFixed(1)}/${v.mem_total_gb.toFixed(1)} GB`],
      ["UPTIME", formatUptime(v.uptime_secs)],
    ];
    if (typeof v.temp_c === "number") {
      items.push(["TEMP", `${v.temp_c.toFixed(1)}°C`]);
    }

    const grid = document.createElement("div");
    grid.className = "vitals-grid";
    for (const [label, val] of items) {
      const box = document.createElement("div");
      box.className = "vital-item";
      const l = document.createElement("span");
      l.className = "vital-label";
      l.textContent = label;
      const d = document.createElement("span");
      d.className = "vital-val";
      d.textContent = val;
      box.append(l, d);
      grid.appendChild(box);
    }

    // Compact live Tidbyt peek inside the drawer
    const tidRow = document.createElement("div");
    tidRow.className = "vitals-tidbyt";
    tidRow.innerHTML = `<div class="vitals-tidbyt-head"><span>TIDBYT 64×32</span><a href="/tidbyt/">OPEN →</a></div><img src="/api/tidbyt/display.webp?t=${Date.now()}" alt="Live Tidbyt display" width="256" height="128" loading="lazy" />`;
    const tidImg = tidRow.querySelector("img");
    tidImg.addEventListener("error", () => { tidRow.remove(); }, { once: true });

    panel.innerHTML = "";
    panel.append(grid, tidRow);
  } catch {
    panel.textContent = "VITALS UNAVAILABLE";
  }
}

function initInstantReticleCursor() {
  const dot = document.getElementById("cursor");
  const ring = document.getElementById("cursor-ring");
  const coords = document.getElementById("hud-coords");

  if (!isFinePointer()) {
    if (dot) dot.hidden = true;
    if (ring) ring.hidden = true;
    if (coords) coords.hidden = true;
    return;
  }

  let px = 0;
  let py = 0;
  let dirty = false;
  let shown = false;
  let lastTarget = null;
  let lastHoverState = false;
  let lastCanvasHide = false;

  // Instant 1:1 cursor transform on pointermove (zero rAF lag on the reticle itself);
  // coalesce only HUD text + background cursor updates into rAF so nothing blocks pointer tracking.
  function flushHud() {
    dirty = false;
    setCircuitCursor(px, py);
    if (coords) {
      coords.textContent = `X: ${Math.round(px).toString().padStart(4, "0")} Y: ${Math.round(py).toString().padStart(4, "0")}`;
    }
  }

  document.addEventListener(
    "pointermove",
    (e) => {
      px = e.clientX;
      py = e.clientY;
      const target = e.target;

      if (target !== lastTarget) {
        lastTarget = target;
        const onGameCanvas = Boolean(
          target &&
            (target.id === "sand-canvas" ||
              target.id === "s2-canvas" ||
              target.id === "pong-canvas" ||
              target.id === "tron-canvas")
        );

        if (onGameCanvas !== lastCanvasHide) {
          lastCanvasHide = onGameCanvas;
          shown = !onGameCanvas;
          if (dot) dot.style.opacity = onGameCanvas ? "0" : "1";
          if (ring) ring.style.opacity = onGameCanvas ? "0" : "1";
        }

        if (!onGameCanvas) {
          const interactive = Boolean(
            target?.closest?.(
              "a, button, summary, input, select, .ascii-container, .book, [data-interactive]"
            )
          );
          if (interactive !== lastHoverState) {
            lastHoverState = interactive;
            ring?.classList.toggle("hovering", interactive);
            dot?.classList.toggle("hovering", interactive);
          }
        }
      }

      if (!lastCanvasHide) {
        if (!shown) {
          shown = true;
          if (dot) dot.style.opacity = "1";
          if (ring) ring.style.opacity = "1";
        }
        const tr = `translate3d(${px}px, ${py}px, 0)`;
        if (dot) dot.style.transform = tr;
        if (ring) ring.style.transform = tr;
      }

      if (!dirty) {
        dirty = true;
        requestAnimationFrame(flushHud);
      }
    },
    { passive: true }
  );

  document.addEventListener("pointerleave", () => {
    shown = false;
    if (dot) dot.style.opacity = "0";
    if (ring) ring.style.opacity = "0";
    setCircuitCursor(null, null);
  });

  document.addEventListener("click", (e) => {
    emitCircuitPulse(e.clientX, e.clientY);
    if (ring && !lastCanvasHide) {
      ring.classList.add("pulse");
      setTimeout(() => ring.classList.remove("pulse"), 160);
    }
  });
}

export function initHud() {
  initInstantReticleCursor();
  updateSessionTimer();
  setInterval(updateSessionTimer, 1000);

  const pingEl = document.getElementById("hud-ping");
  if (pingEl) {
    pingEl.addEventListener("click", toggleVitalsPanel);
    const startPing = () => {
      pollCallyboxPing();
      setInterval(pollCallyboxPing, 60000);
    };
    if (document.readyState === "complete") {
      setTimeout(startPing, 50);
    } else {
      window.addEventListener("load", () => setTimeout(startPing, 50), { once: true });
    }
  }

  document.addEventListener("click", (e) => {
    const panel = document.getElementById("hud-vitals");
    if (panel && !panel.hidden && !e.target.closest("#hud-vitals, #hud-ping")) {
      panel.hidden = true;
    }
  });
}
