import { token } from "./connection.js";
import { syncScreenStream, fitScreen } from "./screen.js";
import "./settings.js";
import { loadAudio, loadBluetooth } from "./media.js";
import "./touchpad.js";
import { loadSchedule } from "./control.js";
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
    if (b.dataset.target === "media") { loadAudio(); loadBluetooth(); }
    if (b.dataset.target === "energia") loadSchedule();
  });
document.addEventListener("visibilitychange", () => syncScreenStream());

// ── Enviar ficheros al PC (uno por petición, en orden) ──
const fileBtn = document.getElementById("file-btn");
const fileInput = document.getElementById("file-input");
fileBtn.onclick = () => fileInput.click();
fileInput.onchange = async () => {
  const files = [...fileInput.files];
  fileInput.value = "";
  if (!files.length) return;
  fileBtn.disabled = true;
  fileBtn.dataset.state = "sending";
  let failed = 0;
  for (const file of files) {
    try {
      const r = await fetch(`/api/files/receive?t=${encodeURIComponent(token || "")}`, {
        method: "POST",
        headers: { "X-Filename": encodeURIComponent(file.name) },
        body: file,
      });
      if (!r.ok) throw new Error(r.status);
    } catch {
      failed++;
    }
  }
  fileBtn.disabled = false;
  fileBtn.dataset.state = failed ? "error" : "ok";
  setTimeout(() => { fileBtn.dataset.state = ""; }, 1600);
};
