import { send, token, apiFetch } from "./connection.js";

// ── Teclas ──
document.querySelectorAll("[data-k]").forEach(b =>
  b.onclick = () => send({ t: "key", k: b.dataset.k }));

// Flechas y retroceso se repiten al mantener pulsado (como un teclado):
// envío en pointerdown, repetición a los 400 ms y cada 90 ms hasta soltar.
document.querySelectorAll('#screen-teclado .arrows button, #screen-teclado button[data-k="backspace"]').forEach(b => {
  b.onclick = null; // el envío va en pointerdown, sin duplicar con el click
  let delayT, intT;
  const fire = () => send({ t: "key", k: b.dataset.k });
  const stop = () => { clearTimeout(delayT); clearInterval(intT); };
  b.addEventListener("pointerdown", () => {
    stop();
    fire();
    delayT = setTimeout(() => { intT = setInterval(fire, 90); }, 400);
  });
  b.addEventListener("contextmenu", e => e.preventDefault());
  document.addEventListener("pointerup", stop);
  document.addEventListener("pointercancel", stop);
});

// ── Texto (escribir o dictar con el teclado del móvil) ──
const txt = document.getElementById("txt");
function sendText() {
  if (!txt.value) return;
  if (send({ t: "text", s: txt.value })) txt.value = "";
}
document.getElementById("send").onclick = sendText;
// En el textarea Enter inserta salto de línea: manda el botón Enviar.

// ── Energía: doble toque. El primero arma (y avisa), el segundo ejecuta. ──
function armable(btn, action, msg) {
  const original = btn.innerHTML; // keep the inline SVG icon intact
  let timer;
  const disarm = () => {
    clearTimeout(timer);
    btn.classList.remove("armed");
    btn.innerHTML = original;
    delete btn.dataset.armed;
  };
  btn.onclick = () => {
    if (btn.dataset.armed) {
      disarm();
      send(msg);
    } else {
      btn.dataset.armed = "1";
      btn.classList.add("armed");
      btn.textContent = "Pulsa otra vez para " + action;
      timer = setTimeout(disarm, 3500);
    }
  };
}
armable(document.getElementById("off"), "apagar", { t: "power", a: "shutdown" });
armable(document.getElementById("restart"), "reiniciar", { t: "power", a: "restart" });
armable(document.getElementById("sleep"), "suspender", { t: "power", a: "sleep" });

// Alt+F4 destructivo: doble toque con texto cortito que no rompe la celda
// (la confirmación pinta el botón en rojo solo mientras está armado).
const altf4Btn = document.getElementById("altf4-btn");
const altf4Original = altf4Btn.innerHTML;
let altf4Timer;
altf4Btn.onclick = () => {
  if (altf4Btn.dataset.armed) {
    clearTimeout(altf4Timer);
    altf4Btn.classList.remove("armed");
    altf4Btn.innerHTML = altf4Original;
    delete altf4Btn.dataset.armed;
    send({ t: "key", k: "altf4" });
  } else {
    altf4Btn.dataset.armed = "1";
    altf4Btn.classList.add("armed");
    altf4Btn.textContent = "¿Seguro?";
    altf4Timer = setTimeout(() => {
      altf4Btn.classList.remove("armed");
      altf4Btn.innerHTML = altf4Original;
      delete altf4Btn.dataset.armed;
    }, 3500);
  }
};

// ── Apagado programado: cuenta atrás local, reconciliada con el servidor ──
const schedSetup = document.getElementById("sched-setup");
const schedCount = document.getElementById("sched-count");
const schedRemaining = document.getElementById("sched-remaining");
const schedMin = document.getElementById("sched-min");
const schedWarn = document.getElementById("sched-warn");
const schedBtn = document.getElementById("sched-btn");
const schedCancel = document.getElementById("sched-cancel");
const SCHED_KEY = "mando_shutdown_at";
const schedAuth = () => `t=${encodeURIComponent(token || "")}`;
let schedAt = null, schedOffset = 0, schedTimer = null;

const fmtCountdown = s => {
  s = Math.max(0, Math.floor(s));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  const mm = String(m).padStart(2, "0"), ss = String(sec).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${m}:${ss}`;
};
function schedLeft() {
  return schedAt === null ? 0 : schedAt - (Date.now() / 1000 + schedOffset);
}
function tickSched() {
  schedRemaining.textContent = fmtCountdown(schedLeft());
}
function showSched() {
  schedSetup.hidden = true;
  schedCount.hidden = false;
  tickSched();
  if (!schedTimer) schedTimer = setInterval(tickSched, 1000);
}
function clearSched() {
  schedAt = null;
  localStorage.removeItem(SCHED_KEY);
  clearInterval(schedTimer);
  schedTimer = null;
  schedSetup.hidden = false;
  schedCount.hidden = true;
}
function storeSched() {
  localStorage.setItem(SCHED_KEY, JSON.stringify({ at: schedAt, offset: schedOffset }));
}

export async function loadSchedule() {
  try {
    const r = await apiFetch(`/api/power/schedule?${schedAuth()}`);
    if (!r.ok) throw new Error(r.status);
    const j = await r.json();
    schedOffset = j.server_now - Date.now() / 1000;
    if (j.shutdown_at) {
      schedAt = j.shutdown_at;
      storeSched();
      showSched();
      return;
    }
  } catch {}
  // Sin estado en el servidor (reinicio) o sin red: manda lo guardado en local.
  try {
    const st = JSON.parse(localStorage.getItem(SCHED_KEY) || "null");
    if (st && st.at - (Date.now() / 1000 + (st.offset || 0)) > 0) {
      schedAt = st.at;
      schedOffset = st.offset || 0;
      showSched();
      return;
    }
  } catch {}
  clearSched();
}

// Unidad elegida: minutos u horas (en horas se aceptan decimales con . o ,)
let schedUnit = "min";
const unitMinBtn = document.getElementById("unit-min");
const unitHoursBtn = document.getElementById("unit-hours");

const SCHED_MAX = 1440;

function schedTotalMins() {
  const v = parseFloat(String(schedMin.value).replace(",", "."));
  if (!Number.isFinite(v) || v <= 0) return null;
  const mins = Math.round(schedUnit === "hours" ? v * 60 : v);
  return mins >= 1 ? mins : null;
}
function schedError(t) {
  if (t === null) return "Introduce al menos 1 minuto.";
  if (t > SCHED_MAX) return "El máximo es de 24 horas.";
  return "";
}
function fmtHours(h) {
  return h.toFixed(2).replace(/\.?0+$/, "").replace(".", ",");
}
function schedLabel() {
  const t = schedTotalMins();
  if (t === null) return "";
  const mins = Math.min(SCHED_MAX, t);
  if (schedUnit !== "hours") return `${mins} min`;
  const h = Math.floor(mins / 60), m = mins % 60;
  if (m === 0) return h === 1 ? "1 hora" : `${h} horas`;
  if (h === 0) return `${mins} minutos`;
  const raw = parseFloat(String(schedMin.value).replace(",", ".")) * 60;
  const tilde = Math.abs(raw - mins) > 0.001 ? "~" : "";
  return `${tilde}${h} ${h === 1 ? "hora" : "horas"} y ${m} ${m === 1 ? "minuto" : "minutos"}`;
}
function setSchedLabelText() {
  const el = document.getElementById("sched-min-label");
  if (el) el.textContent = schedError(schedTotalMins()) ? "—" : schedLabel();
}
function refreshSchedLabel() {
  const err = schedError(schedTotalMins());
  schedWarn.textContent = err;
  schedWarn.hidden = !err;
  schedBtn.disabled = !!err;
  if (schedBtn.dataset.armed) disarmSched();
  setSchedLabelText();
}
function setSchedUnit(u) {
  if (u === schedUnit) return;
  const total = schedTotalMins();
  schedUnit = u;
  unitMinBtn.setAttribute("aria-pressed", String(u === "min"));
  unitHoursBtn.setAttribute("aria-pressed", String(u === "hours"));
  if (total !== null) {
    schedMin.value = u === "hours" ? fmtHours(total / 60) : String(Math.min(SCHED_MAX, Math.max(1, total)));
  }
  refreshSchedLabel();
}
unitMinBtn.onclick = () => setSchedUnit("min");
unitHoursBtn.onclick = () => setSchedUnit("hours");

let schedErrTimer;
async function doSchedule() {
  const total = schedTotalMins();
  if (total === null || total > SCHED_MAX) return;
  try {
    const r = await apiFetch(`/api/power/schedule?${schedAuth()}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ minutes: total }),
    });
    if (!r.ok) throw new Error(r.status);
    const j = await r.json();
    schedAt = j.shutdown_at;
    schedOffset = j.server_now - Date.now() / 1000;
    storeSched();
    showSched();
  } catch {
    schedBtn.textContent = "Error al programar";
    clearTimeout(schedErrTimer);
    schedErrTimer = setTimeout(() => {
      schedBtn.innerHTML = schedOriginal;
      setSchedLabelText();
    }, 2500);
  }
}
schedMin.oninput = refreshSchedLabel;
const schedOriginal = schedBtn.innerHTML;
let schedArmTimer;
function disarmSched() {
  clearTimeout(schedArmTimer);
  schedBtn.classList.remove("armed");
  schedBtn.innerHTML = schedOriginal;
  delete schedBtn.dataset.armed;
  setSchedLabelText();
}
schedBtn.onclick = () => {
  clearTimeout(schedErrTimer);
  if (schedBtn.dataset.armed) {
    disarmSched();
    doSchedule();
  } else {
    schedBtn.dataset.armed = "1";
    schedBtn.classList.add("armed");
    schedBtn.textContent = `Pulsa otra vez para apagar en ${schedLabel()}`;
    schedArmTimer = setTimeout(disarmSched, 3500);
  }
};
schedCancel.onclick = async () => {
  try {
    const r = await apiFetch(`/api/power/cancel?${schedAuth()}`, { method: "POST" });
    if (!r.ok) throw new Error(r.status);
    clearSched();
  } catch {
    const original = schedCancel.textContent;
    schedCancel.textContent = "Error al cancelar";
    setTimeout(() => { schedCancel.textContent = original; }, 2500);
  }
};
loadSchedule();
