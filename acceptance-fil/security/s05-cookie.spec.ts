import { test, expect } from '../lib/fixtures';
import { hasSession } from '../lib/app';

test('S5-01 Le cookie de session est HttpOnly', async ({ account, visitor }) => {
  const a = await account();
  const cookies = await a.context.cookies();
  expect(cookies.length, 'la session tient à un cookie').toBeGreaterThan(0);
  // Un cookie est de session si la session se perd sans lui ; les autres sont libres.
  let session = 0;
  for (const c of cookies) {
    const v = await visitor();
    await v.context.addCookies(cookies.filter((x) => x !== c));
    if (await hasSession(v.page)) continue;
    session++;
    expect(c.httpOnly, `cookie ${c.name}`).toBe(true);
  }
  expect(session, 'un cookie porte la session').toBeGreaterThan(0);
});

test("S5-02 Le cookie de session ne se devine pas et change d'un compte à l'autre", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const other = new Map((await b.context.cookies()).map((c) => [c.name, c.value]));
  const long = (await a.context.cookies()).filter((c) => c.httpOnly && c.value.length >= 16 && other.get(c.name) !== c.value);
  expect(long.length, 'un cookie HttpOnly de 16 caractères au moins, propre à la session').toBeGreaterThan(0);
});
