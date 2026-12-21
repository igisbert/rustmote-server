import { send, token } from "./connection.js";

// ── Teclas ──
document.querySelectorAll("[data-k]").forEach(b =>
  b.onclick = () => send({ t: "key", k: b.dataset.k }));

// ── Texto (escribir o dictar con el teclado del móvil) ──
const txt = document.getElementById("txt");
function sendText() {
  if (!txt.value) return;
  send({ t: "text", s: txt.value });
  txt.value = "";
}
document.getElementById("send").onclick = sendText;
txt.onkeydown = e => { if (e.key === "Enter") sendText(); };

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
armable(document.getElementById("sleep"), "suspender", { t: "power", a: "sleep" });

// ── Apagado programado: cuenta atrás local, reconciliada con el servidor ──
const schedSetup = document.getElementById("sched-setup");
const schedCount = document.getElementById("sched-count");
const schedRemaining = document.getElementById("sched-remaining");
const schedMin = document.getElementById("sched-min");
const schedMinLabel = document.getElementById("sched-min-label");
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
    const r = await fetch(`/api/power/schedule?${schedAuth()}`);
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

async function doSchedule() {
  const mins = Math.min(1440, Math.max(1, parseInt(schedMin.value) || 15));
  schedMin.value = String(mins);
  try {
    const r = await fetch(`/api/power/schedule?${schedAuth()}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ minutes: mins }),
    });
    if (!r.ok) throw new Error(r.status);
    const j = await r.json();
    schedAt = j.shutdown_at;
    schedOffset = j.server_now - Date.now() / 1000;
    storeSched();
    showSched();
  } catch {}
}
schedMin.oninput = () => {
  const v = parseInt(schedMin.value);
  schedMinLabel.textContent = String(Number.isFinite(v) && v > 0 ? Math.min(1440, v) : 15);
};
const schedOriginal = schedBtn.innerHTML;
let schedArmTimer;
function disarmSched() {
  clearTimeout(schedArmTimer);
  schedBtn.classList.remove("armed");
  schedBtn.innerHTML = schedOriginal;
  delete schedBtn.dataset.armed;
}
schedBtn.onclick = () => {
  const mins = Math.min(1440, Math.max(1, parseInt(schedMin.value) || 15));
  if (schedBtn.dataset.armed) {
    disarmSched();
    doSchedule();
  } else {
    schedBtn.dataset.armed = "1";
    schedBtn.classList.add("armed");
    schedBtn.textContent = `Pulsa otra vez para apagar en ${mins} min`;
    schedArmTimer = setTimeout(disarmSched, 3500);
  }
};
schedCancel.onclick = async () => {
  try {
    await fetch(`/api/power/cancel?${schedAuth()}`, { method: "POST" });
  } catch {}
  clearSched();
};
loadSchedule();
