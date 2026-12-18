// Scénarios de charge de la démo Atlas (contrat : docs/13-atlas-cahier-des-charges.md).
// Les mêmes requêtes et paramètres pour toutes les livraisons ; aucune authentification.
//
//   H1 accueil                          GET /
//   C1 villes par défaut                GET /cities
//   C2..C5 page du milieu, chaque tri   GET /cities?sort=…&page=N
//   C6, C7 grand pays, page 1 et milieu GET /cities?country=IN[&page=N]
//   Q1, Q2 recherche, page 1            GET /cities?q=estravi | sa
//   V1, V2 ville                        GET /cities/{id}[?tab=figures]
//   P1, P2 pays                         GET /countries/{grand | petit}
//   S1, S2 suggestions                  GET /api/cities/suggest?q=sa | vestrav
//   A1 API villes                       GET /api/cities
//   E1 export                           GET /cities/export.csv
//   W1 proposition                      GET /cities/{id}?tab=corrections puis POST du formulaire
import http from 'k6/http';
import { Trend } from 'k6/metrics';
import { BASE_URL, SCENARIO, WRITE_SEQ, makeOptions, record, pick, abort, summary } from '../../lib/k6-harnais.js';

const KINDS = ['H1', 'C1', 'C2', 'C3', 'C4', 'C5', 'C6', 'C7', 'Q1', 'Q2', 'V1', 'V2', 'P1', 'P2', 'S1', 'S2', 'A1', 'E1', 'W1'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par comparer');
const P = JSON.parse(open(__ENV.SESSIONS)).params;

export const options = makeOptions();
options.setupTimeout = '60s';

const lecture = new Trend('x_lecture', true);
const get = (url) => http.get(`${BASE_URL}${url}`, { redirects: 0, tags: { name: SCENARIO } });
const mid = (sort) => `/cities?sort=${sort}&page=${P.page_milieu}`;

// --- W1 : un navigateur par client virtuel (pot à cookies gardé d'une itération à l'autre). ---
const jar = new http.CookieJar();
let primed = false;
let n = 0;
const decode = (s) => s.replace(/&quot;/g, '"').replace(/&#39;|&#x27;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
const attr = (tag, name) => {
  const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`));
  return m ? decode(m[1]) : null;
};

/** Lit la page de la ville, puis envoie son formulaire de proposition. Rend [lecture, envoi] ou null. */
function propose(phase) {
  const city = pick(P.villes_ecriture);
  const page = http.get(`${BASE_URL}/cities/${city}?tab=corrections`, { jar, redirects: 0, responseType: 'text', tags: { name: `${SCENARIO}-lecture` } });
  if (page.status !== 200) return [page, null];
  const m = page.body.match(/<form\b[^>]*data-testid="correction-form"[^>]*>([\s\S]*?)<\/form>/);
  if (!m) abort(`W1 : pas de formulaire correction-form sur /cities/${city}`);
  const start = m[0].slice(0, m[0].indexOf('>') + 1);
  const action = attr(start, 'action');
  const body = {};
  for (const x of m[1].matchAll(/<input\b[^>]*type="hidden"[^>]*>/g)) {
    const k = attr(x[0], 'name');
    if (k) body[k] = attr(x[0], 'value') ?? '';
  }
  // Premier envoi d'un navigateur chez Lingot : adresse du compte anonyme tirée au hasard (module JS de la livraison).
  if ('email' in body) body.email = `k6-${WRITE_SEQ}-${__VU}-${n}-${Math.floor(Math.random() * 1e9)}@anon.invalid`;
  n++;
  body.field = 'population';
  body.value = String(100000 + ((__VU * 7919 + n) % 900000));
  body.comment = `Mesure ${WRITE_SEQ}.${phase}.${__VU}.${n} : chiffre du dernier recensement.`;
  const url = action.startsWith('http') ? action : `${BASE_URL}${action}`;
  const res = http.post(url, body, { jar, redirects: 0, headers: { Origin: BASE_URL, 'Sec-Fetch-Site': 'same-origin' }, tags: { name: SCENARIO } });
  return [page, res];
}

function hit() {
  switch (SCENARIO) {
    case 'H1':
      return get('/');
    case 'C1':
      return get('/cities');
    case 'C2':
      return get(mid('-population'));
    case 'C3':
      return get(mid('population'));
    case 'C4':
      return get(mid('name'));
    case 'C5':
      return get(mid('-name'));
    case 'C6':
      return get(`/cities?country=${P.grand_pays}`);
    case 'C7':
      return get(`/cities?country=${P.grand_pays}&page=${P.page_milieu_grand_pays}`);
    case 'Q1':
      return get(`/cities?q=${encodeURIComponent(P.recherche.rare)}`);
    case 'Q2':
      return get(`/cities?q=${encodeURIComponent(P.recherche.frequent)}`);
    case 'V1':
      return get(`/cities/${pick(P.villes)}`);
    case 'V2':
      return get(`/cities/${pick(P.villes)}?tab=figures`);
    case 'P1':
      return get(`/countries/${P.grand_pays}`);
    case 'P2':
      return get(`/countries/${P.petit_pays}`);
    case 'S1':
      return get(`/api/cities/suggest?q=${encodeURIComponent(P.suggestion.courant)}`);
    case 'S2':
      return get(`/api/cities/suggest?q=${encodeURIComponent(P.suggestion.rare)}`);
    case 'A1':
      return get('/api/cities');
    case 'E1':
      return get('/cities/export.csv');
    default:
      throw new Error(SCENARIO);
  }
}

export function setup() {
  const res = http.get(`${BASE_URL}/`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) abort(`cible injoignable : ${BASE_URL} (${res.error})`);
}

export function warmup() {
  if (SCENARIO === 'W1') {
    propose(0);
    primed = true;
  } else hit();
}

export function measure() {
  if (SCENARIO !== 'W1') {
    record(hit(), 200);
    return;
  }
  // Premier envoi de ce navigateur (création de son identité) : non compté.
  if (!primed) {
    propose(1);
    primed = true;
  }
  const [page, res] = propose(1);
  if (!res) {
    record(page, 200); // lecture refusée : compte comme une erreur de l'envoi
    return;
  }
  lecture.add(page.timings.duration);
  record(res, 303);
}

export const handleSummary = summary;
