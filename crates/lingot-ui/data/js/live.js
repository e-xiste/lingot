// lingot-live 4 : le flux est ouvert pour la page courante (`?page=` : son
// chemin et sa chaîne de requête, le serveur juge qui peut l'ouvrir comme il
// juge la page) ; un flux refusé fait relire la page une fois.
(function () {
  "use strict";
  function zones(doc) { return doc.querySelectorAll("[lingot-live]"); }
  if (!zones(document).length || !window.EventSource || !window.fetch) return;
  var busy = false, again = false, waiting = false;
  function typing(el) {
    var a = document.activeElement;
    return a && el.contains(a) && /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName);
  }
  function refresh() {
    if (document.hidden || busy) { again = true; return; }
    busy = true;
    fetch(location.href, { credentials: "same-origin", headers: { "X-Lingot-Live": "1" } })
      .then(function (r) {
        // La page n'est plus la même (connexion demandée, accès refusé) :
        // on la recharge plutôt que de garder d'anciennes données à l'écran.
        if (r.redirected || !r.ok) { location.reload(); throw 0; }
        return r.text();
      })
      .then(function (text) {
        var next = zones(new DOMParser().parseFromString(text, "text/html"));
        var now = zones(document);
        if (next.length !== now.length) { location.reload(); return; }
        for (var i = 0; i < now.length; i++) {
          if (now[i].innerHTML === next[i].innerHTML) continue;
          // Une zone en cours de saisie attend que le visiteur en sorte.
          if (typing(now[i])) { waiting = true; continue; }
          // Un module monté sur la zone (module client, carte) la met à
          // jour lui-même : il reçoit la zone relue.
          if (!now[i].dispatchEvent(new CustomEvent("lingot:live", { detail: next[i], cancelable: true }))) continue;
          // Ce que le visiteur a déplié reste déplié, et le focus posé sur
          // un `<summary>` y reste (la table des données d'un graphique).
          var z = now[i], a = document.activeElement;
          var at = z.contains(a) && a.tagName === "SUMMARY" ? [].indexOf.call(z.querySelectorAll("summary"), a) : -1;
          var open = [].map.call(z.querySelectorAll("details"), function (d) { return d.open; });
          z.innerHTML = next[i].innerHTML;
          var d = z.querySelectorAll("details");
          if (d.length === open.length) open.forEach(function (o, k) { if (o) d[k].open = true; });
          if (at >= 0 && (a = z.querySelectorAll("summary")[at])) a.focus();
        }
      })
      .catch(function () {})
      .then(function () {
        setTimeout(function () {
          busy = false;
          if (again) { again = false; refresh(); }
        }, 1000);
      });
  }
  document.addEventListener("focusout", function () {
    if (waiting) { waiting = false; setTimeout(refresh, 0); }
  });
  document.addEventListener("visibilitychange", function () {
    if (!document.hidden && again) { again = false; refresh(); }
  });
  var opened = false, refused = false;
  function listen() {
    // Le flux est ouvert pour cette page : le serveur ne la prévient que
    // des écritures dans les tables qu'elle lit.
    var source = new EventSource("/_lingot/live?page=" + encodeURIComponent(location.pathname + location.search));
    source.onmessage = refresh;
    source.onopen = function () { refused = false; if (opened) refresh(); opened = true; };
    source.onerror = function () {
      // Refus du serveur (session absente ou fermée : 401 ; page refusée à
      // ce compte : 403 ; trop de flux : 503) : le navigateur ne réessaie
      // pas seul. Au premier refus, la page
      // est relue une fois : si elle renvoie à la connexion, elle est
      // rechargée. Puis un essai toutes les dix secondes, sans relecture.
      if (source.readyState !== 2) return;
      if (!refused) { refused = true; refresh(); }
      opened = true;
      setTimeout(listen, 10000);
    };
  }
  listen();
})();
