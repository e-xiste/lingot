# Recipe: news feed (merged page), reused columns

"The posts of those I follow" is paged through a join: nothing is written at publication.

```sql
table follows (
  id id primary key,
  follower id not null references auth_user(id) on delete cascade,
  followee id not null references auth_user(id) on delete cascade,
  unique (follower, followee)
);

columns card(p, a) as
  p.id, p.body, p.created_at, a.handle, p.author_id = session.user_id as mine;

view feed() as
  select card(p, a)
  from follows f
  join posts p on p.author_id = f.followee
  join profiles a on a.user_id = p.author_id
  where f.follower = session.user_id and can_see(p.author_id)
  order by p.created_at desc, p.id desc
  page 20;
policy feed: authenticated;
```

- Shape: `from` the table that returns "those I follow" (bounded by its own equality), then the sorted table, reached by an equality with it; sorting on the sorted table alone, ending with its `id`; the following joins return one row at most. A page reads one index entry per followed account, then its rows.
- Your own posts: at sign-up, after `let uid = auth_signup(...)`, `insert into follows (follower, followee) values (:uid, :uid);`; hide that row from the "following" list.
- Posting, following, unfollowing, blocking: one row written, immediate effect; no `in batches`.
- Filtered again at read time (`can_see`): account turned private, blocking.
- **Everything derived from the posts carries the same predicate**: search, hashtags, trends, counters, replies. `lingot check` notes the view that forgets it (`notes`).
- A feed written at publication (one row per reader, `in batches`): only for an order that reading does not recompose (ranking computed at publication).
- `columns name(alias...) as <columns>;`: copied by `select name(p, a), ...` (alone, without `as`) into any view, aliases in order.
