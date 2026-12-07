# Recette : ingérer un flux (`json_each`)

```sql
table offers (
  id id primary key,
  ref text not null,
  title text,
  price decimal(2),
  unique (ref)
);

effect pull_offers() as
  get "https://partner.example/offers"
  then ingest(doc => response.json);

action ingest(doc json = null) as
begin
  check :doc is not null else 'not_json';
  insert into offers (ref, title, price)
  select coalesce(json_text(e.value, '/ref'), ''), json_text(e.value, '/title'),
         json_decimal(e.value, '/price', 2)
  from json_each(:doc, '/offers') e
  where json_text(e.value, '/ref') is not null
  order by e.index
  on conflict do nothing;
end;
policy ingest: operator;
```

- `json_each(j, '/p') e` (sans `as`) : première source d'un `insert ... select` d'action seulement (E0408). `j` : paramètre, variable ou calcul sur eux. `e.value` (`json`), `e.index` (`int`, depuis 0).
- Pas un tableau : zéro ligne. Plus de 10 000 éléments : 400 `too_costly`, rien d'écrit ; chaque élément compte dans `max_rows_read`.
- Jointure par égalité sur `id` ou `unique` ; pas de `in batches`.
- Rattacher : `join lists x on x.id = json_id(e.value, '/list_id') where x.owner = session.user_id`, puis `x.id`. `json_id` n'a pas d'autre place (E0223). Un `id` d'autrui ou invalide : aucune ligne.
- Hors `operator`, chaque table jointe ou lue (`json_id`, `unique`, `exists`) est à l'utilisateur par elle-même (E0409) : sa colonne de compte, ou un `exists` sur une table de membres corrélé sur `x.id`. Pas de chaîne de jointures. L'appartenance seule ne dit rien du droit d'écrire : filtre le rôle.
- Colonne `not null` : `coalesce`.
- `check :doc is not null` : réponse non JSON ou de plus de 65 536 octets : `response.json` nul. Flux long : par pages.
- `ingest` qui échoue (`check`, `too_costly`) : travail `failed`, sans reprise.
- ~150 000 lignes/s : réserve l'ingestion à `operator` ou à un compte, jamais `public`.
- Mettre à jour la ligne déjà présente : `lingot://recettes/upsert`.
