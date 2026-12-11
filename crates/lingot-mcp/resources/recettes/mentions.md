# Recette : notifier les comptes nommés dans un tableau JSON (mentions)

```sql
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  handle text not null,
  unique (user_id), unique (handle)
);
table notifications (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  post_id id not null references posts(id) on delete cascade,
  unique (user_id, post_id)
);

action publish(body text, mentions json = null) as
begin
  check length(:body) between 1 and 500 else 'body_length';
  let post_id = insert into posts (body) values (:body) returning id;
  insert into notifications (user_id, post_id)
    select x.user_id, :post_id
    from json_each(:mentions, '') e
    join profiles x on x.handle = json_text(e.value, '')
    where x.user_id <> session.user_id
    on conflict do nothing;
  return :post_id as id;
end;
policy publish: authenticated unscoped (profiles);
```

- `mentions` : un tableau de noms (`["zoe", "max"]`) ou d'identifiants (`join profiles x on x.id = json_id(e.value, '')`), envoyé par l'API ou un module client, ou tiré du texte par une `extern function` (recette `extensions`) : `let refs = find_refs(:body);`.
- La jointure lit les lignes d'autres comptes : E0409 sans dérogation. `unscoped (profiles)`, après la règle, la déclare ; `lingot access` dit en tête la table lue et où va chaque colonne. Admise pour une table à colonne de compte ; jamais `auth_user` (passe par ta table de profils), ni sous `public`.
- N'écris ainsi que ce qu'un inconnu peut provoquer : une notification, pas un droit.
- Nom inconnu, doublon : aucune ligne. Plus de 10 000 éléments : `too_costly`. Autres règles de `json_each` : recette `flux`.
- Afficher : `{{links p.body mention='/u/' tag='/tag/'}}` (recette `gabarits`).
