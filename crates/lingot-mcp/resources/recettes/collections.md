# Recette : lignes imbriquées

`array(select ...)` rend, pour chaque ligne, une liste d'objets. La sous-requête est liée à la ligne par une égalité, porte son `order by` et un `limit` ≤ 100.

```sql
view notebook_notes(notebook_id id) as
  select n.id, n.title,
         array(select k.id, k.word
               from note_keywords nk
               join keywords k on k.id = nk.keyword_id
               where nk.note_id = n.id
               order by k.word, k.id
               limit 20) as keywords
  from notes n
  where n.notebook_id = :notebook_id
  order by n.id
  page 20;
```

Dans le gabarit, la liste se parcourt directement (sans `.rows`) :

```html
{{#each notes.rows as n}}
<p>{{n.title}} {{#each n.keywords as k}}<span>{{k.word}}</span>{{/each}}</p>
{{/each}}
```

En JSON : `{"id": 1, "title": "...", "keywords": [{"id": 3, "word": "idée"}]}`.

Une seule expression **sans alias** rend des valeurs nues : `array(select k.word from ... limit 20) as words` donne `"words": ["idée", "plan"]`, lu par `{{#each n.words as w}}{{w}}{{/each}}`. Avec `k.word as word`, ou plusieurs colonnes : des objets, lus par `{{k.word}}`.

Taille et page choisies par l'appelant (contrat d'API `{"count", "page", "rows"}`) : `limit coalesce(:size, 25) max 100 offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)`. La taille va de 1 au `max` littéral, le décalage est positif ou nul ; sinon 400 `invalid_param`. `offset` exige un ordre servi par un index (pas d'expression dans l'`order by`) : les lignes sautées sont lues, non projetées, et comptent au budget de lecture. Ordre choisi par `?sort=` : `sort (name, population)` après le `where` de la vue `returns one`, colonnes de l'`array` (première table, pas `id`) ; un plan par clé.

`array` n'existe que dans la projection d'une vue. Pour filtrer sur les lignes liées, utilise `exists` dans le `where` :

```sql
and (:keyword_id is null or exists (select 1 from note_keywords x
                                    where x.note_id = n.id and x.keyword_id = :keyword_id))
```
