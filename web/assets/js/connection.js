export const token = new URLSearchParams(location.search).get("t");
const proto = location.protocol === "https:" ? "wss" : "ws";
const statusEl = document.getElementById("status");
let ws;
const syncHandlers = [];
const btHandlers = [];

export function onSync(fn) {
  syncHandlers.push(fn);
}

export function onBluetooth(fn) {
  btHandlers.push(fn);
}

function runSync() {
  syncHandlers.forEach(fn => fn());
}

function connect() {
  statusEl.textContent = "conectando…";
  statusEl.className = "";
  ws = new WebSocket(`${proto}://${location.host}/ws?t=${token}`);
  ws.onopen = () => {
    statusEl.textContent = "conectado";
    statusEl.className = "on";
    // Al (re)conectar, refrescar items/buscadores/bluetooth: los eventos
    // emitidos mientras el móvil estaba dormido/desconectado se han perdido,
    // pero el estado del servidor es la foto completa y se vuelve a pedir.
    runSync();
  };
  ws.onmessage = e => {
    try {
      const m = JSON.parse(e.data);
      if (m.t === "sync") runSync();
      else if (m.t === "bluetooth") btHandlers.forEach(fn => fn(m.on));
    } catch {}
  };
  ws.onclose = () => { statusEl.textContent = "sin conexión — reintentando"; statusEl.className = ""; setTimeout(connect, 1000); }; // reconexión automática
}
connect();

// Al volver a primer plano, refrescar también: con la pantalla apagada el
// JS queda congelado y puede haber "sync" perdidos aunque el ws parezca vivo.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") runSync();
});

export const send = o => ws.readyState === 1 && ws.send(JSON.stringify(o));
