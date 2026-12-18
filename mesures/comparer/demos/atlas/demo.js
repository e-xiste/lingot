'use strict';
/*
 * Description de la démo Atlas, commune à ses livraisons : jeu de données, paramètres des scénarios,
 * pages pesées. Les livraisons sont décrites à côté (lingot.json, symfony.json).
 *
 * Atlas n'a pas de comptes : aucune session n'est ouverte par formulaire. Un seul « navigateur »
 * préparé, `auteur`, a fait une proposition avant la pesée, pour peser la page de confirmation du
 * retrait (annexe A). En charge, chaque client virtuel du scénario d'écriture a son propre navigateur
 * (voir scenarios.js).
 */
const path = require('path');
const csv = require('../../lib/csv');

const N = 64; // villes lues
const NW = 4096; // villes où l'on écrit (propositions réparties, pour ne pas alourdir une seule page)
const RECHERCHE = { rare: 'estravi', frequent: 'sa' };
const SUGGESTION = { courant: 'sa', rare: 'vestrav' };
const TAILLE = 25; // taille de page par défaut

const spread = (xs, n) => (xs.length <= n ? xs : Array.from({ length: n }, (_, i) => xs[Math.floor((i * xs.length) / n)]));
const milieu = (count) => Math.max(1, Math.floor(Math.ceil(count / TAILLE) / 2));

// --- Proposition par un navigateur, en Node (préparation de la session `auteur`). ---
const decode = (s) => s.replace(/&quot;/g, '"').replace(/&#39;|&#x27;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
const attr = (tag, name) => {
  const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`));
  return m ? decode(m[1]) : null;
};
/** Formulaire `correction-form` d'une page : action et champs cachés. */
function formulaire(html) {
  const m = html.match(/<form\b[^>]*data-testid="correction-form"[^>]*>([\s\S]*?)<\/form>/);
  if (!m) return null;
  const start = m[0].slice(0, m[0].indexOf('>') + 1);
  const hidden = [...m[1].matchAll(/<input\b[^>]*type="hidden"[^>]*>/g)].map((x) => [attr(x[0], 'name'), attr(x[0], 'value') ?? '']).filter(([k]) => k);
  return { action: attr(start, 'action'), hidden };
}

async function proposer(baseUrl, cityId) {
  const jar = new Map();
  const keep = (res) => {
    for (const c of res.headers.getSetCookie()) {
      const [kv] = c.split(';');
      const i = kv.indexOf('=');
      jar.set(kv.slice(0, i).trim(), kv.slice(i + 1).trim());
    }
  };
  const cookie = () => [...jar].map(([k, v]) => `${k}=${v}`).join('; ');
  const url = `${baseUrl}/cities/${cityId}?tab=corrections`;
  let res = await fetch(url, { headers: { Cookie: cookie() }, redirect: 'manual' });
  keep(res);
  const f = formulaire(await res.text());
  if (!f || !f.action) throw new Error(`pas de formulaire correction-form sur ${url}`);
  const body = new URLSearchParams();
  for (const [k, v] of f.hidden) body.append(k, k === 'email' ? `mesure-auteur-${Date.now()}@anon.invalid` : v);
  body.append('field', 'population');
  body.append('value', '123456');
  body.append('comment', 'Proposition préparée par la mesure (pesée de la page de retrait).');
  res = await fetch(new URL(f.action, baseUrl), {
    method: 'POST',
    headers: { Cookie: cookie(), 'Content-Type': 'application/x-www-form-urlencoded', Origin: baseUrl, 'Sec-Fetch-Site': 'same-origin' },
    body,
    redirect: 'manual',
  });
  keep(res);
  if (res.status < 300 || res.status > 303) throw new Error(`proposition refusée : ${res.status}`);
  res = await fetch(url, { headers: { Cookie: cookie() }, redirect: 'manual' });
  const m = (await res.text()).match(new RegExp(`/cities/${cityId}/corrections/(\\d+)/withdraw`));
  if (!m) throw new Error('proposition envoyée mais sans lien de retrait');
  return { cookies: Object.fromEntries(jar), cid: Number(m[1]) };
}

module.exports = {
  nom: 'atlas',
  titre: 'Atlas',
  contrat: 'docs/13-atlas-cahier-des-charges.md',

  jeu: {
    fichiers: ['countries.csv', 'cities.csv'],
    description: '249 pays, 1 000 000 de villes dont 200 000 en Inde, noms tirés d\'un vivier de 125 000 (acceptance-atlas/tools/gen-data)',
  },

  env: {},

  k6: path.join(__dirname, 'scenarios.js'),
  scenarios: [
    { id: 'H1', titre: 'Accueil `/`' },
    { id: 'C1', titre: '`/cities` par défaut (tri `-population`, page 1)' },
    { id: 'C2', titre: '`/cities?sort=-population`, page du milieu' },
    { id: 'C3', titre: '`/cities?sort=population`, page du milieu' },
    { id: 'C4', titre: '`/cities?sort=name`, page du milieu' },
    { id: 'C5', titre: '`/cities?sort=-name`, page du milieu' },
    { id: 'C6', titre: '`/cities?country=IN` (200 000 villes), page 1' },
    { id: 'C7', titre: '`/cities?country=IN`, page du milieu' },
    { id: 'Q1', titre: '`/cities?q=` terme rare `estravi`, page 1' },
    { id: 'Q2', titre: '`/cities?q=` terme fréquent `sa`, page 1' },
    { id: 'V1', titre: 'Page d\'une ville `/cities/{id}` (aperçu)' },
    { id: 'V2', titre: 'Page d\'une ville, `?tab=figures`' },
    { id: 'P1', titre: 'Page du grand pays `/countries/IN`' },
    { id: 'P2', titre: 'Page d\'un petit pays `/countries/{code}`' },
    { id: 'S1', titre: 'API `/api/cities/suggest?q=sa` (préfixe courant)' },
    { id: 'S2', titre: 'API `/api/cities/suggest?q=vestrav` (préfixe rare)' },
    { id: 'A1', titre: 'API `/api/cities` (par défaut)' },
    { id: 'E1', titre: 'Export `/cities/export.csv` (10 000 lignes, plafond)' },
    { id: 'W1', titre: 'Envoi d\'une proposition (formulaire, `POST`, après lecture de la page de la ville)', ecriture: true, extras: { x_lecture: 'Lecture de la page de la ville avant l\'envoi (non comptée dans la latence)' } },
  ],

  // Pas de comptes : ni connexion ni jeton.

  echantillon(dataDir) {
    const countries = csv.read(path.join(dataDir, 'countries.csv'));
    const count = new Map(countries.map((c) => [c.code, 0]));
    const ids = [];
    const q = Object.fromEntries(Object.keys(RECHERCHE).map((k) => [k, 0]));
    const s = Object.fromEntries(Object.keys(SUGGESTION).map((k) => [k, 0]));
    csv.each(path.join(dataDir, 'cities.csv'), (c) => {
      ids.push(Number(c.id));
      count.set(c.country, (count.get(c.country) || 0) + 1);
      const l = c.name.toLowerCase();
      for (const [k, t] of Object.entries(RECHERCHE)) if (l.includes(t)) q[k]++;
      for (const [k, t] of Object.entries(SUGGESTION)) if (l.startsWith(t)) s[k]++;
    });
    ids.sort((a, b) => a - b);
    const byCount = [...count].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
    const [grand, grandCount] = byCount[0];
    // Petit pays : le moins peuplé en villes parmi ceux qui en ont au moins dix (graphique complet).
    const [petit, petitCount] = byCount.filter(([, n]) => n >= 10).pop();
    const villes = spread(ids, N);
    const lues = new Set(villes);
    const ecriture = spread(ids.filter((id) => !lues.has(id)), NW);
    const total = ids.length;
    return {
      comptes: [],
      params: {
        total,
        taille: TAILLE,
        page_milieu: milieu(total),
        grand_pays: grand,
        villes_grand_pays: grandCount,
        page_milieu_grand_pays: milieu(grandCount),
        petit_pays: petit,
        villes_petit_pays: petitCount,
        villes,
        villes_ecriture: ecriture,
        recherche: RECHERCHE,
        resultats_recherche: q,
        suggestion: SUGGESTION,
        villes_suggestion: s,
      },
      pages: [
        { id: 'accueil', titre: 'Accueil `/`', url: '/', role: null },
        { id: 'pays', titre: 'Pays `/countries`', url: '/countries', role: null },
        { id: 'grand_pays', titre: `Grand pays \`/countries/${grand}\``, url: `/countries/${grand}`, role: null },
        { id: 'petit_pays', titre: `Petit pays \`/countries/${petit}\``, url: `/countries/${petit}`, role: null },
        { id: 'villes', titre: 'Villes `/cities`', url: '/cities', role: null },
        { id: 'ville', titre: 'Ville `/cities/{id}`', url: `/cities/${villes[0]}`, role: null },
        { id: 'ville_chiffres', titre: 'Ville, onglet chiffres `/cities/{id}?tab=figures`', url: `/cities/${villes[0]}?tab=figures`, role: null },
        { id: 'retrait', titre: 'Confirmation du retrait `/cities/{id}/corrections/{cid}/withdraw` (navigateur auteur)', url: '/cities/{city}/corrections/{cid}/withdraw', role: 'auteur' },
        { id: 'apropos', titre: 'À propos `/about`', url: '/about', role: null },
      ],
    };
  },

  /** Le navigateur `auteur` : une proposition sur la deuxième ville lue, faite par le formulaire réel. */
  async sessionsAnonymes({ baseUrl, params }) {
    const city = params.villes[1];
    const { cookies, cid } = await proposer(baseUrl, city);
    return [{ role: 'auteur', city, cid, cookies }];
  },

  /** Contrôle avant les tirs : nombre de résultats et temps à vide des recherches et suggestions. */
  async apresSessions({ baseUrl, params }) {
    const parts = [];
    for (const [k, t] of Object.entries(params.recherche)) {
      const t0 = Date.now();
      const r = await fetch(`${baseUrl}/api/cities?q=${encodeURIComponent(t)}`);
      const j = await r.json().catch(() => null);
      parts.push(`recherche ${k} « ${t} » (${params.resultats_recherche[k]} villes dans le jeu) : API ${r.status}, count ${j ? j.count : '?'}, ${Date.now() - t0} ms au premier appel`);
    }
    for (const [k, t] of Object.entries(params.suggestion)) {
      const t0 = Date.now();
      const r = await fetch(`${baseUrl}/api/cities/suggest?q=${encodeURIComponent(t)}`);
      const j = await r.json().catch(() => null);
      parts.push(`suggestion ${k} « ${t} » (${params.villes_suggestion[k]} villes commencent ainsi) : ${r.status}, ${j && j.rows ? j.rows.length : '?'} ligne(s), ${Date.now() - t0} ms au premier appel`);
    }
    return [`contrôle avant les tirs (un appel chacun, hors mesure) : ${parts.join(' ; ')}`];
  },

  limites: [
    'Pages lointaines : la « page du milieu » est la page ⌈n/25⌉/2 de la liste (20 000 sur 40 000 pour les villes, 4 000 sur 8 000 pour l\'Inde). Les deux livraisons ont précalculé à l\'import la position de chaque ville dans chaque tri (globalement et par pays) : une page lointaine sans `q` y est une lecture d\'intervalle.',
    'Recherche `q` : seule la première page est mesurée. La livraison Lingot ne sait pas sauter à la page N avec `q` (écart 3 de son `LIVRAISON.md` : sans OFFSET, elle pagine par curseur signé, et `/cities?q=…&page=N` tapé à la main rend zéro ligne) ; une page lointaine avec `q` n\'est donc pas comparable.',
    'Caches de Symfony : la livraison Symfony garde en APCu les pages de résultats d\'une recherche `q` et les suggestions, et en table les comptes exacts (version des données dans la clé). Les tirs répètent les mêmes termes : après le premier appel, Q1, Q2, S1 et S2 lisent son cache. Un terme jamais vu coûte 40 à 60 ms la première fois selon son `LIVRAISON.md` ; ce coût n\'est pas mesuré en charge (voir le contrôle avant les tirs, premier appel). Lingot ne garde pas de cache de résultats : chaque appel recalcule, compte exact compris.',
    'Suggestions : Symfony a précalculé à l\'import les dix premières villes de chaque préfixe de 1 à 3 caractères (`sa` en fait partie) ; `vestrav` passe par son index B-tree. Lingot lit par index de trigrammes et trie en mémoire les villes du préfixe (138 815 pour `sa` sur le grand jeu).',
    'Villes lues (V1, V2) : 64 villes réparties par identifiant ; aucune proposition sur elles pendant les lectures, sauf une sur la deuxième (navigateur `auteur`, pour la pesée de la page de retrait).',
    'Écriture (W1) : chaque client virtuel a son propre navigateur (son pot à cookies, gardé d\'une itération à l\'autre) ; à chaque itération il lit la page de la ville `?tab=corrections` (non comptée dans la latence de l\'envoi, relevée à part : x_lecture), en tire le formulaire `correction-form` (action, jeton CSRF, champs cachés), puis l\'envoie avec `Origin` et `Sec-Fetch-Site: same-origin`, comme un navigateur ; réponse attendue 303, non suivie. La proposition porte sur l\'une de 4 096 villes réparties, jamais lues ailleurs, pour que la page relue ne grossisse pas trop. Avant la première mesure, chaque client fait un envoi non compté : le premier envoi d\'un navigateur crée son identité (compte anonyme chez Lingot, par `auth_signup` et hachage du mot de passe ; cookie `atlas_owner` chez Symfony, posé dès la lecture de la page). Chez Lingot, l\'adresse du compte anonyme est tirée au hasard par le client, comme le fait le module JavaScript de la livraison (le repli sans JavaScript, un compteur, peut faire collision entre deux premiers envois simultanés : écart 7 de son `LIVRAISON.md`).',
    'Export CSV (E1) : 10 000 lignes par réponse ; chez Lingot, servi par un module wasm (`download … through`), en `application/octet-stream` (écart 2 de son `LIVRAISON.md`).',
    'Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu\'une seconde peut manquer.',
  ],
};
