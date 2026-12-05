let wasmPromise = null;

function ensureWasm() {
  if (!wasmPromise) {
    wasmPromise = import("./pkg/mirror_wasm.js").then(async (mod) => {
      await mod.default();
      return mod;
    });
  }
  return wasmPromise;
}

let activeStop = null;

export function cleanup() {
  if (activeStop) {
    activeStop();
    activeStop = null;
  }
}

export async function run() {
  cleanup();

  const canvas = document.getElementById("mirror-canvas");
  const textPre = document.getElementById("mirror-text");
  const idleBox = document.getElementById("mirror-idle");
  const startBtn = document.getElementById("mirror-start");
  const stopBtn = document.getElementById("mirror-stop");
  const snapBtn = document.getElementById("mirror-snap");
  const flipBtn = document.getElementById("mirror-flip");
  const threshInput = document.getElementById("mirror-threshold");
  const statusEl = document.getElementById("mirror-status");
  if (!canvas || !textPre || !startBtn) return;

  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  const sampleCanvas = document.createElement("canvas");
  const sampleCtx = sampleCanvas.getContext("2d", { willReadFrequently: true });
  const video = document.createElement("video");
  video.playsInline = true;
  video.muted = true;

  let mode = "dither";
  let flip = true;
  let stream = null;
  let rafId = null;
  let wasm = null;
  let running = false;

  const stopCamera = () => {
    running = false;
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (stream) {
      stream.getTracks().forEach((t) => t.stop());
      stream = null;
    }
    video.srcObject = null;
    canvas.hidden = true;
    textPre.hidden = true;
    if (idleBox) idleBox.hidden = false;
    if (stopBtn) stopBtn.hidden = true;
    if (snapBtn) snapBtn.disabled = true;
  };
  activeStop = stopCamera;

  document.querySelectorAll(".mirror-mode").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".mirror-mode").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      mode = btn.dataset.mode || "dither";
      if (running) {
        const isText = mode === "ascii" || mode === "braille";
        canvas.hidden = isText;
        textPre.hidden = !isText;
      }
    });
  });

  flipBtn?.addEventListener("click", () => {
    flip = !flip;
    flipBtn.textContent = flip ? "FLIP: ON" : "FLIP: OFF";
  });

  const drawSample = (w, h) => {
    if (sampleCanvas.width !== w || sampleCanvas.height !== h) {
      sampleCanvas.width = w;
      sampleCanvas.height = h;
    }
    sampleCtx.save();
    if (flip) {
      sampleCtx.translate(w, 0);
      sampleCtx.scale(-1, 1);
    }
    sampleCtx.drawImage(video, 0, 0, w, h);
    sampleCtx.restore();
    return sampleCtx.getImageData(0, 0, w, h);
  };

  const renderLoop = () => {
    if (!running || !wasm) return;
    if (video.readyState >= 2) {
      const threshold = parseInt(threshInput?.value || "120", 10);

      if (mode === "dither" || mode === "edges") {
        const w = 320;
        const h = 240;
        const imgData = drawSample(w, h);
        const buf = new Uint8Array(imgData.data.buffer);
        if (mode === "dither") {
          wasm.render_dither(buf, w, h, threshold);
        } else {
          wasm.render_edges(buf, w, h, threshold);
        }
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
        }
        ctx.putImageData(imgData, 0, 0);
      } else if (mode === "ascii") {
        const w = 96;
        const h = 42;
        const imgData = drawSample(w, h);
        textPre.textContent = wasm.render_ascii(new Uint8Array(imgData.data.buffer), w, h);
      } else if (mode === "braille") {
        const w = 160;
        const h = 120;
        const imgData = drawSample(w, h);
        textPre.textContent = wasm.render_braille(
          new Uint8Array(imgData.data.buffer),
          w,
          h,
          threshold
        );
      }
    }
    rafId = requestAnimationFrame(renderLoop);
  };

  startBtn.addEventListener("click", async () => {
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
      if (statusEl) statusEl.textContent = "CAMERA UNAVAILABLE IN THIS BROWSER / CONTEXT.";
      return;
    }
    if (statusEl) statusEl.textContent = "INITIALIZING WASM + CAMERA...";
    try {
      // Request camera synchronously inside the user gesture (required by Safari) while WASM loads.
      const mediaPromise = navigator.mediaDevices.getUserMedia({
        video: { facingMode: "user", width: { ideal: 640 }, height: { ideal: 480 } },
        audio: false,
      });
      const [wasmMod, mediaStream] = await Promise.all([ensureWasm(), mediaPromise]);
      wasm = wasmMod;
      stream = mediaStream;
      video.srcObject = stream;
      await video.play();
      running = true;
      if (idleBox) idleBox.hidden = true;
      const isText = mode === "ascii" || mode === "braille";
      canvas.hidden = isText;
      textPre.hidden = !isText;
      if (stopBtn) stopBtn.hidden = false;
      if (snapBtn) snapBtn.disabled = false;
      if (statusEl) statusEl.textContent = "FEED ACTIVE · 100% LOCAL";
      rafId = requestAnimationFrame(renderLoop);
    } catch (err) {
      if (statusEl) statusEl.textContent = `CAMERA ERROR: ${err.message || err}`;
      stopCamera();
    }
  });

  stopBtn?.addEventListener("click", () => {
    stopCamera();
    if (statusEl) statusEl.textContent = "FEED STOPPED.";
  });

  snapBtn?.addEventListener("click", () => {
    if (!running) return;
    const out = document.createElement("canvas");
    out.width = 960;
    out.height = 720;
    const octx = out.getContext("2d");
    octx.fillStyle = "#050806";
    octx.fillRect(0, 0, out.width, out.height);

    if (mode === "dither" || mode === "edges") {
      octx.imageSmoothingEnabled = false;
      octx.drawImage(canvas, 0, 0, out.width, out.height);
    } else {
      const lines = (textPre.textContent || "").split("\n");
      const fontSize = mode === "braille" ? 18 : 15;
      octx.font = `${fontSize}px "Fira Code", monospace`;
      octx.fillStyle = "#00ff41";
      const lineH = out.height / Math.max(1, lines.length);
      lines.forEach((line, idx) => {
        octx.fillText(line, 18, (idx + 0.85) * lineH);
      });
    }

    const a = document.createElement("a");
    a.href = out.toDataURL("image/png");
    a.download = `aahan-mirror-${mode}-${Date.now()}.png`;
    a.click();
  });
}
