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

  const cols = 72;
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

  ctx.fillStyle = "rgba(5, 8, 6, 0.94)";
  ctx.fillRect(0, 0, displayW, displayH);
  ctx.fillStyle = "#2ee86c";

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

function wireGalleryItems(gallery, openAt) {
  gallery.querySelectorAll("details").forEach((details) => {
    const albumName = details.dataset.album || "";
    const imgs = Array.from(details.querySelectorAll(".ascii-container img"));
    const items = imgs.map((img) => ({
      src: img.dataset.fullSrc || img.src,
      alt: img.alt || "",
      album: albumName,
    }));

    details.querySelectorAll(".ascii-container").forEach((wrapper, index) => {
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
      img.addEventListener("click", () => openAt(items, index));
    });
  });
}

function buildGalleryDom(gallery, manifest, openAt) {
  const albums = [...(manifest.albums || [])].sort((a, b) => {
    const ya = extractYear(a.name);
    const yb = extractYear(b.name);
    if (isNaN(ya) && isNaN(yb)) return 0;
    if (isNaN(ya)) return 1;
    if (isNaN(yb)) return -1;
    return yb - ya;
  });

  const openNames = new Set(
    Array.from(gallery.querySelectorAll("details[open]")).map((d) => d.dataset.album)
  );

  const frag = document.createDocumentFragment();
  for (const album of albums) {
    const details = document.createElement("details");
    details.dataset.album = album.name;
    if (openNames.has(album.name)) details.open = true;

    const summary = document.createElement("summary");
    const titleSpan = document.createElement("span");
    titleSpan.className = "album-title";
    const chev = document.createElement("span");
    chev.className = "album-chevron";
    chev.setAttribute("aria-hidden", "true");
    chev.textContent = "▸";
    const nameText = document.createElement("span");
    nameText.textContent = album.name;
    titleSpan.append(chev, nameText);

    const countSpan = document.createElement("span");
    countSpan.className = "album-count";
    countSpan.textContent = `${(album.images || []).length} PHOTOS`;
    summary.append(titleSpan, countSpan);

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
      img.dataset.album = album.name;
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
  wireGalleryItems(gallery, openAt);
}

export function run() {
  const gallery = document.getElementById("gallery");
  const modal = document.getElementById("modal");
  const modalImg = document.getElementById("modal-img");
  const modalCaption = document.getElementById("modal-caption");
  const closeBtn = document.getElementById("close-modal");
  const prevBtn = document.getElementById("modal-prev");
  const nextBtn = document.getElementById("modal-next");
  if (!gallery) return () => {};

  let resetSrcTimer = null;
  let stopped = false;
  let currentItems = [];
  let currentIndex = 0;

  const showCurrent = () => {
    const item = currentItems[currentIndex];
    if (!item || !modalImg) return;
    modalImg.src = item.src;
    modalImg.alt = item.alt;
    if (modalCaption) {
      const num = String(currentIndex + 1).padStart(2, "0");
      const total = String(currentItems.length).padStart(2, "0");
      modalCaption.textContent = `${num} / ${total}${item.album ? ` · ${item.album}` : ""}`;
    }
    const multi = currentItems.length > 1;
    if (prevBtn) prevBtn.hidden = !multi;
    if (nextBtn) nextBtn.hidden = !multi;
  };

  const openAt = (items, index) => {
    if (!modal || !modalImg || !items.length) return;
    clearTimeout(resetSrcTimer);
    currentItems = items;
    currentIndex = index;
    showCurrent();
    modal.classList.add("show");
  };

  const step = (delta) => {
    if (!currentItems.length) return;
    currentIndex = (currentIndex + delta + currentItems.length) % currentItems.length;
    showCurrent();
  };

  const closeModal = () => {
    if (!modal || !modalImg) return;
    modal.classList.remove("show");
    resetSrcTimer = setTimeout(() => {
      if (!modal.classList.contains("show")) modalImg.src = "";
    }, 240);
  };

  const onCloseClick = () => closeModal();
  const onPrevClick = (e) => {
    e.stopPropagation();
    step(-1);
  };
  const onNextClick = (e) => {
    e.stopPropagation();
    step(1);
  };
  const onModalClick = (e) => {
    if (e.target === modal) closeModal();
  };
  const onKeyDown = (e) => {
    if (!modal?.classList.contains("show")) return;
    if (e.key === "Escape") closeModal();
    else if (e.key === "ArrowLeft") step(-1);
    else if (e.key === "ArrowRight") step(1);
  };

  closeBtn?.addEventListener("click", onCloseClick);
  prevBtn?.addEventListener("click", onPrevClick);
  nextBtn?.addEventListener("click", onNextClick);
  modal?.addEventListener("click", onModalClick);
  document.addEventListener("keydown", onKeyDown);

  const openFromHash = () => {
    const slug = decodeURIComponent(window.location.hash.replace(/^#/, ""));
    if (!slug) return;
    const target = gallery.querySelector(`details[data-album="${CSS.escape(slug)}"]`);
    if (target) {
      target.open = true;
      target.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  };

  wireGalleryItems(gallery, openAt);
  openFromHash();
  window.addEventListener("hashchange", openFromHash);

  fetch("/media/index.json")
    .then((res) => (res.ok ? res.json() : null))
    .then((manifest) => {
      if (!stopped && manifest && Array.isArray(manifest.albums) && manifest.albums.length > 0) {
        buildGalleryDom(gallery, manifest, openAt);
        openFromHash();
      }
    })
    .catch(() => {});

  return () => {
    stopped = true;
    clearTimeout(resetSrcTimer);
    closeBtn?.removeEventListener("click", onCloseClick);
    prevBtn?.removeEventListener("click", onPrevClick);
    nextBtn?.removeEventListener("click", onNextClick);
    modal?.removeEventListener("click", onModalClick);
    document.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("hashchange", openFromHash);
  };
}
