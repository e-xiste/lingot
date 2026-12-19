// Scénarios de charge de la démo Todo (contrat : docs/04-todo-cahier-des-charges.md).
// Copie adaptée de acceptance/tools/load/scenarios.js (POC du 5 décembre 2026) : mêmes requêtes,
// même tirage des sessions et des listes ; phases et résumé par le harnais commun.
//
//   P1 tableau de bord          GET /                                     session
//   P2 page d'une liste         GET /lists/{id}                           session (une de ses listes)
//   P3 liste filtrée            GET /lists/{id}?done=false&tag_id={t}     session
//   P4 aujourd'hui              GET /today                                session
//   P5 tâche                    GET /tasks/{id}                           session (une de ses tâches)
//   A1 API, listes              GET /api/lists                            jeton
//   A2 API, tâches d'une liste  GET /api/lists/{id}/tasks                 jeton
//   A3 API, création            POST /api/lists/{id}/tasks                jeton
//   M1 mélange                  80 % de P1 à P5 (à parts égales), 20 % de A3
//
// Les redirections ne sont pas suivies : une session perdue (renvoi vers /login) compte comme
// une erreur. Les titres créés portent WRITE_SEQ, la phase, l'utilisateur virtuel et l'itération :
// jamais deux fois le même titre depuis l'import.
import http from 'k6/http';
import exec from 'k6/execution';
import { BASE_URL, SCENARIO, WRITE_SEQ, makeOptions, record, pick, abort, summary } from '../../lib/k6-harnais.js';

const KINDS = ['P1', 'P2', 'P3', 'P4', 'P5', 'A1', 'A2', 'A3', 'M1'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par lib/sessions.mjs');
const sessions = JSON.parse(open(__ENV.SESSIONS)).sessions.filter((s) => s.role === 'user');
if (!sessions.length) throw new Error('aucune session dans SESSIONS');

export const options = makeOptions();

const READS = ['P1', 'P2', 'P3', 'P4', 'P5'];

function hit(kind, phase) {
  const s = pick(sessions);
  const list = pick(s.lists);
  const page = { cookies: s.cookies, redirects: 0, tags: { name: kind } };
  const api = {
    headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json', 'Content-Type': 'application/json' },
    redirects: 0,
    tags: { name: kind },
  };
  switch (kind) {
    case 'P1':
      return [http.get(`${BASE_URL}/`, page), 200];
    case 'P2':
      return [http.get(`${BASE_URL}/lists/${list.id}`, page), 200];
    case 'P3':
      return [http.get(`${BASE_URL}/lists/${list.id}?done=false&tag_id=${pick(list.tags)}`, page), 200];
    case 'P4':
      return [http.get(`${BASE_URL}/today`, page), 200];
    case 'P5':
      return [http.get(`${BASE_URL}/tasks/${pick(list.tasks)}`, page), 200];
    case 'A1':
      return [http.get(`${BASE_URL}/api/lists`, api), 200];
    case 'A2':
      return [http.get(`${BASE_URL}/api/lists/${list.id}/tasks`, api), 200];
    case 'A3': {
      const body = JSON.stringify({ title: `charge ${WRITE_SEQ}-${phase}-${exec.vu.idInTest}-${exec.vu.iterationInScenario}`, priority: 'normal' });
      return [http.post(`${BASE_URL}/api/lists/${list.id}/tasks`, body, api), 201];
    }
    default:
      throw new Error(kind);
  }
}

const kindNow = () => (SCENARIO !== 'M1' ? SCENARIO : Math.random() < 0.2 ? 'A3' : pick(READS));

export function setup() {
  const res = http.get(`${BASE_URL}/login`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) abort(`cible injoignable : ${BASE_URL} (${res.error})`);
}

export function warmup() {
  hit(kindNow(), 0);
}

export function measure() {
  const [res, expected] = hit(kindNow(), 1);
  record(res, expected);
}

export const handleSummary = summary;
