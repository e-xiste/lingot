// Scénarios de charge de la démo Notes (contrat : docs/12-notes-cahier-des-charges.md).
// Les mêmes requêtes, comptes et paramètres pour toutes les livraisons.
//
//   P1 mes carnets                    GET /                            membre du carnet 1
//   P2 grand carnet, première page    GET /notebooks/1                 membre
//   P3 carnet ordinaire               GET /notebooks/{id}              son owner (compte ordinaire)
//   P4 page d'une note                GET /notes/{id}                  membre, note du carnet 1
//   P5 historique                     GET /notes/{id}/history          compte ordinaire, note à 26 versions
//   P6 rappels                        GET /reminders                   membre
//   A1 API, notes d'un carnet         GET /api/notebooks/1/notes       jeton membre
//   R1..R3 API, recherche             GET /api/search?q=               jeton membre : rare, fréquent, deux mots
//   R4..R6 API, recherche             GET /api/search?q=               jeton ordinaire : idem
//   W1 API, création                  POST /api/notebooks/{id}/notes   jeton ordinaire, son carnet
//   W2 API, modification              PUT /api/notes/{id}              jeton ordinaire, une note par client
//   W3 API, création, grand carnet    POST /api/notebooks/1/notes      jeton membre (editor)
import http from 'k6/http';
import exec from 'k6/execution';
import { BASE_URL, SCENARIO, WRITE_SEQ, makeOptions, record, pick, abort, summary } from '../../lib/k6-harnais.js';

const KINDS = ['P1', 'P2', 'P3', 'P4', 'P5', 'P6', 'A1', 'R1', 'R2', 'R3', 'R4', 'R5', 'R6', 'W1', 'W2', 'W3'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par lib/sessions.mjs');
const data = JSON.parse(open(__ENV.SESSIONS));
const P = data.params;
const membres = data.sessions.filter((s) => s.role === 'membre');
const ordinaires = data.sessions.filter((s) => s.role === 'ordinaire');
if (!membres.length || !ordinaires.length) throw new Error('il faut des sessions membre et ordinaire');
// W2 : une note par client virtuel et par phase. k6 reprend les mêmes clients (numéros 1 à VUS) pour la
// mesure ; une modification de l'échauffement interrompue peut encore s'appliquer au début de la mesure :
// l'échauffement modifie donc la première note de chaque compte ordinaire, la mesure la seconde.
if (Number(__ENV.VUS || 1) > ordinaires.length && SCENARIO === 'W2') throw new Error(`W2 : ${__ENV.VUS} clients pour ${ordinaires.length} comptes ordinaires`);

export const options = makeOptions();

const page = (s) => ({ cookies: s ? s.cookies : {}, redirects: 0, tags: { name: SCENARIO } });
const api = (s, extra = {}) => ({
  headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json', ...(extra.json ? { 'Content-Type': 'application/json' } : {}) },
  redirects: 0,
  tags: { name: SCENARIO },
  ...(extra.text ? { responseType: 'text' } : {}),
});
const search = (s, q) => http.get(`${BASE_URL}/api/search?q=${encodeURIComponent(q)}`, api(s));

// Texte d'une note créée : 400 caractères environ, comme la moyenne du jeu.
const TEXTE =
  'Point sur le dossier de la semaine : relire le contrat, préparer la réunion du jeudi avec l\'équipe, ' +
  'appeler le fournisseur pour la livraison en retard et noter les questions ouvertes. Penser au budget ' +
  'du trimestre, à la facture du mois dernier et au planning des congés. Envoyer le compte rendu avant ' +
  'vendredi midi, puis ranger les pièces dans le carnet partagé pour que chacun retrouve tout.';

const versions = {}; // W2 : note -> version courante connue de ce client

function modify(phase) {
  const s = ordinaires[(exec.vu.idInTest - 1) % ordinaires.length];
  const id = s.edit[phase];
  const key = id;
  if (versions[key] === undefined) {
    // Lecture de la version courante, une fois par client et par tir : non comptée.
    const g = http.get(`${BASE_URL}/api/notes/${id}`, api(s, { text: true }));
    if (g.status !== 200) abort(`W2 : GET /api/notes/${id} a répondu ${g.status}`);
    const n = JSON.parse(g.body);
    versions[key] = { version: n.version, title: n.title };
  }
  const v = versions[key];
  const res = http.put(
    `${BASE_URL}/api/notes/${id}`,
    JSON.stringify({ title: v.title, body: `Modifiée ${WRITE_SEQ}.${phase}.${exec.scenario.iterationInTest}. ${TEXTE}`, version: v.version }),
    api(s, { json: true, text: true }),
  );
  if (res.status === 200) {
    try {
      v.version = JSON.parse(res.body).version;
    } catch {
      delete versions[key];
    }
  } else delete versions[key]; // conflit ou erreur : relire au prochain tour
  return [res, 200];
}

// Rend [réponse, statut attendu]. `phase` : 0 à l'échauffement, 1 à la mesure.
function hit(phase) {
  const q = P.recherche;
  switch (SCENARIO) {
    case 'P1':
      return [http.get(`${BASE_URL}/`, page(pick(membres))), 200];
    case 'P2':
      return [http.get(`${BASE_URL}/notebooks/${P.grand}`, page(pick(membres))), 200];
    case 'P3': {
      const s = pick(ordinaires);
      return [http.get(`${BASE_URL}/notebooks/${s.carnet}`, page(s)), 200];
    }
    case 'P4':
      return [http.get(`${BASE_URL}/notes/${pick(P.notes_grand)}`, page(pick(membres))), 200];
    case 'P5': {
      const s = pick(ordinaires);
      return [http.get(`${BASE_URL}/notes/${s.historique}/history`, page(s)), 200];
    }
    case 'P6':
      return [http.get(`${BASE_URL}/reminders`, page(pick(membres))), 200];
    case 'A1':
      return [http.get(`${BASE_URL}/api/notebooks/${P.grand}/notes`, api(pick(membres))), 200];
    case 'R1':
      return [search(pick(membres), q.rare), 200];
    case 'R2':
      return [search(pick(membres), q.frequent), 200];
    case 'R3':
      return [search(pick(membres), q.deux), 200];
    case 'R4':
      return [search(pick(ordinaires), q.rare), 200];
    case 'R5':
      return [search(pick(ordinaires), q.frequent), 200];
    case 'R6':
      return [search(pick(ordinaires), q.deux), 200];
    case 'W1': {
      const s = pick(ordinaires);
      const body = JSON.stringify({ title: `Mesure ${WRITE_SEQ}.${phase}.${exec.scenario.iterationInTest}`, body: TEXTE });
      return [http.post(`${BASE_URL}/api/notebooks/${s.carnet}/notes`, body, api(s, { json: true })), 201];
    }
    case 'W2':
      return modify(phase);
    case 'W3': {
      const body = JSON.stringify({ title: `Mesure ${WRITE_SEQ}.${phase}.${exec.scenario.iterationInTest}`, body: TEXTE });
      return [http.post(`${BASE_URL}/api/notebooks/${P.grand}/notes`, body, api(pick(membres), { json: true })), 201];
    }
    default:
      throw new Error(SCENARIO);
  }
}

export function setup() {
  const res = http.get(`${BASE_URL}/login`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) abort(`cible injoignable : ${BASE_URL} (${res.error})`);
}

export function warmup() {
  hit(0);
}

export function measure() {
  const [res, expected] = hit(1);
  record(res, expected);
}

export const handleSummary = summary;
