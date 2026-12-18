// Atlas : composants (motifs WAI-ARIA APG). Chargé dans <head> : marque la page « js » avant le rendu.
document.documentElement.classList.add('js');

(function () {
  'use strict';
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };
  var FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

  // Dialogue modal : focus dedans, Tab piégé, Échap ferme et rend le focus à l'ouvreur.
  function modal(dlg, opener, onClose) {
    if (dlg.open) return;
    dlg.showModal();
    var items = $$(FOCUSABLE, dlg).filter(function (e) { return e.offsetParent !== null || e === document.activeElement; });
    if (items[0]) items[0].focus();
    function keys(e) {
      if (e.key === 'Tab') {
        var f = $$(FOCUSABLE, dlg).filter(function (x) { return x.getClientRects().length; });
        if (!f.length) return;
        var first = f[0], last = f[f.length - 1];
        if (e.shiftKey && (document.activeElement === first || !dlg.contains(document.activeElement))) { e.preventDefault(); last.focus(); }
        else if (!e.shiftKey && (document.activeElement === last || !dlg.contains(document.activeElement))) { e.preventDefault(); first.focus(); }
      } else if (e.key === 'Escape') {
        e.preventDefault();
        close();
      }
    }
    function close() {
      dlg.removeEventListener('keydown', keys);
      dlg.removeEventListener('cancel', cancel);
      dlg.removeEventListener('click', backdrop);
      if (dlg.open) dlg.close();
      if (onClose) onClose();
      if (opener) opener.focus();
    }
    function cancel(e) { e.preventDefault(); close(); }
    function backdrop(e) { if (e.target === dlg) close(); }
    dlg.addEventListener('keydown', keys);
    dlg.addEventListener('cancel', cancel);
    dlg.addEventListener('click', backdrop);
    dlg._close = close;
  }

  function init() {
    // Tiroir de navigation.
    var toggle = $('[data-testid=nav-toggle]'), drawer = $('#nav-drawer');
    if (toggle && drawer) {
      toggle.addEventListener('click', function () {
        toggle.setAttribute('aria-expanded', 'true');
        modal(drawer, toggle, function () { toggle.setAttribute('aria-expanded', 'false'); });
      });
      $('.drawer-close', drawer).addEventListener('click', function () { drawer._close && drawer._close(); });
      window.addEventListener('resize', function () { if (drawer.open && window.innerWidth >= 768) drawer._close(); });
    }

    // Thème : appliqué tout de suite et retenu par cookie.
    var theme = $('[data-testid=theme-select]');
    if (theme) theme.addEventListener('change', function () {
      document.documentElement.setAttribute('data-theme', theme.value);
      document.cookie = 'theme=' + theme.value + '; path=/; max-age=34560000; samesite=lax';
    });

    // Onglets (activation automatique).
    var tabs = $$('[role=tab]');
    if (tabs.length) {
      var select = function (tab, focus) {
        tabs.forEach(function (t) {
          var on = t === tab;
          t.setAttribute('aria-selected', on ? 'true' : 'false');
          t.tabIndex = on ? 0 : -1;
          document.getElementById(t.getAttribute('aria-controls')).hidden = !on;
        });
        if (focus) tab.focus();
        if (history.replaceState) history.replaceState(null, '', tab.getAttribute('href'));
      };
      tabs.forEach(function (t, i) {
        t.tabIndex = t.getAttribute('aria-selected') === 'true' ? 0 : -1;
        t.addEventListener('click', function (e) { e.preventDefault(); select(t, true); });
        t.addEventListener('keydown', function (e) {
          var j = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
          if (j === undefined) return;
          e.preventDefault();
          select(tabs[(j + tabs.length) % tabs.length], true);
        });
      });
    }

    // Menu d'export (Menu Button).
    var mb = $('#export-button'), menu = $('#export-menu');
    if (mb && menu) {
      var items = $$('[role=menuitem]', menu);
      items.forEach(function (a) { a.tabIndex = -1; });
      var open = function (idx) {
        menu.classList.add('open');
        mb.setAttribute('aria-expanded', 'true');
        items[(idx + items.length) % items.length].focus();
      };
      var shut = function (focus) {
        menu.classList.remove('open');
        mb.setAttribute('aria-expanded', 'false');
        if (focus) mb.focus();
      };
      mb.addEventListener('click', function () { menu.classList.contains('open') ? shut(false) : open(0); });
      mb.addEventListener('keydown', function (e) {
        if (e.key === 'Enter' || e.key === ' ' || e.key === 'ArrowDown') { e.preventDefault(); open(0); }
        else if (e.key === 'ArrowUp') { e.preventDefault(); open(-1); }
      });
      menu.addEventListener('keydown', function (e) {
        var i = items.indexOf(document.activeElement);
        if (e.key === 'ArrowDown') { e.preventDefault(); items[(i + 1) % items.length].focus(); }
        else if (e.key === 'ArrowUp') { e.preventDefault(); items[(i - 1 + items.length) % items.length].focus(); }
        else if (e.key === 'Home') { e.preventDefault(); items[0].focus(); }
        else if (e.key === 'End') { e.preventDefault(); items[items.length - 1].focus(); }
        else if (e.key === 'Escape') { e.preventDefault(); shut(true); }
        else if (e.key === 'Tab') { shut(false); }
        else if (e.key === ' ') { e.preventDefault(); document.activeElement.click(); }
      });
      items.forEach(function (a) { a.addEventListener('click', function () { setTimeout(function () { shut(true); }, 0); }); });
      document.addEventListener('click', function (e) { if (!menu.contains(e.target) && e.target !== mb) shut(false); });
    }

    // Retrait : dialogue de confirmation.
    var wd = $('#withdraw-dialog');
    if (wd) {
      $$('[data-withdraw]').forEach(function (a) {
        a.setAttribute('role', 'button');
        a.setAttribute('aria-haspopup', 'dialog');
        a.addEventListener('click', function (e) {
          e.preventDefault();
          $('form', wd).setAttribute('action', a.getAttribute('data-withdraw'));
          modal(wd, a);
        });
        a.addEventListener('keydown', function (e) { if (e.key === ' ') { e.preventDefault(); a.click(); } });
      });
      $('[data-testid=withdraw-cancel]', wd).addEventListener('click', function () { wd._close && wd._close(); });
    }

    // Notification.
    var toast = $('[data-testid=toast]');
    if (toast) $('[data-testid=toast-close]', toast).addEventListener('click', function (e) {
      e.preventDefault();
      toast.remove();
      var h = $('h1'); if (h) { h.tabIndex = -1; h.focus(); }
    });

    // Infobulles : Échap les masque.
    $$('.tip').forEach(function (tip) {
      var reset = function () { tip.classList.remove('esc'); };
      tip.addEventListener('mouseleave', reset);
      tip.addEventListener('focusout', reset);
      tip.addEventListener('mouseenter', reset);
      tip.addEventListener('focusin', reset);
    });
    document.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') $$('.tip').forEach(function (t) { t.classList.add('esc'); });
    });

    // « Aller à » : combobox avec liste de suggestions.
    var input = $('#goto-input'), list = $('#goto-listbox');
    if (input && list) {
      var active = -1, timer = 0, seq = 0, opts = [];
      var setActive = function (i) {
        active = i;
        opts.forEach(function (o, k) { o.setAttribute('aria-selected', k === i ? 'true' : 'false'); });
        if (i >= 0) { input.setAttribute('aria-activedescendant', opts[i].id); opts[i].scrollIntoView({ block: 'nearest' }); }
        else input.removeAttribute('aria-activedescendant');
      };
      var hide = function () {
        list.hidden = true;
        input.setAttribute('aria-expanded', 'false');
        setActive(-1);
      };
      var go = function (o) { window.location.href = '/cities/' + o.getAttribute('data-city-id'); };
      var fetchRows = function () {
        var q = input.value.trim();
        if ([...q].length < 2) { list.textContent = ''; opts = []; hide(); return; }
        var my = ++seq;
        fetch('/api/cities/suggest?q=' + encodeURIComponent(q), { headers: { Accept: 'application/json' } })
          .then(function (r) { return r.ok ? r.json() : { rows: [] }; })
          .then(function (d) {
            if (my !== seq) return;
            list.textContent = '';
            opts = d.rows.map(function (c, k) {
              var li = document.createElement('li');
              li.id = 'goto-opt-' + k;
              li.setAttribute('role', 'option');
              li.setAttribute('data-testid', 'goto-option');
              li.setAttribute('data-city-id', c.id);
              li.setAttribute('aria-selected', 'false');
              li.textContent = c.name;
              var s = document.createElement('span');
              s.textContent = c.country;
              li.appendChild(s);
              li.addEventListener('mousedown', function (e) { e.preventDefault(); });
              li.addEventListener('click', function () { go(li); });
              list.appendChild(li);
              return li;
            });
            active = -1;
            input.removeAttribute('aria-activedescendant');
            if (opts.length) { list.hidden = false; input.setAttribute('aria-expanded', 'true'); } else hide();
          })
          .catch(function () {});
      };
      input.addEventListener('input', function () { clearTimeout(timer); timer = setTimeout(fetchRows, 120); });
      input.addEventListener('keydown', function (e) {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          if (list.hidden) { if (opts.length) { list.hidden = false; input.setAttribute('aria-expanded', 'true'); setActive(0); } else fetchRows(); }
          else if (opts.length) setActive((active + 1) % opts.length);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          if (!list.hidden && opts.length) setActive(active <= 0 ? opts.length - 1 : active - 1);
        } else if (e.key === 'Enter') {
          if (!list.hidden && active >= 0) { e.preventDefault(); go(opts[active]); }
        } else if (e.key === 'Escape') {
          if (!list.hidden) { e.preventDefault(); e.stopPropagation(); hide(); }
          else if (input.value) { input.value = ''; }
        }
      });
      input.addEventListener('blur', function () { setTimeout(hide, 150); });
    }
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
