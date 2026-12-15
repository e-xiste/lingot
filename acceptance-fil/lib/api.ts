import { expect } from '@playwright/test';
import { BASE_URL } from './env';

/** Client de l'API JSON (annexe B). Une réponse n'est jamais jugée ici, sauf par les appels `must`. */
export type ApiAccount = {
  handle: string; name: string; post_count: number; follower_count: number; following_count: number; is_followed: boolean; is_me: boolean;
  unread_count?: number;
};
export type ApiPost = {
  id: number; author: { handle: string; name: string }; body: string; created_at: string; reply_to: number | null; reply_to_deleted: boolean;
  like_count: number; reply_count: number; is_liked: boolean;
};
export type ApiNotification = {
  id: number; kind: string; actor: { handle: string; name: string }; post_id: number | null; unread: boolean; created_at: string;
};
export type Listing<T> = { rows: T[]; next_cursor: string | null };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Reply = { status: number; type: string; text: string; json: any; ms: number };

export class Api {
  constructor(readonly token: string | null, private readonly extra: Record<string, string> = {}) {}

  async call(method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<Reply> {
    const raw = typeof body === 'string' ? body : body === undefined ? undefined : JSON.stringify(body);
    const t0 = performance.now();
    const res = await fetch(BASE_URL + path, {
      method,
      redirect: 'manual',
      headers: {
        Accept: 'application/json',
        ...(this.token === null ? {} : { Authorization: `Bearer ${this.token}` }),
        ...(raw === undefined ? {} : { 'Content-Type': 'application/json' }),
        ...this.extra,
        ...headers,
      },
      body: raw,
    });
    const text = await res.text();
    const ms = performance.now() - t0;
    let json: unknown;
    try {
      json = JSON.parse(text);
    } catch {
      json = undefined;
    }
    return { status: res.status, type: res.headers.get('content-type') ?? '', text, json, ms };
  }

  async must<T>(status: number, method: string, path: string, body?: unknown): Promise<T> {
    const r = await this.call(method, path, body);
    expect(r.status, `${method} ${path} : ${r.text.slice(0, 200)}`).toBe(status);
    return r.json as T;
  }

  me = () => this.must<ApiAccount & { unread_count: number }>(200, 'GET', '/api/me');
  publish = (body: string, replyTo?: number) =>
    this.must<ApiPost>(201, 'POST', '/api/posts', replyTo === undefined ? { body } : { body, reply_to: replyTo });
  post = (id: number) => this.must<ApiPost>(200, 'GET', `/api/posts/${id}`);
  remove = (id: number) => this.must<void>(204, 'DELETE', `/api/posts/${id}`);
  like = (id: number) => this.must<ApiPost>(200, 'PUT', `/api/posts/${id}/like`);
  unlike = (id: number) => this.must<ApiPost>(200, 'DELETE', `/api/posts/${id}/like`);
  user = (handle: string) => this.must<ApiAccount>(200, 'GET', `/api/users/${handle}`);
  follow = (handle: string) => this.must<ApiAccount>(200, 'PUT', `/api/users/${handle}/follow`);
  unfollow = (handle: string) => this.must<ApiAccount>(200, 'DELETE', `/api/users/${handle}/follow`);
  readAll = () => this.must<void>(204, 'POST', '/api/notifications/read');
  notifications = async () => (await this.all<ApiNotification>('/api/notifications', 100)).flat();
  list = <T>(path: string, query: Record<string, string | number> = {}) => {
    const q = new URLSearchParams(Object.entries(query).map(([k, v]) => [k, String(v)])).toString();
    return this.must<Listing<T>>(200, 'GET', q ? `${path}?${q}` : path);
  };

  /** Toutes les pages d'une liste, en suivant le curseur ; `between` s'exécute entre deux pages. */
  async all<T>(path: string, limit?: number, between?: (page: number) => Promise<void>): Promise<T[][]> {
    const pages: T[][] = [];
    let cursor: string | null = null;
    do {
      const page: Listing<T> = await this.list<T>(path, { ...(limit ? { limit } : {}), ...(cursor === null ? {} : { cursor }) });
      expect(Array.isArray(page.rows), `${path} : rows est une liste`).toBe(true);
      expect(page.next_cursor === null || typeof page.next_cursor === 'string', `${path} : next_cursor est une chaîne ou null`).toBe(true);
      pages.push(page.rows);
      cursor = page.next_cursor;
      if (pages.length > 100) throw new Error(`${path} : la pagination ne s'arrête pas`);
      if (cursor !== null) await between?.(pages.length);
    } while (cursor !== null);
    return pages;
  }
}

/** Erreur de l'annexe B : statut et code. */
export function expectError(r: Reply, status: number, code: string, label = ''): void {
  expect({ status: r.status, code: r.json?.error?.code }, `${label} ${r.text.slice(0, 200)}`).toEqual({ status, code });
}
