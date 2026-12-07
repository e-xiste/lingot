# Recette : documents JSON (`json`)

`json` : un document JSON valide, rangé compact (65 536 octets, 33 niveaux au plus, clés en double refusées), rendu tel quel par l'API.

```sql
table offers (
  id id primary key,
  ref text not null,
  title text,
  price decimal(2),
  raw json not null,
  unique (ref)
);

effect fetch_offer(ref text) as
  get "https://partner.example/offers/{ref}"
  header "Authorization" = 'Bearer ' || secret('PARTNER_KEY')
  then save_offer(ref => :ref, doc => response.json);

action save_offer(ref text, doc json = null) as
begin
  check :doc is not null else 'not_json';
  insert into offers (ref, title, price, raw)
  values (:ref, json_text(:doc, '/title'), json_decimal(:doc, '/price', 2), :doc);
end;
policy save_offer: operator;

view offer(id id) returns one as
  select o.id, o.title, o.price, o.raw,
         json_int(o.raw, '/stock') as stock
  from offers o where o.id = :id;
policy offer: public;
```

- Lire une partie, par un pointeur JSON littéral (RFC 6901, `~1` pour `/`) : `json_text(j, '/a/0/b')` (`text`), `json_int` (`int`), `json_decimal(j, '/p', 2)` (`decimal(2)`, sans arrondi), `json_bool`, `json_get` (un `json`). Absent, `null` ou d'un autre type : `null`.
- La valeur lue se compare, se trie, s'indexe comme une autre ; le `json` lui-même jamais (E0223) : ni `=`, `order by`, `group by`, `||`, index, `unique`, ni dans un `where` hors des fonctions `json_*`, ni en en-tête, chemin ou `query` d'un effet (son corps `json (...)`, oui).
- Entrées : par l'API, la valeur JSON telle quelle ; par formulaire, chaîne de requête ou import, le texte est analysé ; invalide : `invalid_param`. Le document `null` est la valeur nulle partout.
- Gabarit : `{{ o.raw }}` affiche le texte compact, échappé.
- `response.json` (effet) : le corps analysé, ou `null` s'il n'est pas du JSON valide ou dépasse 65 536 octets ; seulement vers un paramètre `json = null`. Une ligne par élément d'un tableau : `lingot://recettes/flux`.
