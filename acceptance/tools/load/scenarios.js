// Scénarios de charge k6 : P1 à P5 (pages), A1 à A3 (API), M1 (mélange).
//
//   k6 run -e BASE_URL=... -e SESSIONS=/chemin/sessions.json -e SCENARIO=P1 -e VUS=16 \
//          -e WARMUP_S=30 -e DURATION_S=60 -e SUMMARY_OUT=/chemin/resultat.json scenarios.js
//
// Les sessions (cookies) et les jetons sont préparés avant, par sessions.mjs. Un utilisateur
// virtuel tient une connexion : VUS est le niveau de concurrence. Seule la phase de mesure
// alimente les métriques m_* ; l'échauffement ne compte pas.
import http from 'k6/http';
import exec from 'k6/execution';
import { Counter, Rate, Trend } from 'k6/metrics';

const BASE_URL = (__ENV.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');
const SCENARIO = __ENV.SCENARIO || 'P1';
const VUS = Number(__ENV.VUS || 1);
const WARMUP_S = Number(__ENV.WARMUP_S === undefined ? 30 : __ENV.WARMUP_S);
const DURATION_S = Number(__ENV.DURATION_S || 60);
const KINDS = ['P1', 'P2', 'P3', 'P4', 'P5', 'A1', 'A2', 'A3', 'M1'];
if (!KINDS.includes(SCENARIO)) throw new Error(`SCENARIO inconnu : ${SCENARIO} (attendu : ${KINDS.join(', ')})`);
if (!__ENV.SESSIONS) throw new Error('SESSIONS manquant : chemin du fichier écrit par sessions.mjs');
const sessions = JSON.parse(open(__ENV.SESSIONS)).sessions;
if (!sessions || sessions.length === 0) throw new Error('aucune session dans SESSIONS');

const latency = new Trend('m_latency', true);
const errors = new Rate('m_errors');
const requests = new Counter('m_requests');

const scenarios = {
  measure: {
    executor: 'constant-vus',
    vus: VUS,
    duration: `${DURATION_S}s`,
    startTime: `${WARMUP_S}s`,
    exec: 'measure',
    gracefulStop: '5s',
  },
};
if (WARMUP_S > 0) {
  scenarios.warmup = { executor: 'constant-vus', vus: VUS, duration: `${WARMUP_S}s`, exec: 'warmup', gracefulStop: '0s' };
}

export const options = {
  scenarios,
  discardResponseBodies: true,
  summaryTrendStats: ['min', 'med', 'avg', 'p(95)', 'p(99)', 'max'],
  setupTimeout: '30s',
};

const pick = (xs) => xs[Math.floor(Math.random() * xs.length)];
const READS = ['P1', 'P2', 'P3', 'P4', 'P5'];

// Rend [réponse, statut attendu]. Les redirections ne sont pas suivies : une session perdue
// (renvoi vers /login) compte comme une erreur, pas comme une page servie.
function hit(kind) {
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
      const body = JSON.stringify({ title: `charge ${exec.vu.idInTest}-${exec.vu.iterationInScenario}`, priority: 'normal' });
      return [http.post(`${BASE_URL}/api/lists/${list.id}/tasks`, body, api), 201];
    }
    default:
      throw new Error(kind);
  }
}

// M1 : 80 % de lectures P1 à P5 (à parts égales), 20 % de créations A3.
const kindNow = () => (SCENARIO !== 'M1' ? SCENARIO : Math.random() < 0.2 ? 'A3' : pick(READS));

export function setup() {
  const res = http.get(`${BASE_URL}/login`, { timeout: '5s', redirects: 0 });
  if (res.status === 0) exec.test.abort(`cible injoignable : ${BASE_URL} (${res.error})`);
}

export function warmup() {
  hit(kindNow());
}

export function measure() {
  const [res, expected] = hit(kindNow());
  latency.add(res.timings.duration);
  errors.add(res.status !== expected);
  requests.add(1);
}

export function handleSummary(data) {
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
