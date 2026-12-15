// Scénarios de charge de la démo Réservations (contrat : docs/09-reservations-cahier-des-charges.md).
// Les mêmes requêtes, comptes et paramètres pour toutes les livraisons.
//
//   P1 page publique                  GET /                                  anonyme
//   P2 liste du client                GET /bookings                          client
//   P3 détail d'une réservation       GET /bookings/{id}                     client (une des siennes)
//   P4 créneaux d'une prestation      GET /services/{id}/slots?date&staff_id client
//   P5 liste du personnel, filtrée    GET /staff/bookings?status=…           staff
//   P6 recherche, terme fréquent      GET /staff/bookings?q=<nom fréquent>   staff
//   P7 recherche, aucun résultat      GET /staff/bookings?q=<terme absent>   staff
//   P8 chiffre d'affaires sur un an   GET /admin/stats?from&to               admin
//   A1 API, lecture du client         GET /api/bookings                      jeton client
//   A2 API, lecture du personnel      GET /api/bookings                      jeton staff
//   A3 API, création                  POST /api/bookings                     jeton client
//
// Horloge : chaque exécution la fixe d'abord (annexe C.1). Lectures : date de référence du jeu.
// A3 : chaque création vise un créneau distinct (membre du personnel, jour, quart d'heure), dans
// une plage de jours vide, après la fin du jeu, propre à l'exécution et à la phase (échauffement,
// mesure). Les créneaux se prennent jour après jour, répartis sur tout le personnel ; comme on ne
// réserve qu'à 60 jours, l'horloge avance de 30 jours chaque fois que 30 jours de plus sont
// remplis (les requêtes en vol restent dans la fenêtre des deux horloges). Aucun conflit.
import http from 'k6/http';
import exec from 'k6/execution';
import { BASE_URL, SCENARIO, WRITE_SEQ, makeOptions, record, pick, abort, summary } from '../../lib/k6-harnais.js';

const KINDS = ['P1', 'P2', 'P3', 'P4', 'P5', 'P6', 'P7', 'P8', 'A1', 'A2', 'A3'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par lib/sessions.mjs');
const data = JSON.parse(open(__ENV.SESSIONS));
const P = data.params;
const clients = data.sessions.filter((s) => s.role === 'client');
const staff = data.sessions.filter((s) => s.role === 'staff');
const admins = data.sessions.filter((s) => s.role === 'admin');
if (!clients.length || !staff.length || !admins.length) throw new Error('il faut des sessions client, staff et admin');

const WRITE = SCENARIO === 'A3';
export const options = makeOptions({ pivot: WRITE });

const DAY = 86400;
const WINDOW_DAYS = 61; // aujourd'hui et les 60 jours suivants (section 3.4)
const SLOTS_PER_DAY = Math.floor(540 / P.write_service.duration_min);
const PER_DAY = P.staff_ids.length * SLOTS_PER_DAY; // créations par jour d'agenda
const SPAN_DAYS = 150; // jours réservés à une phase d'une exécution
const STEP_DAYS = 30; // avance de l'horloge
const LEAD_DAYS = 5; // l'horloge reste 5 jours derrière le jour en cours de remplissage
const iso = (t) => new Date(t * 1000).toISOString().replace('.000Z', 'Z');
/** Premier jour (00:00 UTC) de la plage d'une phase : 0 à l'échauffement, 1 à la mesure. */
const spanStart = (phase) => P.write_base_epoch + (2 * WRITE_SEQ + phase) * SPAN_DAYS * DAY;

function setClock(now) {
  const res = http.put(`${BASE_URL}/_test/clock`, JSON.stringify({ now }), {
    headers: { 'X-Test-Token': __ENV.TEST_TOKEN || '', 'Content-Type': 'application/json' },
    responseType: 'text',
  });
  if (res.status !== 200) abort(`horloge : PUT /_test/clock a répondu ${res.status} (TEST_TOKEN ?)`);
}

const jsonApi = (s) => ({
  headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json', 'Content-Type': 'application/json' },
  redirects: 0,
  tags: { name: SCENARIO },
});
const page = (s) => ({ cookies: s ? s.cookies : {}, redirects: 0, tags: { name: SCENARIO } });

// Rend [réponse, statut attendu]. `phase` : 0 à l'échauffement, 1 à la mesure (fenêtre d'écriture).
function hit(phase) {
  switch (SCENARIO) {
    case 'P1':
      return [http.get(`${BASE_URL}/`, page(null)), 200];
    case 'P2':
      return [http.get(`${BASE_URL}/bookings`, page(pick(clients))), 200];
    case 'P3': {
      const s = pick(clients);
      return [http.get(`${BASE_URL}/bookings/${pick(s.bookings)}`, page(s)), 200];
    }
    case 'P4': {
      const day = iso(P.ref_day_epoch + Math.floor(Math.random() * WINDOW_DAYS) * DAY).slice(0, 10);
      return [http.get(`${BASE_URL}/services/${pick(P.active_service_ids)}/slots?date=${day}&staff_id=${pick(P.staff_ids)}`, page(pick(clients))), 200];
    }
    case 'P5':
      return [http.get(`${BASE_URL}/staff/bookings?status=${pick(P.statuses)}`, page(pick(staff))), 200];
    case 'P6':
      return [http.get(`${BASE_URL}/staff/bookings?q=${encodeURIComponent(P.q_frequent)}`, page(pick(staff))), 200];
    case 'P7':
      return [http.get(`${BASE_URL}/staff/bookings?q=${encodeURIComponent(P.q_none)}`, page(pick(staff))), 200];
    case 'P8':
      return [http.get(`${BASE_URL}/admin/stats?from=${P.stats_from}&to=${P.stats_to}`, page(pick(admins))), 200];
    case 'A1':
      return [http.get(`${BASE_URL}/api/bookings`, jsonApi(pick(clients))), 200];
    case 'A2':
      return [http.get(`${BASE_URL}/api/bookings`, jsonApi(pick(staff))), 200];
    case 'A3': {
      // Numéro d'itération unique dans le scénario : un créneau par création.
      const n = exec.scenario.iterationInTest;
      const day = Math.floor(n / PER_DAY);
      if (day >= SPAN_DAYS) abort(`A3 : plage épuisée (${SPAN_DAYS * PER_DAY} créneaux) ; réduire la durée`);
      // Premier créneau d'un jour : toutes les 30 journées remplies, l'horloge avance de 30 jours.
      if (n % PER_DAY === 0 && day > LEAD_DAYS && (day - LEAD_DAYS) % STEP_DAYS === 0) setClock(iso(spanStart(phase) + (day - LEAD_DAYS) * DAY));
      const q = Math.floor(n / P.staff_ids.length);
      const start = spanStart(phase) + day * DAY + 9 * 3600 + (q % SLOTS_PER_DAY) * P.write_service.duration_min * 60;
      const body = JSON.stringify({ service_id: P.write_service.id, staff_id: P.staff_ids[n % P.staff_ids.length], start: iso(start) });
      return [http.post(`${BASE_URL}/api/bookings`, body, jsonApi(pick(clients))), 201];
    }
    default:
      throw new Error(SCENARIO);
  }
}

export function setup() {
  const res = http.get(`${BASE_URL}/login`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) abort(`cible injoignable : ${BASE_URL} (${res.error})`);
  setClock(WRITE ? iso(spanStart(0)) : P.ref);
}

export function warmup() {
  hit(0);
}

export function pivot() {
  setClock(iso(spanStart(1)));
}

export function measure() {
  const [res, expected] = hit(1);
  record(res, expected);
}

export function teardown() {
  if (WRITE) setClock(P.ref);
}

export const handleSummary = summary;
