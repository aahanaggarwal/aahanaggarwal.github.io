// Home route controller:
// 1. Type Darkroom optical focus aperture across the Instrument Serif display masthead
// 2. Sleeping spring-physics gliding highlight bar on // Past
// 3. Stripe Press × Halftone archival clothbound monograph shelf under // Pictures
import { sfx } from "./sfx.js";

function createSpringBank(count, onFrame) {
  const state = Array.from({ length: count }, () => ({ x: 0, v: 0, target: 0 }));
  let raf = null;
  function step() {
    let moving = false;
    for (let i = 0; i < state.length; i++) {
      const s = state[i];
      s.v = (s.v + (s.target - s.x) * 0.24) * 0.72;
      s.x += s.v;
      if (Math.abs(s.target - s.x) > 0.001 || Math.abs(s.v) > 0.001) {
        moving = true;
      } else {
        s.x = s.target;
        s.v = 0;
      }
    }
    onFrame(state);
    raf = moving ? requestAnimationFrame(step) : null;
  }
  return {
    set(i, target) {
      state[i].target = target;
      if (!raf) raf = requestAnimationFrame(step);
    },
    stop() {
      if (raf) {
        cancelAnimationFrame(raf);
        raf = null;
      }
    },
  };
}

export function run() {
  const cleanups = [];

  // 1. Optical specimen letter focus on hero masthead
  const hero = document.getElementById("hero-display");
  if (hero) {
    const glyphs = Array.from(hero.querySelectorAll(".glyph"));
    let lastIdx = -1;

    const onMove = (e) => {
      let best = -1;
      let bestDist = 1e9;
      for (let i = 0; i < glyphs.length; i++) {
        const r = glyphs[i].getBoundingClientRect();
        const d = Math.abs(e.clientX - (r.left + r.width * 0.5));
        if (d < bestDist) {
          bestDist = d;
          best = i;
        }
      }
      if (best !== lastIdx) {
        lastIdx = best;
        sfx.tick(0.9 + (best / Math.max(1, glyphs.length)) * 0.32, 0.02);
        glyphs.forEach((g, i) => {
          g.classList.toggle("focused", i === best);
          g.classList.toggle("near", Math.abs(i - best) === 1);
        });
      }
    };

    const onLeave = () => {
      lastIdx = -1;
      glyphs.forEach((g) => g.classList.remove("focused", "near"));
    };

    hero.addEventListener("pointermove", onMove, { passive: true });
    hero.addEventListener("pointerleave", onLeave);
    cleanups.push(() => {
      hero.removeEventListener("pointermove", onMove);
      hero.removeEventListener("pointerleave", onLeave);
    });
  }

  // 2. Spring-gliding highlight bar on // Past
  const pastZone = document.getElementById("past-zone");
  const pastGlide = document.getElementById("past-glide");
  if (pastZone && pastGlide) {
    const spr = createSpringBank(2, (st) => {
      pastGlide.style.transform = `translate3d(0, ${st[0].x.toFixed(1)}px, 0)`;
      pastGlide.style.height = `${st[1].x.toFixed(1)}px`;
    });
    const rows = Array.from(pastZone.querySelectorAll("li"));
    const handlers = rows.map((li, i) => {
      const fn = () => {
        sfx.tick(0.92 + i * 0.05, 0.02);
        pastGlide.style.opacity = "1";
        spr.set(0, li.offsetTop);
        spr.set(1, li.offsetHeight);
      };
      li.addEventListener("mouseenter", fn);
      return [li, fn];
    });
    const onLeave = () => {
      pastGlide.style.opacity = "0";
    };
    pastZone.addEventListener("mouseleave", onLeave);
    cleanups.push(() => {
      spr.stop();
      handlers.forEach(([li, fn]) => li.removeEventListener("mouseenter", fn));
      pastZone.removeEventListener("mouseleave", onLeave);
    });
  }

  // 3. Stripe Press × Halftone Monograph Shelf
  const shelf = document.getElementById("photo-shelf");
  const shelfActive = document.getElementById("shelf-active");
  if (shelf) {
    const books = Array.from(shelf.querySelectorAll(".book"));
    let currentBook = books.findIndex((b) => b.classList.contains("open"));
    if (currentBook < 0 && books.length > 0) currentBook = 0;
    if (shelfActive && books[currentBook]) {
      shelfActive.textContent = books[currentBook].dataset.album || "";
    }

    // On localhost dev previews without /media/ thumbs, transparently fall back to live R2 thumbs
    if (location.hostname === "localhost" || location.hostname === "127.0.0.1") {
      shelf.querySelectorAll("img[data-r2-fallback]").forEach((img) => {
        img.addEventListener(
          "error",
          () => {
            const fb = img.dataset.r2Fallback;
            if (fb && img.src !== fb) img.src = fb;
          },
          { once: true }
        );
      });
      shelf.querySelectorAll(".cov-loupe[data-r2-fallback]").forEach((loupe) => {
        const img = loupe.parentElement?.querySelector("img");
        if (img) {
          img.addEventListener(
            "error",
            () => {
              const fb = loupe.dataset.r2Fallback;
              if (fb) loupe.style.backgroundImage = `url('${fb}')`;
            },
            { once: true }
          );
        }
      });
    }

    const hydrateBook = (book) => {
      const img = book.querySelector(".cov-img[data-cover-src]");
      if (img) {
        img.src = img.dataset.coverSrc;
        delete img.dataset.coverSrc;
      }
      const loupe = book.querySelector(".cov-loupe[data-loupe-src]");
      if (loupe) {
        loupe.style.backgroundImage = `url('${loupe.dataset.loupeSrc}')`;
        delete loupe.dataset.loupeSrc;
      }
    };

    const openBook = (idx, scroll = true) => {
      if (idx < 0 || idx >= books.length || idx === currentBook) return;
      currentBook = idx;
      hydrateBook(books[idx]);
      sfx.shutter();
      books.forEach((b, i) => {
        const isOpen = i === idx;
        b.classList.toggle("open", isOpen);
        b.setAttribute("aria-expanded", String(isOpen));
      });
      if (shelfActive) shelfActive.textContent = books[idx].dataset.album || "";
      if (scroll) {
        books[idx].scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
      }
    };

    const bookHandlers = books.map((book, i) => {
      const onClick = (e) => {
        if (e.target.closest("a")) return;
        openBook(i, true);
      };
      const onEnter = () => {
        if (!book.classList.contains("open")) {
          sfx.tick(0.88 + i * 0.025, 0.02);
        }
      };
      book.addEventListener("click", onClick);
      book.addEventListener("mouseenter", onEnter);

      // Crisp optical pixel-loupe on cover
      const plate = book.querySelector(".cov-plate");
      const loupe = book.querySelector(".cov-loupe");
      let onPlateMove = null;
      if (plate && loupe) {
        onPlateMove = (e) => {
          const r = plate.getBoundingClientRect();
          const x = e.clientX - r.left;
          const y = e.clientY - r.top;
          loupe.style.left = `${x}px`;
          loupe.style.top = `${y}px`;
          loupe.style.backgroundSize = `${r.width * 2.6}px ${r.height * 2.6}px`;
          loupe.style.backgroundPosition = `${-(x * 2.6 - 41)}px ${-(y * 2.6 - 41)}px`;
        };
        plate.addEventListener("pointermove", onPlateMove, { passive: true });
      }
      return { book, onClick, onEnter, plate, onPlateMove };
    });

    const onKeyDown = (e) => {
      if (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA" || e.metaKey || e.ctrlKey || e.altKey) {
        return;
      }
      if (e.key === "ArrowRight") openBook((currentBook + 1) % books.length, true);
      else if (e.key === "ArrowLeft") openBook((currentBook - 1 + books.length) % books.length, true);
    };
    window.addEventListener("keydown", onKeyDown);

    cleanups.push(() => {
      window.removeEventListener("keydown", onKeyDown);
      bookHandlers.forEach(({ book, onClick, onEnter, plate, onPlateMove }) => {
        book.removeEventListener("click", onClick);
        book.removeEventListener("mouseenter", onEnter);
        if (plate && onPlateMove) plate.removeEventListener("pointermove", onPlateMove);
      });
    });
  }

  return () => {
    cleanups.forEach((fn) => fn());
  };
}
