// Harnais k6 commun à toutes les démos : phases, métriques, résumé.
//
// Copie adaptée de acceptance/tools/load/scenarios.js (protocole du POC d'origine) : un
// utilisateur virtuel tient une connexion, VUS est le niveau de concurrence, seule la phase de
// mesure alimente les métriques m_* (l'échauffement ne compte pas), les redirections ne sont pas
// suivies. Ajouts : 95e centile, et un « pivot » facultatif entre l'échauffement et la mesure
// (une démo s'en sert pour donner des créneaux neufs à un scénario d'écriture).
//
// Un fichier de scénarios d'une démo importe ce module et réexporte options, setup, warmup,
// measure, pivot et handleSummary (voir demos/reservations/scenarios.js).
import exec from 'k6/execution';
import { Counter, Rate, Trend } from 'k6/metrics';

export const BASE_URL = (__ENV.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');
export const SCENARIO = __ENV.SCENARIO || '';
export const VUS = Number(__ENV.VUS || 1);
export const WARMUP_S = Number(__ENV.WARMUP_S === undefined ? 20 : __ENV.WARMUP_S);
export const DURATION_S = Number(__ENV.DURATION_S || 40);
/** Numéro de l'exécution parmi celles des scénarios d'écriture, unique depuis le dernier import. */
export const WRITE_SEQ = Number(__ENV.WRITE_SEQ || 0);

const latency = new Trend('m_latency', true);
const errors = new Rate('m_errors');
const requests = new Counter('m_requests');

export const pick = (xs) => xs[Math.floor(Math.random() * xs.length)];

/** Options k6. `pivot` : une itération d'un utilisateur, une seconde avant la mesure ; l'échauffement finit une seconde plus tôt encore. */
export function makeOptions({ pivot = false } = {}) {
  const scenarios = {
    measure: { executor: 'constant-vus', vus: VUS, duration: `${DURATION_S}s`, startTime: `${WARMUP_S}s`, exec: 'measure', gracefulStop: '5s' },
  };
  const warm = pivot ? WARMUP_S - 2 : WARMUP_S;
  if (warm > 0) scenarios.warmup = { executor: 'constant-vus', vus: VUS, duration: `${warm}s`, exec: 'warmup', gracefulStop: pivot ? '1s' : '0s' };
  if (pivot) {
    if (WARMUP_S < 3) throw new Error('un scénario à pivot demande au moins 3 s d\'échauffement');
    scenarios.pivot = { executor: 'per-vu-iterations', vus: 1, iterations: 1, startTime: `${WARMUP_S - 1}s`, exec: 'pivot', maxDuration: '1s', gracefulStop: '0s' };
  }
  return {
    scenarios,
    discardResponseBodies: true,
    summaryTrendStats: ['min', 'med', 'avg', 'p(95)', 'p(99)', 'max'],
    setupTimeout: '30s',
  };
}

/** Enregistre une réponse de la phase de mesure. */
export function record(res, expected) {
  latency.add(res.timings.duration);
  errors.add(res.status !== expected);
  requests.add(1);
}

export function abort(message) {
  exec.test.abort(message);
}

export function summary(data) {
  const m = data.metrics;
  const lat = m.m_latency ? m.m_latency.values : null;
  const count = m.m_requests ? m.m_requests.values.count : 0;
  const result = {
    scenario: SCENARIO,
    vus: VUS,
    warmup_s: WARMUP_S,
    duration_s: DURATION_S,
    requests: count,
    throughput_rps: count / DURATION_S,
    error_rate_pct: m.m_errors ? m.m_errors.values.rate * 100 : null,
    latency_ms: lat ? { min: lat.min, med: lat.med, avg: lat.avg, p95: lat['p(95)'], p99: lat['p(99)'], max: lat.max } : null,
  };
  const out = { stdout: `${JSON.stringify(result)}\n` };
  if (__ENV.SUMMARY_OUT) out[__ENV.SUMMARY_OUT] = JSON.stringify(result);
  return out;
}
