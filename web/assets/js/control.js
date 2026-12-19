import { send } from "./connection.js";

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
