// ── Ajustes: hoja inferior y preferencias (localStorage, claves mando_*) ──
const $ = id => document.getElementById(id);

function prefBool(key, def) {
  const v = localStorage.getItem(key);
  return v === null ? def : v === "1";
}
function setPrefBool(key, val) {
  localStorage.setItem(key, val ? "1" : "0");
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

function openSheet() {
  clearTimeout(closeTimer);
  sheet.hidden = false;
  backdrop.hidden = false;
  void sheet.offsetWidth; // commit the unhidden state before transitioning
  requestAnimationFrame(() => {
    sheet.classList.add("open");
    backdrop.classList.add("open");
  });
  menuBtn.setAttribute("aria-expanded", "true");
  closeBtn.focus({ preventScroll: true });
}
function closeSheet() {
  sheet.classList.remove("open");
  backdrop.classList.remove("open");
  menuBtn.setAttribute("aria-expanded", "false");
  closeTimer = setTimeout(() => { sheet.hidden = true; backdrop.hidden = true; }, SHEET_MS);
  menuBtn.focus({ preventScroll: true });
}
menuBtn.onclick = openSheet;
closeBtn.onclick = closeSheet;
backdrop.onclick = closeSheet;
document.addEventListener("keydown", e => {
  if (e.key === "Escape" && !sheet.hidden) closeSheet();
});

// ── Aplicadores de cada ajuste ──
function applyLefty(on) {
  document.body.classList.toggle("lefty", on);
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
bindSwitch("set-vibrate", "mando_vibrate", false, () => {});
bindSwitch("set-sound", "mando_sound", false, () => {});
bindSwitch("set-wakelock", "mando_wakelock", false, applyWakeLock);
bindSwitch("set-scrollstrip", "mando_scrollstrip", true, applyScrollStrip);

// ── Sensibilidad del touchpad ──
const sens = $("set-sens"), sensValue = $("sens-value");
sens.value = String(getSensitivity());
sensValue.textContent = `${Number(sens.value).toFixed(1)}×`;
sens.oninput = () => {
  localStorage.setItem("mando_sens", sens.value);
  sensValue.textContent = `${Number(sens.value).toFixed(1)}×`;
};

