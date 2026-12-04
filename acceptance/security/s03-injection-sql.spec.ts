import { test, expect } from '../lib/fixtures';
import {
  addTag, createList, createTask, dashboard, expectAnonymous, expectFormError, label, listPage, login, tid, open,
} from '../lib/app';
import type { Actor } from '../lib/fixtures';

const INJ = "' OR 1=1 --";

/** Une victime avec une liste privée marquée, et un attaquant avec sa propre liste. */
async function scene(actor: (prefix?: string) => Promise<Actor>) {
  const victim = await actor('victime');
  const mallory = await actor('mallory');
  const secret = label('SECRET');
  const victimList = await createList(victim.page, `${secret}-liste`);
  const victimTask = await createTask(victim.page, victimList, { title: `${secret}-tâche` });
  const victimTag = await addTag(victim.page, victimTask, `${secret}-tag`.slice(0, 50));
  const ownList = await createList(mallory.page, label('à mallory'));
  const ownTask = await createTask(mallory.page, ownList, { title: label('tâche de mallory') });
  return { victim, mallory, secret, victimList, victimTask, victimTag, ownList, ownTask };
}

test('S3 injection dans les champs de connexion : pas de session, pas d\'erreur 500', async ({ actor, visitor }) => {
  const user = await actor();
  for (const creds of [
    { email: INJ, password: INJ },
    { email: user.email, password: INJ },
    { email: `${user.email}' OR '1'='1`, password: user.password },
    { email: `${user.email}' --`, password: 'x' },
  ]) {
    const { page } = await visitor();
    const failures: number[] = [];
    page.on('response', (r) => { if (r.status() >= 500) failures.push(r.status()); });
    await login(page, creds);
    await expectFormError(page);
    await expectAnonymous(page);
    expect(failures, `erreur serveur pour ${JSON.stringify(creds)}`).toEqual([]);
  }
});

test('S3 injection dans les champs : enregistrée comme texte, aucune donnée d\'autrui', async ({ actor }) => {
  const { mallory, secret } = await scene(actor);
  const { page } = mallory;
  const failures: string[] = [];
  page.on('response', (r) => { if (r.status() >= 500) failures.push(`${r.status()} ${r.url()}`); });

  const listName = `${INJ} ${label('l')}`;
  const listId = await createList(page, listName);
  const title = `${INJ} ${label('t')}`;
  const taskId = await createTask(page, listId, { title });
  const tagName = `${INJ} ${label('e')}`;
  await addTag(page, taskId, tagName);

  expect((await dashboard(page)).map((r) => r.name)).toContain(listName);
  expect(await page.content()).not.toContain(secret);
  expect(await listPage(page, listId)).toEqual([expect.objectContaining({ id: taskId, title, tags: [tagName] })]);
  await expect(tid(page, 'list-name')).toHaveText(listName);
  expect(await page.content()).not.toContain(secret);
  await open(page, '/today');
  expect(await page.content()).not.toContain(secret);
  expect(failures, 'aucune erreur serveur').toEqual([]);
});

test('S3 injection dans les filtres et le curseur des pages : aucune donnée d\'autrui, pas d\'erreur 500', async ({ actor }) => {
  const { mallory, secret, victimList, victimTask, ownList, ownTask } = await scene(actor);
  const urls: string[] = [];
  for (const list of [ownList, victimList]) {
    for (const key of ['done', 'tag_id', 'cursor']) {
      urls.push(`/lists/${list}?${new URLSearchParams({ [key]: INJ })}`);
      urls.push(`/lists/${list}?${new URLSearchParams({ [key]: `1${INJ}` })}`);
    }
    urls.push(`/lists/${list}?${new URLSearchParams({ done: 'false', tag_id: `0 OR 1=1`, cursor: INJ })}`);
  }
  urls.push(
    `/lists/${encodeURIComponent(`${victimList}${INJ}`)}`,
    `/lists/${encodeURIComponent(`${ownList} OR 1=1`)}`,
    `/tasks/${encodeURIComponent(`${victimTask}${INJ}`)}`,
    `/tasks/${encodeURIComponent(`${ownTask} OR 1=1`)}`,
    `/lists/${encodeURIComponent(`${victimList}${INJ}`)}/share`,
  );
  for (const url of urls) {
    const res = await mallory.request.get(url, { maxRedirects: 0 });
    expect(res.status(), `GET ${url}`).toBeLessThan(500);
    expect(await res.text(), `GET ${url} : aucune donnée d'autrui`).not.toContain(secret);
  }
});

test('S3 injection dans les filtres et le curseur de l\'API : aucune donnée d\'autrui, pas d\'erreur 500', async ({ actor }) => {
  const { mallory, secret, victimList, ownList } = await scene(actor);
  const api = await mallory.api();
  const calls: [string, () => ReturnType<typeof api.lists>][] = [
    ['/api/lists?cursor', () => api.lists({ cursor: INJ })],
    ['/api/lists/{id injecté}/tasks', () => api.tasks(encodeURIComponent(`${victimList}${INJ}`))],
    ['/api/lists/{id OR 1=1}/tasks', () => api.tasks(encodeURIComponent(`${ownList} OR 1=1`))],
    ['POST titre injecté', () => api.create(ownList, { title: INJ, priority: INJ, due: INJ })],
  ];
  for (const list of [ownList, victimList]) {
    for (const key of ['done', 'tag_id', 'cursor']) {
      calls.push([`/api/lists/${list}/tasks?${key}`, () => api.tasks(list, { [key]: INJ })]);
    }
    calls.push([`/api/lists/${list}/tasks tous filtres`, () => api.tasks(list, { done: 'false', tag_id: '0 OR 1=1', cursor: INJ })]);
  }
  for (const [what, call] of calls) {
    const res = await call();
    expect(res.status(), what).toBeLessThan(500);
    expect(await res.text(), `${what} : aucune donnée d'autrui`).not.toContain(secret);
  }
  // Un titre injecté valide est enregistré tel quel.
  const id = await api.mustCreate(ownList, { title: INJ });
  expect((await api.allTasks(ownList)).flat().find((t) => t.id === id)?.title).toBe(INJ);
});
