const NODE_COUNT = 60;

let canvas = null;
let ctx = null;
let nodes = [];
let rafId = null;
let paused = false;
let primary = "#00ff41";
const cursorPos = { x: null, y: null };

function readPrimary() {
  const value = getComputedStyle(document.documentElement)
    .getPropertyValue("--primary-color")
    .trim();
  if (value) primary = value;
}

function seedNodes(w, h) {
  if (nodes.length === 0) {
    nodes = Array.from({ length: NODE_COUNT }, () => ({
      x: Math.random() * w,
      y: Math.random() * h,
      vx: (Math.random() - 0.5) * 0.5,
      vy: (Math.random() - 0.5) * 0.5,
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
  seedNodes(w, h);
  if (paused || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    drawFrame(false);
  }
}

function drawFrame(advance = true) {
  if (!canvas || !ctx) return;
  ctx.fillStyle = advance ? "rgba(10, 10, 10, 0.14)" : "#0a0a0a";
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  ctx.fillStyle = primary;
  for (const n of nodes) {
    if (advance) {
      n.x += n.vx;
      n.y += n.vy;
      if (n.x < 0 || n.x > canvas.width) n.vx *= -1;
      if (n.y < 0 || n.y > canvas.height) n.vy *= -1;
    }

    ctx.beginPath();
    ctx.arc(n.x, n.y, 2, 0, Math.PI * 2);
    ctx.fill();

    if (cursorPos.x !== null) {
      const dx = n.x - cursorPos.x;
      const dy = n.y - cursorPos.y;
      if (dx * dx + dy * dy < 120 * 120) {
        ctx.strokeStyle = primary;
        ctx.globalAlpha = 0.4;
        ctx.beginPath();
        ctx.moveTo(n.x, n.y);
        ctx.lineTo(cursorPos.x, cursorPos.y);
        ctx.stroke();
        ctx.globalAlpha = 1;
      }
    }
  }

  ctx.strokeStyle = primary;
  ctx.globalAlpha = 0.2;
  ctx.beginPath();
  for (let i = 0; i < nodes.length; i++) {
    const n = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
      const m = nodes[j];
      const dx = n.x - m.x;
      const dy = n.y - m.y;
      if (dx * dx + dy * dy < 60 * 60) {
        ctx.moveTo(n.x, n.y);
        ctx.lineTo(m.x, m.y);
      }
    }
  }
  ctx.stroke();
  ctx.globalAlpha = 1;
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

export function pauseCircuit() {
  paused = true;
  if (rafId !== null) {
    cancelAnimationFrame(rafId);
    rafId = null;
  }
  if (canvas && ctx) {
    ctx.fillStyle = "#0a0a0a";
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
  readPrimary();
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
