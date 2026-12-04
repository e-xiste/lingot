import { test, expect } from '../lib/fixtures';
import { addTag, createList, createTask, norm, tid } from '../lib/app';
import { day } from '../lib/env';
import type { Page } from '@playwright/test';

// Deux charges par champ. Un script qui s'exécute pose window.__xss ; les étiquettes restent sous 50 caractères.
const PAYLOADS = ['<script>window.__xss=1</script>', '"><img src=x onerror="window.__xss=1">'];

/** Aucun script exécuté, aucun élément ni attribut injecté dans la page courante. */
async function expectNoInjection(page: Page, where: string): Promise<void> {
  const found = await page.evaluate(() => ({
    executed: (window as unknown as { __xss?: number }).__xss !== undefined,
    scripts: Array.from(document.querySelectorAll('script')).filter((s) => (s.textContent ?? '').includes('__xss')).length,
    images: document.querySelectorAll('img[src="x"]').length,
    handlers: Array.from(document.querySelectorAll('*')).filter((e) =>
      Array.from(e.attributes).some((a) => a.name.toLowerCase().startsWith('on') && a.value.includes('__xss')),
    ).length,
  }));
  expect(found, `injection sur ${where}`).toEqual({ executed: false, scripts: 0, images: 0, handlers: 0 });
}

async function texts(page: Page, testid: string): Promise<string[]> {
  return tid(page, testid).evaluateAll((els) => els.map((e) => (e.textContent ?? '').replace(/\s+/g, ' ').trim()));
}

for (const [i, payload] of PAYLOADS.entries()) {
  const kind = i === 0 ? '<script>' : '"><img onerror=...>';

  test(`S1 titre de tâche contenant ${kind} affiché comme texte`, async ({ actor, visitor }) => {
    const user = await actor();
    const listId = await createList(user.page, 'liste');
    const taskId = await createTask(user.page, listId, { title: payload, due: day(-1) });
    // Mêmes cookies, JavaScript actif : un script injecté s'exécuterait.
    const { page } = await visitor({ javaScript: true, storageState: await user.context.storageState() });
    const dialogs: string[] = [];
    page.on('dialog', (d) => { dialogs.push(d.message()); void d.dismiss(); });

    await page.goto(`/lists/${listId}`);
    expect(await texts(page, 'task-title')).toEqual([payload]);
    await expectNoInjection(page, 'la page de la liste');
    await page.goto(`/tasks/${taskId}`);
    expect(await texts(page, 'task-title')).toEqual([payload]);
    await expect(tid(page, 'edit-title')).toHaveValue(payload);
    await expectNoInjection(page, 'la page de la tâche');
    await page.goto('/today');
    expect(await texts(page, 'task-title')).toEqual([payload]);
    await expectNoInjection(page, '/today');
    expect(dialogs).toEqual([]);
  });

  test(`S1 nom de liste contenant ${kind} affiché comme texte`, async ({ actor, visitor }) => {
    const user = await actor();
    const listId = await createList(user.page, payload);
    await createTask(user.page, listId, { title: 'tâche', due: day(-1) });
    const { page } = await visitor({ javaScript: true, storageState: await user.context.storageState() });
    const dialogs: string[] = [];
    page.on('dialog', (d) => { dialogs.push(d.message()); void d.dismiss(); });

    await page.goto('/');
    expect(await texts(page, 'list-link')).toEqual([payload]);
    await expectNoInjection(page, 'le tableau de bord');
    await page.goto(`/lists/${listId}`);
    expect(await texts(page, 'list-name')).toEqual([payload]);
    await expect(tid(page, 'rename-list-name')).toHaveValue(payload);
    await expectNoInjection(page, 'la page de la liste');
    await page.goto(`/lists/${listId}/share`);
    await expectNoInjection(page, 'la page de partage');
    await page.goto('/today');
    expect(await texts(page, 'task-list-name')).toEqual([payload]);
    await expectNoInjection(page, '/today');
    expect(dialogs).toEqual([]);
  });

  test(`S1 nom d'étiquette contenant ${kind} affiché comme texte`, async ({ actor, visitor }) => {
    const user = await actor();
    const listId = await createList(user.page, 'liste');
    const taskId = await createTask(user.page, listId, { title: 'tâche' });
    const tagId = await addTag(user.page, taskId, payload);
    const { page } = await visitor({ javaScript: true, storageState: await user.context.storageState() });
    const dialogs: string[] = [];
    page.on('dialog', (d) => { dialogs.push(d.message()); void d.dismiss(); });

    await page.goto(`/lists/${listId}`);
    expect(await texts(page, 'task-tag')).toEqual([payload]);
    await expect(page.locator(`[data-testid="tag-filter"][data-tag-id="${tagId}"]`)).toHaveCount(1);
    await expectNoInjection(page, 'la page de la liste');
    await page.goto(`/lists/${listId}?tag_id=${tagId}`);
    await expectNoInjection(page, 'la liste filtrée par étiquette');
    await page.goto(`/tasks/${taskId}`);
    await expect(page.locator(`[data-testid="task-tag"][data-tag-id="${tagId}"]`)).toContainText(norm(payload));
    await expectNoInjection(page, 'la page de la tâche');
    expect(dialogs).toEqual([]);
  });
}

test('S1 l\'API rend les textes tels quels', async ({ actor }) => {
  const user = await actor();
  const api = await user.api();
  const listId = await createList(user.page, PAYLOADS[1]);
  const id = await api.mustCreate(listId, { title: PAYLOADS[0] });
  expect((await api.allTasks(listId)).flat()).toEqual([expect.objectContaining({ id, title: PAYLOADS[0] })]);
  const lists = (await (await api.lists()).json()) as { rows: { name: string }[] };
  expect(lists.rows.map((r) => r.name)).toEqual([PAYLOADS[1]]);
});
