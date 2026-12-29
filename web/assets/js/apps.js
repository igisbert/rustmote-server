import { token, send, onSync, apiFetch } from "./connection.js";

// ── Iconos ──
// Server-supplied SVGs are rendered as <img> data URIs, never innerHTML:
// an SVG file with <script>/on* attributes must not execute in the app.
function svgIconImg(svg) {
  const img = document.createElement("img");
  img.className = "svg-icon";
  img.alt = "";
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  return img;
}

function hintEl(texto) {
  const p = document.createElement("p");
  p.className = "hint";
  p.textContent = texto;
  return p;
}

function loadItems() {
  const grid = document.getElementById("grid");
  apiFetch(`/api/items?t=${encodeURIComponent(token || "")}`)
    .then(r => { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(items => {
      grid.innerHTML = "";
      if (items.length === 0) {
        grid.append(hintEl("Sin atajos todavía. Añádelos desde el servidor en el PC."));
        return;
      }
      items.forEach((it, i) => {
        const b = document.createElement("button");
        const iconSpan = document.createElement("span");
        iconSpan.className = "launcher-icon";
        if (it.exeIcon) {
          const img = document.createElement("img");
          img.className = "exe-icon";
          img.src = `/api/item-icon?i=${i}&t=${encodeURIComponent(token || "")}`;
          img.alt = "";
          iconSpan.append(img);
        } else if (it.iconSvg) {
          iconSpan.append(svgIconImg(it.iconSvg));
        }
        const label = document.createElement("span");
        label.textContent = it.name;
        b.append(iconSpan, label);
        b.onclick = () => send({ t: "launch", i });
        grid.append(b);
      });
    })
    .catch(e => {
      // 401 = the token we have is no longer accepted: ask index.js to
      // show the re-pairing screen instead of a dead "no connection".
      if (e?.message === "401") window.dispatchEvent(new CustomEvent("rustmote-unauthorized"));
      grid.replaceChildren(hintEl("Sin conexión con el PC"));
    });
}
loadItems();

// ── Buscador rápido ──
const searchInput = document.getElementById("search-q");
const searchBtns = document.getElementById("search-btns");
const searchStatus = document.getElementById("search-status");
const searchResultsWrap = document.getElementById("search-results-wrap");
const searchResults = document.getElementById("search-results");
const searchClose = document.getElementById("search-close");
let searchTargets = [];

function clearSearchResults() {
  searchResults.innerHTML = "";
  searchResultsWrap.hidden = true;
}

searchClose.onclick = () => {
  clearSearchResults();
  setSearchStatus("");
};

function setSearchStatus(msg) {
  if (!msg) {
    searchStatus.hidden = true;
    searchStatus.textContent = "";
  } else {
    searchStatus.hidden = false;
    searchStatus.textContent = msg;
  }
}

async function runSearch(i) {
  const q = searchInput.value.trim();
  if (!q) {
    searchInput.focus();
    setSearchStatus("Escribe algo primero para buscar.");
    return;
  }
  const target = searchTargets[i];
  if (!target) return;

  if (!target.resultsInMobile) {
    clearSearchResults();
    if (!send({ t: "search_open", i, q })) {
      setSearchStatus("Sin conexión con el PC.");
      return;
    }
    setSearchStatus(`Abriendo búsqueda en ${target.name}…`);
    return;
  }

  clearSearchResults();
  setSearchStatus(`Buscando en ${target.name}…`);
  try {
    const r = await apiFetch(`/api/search?i=${i}&q=${encodeURIComponent(q)}&t=${encodeURIComponent(token || "")}`);
    if (!r.ok) throw new Error("Error al buscar");
    const data = await r.json();
    if (data.mode === "results" && Array.isArray(data.results) && data.results.length > 0) {
      setSearchStatus("");
      searchResultsWrap.hidden = false;
      data.results.forEach(item => {
        const card = document.createElement("button");
        card.type = "button";
        card.className = "sr-card";
        if (item.thumbnail) {
          const img = document.createElement("img");
          img.src = item.thumbnail;
          img.alt = "";
          img.loading = "lazy";
          card.append(img);
        }
        const meta = document.createElement("div");
        meta.className = "sr-meta";
        const title = document.createElement("div");
        title.className = "sr-title";
        title.textContent = item.title;
        const sub = document.createElement("div");
        sub.className = "sr-sub";
        sub.textContent = [item.channel, item.duration].filter(Boolean).join(" · ");
        meta.append(title, sub);
        card.append(meta);
        card.onclick = () => {
          if (!send({ t: "open_url", url: item.url })) {
            setSearchStatus("Sin conexión con el PC.");
            return;
          }
          setSearchStatus(`Abriendo en el PC: ${item.title}`);
        };
        searchResults.append(card);
      });
    } else if (data.fallbackUrl) {
      if (!send({ t: "open_url", url: data.fallbackUrl })) {
        setSearchStatus("Sin conexión con el PC.");
        return;
      }
      setSearchStatus("No se pudieron cargar resultados aquí; abriendo en el PC…");
    } else {
      setSearchStatus("No se encontraron vídeos.");
    }
  } catch {
    setSearchStatus("No se pudo buscar ahora mismo.");
  }
}

function loadSearches() {
  apiFetch(`/api/searches?t=${encodeURIComponent(token || "")}`)
    .then(r => { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(list => {
      searchTargets = list;
      searchBtns.innerHTML = "";
      if (list.length === 0) {
        searchBtns.append(hintEl("Sin buscadores todavía. Añádelos desde el servidor en el PC."));
        return;
      }
      const makeBtn = (s, i) => {
        const b = document.createElement("button");
        b.type = "button";
        const iconSpan = document.createElement("span");
        iconSpan.className = "launcher-icon";
        if (s.iconSvg) iconSpan.append(svgIconImg(s.iconSvg));
        const label = document.createElement("span");
        label.textContent = s.name;
        b.append(iconSpan, label);
        b.onclick = () => runSearch(i);
        return b;
      };
      const entries = list.map((s, i) => ({ s, i }));
      const groups = [
        ["Directo", entries.filter(e => e.s.direct)],
        ["Resultados", entries.filter(e => !e.s.direct)],
      ];
      groups.forEach(([label, items]) => {
        if (!items.length) return;
        const head = document.createElement("span");
        head.className = "search-group-label";
        head.textContent = label;
        searchBtns.append(head);
        items.forEach(({ s, i }) => searchBtns.append(makeBtn(s, i)));
      });
    })
    .catch(() => {
      searchBtns.replaceChildren(hintEl("Sin conexión con el PC"));
    });
}
loadSearches();

onSync(() => { loadItems(); loadSearches(); });
