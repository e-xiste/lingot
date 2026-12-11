// Lingot, `ui="map"` : une carte Leaflet au-dessus de la liste des lieux que
// le serveur a rendue. Chaque `<a data-lat data-lon>` de la liste est un
// marqueur ; la liste reste, et reste seule sans ce module.
const L = window.L;
const conf = document.querySelector("script[data-map-tiles]");
const NS = "http://www.w3.org/2000/svg";
const el = (tag, cls) => {
  const e = document.createElement(tag);
  e.className = cls;
  return e;
};
const svg = (tag, attrs) => {
  const e = document.createElementNS(NS, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  return e;
};
function pin() {
  const s = svg("svg", { class: "ui-map-pin", viewBox: "0 0 28 40", width: 28, height: 40, "aria-hidden": "true" });
  s.append(
    svg("path", { d: "M14 1C6.8 1 1 6.7 1 13.8 1 23.4 14 39 14 39s13-15.6 13-25.2C27 6.7 21.2 1 14 1z" }),
    svg("circle", { cx: 14, cy: 14, r: 5 }),
  );
  return s;
}
// Leaflet abandonne ou retire une tuile en lui donnant une image `data:`, que la
// politique des pages refuse (`img-src` : l'application et l'hôte des
// tuiles). Sans adresse, le navigateur abandonne aussi le chargement.
L?.TileLayer.include({
  _abortLoading() {
    for (const i in this._tiles) {
      const t = this._tiles[i];
      if (t.coords.z === this._tileZoom) continue;
      t.el.onload = t.el.onerror = null;
      if (t.el.complete) continue;
      t.el.removeAttribute("src");
      t.el.remove();
      delete this._tiles[i];
      this.fire("tileabort", { tile: t.el, coords: t.coords });
    }
  },
  _removeTile(key) {
    this._tiles[key]?.el.removeAttribute("src");
    return L.GridLayer.prototype._removeTile.call(this, key);
  },
});
const wrap = (x) => ((((x + 180) % 360) + 360) % 360) - 180;

function init(host, rank) {
  const labels = (host.dataset.mapLabels || "").split("|");
  const search = host.classList.contains("ui-map-search");
  const view = el("div", "ui-map-viewport");
  const status = el("p", "ui-map-status");
  view.setAttribute("role", "region");
  view.setAttribute("aria-label", host.getAttribute("aria-label") || "");
  host.removeAttribute("aria-label");
  status.setAttribute("role", "status");
  host.prepend(view, status);
  const map = L.map(view, { zoomControl: false, attributionControl: false, scrollWheelZoom: false, boxZoom: false });
  L.control.zoom({ zoomInTitle: labels[0], zoomOutTitle: labels[1] }).addTo(map);
  // Leaflet lit l'attribution comme du HTML : elle est échappée ici.
  const credit = conf.dataset.mapAttribution.replace(/[&<>\x22\x27]/g, (c) => "&#" + c.charCodeAt(0) + ";");
  L.control.attribution({ prefix: false }).addAttribution(credit).addTo(map);
  L.tileLayer(conf.dataset.mapTiles, { maxZoom: 19 }).addTo(map);
  // La molette fait défiler la page tant que la carte n'a pas le focus.
  map.on("focus", () => map.scrollWheelZoom.enable());
  map.on("blur", () => map.scrollWheelZoom.disable());

  const group = L.featureGroup().addTo(map);
  const marks = new Map();
  const lit = (m, on) => {
    m.getElement()?.classList.toggle("ui-map-marker-active", on);
    m.anchor.classList.toggle("ui-map-current", on && m.isPopupOpen());
  };
  function add(key, a, lat, lon) {
    const name = a.textContent.trim();
    const m = L.marker([lat, lon], {
      icon: L.divIcon({ html: pin(), className: "ui-map-marker", iconSize: null }),
      title: name,
      riseOnHover: true,
    });
    const box = el("div", "ui-map-popup");
    const link = a.cloneNode(true);
    link.removeAttribute("data-lat");
    link.removeAttribute("data-lon");
    box.append(link);
    // Échap ferme la bulle et rend le focus au marqueur.
    box.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      m.closePopup();
      m.getElement()?.focus();
    });
    m.bindPopup(box);
    m.on("popupopen", (e) => {
      lit(m, true);
      e.popup.getElement().querySelector(".leaflet-popup-close-button")?.setAttribute("aria-label", labels[2] || "");
      m.getElement()?.setAttribute("aria-expanded", "true");
      link.focus({ preventScroll: true });
    });
    m.on("popupclose", () => {
      lit(m, false);
      m.getElement()?.setAttribute("aria-expanded", "false");
    });
    // L'élément existe quand la carte a sa vue.
    m.on("add", () => {
      const e = m.getElement();
      e.setAttribute("aria-label", name);
      e.setAttribute("aria-expanded", String(m.isPopupOpen()));
    });
    group.addLayer(m);
    marks.set(key, m);
    return m;
  }
  // Les marqueurs suivent la liste : ceux qui restent ne sont pas refaits
  // (une bulle ouverte le reste).
  function draw() {
    const seen = new Set();
    for (const a of host.querySelectorAll(":scope > :not(.ui-map-viewport) a[data-lat][data-lon]")) {
      const lat = parseFloat(a.dataset.lat);
      const lon = parseFloat(a.dataset.lon);
      if (!(Math.abs(lat) <= 90 && Math.abs(lon) <= 180)) {
        // Rapport n° 60, m4 : une valeur de la base hors bornes ; le lien
        // reste dans la liste, sans marqueur.
        console.warn("lingot map: no marker, data-lat/data-lon out of range", a);
        continue;
      }
      const key = a.getAttribute("href") + " " + lat + " " + lon;
      if (seen.has(key)) continue;
      seen.add(key);
      const m = marks.get(key) || add(key, a, lat, lon);
      m.anchor = a;
      a.classList.toggle("ui-map-current", m.isPopupOpen());
      for (const [on, off] of [["mouseenter", "mouseleave"], ["focus", "blur"]]) {
        a.addEventListener(on, () => lit(m, true));
        a.addEventListener(off, () => lit(m, m.isPopupOpen()));
      }
    }
    for (const [key, m] of marks) {
      if (seen.has(key)) continue;
      group.removeLayer(m);
      marks.delete(key);
    }
    status.textContent = (labels[3] || "").replace("#", seen.size);
  }
  let shown;
  function adopt(next) {
    if (shown && shown.isEqualNode(next)) return;
    shown = next.cloneNode(true);
    for (const c of [...host.children]) if (c !== view && c !== status) c.remove();
    host.append(...next.cloneNode(true).childNodes);
    draw();
  }
  draw();

  const q = new URLSearchParams(location.search);
  const b = ["south", "west", "north", "east"].map((k) => parseFloat(q.get(k)));
  const at = (host.dataset.mapView || "").split(",").map(Number);
  if (search && b.every(isFinite)) {
    map.fitBounds([[b[0], b[1]], [b[2], b[1] > b[3] ? b[3] + 360 : b[3]]]);
  } else if (at.length === 3 && at.every(isFinite)) map.setView([at[0], at[1]], at[2]);
  else if (marks.size) map.fitBounds(group.getBounds(), { maxZoom: 15, padding: [32, 32] });
  else map.setView([20, 0], 1);

  // `lingot-live` sur la carte : la liste relue remplace l'ancienne.
  host.addEventListener("lingot:live", (e) => {
    e.preventDefault();
    adopt(e.detail);
  });
  if (!search) return;
  // `search` : la page est relue pour le rectangle montré (`south`, `west`,
  // `north`, `east`), 300 ms après le dernier déplacement.
  let timer, pending;
  map.on("moveend", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      const box = map.getBounds();
      const wide = box.getEast() - box.getWest() >= 360;
      const p = new URLSearchParams(location.search);
      p.set("south", Math.max(-90, box.getSouth()).toFixed(6));
      p.set("west", (wide ? -180 : wrap(box.getWest())).toFixed(6));
      p.set("north", Math.min(90, box.getNorth()).toFixed(6));
      p.set("east", (wide ? 180 : wrap(box.getEast())).toFixed(6));
      const url = location.pathname + "?" + p;
      pending?.abort();
      pending = new AbortController();
      fetch(url, { headers: { "X-Lingot-Live": "1" }, signal: pending.signal })
        .then((r) => (r.ok ? r.text() : Promise.reject()))
        .then((text) => {
          const next = new DOMParser().parseFromString(text, "text/html").querySelectorAll(".ui-map")[rank];
          if (!next) return;
          adopt(next);
          history.replaceState(history.state, "", url);
        })
        .catch(() => {});
    }, 300);
  });
}

if (L && conf) document.querySelectorAll(".ui-map").forEach(init);
