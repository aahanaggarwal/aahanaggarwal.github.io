const CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#$%&*+/<>[]";
const activeIntervals = new WeakMap();
const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function runDecryptEffect(element, speed = 0.4, tickMs = 40) {
  if (!element) return;
  const originalText = element.dataset.originalText || element.textContent || "";
  if (!originalText.trim()) return;
  element.dataset.originalText = originalText;

  if (reducedMotion()) {
    element.textContent = originalText;
    return;
  }

  const prev = activeIntervals.get(element);
  if (prev) clearInterval(prev);

  let iterations = 0;
  const id = setInterval(() => {
    if (!document.body.contains(element)) {
      clearInterval(id);
      activeIntervals.delete(element);
      return;
    }

    element.textContent = originalText
      .split("")
      .map((ch, idx) => {
        if (idx < iterations || ch === " " || ch === "/") return originalText[idx];
        return CHARS[Math.floor(Math.random() * CHARS.length)];
      })
      .join("");

    if (iterations >= originalText.length) {
      element.textContent = originalText;
      clearInterval(id);
      activeIntervals.delete(element);
      return;
    }
    iterations += speed;
  }, tickMs);

  activeIntervals.set(element, id);
}

export function initDecryptEffects(root = document) {
  root.querySelectorAll(".decrypt-effect").forEach((el) => runDecryptEffect(el, 0.35, 45));

  // Snappy cybernetic scramble on hover for links
  root.querySelectorAll(".scramble-hover").forEach((el) => {
    if (el.dataset.scrambleBound === "1") return;
    el.dataset.scrambleBound = "1";
    el.addEventListener("mouseenter", () => {
      if (reducedMotion()) return;
      runDecryptEffect(el, 0.85, 24);
    });
  });

  // Trigger glitch burst when hovering hero glitch titles
  root.querySelectorAll(".glitch").forEach((el) => {
    if (el.dataset.glitchBound === "1") return;
    el.dataset.glitchBound = "1";
    el.addEventListener("mouseenter", () => {
      if (reducedMotion()) return;
      el.classList.add("active");
      setTimeout(() => el.classList.remove("active"), 550);
    });
  });
}

export function initGlitchPulse() {
  if (reducedMotion()) return;
  setInterval(() => {
    if (document.hidden) return;
    const title = document.querySelector("#content .glitch");
    if (!title) return;
    title.classList.add("active");
    setTimeout(() => title.classList.remove("active"), 650);
  }, 4500);
}
