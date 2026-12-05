const ASCII_CHARS = "@%#*+=-:. ";

function extractYear(name) {
  const m = String(name).match(/-(\d{4})$/);
  return m ? parseInt(m[1], 10) : NaN;
}

function renderAscii(img, canvas) {
  if (canvas.dataset.rendered === "1") return;
  if (!img.complete || img.naturalWidth === 0) return;
  const displayW = img.clientWidth;
  const displayH = img.clientHeight;
  if (displayW <= 0 || displayH <= 0) return;

  const cols = 80;
  const renderedRatio = displayW / displayH;
  const rows = Math.max(1, Math.round(cols / renderedRatio));

  const temp = document.createElement("canvas");
  temp.width = cols;
  temp.height = rows;
  const tempCtx = temp.getContext("2d", { willReadFrequently: true });
  if (!tempCtx) return;

  const nw = img.naturalWidth;
  const nh = img.naturalHeight;
  let sx = 0;
  let sy = 0;
  let sw = nw;
  let sh = nh;
  if (nw / nh > renderedRatio) {
    sw = nh * renderedRatio;
    sx = (nw - sw) / 2;
  } else {
    sh = nw / renderedRatio;
    sy = (nh - sh) / 2;
  }

  let data;
  try {
    tempCtx.drawImage(img, sx, sy, sw, sh, 0, 0, cols, rows);
    data = tempCtx.getImageData(0, 0, cols, rows).data;
  } catch {
    return;
  }

  canvas.width = displayW;
  canvas.height = displayH;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  ctx.fillStyle = "rgba(0, 0, 0, 0.9)";
  ctx.fillRect(0, 0, displayW, displayH);
  ctx.fillStyle = "#00ff41";

  const colWidth = displayW / cols;
  const rowHeight = displayH / rows;
  ctx.font = `${colWidth * 1.5}px monospace`;

  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < cols; x++) {
      const offset = (y * cols + x) * 4;
      const avg = (data[offset] + data[offset + 1] + data[offset + 2]) / 3;
      const idx = Math.floor((avg / 255) * (ASCII_CHARS.length - 1));
      ctx.fillText(ASCII_CHARS[idx], x * colWidth, y * rowHeight + rowHeight);
    }
  }

  canvas.dataset.rendered = "1";
}

function wireGalleryItems(gallery, openModal) {
  gallery.querySelectorAll(".ascii-container").forEach((wrapper) => {
    if (wrapper.dataset.wired === "1") return;
    wrapper.dataset.wired = "1";
    const img = wrapper.querySelector("img");
    const canvas = wrapper.querySelector(".ascii-canvas");
    if (!img || !canvas) return;

    const triggerAscii = () => {
      if (img.complete && img.naturalWidth > 0) {
        renderAscii(img, canvas);
      } else {
        img.addEventListener("load", () => renderAscii(img, canvas), { once: true });
      }
    };

    wrapper.addEventListener("mouseenter", triggerAscii, { once: true });
    img.addEventListener("click", () => {
      openModal(img.dataset.fullSrc || img.src, img.alt);
    });
  });
}

function buildGalleryDom(gallery, manifest, openModal) {
  const albums = [...(manifest.albums || [])].sort((a, b) => {
    const ya = extractYear(a.name);
    const yb = extractYear(b.name);
    if (isNaN(ya) && isNaN(yb)) return 0;
    if (isNaN(ya)) return 1;
    if (isNaN(yb)) return -1;
    return yb - ya;
  });

  // Preserve open state of any albums the user already expanded
  const openNames = new Set(
    Array.from(gallery.querySelectorAll("details[open] > summary")).map((s) => s.textContent)
  );

  const frag = document.createDocumentFragment();
  for (const album of albums) {
    const details = document.createElement("details");
    if (openNames.has(album.name)) details.open = true;
    const summary = document.createElement("summary");
    summary.textContent = album.name;
    const imagesDiv = document.createElement("div");
    imagesDiv.className = "album-images";

    for (const file of album.images || []) {
      const wrap = document.createElement("div");
      wrap.className = "ascii-container";
      const img = document.createElement("img");
      img.loading = "lazy";
      img.decoding = "async";
      img.crossOrigin = "anonymous";
      img.src = `/media/thumbs/${file}`;
      img.dataset.fullSrc = `/media/full/${file}`;
      img.alt = `${album.name} - ${file}`;
      const canvas = document.createElement("canvas");
      canvas.className = "ascii-canvas";
      wrap.append(img, canvas);
      imagesDiv.appendChild(wrap);
    }

    details.append(summary, imagesDiv);
    frag.appendChild(details);
  }

  gallery.innerHTML = "";
  gallery.appendChild(frag);
  wireGalleryItems(gallery, openModal);
}

export function run() {
  const gallery = document.getElementById("gallery");
  const modal = document.getElementById("modal");
  const modalImg = document.getElementById("modal-img");
  const closeBtn = document.getElementById("close-modal");
  if (!gallery) return () => {};

  let clearTimer = null;
  let resetSrcTimer = null;
  let stopped = false;

  const openModal = (src, alt) => {
    if (!modal || !modalImg) return;
    clearTimeout(clearTimer);
    clearTimeout(resetSrcTimer);
    modalImg.src = src;
    modalImg.alt = alt || "";
    modal.classList.add("show");
    clearTimer = setTimeout(() => modal.classList.add("clear"), 600);
  };

  const closeModal = () => {
    if (!modal || !modalImg) return;
    clearTimeout(clearTimer);
    modal.classList.remove("show", "clear");
    resetSrcTimer = setTimeout(() => {
      if (!modal.classList.contains("show")) modalImg.src = "";
    }, 300);
  };

  const onCloseClick = () => closeModal();
  const onModalClick = (e) => {
    if (e.target === modal) closeModal();
  };
  const onKeyDown = (e) => {
    if (e.key === "Escape" && modal?.classList.contains("show")) {
      closeModal();
    }
  };

  closeBtn?.addEventListener("click", onCloseClick);
  modal?.addEventListener("click", onModalClick);
  document.addEventListener("keydown", onKeyDown);

  wireGalleryItems(gallery, openModal);

  // Refresh dynamically from R2 manifest so newly uploaded albums show immediately
  fetch("/media/index.json")
    .then((res) => (res.ok ? res.json() : null))
    .then((manifest) => {
      if (!stopped && manifest && Array.isArray(manifest.albums) && manifest.albums.length > 0) {
        buildGalleryDom(gallery, manifest, openModal);
      }
    })
    .catch(() => {});

  return () => {
    stopped = true;
    clearTimeout(clearTimer);
    clearTimeout(resetSrcTimer);
    closeBtn?.removeEventListener("click", onCloseClick);
    modal?.removeEventListener("click", onModalClick);
    document.removeEventListener("keydown", onKeyDown);
  };
}
