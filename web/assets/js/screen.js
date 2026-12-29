import { token, send, apiFetch } from "./connection.js";

// ── Resolución: opciones relativas al monitor real (sin popup nativo) ──
const resGroup = document.getElementById("scr-res-group");
let resBtns = [];
let scrResValue = "1920";
function setResValue(value) {
  scrResValue = value;
  resBtns.forEach(b => b.setAttribute("aria-pressed", String(b.dataset.res === value)));
}

function buildResOptions(options) {
  resGroup.replaceChildren();
  resBtns = options.map(opt => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.dataset.res = String(opt.value);
    btn.textContent = opt.label;
    if (opt.title) {
      btn.title = opt.title;
      btn.setAttribute("aria-label", opt.title);
    }
    btn.onclick = () => {
      setResValue(btn.dataset.res);
      localStorage.setItem("mando_scr_res", scrResValue);
      syncScreenStream(true);
    };
    resGroup.append(btn);
    return btn;
  });
  const savedRes = localStorage.getItem("mando_scr_res");
  if (savedRes !== null && resBtns.some(b => b.dataset.res === savedRes)) {
    setResValue(savedRes);
  } else {
    // Default: the widest option that stays at or below 1920px wide.
    const chosen = [...options].reverse().find(o => o.width <= 1920) ?? options[0];
    setResValue(String(chosen.value));
  }
}

function fallbackResOptions() {
  return [
    { value: 1280, width: 1280, label: "1280×720" },
    { value: 1920, width: 1920, label: "1920×1080" },
    { value: 0, width: 99999, label: "Nativa", title: "Resolución nativa" },
  ];
}

async function loadResOptions() {
  try {
    const r = await apiFetch(`/api/screen-info?t=${encodeURIComponent(token || "")}`);
    if (!r.ok) throw new Error(r.status);
    const { width: W, height: H } = await r.json();
    if (!W || !H) throw new Error("bad screen-info");
    const byWidth = new Map();
    for (const scale of [0.5, 0.75, 1]) {
      const w = Math.max(640, Math.round(W * scale));
      const h = Math.max(1, Math.round(H * w / W));
      byWidth.set(w, {
        value: scale === 1 ? 0 : w,
        width: w,
        label: `${w}×${h}`,
        title: scale === 1 ? `Nativa (${W}×${H})` : `${Math.round(scale * 100)}% de la nativa (${w}×${h})`,
      });
    }
    buildResOptions([...byWidth.values()].sort((a, b) => a.width - b.width));
  } catch {
    buildResOptions(fallbackResOptions());
  }
  syncScreenStream(true);
}

export function syncScreenStream(forceRestart = false) {
  const onScreen = document.getElementById("screen-pantalla").classList.contains("active");
  const visible = document.visibilityState === "visible";
  const img = document.getElementById("scr-img");
  if (onScreen && visible) {
    if (forceRestart || !img.getAttribute("src")) {
      img.src = `/api/screen?t=${encodeURIComponent(token || "")}&w=${encodeURIComponent(scrResValue)}&_=${Date.now()}`;
      hideScrError();
    }
  } else {
    if (!onScreen) disarmRClick();
    if (img.getAttribute("src")) {
      img.removeAttribute("src");
      hideScrError();
    }
  }
}

loadResOptions();

// ── Pantalla (zoom, arrastre y tap = clic) ──
const scrView = document.getElementById("scr-view");
const scrImg = document.getElementById("scr-img");
const scrRClick = document.getElementById("scr-rclick");
let scrScale = 1, scrX = 0, scrY = 0, scrNextRight = false;

function disarmRClick() {
  scrNextRight = false;
  scrRClick.classList.remove("armed");
}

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
document.getElementById("scr-retry").onclick = () => syncScreenStream(true);

// Cached dimensions: touchmove must not read layout every event.
let scrViewW = 0, scrViewH = 0, scrViewLeft = 0, scrViewTop = 0, scrNatW = 16, scrNatH = 9;
function refreshScrDims() {
  const r = scrView.getBoundingClientRect();
  scrViewW = scrView.clientWidth;
  scrViewH = scrView.clientHeight;
  scrViewLeft = r.left;
  scrViewTop = r.top;
  scrNatW = scrImg.naturalWidth || 16;
  scrNatH = scrImg.naturalHeight || 9;
}

function baseFit() {
  if (!scrViewW || !scrViewH) refreshScrDims();
  const vw = scrViewW, vh = scrViewH;
  const nw = scrNatW, nh = scrNatH;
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

scrImg.addEventListener("load", () => {
  hideScrError();
  refreshScrDims();
  if (scrScale === 1) fitScreen();
});
window.addEventListener("resize", () => {
  refreshScrDims();
  if (scrScale === 1) fitScreen(); else applyScrTransform();
});

scrRClick.onclick = () => {
  scrNextRight = !scrNextRight;
  scrRClick.classList.toggle("armed", scrNextRight);
};

let scrMode = null, scrLastX = 0, scrLastY = 0, scrStartX = 0, scrStartY = 0, scrStartT = 0, scrMoved = false, scrPinchDist = 0;
const touchDist = (a, b) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);

scrView.ontouchstart = e => {
  if (e.target.closest("#scr-retry")) return;
  e.preventDefault();
  refreshScrDims();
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
      const mx = (e.touches[0].clientX + e.touches[1].clientX) / 2 - scrViewLeft;
      const my = (e.touches[0].clientY + e.touches[1].clientY) / 2 - scrViewTop;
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

scrView.ontouchcancel = () => {
  scrMode = null;
  scrMoved = false;
  scrPinchDist = 0;
};

