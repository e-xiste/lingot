import { test, expect, realClock } from '../lib/fixtures';
import {
  DENIED, bookPath, currentRole, expectAnonymous, expectFormError, expectPath, login, logout, newClient, open,
  scrapeRows, signup, slotsPath, tid, visit,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { at, day, iso } from '../lib/env';

test.afterAll(realClock);

test('F1 inscription : session ouverte, redirection vers /bookings, rôle client', async ({ visitor }) => {
  const { page } = await visitor();
  await signup(page, newClient());
  await expectPath(page, '/bookings');
  expect(await currentRole(page), 'l\'inscription crée toujours un client').toBe('client');
  await expect(tid(page, 'logout')).toHaveCount(1);
  expect(await scrapeRows(page), 'aucune réservation pour un nouveau compte').toEqual([]);
});

test('F1 déconnexion : mène à /login et ferme la session', async ({ client }) => {
  const me = await client();
  await logout(me.page);
  await expectPath(me.page, '/login');
  await me.page.goto('/bookings');
  await expectPath(me.page, '/login');
});

test('F1 connexion d\'un client : redirection vers /bookings', async ({ client, visitor }) => {
  const me = await client();
  const { page } = await visitor();
  await login(page, me);
  await expectPath(page, '/bookings');
  expect(await currentRole(page)).toBe('client');
});

test('F1 connexion d\'un membre du personnel et de l\'administrateur : redirection vers /staff/bookings', async ({ visitor, data }) => {
  for (const user of [data.staff[0], data.admin]) {
    const { page } = await visitor();
    await login(page, user);
    await expectPath(page, '/staff/bookings');
    expect(await currentRole(page), `rôle de ${user.email}`).toBe(user.role);
    await expect(tid(page, 'logout')).toHaveCount(1);
  }
});

test('F1 après l\'import, un client du fichier se connecte avec son mot de passe', async ({ visitor, data }) => {
  const { page } = await visitor();
  const someone = data.clients[0];
  await login(page, someone);
  await expectPath(page, '/bookings');
  expect(await currentRole(page)).toBe('client');
});

test('F1 mauvais mot de passe : form-error, pas de session', async ({ client, visitor }) => {
  const me = await client();
  const { page } = await visitor();
  await login(page, { email: me.email, password: `${me.password}x` });
  await expectFormError(page);
  await expectAnonymous(page);
});

test('F1 adresse inconnue : form-error, pas de session', async ({ visitor }) => {
  const { page } = await visitor();
  await login(page, newClient('inconnu'));
  await expectFormError(page);
  await expectAnonymous(page);
});

const REFUSED: [string, (c: ReturnType<typeof newClient>) => void][] = [
  ['nom vide', (c) => { c.name = ''; }],
  ['nom de 101 caractères', (c) => { c.name = 'n'.repeat(101); }],
  ['mot de passe de 7 caractères', (c) => { c.password = 'Abcdef7'; }],
  ['mot de passe vide', (c) => { c.password = ''; }],
];
for (const [what, spoil] of REFUSED) {
  test(`F1 inscription refusée : ${what}`, async ({ visitor }) => {
    const { page } = await visitor();
    const c = newClient();
    spoil(c);
    await signup(page, c);
    await expectFormError(page);
    await expectAnonymous(page);
    // Rien n'est enregistré : ces identifiants n'ouvrent aucune session.
    const again = await visitor();
    await login(again.page, c);
    await expectFormError(again.page);
    await expectAnonymous(again.page);
  });
}

const ACCEPTED: [string, (c: ReturnType<typeof newClient>) => void][] = [
  ['nom d\'un caractère', (c) => { c.name = 'A'; }],
  ['nom de 100 caractères', (c) => { c.name = 'n'.repeat(100); }],
  ['nom de 100 caractères accentués', (c) => { c.name = 'é'.repeat(100); }],
  ['mot de passe de 8 caractères', (c) => { c.password = 'Abcdefg8'; }],
];
for (const [what, shape] of ACCEPTED) {
  test(`F1 inscription acceptée : ${what}`, async ({ visitor }) => {
    const { page } = await visitor();
    const c = newClient();
    shape(c);
    await signup(page, c);
    await expectPath(page, '/bookings');
    const again = await visitor();
    await login(again.page, c);
    await expectPath(again.page, '/bookings');
  });
}

test('F1 adresse déjà prise, même avec une autre casse : form-error, le premier compte est intact', async ({ client, visitor }) => {
  const me = await client('unique');
  for (const email of [me.email, me.email.toUpperCase()]) {
    const { page } = await visitor();
    await signup(page, { name: 'Doublon', email, password: 'Autre-motdepasse-9' });
    await expectFormError(page);
    await expectAnonymous(page);
  }
  // Le mot de passe du premier compte n'a pas été remplacé.
  const { page } = await visitor();
  await login(page, me);
  await expectPath(page, '/bookings');
  const intruder = await visitor();
  await login(intruder.page, { email: me.email, password: 'Autre-motdepasse-9' });
  await expectFormError(intruder.page);
});

test('F1 /login porte le lien forgot-link vers /forgot', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/login');
  const href = await tid(page, 'forgot-link').getAttribute('href');
  expect(new URL(href ?? '', page.url()).pathname).toBe('/forgot');
});

test('F1 pages publiques ouvertes à un visiteur anonyme', async ({ visitor }) => {
  const { page } = await visitor();
  for (const path of ['/', '/signup', '/login', '/forgot', '/static/app.css']) {
    expect(await visit(page, path), `GET ${path}`).toBe(200);
  }
});

test('F1 un visiteur anonyme est redirigé vers /login pour toute page protégée', async ({ visitor, data }) => {
  const { page } = await visitor();
  const staffId = data.staff[0].id;
  const booking = data.case('confirmed_far').id;
  const paths = [
    '/bookings',
    `/bookings/${booking}`,
    '/settings',
    slotsPath(SVC.vidange, { date: day(20), staff_id: staffId }),
    bookPath(SVC.vidange, staffId, iso(at(20, '10:00'))),
    '/staff/bookings',
    `/staff/planning?date=${day(0)}&staff_id=${staffId}`,
    '/admin/services',
    `/admin/services/${SVC.vidange}`,
    '/admin/codes',
    `/admin/stats?from=${day(0)}&to=${day(0)}`,
  ];
  for (const path of paths) {
    await page.goto(path);
    await expectPath(page, '/login');
  }
});

test('F1 un client n\'ouvre ni l\'espace du personnel ni l\'administration : 403 ou 404', async ({ client, data }) => {
  const me = await client();
  const staffId = data.staff[0].id;
  for (const path of [
    '/staff/bookings',
    `/staff/planning?date=${day(0)}&staff_id=${staffId}`,
    '/admin/services',
    `/admin/services/${SVC.vidange}`,
    '/admin/codes',
    `/admin/stats?from=${day(0)}&to=${day(0)}`,
  ]) {
    expect(DENIED, `GET ${path}`).toContain(await visit(me.page, path));
  }
});

test('F1 un membre du personnel n\'ouvre pas l\'administration : 403 ou 404', async ({ staff }) => {
  const s = await staff();
  for (const path of ['/admin/services', `/admin/services/${SVC.vidange}`, '/admin/codes', `/admin/stats?from=${day(0)}&to=${day(0)}`]) {
    expect(DENIED, `GET ${path}`).toContain(await visit(s.page, path));
  }
});

test('F1 seul un client ouvre les pages de réservation : 403 ou 404 pour le personnel et l\'administrateur', async ({ staff, admin, data }) => {
  const staffId = data.staff[0].id;
  for (const actor of [await staff(), await admin()]) {
    for (const path of [
      '/bookings',
      slotsPath(SVC.vidange, { date: day(20), staff_id: staffId }),
      bookPath(SVC.vidange, staffId, iso(at(20, '10:00'))),
    ]) {
      expect(DENIED, `GET ${path} par ${actor.email}`).toContain(await visit(actor.page, path));
    }
  }
});

test('F1 toute page d\'un utilisateur connecté porte logout et current-user', async ({ client, staff, admin, data }) => {
  const staffId = data.staff[0].id;
  const scenes: [Awaited<ReturnType<typeof client>>, string, string[]][] = [
    [await client(), 'client', ['/', '/bookings', '/settings', slotsPath(SVC.vidange, { date: day(20), staff_id: staffId })]],
    [await staff(), 'staff', ['/', '/settings', '/staff/bookings', `/staff/planning?date=${day(0)}&staff_id=${staffId}`]],
    [await admin(), 'admin', ['/', '/settings', '/staff/bookings', '/admin/services', '/admin/codes', `/admin/stats?from=${day(0)}&to=${day(0)}`]],
  ];
  for (const [actor, role, paths] of scenes) {
    for (const path of paths) {
      await open(actor.page, path);
      expect(await currentRole(actor.page), `current-user sur ${path}`).toBe(role);
      await expect(tid(actor.page, 'logout'), `logout sur ${path}`).toHaveCount(1);
    }
  }
});
