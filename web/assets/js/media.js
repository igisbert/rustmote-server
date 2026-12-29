import { token, onSync, onBluetooth, onVolume, apiFetch } from "./connection.js";

// ── Media: volumen real y salida de audio (servidor: /api/audio*) ──
const devicesEl = document.getElementById("audio-devices");
const slider = document.getElementById("vol-slider");
const muteBtn = document.getElementById("mute-btn");
const auth = () => `t=${encodeURIComponent(token || "")}`;
const CHECK_SVG = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>';

// Dispositivos ocultados a mano desde los ajustes (ids de endpoint).
const HIDDEN_AUDIO_KEY = "mando_hidden_audio";
export function hiddenAudioIds() {
  try { return new Set(JSON.parse(localStorage.getItem(HIDDEN_AUDIO_KEY) || "[]")); }
  catch { return new Set(); }
}
export function setHiddenAudioIds(set) {
  localStorage.setItem(HIDDEN_AUDIO_KEY, JSON.stringify([...set]));
}

export async function loadAudio() {
  try {
    const r = await apiFetch(`/api/audio?${auth()}`);
    if (!r.ok) throw new Error(r.status);
    const state = await r.json();
    slider.value = String(Math.round(state.volume * 100));
    muteBtn.setAttribute("aria-pressed", String(state.muted));
    const hidden = hiddenAudioIds();
    const visible = state.devices.filter(d => !hidden.has(d.id) || d.id === state.default_id);
    devicesEl.replaceChildren(...visible.map(d => {
      const b = document.createElement("button");
      b.type = "button";
      const current = d.id === state.default_id;
      b.className = "audio-device" + (current ? " current" : "");
      b.setAttribute("aria-current", String(current));
      const label = document.createElement("span");
      label.textContent = d.name;
      b.append(label);
      if (current) {
        const tick = document.createElement("span");
        tick.className = "tick";
        tick.innerHTML = CHECK_SVG;
        b.append(tick);
      }
      b.onclick = async () => {
        await apiFetch(`/api/audio/default?${auth()}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: d.id }),
        });
        loadAudio();
      };
      return b;
    }));
  } catch {
    const p = document.createElement("p");
    p.className = "hint";
    p.textContent = "No se pudo cargar el audio.";
    devicesEl.replaceChildren(p);
  }
}

slider.addEventListener("change", async () => {
  await apiFetch(`/api/audio/volume?${auth()}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ level: slider.value / 100 }),
  });
});

// Los botones subir/bajar/mute mandan teclas multimedia: refrescar el
// estado para que el slider y el mute reflejen el cambio al momento.
document.querySelectorAll(".vol-row button").forEach(b =>
  b.addEventListener("click", () => setTimeout(loadAudio, 250)));

loadAudio();

// ── Bluetooth del PC: interruptor junto a la salida de audio ──
const btSwitch = document.getElementById("set-bluetooth");

export async function loadBluetooth() {
  try {
    const r = await apiFetch(`/api/bluetooth?${auth()}`);
    if (!r.ok) throw new Error(r.status);
    const s = await r.json();
    btSwitch.disabled = !s.supported;
    btSwitch.setAttribute("aria-checked", String(s.on));
  } catch {
    btSwitch.disabled = true;
  }
}
btSwitch.onclick = async () => {
  const on = btSwitch.getAttribute("aria-checked") !== "true";
  btSwitch.disabled = true;
  try {
    const r = await apiFetch(`/api/bluetooth?${auth()}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ on }),
    });
    if (!r.ok) throw new Error(r.status);
    btSwitch.setAttribute("aria-checked", String(on));
    loadAudio(); // la lista de dispositivos puede cambiar al encender/apagar
  } catch {} finally {
    btSwitch.disabled = false;
    loadBluetooth();
  }
};

onBluetooth(on => {
  btSwitch.disabled = false;
  btSwitch.setAttribute("aria-checked", String(on));
  setTimeout(loadAudio, 400);
});
onVolume(() => loadAudio());
onSync(() => { loadAudio(); loadBluetooth(); });
