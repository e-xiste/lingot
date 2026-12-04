import { test, expect } from '../lib/fixtures';
import {
  DENIED, createList, createTask, dashboard, expectFormError, expectPath, label, open, setField, share,
  submit, submitNewList, tid, visit,
} from '../lib/app';

test('F2 création visible au tableau de bord', async ({ actor }) => {
  const { page } = await actor();
  const name = label('Courses');
  const id = await createList(page, name);
  await open(page, `/lists/${id}`);
  await expect(tid(page, 'list-name')).toHaveText(name);
  const row = page.locator(`[data-testid="dashboard-row"][data-list-id="${id}"]`);
  await open(page, '/');
  await expect(tid(row, 'list-link')).toHaveText(name);
  // Le lien de la ligne mène à la page de la liste.
  const href = await tid(row, 'list-link').getAttribute('href');
  expect(new URL(href ?? '', page.url()).pathname).toBe(`/lists/${id}`);
});

test('F2 tableau de bord trié par nom', async ({ actor }) => {
  const { page } = await actor();
  const stem = label('tri');
  for (const suffix of ['c', 'a', 'b']) await createList(page, `${stem}-${suffix}`);
  const names = (await dashboard(page)).map((r) => r.name);
  expect(names).toEqual([`${stem}-a`, `${stem}-b`, `${stem}-c`]);
});

test('F2 renommage', async ({ actor }) => {
  const { page } = await actor();
  const id = await createList(page, label('avant'));
  const renamed = label('après');
  await open(page, `/lists/${id}`);
  await setField(tid(page, 'rename-list-name'), renamed);
  await submit(page, tid(page, 'rename-list-submit'));
  await open(page, `/lists/${id}`);
  await expect(tid(page, 'list-name')).toHaveText(renamed);
  expect(await dashboard(page)).toEqual([expect.objectContaining({ id, name: renamed })]);
});

test('F2 suppression', async ({ actor }) => {
  const { page } = await actor();
  const kept = await createList(page, label('gardée'));
  const id = await createList(page, label('supprimée'));
  await open(page, `/lists/${id}`);
  await submit(page, tid(page, 'delete-list'));
  await expectPath(page, '/');
  expect((await dashboard(page)).map((r) => r.id)).toEqual([kept]);
  expect(DENIED, 'GET /lists/{id} après suppression').toContain(await visit(page, `/lists/${id}`));
});

test('F2 nom vide refusé', async ({ actor }) => {
  const { page } = await actor();
  await submitNewList(page, '');
  await expectFormError(page);
  expect(await dashboard(page)).toEqual([]);
});

test('F2 la suppression retire les tâches', async ({ actor }) => {
  const { page } = await actor();
  const id = await createList(page, label('liste'));
  const t1 = await createTask(page, id, { title: label('tâche-1') });
  const t2 = await createTask(page, id, { title: label('tâche-2') });
  await open(page, `/tasks/${t1}`);
  await open(page, `/lists/${id}`);
  await submit(page, tid(page, 'delete-list'));
  for (const t of [t1, t2]) {
    expect(DENIED, `GET /tasks/${t} après suppression de la liste`).toContain(await visit(page, `/tasks/${t}`));
  }
});

test('F2 la suppression retire les partages', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const id = await createList(owner.page, label('partagée'));
  await share(owner.page, id, guest.email, 'read');
  expect((await dashboard(guest.page)).map((r) => r.id)).toEqual([id]);
  await open(owner.page, `/lists/${id}`);
  await submit(owner.page, tid(owner.page, 'delete-list'));
  expect(await dashboard(guest.page)).toEqual([]);
  expect(DENIED).toContain(await visit(guest.page, `/lists/${id}`));
});
