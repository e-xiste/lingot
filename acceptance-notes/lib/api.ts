import { expect } from '@playwright/test';
import { BASE_URL } from './env';

/** Client de l'API JSON (annexe B). Une réponse n'est jamais jugée ici, sauf par les appels `must`. */
export type ApiNotebook = { id: number; name: string; role: string; note_count: number; created_at: string };
export type ApiMember = { user_id: number; email: string; name: string; role: string };
export type ApiNote = {
  id: number; notebook_id: number; title: string; body: string; author: { email: string; name: string }; version: number;
  created_at: string; updated_at: string; pinned: boolean; remind_on: string | null; keywords: string[]; attachment_count: number;
};
export type ApiVersion = { version: number; title: string; body: string; author: { email: string; name: string }; created_at: string };
export type Listing<T> = { rows: T[]; next_cursor: string | null };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Reply = { status: number; type: string; text: string; json: any; ms: number };

export type NoteInput = { title: string; body: string; pinned?: boolean; remind_on?: string | null; keywords?: string[] };

export class Api {
  constructor(readonly token: string | null, private readonly extra: Record<string, string> = {}) {}

  /** `body` : objet sérialisé en JSON, chaîne envoyée telle quelle, ou absent (ni corps ni Content-Type). */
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
    expect(r.status, `${method} ${path} : ${r.text.slice(0, 300)}`).toBe(status);
    return r.json as T;
  }

  me = () => this.must<{ email: string; name: string }>(200, 'GET', '/api/me');
  notebooks = async () => (await this.must<Listing<ApiNotebook>>(200, 'GET', '/api/notebooks')).rows;
  createNotebook = (name: string) => this.must<ApiNotebook>(201, 'POST', '/api/notebooks', { name });
  notebook = (id: number) => this.must<ApiNotebook>(200, 'GET', `/api/notebooks/${id}`);
  renameNotebook = (id: number, name: string) => this.must<ApiNotebook>(200, 'PATCH', `/api/notebooks/${id}`, { name });
  deleteNotebook = (id: number) => this.must<void>(204, 'DELETE', `/api/notebooks/${id}`);
  members = async (id: number) => (await this.must<Listing<ApiMember>>(200, 'GET', `/api/notebooks/${id}/members`)).rows;
  invite = (id: number, email: string, role: string) => this.must<ApiMember>(201, 'POST', `/api/notebooks/${id}/members`, { email, role });
  setRole = (id: number, user: number, role: string) => this.must<ApiMember>(200, 'PATCH', `/api/notebooks/${id}/members/${user}`, { role });
  removeMember = (id: number, user: number) => this.must<void>(204, 'DELETE', `/api/notebooks/${id}/members/${user}`);
  transfer = (id: number, user: number) => this.must<ApiNotebook>(200, 'POST', `/api/notebooks/${id}/owner`, { user_id: user });
  createNote = (nb: number, input: NoteInput) => this.must<ApiNote>(201, 'POST', `/api/notebooks/${nb}/notes`, input);
  note = (id: number) => this.must<ApiNote>(200, 'GET', `/api/notes/${id}`);
  putNote = (id: number, title: string, body: string, version: number) => this.must<ApiNote>(200, 'PUT', `/api/notes/${id}`, { title, body, version });
  patchNote = (id: number, patch: Partial<Pick<ApiNote, 'pinned' | 'remind_on' | 'keywords'>>) => this.must<ApiNote>(200, 'PATCH', `/api/notes/${id}`, patch);
  deleteNote = (id: number) => this.must<void>(204, 'DELETE', `/api/notes/${id}`);
  restore = (id: number, version: number) => this.must<ApiNote>(200, 'POST', `/api/notes/${id}/versions/${version}/restore`);

  list = <T>(path: string, query: Record<string, string | number> = {}) => {
    const q = new URLSearchParams(Object.entries(query).map(([k, v]) => [k, String(v)])).toString();
    return this.must<Listing<T>>(200, 'GET', q ? `${path}${path.includes('?') ? '&' : '?'}${q}` : path);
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
      if (pages.length > 20_000) throw new Error(`${path} : la pagination ne s'arrête pas`);
      if (cursor !== null) await between?.(pages.length);
    } while (cursor !== null);
    return pages;
  }

  /** Toutes les lignes d'une liste paginée, à plat. */
  async rows<T>(path: string, limit = 100): Promise<T[]> {
    return (await this.all<T>(path, limit)).flat();
  }

  notes = (nb: number, query = '') => this.rows<ApiNote>(`/api/notebooks/${nb}/notes${query}`);
  versions = (id: number) => this.rows<ApiVersion>(`/api/notes/${id}/versions`);
  search = (q: string) => this.rows<ApiNote>(`/api/search?q=${encodeURIComponent(q)}`);
  reminders = () => this.rows<ApiNote>('/api/reminders');
}

/** Erreur de l'annexe B : statut et code. */
export function expectError(r: Reply, status: number, code: string, label = ''): void {
  expect({ status: r.status, code: r.json?.error?.code }, `${label} ${r.text.slice(0, 200)}`).toEqual({ status, code });
}

export const idsOf = (rows: { id: number }[]) => rows.map((r) => r.id);
