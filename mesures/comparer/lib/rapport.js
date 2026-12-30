'use strict';
/*
 * Compte rendu comparé de deux campagnes (même démo, même schéma de résultats).
 * Chaque ligne donne les deux valeurs, le rapport (la plus grande sur la plus petite) et qui fait
 * mieux. En dessous de 5 % d'écart, la ligne est dite équivalente (« ≈ »).
 * Les sections « Là où … fait mieux » sont tirées des mêmes lignes : des faits, pas de commentaire.
 */
const EQUIV = 1.05;

const fr = (x, d = 1) => {
  if (x === null || x === undefined || !Number.isFinite(x)) return 'n. m.';
  return x.toLocaleString('fr-FR', { minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: true }).replace(/ /g, ' ');
};
const int = (x) => fr(x, 0);
const cx = (n) => `${n} connexion${n > 1 ? 's' : ''}`;
const ms = (x) => (x === null || x === undefined ? 'n. m.' : x < 10 ? fr(x, 2) : x < 100 ? fr(x, 1) : fr(x, 0));

function rapport(demo, results, files, notesMd = null) {
  if (results.length !== 2) throw new Error('le compte rendu compare exactement deux livraisons');
  const [A, B] = results;
  const names = [A.titre, B.titre];
  const facts = { [A.titre]: [], [B.titre]: [], equal: [] };

  /** Compare deux valeurs. `lower` : le plus petit fait mieux. Rend les cellules « rapport » et « mieux », et note le fait. */
  function cmp(a, b, lower, label, unit, { fmt = fr, fact = true, valid = true } = {}) {
    const val = (x) => (unit ? `${fmt(x)} ${unit}` : fmt(x));
    if (a === null || b === null || a === undefined || b === undefined || !valid) return { ratio: 'n. m.', better: valid ? 'n. m.' : 'invalide' };
    if (a === b) {
      if (fact) facts.equal.push(`${label} : ${val(a)} des deux côtés.`);
      return { ratio: '×1,0', better: '≈' };
    }
    const hi = Math.max(a, b);
    const lo = Math.min(a, b);
    const r = lo > 0 ? hi / lo : Infinity;
    const ratio = Number.isFinite(r) ? `×${r >= 100 ? int(r) : fr(r, r >= 10 ? 0 : r >= 2 ? 1 : 2)}` : '∞';
    if (r < EQUIV) {
      if (fact) facts.equal.push(`${label} : ${val(a)} (${names[0]}) et ${val(b)} (${names[1]}).`);
      return { ratio, better: '≈' };
    }
    const aWins = lower ? a < b : a > b;
    const w = aWins ? 0 : 1;
    if (fact) facts[names[w]].push({ r, text: `${label} : ${val(aWins ? a : b)} contre ${val(aWins ? b : a)} (${ratio}).` });
    return { ratio, better: names[w] };
  }
  const row = (cells) => `| ${cells.join(' | ')} |`;
  const table = (head, rows) => [row(head), row(head.map(() => '---')), ...rows.map(row)].join('\n');
  const L = [];
  const summary = [];
  const push = (...xs) => L.push(...xs);

  // ---------- Import, disque ----------
  const sImport = [];
  {
    const c = cmp(A.import?.seconds, B.import?.seconds, true, 'Import du grand jeu', 's');
    const r = ['Import du grand jeu (s)', fr(A.import?.seconds), fr(B.import?.seconds), c.ratio, c.better];
    sImport.push(r);
    summary.push(r);
    const c2 = cmp(A.disk?.mb, B.disk?.mb, true, 'Données sur disque après import', 'Mo');
    const r2 = ['Données sur disque après import (Mo)', fr(A.disk?.mb), fr(B.disk?.mb), c2.ratio, c2.better];
    sImport.push(r2);
    summary.push(r2);
  }

  // ---------- Démarrage à froid ----------
  const sCold = [];
  {
    // Mêmes variantes des deux côtés : ligne à ligne. Sinon, chaque variante de la livraison qui en
    // a le plus est comparée à la première variante de l'autre.
    const va = Object.entries(A.cold_start || {});
    const vb = Object.entries(B.cold_start || {});
    const same = va.length === vb.length && va.every(([id]) => B.cold_start[id]);
    const pairs = same
      ? va.map(([id, a]) => [a.titre, a, B.cold_start[id]])
      : va.length >= vb.length
        ? va.map(([, a]) => [`Démarrage à froid — ${names[0]} : ${a.titre.replace(/^Démarrage à froid,?\s*/, '')}`, a, vb[0]?.[1]])
        : vb.map(([, b]) => [`Démarrage à froid — ${names[1]} : ${b.titre.replace(/^Démarrage à froid,?\s*/, '')}`, va[0]?.[1], b]);
    for (const [label, a, b] of pairs) {
      const c = cmp(a?.median_ms, b?.median_ms, true, label, 'ms', { fmt: int });
      sCold.push([`${label} (ms)`, `${int(a?.median_ms)} (écart ${fr(a?.spread_pct)} %)`, `${int(b?.median_ms)} (écart ${fr(b?.spread_pct)} %)`, c.ratio, c.better]);
      summary.push([`${label} (ms)`, int(a?.median_ms), int(b?.median_ms), c.ratio, c.better]);
    }
  }

  // ---------- Mémoire ----------
  const sMem = [];
  {
    const lines = [
      ['Mémoire résidente au repos', (x) => x.memory.idle],
      ['Mémoire résidente sous charge, tous scénarios (maximum relevé)', (x) => x.memory.under_load_max],
      ['Mémoire résidente après la charge, au repos', (x) => x.memory.after_load],
      ['Mémoire résidente après un long repos (`--repos`)', (x) => x.memory.after_rest],
    ];
    for (const [label, get] of lines) {
      const a = get(A);
      const b = get(B);
      const c = cmp(a?.rss_mb, b?.rss_mb, true, `${label}, somme des RSS`, 'Mo');
      const r = [`${label}, somme des RSS (Mo)`, fr(a?.rss_mb), fr(b?.rss_mb), c.ratio, c.better];
      sMem.push(r);
      const cu = cmp(a?.unique_mb, b?.unique_mb, true, `${label}, sans double compte`, 'Mo');
      const ru = [`${label}, sans double compte (Mo)`, fr(a?.unique_mb), fr(b?.unique_mb), cu.ratio, cu.better];
      sMem.push(ru);
      if (label !== lines[2][0]) summary.push(r, ru);
    }
    // Maximum sous charge hors scénarios d'écriture, au niveau le plus haut.
    const writes = new Set(demo.scenarios.filter((x) => x.ecriture).map((x) => x.id));
    const readMax = (x, key) => {
      const vs = Object.entries(x.scenarios).filter(([id]) => !writes.has(id)).map(([, sc]) => sc.levels[x.top_level]?.memory_max?.[key]).filter((v) => typeof v === 'number');
      return vs.length ? Math.max(...vs) : null;
    };
    for (const [key, label] of [['rss_mb', 'somme des RSS'], ['unique_mb', 'sans double compte']]) {
      const cr = cmp(readMax(A, key), readMax(B, key), true, `Mémoire résidente sous charge de lecture (maximum, ${A.top_level} connexions), ${label}`, 'Mo');
      sMem.splice(sMem.length - 2, 0, [`Mémoire résidente sous charge de lecture (maximum à ${A.top_level} connexions), ${label} (Mo)`, fr(readMax(A, key)), fr(readMax(B, key)), cr.ratio, cr.better]);
    }
    const c = cmp(A.processes?.count, B.processes?.count, true, 'Nombre de processus de la pile au repos', '', { fmt: int });
    const r = ['Nombre de processus au repos', int(A.processes?.count), int(B.processes?.count), c.ratio, c.better];
    sMem.push(r);
    summary.push(r);
  }

  // ---------- Débit et latence ----------
  const levels = A.conditions.levels;
  const scIds = Object.keys(A.scenarios).filter((id) => B.scenarios[id]);
  const loadTables = [];
  const invalid = [];
  const wide = [];
  for (const lv of levels) {
    const thr = [];
    const lat = [];
    for (const id of scIds) {
      const a = A.scenarios[id].levels[lv];
      const b = B.scenarios[id].levels[lv];
      if (!a || !b) continue;
      const valid = a.valid && b.valid;
      if (!a.valid) invalid.push(`${id} à ${cx(lv)}, ${names[0]} : ${a.error_rate_pct_max === null ? 'exécution en échec' : `${fr(a.error_rate_pct_max, 2)} % d'erreurs`}`);
      if (!b.valid) invalid.push(`${id} à ${cx(lv)}, ${names[1]} : ${b.error_rate_pct_max === null ? 'exécution en échec' : `${fr(b.error_rate_pct_max, 2)} % d'erreurs`}`);
      for (const [x, n] of [[a, names[0]], [b, names[1]]]) {
        if (!demo.scenarios.find((y) => y.id === id)?.iterations && x.spread_pct?.throughput > 10) wide.push(`${id} à ${cx(lv)}, ${n} : débits des répétitions ${x.repetitions.map((r) => int(r.throughput_rps)).join(', ')} req/s (écart ${fr(x.spread_pct.throughput)} %).`);
      }
      const title = `${id} ${A.scenarios[id].titre}`;
      const mark = (x) => (x.valid ? '' : ' (invalide)');
      // Scénario à itérations fixes : le débit suit le rythme imposé, ce n'est pas un fait à comparer.
      const paced = !!demo.scenarios.find((x) => x.id === id)?.iterations;
      const rate = (x) => (paced ? fr(x, 2) : int(x));
      const c = cmp(a.throughput_rps, b.throughput_rps, false, `${title}, débit à ${cx(lv)}`, 'req/s', { fmt: int, valid, fact: !paced });
      thr.push([title, `${rate(a.throughput_rps)}${mark(a)}`, `${rate(b.throughput_rps)}${mark(b)}`, paced ? 'sans objet' : c.ratio, paced ? 'rythme imposé' : c.better, `${fr(a.spread_pct?.throughput)} %`, `${fr(b.spread_pct?.throughput)} %`]);
      if (lv === A.top_level) summary.push([`${title} : débit à ${cx(lv)} (req/s)`, `${int(a.throughput_rps)}${mark(a)}`, `${int(b.throughput_rps)}${mark(b)}`, c.ratio, c.better]);
      const c50 = cmp(a.latency_p50_ms, b.latency_p50_ms, true, `${title}, latence médiane à ${cx(lv)}`, 'ms', { fmt: ms, valid, fact: lv === levels[0] });
      const c95 = cmp(a.latency_p95_ms, b.latency_p95_ms, true, '', 'ms', { fmt: ms, valid, fact: false });
      const c99 = cmp(a.latency_p99_ms, b.latency_p99_ms, true, `${title}, latence au 99e centile à ${cx(lv)}`, 'ms', { fmt: ms, valid, fact: lv === A.top_level });
      lat.push([title, ms(a.latency_p50_ms), ms(b.latency_p50_ms), `${c50.ratio} ${c50.better}`, ms(a.latency_p95_ms), ms(b.latency_p95_ms), `${c95.ratio} ${c95.better}`, ms(a.latency_p99_ms), ms(b.latency_p99_ms), `${c99.ratio} ${c99.better}`]);
      if (lv === levels[0]) summary.push([`${title} : latence médiane à ${cx(lv)} (ms)`, ms(a.latency_p50_ms), ms(b.latency_p50_ms), c50.ratio, c50.better]);
    }
    loadTables.push({ lv, thr, lat });
  }

  // ---------- Mesures propres à la démo (métriques x_* d'un scénario) ----------
  const sExtra = [];
  for (const sc of demo.scenarios.filter((x) => x.extras)) {
    for (const [k, label] of Object.entries(sc.extras)) {
      for (const lv of Object.keys(A.scenarios[sc.id]?.levels || {})) {
        const a = A.scenarios[sc.id].levels[lv]?.extras?.[k];
        const b = B.scenarios[sc.id]?.levels[lv]?.extras?.[k];
        if (!a && !b) continue;
        const title = `${sc.id} ${label}, ${cx(Number(lv))}`;
        const c50 = cmp(a?.med, b?.med, true, `${title}, médiane`, 'ms', { fmt: ms });
        const cmax = cmp(a?.max, b?.max, true, '', 'ms', { fmt: ms, fact: false });
        sExtra.push([title, ms(a?.med), ms(b?.med), `${c50.ratio} ${c50.better}`, ms(a?.max), ms(b?.max), `${cmax.ratio} ${cmax.better}`, `${int(a?.count)} / ${int(b?.count)}`]);
        summary.push([`${title}, médiane (ms)`, ms(a?.med), ms(b?.med), c50.ratio, c50.better]);
      }
    }
  }

  // ---------- Poids des pages ----------
  const sWeight = [];
  if (A.page_weight && B.page_weight) {
    for (const id of Object.keys(A.page_weight)) {
      const a = A.page_weight[id];
      const b = B.page_weight[id];
      if (!b) continue;
      const cr = cmp(a.total_bytes, b.total_bytes, true, `Poids brut de ${a.titre}`, 'octets', { fmt: int });
      const cw = cmp(a.total_wire_bytes, b.total_wire_bytes, true, `Poids transmis (compressé) de ${a.titre}`, 'octets', { fmt: int });
      // Autres ressources (images, icônes, polices) : ajoutées seulement si l'une des deux pages en charge.
      const other = (a.other_bytes || 0) + (b.other_bytes || 0) > 0;
      const parts = (x) => `${int(x.html_bytes)} + ${int(x.css_bytes)} + ${int(x.js_bytes)}${other ? ` + ${int(x.other_bytes || 0)}` : ''}`;
      const wire = (x) => `${int(x.html_wire_bytes)} + ${int(x.css_wire_bytes)} + ${int(x.js_wire_bytes)}${other ? ` + ${int(x.other_wire_bytes || 0)}` : ''}`;
      sWeight.push([a.titre, parts(a), parts(b), `${cr.ratio} ${cr.better}`, wire(a), wire(b), `${cw.ratio} ${cw.better}`, `${a.requests} / ${b.requests}`]);
    }
    const first = Object.keys(A.page_weight)[0];
    const a = A.page_weight[first];
    const b = B.page_weight[first];
    const c = cmp(a.total_wire_bytes, b.total_wire_bytes, true, '', '', { fact: false });
    summary.push([`Poids transmis de ${a.titre} (octets transmis, tout ce qu'elle charge)`, int(a.total_wire_bytes), int(b.total_wire_bytes), c.ratio, c.better]);
  }

  // ---------- Livrable ----------
  const sSize = [];
  {
    const la = A.livrable;
    const lb = B.livrable;
    const c = cmp(la.ecrit.total.lines, lb.ecrit.total.lines, true, 'Lignes écrites (hors dépendances, hors fichiers générés, hors documents de livraison)', 'lignes', { fmt: int });
    const r = ['Lignes écrites, tous types', `${int(la.ecrit.total.lines)} (${la.ecrit.total.files} fichiers)`, `${int(lb.ecrit.total.lines)} (${lb.ecrit.total.files} fichiers)`, c.ratio, c.better];
    sSize.push(r);
    summary.push(['Lignes écrites (hors dépendances et code généré)', int(la.ecrit.total.lines), int(lb.ecrit.total.lines), c.ratio, c.better]);
    const types = [...new Set([...Object.keys(la.ecrit.par_type), ...Object.keys(lb.ecrit.par_type)])];
    for (const t of types) {
      const a = la.ecrit.par_type[t];
      const b = lb.ecrit.par_type[t];
      sSize.push([`— dont ${t}`, a ? `${int(a.lines)} (${a.files})` : '0', b ? `${int(b.lines)} (${b.files})` : '0', '', '']);
    }
    sSize.push(['Fichiers générés par un outil, comptés à part (lignes)', `${int(la.genere.lines)} (${la.genere.files})`, `${int(lb.genere.lines)} (${lb.genere.files})`, '', '']);
    const cn = cmp(la.dependances_nombre, lb.dependances_nombre, true, 'Nombre de dépendances (paquets, binaires, images)', '', { fmt: int });
    const rn = ['Dépendances : nombre (paquets, binaires, images)', int(la.dependances_nombre), int(lb.dependances_nombre), cn.ratio, cn.better];
    const cs = cmp(la.dependances_mb, lb.dependances_mb, true, 'Taille des dépendances', 'Mo');
    const rs = ['Dépendances : taille (Mo)', fr(la.dependances_mb), fr(lb.dependances_mb), cs.ratio, cs.better];
    sSize.push(rn, rs);
    summary.push(rn, rs);
    for (const [x, col] of [[la, 1], [lb, 2]]) {
      for (const dep of x.dependances) {
        const cell = `${fr(dep.mb)} Mo${dep.paquets ? `, ${dep.paquets} paquets` : ''}${dep.docker_images ? ` (${dep.docker_images} selon \`docker images\`)` : ''}`;
        sSize.push([`— ${dep.nom}`, col === 1 ? cell : '', col === 2 ? cell : '', '', '']);
      }
    }
  }

  // ---------- Rédaction ----------
  const head = ['Mesure', names[0], names[1], 'Rapport', 'Mieux'];
  const m = A.machine;
  push(`# ${demo.titre} : ${names[0]} et ${names[1]}, mesure comparée du ${A.date}`, '');
  push(`Deux livraisons du même cahier des charges (\`${demo.contrat}\`), mesurées l'une après l'autre sur la même machine, par le même outil (\`mesures/comparer/\`), avec les mêmes scénarios, les mêmes comptes et les mêmes paramètres.`, '');
  push(`- **${names[0]}** : ${A.pile}.`, `- **${names[1]}** : ${B.pile}.`);
  push(`- **Machine** : ${m.cpu}, ${m.logical_cores} cœurs, ${int(m.memory_mb)} Mo, ${m.os}, noyau ${m.kernel}. Le générateur de charge (${A.tool.version.split(' (')[0]}) tourne sur cette même machine.`);
  push(`- **Jeu** : ${A.conditions.dataset_description}.`);
  push(`- **Tirs** : ${A.conditions.warmup_s} s d'échauffement, ${A.conditions.duration_s} s de mesure, ${A.conditions.repetitions} répétitions par niveau (${levels.join(', ')} connexions). Valeur donnée : médiane des répétitions. Écart : (max − min) / médiane. Une mesure à plus de ${fr(A.conditions.error_threshold_pct)} % d'erreurs est invalide.`);
  const sess = Object.entries(A.conditions.sessions).map(([r, n]) => `${n} ${r}`).join(', ');
  if (demo.connexion) push(`- **Sessions** : ${sess}, ouvertes par le formulaire réel de connexion dans Chromium ; jetons d'API créés par la page des réglages.`);
  else push(`- **Sessions** : démo sans comptes${sess ? ` ; sessions de visiteur préparées par la démo : ${sess}` : ''}.`);
  for (const x of [A, B]) {
    const l = x.machine_load;
    push(`- **Charge de la machine, ${x.titre}** : ${fr(l.before_campaign.cpu_busy_pct)} % de processeur occupé avant la campagne (moyenne de charge ${l.before_campaign.loadavg.map((v) => fr(v, 2)).join(' ; ')}), ${fr(l.before_runs.cpu_busy_pct)} % avant les tirs. Durée de la campagne : ${int(x.durations.campaign_s / 60)} min, dont ${int(x.durations.load_s / 60)} min de tirs.`);
  }
  push(`- **Colonnes** : « Rapport » est la plus grande valeur divisée par la plus petite ; « Mieux » nomme la livraison favorisée, « ≈ » en dessous de 5 % d'écart. « n. m. » : non mesuré.`);
  push(`- Résultats bruts : ${files.map((f) => `\`${f}\``).join(', ')}.`, '');

  push('## Résumé', '', table(head, summary), '');

  push('## 1. Import et données sur disque', '', table(head, sImport), '');
  for (const x of [A, B]) {
    if (!x.import) continue;
    push(`Sortie de l'import, ${x.titre} :`, '', '```', ...x.import.output, '```', '');
    if (x.disk) push(`Disque, ${x.titre} : ${x.disk.parts.map((p) => `${p.nom} : ${fr(p.mb)} Mo`).join(' ; ')}.`, '');
  }

  push('## 2. Démarrage à froid', '', `De \`./run.sh start\` à la première réponse 200 sur \`/\`, ${A.conditions.cold_start_repetitions} fois par variante. Les fichiers sont déjà dans le cache du système (pas de purge du cache disque).`, '', table(head, sCold), '');
  for (const x of [A, B]) push(`${x.titre} : ${Object.values(x.cold_start).map((v) => `${v.titre.toLowerCase()} : ${v.runs_ms.join(', ')} ms`).join(' ; ')}.`, '');

  push('## 3. Mémoire et processus', '');
  push('« Somme des RSS » : somme des mémoires résidentes de tous les processus de la pile (protocole du POC d\'origine) ; elle compte plusieurs fois la mémoire partagée entre processus (tampons partagés de PostgreSQL). « Sans double compte » : Pss des processus lisibles, et, pour un conteneur, mémoire anonyme et partagée de son cgroup (cache de fichiers exclu).', '');
  push(table(head, sMem), '');
  for (const x of [A, B]) {
    const g = (mem) => Object.entries(mem.groups).map(([n, v]) => `${n} ${v.processes} processus, ${fr(v.rss_mb)} Mo RSS, ${fr(v.unique_mb)} Mo sans double compte`).join(' ; ');
    push(`${x.titre}, au repos : ${g(x.memory.idle)}. Processus : ${Object.entries(x.processes.list).map(([n, c]) => `${n} × ${c}`).join(', ')}.`);
    if (x.memory.under_load_max) push(`${x.titre}, maximum sous charge (${x.memory.under_load_max.scenario} à ${x.memory.under_load_max.level} connexions) : ${g(x.memory.under_load_max)}.`, '');
  }

  push('## 4. Débit et latence', '');
  for (const { lv, thr, lat } of loadTables) {
    push(`### ${lv} connexion${lv > 1 ? 's' : ''}`, '');
    push(table(['Scénario', `Débit ${names[0]} (req/s)`, `Débit ${names[1]} (req/s)`, 'Rapport', 'Mieux', `Écart ${names[0]}`, `Écart ${names[1]}`], thr), '');
    push(table(['Scénario', `p50 ${names[0]} (ms)`, `p50 ${names[1]} (ms)`, 'p50 : rapport, mieux', `p95 ${names[0]}`, `p95 ${names[1]}`, 'p95 : rapport, mieux', `p99 ${names[0]}`, `p99 ${names[1]}`, 'p99 : rapport, mieux'], lat), '');
  }

  if (sExtra.length) {
    push('### Mesures propres à la démo', '');
    const its = demo.scenarios.filter((x) => x.iterations).map((x) => `${x.id} : ${x.iterations} itérations par répétition, sans échauffement de durée (une itération d'essai avant la mesure) ; son débit reflète le rythme imposé, pas une capacité`);
    if (its.length) push(`${its.join(' ; ')}.`, '');
    push(table(['Mesure', `p50 ${names[0]} (ms)`, `p50 ${names[1]} (ms)`, 'p50 : rapport, mieux', `max ${names[0]}`, `max ${names[1]}`, 'max : rapport, mieux', 'Points'], sExtra), '');
  }

  push('## 5. Poids des pages', '', 'Chromium, cache vide, grand jeu. Corps seuls (en-têtes à part), en octets : HTML + CSS + JS, plus les autres ressources (images, icônes, polices) quand une page en charge. Rapport sur le total. « Transmis » : tels que reçus, compressés quand le serveur compresse.', '');
  if (sWeight.length) {
    push(table(['Page', `Brut ${names[0]}`, `Brut ${names[1]}`, 'Brut : rapport, mieux', `Transmis ${names[0]}`, `Transmis ${names[1]}`, 'Transmis : rapport, mieux', 'Requêtes'], sWeight), '');
    for (const x of [A, B]) {
      const enc = [...new Set(Object.values(x.page_weight).flatMap((p) => p.encodings))];
      push(`${x.titre} : compression ${enc.length ? enc.join(', ') : 'absente'} ; en-têtes de réponse de la page publique : ${int(Object.values(x.page_weight)[0].headers_bytes)} octets.`);
    }
    push('');
  } else push('Non mesuré.', '');

  push('## 6. Taille du livrable', '', 'Lignes des fichiers suivis par git dans le dossier de la livraison, sans `LIVRAISON.md` ni `journal.md`. Entre parenthèses : nombre de fichiers.', '');
  push(table(head, sSize), '');
  for (const x of [A, B]) push(`${x.titre} — prérequis sur la machine : ${x.livrable.prerequis}. Fichiers générés comptés à part : ${x.livrable.genere.list.map((f) => `\`${f}\``).join(', ') || 'aucun'}.`, '');

  for (const [i, n] of [[1, names[1]], [0, names[0]]]) {
    push(`## Là où ${n} fait mieux`, '');
    const fs = facts[names[i]].sort((x, y) => y.r - x.r);
    if (!fs.length) push('Aucune ligne.', '');
    else push(...fs.map((f) => `- ${f.text}`), '');
  }
  if (facts.equal.length) push('## Équivalent (moins de 5 % d\'écart)', '', ...facts.equal.map((f) => `- ${f}`), '');

  push('## Mesures invalides ou non faites', '');
  const notes = [...invalid, ...A.notes.map((n) => `${names[0]} : ${n}`), ...B.notes.map((n) => `${names[1]} : ${n}`)];
  push(...(notes.length ? notes.map((n) => `- ${n}`) : ['Aucune mesure invalide (aucune répétition à plus de 0,1 % d\'erreurs), aucune mesure prévue non faite.']), '');
  push('Points dont le débit varie de plus de 10 % entre répétitions (à lire avec prudence) :', '');
  push(...(wide.length ? wide.map((n) => `- ${n}`) : ['- Aucun.']), '');
  if (notesMd) push('## Observations de cette campagne', '', notesMd.trim(), '');

  push('## Limites de la mesure', '');
  const limits = [
    `Le générateur de charge tourne sur la machine mesurée (${m.logical_cores} cœurs) : il prend une part du processeur, plus grande quand l'application répond vite. Les débits absolus sont donc inférieurs à ceux d'une machine dédiée, et les rapports de débit sont comprimés pour les pages les plus rapides.`,
    'Une seule machine, une seule campagne par livraison, les deux campagnes l\'une après l\'autre : l\'écart entre répétitions est donné, pas un intervalle de confiance.',
    'k6 ne demande pas de compression (pas d\'en-tête `Accept-Encoding`), comme dans le protocole du POC d\'origine : le coût de la compression à la volée n\'est pas dans les débits. Le poids des pages, lui, est relevé dans un navigateur qui la demande.',
    'Démarrage à froid : le cache disque du système n\'est pas purgé ; le premier lancement d\'une livraison (téléchargements, installation des dépendances, construction des caches) n\'est pas mesuré.',
    'Mémoire : les processus du moteur Docker (dockerd, containerd-shim) ne sont pas comptés ; le cache de fichiers du système non plus.',
    'Les livraisons sont mesurées telles que livrées, avec leurs réglages (nombre de workers, tampons de la base, coût de hachage des mots de passe) : la mesure compare deux livraisons, pas deux technologies réglées au mieux.',
    ...(demo.limites || []),
  ];
  push(...limits.map((l) => `- ${l}`), '');
  return `${L.join('\n').replace(/\n{3,}/g, '\n\n')}\n`;
}

module.exports = { rapport };
