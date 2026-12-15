import fs from 'node:fs';
import readline from 'node:readline';
import path from 'node:path';
import { test, expect, type Visitor } from '../lib/fixtures';
import { createToken, ids, login, open, readAccounts, readPosts, profileCounts, tid, clickNav, type Account } from '../lib/app';
import { Api, type ApiPost } from '../lib/api';
import { charge, consigner, type Measure } from '../lib/charge';
import { DATA_DIR, sleep } from '../lib/env';

/**
 * Groupe « volume » : exige le grand jeu importé. Les attentes viennent de <jeu>.cas.json, vérifié par
 * tools/check-data. Les latences sont des cibles (« visent ») : elles sont consignées dans
 * report-volume-mesures.json, et ne font échouer un test que si STRICT=1.
 */
type Counts = { id: number; email: string; handle: string; post_count: number; follower_count: number; following_count: number };
type Cases = {
  taille: string;
  vedette: Counts & { posts: number[]; followers: string[]; sampleFollowers: number[] };
  comptes: (Counts & { suitVedette: boolean; feed: number[] })[];
  posts: { id: number; author: string; reply_to: number | null; like_count: number; reply_count: number; created_at: string }[];
  max: { user: number; post: number };
};
const CONNECTIONS = Number(process.env.CONNEXIONS || 64);
const SECONDS = Number(process.env.DUREE_S || 15);
const STRICT = process.env.STRICT === '1';

let cases: Cases;
const passwords = new Map<number, string>();
/** Jetons et cookies des comptes ordinaires, ouverts une fois. */
let members: { cookie: string; token: string }[] = [];

test.beforeAll(async () => {
  cases = JSON.parse(fs.readFileSync(`${DATA_DIR}.cas.json`, 'utf8')) as Cases;
  if (cases.taille !== 'grand') throw new Error(`le groupe volume exige le grand jeu ; ${DATA_DIR} est le ${cases.taille} jeu`);
  // Ni l'adresse ni le mot de passe du grand jeu ne contiennent de virgule ou de guillemet.
  const lines = readline.createInterface({ input: fs.createReadStream(path.join(DATA_DIR, 'users.csv')) });
  for await (const line of lines) {
    const [id, , password] = line.split(',', 3);
    passwords.set(Number(id), password);
  }
});

const asAccount = (c: { id: number; email?: string; handle?: string }): Account => ({
  email: c.email ?? `compte${c.id}@example.test`, password: passwords.get(c.id)!, handle: c.handle ?? '', name: '',
});

function target(name: string, m: Measure, p99: number): void {
  consigner(name, { ...m, cible_p99: p99, atteinte: m.p99 < p99 });
  expect(m.erreurs, `${name} : ${m.exemple_erreur ?? ''}`).toBe(0);
  expect(m.requetes).toBeGreaterThan(0);
  if (STRICT) expect(m.p99, `${name} : 99e centile en ms`).toBeLessThan(p99);
}

test('V1-01 Les profils du grand jeu ont leurs compteurs exacts', async ({ visitor }) => {
  const v = await visitor();
  for (const c of [cases.vedette, ...cases.comptes.slice(0, 20)]) {
    expect(await profileCounts(v.page, c.handle), c.handle).toEqual({ posts: c.post_count, followers: c.follower_count, following: c.following_count });
  }
  await open(v.page, `/u/${cases.vedette.handle}`);
  expect(ids(await readPosts(v.page))).toEqual(cases.vedette.posts.slice(0, 20));
  await clickNav(v.page, tid(v.page, 'next-page'));
  expect(ids(await readPosts(v.page))).toEqual(cases.vedette.posts.slice(20, 40));
});

test('V1-02 Le fil de comptes du grand jeu est exact sur deux pages', async ({ visitor }) => {
  for (const c of cases.comptes.slice(0, 5)) {
    const v = await visitor();
    await login(v.page, asAccount(c));
    expect(ids(await readPosts(v.page)), c.handle).toEqual(c.feed.slice(0, 20));
    if (c.feed.length <= 20) continue;
    await clickNav(v.page, tid(v.page, 'next-page'));
    expect(ids(await readPosts(v.page)), c.handle).toEqual(c.feed.slice(20, 40));
  }
});

test('V1-03 Les abonnés de la vedette et des messages isolés sont exacts', async ({ visitor }) => {
  const v = await visitor();
  await login(v.page, asAccount(cases.comptes[0]));
  await open(v.page, `/u/${cases.vedette.handle}/followers`);
  expect(await readAccounts(v.page)).toEqual(cases.vedette.followers.slice(0, 50));
  await clickNav(v.page, tid(v.page, 'next-page'));
  expect(await readAccounts(v.page)).toEqual(cases.vedette.followers.slice(50, 100));
  const api = new Api(await createToken(v.page));
  for (const p of cases.posts) {
    expect(await api.post(p.id)).toMatchObject({
      id: p.id, author: { handle: p.author }, reply_to: p.reply_to, like_count: p.like_count, reply_count: p.reply_count, created_at: p.created_at,
    });
  }
});

/** Ouvre les sessions au premier besoin : Playwright change de processus après un échec et les perd. */
async function openMembers(visitor: () => Promise<Visitor>): Promise<void> {
  if (members.length > 0) return;
  const opened: typeof members = [];
  for (const c of cases.comptes.slice(0, Math.min(CONNECTIONS, cases.comptes.length))) {
    const v = await visitor();
    await login(v.page, asAccount(c));
    const token = await createToken(v.page);
    const cookie = (await v.context.cookies()).map((x) => `${x.name}=${x.value}`).join('; ');
    opened.push({ cookie, token });
    await v.context.close();
  }
  members = opened;
}
const member = (c: number) => members[c % members.length];

test('V2-01 Les comptes ordinaires du grand jeu ouvrent leur session et créent un jeton', async ({ visitor }) => {
  test.setTimeout(600_000);
  await openMembers(visitor);
  expect(members.length).toBeGreaterThan(0);
});

const html = { Accept: 'text/html' };

test('V2-02 Latence du fil', async ({ visitor }) => {
  test.setTimeout(600_000);
  await openMembers(visitor);
  target('fil', await charge(CONNECTIONS, SECONDS, (c) => ({ path: '/', headers: { ...html, Cookie: member(c).cookie }, status: 200 })), 20);
});

test("V2-03 Latence d'un profil", async () => {
  test.setTimeout(180_000);
  const list = [cases.vedette, ...cases.comptes];
  target('profil', await charge(CONNECTIONS, SECONDS, (c, n) => ({ path: `/u/${list[(c * 31 + n) % list.length].handle}`, headers: html, status: 200 })), 20);
});

test("V2-04 Latence de la page d'un message", async () => {
  test.setTimeout(180_000);
  target('message', await charge(CONNECTIONS, SECONDS, (c, n) => ({ path: `/p/${1 + ((c * 15485863 + n * 7919) % cases.max.post)}`, headers: html, status: 200 })), 20);
});

const publish = (token: string, body: string) => ({
  method: 'POST', path: '/api/posts', headers: { Authorization: `Bearer ${token}` }, body: JSON.stringify({ body }), status: 201,
});

test('V2-05 Latence de publication depuis des comptes ordinaires', async ({ visitor }) => {
  test.setTimeout(600_000);
  await openMembers(visitor);
  target('publier', await charge(CONNECTIONS, SECONDS, (c, n) => publish(member(c).token, `mesure ${c} ${n}`)), 100);
});

test('V3-01 Publier devant 50 000 abonnés réussit, atteint leur fil et ne retient pas les autres écritures', async ({ visitor }) => {
  test.setTimeout(600_000);
  await openMembers(visitor);
  const open1 = async (c: { id: number; email?: string; handle?: string }) => {
    const v = await visitor();
    const a = asAccount(c);
    if (!a.handle) {
      // Seul le numéro est connu : la page d'accueil donne l'identifiant public.
      await open(v.page, '/login');
      await tid(v.page, 'login-email').fill(a.email);
      await tid(v.page, 'login-password').fill(a.password);
      await clickNav(v.page, tid(v.page, 'login-submit'));
    } else await login(v.page, a);
    return new Api(await createToken(v.page));
  };
  const star = await open1(cases.vedette);
  const followers = await Promise.all(cases.vedette.sampleFollowers.slice(0, 3).map((id) => open1({ id })));
  let done = false;
  const background = charge(8, 120, (c, n) => publish(member(c).token, `pendant ${c} ${n}`), () => done);
  const arrivals: number[] = [];
  const durations: number[] = [];
  try {
    await sleep(4_000);
    for (let i = 0; i < 5; i++) {
      const t0 = performance.now();
      const post = await star.publish(`à tous ${i}`);
      durations.push(Math.round(performance.now() - t0));
      const answered = performance.now();
      await Promise.all(followers.map(async (f) => {
        await expect.poll(async () => ids((await f.list<ApiPost>('/api/feed', { limit: 100 })).rows).includes(post.id), {
          message: "dans le fil d'un abonné en moins de 5 s", timeout: 5_000, intervals: [100],
        }).toBe(true);
        arrivals.push(Math.round(performance.now() - answered));
      }));
    }
  } finally {
    done = true;
  }
  const others = await background;
  consigner('vedette', { publication_ms: durations, arrivee_ms_max: Math.max(...arrivals), autres_ecritures: others });
  expect(others.erreurs, others.exemple_erreur).toBe(0);
  expect(others.max, "l'écriture d'un autre compte la plus lente, en ms").toBeLessThan(1_000);
});
