# Recette : mettre à jour sur conflit (`do update`)

La ligne qui porte déjà la clé `unique` est mise à jour au lieu d'être ignorée.

```sql
table prices (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  ref text not null,
  price decimal(2),
  seen int not null default 0,
  unique (owner, ref)
);

action sync(doc json = null) as
begin
  insert into prices (ref, price)
  select coalesce(json_text(e.value, '/ref'), ''), json_decimal(e.value, '/price', 2)
  from json_each(:doc, '/items') e
  where json_text(e.value, '/ref') is not null
  on conflict (owner, ref) do update
    set price = coalesce(excluded.price, prices.price), seen = prices.seen + 1;
end;
policy sync: authenticated;
```

- `(k)` : toutes les colonnes d'une contrainte `unique`, ordre libre (E0216) ; pas `id`. Sans cible : E0110.
- `set` : ni `id`, ni la clé, ni un `file`. Valeurs : `excluded.c` (ligne proposée, défauts compris), `prices.c` (ligne présente), paramètres, variables, calculs ; pas de sous-requête. Toujours qualifier.
- `where <cond>` après `set` : faux, la ligne reste telle quelle.
- Clé nulle : jamais de conflit, la ligne est insérée.
- Hors `operator` (E0305), une colonne de la clé reçoit `session.user_id` (ou son défaut), un `:p` que la règle contrôle, l'`id` créé par l'action ou `x.id` joint par `json_id` et lié à l'utilisateur. Sinon un compte écraserait la ligne d'un autre. Ligne partagée : `policy a: authenticated unscoped (t);`.
- Deux éléments de même clé dans une instruction, ou une autre contrainte `unique` violée : `unique_violation`, toute l'action est défaite.
- Ni `let x = insert ...`, ni `in batches` (E0902).
- `lingot access` : `upserts: prices on conflict (owner, ref) do update set price, seen`.
