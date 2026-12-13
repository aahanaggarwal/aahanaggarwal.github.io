// Ultra-Low-Power Conway's Game of Life Background (WebGL2, 0 GC allocs, 0% background CPU)
// Driven on-demand at ~8 Hz instead of spinning a 120Hz rAF loop; suspends completely
// when the tab is hidden or paused on game pages.

let canvas = null;
let gl = null;
let uRes = null;
let uMouse = null;

let stepTimer = null;
let drawRaf = null;
let paused = false;
let lifeCols = 0;
let lifeRows = 0;
let lifeA = null;
let lifeB = null;
let lifeAge = null;
let lifeRgba = null;
let lifeTex = null;

let mx = -1;
let my = -1;
let texDirty = false;

const CELL_PX = 10;
const STEP_MS = 120;

const reducedMotion = () =>
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

const VS_SRC = `#version 300 es
const vec2 P[3] = vec2[](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
void main() {
  gl_Position = vec4(P[gl_VertexID], 0.0, 1.0);
}`;

// Strictly zero gradients: crisp discrete cells, stepped phosphor decay trail, fine lattice dots.
const FS_SRC = `#version 300 es
precision mediump float;
uniform vec2 u_res;
uniform vec2 u_mouse;
uniform sampler2D u_life;
out vec4 outColor;

void main() {
  vec2 px = floor(gl_FragCoord.xy);
  vec2 uv = px / max(u_res, vec2(1.0));
  vec2 cellPx = mod(px, 10.0);

  float inSquare = step(1.5, cellPx.x) * step(cellPx.x, 8.5)
                 * step(1.5, cellPx.y) * step(cellPx.y, 8.5);
  float gridDot = step(cellPx.x, 0.5) * step(cellPx.y, 0.5);

  vec4 st = texture(u_life, uv);
  float alive = step(0.5, st.r);
  float qTrail = floor(st.g * 3.0 + 0.01) / 3.0;

  vec3 bg = vec3(0.0196, 0.0314, 0.0235);  // #050806
  vec3 ink = vec3(0.1804, 0.9098, 0.4235); // #2ee86c

  float alpha = gridDot * 0.05;
  alpha = max(alpha, inSquare * alive * 0.24);
  alpha = max(alpha, inSquare * (1.0 - alive) * qTrail * 0.09);

  if (u_mouse.x >= 0.0) {
    vec2 mCell = floor(u_mouse * u_res / 10.0);
    vec2 pCell = floor(px / 10.0);
    float cursorEdge = step(length(pCell - mCell), 2.1) * (1.0 - inSquare);
    alpha = max(alpha, cursorEdge * 0.16);
  }

  outColor = vec4(mix(bg, ink, clamp(alpha, 0.0, 0.34)), 1.0);
}`;

function compileShader(type, src) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    gl.deleteShader(sh);
    return null;
  }
  return sh;
}

function stampPattern(cx, cy, coords) {
  if (!lifeA || !lifeCols || !lifeRows) return;
  for (const [dx, dy] of coords) {
    const x = (cx + dx + lifeCols) % lifeCols;
    const y = (cy + dy + lifeRows) % lifeRows;
    const idx = y * lifeCols + x;
    lifeA[idx] = 1;
    lifeAge[idx] = 255;
  }
}

const GLIDER_SE = [[0, -1], [1, 0], [-1, 1], [0, 1], [1, 1]];
const GLIDER_NW = [[0, 1], [-1, 0], [1, -1], [0, -1], [-1, -1]];
const R_PENTOMINO = [[0, -1], [1, -1], [-1, 0], [0, 0], [0, 1]];
const LWSS = [[-2, -1], [1, -1], [2, 0], [-2, 1], [2, 1], [-1, 2], [0, 2], [1, 2], [2, 2]];

function seedBurst(nx, ny) {
  const cx = Math.floor(nx * lifeCols);
  const cy = Math.floor(ny * lifeRows);
  stampPattern(cx, cy, R_PENTOMINO);
  stampPattern(cx + 5, cy - 3, GLIDER_SE);
  stampPattern(cx - 5, cy + 3, GLIDER_NW);
}

function initLifeGrid(w, h) {
  lifeCols = Math.max(32, Math.ceil(w / CELL_PX));
  lifeRows = Math.max(24, Math.ceil(h / CELL_PX));
  const len = lifeCols * lifeRows;
  lifeA = new Uint8Array(len);
  lifeB = new Uint8Array(len);
  lifeAge = new Uint8Array(len);
  lifeRgba = new Uint8Array(len * 4);

  const clusters = Math.max(6, Math.floor((lifeCols * lifeRows) / 1400));
  for (let k = 0; k < clusters; k++) {
    const cx = Math.floor(Math.random() * lifeCols);
    const cy = Math.floor(Math.random() * lifeRows);
    const pick = k % 4;
    if (pick === 0) stampPattern(cx, cy, R_PENTOMINO);
    else if (pick === 1) stampPattern(cx, cy, LWSS);
    else if (pick === 2) stampPattern(cx, cy, GLIDER_SE);
    else stampPattern(cx, cy, GLIDER_NW);
  }
  for (let i = 0; i < len; i++) {
    if (Math.random() < 0.055) {
      lifeA[i] = 1;
      lifeAge[i] = 255;
    }
  }
  texDirty = true;
}

function uploadLifeTex() {
  if (!gl || !lifeTex || !lifeA || !lifeRgba) return;
  const len = lifeCols * lifeRows;
  for (let i = 0; i < len; i++) {
    const o = i << 2;
    lifeRgba[o] = lifeA[i] ? 255 : 0;
    lifeRgba[o + 1] = lifeAge[i];
    lifeRgba[o + 3] = 255;
  }
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, lifeTex);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA8,
    lifeCols,
    lifeRows,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    lifeRgba
  );
  texDirty = false;
}

function stepLife() {
  if (!lifeA) return;
  const cols = lifeCols;
  const rows = lifeRows;
  let aliveCount = 0;

  for (let y = 0; y < rows; y++) {
    const ymOff = ((y - 1 + rows) % rows) * cols;
    const rowOff = y * cols;
    const ypOff = ((y + 1) % rows) * cols;
    for (let x = 0; x < cols; x++) {
      const xm = (x - 1 + cols) % cols;
      const xp = (x + 1) % cols;
      const n =
        lifeA[ymOff + xm] + lifeA[ymOff + x] + lifeA[ymOff + xp] +
        lifeA[rowOff + xm] + lifeA[rowOff + xp] +
        lifeA[ypOff + xm] + lifeA[ypOff + x] + lifeA[ypOff + xp];
      const cur = lifeA[rowOff + x];
      const next = (cur && (n === 2 || n === 3)) || (!cur && n === 3) ? 1 : 0;
      lifeB[rowOff + x] = next;
      if (next) {
        aliveCount++;
        lifeAge[rowOff + x] = 255;
      } else if (lifeAge[rowOff + x] > 0) {
        lifeAge[rowOff + x] = Math.max(0, lifeAge[rowOff + x] - 52);
      }
    }
  }

  if (aliveCount < cols * rows * 0.04) {
    seedBurst(Math.random(), Math.random());
    stampPattern(Math.floor(Math.random() * cols), Math.floor(Math.random() * rows), LWSS);
  }

  const tmp = lifeA;
  lifeA = lifeB;
  lifeB = tmp;
  texDirty = true;
}

function drawNow() {
  drawRaf = null;
  if (!gl || !canvas || paused || document.hidden) return;
  if (texDirty) uploadLifeTex();
  gl.uniform2f(uRes, canvas.width, canvas.height);
  gl.uniform2f(uMouse, mx, my);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
}

function scheduleDraw() {
  if (drawRaf !== null || paused || document.hidden || !gl) return;
  drawRaf = requestAnimationFrame(drawNow);
}

function stopTicker() {
  if (stepTimer !== null) {
    clearInterval(stepTimer);
    stepTimer = null;
  }
  if (drawRaf !== null) {
    cancelAnimationFrame(drawRaf);
    drawRaf = null;
  }
}

function startTicker() {
  if (paused || document.hidden || reducedMotion() || !gl) return;
  if (stepTimer !== null) return;
  stepTimer = setInterval(() => {
    if (paused || document.hidden) {
      stopTicker();
      return;
    }
    stepLife();
    scheduleDraw();
  }, STEP_MS);
}

function resizeCanvas() {
  if (!canvas || !gl) return;
  const w = Math.max(1, Math.floor(document.documentElement.clientWidth));
  const h = Math.max(1, Math.floor(document.documentElement.clientHeight));
  if (canvas.width === w && canvas.height === h) return;
  canvas.width = w;
  canvas.height = h;
  gl.viewport(0, 0, w, h);
  initLifeGrid(w, h);
  if (!paused && !document.hidden) drawNow();
}

export function setCircuitCursor(x, y) {
  if (x === null || y === null) {
    mx = -1;
    my = -1;
    scheduleDraw();
    return;
  }
  mx = x / Math.max(1, window.innerWidth);
  my = 1.0 - y / Math.max(1, window.innerHeight);

  if (lifeA && lifeCols && lifeRows && !paused && Math.random() < 0.42) {
    const cx = Math.floor(mx * lifeCols);
    const cy = Math.floor(my * lifeRows);
    if (cx >= 0 && cx < lifeCols && cy >= 0 && cy < lifeRows) {
      const idx = cy * lifeCols + cx;
      lifeA[idx] = 1;
      lifeAge[idx] = 255;
      texDirty = true;
    }
  }
  scheduleDraw();
}

export function emitCircuitPulse(x, y) {
  if (paused || reducedMotion() || !gl) return;
  const nx = x / Math.max(1, window.innerWidth);
  const ny = 1.0 - y / Math.max(1, window.innerHeight);
  seedBurst(nx, ny);
  texDirty = true;
  scheduleDraw();
}

export function pauseCircuit() {
  paused = true;
  stopTicker();
  if (gl) {
    gl.clearColor(0.0196, 0.0314, 0.0235, 1.0);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }
}

export function resumeCircuit() {
  paused = false;
  if (!gl) return;
  scheduleDraw();
  startTicker();
}

export function initCircuit() {
  canvas = document.getElementById("circuit");
  if (!canvas) return;
  gl = canvas.getContext("webgl2", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: "low-power",
  });
  if (!gl) return;

  const vs = compileShader(gl.VERTEX_SHADER, VS_SRC);
  const fs = compileShader(gl.FRAGMENT_SHADER, FS_SRC);
  if (!vs || !fs) {
    gl = null;
    return;
  }

  const prog = gl.createProgram();
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    gl = null;
    return;
  }
  gl.useProgram(prog);

  uRes = gl.getUniformLocation(prog, "u_res");
  uMouse = gl.getUniformLocation(prog, "u_mouse");
  gl.uniform1i(gl.getUniformLocation(prog, "u_life"), 0);

  lifeTex = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, lifeTex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

  resizeCanvas();

  let resizeTimer = null;
  window.addEventListener(
    "resize",
    () => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(resizeCanvas, 140);
    },
    { passive: true }
  );

  // Zero background-tab battery drain: completely suspend timers when tab is hidden
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      stopTicker();
    } else if (!paused) {
      scheduleDraw();
      startTicker();
    }
  });

  startTicker();
}
