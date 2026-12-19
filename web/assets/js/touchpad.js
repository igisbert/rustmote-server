import { send } from "./connection.js";

// ── Touchpad ──
const pad = document.getElementById("pad");
let last, moved, t0, wasMulti = false;
pad.ontouchstart = e => {
  last = e.touches[0];
  moved = false;
  t0 = Date.now();
  if (e.touches.length >= 2) wasMulti = true;
};
pad.ontouchmove = e => {
  e.preventDefault();
  const t = e.touches[0];
  const dx = t.clientX - last.clientX, dy = t.clientY - last.clientY;
  if (e.touches.length >= 2) {
    wasMulti = true;
    send({ t: "scroll", dy: Math.round(-dy * 0.3) });
  } else if (!wasMulti) {
    send({ t: "move", dx: Math.round(dx * 1.8), dy: Math.round(dy * 1.8) });
  }
  last = t; moved = true;
};
pad.ontouchend = e => {
  if (!moved && !wasMulti && Date.now() - t0 < 250) send({ t: "click", b: "left" });
  if (e.touches.length === 0) wasMulti = false;
};

// ── Barrita lateral de scroll (infinita, tipo rueda de ratón) ──
const scrollStrip = document.getElementById("scroll-strip");
let scrollLastY = 0, scrollAcc = 0;
scrollStrip.ontouchstart = e => {
  e.preventDefault();
  scrollLastY = e.touches[0].clientY;
  scrollAcc = 0;
  scrollStrip.classList.add("active");
};
scrollStrip.ontouchmove = e => {
  e.preventDefault();
  const y = e.touches[0].clientY;
  scrollAcc += (y - scrollLastY) * 0.25;
  scrollLastY = y;
  const step = Math.trunc(scrollAcc);
  if (step !== 0) {
    send({ t: "scroll", dy: step });
    scrollAcc -= step;
  }
};
scrollStrip.ontouchend = e => {
  if (e.touches.length === 0) scrollStrip.classList.remove("active");
};
document.getElementById("lclick").onclick = () => send({ t: "click", b: "left" });
document.getElementById("rclick").onclick = () => send({ t: "click", b: "right" });

// ── Modo zurdo: barrita de scroll a la izquierda (botón en la barra superior) ──
const handToggle = document.getElementById("hand-toggle");
function applyHandedness(lefty) {
  document.body.classList.toggle("lefty", lefty);
  handToggle.setAttribute("aria-pressed", String(lefty));
}
applyHandedness(localStorage.getItem("mando_lefty") === "1");
handToggle.onclick = () => {
  const lefty = !document.body.classList.contains("lefty");
  applyHandedness(lefty);
  localStorage.setItem("mando_lefty", lefty ? "1" : "0");
};
