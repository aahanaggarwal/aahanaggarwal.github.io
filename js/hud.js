import { setCircuitCursor } from "./circuit.js";

const startTime = Date.now();
const isFinePointer = () => window.matchMedia("(hover: hover) and (pointer: fine)").matches;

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
    pingEl.textContent = `CALLYBOX: ${rtt}ms${up}`;
    pingEl.dataset.state = "online";
    pingEl.hidden = false;
  } catch {
    // Keep HUD clean if callybox tunnel isn't connected yet or box is offline
    if (pingEl.dataset.state === "online") {
      pingEl.textContent = "CALLYBOX: OFFLINE";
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

  panel.textContent = "READING CALLYBOX VITALS...";
  try {
    const res = await fetch("/api/vitals", { cache: "no-store" });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const v = await res.json();
    const temp = typeof v.temp_c === "number" ? ` · TEMP ${v.temp_c.toFixed(1)}°C` : "";
    panel.textContent =
      `CPU ${v.cpu_pct.toFixed(1)}% · LOAD ${v.load_1m.toFixed(2)} · ` +
      `RAM ${v.mem_used_gb.toFixed(1)}/${v.mem_total_gb.toFixed(1)} GB · ` +
      `UP ${formatUptime(v.uptime_secs)}${temp}`;
  } catch {
    panel.textContent = "VITALS UNAVAILABLE";
  }
}

export function initHud() {
  const cursor = document.getElementById("cursor");
  const coords = document.getElementById("hud-coords");

  if (isFinePointer()) {
    document.addEventListener("mousemove", (e) => {
      if (cursor) {
        cursor.style.left = `${e.clientX}px`;
        cursor.style.top = `${e.clientY}px`;
        cursor.style.opacity = "1";
      }
      setCircuitCursor(e.clientX, e.clientY);
      if (coords) {
        const x = Math.round(e.clientX).toString().padStart(4, "0");
        const y = Math.round(e.clientY).toString().padStart(4, "0");
        coords.textContent = `X: ${x} Y: ${y}`;
      }
    });

    document.addEventListener("mouseleave", () => {
      if (cursor) cursor.style.opacity = "0";
      setCircuitCursor(null, null);
    });

    document.addEventListener("click", () => {
      if (!cursor) return;
      cursor.classList.add("expand");
      setTimeout(() => cursor.classList.remove("expand"), 200);
    });
  } else {
    if (cursor) cursor.hidden = true;
    if (coords) coords.hidden = true;
  }

  updateSessionTimer();
  setInterval(updateSessionTimer, 1000);

  const pingEl = document.getElementById("hud-ping");
  if (pingEl) {
    pingEl.addEventListener("click", toggleVitalsPanel);
    pollCallyboxPing();
    setInterval(pollCallyboxPing, 15000);
  }
}
