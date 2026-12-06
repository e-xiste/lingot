(function () {
  "use strict";
  function zones(doc) { return doc.querySelectorAll("[lingot-live]"); }
  if (!zones(document).length || !window.EventSource || !window.fetch) return;
  var busy = false, again = false;
  function typing(el) {
    var a = document.activeElement;
    return a && el.contains(a) && /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName);
  }
  function refresh() {
    if (busy) { again = true; return; }
    busy = true;
    fetch(location.href, { credentials: "same-origin", headers: { "X-Lingot-Live": "1" } })
      .then(function (r) { if (!r.ok) throw 0; return r.text(); })
      .then(function (text) {
        var next = zones(new DOMParser().parseFromString(text, "text/html"));
        var now = zones(document);
        if (next.length !== now.length) return;
        for (var i = 0; i < now.length; i++) {
          if (now[i].innerHTML === next[i].innerHTML) continue;
          if (typing(now[i])) { again = true; continue; }
          now[i].innerHTML = next[i].innerHTML;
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
  var opened = false;
  var source = new EventSource("/_lingot/live");
  source.onmessage = refresh;
  source.onopen = function () { if (opened) refresh(); opened = true; };
})();
