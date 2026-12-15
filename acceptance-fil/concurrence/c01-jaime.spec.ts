import { test, expect } from '../lib/fixtures';
import { open, postIn, tid } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('C1-01 N comptes aiment en même temps : le compteur augmente de N', async ({ account, crowd }) => {
  const a = await account();
  for (let round = 0; round < 3; round++) {
    const post = await a.api.publish(`tour ${round}`);
    const unread = (await a.api.me()).unread_count;
    await Promise.all(crowd.map((m) => m.api.like(post.id)));
    expect((await a.api.post(post.id)).like_count).toBe(crowd.length);
    expect((await a.api.me()).unread_count).toBe(unread + crowd.length);
  }
});

test('C1-02 Le même compte aime N fois en même temps : le compteur augmente de 1', async ({ account, crowd }) => {
  const a = await account();
  for (let round = 0; round < 3; round++) {
    const post = await a.api.publish(`tour ${round}`);
    await Promise.all(Array.from({ length: 20 }, () => crowd[0].api.like(post.id)));
    expect((await a.api.post(post.id)).like_count).toBe(1);
    expect((await a.api.notifications()).filter((n) => n.post_id === post.id)).toHaveLength(1);
    await Promise.all(Array.from({ length: 20 }, () => crowd[0].api.unlike(post.id)));
    expect((await a.api.post(post.id)).like_count).toBe(0);
    expect((await a.api.me()).unread_count).toBe(0);
  }
});

test('C1-03 Aimer et ne plus aimer se croisent sans fausser le compteur', async ({ account, crowd }) => {
  const a = await account();
  const post = await a.api.publish('croisements');
  const half = crowd.slice(0, 12);
  await Promise.all(half.map((m) => m.api.like(post.id)));
  await Promise.all(crowd.map((m, i) => (i < 12 ? m.api.unlike(post.id) : m.api.like(post.id))));
  expect((await a.api.post(post.id)).like_count).toBe(12);
  expect((await a.api.me()).unread_count).toBe(12);
  // Un même compte alterne : l'état final est libre, mais compteur, état et notification s'accordent.
  const one = crowd[0];
  const solo = await a.api.publish('alternance');
  await Promise.all(Array.from({ length: 20 }, (_, i) => (i % 2 ? one.api.unlike(solo.id) : one.api.like(solo.id))));
  const state = await one.api.post(solo.id);
  expect(state.like_count).toBe(state.is_liked ? 1 : 0);
  expect((await a.api.notifications()).filter((n) => n.post_id === solo.id)).toHaveLength(state.like_count);
});

test('C1-04 Un double envoi du formulaire ne compte qu\'une fois', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('double clic');
  await open(b.page, `/p/${post.id}`);
  const form = await readForm(tid(postIn(b.page, post.id), 'like'));
  const res = await Promise.all(Array.from({ length: 10 }, () => replayForm(b.request, form)));
  for (const r of res) expect(r.status()).toBeLessThan(500);
  expect((await a.api.post(post.id)).like_count).toBe(1);
  expect((await a.api.me()).unread_count).toBe(1);
});
