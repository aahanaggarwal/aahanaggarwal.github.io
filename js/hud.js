import { emitCircuitPulse, setCircuitCursor } from "./circuit.js";

const startTime = Date.now();
const isFinePointer = () => window.matchMedia("(hover: hover) and (pointer: fine)").matches;
const CRT_STORAGE_KEY = "aahan.crt";

function updateSessionTimer() {
  const el = document.getElementById("hud-timer");
  if (!el) return;
  const elapsed = Math.floor((Date.now() - startTime) / 1000);
  const h = Math.floor(elapsed / 3600).toString().padStart(2, "0");
  const m = Math.floor((elapsed % 3600) / 60).toString().padStart(2, "0");
  const s = (elapsed % 60).toString().padStart(2, "0");
  el.textContent = `SESSION: ${h}:${m}:${s}`;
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
    panel.innerHTML = "";
    panel.appendChild(grid);
  } catch {
    panel.textContent = "VITALS UNAVAILABLE";
  }
}

function initCrtToggle() {
  const btn = document.getElementById("hud-crt");
  if (!btn) return;

  const apply = (enabled) => {
    document.body.classList.toggle("crt-off", !enabled);
    btn.textContent = enabled ? "CRT: ON" : "CRT: OFF";
    btn.setAttribute("aria-pressed", String(enabled));
  };

  let saved = true;
  try {
    if (localStorage.getItem(CRT_STORAGE_KEY) === "off") saved = false;
  } catch {
    // Ignore storage errors
  }
  apply(saved);

  btn.addEventListener("click", () => {
    const next = document.body.classList.contains("crt-off");
    apply(next);
    try {
      localStorage.setItem(CRT_STORAGE_KEY, next ? "on" : "off");
    } catch {
      // Ignore storage errors
    }
  });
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

  let lastHoverState = false;
  let lastCanvasHide = false;

  // Instant 1:1 hardware-composited pointer tracking — zero spring lag!
  document.addEventListener(
    "pointermove",
    (e) => {
      const x = e.clientX;
      const y = e.clientY;
      const transform = `translate3d(${x}px, ${y}px, 0) translate(-50%, -50%)`;

      const target = e.target;
      // Hide custom cursor ring over sand/game canvases that draw their own brush reticle
      const onGameCanvas =
        target &&
        (target.id === "sand-canvas" ||
          target.id === "s2-canvas" ||
          target.id === "pong-canvas" ||
          target.id === "tron-canvas");

      if (onGameCanvas !== lastCanvasHide) {
        lastCanvasHide = onGameCanvas;
        if (dot) dot.style.opacity = onGameCanvas ? "0" : "1";
        if (ring) ring.style.opacity = onGameCanvas ? "0" : "1";
      } else if (!onGameCanvas) {
        if (dot && dot.style.opacity !== "1") dot.style.opacity = "1";
        if (ring && ring.style.opacity !== "1") ring.style.opacity = "1";
      }

      if (!onGameCanvas) {
        if (dot) dot.style.transform = transform;
        if (ring) ring.style.transform = transform;

        const interactive = Boolean(
          target &&
            target.closest &&
            target.closest("a, button, summary, input, select, .ascii-container")
        );
        if (interactive !== lastHoverState) {
          lastHoverState = interactive;
          ring?.classList.toggle("hovering", interactive);
          dot?.classList.toggle("hovering", interactive);
        }
      }

      setCircuitCursor(x, y);
      if (coords) {
        const px = Math.round(x).toString().padStart(4, "0");
        const py = Math.round(y).toString().padStart(4, "0");
        coords.textContent = `X: ${px} Y: ${py}`;
      }
    },
    { passive: true }
  );

  document.addEventListener("pointerleave", () => {
    if (dot) dot.style.opacity = "0";
    if (ring) ring.style.opacity = "0";
    setCircuitCursor(null, null);
  });

  document.addEventListener("click", (e) => {
    emitCircuitPulse(e.clientX, e.clientY);
    if (ring && !lastCanvasHide) {
      ring.classList.add("pulse");
      setTimeout(() => ring.classList.remove("pulse"), 180);
    }
  });
}

export function initHud() {
  initInstantReticleCursor();
  initCrtToggle();
  updateSessionTimer();
  setInterval(updateSessionTimer, 1000);

  const pingEl = document.getElementById("hud-ping");
  if (pingEl) {
    pingEl.addEventListener("click", toggleVitalsPanel);
    pollCallyboxPing();
    setInterval(pollCallyboxPing, 15000);
  }

  document.addEventListener("click", (e) => {
    const panel = document.getElementById("hud-vitals");
    if (panel && !panel.hidden && !e.target.closest("#hud-vitals, #hud-ping")) {
      panel.hidden = true;
    }
  });
}
