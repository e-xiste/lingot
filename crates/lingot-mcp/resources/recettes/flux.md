# Recette : ingérer un flux (`json_each`)

Une ligne par élément d'un tableau JSON reçu d'un partenaire.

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

- `json_each(j, '/p') e`, alias sans `as`, seulement en première source du `select` d'un `insert ... select` d'action (E0408 ailleurs). `j` : paramètre, variable ou calcul sur eux. Colonnes : `e.value` (`json`) et `e.index` (`int`, depuis 0).
- Pas un tableau (absent, objet, `null`) : zéro ligne. Plus de 10 000 éléments : 400 `too_costly`, rien n'est écrit ; chaque élément compte dans `max_rows_read`.
- Jointure seulement par égalité sur un `id` ou un `unique` ; `exists (...)` permis ; `in batches` refusé.
- Colonne `not null` : le `where ... is not null` ne suffit pas au typage, ajoute `coalesce`.
- Toujours `check :doc is not null` : une réponse de plus de 65 536 octets ou non JSON donne `response.json` nul, donc zéro ligne sans erreur. Un flux plus long se lit par pages (`query (page => :page)`).
- Pas de mise à jour depuis le flux : seul `on conflict do nothing` existe.
