# Recette : fil d'actualité (page fusionnée), colonnes reprises

« Les messages de ceux que je suis » se pagine par jointure : rien n'est écrit à la publication.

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

- Forme : `from` la table qui rend « ceux que je suis » (bornée par sa propre égalité), puis la table triée, atteinte par une égalité avec elle ; tri sur la table triée seule, fini par son `id` ; les jointures suivantes rendent une ligne au plus. Une page lit une entrée d'index par compte suivi, puis ses lignes.
- Ses propres messages : à l'inscription, après `let uid = auth_signup(...)`, `insert into follows (follower, followee) values (:uid, :uid);` ; cache cette ligne de la liste « abonnements ».
- Publier, suivre, ne plus suivre, bloquer : une ligne écrite, effet immédiat ; aucun `in batches`.
- Refiltre à la lecture (`can_see`) : compte devenu privé, blocage.
- **Tout ce qui dérive des messages porte le même prédicat** : recherche, mots-dièse, tendances, compteurs, réponses. `lingot check` note la vue qui l'oublie (`notes`).
- Fil écrit à la publication (une ligne par lecteur, `in batches`) : seulement pour un ordre que la lecture ne recompose pas (classement calculé à la publication).
- `columns nom(alias...) as <colonnes>;` : recopiée par `select nom(p, a), ...` (seule, sans `as`) dans toute vue, alias dans l'ordre.
