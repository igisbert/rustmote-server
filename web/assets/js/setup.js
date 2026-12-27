  // Inline delete confirmation: first submit-press arms ✓/✗ in place.
  document.querySelectorAll(".delete-form").forEach(form => {
    form.addEventListener("submit", e => {
      if (!form.classList.contains("confirming")) {
        e.preventDefault();
        form.classList.add("confirming");
        form.querySelector(".confirm-yes")?.focus({ preventScroll: true });
      }
    });
    form.querySelector(".confirm-no")?.addEventListener("click", () => {
      form.classList.remove("confirming");
      form.querySelector(".delete")?.focus({ preventScroll: true });
    });
  });

  // System exe picker: the dialog is opened by the server on this PC
  // (a browser cannot reveal a chosen file's real path).
  const pickBtn = document.getElementById("pick-exe");
  pickBtn.onclick = async () => {
    const original = pickBtn.textContent;
    pickBtn.disabled = true;
    pickBtn.textContent = "Buscando…";
    try {
      const r = await fetch("/setup/pick-exe", { method: "POST" });
      const data = await r.json();
      if (data.path) {
        const input = document.getElementById("item-value");
        input.value = data.path;
        document.querySelector('input[name="kind"][value="cmd"]').checked = true;
      }
    } catch {}
    pickBtn.disabled = false;
    pickBtn.textContent = original;
  };

  // Sincronización: switch standalone, aplica al instante sin guardar.
  const volSync = document.getElementById("volume-sync");
  volSync?.addEventListener("click", async () => {
    const on = volSync.getAttribute("aria-checked") !== "true";
    volSync.disabled = true;
    try {
      const r = await fetch("/setup/volume-sync", {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ volume_sync: String(on) }),
      });
      if (!r.ok) throw new Error(r.status);
      volSync.setAttribute("aria-checked", String(on));
    } catch {}
    volSync.disabled = false;
  });

  // ── Enviar archivos al móvil (sesión loopback: crear, subir, ofertar) ──
  const sendFilesInput = document.getElementById("send-files");
  const sendFilesBtn = document.getElementById("send-files-btn");
  const sendFilesList = document.getElementById("send-files-list");
  const sendFilesStatus = document.getElementById("send-files-status");
  const sendFilesResend = document.getElementById("send-files-resend");
  let currentSession = null;
  let pendingFiles = [];
  let sending = false;

  const fmtSize = n => n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

  const REMOVE_SVG = '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>';

  function updateSendButton() {
    const n = pendingFiles.length;
    sendFilesBtn.disabled = sending || !n;
    sendFilesBtn.textContent = n
      ? `Enviar ${n} archivo${n === 1 ? "" : "s"} al móvil`
      : "Enviar al móvil";
  }

  function syncInputFiles() {
    const dt = new DataTransfer();
    pendingFiles.forEach(f => dt.items.add(f));
    sendFilesInput.files = dt.files;
  }

  function renderSendList() {
    sendFilesList.replaceChildren(...pendingFiles.map((file, i) => {
      const li = document.createElement("li");
      const name = document.createElement("span");
      name.className = "send-name";
      name.textContent = file.name;
      const size = document.createElement("span");
      size.className = "send-size";
      size.textContent = fmtSize(file.size);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "send-remove";
      remove.disabled = sending;
      remove.title = "Quitar de la lista";
      remove.setAttribute("aria-label", `Quitar ${file.name} de la lista`);
      remove.innerHTML = REMOVE_SVG;
      remove.onclick = () => {
        pendingFiles.splice(i, 1);
        syncInputFiles();
        renderSendList();
      };
      li.append(name, size, remove);
      return li;
    }));
    updateSendButton();
  }

  sendFilesInput?.addEventListener("change", () => {
    pendingFiles = [...sendFilesInput.files];
    renderSendList();
  });

  const dropzone = document.getElementById("send-dropzone");
  function addSendFiles(fileList) {
    const seen = new Set(pendingFiles.map(f => `${f.name}|${f.size}|${f.lastModified}`));
    for (const f of fileList) {
      const key = `${f.name}|${f.size}|${f.lastModified}`;
      if (!seen.has(key)) {
        seen.add(key);
        pendingFiles.push(f);
      }
    }
    syncInputFiles();
    renderSendList();
  }
  dropzone?.addEventListener("click", e => {
    if (!e.target.closest("button")) sendFilesInput.click();
  });
  dropzone?.addEventListener("keydown", e => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      sendFilesInput.click();
    }
  });
  ["dragenter", "dragover"].forEach(name =>
    dropzone?.addEventListener(name, e => {
      e.preventDefault();
      dropzone.classList.add("drag");
    }));
  dropzone?.addEventListener("dragleave", e => {
    if (!dropzone.contains(e.relatedTarget)) dropzone.classList.remove("drag");
  });
  dropzone?.addEventListener("drop", e => {
    e.preventDefault();
    dropzone.classList.remove("drag");
    if (e.dataTransfer.files.length) addSendFiles(e.dataTransfer.files);
  });

  function setSendStatus(text) {
    sendFilesStatus.textContent = text;
    sendFilesStatus.hidden = !text;
  }

  async function commitSession(id) {
    const r = await fetch(`/api/files/send/sessions/${encodeURIComponent(id)}/commit`, { method: "POST" });
    if (!r.ok) throw new Error(r.status);
    return r.json();
  }

  function reportCommit(result) {
    if (result.delivered > 0) {
      sendFilesResend.hidden = true;
      setSendStatus(`Enviado: ${result.count} archivo(s) al móvil.`);
    } else {
      sendFilesResend.hidden = false;
      setSendStatus("No se detecta ningún teléfono conectado. Abre la app en el móvil y vuelve a intentarlo.");
    }
  }

  sendFilesBtn?.addEventListener("click", async () => {
    const files = [...pendingFiles];
    sendFilesResend.hidden = true;
    if (!files.length) {
      setSendStatus("Elige primero uno o varios archivos.");
      return;
    }
    sending = true;
    renderSendList();
    try {
      const created = await fetch("/api/files/send/sessions", { method: "POST" });
      if (!created.ok) throw new Error(created.status);
      const { id } = await created.json();
      currentSession = id;
      let i = 0;
      for (const file of files) {
        i++;
        setSendStatus(`Subiendo ${i}/${files.length}: ${file.name}`);
        const up = await fetch(`/api/files/send/sessions/${encodeURIComponent(id)}/files`, {
          method: "POST",
          headers: { "X-Filename": encodeURIComponent(file.name) },
          body: file,
        });
        if (!up.ok) throw new Error(up.status);
      }
      reportCommit(await commitSession(id));
    } catch {
      setSendStatus("No se pudo enviar. ¿Sigue el servidor en marcha?");
    }
    sending = false;
    renderSendList();
  });

  sendFilesResend?.addEventListener("click", async () => {
    if (!currentSession) return;
    sendFilesResend.disabled = true;
    try {
      reportCommit(await commitSession(currentSession));
    } catch {
      setSendStatus("No se pudo reintentar. La sesión caduca a los 10 minutos.");
    }
    sendFilesResend.disabled = false;
  });

  // ── Pestañas del panel derecho (el hash inicial manda: los redirects
  // de accesos/buscadores ya apuntan a su sección) ──
  const tabBtns = document.querySelectorAll("[data-tab]");
  function activateTab(name) {
    tabBtns.forEach(b => {
      const on = b.dataset.tab === name;
      b.classList.toggle("active", on);
      b.setAttribute("aria-selected", String(on));
      document.getElementById(b.dataset.tab)?.toggleAttribute("hidden", !on);
    });
  }
  tabBtns.forEach(b => b.addEventListener("click", () => {
    activateTab(b.dataset.tab);
    history.replaceState(null, "", "#" + b.dataset.tab);
  }));
  const hash = location.hash.slice(1);
  const params = new URLSearchParams(location.search);
  const initialTab = params.has("editsearch") || hash === "buscador-form"
    ? "buscadores"
    : params.has("edit") || hash === "acceso-form"
      ? "accesos"
      : ["accesos", "buscadores", "sincronia", "archivos", "https"].includes(hash) ? hash : "accesos";
  activateTab(initialTab);
  if (hash === "buscador-form" || hash === "acceso-form") {
    requestAnimationFrame(() => document.getElementById(hash)?.scrollIntoView({ block: "start" }));
  }

  // Mostrar/ocultar el token que se está escribiendo.
  const showToken = document.getElementById("show-token");
  showToken?.addEventListener("click", () => {
    const input = document.getElementById("token");
    const show = input.type === "password";
    input.type = show ? "text" : "password";
    showToken.textContent = show ? "Ocultar" : "Mostrar";
    showToken.setAttribute("aria-pressed", String(show));
  });

  // Token aleatorio: rellena el campo sin teclear nada.
  document.getElementById("gen-token")?.addEventListener("click", () => {
    const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789_-";
    const bytes = new Uint8Array(24);
    crypto.getRandomValues(bytes);
    const input = document.getElementById("token");
    input.value = [...bytes].map(b => alphabet[b % alphabet.length]).join("");
    input.type = "text";
    if (showToken) {
      showToken.textContent = "Ocultar";
      showToken.setAttribute("aria-pressed", "true");
    }
    input.focus();
    input.select();
  });

  // Autoarranque: switch standalone, aplica al instante vía el registro.
  const autostart = document.getElementById("autostart");
  autostart?.addEventListener("click", async () => {
    const on = autostart.getAttribute("aria-checked") !== "true";
    autostart.disabled = true;
    try {
      const r = await fetch("/setup/autostart", {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ autostart: String(on) }),
      });
      if (!r.ok) throw new Error(r.status);
      autostart.setAttribute("aria-checked", String(on));
    } catch {}
    autostart.disabled = false;
  });

  // Copiar el enlace de descarga del certificado CA (para pegarlo en el móvil).
  const copyCaBtn = document.getElementById("copy-ca-url");
  copyCaBtn?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(copyCaBtn.dataset.url);
      const original = copyCaBtn.textContent;
      copyCaBtn.textContent = "¡Copiado!";
      setTimeout(() => { copyCaBtn.textContent = original; }, 1500);
    } catch {}
  });

  // Copiar la URL del QR al portapapeles (setup se sirve en loopback: contexto seguro).
  const copyBtn = document.getElementById("copy-url");
  copyBtn?.addEventListener("click", async () => {
    const link = document.querySelector(".qr a");
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link.href);
      copyBtn.textContent = "¡Copiado!";
      setTimeout(() => { copyBtn.textContent = "Copiar enlace"; }, 1500);
    } catch {}
  });

  // ── Buscador de programas instalados ──
  const progModal = document.getElementById("prog-modal");
  const progSearch = document.getElementById("prog-search");
  const progList = document.getElementById("prog-list");
  let progCatalog = null, progError = false;

  const normalize = s => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^a-z0-9]/g, "");
  const progHint = texto => {
    const p = document.createElement("p");
    p.className = "note";
    p.textContent = texto;
    return p;
  };

  function renderProgs() {
    progList.replaceChildren();
    if (progError) {
      progList.append(progHint("No se pudieron cargar los programas instalados."));
      return;
    }
    if (!progCatalog) {
      progList.append(progHint("Buscando programas instalados…"));
      return;
    }
    const q = normalize(progSearch.value);
    const rows = progCatalog.filter(p => !q || normalize(`${p.name} ${p.path}`).includes(q));
    if (!rows.length) {
      progList.append(progHint("Sin resultados para tu búsqueda."));
      return;
    }
    rows.forEach(p => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "prog-row";
      const name = document.createElement("span");
      name.textContent = p.name;
      const path = document.createElement("span");
      path.className = "prog-path";
      path.textContent = p.path;
      b.append(name, path);
      b.onclick = () => {
        document.getElementById("item-value").value = p.path;
        document.querySelector('input[name="kind"][value="cmd"]').checked = true;
        closeProgModal();
      };
      progList.append(b);
    });
  }

  function closeProgModal() {
    progModal.hidden = true;
  }

  document.getElementById("find-prog")?.addEventListener("click", async () => {
    progModal.hidden = false;
    progSearch.focus();
    if (!progCatalog && !progError) {
      renderProgs();
      try {
        const r = await fetch("/setup/apps");
        if (!r.ok) throw new Error(r.status);
        progCatalog = await r.json();
      } catch {
        progError = true;
      }
      renderProgs();
    } else {
      renderProgs();
    }
  });
  progSearch?.addEventListener("input", renderProgs);
  document.getElementById("prog-close")?.addEventListener("click", closeProgModal);
  progModal?.addEventListener("click", e => {
    if (e.target === progModal) closeProgModal();
  });
  document.addEventListener("keydown", e => {
    if (e.key === "Escape" && progModal && !progModal.hidden) closeProgModal();
  });
  document.getElementById("prog-pick-file")?.addEventListener("click", () => {
    closeProgModal();
    pickBtn.click();
  });
