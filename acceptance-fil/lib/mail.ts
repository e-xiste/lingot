import http from 'node:http';
import { expect } from '@playwright/test';
import { MAIL_CONTROL, sleep } from './env';

export type MailMode = 'ok' | 'fail' | 'hang' | 'stopped';
export type Attempt = {
  at: number; method: string; path: string; authorization: string | null; contentType: string | null;
  raw: string; body: { to?: unknown; template?: unknown; handle?: unknown } | null;
  outcome: 'accepted' | 'refused' | 'hung' | 'cut';
};

function control<T>(method: string, path: string, body?: unknown): Promise<T> {
  return new Promise((resolve, reject) => {
    const req = http.request({ socketPath: MAIL_CONTROL, method, path, agent: false }, (res) => {
      let raw = '';
      res.setEncoding('utf8');
      res.on('data', (c) => (raw += c));
      res.on('end', () => (res.statusCode === 200 ? resolve(JSON.parse(raw) as T) : reject(new Error(`bouchon : ${raw}`))));
    });
    req.on('error', reject);
    req.end(body === undefined ? undefined : JSON.stringify(body));
  });
}

/** Pilotage du bouchon du service e-mail (tools/bouchon-mail, lancé par global-setup). */
export const mail = {
  mode: (mode: MailMode) => control<unknown>('PUT', '/mode', { mode }),
  log: () => control<Attempt[]>('GET', '/log'),
  /** Tentatives adressées à `email` (sans tenir compte de la casse). */
  async to(email: string): Promise<Attempt[]> {
    return (await mail.log()).filter((a) => typeof a.body?.to === 'string' && a.body.to.toLowerCase() === email.toLowerCase());
  },
  async accepted(email: string): Promise<Attempt[]> {
    return (await mail.to(email)).filter((a) => a.outcome === 'accepted');
  },
  /** Attend le premier envoi accepté, `ms` au plus. */
  async arrival(email: string, ms = 60_000): Promise<Attempt> {
    await expect.poll(async () => (await mail.accepted(email)).length, {
      message: `e-mail de bienvenue accepté pour ${email} en ${ms / 1000} s`, timeout: ms, intervals: [100, 250, 500],
    }).toBeGreaterThan(0);
    return (await mail.accepted(email))[0];
  },
  /** Vérifie qu'aucun second envoi n'est fait pendant `ms`. */
  async onlyOnce(email: string, ms: number): Promise<void> {
    await sleep(ms);
    expect(await mail.accepted(email), `un seul envoi accepté pour ${email}`).toHaveLength(1);
  },
};
