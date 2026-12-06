import { expect } from '@playwright/test';
import { BASE_URL, TEST_TOKEN, iso } from './env';

/**
 * Client des points d'accès de test (annexe C) : horloge, boîte d'envoi, tâche planifiée.
 * Ils ne demandent ni session ni jeton CSRF, seulement l'en-tête X-Test-Token.
 */

export type Clock = { now: string; fixed: boolean };

export type Mail = {
  id: number;
  kind: 'booking_created' | 'booking_confirmed' | 'booking_cancelled' | 'booking_reminder' | 'password_reset';
  to: string;
  booking_id: number | null;
  subject: string;
  body: string;
  sent_at: string;
};

export type JobResult = { expired: number; reminded: number };

/** Appel brut : `token` indéfini envoie le bon jeton, `null` n'envoie pas l'en-tête. */
export async function testCall(
  method: string,
  path: string,
  opts: { token?: string | null; body?: unknown } = {},
): Promise<Response> {
  const headers: Record<string, string> = { Accept: 'application/json' };
  const token = opts.token === undefined ? TEST_TOKEN : opts.token;
  if (token !== null) headers['X-Test-Token'] = token;
  if (opts.body !== undefined) headers['Content-Type'] = 'application/json';
  return fetch(`${BASE_URL}${path}`, {
    method,
    headers,
    body: opts.body === undefined ? undefined : JSON.stringify(opts.body),
    redirect: 'manual',
    signal: AbortSignal.timeout(30_000),
  });
}

async function ok<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await testCall(method, path, { body });
  expect(res.status, `${method} ${path} (X-Test-Token = variable TEST_TOKEN)`).toBe(200);
  return (await res.json()) as T;
}

/** Fixe l'horloge à un instant (chaîne ou millisecondes), ou la rend réelle avec `null`. */
export async function setClock(now: string | number | null): Promise<Clock> {
  const value = typeof now === 'number' ? iso(now) : now;
  return ok<Clock>('PUT', '/_test/clock', { now: value });
}

export function getClock(): Promise<Clock> {
  return ok<Clock>('GET', '/_test/clock');
}

/** Tous les e-mails de la boîte d'envoi, dans l'ordre d'envoi. */
export async function outbox(): Promise<Mail[]> {
  const json = await ok<{ rows: Mail[] }>('GET', '/_test/outbox');
  expect(Array.isArray(json.rows), 'GET /_test/outbox : {"rows": [...]}').toBe(true);
  return json.rows;
}

/** Vide la boîte d'envoi et rend le nombre d'e-mails supprimés. */
export async function clearOutbox(): Promise<number> {
  return (await ok<{ deleted: number }>('DELETE', '/_test/outbox')).deleted;
}

/** Une exécution complète de la tâche planifiée, avec l'horloge courante. */
export function runJobs(): Promise<JobResult> {
  return ok<JobResult>('POST', '/_test/jobs/run');
}

/**
 * Épuise tout ce que la tâche planifiée aurait à faire aux instants donnés (réservations du jeu
 * ou d'autres tests) : une exécution suivante à l'un de ces instants ne traite plus que ce
 * que le test crée ensuite. L'horloge reste au dernier instant.
 */
export async function settleJobs(...instants: number[]): Promise<void> {
  for (const t of instants) {
    await setClock(t);
    await runJobs();
  }
}
