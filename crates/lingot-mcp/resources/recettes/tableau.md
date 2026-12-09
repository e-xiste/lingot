# Recette : tableau, tri, pages

Sans JavaScript : tri et pages passent par l'adresse, Lingot écrit les liens.

```sql
view books_list(q text = null) as
  select b.id, b.title, b.year from books b
  where (:q is null or contains(lower(b.title), lower(:q)))
  order by b.title, b.id
  page 20 max 100 sort (title, year)
  scan (books);
page "/books" (q text = null, sort text = null, cursor text = null, limit int = null)
  load books = books_list(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render "books.html";
```

```html
<table ui="datatable striped hover">
  <thead><tr><th ui="sort title">Title</th><th ui="sort year">Year</th></tr></thead>
  <tbody>{{#each books.rows as b}}<tr><td>{{b.title}}</td><td>{{b.year}}</td></tr>
  {{else}}<tr><td colspan="2" ui="empty">No book.</td></tr>{{/each}}</tbody>
</table>
<nav ui="paginator books" aria-label="Pages"><a rel="first">First</a><a rel="next">Next</a></nav>
```

- `sort (...)` : colonnes projetées (vue `page n` : de la première table, pas `id`), 8 au plus (E0410). `?sort=year`, `?sort=-year` ; clé inconnue : 400. Absent : l'ordre écrit.
- `<th ui="sort c">` : `aria-sort` et lien posés ; un clic inverse le sens, garde les filtres, revient à la première page. La vue déclare `c`, la page passe `sort => :sort` (E0522, E0212).
- `paginator x` : `rel="next"` vers `next_cursor`, `rel="first"` au début ; sans page, lien désactivé. Pas de page précédente.
- Options : `striped`, `gridlines`, `hover`, `small`, `large`, `sticky`. Le tableau défile en largeur sur mobile.
- Aussi : `<nav ui="breadcrumb">` (un `aria-current="page"`), `<ol ui="steps">` (un `aria-current="step"`), `<progress ui="progress">`, `<meter ui="meter">` (avec libellé), `ui="skeleton"`, `<nav ui="sidenav">`.
- Date : `<input ui="input calendar" type="date" min max>` (dates littérales ordonnées, sans `step`), calendrier au clavier (module servi par Lingot), langue de la page ; natif au doigt.
