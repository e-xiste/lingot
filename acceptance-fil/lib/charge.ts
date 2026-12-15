import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { BASE_URL, SUITE_DIR } from './env';

/** Charge en boucle fermée : chaque connexion envoie sa requête suivante dès la réponse reçue. */
export type Shot = { method?: string; path: string; headers?: Record<string, string>; body?: string; status: number };
export type Measure = { requetes: number; par_seconde: number; p50: number; p95: number; p99: number; max: number; erreurs: number; exemple_erreur?: string };

const target = new URL(BASE_URL);

export async function charge(connections: number, seconds: number, next: (connection: number, n: number) => Shot, stop?: () => boolean): Promise<Measure> {
  const agent = new http.Agent({ keepAlive: true, maxSockets: connections });
  const warm = performance.now() + Math.min(3_000, seconds * 300);
  const end = warm + seconds * 1000;
  const times: number[] = [];
  let errors = 0;
  let sample: string | undefined;
  const one = (s: Shot) =>
    new Promise<void>((resolve) => {
      const t0 = performance.now();
      const fail = (why: string) => {
        errors++;
        sample ??= `${s.method ?? 'GET'} ${s.path} : ${why}`;
        resolve();
      };
      const req = http.request({
        agent, host: target.hostname, port: target.port || 80, method: s.method ?? 'GET', path: s.path,
        headers: { ...s.headers, ...(s.body ? { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(s.body) } : {}) },
      }, (res) => {
        res.resume();
        res.on('error', (e) => fail(e.message));
        res.on('end', () => {
          if (res.statusCode !== s.status) return fail(`statut ${res.statusCode}`);
          if (t0 >= warm) times.push(performance.now() - t0);
          resolve();
        });
      });
      req.setTimeout(30_000, () => req.destroy(new Error('30 s sans réponse')));
      req.on('error', (e) => fail(e.message));
      req.end(s.body);
    });
  await Promise.all(Array.from({ length: connections }, async (_, c) => {
    for (let n = 0; performance.now() < end && !stop?.(); n++) await one(next(c, n));
  }));
  agent.destroy();
  times.sort((a, b) => a - b);
  const q = (p: number) => Number((times[Math.min(times.length - 1, Math.ceil(p * times.length) - 1)] ?? NaN).toFixed(1));
  const elapsed = Math.max(0.001, (Math.min(performance.now(), end) - warm) / 1000);
  return {
    requetes: times.length, par_seconde: Math.round(times.length / elapsed), p50: q(0.5), p95: q(0.95), p99: q(0.99), max: q(1), erreurs: errors,
    ...(sample ? { exemple_erreur: sample } : {}),
  };
}

const FILE = path.join(SUITE_DIR, 'report-volume-mesures.json');
export function consigner(name: string, measure: Record<string, unknown>): void {
  const all = fs.existsSync(FILE) ? JSON.parse(fs.readFileSync(FILE, 'utf8')) : {};
  all[name] = { date: new Date().toISOString(), ...measure };
  fs.writeFileSync(FILE, JSON.stringify(all, null, 2) + '\n');
  process.stderr.write(`[mesure] ${name} ${JSON.stringify(measure)}\n`);
}
