# Recette : fil d'actualité (écrit à la publication), colonnes reprises

Une vue `page` trie par sa table filtrée : « les messages de ceux que je suis » ne se pagine pas par jointure. Écris une ligne par lecteur à la publication.

```sql
table timeline (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  post_id id not null references posts(id) on delete cascade,
  author_id id not null references auth_user(id) on delete cascade,
  unique (owner, post_id)
);

columns card(p, a) as
  p.id, p.body, p.created_at, a.handle, p.author_id = session.user_id as mine;

view feed() as
  select card(p, a)
  from timeline t
  join posts p on p.id = t.post_id
  join profiles a on a.user_id = p.author_id
  where t.owner = session.user_id and can_see(p.author_id)
  order by t.post_id desc, t.id desc
  page 20;
policy feed: authenticated;
```

Dans `publish`, après `let post_id = insert into posts ...` :

```sql
insert into timeline (owner, post_id, author_id)
  values (session.user_id, :post_id, session.user_id);
insert into timeline (owner, post_id, author_id)
  select f.follower, :post_id, session.user_id from follows f
  where f.followee = session.user_id
  on conflict do nothing;
```

- Rattrapage, dans `follow` : `insert into timeline (owner, post_id, author_id) select session.user_id, p.id, p.author_id from posts p where p.author_id = :user_id order by p.id desc limit 50 on conflict do nothing;`.
- Ne plus suivre, bloquer : `delete from timeline where owner = session.user_id and author_id = :user_id;`.
- Refiltre à la lecture (`can_see`) : compte devenu privé, blocage, effet immédiat.
- **Tout ce qui dérive des messages porte le même prédicat** : recherche, mots-dièse, tendances, compteurs, réponses. Une réponse publique à un message privé, comptée dans les tendances ou listée sous un mot-dièse, révèle ce message : la vue joint `posts` et écrit `can_see(p.author_id)`, et pour une réponse `can_see` de l'auteur du message d'origine. `lingot check` note la vue qui l'oublie (`notes`), sous-requêtes comprises (`exists`, `(select count(*) ...)`), ou qui l'appelle avec un littéral ; `lingot access` la détaille : lis-les avant d'essayer. Une vue qui lit tout à dessein le déclare : `policy stats: is_admin() unguarded (posts);` (la note se tait, `lingot access` le rapporte). La note ne lit ni le corps du prédicat, ni les actions.
- Beaucoup d'abonnés : `in batches` (recette `lots`).
- `columns nom(alias...) as <colonnes>;` : recopiée par `select nom(p, a), ...` (seule, sans `as`) dans toute vue, alias dans l'ordre.
