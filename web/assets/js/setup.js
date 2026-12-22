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

  // El checkbox de sincronización guarda al cambiar: desmarcar sin enviar
  // el formulario se perdía al refrescar y parecía que no hacía nada.
  const volSync = document.getElementById("volume-sync");
  volSync?.addEventListener("change", () => volSync.form.requestSubmit());
