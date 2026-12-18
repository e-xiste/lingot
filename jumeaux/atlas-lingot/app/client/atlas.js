// Comportements clavier et ARIA des composants (motifs APG). Le HTML rendu
// par le serveur reste le repli sans JavaScript.
export default function (host) {
  const d = document, html = d.documentElement;
  const $ = (s, r = d) => r.querySelector(s), $$ = (s, r = d) => [...r.querySelectorAll(s)];
  html.setAttribute('data-js', '');

  // Compte anonyme : adresse aléatoire plutôt que le compteur du serveur.
  for (const i of $$('input[data-anon]')) {
    const a = new Uint8Array(12); crypto.getRandomValues(a);
    i.value = 'v' + Array.from(a, b => b.toString(16).padStart(2, '0')).join('') + '@anon.invalid';
  }

  // Thème : appliqué tout de suite, enregistré par le formulaire.
  const ts = $('#theme-select');
  if (ts) ts.addEventListener('change', () => { html.setAttribute('data-theme', ts.value); ts.form.requestSubmit(); });

  const focusables = el => $$('a[href],button:not([disabled]),input:not([type=hidden]),select,textarea,[tabindex]:not([tabindex="-1"])', el).filter(e => !e.closest('[hidden]'));

  // Dialogue modal : focus dedans, Tab piégé, Échap ferme et rend le focus.
  const modal = (dlg, opener, onClose) => {
    dlg.showModal();
    const f = focusables(dlg); (f[0] || dlg).focus();
    const key = e => {
      if (e.key !== 'Tab') return;
      const f = focusables(dlg); if (!f.length) return;
      const first = f[0], last = f[f.length - 1];
      if (e.shiftKey && (d.activeElement === first || !dlg.contains(d.activeElement))) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && (d.activeElement === last || !dlg.contains(d.activeElement))) { e.preventDefault(); first.focus(); }
    };
    dlg.addEventListener('keydown', key);
    dlg.addEventListener('close', () => { dlg.removeEventListener('keydown', key); if (onClose) onClose(); if (opener) opener.focus(); }, { once: true });
  };

  const nt = $('#nav-drawer'), tog = $('[data-testid=nav-toggle]');
  if (nt && tog) {
    tog.addEventListener('click', () => { tog.setAttribute('aria-expanded', 'true'); modal(nt, tog, () => tog.setAttribute('aria-expanded', 'false')); });
    $('.drawer-close', nt).addEventListener('click', () => nt.close());
  }

  const wd = $('#withdraw-dialog');
  if (wd) {
    for (const f of $$('form.withdraw-open')) f.addEventListener('submit', e => {
      e.preventDefault();
      const b = $('button', f);
      $('#withdraw-id').value = b.getAttribute('data-correction-id');
      modal(wd, b);
    });
    $('[data-testid=withdraw-cancel]', wd).addEventListener('click', () => wd.close());
  }

  // Onglets : flèches, Début, Fin ; activation automatique.
  const tl = $('[role=tablist]');
  if (tl) {
    const tabs = $$('[role=tab]', tl);
    const act = t => {
      for (const x of tabs) {
        const on = x === t;
        x.setAttribute('aria-selected', on ? 'true' : 'false');
        x.tabIndex = on ? 0 : -1;
        d.getElementById(x.getAttribute('aria-controls')).hidden = !on;
      }
      t.focus();
      history.replaceState(null, '', location.pathname + '?tab=' + t.getAttribute('data-tab'));
    };
    tabs.forEach((t, i) => {
      t.addEventListener('click', e => { e.preventDefault(); act(t); });
      t.addEventListener('keydown', e => {
        const n = tabs.length, j = { ArrowLeft: (i + n - 1) % n, ArrowRight: (i + 1) % n, Home: 0, End: n - 1 }[e.key];
        if (j === undefined) return;
        e.preventDefault(); act(tabs[j]);
      });
    });
  }

  // Menu d'export (bouton de menu)
  const mb = $('#export-button'), menu = $('#export-menu');
  if (mb && menu) {
    const items = $$('[role=menuitem]', menu);
    items.forEach(i => { i.tabIndex = -1; });
    menu.hidden = true;
    const open = k => { menu.hidden = false; mb.setAttribute('aria-expanded', 'true'); items[k].focus(); };
    const close = f => { menu.hidden = true; mb.setAttribute('aria-expanded', 'false'); if (f) mb.focus(); };
    mb.addEventListener('click', () => (menu.hidden ? open(0) : close(true)));
    mb.addEventListener('keydown', e => {
      if (e.key === 'ArrowDown') { e.preventDefault(); open(0); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); open(items.length - 1); }
    });
    menu.addEventListener('keydown', e => {
      const i = items.indexOf(d.activeElement), n = items.length;
      const j = { ArrowDown: (i + 1) % n, ArrowUp: (i + n - 1) % n, Home: 0, End: n - 1 }[e.key];
      if (j !== undefined) { e.preventDefault(); items[j].focus(); }
      else if (e.key === 'Escape') { e.preventDefault(); close(true); }
      else if (e.key === 'Tab') close(false);
    });
    for (const i of items) i.addEventListener('click', () => close(false));
    d.addEventListener('click', e => { if (!menu.hidden && !menu.contains(e.target) && !mb.contains(e.target)) close(false); });
  }

  // Aller à : liste de suggestions (combobox)
  const gi = $('#goto-input'), lb = $('#goto-listbox');
  if (gi && lb) {
    let opts = [], active = -1, timer = 0, seq = 0;
    const close = () => { lb.hidden = true; gi.setAttribute('aria-expanded', 'false'); gi.removeAttribute('aria-activedescendant'); active = -1; };
    const go = id => { location.href = '/cities/' + id; };
    const mark = i => {
      opts.forEach((o, j) => o.setAttribute('aria-selected', j === i ? 'true' : 'false'));
      active = i; gi.setAttribute('aria-activedescendant', opts[i].id); opts[i].scrollIntoView({ block: 'nearest' });
    };
    const show = rows => {
      lb.textContent = '';
      opts = rows.map(r => {
        const li = d.createElement('li');
        li.id = 'goto-opt-' + r.id; li.setAttribute('role', 'option'); li.setAttribute('aria-selected', 'false');
        li.setAttribute('data-testid', 'goto-option'); li.setAttribute('data-city-id', r.id);
        li.textContent = r.name + ' (' + r.country + ')';
        li.addEventListener('mousedown', e => { e.preventDefault(); go(r.id); });
        lb.append(li); return li;
      });
      active = -1; gi.removeAttribute('aria-activedescendant');
      lb.hidden = !opts.length; gi.setAttribute('aria-expanded', opts.length ? 'true' : 'false');
    };
    gi.addEventListener('input', () => {
      clearTimeout(timer);
      const q = gi.value.trim();
      if (q.length < 2) { seq++; close(); return; }
      timer = setTimeout(async () => {
        const my = ++seq;
        try {
          const r = await fetch('/api/cities/suggest?q=' + encodeURIComponent(q));
          if (!r.ok) return;
          const j = await r.json();
          if (my === seq) show(j.rows);
        } catch (e) { /* le formulaire reste */ }
      }, 100);
    });
    gi.addEventListener('keydown', e => {
      const n = opts.length;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        if (!n) return;
        e.preventDefault();
        if (lb.hidden) { lb.hidden = false; gi.setAttribute('aria-expanded', 'true'); }
        mark(e.key === 'ArrowDown' ? (active + 1) % n : (active + n - 1) % n);
      } else if (e.key === 'Enter' && active >= 0 && !lb.hidden) {
        e.preventDefault(); go(opts[active].getAttribute('data-city-id'));
      } else if (e.key === 'Escape' && !lb.hidden) {
        e.preventDefault(); close();
      }
    });
    gi.addEventListener('blur', () => setTimeout(close, 150));
  }

  // Infobulles : Échap masque celle qui est montrée.
  d.addEventListener('keydown', e => {
    if (e.key !== 'Escape') return;
    for (const w of $$('.tipwrap')) if (w.contains(d.activeElement) || w.matches(':hover')) w.setAttribute('data-off', '');
  });
  for (const w of $$('.tipwrap')) {
    w.addEventListener('mouseleave', () => w.removeAttribute('data-off'));
    w.addEventListener('focusin', () => w.setAttribute('data-show', ''));
    w.addEventListener('focusout', () => { w.removeAttribute('data-off'); w.removeAttribute('data-show'); });
  }

  for (const b of $$('[data-testid=toast-close]')) b.addEventListener('click', () => b.closest('.toast').remove());
}
