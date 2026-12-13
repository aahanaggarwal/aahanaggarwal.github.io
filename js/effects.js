// Editorial micro-interactions: zero-filter-cost hand-jittered SVG fountain-pen
// underlines (no slow live feTurbulence!) & mechanical switch audio ticks.
import { sfx } from "./sfx.js";

const SVG_NS = "http://www.w3.org/2000/svg";

// Deterministic organic jittered path (same fountain-pen look, 0ms GPU filter cost)
function jitteredUnderlinePath(seed) {
  const pts = [];
  for (let i = 0; i <= 10; i++) {
    const x = 2 + (i / 10) * 196;
    const j = Math.sin(seed * 19.3 + i * 2.7) * 1.35 + Math.cos(seed * 7.1 + i * 4.3) * 0.65;
    pts.push([x.toFixed(1), (5.5 + j).toFixed(1)]);
  }
  let d = `M ${pts[0][0]} ${pts[0][1]}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const mx = ((Number(pts[i][0]) + Number(pts[i + 1][0])) * 0.5).toFixed(1);
    const my = ((Number(pts[i][1]) + Number(pts[i + 1][1])) * 0.5).toFixed(1);
    d += ` Q ${pts[i][0]} ${pts[i][1]} ${mx} ${my}`;
  }
  const last = pts[pts.length - 1];
  return `${d} L ${last[0]} ${last[1]}`;
}

export function initDecryptEffects(root = document) {
  let idx = 1;
  root.querySelectorAll("a.ink-link").forEach((a) => {
    if (a.dataset.inkBound === "1") return;
    a.dataset.inkBound = "1";
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "ink-u");
    svg.setAttribute("viewBox", "0 0 200 10");
    svg.setAttribute("preserveAspectRatio", "none");
    svg.setAttribute("aria-hidden", "true");
    svg.innerHTML = `<path d="${jitteredUnderlinePath(idx++)}" />`;
    a.appendChild(svg);
    a.addEventListener("mouseenter", () => sfx.tick(1.06));
  });

  root.querySelectorAll("a:not(.ink-link), button, summary").forEach((el) => {
    if (el.dataset.sfxBound === "1") return;
    el.dataset.sfxBound = "1";
    el.addEventListener("mouseenter", () => sfx.tick(1.0, 0.018));
  });
}

export function initGlitchPulse() {
  // Intentionally disabled — clean darkroom editorial discipline.
}
