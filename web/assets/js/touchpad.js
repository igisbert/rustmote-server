import { send } from "./connection.js";
import { getSensitivity } from "./settings.js";

// ── Touchpad ──
const pad = document.getElementById("pad");
let last, moved, t0, wasMulti = false;
let twoTapT = 0, twoTapX = 0, twoTapY = 0;
let precise = false;
pad.ontouchstart = e => {
  last = e.touches[0];
  moved = false;
  t0 = Date.now();
  if (e.touches.length >= 2) {
    wasMulti = true;
    twoTapT = Date.now();
    twoTapX = e.touches[0].clientX;
    twoTapY = e.touches[0].clientY;
  }
};
pad.ontouchmove = e => {
  e.preventDefault();
  const t = e.touches[0];
  const dx = t.clientX - last.clientX, dy = t.clientY - last.clientY;
  if (e.touches.length >= 2) {
    wasMulti = true;
    send({ t: "scroll", dy: Math.round(-dy * 0.3) });
  } else if (!wasMulti) {
    const sens = getSensitivity() * (precise ? 0.35 : 1);
    send({ t: "move", dx: Math.round(dx * sens), dy: Math.round(dy * sens) });
  }
  last = t; moved = true;
};
pad.ontouchend = e => {
  const end = e.changedTouches[0];
  const twoTap = wasMulti && Date.now() - twoTapT < 250
    && Math.hypot(end.clientX - twoTapX, end.clientY - twoTapY) < 14;
  if (twoTap) send({ t: "click", b: "right" });
  else if (!moved && !wasMulti && Date.now() - t0 < 250) send({ t: "click", b: "left" });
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
document.getElementById("mclick").onclick = () => send({ t: "click", b: "middle" });
document.getElementById("rclick").onclick = () => send({ t: "click", b: "right" });
document.getElementById("dclic").onclick = () => {
  send({ t: "click", b: "left" });
  send({ t: "click", b: "left" });
};

const preciseBtn = document.getElementById("precise-toggle");
preciseBtn.onclick = () => {
  precise = !precise;
  preciseBtn.setAttribute("aria-pressed", String(precise));
};

const dragBtn = document.getElementById("drag-toggle");
dragBtn.onclick = () => {
  const down = dragBtn.getAttribute("aria-pressed") !== "true";
  dragBtn.setAttribute("aria-pressed", String(down));
  send({ t: "drag", down });
};
