import { send } from "./connection.js";
import { getSensitivity } from "./settings.js";

// ── Touchpad: gestos ──
// 1 dedo toque: clic izquierdo. 1 dedo mantener y mover: arrastrar.
// 1 dedo mantener y soltar quieto: clic derecho. 2 dedos toque: clic
// central. 2 dedos pinza: zoom del contenido del PC (Ctrl+rueda).
// La decisión del toque largo se toma al mover o al soltar, nunca al
// cumplirse el tiempo: al armarse solo se marca el borde del pad.
const pad = document.getElementById("pad");
const touchDist = ts =>
  Math.hypot(ts[0].clientX - ts[1].clientX, ts[0].clientY - ts[1].clientY);
let last = null, moved = false, t0 = 0, startX = 0, startY = 0;
let maxFingers = 0, multiT = 0, multiX = 0, multiY = 0;
let longTimer = null, dragArmed = false, dragging = false;
let pinchDist = 0, pinchStart = 0, pinching = false, pinchAcc = 0;
let precise = false;

// One-finger moves are coalesced to ~1 message per animation frame
// instead of one per touch event (60-240/s).
let pendingDx = 0, pendingDy = 0, moveRaf = 0;
function flushPendingMove() {
  if (moveRaf) { cancelAnimationFrame(moveRaf); moveRaf = 0; }
  const dx = pendingDx, dy = pendingDy;
  pendingDx = 0; pendingDy = 0;
  if (dx || dy) send({ t: "move", dx, dy });
}
function queueMove(dx, dy) {
  pendingDx += dx;
  pendingDy += dy;
  if (!moveRaf) moveRaf = requestAnimationFrame(flushPendingMove);
}

function disarm() {
  clearTimeout(longTimer);
  dragArmed = false;
  pad.classList.remove("holding");
}

pad.ontouchstart = e => {
  e.preventDefault();
  const n = e.touches.length;
  maxFingers = Math.max(maxFingers, n);
  if (n === 1) {
    last = e.touches[0];
    moved = false;
    dragging = false;
    t0 = Date.now();
    startX = last.clientX;
    startY = last.clientY;
    clearTimeout(longTimer);
    longTimer = setTimeout(() => {
      if (maxFingers === 1 && !moved) {
        dragArmed = true;
        pad.classList.add("holding");
      }
    }, 450);
  } else if (n === 2) {
    disarm();
    multiT = Date.now();
    multiX = e.touches[0].clientX;
    multiY = e.touches[0].clientY;
    pinchDist = touchDist(e.touches);
    pinchStart = pinchDist;
    pinching = false;
    pinchAcc = 0;
  }
  last = e.touches[0];
};

pad.ontouchmove = e => {
  e.preventDefault();
  if (e.touches.length >= 2) {
    disarm();
    if (e.touches.length === 2) {
      const d = touchDist(e.touches);
      if (!pinching) {
        // Activar pronto contando desde el inicio: una pinza corta ya
        // produce su primer paso sin perder el recorrido previo.
        if (Math.abs(d - pinchStart) > 6) {
          pinching = true;
          pinchAcc = d - pinchStart;
        }
      } else {
        pinchAcc += d - pinchDist;
      }
      if (pinching) {
        const step = Math.trunc(pinchAcc / 8);
        if (step !== 0) {
          send({ t: "scroll", dy: -step, ctrl: true });
          pinchAcc -= step * 8;
        }
      }
      pinchDist = d;
    }
    last = e.touches[0];
    return;
  }

  const t = e.touches[0];
  const sens = getSensitivity() * (precise ? 0.35 : 1);
  const displaced = Math.hypot(t.clientX - startX, t.clientY - startY) > 10;
  if (!moved && !displaced) {
    // Zona muerta inicial: el cursor no se mueve hasta salir de ella, así
    // el toque y el ancla del arrastre quedan donde se aparcó el cursor,
    // sin que la deriva del dedo en la espera desplace la selección.
    last = t;
    return;
  }
  if (!moved) {
    // Primera salida de la zona muerta: vaciar lo acumulado de golpe. Si
    // estaba armado, el botón baja antes de ese primer movimiento.
    moved = true;
    clearTimeout(longTimer);
    if (maxFingers === 1) {
      if (dragArmed) {
        send({ t: "drag", down: true });
        dragging = true;
        pad.classList.remove("holding");
      }
      send({
        t: "move",
        dx: Math.round((t.clientX - startX) * sens),
        dy: Math.round((t.clientY - startY) * sens),
      });
    }
    last = t;
    return;
  }
  if (maxFingers === 1) {
    queueMove(
      Math.round((t.clientX - last.clientX) * sens),
      Math.round((t.clientY - last.clientY) * sens),
    );
  }
  last = t;
};

pad.ontouchend = e => {
  flushPendingMove();
  if (e.touches.length > 0) {
    last = e.touches[0];
    return;
  }
  clearTimeout(longTimer);
  if (dragging) {
    send({ t: "drag", down: false });
  } else if (dragArmed) {
    send({ t: "click", b: "right" });
  } else if (maxFingers === 1) {
    if (!moved && Date.now() - t0 < 250) send({ t: "click", b: "left" });
  } else if (maxFingers === 2) {
    const twoTap = !pinching && Date.now() - multiT < 250
      && last && Math.hypot(last.clientX - multiX, last.clientY - multiY) < 14;
    if (twoTap) send({ t: "click", b: "middle" });
  }
  dragArmed = false;
  dragging = false;
  pinching = false;
  pinchAcc = 0;
  maxFingers = 0;
  pad.classList.remove("holding");
};

// If the OS interrupts the gesture (notification, nav swipe), never
// leave the PC's left button stuck down.
pad.ontouchcancel = () => {
  flushPendingMove();
  clearTimeout(longTimer);
  if (dragging) send({ t: "drag", down: false });
  dragArmed = false;
  dragging = false;
  pinching = false;
  pinchAcc = 0;
  maxFingers = 0;
  last = null;
  pad.classList.remove("holding");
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

const preciseBtn = document.getElementById("precise-toggle");
preciseBtn.onclick = () => {
  precise = !precise;
  preciseBtn.setAttribute("aria-pressed", String(precise));
};
