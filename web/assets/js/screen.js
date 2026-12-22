import { token, send } from "./connection.js";

// ── Pestañas ──
const scrRes = document.getElementById("scr-res");
const savedRes = localStorage.getItem("mando_scr_res");
if (savedRes !== null && [...scrRes.options].some(o => o.value === savedRes)) {
  scrRes.value = savedRes;
}

export function syncScreenStream(forceRestart = false) {
  const onScreen = document.getElementById("screen-pantalla").classList.contains("active");
  const visible = document.visibilityState === "visible";
  const img = document.getElementById("scr-img");
  if (onScreen && visible) {
    if (forceRestart || !img.getAttribute("src")) {
      img.src = `/api/screen?t=${encodeURIComponent(token || "")}&w=${encodeURIComponent(scrRes.value)}&_=${Date.now()}`;
      hideScrError();
    }
  } else if (img.getAttribute("src")) {
    img.removeAttribute("src");
    hideScrError();
  }
}

scrRes.onchange = () => {
  localStorage.setItem("mando_scr_res", scrRes.value);
  syncScreenStream(true);
};

// ── Pantalla (zoom, arrastre y tap = clic) ──
const scrView = document.getElementById("scr-view");
const scrImg = document.getElementById("scr-img");
const scrZLabel = document.getElementById("scr-zlabel");
const scrRClick = document.getElementById("scr-rclick");
let scrScale = 1, scrX = 0, scrY = 0, scrNextRight = false;

// ── Sin señal: overlay con reintento automático mientras la pestaña está activa ──
const scrError = document.getElementById("scr-error");
let scrRetryTimer = null;
function showScrError() {
  scrError.hidden = false;
  if (!scrRetryTimer) {
    scrRetryTimer = setInterval(() => {
      if (document.getElementById("screen-pantalla").classList.contains("active") && document.visibilityState === "visible") {
        syncScreenStream(true);
      }
    }, 3000);
  }
}
function hideScrError() {
  scrError.hidden = true;
  clearInterval(scrRetryTimer);
  scrRetryTimer = null;
}
scrImg.onerror = () => showScrError();
scrImg.onload = () => hideScrError();
document.getElementById("scr-retry").onclick = () => syncScreenStream(true);

function baseFit() {
  const vw = scrView.clientWidth, vh = scrView.clientHeight;
  const nw = scrImg.naturalWidth || 16, nh = scrImg.naturalHeight || 9;
  const fit = Math.min(vw / nw, vh / nh);
  return { vw, vh, bw: nw * fit, bh: nh * fit };
}

function clampPan() {
  const { vw, vh, bw, bh } = baseFit();
  const sw = bw * scrScale, sh = bh * scrScale;
  if (sw <= vw) scrX = (vw - sw) / 2;
  else scrX = Math.min(0, Math.max(vw - sw, scrX));
  if (sh <= vh) scrY = (vh - sh) / 2;
  else scrY = Math.min(0, Math.max(vh - sh, scrY));
}

function applyScrTransform() {
  const { bw, bh } = baseFit();
  clampPan();
  scrImg.style.width = bw + "px";
  scrImg.style.height = bh + "px";
  scrImg.style.transform = `translate(${scrX}px, ${scrY}px) scale(${scrScale})`;
  scrZLabel.textContent = scrScale.toFixed(1) + "×";
}

export function fitScreen() {
  scrScale = 1;
  scrX = 0;
  scrY = 0;
  applyScrTransform();
}

function zoomAround(newScale, cx, cy) {
  const clamped = Math.min(5, Math.max(1, newScale));
  const ratio = clamped / scrScale;
  scrX = cx - (cx - scrX) * ratio;
  scrY = cy - (cy - scrY) * ratio;
  scrScale = clamped;
  applyScrTransform();
}

scrImg.onload = () => { if (scrScale === 1) fitScreen(); };
window.addEventListener("resize", () => { if (scrScale === 1) fitScreen(); else applyScrTransform(); });

document.getElementById("scr-zin").onclick = () => zoomAround(scrScale * 1.4, scrView.clientWidth / 2, scrView.clientHeight / 2);
document.getElementById("scr-zout").onclick = () => zoomAround(scrScale / 1.4, scrView.clientWidth / 2, scrView.clientHeight / 2);
document.getElementById("scr-zreset").onclick = fitScreen;
scrRClick.onclick = () => {
  scrNextRight = !scrNextRight;
  scrRClick.classList.toggle("armed", scrNextRight);
};

let scrMode = null, scrLastX = 0, scrLastY = 0, scrStartX = 0, scrStartY = 0, scrStartT = 0, scrMoved = false, scrPinchDist = 0;
const touchDist = (a, b) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);

scrView.ontouchstart = e => {
  if (e.touches.length === 1) {
    const t = e.touches[0];
    scrMode = "pan";
    scrStartX = scrLastX = t.clientX;
    scrStartY = scrLastY = t.clientY;
    scrStartT = Date.now();
    scrMoved = false;
  } else if (e.touches.length === 2) {
    scrMode = "pinch";
    scrMoved = true;
    scrPinchDist = touchDist(e.touches[0], e.touches[1]);
  }
};

scrView.ontouchmove = e => {
  e.preventDefault();
  if (scrMode === "pan" && e.touches.length === 1) {
    const t = e.touches[0];
    if (Math.hypot(t.clientX - scrStartX, t.clientY - scrStartY) > 8) scrMoved = true;
    scrX += t.clientX - scrLastX;
    scrY += t.clientY - scrLastY;
    scrLastX = t.clientX;
    scrLastY = t.clientY;
    applyScrTransform();
  } else if (scrMode === "pinch" && e.touches.length === 2) {
    const d = touchDist(e.touches[0], e.touches[1]);
    if (scrPinchDist > 0) {
      const rect = scrView.getBoundingClientRect();
      const mx = (e.touches[0].clientX + e.touches[1].clientX) / 2 - rect.left;
      const my = (e.touches[0].clientY + e.touches[1].clientY) / 2 - rect.top;
      zoomAround(scrScale * (d / scrPinchDist), mx, my);
    }
    scrPinchDist = d;
  }
};

scrView.ontouchend = e => {
  if (scrMode === "pan" && !scrMoved && Date.now() - scrStartT < 300 && e.changedTouches.length === 1) {
    const t = e.changedTouches[0];
    const imgRect = scrImg.getBoundingClientRect();
    if (imgRect.width > 0 && imgRect.height > 0) {
      const rx = (t.clientX - imgRect.left) / imgRect.width;
      const ry = (t.clientY - imgRect.top) / imgRect.height;
      if (rx >= 0 && rx <= 1 && ry >= 0 && ry <= 1) {
        send({ t: "tap_screen", rx, ry, right: scrNextRight });
        if (scrNextRight) {
          scrNextRight = false;
          scrRClick.classList.remove("armed");
        }
        const vr = scrView.getBoundingClientRect();
        const dot = document.createElement("span");
        dot.className = "scr-tap";
        dot.style.left = (t.clientX - vr.left) + "px";
        dot.style.top = (t.clientY - vr.top) + "px";
        scrView.append(dot);
        setTimeout(() => dot.remove(), 360);
      }
    }
  }
  if (e.touches.length === 0) scrMode = null;
};

