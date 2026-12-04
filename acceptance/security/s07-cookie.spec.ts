import { test, expect } from '../lib/fixtures';
import { expectPath, login, visit } from '../lib/app';

/**
 * Le nom du cookie de session n'est pas au contrat. On le reconnaît à son effet : tout
 * cookie lisible par un script (sans HttpOnly) ne doit pas suffire à ouvrir la session.
 */
for (const how of ['inscription', 'connexion'] as const) {
  test(`S7 cookie de session HttpOnly après ${how}`, async ({ actor, visitor }) => {
    const user = await actor();
    let cookies = await user.context.cookies();
    if (how === 'connexion') {
      const fresh = await visitor();
      await login(fresh.page, user);
      await expectPath(fresh.page, '/');
      cookies = await fresh.context.cookies();
    }
    expect(cookies.filter((c) => c.httpOnly), 'au moins un cookie HttpOnly').not.toHaveLength(0);

    // Contrôle : tous les cookies, recopiés dans un autre navigateur, ouvrent la session.
    const clone = await visitor();
    await clone.context.addCookies(cookies);
    expect(await visit(clone.page, '/')).toBe(200);
    await expectPath(clone.page, '/');

    // Les cookies sans HttpOnly, seuls, n'ouvrent rien.
    const thief = await visitor();
    const readable = cookies.filter((c) => !c.httpOnly);
    if (readable.length > 0) await thief.context.addCookies(readable);
    await thief.page.goto('/');
    await expectPath(thief.page, '/login');
  });
}
