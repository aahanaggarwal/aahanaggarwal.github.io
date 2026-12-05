// Living PCB / Neural Motherboard Background
// Features: orthogonal 45°/90° PCB traces, glowing signal packets, slow phosphor
// radar sweep, energized cursor arcs, and click EMP shockwaves — tuned to subtle
// background opacity and zero-shadowBlur fast rendering.

const NODE_COUNT = 78;
const LINK_DIST = 148;
const CURSOR_DIST = 195;
const MAX_PACKETS = 36;

let canvas = null;
let ctx = null;
let nodes = [];
let packets = [];
let shockwaves = [];
let sweepY = -120;
let rafId = null;
let paused = false;
const cursorPos = { x: null, y: null };

function seedScene(w, h) {
  if (nodes.length === 0) {
    nodes = Array.from({ length: NODE_COUNT }, () => ({
      x: Math.random() * w,
      y: Math.random() * h,
      vx: (Math.random() - 0.5) * 0.45,
      vy: (Math.random() - 0.5) * 0.45,
      r: Math.random() > 0.72 ? 2.4 : 1.5,
      energy: 0,
    }));
  } else {
    for (const n of nodes) {
      n.x = Math.min(Math.max(n.x, 0), w);
      n.y = Math.min(Math.max(n.y, 0), h);
    }
  }
}

function resizeCanvas() {
  if (!canvas) return;
  const w = document.documentElement.clientWidth;
  const h = document.documentElement.clientHeight;
  if (canvas.width === w && canvas.height === h) return;
  canvas.width = w;
  canvas.height = h;
  seedScene(w, h);
  if (paused || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    drawFrame(false);
  }
}

function elbowPoint(x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const adx = Math.abs(dx);
  const ady = Math.abs(dy);
  if (adx > ady) {
    return { x: x1 + Math.sign(dx) * (adx - ady), y: y1 };
  }
  return { x: x1, y: y1 + Math.sign(dy) * (ady - adx) };
}

function pointAlongTrace(x1, y1, ex, ey, x2, y2, t) {
  const d1 = Math.hypot(ex - x1, ey - y1);
  const d2 = Math.hypot(x2 - ex, y2 - ey);
  const total = d1 + d2;
  if (total < 0.001) return { x: x1, y: y1 };
  const dist = t * total;
  if (dist <= d1 && d1 > 0.001) {
    const f = dist / d1;
    return { x: x1 + (ex - x1) * f, y: y1 + (ey - y1) * f };
  }
  const f = d2 > 0.001 ? (dist - d1) / d2 : 1;
  return { x: ex + (x2 - ex) * f, y: ey + (y2 - ey) * f };
}

function drawFrame(advance = true) {
  if (!canvas || !ctx) return;
  const w = canvas.width;
  const h = canvas.height;

  // Phosphor trail clear
  ctx.fillStyle = advance ? "rgba(5, 8, 6, 0.26)" : "#050806";
  ctx.fillRect(0, 0, w, h);

  // Subtle background PCB grid dots
  ctx.fillStyle = "rgba(0, 255, 65, 0.035)";
  const gridStep = 64;
  for (let gx = gridStep / 2; gx < w; gx += gridStep) {
    for (let gy = gridStep / 2; gy < h; gy += gridStep) {
      ctx.fillRect(gx, gy, 1.5, 1.5);
    }
  }

  // Slow phosphor radar sweep beam
  if (advance) {
    sweepY += 1.15;
    if (sweepY > h + 160) sweepY = -160;
    const grad = ctx.createLinearGradient(0, sweepY - 80, 0, sweepY + 12);
    grad.addColorStop(0, "rgba(0, 255, 65, 0)");
    grad.addColorStop(0.85, "rgba(0, 255, 65, 0.025)");
    grad.addColorStop(1, "rgba(0, 255, 130, 0.065)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, sweepY - 80, w, 92);
  }

  // Advance nodes & apply sweep / cursor / shockwave energy
  for (const n of nodes) {
    if (advance) {
      n.x += n.vx;
      n.y += n.vy;
      if (n.x < 0 || n.x > w) n.vx *= -1;
      if (n.y < 0 || n.y > h) n.vy *= -1;
      n.energy *= 0.945;

      if (Math.abs(n.y - sweepY) < 28) {
        n.energy = Math.max(n.energy, 0.55);
      }
      if (cursorPos.x !== null) {
        const dist = Math.hypot(cursorPos.x - n.x, cursorPos.y - n.y);
        if (dist < CURSOR_DIST) {
          n.energy = Math.max(n.energy, (1 - dist / CURSOR_DIST) * 0.85);
        }
      }
      for (const sw of shockwaves) {
        const d = Math.hypot(n.x - sw.x, n.y - sw.y);
        if (Math.abs(d - sw.radius) < 26) {
          n.energy = Math.min(1, n.energy + sw.alpha * 1.1);
        }
      }
    }
  }

  // Orthogonal 45° PCB traces (slightly reduced opacity for crystal-clear foreground text)
  for (let i = 0; i < nodes.length; i++) {
    const n = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
      const m = nodes[j];
      const dx = m.x - n.x;
      const dy = m.y - n.y;
      const distSq = dx * dx + dy * dy;
      if (distSq < LINK_DIST * LINK_DIST) {
        const dist = Math.sqrt(distSq);
        const proximity = 1 - dist / LINK_DIST;
        const boost = Math.max(n.energy, m.energy);
        const alpha = proximity * (0.11 + boost * 0.28);
        const eb = elbowPoint(n.x, n.y, m.x, m.y);

        ctx.strokeStyle =
          boost > 0.45
            ? `rgba(80, 255, 165, ${alpha.toFixed(3)})`
            : `rgba(0, 255, 65, ${alpha.toFixed(3)})`;
        ctx.lineWidth = boost > 0.45 ? 1.15 : 0.75;
        ctx.beginPath();
        ctx.moveTo(n.x, n.y);
        ctx.lineTo(eb.x, eb.y);
        ctx.lineTo(m.x, m.y);
        ctx.stroke();

        if (advance && packets.length < MAX_PACKETS && Math.random() < 0.0025 + boost * 0.012) {
          packets.push({
            a: i,
            b: j,
            t: 0,
            speed: 0.018 + Math.random() * 0.024,
            cyan: Math.random() < 0.28,
          });
        }
      }
    }

    // Energized cursor trace arcs (subtle)
    if (cursorPos.x !== null) {
      const dist = Math.hypot(cursorPos.x - n.x, cursorPos.y - n.y);
      if (dist < CURSOR_DIST) {
        const alpha = (1 - dist / CURSOR_DIST) * 0.32;
        const eb = elbowPoint(n.x, n.y, cursorPos.x, cursorPos.y);
        ctx.strokeStyle = `rgba(0, 255, 120, ${alpha.toFixed(3)})`;
        ctx.lineWidth = 0.95;
        ctx.beginPath();
        ctx.moveTo(n.x, n.y);
        ctx.lineTo(eb.x, eb.y);
        ctx.lineTo(cursorPos.x, cursorPos.y);
        ctx.stroke();
      }
    }
  }

  // Fast layered-alpha glowing signal packets (no expensive shadowBlur)
  if (advance && packets.length > 0) {
    for (let i = packets.length - 1; i >= 0; i--) {
      const p = packets[i];
      p.t += p.speed;
      const n = nodes[p.a];
      const m = nodes[p.b];
      if (!n || !m || p.t >= 1 || Math.hypot(m.x - n.x, m.y - n.y) > LINK_DIST * 1.25) {
        packets.splice(i, 1);
        continue;
      }
      const eb = elbowPoint(n.x, n.y, m.x, m.y);
      const pt = pointAlongTrace(n.x, n.y, eb.x, eb.y, m.x, m.y, p.t);

      // Soft outer halo
      ctx.fillStyle = p.cyan ? "rgba(0, 240, 255, 0.2)" : "rgba(0, 255, 65, 0.2)";
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, 5.5, 0, Math.PI * 2);
      ctx.fill();

      // Bright core
      ctx.fillStyle = p.cyan ? "rgba(150, 255, 255, 0.85)" : "rgba(180, 255, 200, 0.85)";
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, 2, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  // Via-pad nodes (fast layered glow)
  for (const n of nodes) {
    if (n.energy > 0.18) {
      ctx.fillStyle = `rgba(0, 255, 65, ${(n.energy * 0.22).toFixed(3)})`;
      ctx.beginPath();
      ctx.arc(n.x, n.y, n.r + 5 * n.energy, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = `rgba(155, 255, 185, ${(0.45 + n.energy * 0.4).toFixed(3)})`;
    } else {
      ctx.fillStyle = "rgba(0, 255, 65, 0.46)";
    }
    ctx.beginPath();
    ctx.arc(n.x, n.y, n.r, 0, Math.PI * 2);
    ctx.fill();
  }

  // Electromagnetic click shockwaves (double ring)
  if (advance && shockwaves.length > 0) {
    for (let i = shockwaves.length - 1; i >= 0; i--) {
      const sw = shockwaves[i];
      sw.radius += 5.5;
      sw.alpha *= 0.935;
      if (sw.alpha < 0.012) {
        shockwaves.splice(i, 1);
        continue;
      }
      ctx.strokeStyle = `rgba(0, 255, 110, ${(sw.alpha * 0.6).toFixed(3)})`;
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      ctx.arc(sw.x, sw.y, sw.radius, 0, Math.PI * 2);
      ctx.stroke();

      if (sw.radius > 16) {
        ctx.strokeStyle = `rgba(0, 240, 255, ${(sw.alpha * 0.25).toFixed(3)})`;
        ctx.lineWidth = 0.8;
        ctx.beginPath();
        ctx.arc(sw.x, sw.y, sw.radius - 12, 0, Math.PI * 2);
        ctx.stroke();
      }
    }
  }
}

function loop() {
  if (paused) {
    rafId = null;
    return;
  }
  if (!document.hidden) {
    drawFrame(true);
  }
  rafId = requestAnimationFrame(loop);
}

export function setCircuitCursor(x, y) {
  cursorPos.x = x;
  cursorPos.y = y;
}

export function emitCircuitPulse(x, y) {
  if (paused || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  if (shockwaves.length < 6) {
    shockwaves.push({ x, y, radius: 8, alpha: 0.65 });
  }
  // Launch burst of signal packets from nodes near click
  for (let i = 0; i < nodes.length && packets.length < MAX_PACKETS; i++) {
    if (Math.hypot(nodes[i].x - x, nodes[i].y - y) < CURSOR_DIST) {
      for (let j = 0; j < nodes.length && packets.length < MAX_PACKETS; j++) {
        if (i !== j && Math.hypot(nodes[j].x - nodes[i].x, nodes[j].y - nodes[i].y) < LINK_DIST) {
          packets.push({ a: i, b: j, t: 0, speed: 0.032, cyan: true });
          break;
        }
      }
    }
  }
}

export function pauseCircuit() {
  paused = true;
  if (rafId !== null) {
    cancelAnimationFrame(rafId);
    rafId = null;
  }
  if (canvas && ctx) {
    ctx.fillStyle = "#050806";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
  }
}

export function resumeCircuit() {
  paused = false;
  if (!canvas || !ctx) return;
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    drawFrame(false);
    return;
  }
  if (rafId === null) {
    rafId = requestAnimationFrame(loop);
  }
}

export function initCircuit() {
  canvas = document.getElementById("circuit");
  if (!canvas) return;
  ctx = canvas.getContext("2d");
  resizeCanvas();

  let resizeTimer = null;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(resizeCanvas, 120);
  });

  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    drawFrame(false);
  } else {
    rafId = requestAnimationFrame(loop);
  }
}
