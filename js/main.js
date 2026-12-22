import { initCircuit } from "./circuit.js";
import { initDecryptEffects, initGlitchPulse } from "./effects.js";
import { initHud } from "./hud.js";
import { initNav } from "./nav.js";
import { initRouter } from "./router.js";
import { initWebMcp } from "./webmcp.js";

document.addEventListener("DOMContentLoaded", () => {
  initCircuit();
  initHud();
  initNav();
  initDecryptEffects();
  initGlitchPulse();
  initRouter();
  initWebMcp();
});
