// Scénarios de charge de la démo Fil (contrat : docs/11-fil-cahier-des-charges.md).
// Les mêmes requêtes, comptes et paramètres pour toutes les livraisons.
//
//   P1 profil public                 GET /u/{handle}                 anonyme
//   P2 fil d'accueil                 GET /                           lecteur (suit 40 comptes)
//   P3 page d'un message             GET /p/{id}                     lecteur (message aux réponses nombreuses)
//   P4 notifications                 GET /notifications              auteur (40 notifications préparées)
//   P5 recherche de comptes          GET /search?q=<3 caractères>    lecteur
//   A1 API, fil                      GET /api/feed                   jeton lecteur
//   A2 API, publication              POST /api/posts                 jeton auteur (≈ 20 abonnés)
//   A3 API, « j'aime »               PUT /api/posts/{id}/like        jeton lecteur, couple neuf à chaque fois
//   V1 API, publication de la vedette POST /api/posts                jeton vedette (50 000 abonnés), une à la fois,
//                                                                    puis attente du message dans le fil de 4 abonnés
import http from 'k6/http';
import exec from 'k6/execution';
import { sleep } from 'k6';
import { Trend } from 'k6/metrics';
import { BASE_URL, SCENARIO, WRITE_SEQ, makeOptions, record, recordFailure, pick, abort, summary } from '../../lib/k6-harnais.js';

const KINDS = ['P1', 'P2', 'P3', 'P4', 'P5', 'A1', 'A2', 'A3', 'V1'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par lib/sessions.mjs');
const data = JSON.parse(open(__ENV.SESSIONS));
const P = data.params;
const lecteurs = data.sessions.filter((s) => s.role === 'lecteur');
const auteurs = data.sessions.filter((s) => s.role === 'auteur');
const vedette = data.sessions.find((s) => s.role === 'vedette');
const abonnes = data.sessions.filter((s) => s.role === 'abonne');
if (!lecteurs.length || !auteurs.length || !vedette || !abonnes.length) throw new Error('il faut des sessions lecteur, auteur, vedette et abonne');

export const options = makeOptions();

const arrivee = new Trend('x_arrivee', true);
const ARRIVAL_TIMEOUT_MS = 120000;

const page = (s) => ({ cookies: s ? s.cookies : {}, redirects: 0, tags: { name: SCENARIO } });
const api = (s, extra = {}) => ({ headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json', ...(extra.headers || {}) }, redirects: 0, tags: { name: SCENARIO }, ...(extra.responseType ? { responseType: extra.responseType } : {}) });
const jsonPost = (s, body, responseType) => http.post(`${BASE_URL}/api/posts`, JSON.stringify({ body }), api(s, { headers: { 'Content-Type': 'application/json' }, responseType }));

/** Publie au nom de la vedette ; rend [réponse, identifiant du message ou null]. */
function publishStar(text) {
  const res = jsonPost(vedette, text, 'text');
  let id = null;
  try {
    id = res.status === 201 ? JSON.parse(res.body).id : null;
  } catch {}
  return [res, id];
}

/** Attend que le message soit dans le fil de chaque abonné observé ; rend le délai en ms, ou null. */
function waitArrival(id) {
  const t0 = Date.now();
  const pending = new Set(abonnes.map((_, i) => i));
  while (pending.size && Date.now() - t0 < ARRIVAL_TIMEOUT_MS) {
    for (const i of [...pending]) {
      const r = http.get(`${BASE_URL}/api/feed?limit=5`, api(abonnes[i], { responseType: 'text' }));
      if (r.status === 200) {
        let rows = [];
        try {
          rows = JSON.parse(r.body).rows || [];
        } catch {}
        if (rows.some((p) => p.id === id)) pending.delete(i);
      }
    }
    if (pending.size) sleep(0.1);
  }
  return pending.size ? null : Date.now() - t0;
}

// Rend [réponse, statut attendu]. `phase` : 0 à l'échauffement, 1 à la mesure.
function hit(phase) {
  switch (SCENARIO) {
    case 'P1':
      return [http.get(`${BASE_URL}/u/${pick(P.profils)}`, page(null)), 200];
    case 'P2':
      return [http.get(`${BASE_URL}/`, page(pick(lecteurs))), 200];
    case 'P3':
      return [http.get(`${BASE_URL}/p/${pick(P.messages)}`, page(pick(lecteurs))), 200];
    case 'P4':
      return [http.get(`${BASE_URL}/notifications`, page(pick(auteurs))), 200];
    case 'P5':
      return [http.get(`${BASE_URL}/search?q=${encodeURIComponent(pick(P.termes))}`, page(pick(lecteurs))), 200];
    case 'A1':
      return [http.get(`${BASE_URL}/api/feed`, api(pick(lecteurs))), 200];
    case 'A2': {
      const n = exec.scenario.iterationInTest;
      return [jsonPost(pick(auteurs), `Mesure ${WRITE_SEQ}.${phase}.${n} : un message ordinaire, publié par l'API.`), 201];
    }
    case 'A3': {
      // Couple (lecteur, message) neuf : lecteur n mod 64, message suivant dans la plage de la phase.
      const n = exec.scenario.iterationInTest;
      const k = Math.floor(n / lecteurs.length);
      if (k >= P.like_span) abort(`A3 : plage épuisée (${P.like_span * lecteurs.length} « j'aime ») ; réduire la durée`);
      const post = 1 + ((P.like_base + (2 * WRITE_SEQ + phase) * P.like_span + k) % P.max_post);
      return [http.put(`${BASE_URL}/api/posts/${post}/like`, null, api(lecteurs[n % lecteurs.length])), 200];
    }
    default:
      throw new Error(SCENARIO);
  }
}

export function setup() {
  const res = http.get(`${BASE_URL}/login`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) abort(`cible injoignable : ${BASE_URL} (${res.error})`);
  if (SCENARIO === 'V1') {
    // Itération d'essai, hors mesure : une publication et son arrivée.
    const [r, id] = publishStar(`Vedette ${WRITE_SEQ}, essai : bonjour à tous.`);
    if (!id) abort(`V1 : la publication d'essai a répondu ${r.status}`);
    if (waitArrival(id) === null) abort('V1 : la publication d\'essai n\'est pas arrivée dans les fils en 120 s');
  }
}

export function warmup() {
  hit(0);
}

export function measure() {
  if (SCENARIO === 'V1') {
    const [res, id] = publishStar(`Vedette ${WRITE_SEQ}.${exec.scenario.iterationInTest} : bonjour à tous.`);
    record(res, 201);
    if (!id) return;
    const ms = waitArrival(id);
    if (ms === null) recordFailure();
    else arrivee.add(ms);
    sleep(1);
    return;
  }
  const [res, expected] = hit(1);
  record(res, expected);
}

export const handleSummary = summary;
