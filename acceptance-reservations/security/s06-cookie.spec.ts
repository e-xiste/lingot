import { test, expect, realClock } from '../lib/fixtures';
import { expectPath, login, visit } from '../lib/app';

test.afterAll(realClock);

/**
 * Le nom du cookie de session n'est pas au contrat. On le reconnaît à son effet : tout
 * cookie lisible par un script (sans HttpOnly) ne doit pas suffire à ouvrir la session.
 */
for (const how of ['inscription', 'connexion d\'un client', 'connexion du personnel'] as const) {
  test(`S6 cookie de session HttpOnly après ${how}`, async ({ client, visitor, data }) => {
    const home = how === 'connexion du personnel' ? '/staff/bookings' : '/bookings';
    const fresh = await visitor();
    let cookies;
    if (how === 'connexion du personnel') {
      await login(fresh.page, data.staff[0]);
      await expectPath(fresh.page, home);
      cookies = await fresh.context.cookies();
    } else {
      const user = await client();
      cookies = await user.context.cookies();
      if (how === 'connexion d\'un client') {
        await login(fresh.page, user);
        await expectPath(fresh.page, home);
        cookies = await fresh.context.cookies();
      }
    }
    expect(cookies.filter((c) => c.httpOnly), 'au moins un cookie HttpOnly').not.toHaveLength(0);

    // Contrôle : tous les cookies, recopiés dans un autre navigateur, ouvrent la session.
    const clone = await visitor();
    await clone.context.addCookies(cookies);
    expect(await visit(clone.page, home)).toBe(200);
    await expectPath(clone.page, home);

    // Les cookies sans HttpOnly, seuls, n'ouvrent rien.
    const thief = await visitor();
    const readable = cookies.filter((c) => !c.httpOnly);
    if (readable.length > 0) await thief.context.addCookies(readable);
    await thief.page.goto(home);
    await expectPath(thief.page, '/login');
  });
}

test('S6 un script de la page ne lit aucun cookie qui ouvre la session', async ({ client, visitor }) => {
  const me = await client();
  const view = await visitor({ javaScript: true, storageState: await me.context.storageState() });
  await view.page.goto('/bookings');
  const visible = await view.page.evaluate(() => document.cookie);
  const names = visible.split(';').map((c) => c.trim().split('=')[0]).filter((n) => n !== '');
  const cookies = (await me.context.cookies()).filter((c) => names.includes(c.name));
  const thief = await visitor();
  if (cookies.length > 0) await thief.context.addCookies(cookies);
  await thief.page.goto('/bookings');
  await expectPath(thief.page, '/login');
});
