import { syncScreenStream, fitScreen } from "./screen.js";
import "./settings.js";
import "./touchpad.js";
import "./control.js";
import "./apps.js";

// ── Pestañas ──
document.querySelectorAll(".nav-btn").forEach(b =>
  b.onclick = () => {
    document.querySelectorAll(".nav-btn").forEach(x => {
      const on = x === b;
      x.classList.toggle("active", on);
      if (on) x.setAttribute("aria-current", "page"); else x.removeAttribute("aria-current");
    });
    document.querySelectorAll(".screen").forEach(s =>
      s.classList.toggle("active", s.id === "screen-" + b.dataset.target));
    syncScreenStream();
    if (b.dataset.target === "pantalla") requestAnimationFrame(fitScreen);
  });
document.addEventListener("visibilitychange", () => syncScreenStream());
