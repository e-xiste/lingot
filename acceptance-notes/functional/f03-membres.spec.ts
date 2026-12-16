import { test, expect, type Actor } from '../lib/fixtures';
import {
  expectFormError, expectHidden, expectPath, memberRow, open, readMembers, readNotebooks, setField, submit, tid,
} from '../lib/app';
import { expectError } from '../lib/api';
import { readForm, replayForm } from '../lib/forms';
import { cmpCodePoints, uid } from '../lib/env';

async function inviteByPage(owner: Actor, nb: number, email: string, role: string): Promise<void> {
  await open(owner.page, `/notebooks/${nb}/members`);
  await setField(tid(owner.page, 'invite-email'), email);
  await tid(owner.page, 'invite-role').selectOption(role);
  await submit(owner.page, tid(owner.page, 'invite-submit'));
}

test("F3-01 L'owner invite un compte par son adresse, en toute casse ; il est membre aussitôt", async ({ account }) => {
  const [owner, guest] = [await account(), await account({ email: `Invite.${uid()}@Example.test` })];
  const nb = await owner.api.createNotebook('Invitations');
  await inviteByPage(owner, nb.id, guest.email.toUpperCase(), 'reader');
  await open(owner.page, `/notebooks/${nb.id}/members`);
  const rows = await readMembers(owner.page);
  expect(rows.map((r) => [r.email, r.role])).toEqual([[owner.email, 'owner'], [guest.email.toLowerCase(), 'reader']]);
  expect(rows[1].text).toContain(guest.name);
  await open(guest.page, '/');
  expect((await readNotebooks(guest.page)).map((r) => [r.id, r.role])).toEqual([[nb.id, 'reader']]);
  await open(guest.page, `/notebooks/${nb.id}`);
  await expect(tid(guest.page, 'my-role')).toHaveAttribute('data-role', 'reader');
});

test("F3-02 Inviter une adresse sans compte, un membre, ou avec un rôle invalide est refusé", async ({ team, account }) => {
  const { nb, owner, editor } = await team();
  const before = await owner.api.members(nb.id);
  for (const [label, email] of [['adresse sans compte', `inconnu-${uid()}@example.test`], ['déjà membre', editor.email], ["l'owner", owner.email]]) {
    await test.step(label, async () => {
      await inviteByPage(owner, nb.id, email, 'reader');
      await expectFormError(owner.page);
    });
  }
  const other = await account();
  for (const role of ['owner', 'admin', '']) {
    await open(owner.page, `/notebooks/${nb.id}/members`);
    await setField(tid(owner.page, 'invite-email'), other.email);
    const form = await readForm(tid(owner.page, 'invite-submit'));
    const field = form.fields.find((f) => f.testid === 'invite-role')!;
    const res = await replayForm(owner.request, { ...form, fields: form.fields.map((f) => (f === field ? { ...f, value: role } : f)) });
    expect(res.status(), `rôle « ${role} »`).toBeLessThan(500);
  }
  expect(await owner.api.members(nb.id)).toEqual(before);
  for (const [body, label] of [[{ email: `inconnu-${uid()}@example.test`, role: 'reader' }, 'sans compte'], [{ email: editor.email.toUpperCase(), role: 'reader' }, 'membre'],
    [{ email: other.email, role: 'owner' }, 'owner'], [{ email: other.email, role: 'admin' }, 'admin'], [{ email: other.email }, 'sans rôle'], [{ role: 'reader' }, 'sans adresse']] as const) {
    expectError(await owner.api.call('POST', `/api/notebooks/${nb.id}/members`, body), 400, 'invalid', label);
  }
  expect(await owner.api.members(nb.id)).toEqual(before);
});

test("F3-03 L'owner change un rôle entre editor et reader, par la page et par l'API", async ({ team }) => {
  const { nb, owner, editor, reader } = await team();
  await open(owner.page, `/notebooks/${nb.id}/members`);
  await memberRow(owner.page, reader.id).getByTestId('role-select').selectOption('editor');
  await submit(owner.page, memberRow(owner.page, reader.id).getByTestId('role-submit'));
  await open(owner.page, `/notebooks/${nb.id}/members`);
  await expect(memberRow(owner.page, reader.id)).toHaveAttribute('data-role', 'editor');
  expect((await reader.api.notebook(nb.id)).role).toBe('editor');
  const m = await owner.api.setRole(nb.id, editor.id, 'reader');
  expect(m).toMatchObject({ user_id: editor.id, email: editor.email, name: editor.name, role: 'reader' });
  expect((await editor.api.notebook(nb.id)).role).toBe('reader');
  expectError(await owner.api.call('PATCH', `/api/notebooks/${nb.id}/members/${owner.id}`, { role: 'reader' }), 400, 'invalid', "rôle de l'owner");
  expectError(await owner.api.call('PATCH', `/api/notebooks/${nb.id}/members/${editor.id}`, { role: 'owner' }), 400, 'invalid', 'owner');
  expectError(await owner.api.call('PATCH', `/api/notebooks/${nb.id}/members/${editor.id}`, { role: 'chef' }), 400, 'invalid', 'chef');
  expectError(await owner.api.call('PATCH', `/api/notebooks/${nb.id}/members/999999999`, { role: 'reader' }), 404, 'not_found', 'inexistant');
  expect((await owner.api.notebook(nb.id)).role).toBe('owner');
});

test("F3-04 Un membre retiré perd l'accès aussitôt ; ses notes et versions restent", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const note = await editor.api.createNote(nb.id, { title: 'De editor', body: 'v1' });
  await editor.api.putNote(note.id, 'De editor', 'v2', 1);
  await open(owner.page, `/notebooks/${nb.id}/members`);
  await submit(owner.page, memberRow(owner.page, editor.id).getByTestId('remove-member'));
  await open(owner.page, `/notebooks/${nb.id}/members`);
  expect((await readMembers(owner.page)).map((r) => r.userId)).not.toContain(editor.id);
  await expectHidden(editor.page, `/notebooks/${nb.id}`);
  await expectHidden(editor.page, `/notes/${note.id}`);
  expectError(await editor.api.call('GET', `/api/notes/${note.id}`), 404, 'not_found');
  expectError(await editor.api.call('POST', `/api/notebooks/${nb.id}/notes`, { title: 't', body: '' }), 404, 'not_found');
  const kept = await owner.api.note(note.id);
  expect(kept).toMatchObject({ author: { email: editor.email }, version: 2, body: 'v2' });
  expect((await owner.api.versions(note.id)).map((v) => v.author.email)).toEqual([editor.email, editor.email]);
  await owner.api.removeMember(nb.id, (await owner.api.members(nb.id)).find((m) => m.role === 'reader')!.user_id);
  expect((await owner.api.members(nb.id)).map((m) => m.role)).toEqual(['owner']);
  expectError(await owner.api.call('DELETE', `/api/notebooks/${nb.id}/members/${owner.id}`), 400, 'invalid', "retirer l'owner");
  expectError(await owner.api.call('DELETE', `/api/notebooks/${nb.id}/members/999999999`), 404, 'not_found', 'inexistant');
});

test('F3-05 Un editor ou un reader quitte le carnet par la page ; l\'owner ne le peut pas', async ({ team }) => {
  const { nb, owner, editor, reader } = await team();
  for (const who of [editor, reader]) {
    await open(who.page, `/notebooks/${nb.id}/members`);
    await submit(who.page, tid(who.page, 'leave'));
    await expectPath(who.page, '/');
    expect(await readNotebooks(who.page)).toEqual([]);
    await expectHidden(who.page, `/notebooks/${nb.id}`);
  }
  await open(owner.page, `/notebooks/${nb.id}/members`);
  await expect(tid(owner.page, 'leave'), "pas de bouton leave pour l'owner").toHaveCount(0);
  expectError(await owner.api.call('DELETE', `/api/notebooks/${nb.id}/members/${owner.id}`), 400, 'invalid');
  expect((await owner.api.members(nb.id)).map((m) => m.user_id)).toEqual([owner.id]);
});

test("F3-06 Quitter par l'API : un membre se retire lui-même", async ({ team }) => {
  const { nb, owner, reader, editor } = await team();
  const r = await reader.api.call('DELETE', `/api/notebooks/${nb.id}/members/${reader.id}`);
  expect(r.status).toBe(204);
  expectError(await reader.api.call('GET', `/api/notebooks/${nb.id}`), 404, 'not_found');
  await owner.api.invite(nb.id, reader.email, 'reader');
  expectError(await editor.api.call('DELETE', `/api/notebooks/${nb.id}/members/${reader.id}`), 403, 'forbidden', "l'editor retire un membre");
  expect((await owner.api.members(nb.id)).map((m) => m.user_id).sort()).toEqual([owner.id, editor.id, reader.id].sort());
});

test("F3-07 Transférer la propriété : le membre devient owner, l'ancien owner devient editor", async ({ team }) => {
  const { nb, owner, editor, reader } = await team();
  await open(owner.page, `/notebooks/${nb.id}/members`);
  await submit(owner.page, memberRow(owner.page, reader.id).getByTestId('transfer-owner'));
  expect((await reader.api.notebook(nb.id)).role).toBe('owner');
  expect((await owner.api.notebook(nb.id)).role).toBe('editor');
  const roles = (await reader.api.members(nb.id)).map((m) => [m.user_id, m.role]);
  expect(roles.filter(([, r]) => r === 'owner')).toEqual([[reader.id, 'owner']]);
  expect(roles[0]).toEqual([reader.id, 'owner']);
  const back = await reader.api.transfer(nb.id, editor.id);
  expect(back).toMatchObject({ id: nb.id, role: 'editor' });
  expect((await editor.api.notebook(nb.id)).role).toBe('owner');
  expect((await owner.api.notebook(nb.id)).role).toBe('editor');
});

test('F3-08 Transférer à un non-membre ou à soi-même est refusé', async ({ team, data }) => {
  const { nb, owner } = await team();
  for (const [label, body] of [['non-membre', { user_id: data.user('seul').id }], ['soi-même', { user_id: owner.id }], ['inexistant', { user_id: 999999999 }], ['sans champ', {}], ['texte', { user_id: 'x' }]] as const) {
    expectError(await owner.api.call('POST', `/api/notebooks/${nb.id}/owner`, body), 400, 'invalid', label);
  }
  expect((await owner.api.notebook(nb.id)).role).toBe('owner');
  expect((await owner.api.members(nb.id)).filter((m) => m.role === 'owner').map((m) => m.user_id)).toEqual([owner.id]);
});

test("F3-09 La page des membres : owner d'abord puis par adresse ; boutons de l'owner sur chaque ligne sauf la sienne", async ({ account }) => {
  const owner = await account({ email: `zz-${uid()}@example.test` });
  const others = [await account({ email: `b-${uid()}@example.test` }), await account({ email: `a-${uid()}@example.test` }), await account({ email: `_-${uid()}@example.test` })];
  const nb = await owner.api.createNotebook('Ordre');
  for (const [i, o] of others.entries()) o.id = (await owner.api.invite(nb.id, o.email, i % 2 ? 'editor' : 'reader')).user_id;
  const sorted = others.slice().sort((x, y) => cmpCodePoints(x.email, y.email));
  await open(owner.page, `/notebooks/${nb.id}/members`);
  const rows = await readMembers(owner.page);
  expect(rows.map((r) => r.email)).toEqual([owner.email, ...sorted.map((o) => o.email)]);
  expect(rows[0].controls).toEqual([]);
  for (const r of rows.slice(1)) expect(r.controls).toEqual(['role-select', 'role-submit', 'remove-member', 'transfer-owner']);
  for (const id of ['invite-email', 'invite-role', 'invite-submit']) await expect(tid(owner.page, id)).toHaveCount(1);
  expect((await tid(owner.page, 'invite-role').locator('option').evaluateAll((os) => os.map((o) => (o as HTMLOptionElement).value))).sort()).toEqual(['editor', 'reader']);
  const api = await owner.api.members(nb.id);
  expect(api.map((m) => m.email)).toEqual(rows.map((r) => r.email));
  expect(api[0]).toMatchObject({ email: owner.email, name: owner.name, role: 'owner' });
  for (const who of others) {
    await open(who.page, `/notebooks/${nb.id}/members`);
    const seen = await readMembers(who.page);
    expect(seen.map((r) => r.email)).toEqual(rows.map((r) => r.email));
    for (const r of seen) expect(r.controls, `${who.email} ne voit aucun bouton de l'owner`).toEqual([]);
    for (const id of ['invite-email', 'invite-submit']) await expect(tid(who.page, id)).toHaveCount(0);
    await expect(tid(who.page, 'leave')).toHaveCount(1);
  }
});

test('F3-10 Les membres importés : rôles, adresses et noms du fichier', async ({ imported, data }) => {
  const ana = await imported('ana');
  for (const key of ['grand', 'partage', 'balise']) {
    const nb = data.nb(key);
    const expected = data.membersOf(nb);
    await open(ana.page, `/notebooks/${nb}/members`);
    const rows = await readMembers(ana.page);
    expect(rows.map((r) => [r.userId, r.email, r.role])).toEqual(expected.map((m) => [m.id, m.email.toLowerCase(), m.role]));
    for (const [i, r] of rows.entries()) expect(r.text.replace(/\s+/g, ' ')).toContain(expected[i].name.replace(/\s+/g, ' '));
    expect((await ana.api.members(nb)).map((m) => [m.user_id, m.email, m.name, m.role])).toEqual(expected.map((m) => [m.id, m.email.toLowerCase(), m.name, m.role]));
  }
});
