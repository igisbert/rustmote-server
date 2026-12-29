import { token, apiFetch } from "./connection.js";
import { hiddenAudioIds, setHiddenAudioIds, loadAudio } from "./media.js";

// ── Ajustes: hoja inferior y preferencias (localStorage, claves mando_*) ──
const $ = id => document.getElementById(id);

function prefBool(key, def) {
  const v = localStorage.getItem(key);
  return v === null ? def : v === "1";
}
function setPrefBool(key, val) {
  localStorage.setItem(key, val ? "1" : "0");
}

export function getAutoReceive() {
  // Only the Android shell can really auto-receive (its foreground service
  // downloads to MediaStore). In a plain browser the automatic-download
  // path is at the mercy of the browser, so it stays off there.
  try {
    if (window.RustmoteNative) return !!window.RustmoteNative.autoReceive();
  } catch {}
  return false;
}

export function getSensitivity() {
  const v = parseFloat(localStorage.getItem("mando_sens"));
  return Number.isFinite(v) ? Math.min(3, Math.max(1, v)) : 1.8;
}

// ── Abrir/cerrar la hoja (animada con transform; ver index.css) ──
const sheet = $("sheet"), backdrop = $("sheet-backdrop");
const menuBtn = $("menu-btn"), closeBtn = $("sheet-close");
const SHEET_MS = 280;
let closeTimer;
let sheetOpen = false;

function openSheet() {
  if (sheetOpen) return;
  sheetOpen = true;
  clearTimeout(closeTimer);
  sheet.hidden = false;
  backdrop.hidden = false;
  sheet.classList.remove("open");
  backdrop.classList.remove("open");
  void sheet.offsetWidth; // commit the closed state before transitioning
  sheet.classList.add("open");
  backdrop.classList.add("open");
  menuBtn.setAttribute("aria-expanded", "true");
  loadAudioVisibility();
}
function closeSheet() {
  if (!sheetOpen) return;
  sheetOpen = false;
  clearTimeout(closeTimer);
  sheet.classList.remove("open");
  backdrop.classList.remove("open");
  menuBtn.setAttribute("aria-expanded", "false");
  closeTimer = setTimeout(() => { sheet.hidden = true; backdrop.hidden = true; }, SHEET_MS);
}
menuBtn.onclick = openSheet;
closeBtn.onclick = closeSheet;
backdrop.onclick = closeSheet;
document.addEventListener("keydown", e => {
  if (e.key === "Escape" && !sheet.hidden) closeSheet();
});

// ── Cerrar deslizando hacia abajo desde la cabecera (tirador/título) ──
const dragZones = [sheet.querySelector(".sheet-handle"), sheet.querySelector(".sheet-head")];
let dragStartY = null, dragDy = 0;
const canStartDrag = target => sheetOpen && !target.closest("#sheet-close");
function dragBegin(y) {
  dragStartY = y;
  dragDy = 0;
  sheet.style.transition = "none";
}
function dragMove(y) {
  if (dragStartY === null) return;
  dragDy = Math.max(0, y - dragStartY);
  sheet.style.transform = `translateY(${dragDy}px)`;
}
function dragEnd() {
  if (dragStartY === null) return;
  const shouldClose = dragDy > 90;
  dragStartY = null;
  dragDy = 0;
  sheet.style.transition = "";
  sheet.style.transform = "";
  if (shouldClose) closeSheet();
}

// Mouse / pen: pointer events.
document.addEventListener("pointermove", e => {
  if (e.pointerType !== "touch") dragMove(e.clientY);
});
document.addEventListener("pointerup", e => {
  if (e.pointerType !== "touch") dragEnd();
});
document.addEventListener("pointercancel", e => {
  if (e.pointerType !== "touch") dragEnd();
});

// Touch: touch events + preventDefault. Chromium ignores the next tap on the
// whole page after a quick swipe inside a touch-action:none area (crbug
// 40727033), so these zones avoid touch-action:none and block panning here.
dragZones.forEach(el => {
  if (!el) return;
  el.addEventListener("pointerdown", e => {
    if (e.pointerType === "touch" || !canStartDrag(e.target)) return;
    dragBegin(e.clientY);
  });
  el.addEventListener("touchstart", e => {
    if (!canStartDrag(e.target)) return;
    if (e.touches.length !== 1) { dragEnd(); return; }
    e.preventDefault();
    dragBegin(e.touches[0].clientY);
  }, { passive: false });
  el.addEventListener("touchmove", e => {
    if (dragStartY === null) return;
    if (e.touches.length !== 1) { dragEnd(); return; }
    e.preventDefault();
    dragMove(e.touches[0].clientY);
  }, { passive: false });
  el.addEventListener("touchend", dragEnd);
  el.addEventListener("touchcancel", dragEnd);
});

// ── Aplicadores de cada ajuste ──
function applyLefty(on) {
  document.body.classList.toggle("lefty", on);
}
function applyDockInvert(on) {
  document.body.classList.toggle("dock-inverted", on);
}
function applyScrollStrip(visible) {
  document.body.classList.toggle("no-scrollstrip", !visible);
}

let wakeSentinel = null;

async function applyWakeLock(on) {
  if (!on) {
    wakeSentinel?.release().catch(() => {});
    wakeSentinel = null;
    return;
  }
  // La Wake Lock API solo existe en contextos seguros (HTTPS/localhost):
  // en HTTP por LAN este ajuste no hace nada hasta que haya certificado.
  if (!("wakeLock" in navigator) || document.visibilityState !== "visible" || wakeSentinel) return;
  try {
    wakeSentinel = await navigator.wakeLock.request("screen");
    wakeSentinel.addEventListener("release", () => { wakeSentinel = null; });
  } catch {}
}
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && prefBool("mando_wakelock", false)) applyWakeLock(true);
});

// ── Feedback al pulsar botones: vibración y/o clic de sonido (si están activados) ──
let audioCtx = null;
function clickSound() {
  try {
    audioCtx ??= new (window.AudioContext || window.webkitAudioContext)();
    const t = audioCtx.currentTime;
    const osc = audioCtx.createOscillator(), gain = audioCtx.createGain();
    osc.type = "sine";
    osc.frequency.value = 1400;
    gain.gain.setValueAtTime(0.06, t);
    gain.gain.exponentialRampToValueAtTime(0.001, t + 0.06);
    osc.connect(gain).connect(audioCtx.destination);
    osc.start(t);
    osc.stop(t + 0.07);
  } catch {}
}
document.addEventListener("pointerdown", e => {
  if (!e.target.closest("button")) return;
  if (prefBool("mando_vibrate", false)) navigator.vibrate?.(8);
  if (prefBool("mando_sound", false)) clickSound();
});

function setSettingNote(id, text) {
  const el = $(id);
  if (!el) return;
  el.textContent = text;
  el.hidden = !text;
}

// ── Interruptores ──
function bindSwitch(id, key, def, apply) {
  const el = $(id);
  let val = prefBool(key, def);
  el.setAttribute("aria-checked", String(val));
  apply(val);
  el.onclick = () => {
    val = !val;
    el.setAttribute("aria-checked", String(val));
    setPrefBool(key, val);
    apply(val);
  };
}
bindSwitch("set-lefty", "mando_lefty", false, applyLefty);
bindSwitch("set-dockinvert", "mando_dock_inverted", false, applyDockInvert);
bindSwitch("set-vibrate", "mando_vibrate", false, () => {});
bindSwitch("set-sound", "mando_sound", false, () => {});
bindSwitch("set-wakelock", "mando_wakelock", false, applyWakeLock);
bindSwitch("set-scrollstrip", "mando_scrollstrip", true, applyScrollStrip);
bindSwitch("set-filebtn", "mando_filebtn", true, visible => {
  document.getElementById("file-btn").hidden = !visible;
});
// Auto-receive only exists inside the Android shell (native service owns
// reception). In a plain browser the switch stays disabled and off.
{
  const el = $("set-autoreceive");
  let inShell = false;
  try { inShell = !!window.RustmoteNative; } catch {}
  if (!inShell) {
    el.disabled = true;
    el.setAttribute("aria-checked", "false");
    el.title = "Solo disponible en la aplicación de Android";
    setSettingNote("note-autoreceive", "Solo en la app de Android");
    setPrefBool("mando_autoreceive", false);
  } else {
    let val = getAutoReceive();
    setPrefBool("mando_autoreceive", val);
    el.setAttribute("aria-checked", String(val));
    el.onclick = () => {
      val = !val;
      el.setAttribute("aria-checked", String(val));
      setPrefBool("mando_autoreceive", val);
      try { window.RustmoteNative?.setAutoReceive?.(val); } catch {}
    };
  }
}

// Sin soporte de la API, el interruptor se deshabilita en vez de mentir
if (!("vibrate" in navigator)) {
  const el = $("set-vibrate");
  el.disabled = true;
  el.setAttribute("aria-checked", "false");
  setSettingNote("note-vibrate", "No disponible en este navegador");
  setPrefBool("mando_vibrate", false);
}
if (!("wakeLock" in navigator)) {
  const el = $("set-wakelock");
  el.disabled = true;
  el.setAttribute("aria-checked", "false");
  setSettingNote("note-wakelock", window.isSecureContext ? "No disponible en este navegador" : "Requiere HTTPS");
  setPrefBool("mando_wakelock", false);
}

// ── Sensibilidad del touchpad ──
const sens = $("set-sens"), sensValue = $("sens-value");
const fmtSens = v => `${Number(v).toFixed(1).replace(".", ",")}×`;
sens.value = String(getSensitivity());
sensValue.textContent = fmtSens(sens.value);
sens.oninput = () => {
  localStorage.setItem("mando_sens", sens.value);
  sensValue.textContent = fmtSens(sens.value);
};

// ── Audio: ocultar dispositivos de la lista de Media (localStorage) ──
const CHECK_SVG = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>';
const EYE_SVG = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z"/><circle cx="12" cy="12" r="3"/></svg>';
const EYE_OFF_SVG = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z"/><circle cx="12" cy="12" r="3"/><path d="m4 4 16 16"/></svg>';

async function loadAudioVisibility() {
  const list = $("audio-hide-list");
  try {
    const r = await apiFetch(`/api/audio?t=${encodeURIComponent(token || "")}`);
    if (!r.ok) throw new Error(r.status);
    const state = await r.json();
    const hidden = hiddenAudioIds();
    list.replaceChildren(...state.devices.map(d => {
      const isHidden = hidden.has(d.id);
      const row = document.createElement("div");
      row.className = "setting-row" + (isHidden ? " is-hidden" : "");
      const name = document.createElement("span");
      name.textContent = d.name;
      row.append(name);
      if (d.id === state.default_id) {
        const tick = document.createElement("span");
        tick.className = "tick";
        tick.innerHTML = CHECK_SVG;
        row.append(tick);
      }
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "vis-btn";
      btn.innerHTML = isHidden ? EYE_OFF_SVG : EYE_SVG;
      btn.disabled = d.id === state.default_id; // el predeterminado no se oculta
      btn.setAttribute("aria-pressed", String(isHidden));
      btn.setAttribute("aria-label", `${isHidden ? "Mostrar" : "Ocultar"} ${d.name}`);
      btn.onclick = () => {
        const s = hiddenAudioIds();
        if (s.has(d.id)) s.delete(d.id); else s.add(d.id);
        setHiddenAudioIds(s);
        loadAudio(); // refresca la lista de Media al momento
        loadAudioVisibility();
      };
      name.onclick = () => btn.click(); // tocar el nombre alterna el ojo
      row.append(btn);
      return row;
    }));
  } catch {
    const p = document.createElement("p");
    p.className = "hint";
    p.textContent = "No se pudo cargar el audio.";
    list.replaceChildren(p);
  }
}

