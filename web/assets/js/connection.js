export const token = new URLSearchParams(location.search).get("t");
const proto = location.protocol === "https:" ? "wss" : "ws";
const statusEl = document.getElementById("status");
const statusText = document.getElementById("status-text");

function setStatus(state, text) {
  statusEl.dataset.state = state;
  statusText.textContent = text;
  statusEl.setAttribute("aria-label", text);
  statusEl.title = text;
}
let ws;
const syncHandlers = [];
const btHandlers = [];
const volHandlers = [];
const fileOfferHandlers = [];

export function onSync(fn) {
  syncHandlers.push(fn);
}

export function onBluetooth(fn) {
  btHandlers.push(fn);
}

export function onVolume(fn) {
  volHandlers.push(fn);
}

export function onFileOffer(fn) {
  fileOfferHandlers.push(fn);
}

function runSync() {
  syncHandlers.forEach(fn => fn());
}

// ── Reconexión con backoff + ping/pong anti-zombie ──
let retryDelay = 1000, retryTimer = null;
let pingTimer = null, pongTimer = null, flashTimer = null;

function flashStatus() {
  statusEl.classList.add("err");
  clearTimeout(flashTimer);
  flashTimer = setTimeout(() => statusEl.classList.remove("err"), 1000);
}

function stopPing() {
  clearInterval(pingTimer);
  clearTimeout(pongTimer);
  pingTimer = null;
  pongTimer = null;
}

function startPing() {
  stopPing();
  pingTimer = setInterval(() => {
    if (ws?.readyState !== 1) return;
    ws.send('{"t":"ping"}');
    clearTimeout(pongTimer);
    pongTimer = setTimeout(() => ws.close(), 5000);
  }, 20000);
}

function connect() {
  clearTimeout(retryTimer);
  setStatus("connecting", "Conectando…");
  ws = new WebSocket(`${proto}://${location.host}/ws?t=${token}`);
  ws.onopen = () => {
    retryDelay = 1000;
    setStatus("on", "Conectado");
    startPing();
    // Al (re)conectar, refrescar items/buscadores/bluetooth: los eventos
    // emitidos mientras el móvil estaba dormido/desconectado se han perdido,
    // pero el estado del servidor es la foto completa y se vuelve a pedir.
    runSync();
  };
  ws.onmessage = e => {
    try {
      const m = JSON.parse(e.data);
      if (m.t === "file_offer") fileOfferHandlers.forEach(fn => { try { fn(m); } catch {} });
      else if (m.t === "pong") clearTimeout(pongTimer);
      else if (m.t === "sync") runSync();
      else if (m.t === "bluetooth") btHandlers.forEach(fn => fn(m.on));
      else if (m.t === "volume") volHandlers.forEach(fn => fn());
    } catch {}
  };
  ws.onclose = () => {
    stopPing();
    setStatus("off", "Sin conexión, reintentando");
    retryTimer = setTimeout(connect, retryDelay);
    retryDelay = Math.min(30000, retryDelay * 2);
  };
}
connect();

// Al volver a primer plano, refrescar también: con la pantalla apagada el
// JS queda congelado y puede haber "sync" perdidos aunque el ws parezca vivo.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState !== "visible") return;
  runSync();
  if (!ws || ws.readyState === 3) {
    clearTimeout(retryTimer);
    retryDelay = 1000;
    connect();
  }
});

export const send = o => {
  if (ws.readyState === 1) {
    ws.send(JSON.stringify(o));
    return true;
  }
  flashStatus();
  return false;
};
