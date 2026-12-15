import { test, expect, type Actor } from '../lib/fixtures';
import { hasSession, open, pathOf, postIn, tid, newAccount, signup, fillSignup, setField, visit } from '../lib/app';
import { csrfForgeries, readForm, replayForm, type FormSnapshot } from '../lib/forms';

/**
 * Chaque test rejoue un vrai formulaire avec les cookies de la victime, mais depuis un autre site.
 * Seul l'effet est jugé : le statut du refus est libre.
 */
type State = () => Promise<unknown>;

async function attack(victim: Actor, forms: () => Promise<{ form: FormSnapshot; attacker?: FormSnapshot }>, state: State, values?: Record<string, string>): Promise<void> {
  const before = await state();
  const { form, attacker } = await forms();
  for (const f of csrfForgeries(form, attacker)) {
    await replayForm(victim.request, f.form, { ...f.opts, values });
    expect(await state(), `${f.label} : rien n'est modifié`).toEqual(before);
  }
  // Contrôle : la même demande, depuis le site et avec son jeton, a bien un effet.
  await replayForm(victim.request, form, { values });
  expect(await state(), "le formulaire légitime, lui, agit").not.toEqual(before);
}

const at = async (a: Actor, path: string, control: (a: Actor) => ReturnType<typeof tid>) => {
  await open(a.page, path);
  return readForm(control(a));
};

test('S2-01 Publier', async ({ account }) => {
  const [a, x] = [await account(), await account()];
  const form = (u: Actor) => at(u, '/', (y) => tid(y.page, 'post-submit'));
  await attack(a, async () => ({ form: await form(a), attacker: await form(x) }), async () => (await a.api.me()).post_count, { 'post-body': 'forgé' });
});

test('S2-02 Répondre', async ({ account }) => {
  const [a, x] = [await account(), await account()];
  const post = await x.api.publish('cible');
  const form = (u: Actor) => at(u, `/p/${post.id}`, (y) => tid(y.page, 'reply-submit'));
  await attack(a, async () => ({ form: await form(a), attacker: await form(x) }), async () => (await a.api.post(post.id)).reply_count, { 'reply-body': 'forgé' });
});

test('S2-03 Aimer et ne plus aimer', async ({ account }) => {
  const [a, x] = [await account(), await account()];
  const post = await x.api.publish('cible');
  const form = (u: Actor, button: string) => at(u, `/p/${post.id}`, (y) => tid(postIn(y.page, post.id), button));
  const state = async () => (await a.api.post(post.id)).is_liked;
  await attack(a, async () => ({ form: await form(a, 'like'), attacker: await form(x, 'like') }), state);
  await x.api.like(post.id);
  await attack(a, async () => ({ form: await form(a, 'unlike'), attacker: await form(x, 'unlike') }), state);
});

test('S2-04 Suivre et ne plus suivre', async ({ account }) => {
  const [a, x, t] = [await account(), await account(), await account()];
  const form = (u: Actor, button: string) => at(u, `/u/${t.handle}`, (y) => tid(y.page, button));
  const state = async () => (await a.api.user(t.handle)).is_followed;
  await attack(a, async () => ({ form: await form(a, 'follow'), attacker: await form(x, 'follow') }), state);
  await x.api.follow(t.handle);
  await attack(a, async () => ({ form: await form(a, 'unfollow'), attacker: await form(x, 'unfollow') }), state);
});

test('S2-05 Supprimer un message', async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('à garder');
  await attack(a, async () => ({ form: await at(a, `/p/${post.id}`, (y) => tid(postIn(y.page, post.id), 'delete')) }), async () => (await a.api.me()).post_count);
});

test('S2-06 Tout marquer comme lu', async ({ account }) => {
  const [a, x] = [await account(), await account()];
  await x.api.follow(a.handle);
  const form = (u: Actor) => at(u, '/notifications', (y) => tid(y.page, 'mark-all-read'));
  await a.api.follow(x.handle); // le bouton existe aussi chez l'attaquant
  await attack(a, async () => ({ form: await form(a), attacker: await form(x) }), async () => (await a.api.me()).unread_count);
});

test('S2-07 Créer un jeton', async ({ account }) => {
  const a = await account();
  const form = await at(a, '/settings', (y) => tid(y.page, 'create-token'));
  for (const f of csrfForgeries(form)) {
    const res = await replayForm(a.request, f.form, f.opts);
    expect(await res.text(), `${f.label} : aucun jeton rendu`).not.toMatch(/data-testid=["']?token-value/);
    await visit(a.page, '/settings');
    await expect(tid(a.page, 'token-value'), f.label).toHaveCount(0);
  }
});

test('S2-08 Se déconnecter', async ({ account }) => {
  const a = await account();
  const form = await at(a, '/', (y) => tid(y.page, 'logout').first());
  for (const f of csrfForgeries(form)) {
    await replayForm(a.request, f.form, f.opts);
    expect(await hasSession(a.page), `${f.label} : la session reste ouverte`).toBe(true);
  }
});

test('S2-09 Se connecter et s\'inscrire', async ({ visitor }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  const v = await visitor();
  await open(v.page, '/login');
  const login = await readForm(tid(v.page, 'login-submit'));
  for (const f of csrfForgeries(login)) {
    await replayForm(v.request, f.form, { ...f.opts, values: { 'login-email': c.email, 'login-password': c.password } });
    expect(await hasSession(v.page), `connexion, ${f.label}`).toBe(false);
  }
  const fresh = newAccount();
  await open(v.page, '/signup');
  await fillSignup(v.page, fresh);
  const form = await readForm(tid(v.page, 'signup-submit'));
  for (const f of csrfForgeries(form)) {
    await replayForm(v.request, f.form, f.opts);
    expect(await visit(v.page, `/u/${fresh.handle}`), `inscription, ${f.label}`).toBe(404);
  }
});

test("S2-10 Une simple visite d'adresse ne déclenche aucune action", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await b.api.publish('cible');
  const mine = await a.api.publish('le mien');
  await b.api.follow(a.handle);
  const forms = [
    await at(a, `/p/${post.id}`, (y) => tid(postIn(y.page, post.id), 'like')),
    await at(a, `/p/${mine.id}`, (y) => tid(postIn(y.page, mine.id), 'delete')),
    await at(a, `/u/${b.handle}`, (y) => tid(y.page, 'follow')),
    await at(a, '/notifications', (y) => tid(y.page, 'mark-all-read')),
    await at(a, '/', (y) => tid(y.page, 'logout').first()),
  ];
  await setField(tid(a.page, 'post-body'), 'par simple visite');
  forms.push(await readForm(tid(a.page, 'post-submit')));
  for (const f of forms) await replayForm(a.request, { ...f, method: 'get' }, { drop: csrfForgeries(f)[0].opts.drop, crossSite: true });
  expect(await hasSession(a.page), `la session reste ouverte (${pathOf(a.page)})`).toBe(true);
  expect(await a.api.me()).toMatchObject({ post_count: 1, following_count: 0, unread_count: 1 });
  expect(await a.api.post(post.id)).toMatchObject({ like_count: 0 });
});
