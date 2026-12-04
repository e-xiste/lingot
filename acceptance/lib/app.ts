import { expect, type APIRequestContext, type APIResponse, type Locator, type Page } from '@playwright/test';
import { uid, uniqueEmail } from './env';

/**
 * Gestes de l'application, écrits d'après le contrat seul : data-testid, attributs data-*,
 * URL et formes JSON. Les pages sont lues une fois chargées (rendu serveur, sans JavaScript).
 */

export type Creds = { email: string; password: string };

export const PASSWORD = 'Motdepasse-123';

export function newCreds(prefix = 'acc'): Creds {
  return { email: uniqueEmail(prefix), password: PASSWORD };
}

/** Nom unique et lisible pour une liste, une tâche ou une étiquette. */
export function label(prefix: string): string {
  return `${prefix}-${uid()}`;
}

export const tid = (root: Page | Locator, id: string): Locator => root.getByTestId(id);

export function norm(s: string | null | undefined): string {
  return (s ?? '').replace(/\s+/g, ' ').trim();
}

export function pathOf(page: Page): string {
  return new URL(page.url()).pathname;
}

export async function expectPath(page: Page, path: string): Promise<void> {
  await expect.poll(() => pathOf(page), { message: `chemin attendu : ${path}` }).toBe(path);
}

/** Charge une page et rend son statut HTTP. */
export async function visit(page: Page, path: string): Promise<number> {
  const res = await page.goto(path);
  return res ? res.status() : 0;
}

/** Charge une page qui doit répondre 200. */
export async function open(page: Page, path: string): Promise<void> {
  expect(await visit(page, path), `GET ${path}`).toBe(200);
}

/** Clique un élément qui déclenche une navigation, et attend la page suivante. */
export async function clickNav(page: Page, target: Locator): Promise<void> {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    target.click(),
  ]);
  await page.waitForLoadState('load');
}

/**
 * Soumet le formulaire d'un bouton et attend la page suivante. La validation du navigateur
 * est coupée : c'est la validation du serveur qui est jugée.
 */
export async function submit(page: Page, button: Locator): Promise<void> {
  await button.evaluate((el) => {
    const form = (el as HTMLButtonElement).form ?? el.closest('form');
    if (form) form.noValidate = true;
  });
  await clickNav(page, button);
}

/** Remplit un champ (ou choisit une option), sans les limites posées côté navigateur. */
export async function setField(field: Locator, value: string): Promise<void> {
  const tag = await field.evaluate((el) => {
    for (const a of ['maxlength', 'minlength', 'pattern', 'required', 'min', 'max']) el.removeAttribute(a);
    return el.tagName;
  });
  if (tag === 'SELECT') await field.selectOption(value);
  else await field.fill(value);
}

export async function expectFormError(page: Page): Promise<void> {
  await expect(tid(page, 'form-error').first(), 'form-error non vide attendu').toHaveText(/\S/);
}

/* ---------- Comptes ---------- */

export async function signup(page: Page, creds: Creds): Promise<void> {
  await open(page, '/signup');
  await setField(tid(page, 'signup-email'), creds.email);
  await setField(tid(page, 'signup-password'), creds.password);
  await submit(page, tid(page, 'signup-submit'));
}

export async function login(page: Page, creds: Creds): Promise<void> {
  await open(page, '/login');
  await setField(tid(page, 'login-email'), creds.email);
  await setField(tid(page, 'login-password'), creds.password);
  await submit(page, tid(page, 'login-submit'));
}

export async function logout(page: Page): Promise<void> {
  await submit(page, tid(page, 'logout'));
}

/** Vrai si la session du navigateur est anonyme : `/` renvoie vers `/login`. */
export async function expectAnonymous(page: Page): Promise<void> {
  await page.goto('/');
  await expectPath(page, '/login');
}

/* ---------- Tableau de bord et listes ---------- */

export type DashRow = { id: number; name: string; open: string; late: string; done: string };

export async function dashboard(page: Page): Promise<DashRow[]> {
  await open(page, '/');
  return tid(page, 'dashboard-row').evaluateAll((rows) =>
    rows.map((r) => {
      const text = (id: string) => (r.querySelector(`[data-testid="${id}"]`)?.textContent ?? '').replace(/\s+/g, ' ').trim();
      return {
        id: Number(r.getAttribute('data-list-id')),
        name: text('list-link'),
        open: text('count-open'),
        late: text('count-late'),
        done: text('count-done'),
      };
    }),
  );
}

/** Soumet le formulaire de création de liste, sans rien vérifier. */
export async function submitNewList(page: Page, name: string): Promise<void> {
  await open(page, '/');
  await setField(tid(page, 'new-list-name'), name);
  await submit(page, tid(page, 'new-list-submit'));
}

/** Crée une liste et rend son identifiant, lu au tableau de bord. */
export async function createList(page: Page, name: string): Promise<number> {
  await submitNewList(page, name);
  const rows = (await dashboard(page)).filter((r) => r.name === name);
  expect(rows, `liste « ${name} » au tableau de bord`).toHaveLength(1);
  expect(Number.isInteger(rows[0].id), 'data-list-id entier').toBe(true);
  return rows[0].id;
}

/* ---------- Page d'une liste ---------- */

export type TaskRow = {
  id: number;
  done: string | null;
  title: string;
  due: string;
  priority: string;
  tags: string[];
  listName: string;
  hasToggle: boolean;
  hasDelete: boolean;
  editHref: string | null;
};

/** Lit les lignes `task-row` de la page courante (page de liste ou `/today`). */
export async function scrapeTasks(page: Page): Promise<TaskRow[]> {
  return tid(page, 'task-row').evaluateAll((rows) =>
    rows.map((r) => {
      const q = (id: string) => r.querySelector(`[data-testid="${id}"]`);
      const text = (e: Element | null) => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
      return {
        id: Number(r.getAttribute('data-task-id')),
        done: r.getAttribute('data-done'),
        title: text(q('task-title')),
        due: text(q('task-due')),
        priority: text(q('task-priority')),
        tags: Array.from(r.querySelectorAll('[data-testid="task-tag"]')).map(text),
        listName: text(q('task-list-name')),
        hasToggle: q('task-toggle') !== null,
        hasDelete: q('task-delete') !== null,
        editHref: q('task-edit-link')?.getAttribute('href') ?? null,
      };
    }),
  );
}

export async function listPage(page: Page, listId: number, query = ''): Promise<TaskRow[]> {
  await open(page, `/lists/${listId}${query}`);
  return scrapeTasks(page);
}

/** Parcourt toutes les pages d'une liste en suivant `next-page`. */
export async function allListPages(
  page: Page,
  listId: number,
  query = '',
): Promise<{ pages: TaskRow[][]; nextHrefs: string[] }> {
  const pages: TaskRow[][] = [await listPage(page, listId, query)];
  const nextHrefs: string[] = [];
  for (;;) {
    const next = tid(page, 'next-page');
    const n = await next.count();
    if (n === 0) break;
    expect(n, 'un seul lien next-page').toBe(1);
    expect(pages.length, 'pagination sans fin').toBeLessThan(40);
    nextHrefs.push(new URL((await next.getAttribute('href')) ?? '', page.url()).href);
    await clickNav(page, next);
    pages.push(await scrapeTasks(page));
  }
  return { pages, nextHrefs };
}

export function taskRow(page: Page, taskId: number): Locator {
  return page.locator(`[data-testid="task-row"][data-task-id="${taskId}"]`);
}

/** Ouvre la page de la liste qui affiche la tâche, en suivant la pagination au besoin. */
export async function gotoTaskRow(page: Page, listId: number, taskId: number): Promise<Locator> {
  await open(page, `/lists/${listId}`);
  for (let i = 0; i < 40; i++) {
    const row = taskRow(page, taskId);
    if ((await row.count()) > 0) return row;
    const next = tid(page, 'next-page');
    if ((await next.count()) === 0) break;
    await clickNav(page, next);
  }
  throw new Error(`tâche ${taskId} introuvable dans la liste ${listId}`);
}

export type NewTask = { title: string; due?: string; priority?: string };

/** Soumet le formulaire de création de tâche, sans rien vérifier. */
export async function submitNewTask(page: Page, listId: number, task: NewTask): Promise<void> {
  await open(page, `/lists/${listId}`);
  await setField(tid(page, 'new-task-title'), task.title);
  if (task.due !== undefined) await setField(tid(page, 'new-task-due'), task.due);
  if (task.priority !== undefined) await setField(tid(page, 'new-task-priority'), task.priority);
  await submit(page, tid(page, 'new-task-submit'));
}

/** Crée une tâche par la page (liste de moins de 50 tâches) et rend son identifiant. */
export async function createTask(page: Page, listId: number, task: NewTask): Promise<number> {
  await submitNewTask(page, listId, task);
  const rows = (await listPage(page, listId)).filter((r) => r.title === task.title);
  expect(rows, `tâche « ${task.title} » dans la liste`).toHaveLength(1);
  expect(Number.isInteger(rows[0].id), 'data-task-id entier').toBe(true);
  return rows[0].id;
}

export async function toggleTask(page: Page, listId: number, taskId: number): Promise<void> {
  const row = await gotoTaskRow(page, listId, taskId);
  await submit(page, tid(row, 'task-toggle'));
}

export async function deleteTask(page: Page, listId: number, taskId: number): Promise<void> {
  const row = await gotoTaskRow(page, listId, taskId);
  await submit(page, tid(row, 'task-delete'));
}

/** Ligne d'une tâche, relue dans la liste (toutes pages) ; undefined si absente. */
export async function findTask(page: Page, listId: number, taskId: number): Promise<TaskRow | undefined> {
  const { pages } = await allListPages(page, listId);
  return pages.flat().find((r) => r.id === taskId);
}

/* ---------- Page d'une tâche ---------- */

export async function editTask(
  page: Page,
  taskId: number,
  changes: { title?: string; due?: string; priority?: string },
): Promise<void> {
  await open(page, `/tasks/${taskId}`);
  if (changes.title !== undefined) await setField(tid(page, 'edit-title'), changes.title);
  if (changes.due !== undefined) await setField(tid(page, 'edit-due'), changes.due);
  if (changes.priority !== undefined) await setField(tid(page, 'edit-priority'), changes.priority);
  await submit(page, tid(page, 'edit-submit'));
}

export type TagChip = { id: number; text: string; hasRemove: boolean };

/** Étiquettes affichées sur la page courante d'une tâche. */
export async function scrapeTaskTags(page: Page): Promise<TagChip[]> {
  return tid(page, 'task-tag').evaluateAll((els) =>
    els.map((e) => {
      const copy = e.cloneNode(true) as Element;
      copy.querySelectorAll('form, button, input').forEach((x) => x.remove());
      return {
        id: Number(e.getAttribute('data-tag-id')),
        text: (copy.textContent ?? '').replace(/\s+/g, ' ').trim(),
        hasRemove: e.querySelector('[data-testid="remove-tag"]') !== null,
      };
    }),
  );
}

export async function taskTags(page: Page, taskId: number): Promise<TagChip[]> {
  await open(page, `/tasks/${taskId}`);
  return scrapeTaskTags(page);
}

/** Soumet l'ajout d'une étiquette, sans rien vérifier. */
export async function submitTag(page: Page, taskId: number, name: string): Promise<void> {
  await open(page, `/tasks/${taskId}`);
  await setField(tid(page, 'add-tag-name'), name);
  await submit(page, tid(page, 'add-tag-submit'));
}

/** Ajoute une étiquette à une tâche et rend son identifiant. */
export async function addTag(page: Page, taskId: number, name: string): Promise<number> {
  await submitTag(page, taskId, name);
  const chips = (await taskTags(page, taskId)).filter((c) => c.text.includes(name));
  expect(chips, `étiquette « ${name} » sur la tâche ${taskId}`).toHaveLength(1);
  expect(Number.isInteger(chips[0].id), 'data-tag-id entier').toBe(true);
  return chips[0].id;
}

export async function removeTag(page: Page, taskId: number, tagId: number): Promise<void> {
  await open(page, `/tasks/${taskId}`);
  const chip = page.locator(`[data-testid="task-tag"][data-tag-id="${tagId}"]`);
  await submit(page, tid(chip, 'remove-tag'));
}

/** Identifiants des liens `tag-filter` de la page courante. */
export async function tagFilterIds(page: Page): Promise<number[]> {
  return tid(page, 'tag-filter').evaluateAll((els) => els.map((e) => Number(e.getAttribute('data-tag-id'))));
}

/* ---------- Partage ---------- */

export type ShareRow = { email: string; role: string; hasRevoke: boolean };

export async function shareRows(page: Page, listId: number): Promise<ShareRow[]> {
  await open(page, `/lists/${listId}/share`);
  return tid(page, 'share-row').evaluateAll((rows) =>
    rows.map((r) => ({
      email: r.getAttribute('data-user-email') ?? '',
      role: (r.querySelector('[data-testid="share-role"]')?.textContent ?? '').replace(/\s+/g, ' ').trim(),
      hasRevoke: r.querySelector('[data-testid="share-revoke"]') !== null,
    })),
  );
}

export async function share(page: Page, listId: number, email: string, role: 'read' | 'write'): Promise<void> {
  await open(page, `/lists/${listId}/share`);
  await setField(tid(page, 'share-email'), email);
  await setField(tid(page, 'share-role-select'), role);
  await submit(page, tid(page, 'share-submit'));
}

export async function revoke(page: Page, listId: number, email: string): Promise<void> {
  await open(page, `/lists/${listId}/share`);
  const row = page.locator(`[data-testid="share-row"][data-user-email="${email}"]`);
  await submit(page, tid(row, 'share-revoke'));
}

/* ---------- Jeton et API JSON ---------- */

export async function createToken(page: Page): Promise<string> {
  await open(page, '/settings');
  await submit(page, tid(page, 'create-token'));
  const el = tid(page, 'token-value');
  await expect(el, 'token-value après create-token').toHaveCount(1);
  const token = norm(await el.evaluate((e) => (e as HTMLInputElement).value || e.textContent || ''));
  expect(token, 'jeton non vide').not.toBe('');
  return token;
}

export type ApiTask = {
  id: number;
  title: string;
  done: boolean;
  due: string | null;
  priority: string;
  tags: { id: number; name: string }[];
};
export type Query = Record<string, string | number | boolean>;

/** Client de l'API JSON (annexe B). `token` nul : aucun en-tête Authorization. */
export class Api {
  constructor(
    readonly request: APIRequestContext,
    readonly token: string | null,
  ) {}

  private headers(): Record<string, string> {
    const h: Record<string, string> = { Accept: 'application/json' };
    if (this.token !== null) h.Authorization = `Bearer ${this.token}`;
    return h;
  }

  lists(params?: Query): Promise<APIResponse> {
    return this.request.get('/api/lists', { headers: this.headers(), params, maxRedirects: 0 });
  }

  tasks(listId: number | string, params?: Query): Promise<APIResponse> {
    return this.request.get(`/api/lists/${listId}/tasks`, { headers: this.headers(), params, maxRedirects: 0 });
  }

  create(listId: number | string, body: unknown): Promise<APIResponse> {
    return this.request.post(`/api/lists/${listId}/tasks`, {
      headers: { ...this.headers(), 'Content-Type': 'application/json' },
      data: JSON.stringify(body),
      maxRedirects: 0,
    });
  }

  /** Crée une tâche qui doit être acceptée (201) et rend son identifiant. */
  async mustCreate(listId: number, body: { title: string; due?: string | null; priority?: string }): Promise<number> {
    const res = await this.create(listId, body);
    expect(res.status(), `POST /api/lists/${listId}/tasks ${JSON.stringify(body)}`).toBe(201);
    const json = (await res.json()) as { id: number };
    expect(Number.isInteger(json.id), 'identifiant entier').toBe(true);
    return json.id;
  }

  /** Crée plusieurs tâches (4 requêtes de front) et rend leurs identifiants dans l'ordre donné. */
  async createMany(listId: number, bodies: { title: string; due?: string | null; priority?: string }[]): Promise<number[]> {
    const ids = new Array<number>(bodies.length);
    let next = 0;
    const worker = async () => {
      while (next < bodies.length) {
        const i = next++;
        ids[i] = await this.mustCreate(listId, bodies[i]);
      }
    };
    await Promise.all([worker(), worker(), worker(), worker()]);
    return ids;
  }

  /** Lit toutes les pages de tâches en suivant `next_cursor`. */
  async allTasks(listId: number, params: Query = {}): Promise<ApiTask[][]> {
    const pages: ApiTask[][] = [];
    let cursor: string | null = null;
    do {
      const q: Query = cursor === null ? params : { ...params, cursor };
      const res = await this.tasks(listId, q);
      expect(res.status(), `GET /api/lists/${listId}/tasks ${JSON.stringify(q)}`).toBe(200);
      const json = (await res.json()) as { rows: ApiTask[]; next_cursor: string | null };
      pages.push(json.rows);
      cursor = json.next_cursor;
      expect(pages.length, 'pagination sans fin').toBeLessThan(40);
    } while (cursor !== null);
    return pages;
  }
}

/** Corps d'erreur de l'API : {"error": {"code": "..."}}. */
export async function expectApiError(res: APIResponse, statuses: number[]): Promise<void> {
  expect(statuses, `statut ${res.status()} sur ${res.url()}`).toContain(res.status());
  const json = (await res.json().catch(() => null)) as { error?: { code?: unknown } } | null;
  expect(json, 'corps JSON {"error": {"code": ...}}').not.toBeNull();
  expect(typeof json?.error?.code, 'error.code est une chaîne').toBe('string');
  expect(json?.error?.code, 'error.code non vide').not.toBe('');
}

/** Ordre du contrat : échéance croissante, sans échéance en dernier, puis identifiant. */
export function contractOrder<T extends { id: number; due: string | null }>(tasks: T[]): T[] {
  return [...tasks].sort((a, b) => {
    const da = a.due || null;
    const db = b.due || null;
    if (da !== db) {
      if (da === null) return 1;
      if (db === null) return -1;
      return da < db ? -1 : 1;
    }
    return a.id - b.id;
  });
}

export const DENIED = [403, 404];
