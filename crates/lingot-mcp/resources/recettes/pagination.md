# Recette : pagination

Une vue `page n` reçoit un paramètre implicite `cursor` et rend `rows` et `next_cursor`. Son tri finit par `id` (croissant ou `desc`) et ne porte que sur la table filtrée ; la vue peut joindre d'autres tables pour en projeter des colonnes. Un filtre optionnel accepte tout type, énumération comprise (`color color = null`).

```sql
view notebook_notes(notebook_id id, pinned bool = null) as
  select n.id, n.title, n.pinned
  from notes n
  where n.notebook_id = :notebook_id
    and (:pinned is null or n.pinned = :pinned)
  order by n.created_at desc, n.id
  page 20;

page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notes = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html";
```

La page déclare `cursor text = null` et le passe au `load`. Le lien « page suivante » reprend chaque filtre ; une valeur `null` sort vide et reste `null` à l'arrivée :

```html
{{#each notes.rows as n}}<p>{{n.title}}</p>{{else}}<p>Aucune note.</p>{{/each}}
{{#if notes.next_cursor}}
<a href="/notebooks/{{params.notebook_id}}?pinned={{params.pinned}}&amp;cursor={{notes.next_cursor}}">Page suivante</a>
{{/if}}
```

Par l'API : `GET /api/...?cursor=<next_cursor>` ; `next_cursor` vaut `null` à la dernière page. Le curseur est signé par le serveur : forgé, ou repris avec d'autres filtres ou un autre tri, il rend 400 `invalid_cursor` ; d'une vue liée à la session, il ne sert qu'à son lecteur.

Taille au choix de l'appelant : `page 20 max 100` (20 ≤ max ≤ 1000) ajoute le paramètre implicite `limit`. `?limit=50` : de 1 à 100, sinon 400 `invalid_param` (vide aussi) ; absent : 20. Le curseur reste valable d'une taille à l'autre. Par une page : `(..., limit int = null)` et `load notes = notebook_notes(..., limit => :limit)` ; le lien reprend `&amp;limit={{params.limit}}`. Sans `max`, la vue refuse `limit`.

Page N tapée à la main (`?page=3`), avec ou sans filtre : `page 20 numbered 50` (k × taille ≤ `max_rows_read`, 200 000 par défaut, relevable) ajoute `page int = 1`. La page déclare `page int = 1` et passe `page => :page` ; le composant `paginator` le retire de ses liens. Au-delà de 50 : vide si la liste finit avant, sinon 400. Moins de 1, ou avec un curseur : 400 `invalid_param` ; avec `page int = 1 else 'bad_page'`, la page 1 et `request.error` (de même `sort text = null else 'bad_sort'`). Coût : (N − 1) × 20 lignes sautées (`lingot_explain`). Lien à adresse stable, écrit à la main : `x.next_page` et `x.prev_page` (nuls au bout), `{{#if notes.next_page}}<a rel="next" href="?page={{notes.next_page}}">Suivante</a>{{/if}}`.
