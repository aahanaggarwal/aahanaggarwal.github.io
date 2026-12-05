const CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890!@#$%^&*()_+";
const activeIntervals = new WeakMap();
const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function runDecryptEffect(element) {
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
        if (idx < iterations || ch === " ") return originalText[idx];
        return CHARS[Math.floor(Math.random() * CHARS.length)];
      })
      .join("");

    if (iterations >= originalText.length) {
      element.textContent = originalText;
      clearInterval(id);
      activeIntervals.delete(element);
      return;
    }
    iterations += 0.35;
  }, 50);

  activeIntervals.set(element, id);
}

export function initDecryptEffects(root = document) {
  root.querySelectorAll(".decrypt-effect").forEach(runDecryptEffect);
}

export function initGlitchPulse() {
  if (reducedMotion()) return;
  setInterval(() => {
    if (document.hidden) return;
    const title = document.querySelector("#content .glitch");
    if (!title) return;
    title.classList.add("active");
    setTimeout(() => title.classList.remove("active"), 1000);
  }, 4000);
}
