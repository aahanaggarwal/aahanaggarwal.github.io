let wasmModulePromise = null;

function ensureGraphWasm() {
  if (!wasmModulePromise) {
    wasmModulePromise = import("/graph/pkg/graph_wasm.js").then(async (mod) => {
      await mod.default();
      return mod;
    });
  }
  return wasmModulePromise;
}

const KNOWN_TOKENS = new Set([
  "x", "y",
  "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh",
  "log", "ln", "exp", "sqrt", "abs", "floor", "ceil", "round", "sign",
  "pi", "e", "max", "min", "pow",
]);

function extractVariables(eq) {
  const tokens = eq.match(/[a-zA-Z]+/g) || [];
  return tokens.filter((t) => !KNOWN_TOKENS.has(t.toLowerCase()));
}

export async function run() {
  const canvas = document.getElementById("graph-canvas");
  if (!canvas) return () => {};
  const ctx = canvas.getContext("2d");
  const { plot_equation } = await ensureGraphWasm();

  // Abort if user navigated away while WASM was loading
  if (!document.body.contains(canvas)) return () => {};

  const equations = [""];
  const variables = {};
  let scale = 40;
  let offsetX = 0;
  let offsetY = 0;
  let isDragging = false;
  let isInteracting = false;
  let lastMouseX = 0;
  let lastMouseY = 0;
  let interactionTimeout = null;
  let rafId = null;
  let needsUpdate = true;

  let collisionBuffer = null;
  let cachedW = 0;
  let cachedH = 0;
  let cachedBufW = 0;
  let cachedBufH = 0;
  let pendingIntersections = [];

  const requestDraw = () => {
    needsUpdate = true;
    if (rafId === null) {
      rafId = requestAnimationFrame(loop);
    }
  };

  const startInteraction = () => {
    isInteracting = true;
    clearTimeout(interactionTimeout);
    requestDraw();
  };

  const endInteraction = () => {
    clearTimeout(interactionTimeout);
    interactionTimeout = setTimeout(() => {
      isInteracting = false;
      requestDraw();
    }, 400);
  };

  const resize = () => {
    const container = document.getElementById("graph-container");
    if (!container) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = container.getBoundingClientRect();
    canvas.width = Math.max(1, Math.round(rect.width * dpr));
    canvas.height = Math.max(1, Math.round(rect.height * dpr));
    canvas.style.width = `${rect.width}px`;
    canvas.style.height = `${rect.height}px`;
    requestDraw();
  };

  const updateVariableControls = () => {
    const container = document.getElementById("variable-list");
    if (!container) return;
    const currentKeys = Object.keys(variables).sort();
    const existingKeys = Array.from(container.children)
      .map((el) => el.dataset.var)
      .sort();

    if (JSON.stringify(currentKeys) === JSON.stringify(existingKeys)) return;

    container.innerHTML = "";
    currentKeys.forEach((key) => {
      const group = document.createElement("div");
      group.className = "variable-control-group";
      group.dataset.var = key;

      const nameSpan = document.createElement("span");
      nameSpan.className = "var-name";
      nameSpan.textContent = `${key} = `;

      const slider = document.createElement("input");
      slider.type = "range";
      slider.className = "var-slider";
      slider.min = "-10";
      slider.max = "10";
      slider.step = "0.1";
      slider.value = String(variables[key]);

      const valSpan = document.createElement("span");
      valSpan.className = "var-val";
      valSpan.textContent = String(variables[key]);

      slider.addEventListener("input", (e) => {
        const val = parseFloat(e.target.value);
        variables[key] = val;
        valSpan.textContent = String(val);
        requestDraw();
      });

      group.append(nameSpan, slider, valSpan);
      container.appendChild(group);
    });
  };

  const plotOne = (eqStr, cx, cy, w, h, eqId, buf, varNames, varValues, step, pScale) => {
    let processedEq = eqStr;
    varNames.forEach((name, i) => {
      const re = new RegExp(`\\b${name}\\b`, "g");
      processedEq = processedEq.replace(re, `(${varValues[i]})`);
    });

    try {
      const result = plot_equation(
        processedEq,
        w,
        h,
        Number(pScale),
        Number(cx),
        Number(cy),
        Number(step),
        buf,
        eqId,
        [],
        new Float64Array([])
      );
      try {
        const lines = result.get_lines();
        ctx.beginPath();
        ctx.strokeStyle = "#2ee86c";
        for (let i = 0; i < lines.length; i += 4) {
          ctx.moveTo(lines[i], lines[i + 1]);
          ctx.lineTo(lines[i + 2], lines[i + 3]);
        }
        ctx.stroke();

        const intersections = result.get_intersections();
        for (let i = 0; i < intersections.length; i += 2) {
          pendingIntersections.push({ x: intersections[i], y: intersections[i + 1] });
        }
      } finally {
        result.free();
      }
    } catch (err) {
      console.warn("Graph plot error:", err);
    }
  };

  const render = () => {
    const w = canvas.width;
    const h = canvas.height;
    const dpr = window.devicePixelRatio || 1;
    const cx = w / 2 + offsetX * dpr;
    const cy = h / 2 + offsetY * dpr;
    const physicalScale = scale * dpr;
    const step = isInteracting ? 12 : 3;

    ctx.fillStyle = "#050806";
    ctx.fillRect(0, 0, w, h);

    ctx.lineWidth = 1 * dpr;
    ctx.strokeStyle = "rgba(46, 232, 108, 0.14)";
    const startCol = Math.floor(-cx / physicalScale);
    const endCol = Math.floor((w - cx) / physicalScale) + 1;
    const startRow = Math.floor(-cy / physicalScale);
    const endRow = Math.floor((h - cy) / physicalScale) + 1;

    ctx.beginPath();
    for (let c = startCol; c <= endCol; c++) {
      const x = cx + c * physicalScale;
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
    }
    for (let r = startRow; r <= endRow; r++) {
      const y = cy + r * physicalScale;
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
    }
    ctx.stroke();

    ctx.lineWidth = 2 * dpr;
    ctx.strokeStyle = "rgba(46, 232, 108, 0.55)";
    ctx.beginPath();
    ctx.moveTo(0, cy);
    ctx.lineTo(w, cy);
    ctx.moveTo(cx, 0);
    ctx.lineTo(cx, h);
    ctx.stroke();

    const bufW = Math.ceil(w / step);
    const bufH = Math.ceil(h / step);
    if (w !== cachedW || h !== cachedH || bufW !== cachedBufW || bufH !== cachedBufH) {
      collisionBuffer = new Int8Array(bufW * bufH);
      cachedW = w;
      cachedH = h;
      cachedBufW = bufW;
      cachedBufH = bufH;
    } else {
      collisionBuffer.fill(0);
    }

    const allVars = new Set();
    equations.forEach((eq) => extractVariables(eq).forEach((v) => allVars.add(v)));
    Object.keys(variables).forEach((v) => {
      if (!allVars.has(v)) delete variables[v];
    });
    allVars.forEach((v) => {
      if (variables[v] === undefined) variables[v] = 1.0;
    });
    updateVariableControls();

    const varNames = Object.keys(variables);
    const varValues = Object.values(variables);

    pendingIntersections = [];
    ctx.lineWidth = 2 * dpr;
    equations.forEach((eq, index) => {
      if (!eq.trim()) return;
      plotOne(eq, cx, cy, w, h, index + 1, collisionBuffer, varNames, varValues, step, physicalScale);
    });

    if (pendingIntersections.length > 0) {
      ctx.save();
      ctx.fillStyle = "#f4fdf6";
      ctx.strokeStyle = "#2ee86c";
      ctx.lineWidth = 1.5 * dpr;
      for (const p of pendingIntersections) {
        ctx.beginPath();
        ctx.arc(p.x, p.y, 4, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
      }
      ctx.restore();
    }
  };

  const loop = () => {
    rafId = null;
    if (needsUpdate) {
      needsUpdate = false;
      render();
    }
  };

  const eqList = document.getElementById("equation-list");
  const addBtn = document.getElementById("add-equation");

  const addEquationInput = (value) => {
    if (!eqList) return;
    const group = document.createElement("div");
    group.className = "equation-input-group";

    const prompt = document.createElement("span");
    prompt.className = "prompt";
    prompt.textContent = ">";

    const input = document.createElement("input");
    input.type = "text";
    input.className = "equation-input";
    input.value = value;

    const del = document.createElement("button");
    del.type = "button";
    del.className = "btn-delete";
    del.title = "Delete equation";
    del.textContent = "X";

    input.addEventListener("input", (e) => {
      const idx = Array.from(eqList.children).indexOf(group);
      equations[idx] = e.target.value;
      requestDraw();
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") addBtn?.click();
    });
    del.addEventListener("click", () => {
      const idx = Array.from(eqList.children).indexOf(group);
      equations.splice(idx, 1);
      group.remove();
      requestDraw();
    });

    group.append(prompt, input, del);
    eqList.appendChild(group);
    if (value === "") input.focus();
  };

  if (eqList && addBtn) {
    eqList.innerHTML = "";
    equations.forEach(addEquationInput);
    addBtn.onclick = () => {
      equations.push("");
      addEquationInput("");
    };
  }

  const onMouseDown = (e) => {
    isDragging = true;
    lastMouseX = e.clientX;
    lastMouseY = e.clientY;
    startInteraction();
  };
  const onMouseMove = (e) => {
    if (!isDragging) return;
    offsetX += e.clientX - lastMouseX;
    offsetY += e.clientY - lastMouseY;
    lastMouseX = e.clientX;
    lastMouseY = e.clientY;
    startInteraction();
  };
  const onMouseUp = () => {
    if (!isDragging) return;
    isDragging = false;
    endInteraction();
  };
  const onWheel = (e) => {
    e.preventDefault();
    startInteraction();
    const zoom = Math.exp((e.deltaY < 0 ? 1 : -1) * 0.05);
    const rect = canvas.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const dpr = window.devicePixelRatio || 1;
    const w = canvas.width / dpr;
    const h = canvas.height / dpr;
    const cx = w / 2 + offsetX;
    const cy = h / 2 + offsetY;
    const worldX = (mx - cx) / scale;
    const worldY = (my - cy) / scale;
    scale *= zoom;
    offsetX = mx - worldX * scale - w / 2;
    offsetY = my - worldY * scale - h / 2;
    endInteraction();
  };
  const onDblClick = () => {
    offsetX = 0;
    offsetY = 0;
    scale = 40;
    requestDraw();
  };

  const cursor = document.getElementById("cursor");
  const onEnter = () => cursor?.classList.add("plus-mode");
  const onLeave = () => cursor?.classList.remove("plus-mode");

  canvas.addEventListener("mousedown", onMouseDown);
  window.addEventListener("mousemove", onMouseMove);
  window.addEventListener("mouseup", onMouseUp);
  window.addEventListener("resize", resize);
  canvas.addEventListener("wheel", onWheel, { passive: false });
  canvas.addEventListener("dblclick", onDblClick);
  canvas.addEventListener("mouseenter", onEnter);
  canvas.addEventListener("mouseleave", onLeave);

  resize();
  requestDraw();

  return () => {
    if (rafId !== null) cancelAnimationFrame(rafId);
    clearTimeout(interactionTimeout);
    window.removeEventListener("mousemove", onMouseMove);
    window.removeEventListener("mouseup", onMouseUp);
    window.removeEventListener("resize", resize);
    cursor?.classList.remove("plus-mode");
    collisionBuffer = null;
  };
}
