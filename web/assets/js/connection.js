const urlToken = new URLSearchParams(location.search).get("t");
try {
  if (urlToken) localStorage.setItem("mando_token", urlToken);
} catch {}
export const token = urlToken
  || (() => { try { return localStorage.getItem("mando_token"); } catch { return null; } })()
  || "";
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
    pongTimer = setTimeout(() => reconnectNow(), 5000);
  }, 10000);
}

// Fresh socket right now (what a page refresh does): drop any pending
// backoff and any half-open zombie socket.
export function reconnectNow() {
  clearTimeout(retryTimer);
  stopPing();
  retryDelay = 1000;
  if (ws && ws.readyState <= 1) {
    ws.onclose = null;
    try { ws.close(); } catch {}
  }
  connect();
}

function scheduleRetry() {
  stopPing();
  setStatus("off", "Sin conexión, reintentando");
  clearTimeout(retryTimer);
  retryTimer = setTimeout(connect, retryDelay);
  // LAN reconnects are instant when the server is back; a long backoff
  // only makes the spinner sit there for up to half a minute.
  retryDelay = Math.min(5000, retryDelay * 2);
}

function connect() {
  clearTimeout(retryTimer);
  setStatus("connecting", "Conectando…");
  try {
    ws = new WebSocket(`${proto}://${location.host}/ws?t=${token}`);
  } catch {
    scheduleRetry();
    return;
  }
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
  ws.onerror = () => {
    try { ws.close(); } catch {}
  };
  ws.onclose = () => scheduleRetry();
}
connect();

// Al volver a primer plano, refrescar también: con la pantalla apagada el
// JS queda congelado y puede haber "sync" perdidos aunque el ws parezca vivo.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState !== "visible") return;
  runSync();
  if (!ws || ws.readyState !== 1) {
    reconnectNow();
  } else {
    // Socket claims OPEN but may be a half-open zombie after sleep/roam:
    // probe it now instead of waiting for the next scheduled ping.
    try { ws.send('{"t":"ping"}'); } catch {}
    clearTimeout(pongTimer);
    pongTimer = setTimeout(() => {
      if (ws?.readyState === 1) reconnectNow();
    }, 2500);
  }
});

// Network came (back) up: reconnect immediately, don't sit out a backoff.
window.addEventListener("online", () => reconnectNow());

// Tap the status icon to force a reconnect when not connected.
statusEl.addEventListener("click", () => {
  if (ws?.readyState !== 1) reconnectNow();
});

export const send = o => {
  if (ws?.readyState === 1) {
    ws.send(JSON.stringify(o));
    return true;
  }
  flashStatus();
  return false;
};

// Any authenticated API call returning 401 means the stored token is no
// longer valid: let index.js show the re-pairing screen.
export async function apiFetch(input, init) {
  const r = await fetch(input, init);
  if (r.status === 401) {
    window.dispatchEvent(new CustomEvent("rustmote-unauthorized"));
  }
  return r;
}
