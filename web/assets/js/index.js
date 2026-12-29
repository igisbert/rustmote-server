import { token, onFileOffer, apiFetch } from "./connection.js";
import { syncScreenStream, fitScreen } from "./screen.js";
import { getAutoReceive } from "./settings.js";
import { loadAudio, loadBluetooth } from "./media.js";
import "./touchpad.js";
import { loadSchedule } from "./control.js";
import "./apps.js";

// ── Pestañas ──
document.querySelectorAll(".nav-btn").forEach(b =>
  b.onclick = () => {
    document.querySelectorAll(".nav-btn").forEach(x => {
      const on = x === b;
      x.classList.toggle("active", on);
      if (on) x.setAttribute("aria-current", "page"); else x.removeAttribute("aria-current");
    });
    document.querySelectorAll(".screen").forEach(s =>
      s.classList.toggle("active", s.id === "screen-" + b.dataset.target));
    syncScreenStream();
    if (b.dataset.target === "pantalla") requestAnimationFrame(fitScreen);
    if (b.dataset.target === "media") { loadAudio(); loadBluetooth(); }
    if (b.dataset.target === "energia") loadSchedule();
  });
document.addEventListener("visibilitychange", () => syncScreenStream());

// ── Enviar ficheros al PC (uno por petición, en orden) ──
const fileBtn = document.getElementById("file-btn");
const fileInput = document.getElementById("file-input");
fileBtn.onclick = () => fileInput.click();
fileInput.onchange = async () => {
  const files = [...fileInput.files];
  fileInput.value = "";
  if (!files.length) return;
  fileBtn.disabled = true;
  fileBtn.dataset.state = "sending";
  let failed = 0;
  for (const file of files) {
    try {
      const r = await apiFetch(`/api/files/receive?t=${encodeURIComponent(token || "")}`, {
        method: "POST",
        headers: { "X-Filename": encodeURIComponent(file.name) },
        body: file,
      });
      if (!r.ok) throw new Error(r.status);
    } catch {
      failed++;
    }
  }
  fileBtn.disabled = false;
  fileBtn.dataset.state = failed ? "error" : "ok";
  setTimeout(() => { fileBtn.dataset.state = ""; }, 1600);
};

// ── Recibir archivos del PC (oferta por WebSocket, descarga en orden) ──
const offerBox = document.getElementById("file-offer");
const offerText = document.getElementById("file-offer-text");
const offerList = document.getElementById("file-offer-list");
const offerOk = document.getElementById("file-offer-ok");
const offerNo = document.getElementById("file-offer-no");
let currentOffer = null;

const CHECK_SVG = '<svg class="inline-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>';
const offerToast = document.getElementById("file-toast");
const offerToastText = document.getElementById("file-toast-text");
let receiving = false;
let pendingOffer = null;
let toastTimer = null;
let lastFailed = null;

function hideOffer() {
  currentOffer = null;
  lastFailed = null;
  offerBox.hidden = true;
  offerOk.disabled = false;
  offerNo.disabled = false;
  offerOk.textContent = "Recibir todo";
}

function showToast(text, hideAfterMs = 0) {
  offerToastText.textContent = text;
  offerToast.hidden = false;
  clearTimeout(toastTimer);
  if (hideAfterMs) toastTimer = setTimeout(() => { offerToast.hidden = true; }, hideAfterMs);
}

async function downloadOffer(offer, files, onProgress) {
  const failedFiles = [];
  for (const [i, file] of files.entries()) {
    onProgress(i, file);
    try {
      const r = await apiFetch(`/api/files/${encodeURIComponent(offer.id)}/${file.index}?t=${encodeURIComponent(token || "")}`);
      if (!r.ok) throw new Error(r.status);
      const blob = await r.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = file.name;
      document.body.append(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 4000);
      await new Promise(res => setTimeout(res, 350));
    } catch {
      failedFiles.push(file);
    }
  }
  return failedFiles;
}

async function receiveOffer(offer, fromPopup, files = offer.files) {
  if (receiving) {
    pendingOffer = offer;
    return;
  }
  receiving = true;
  if (fromPopup) {
    offerOk.disabled = true;
    offerNo.disabled = true;
  }
  const failedFiles = await downloadOffer(offer, files, (i, file) => {
    const msg = `Recibiendo ${i + 1}/${files.length}: ${file.name}`;
    if (fromPopup) offerText.textContent = msg; else showToast(msg);
  });
  receiving = false;
  lastFailed = failedFiles.length ? failedFiles : null;
  if (fromPopup) {
    offerNo.disabled = false;
    if (failedFiles.length) {
      offerText.textContent = `Error al recibir (${failedFiles.length} de ${files.length}).`;
      offerOk.disabled = false;
      offerOk.textContent = "Reintentar";
    } else {
      offerText.innerHTML = `Recibidos ${CHECK_SVG}`;
      setTimeout(hideOffer, 1600);
    }
  } else if (failedFiles.length) {
    showToast(`Error al recibir (${failedFiles.length} de ${files.length}).`, 3000);
  } else {
    offerToastText.innerHTML = `Recibidos ${CHECK_SVG}`;
    offerToast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { offerToast.hidden = true; }, 1600);
  }
  if (pendingOffer) {
    const next = pendingOffer;
    pendingOffer = null;
    handleOffer(next);
  }
}

const fmtFileSize = n => n >= 1e9 ? `${(n / 1e9).toFixed(1).replace(".", ",")} GB` : n >= 1e6 ? `${(n / 1e6).toFixed(1).replace(".", ",")} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

function showOfferPopup(offer) {
  currentOffer = offer;
  lastFailed = null;
  offerOk.disabled = false;
  offerNo.disabled = false;
  offerOk.textContent = "Recibir todo";
  const n = offer.files?.length ?? 0;
  const from = offer.from?.trim() ? offer.from : "Tu ordenador";
  offerText.textContent = `${from} quiere enviarte ${n} archivo${n === 1 ? "" : "s"}.`;
  // Per-file direct links: a tap on one is a genuine user-gesture download,
  // which is the fallback if the browser blocks the automatic sequence.
  offerList.replaceChildren(...(offer.files ?? []).map(file => {
    const li = document.createElement("li");
    const a = document.createElement("a");
    a.href = `/api/files/${encodeURIComponent(offer.id)}/${file.index}?t=${encodeURIComponent(token || "")}`;
    a.download = file.name;
    a.title = file.name;
    const name = document.createElement("span");
    name.className = "file-name";
    name.textContent = file.name;
    const size = document.createElement("span");
    size.className = "file-size";
    size.textContent = fmtFileSize(file.size ?? 0);
    a.append(name, size);
    li.append(a);
    return li;
  }));
  // Inside the Android shell the per-file links cannot download either
  // (no DownloadListener): hide the list when native reception is available.
  try {
    offerList.hidden = typeof window.RustmoteNative?.receivePendingOffer === "function";
  } catch {
    offerList.hidden = false;
  }
  offerBox.hidden = false;
  offerOk.focus({ preventScroll: true });
}

// In the Android shell the native service owns reception: if the bridge
// reports auto-receive, the service downloads to MediaStore, so ignore the
// offer here (no popup, no double download). With the bridge present but
// auto-receive off, always show the popup. In a plain browser (no bridge)
// the localStorage setting decides, as before.
function nativeAutoReceive() {
  try {
    return window.RustmoteNative?.autoReceive() ?? null;
  } catch {
    return null;
  }
}

function handleOffer(offer) {
  const native = nativeAutoReceive();
  if (native === true) return;
  if (native === false) {
    showOfferPopup(offer);
    return;
  }
  if (getAutoReceive()) receiveOffer(offer, false);
  else showOfferPopup(offer);
}

onFileOffer(handleOffer);

// The Android shell re-dispatches here an offer that arrived while the app
// was not visible (kept by the native service, announced by notification).
window.addEventListener("rustmote:file_offer", e => {
  if (e.detail) handleOffer(e.detail);
});

function discardPendingOffer() {
  try { window.RustmoteNative?.discardPendingOffer?.(); } catch {}
}

function nativeReceivePendingOffer() {
  try {
    return typeof window.RustmoteNative?.receivePendingOffer === "function"
      && !!window.RustmoteNative.receivePendingOffer();
  } catch {
    return false;
  }
}

offerBox.addEventListener("click", e => {
  if (e.target === offerBox && !offerOk.disabled) hideOffer();
});
document.addEventListener("keydown", e => {
  if (e.key === "Escape" && !offerBox.hidden && !offerOk.disabled) hideOffer();
});

offerNo.onclick = () => {
  hideOffer();
  discardPendingOffer();
};
offerOk.onclick = () => {
  if (!currentOffer) return;
  // Android shell: let the native service download the pending session.
  // Do NOT discard it first — the service clears the pending offer itself
  // when the download starts. Discarding is only for the Descartar button.
  if (nativeReceivePendingOffer()) {
    hideOffer();
    return;
  }
  receiveOffer(currentOffer, true, lastFailed || currentOffer.files);
};

// ── Re-emparejado: el token guardado ya no vale (p. ej. se cambió en el
// servidor). Sin esta pantalla la app quedaría muda sin explicación. ──
const pairScreen = document.getElementById("pair-screen");
const pairToken = document.getElementById("pair-token");
const pairSave = document.getElementById("pair-save");

function showPairScreen() {
  if (!pairScreen.hidden) return;
  pairScreen.hidden = false;
  pairToken.focus({ preventScroll: true });
}

window.addEventListener("rustmote-unauthorized", showPairScreen);
if (!token) showPairScreen();

function savePairToken() {
  const value = pairToken.value.trim();
  if (!value) return;
  try { localStorage.setItem("mando_token", value); } catch {}
  location.href = `/?t=${encodeURIComponent(value)}`;
}
pairSave.onclick = savePairToken;
pairToken.addEventListener("keydown", e => {
  if (e.key === "Enter") savePairToken();
});

// ── PWA: service worker (secure contexts only) + install prompt ──
if ("serviceWorker" in navigator && (location.protocol === "https:" || location.hostname === "localhost")) {
  navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" }).catch(() => {});
}

const inAndroidShell = (() => {
  try { return !!window.RustmoteNative; } catch { return false; }
})();
let deferredInstall = inAndroidShell ? null : (window.__rustmoteInstallPrompt || null);
const installBtn = document.getElementById("install-btn");
const installRow = document.getElementById("install-row");
if (deferredInstall) installRow.hidden = false;
window.addEventListener("beforeinstallprompt", e => {
  e.preventDefault();
  if (inAndroidShell) return;
  deferredInstall = e;
  installRow.hidden = false;
});
window.addEventListener("rustmote-install-available", () => {
  if (inAndroidShell) return;
  deferredInstall = window.__rustmoteInstallPrompt || deferredInstall;
  installRow.hidden = false;
});
window.addEventListener("appinstalled", () => {
  deferredInstall = null;
  installRow.hidden = true;
});
installBtn?.addEventListener("click", async () => {
  if (!deferredInstall) return;
  deferredInstall.prompt();
  await deferredInstall.userChoice.catch(() => {});
  deferredInstall = null;
  installRow.hidden = true;
});
