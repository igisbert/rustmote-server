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
  const initialTab = ["accesos", "buscadores", "sincronia"].includes(location.hash.slice(1))
    ? location.hash.slice(1)
    : "accesos";
  activateTab(initialTab);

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
