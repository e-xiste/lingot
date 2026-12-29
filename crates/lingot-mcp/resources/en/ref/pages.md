# Reference: pages and routes

Completes `lingot://spec` (two example pages, `load`, access). What a template reads: `ref/gabarits`.

- A malformed query parameter: 400, or, with `day date = null else 'bad_day'`, the default and that code in `request.error` (page rendered). An unreadable path segment (`/cities/0` for `{id}`): 404, page not found.
- `load`: optional arguments omitted, `cursor` and `limit` included. A `load` does not read another `load`.
- `load b = toutes(...) or miennes(...)`: the first view that admits the caller answers, otherwise the last refusal; two to four views with the same columns and shape (E0607). A policy written as a condition excludes the anonymous: end the `or` with a single `public` view (two: E0607), or one `public` view whose `where` carries each choice. Choosing by a page parameter: `load c = par_pays(country => :country) when (:country is not null) or toutes()` (`is [not] null`, `=`, `<>`, `in`, `and`, `or`, `not`; not on the last view; `:country` is non-null there).
- Empty `returns one`: 404 (guard: filter it by `session.user_id`). Error page inside the `layout`.
- What the `layout` reads (current user) loads once: `layout "base.html" load me = who();` (a `public` view), recipe `gabarit-commun`.
- Reserved: `/_action/`, `/_lingot/`, `/api/`, `/static/`.
- `cache interval '1 hour'`, `public/`, language in the path, `{{#head}}`, `{{#code}}`, `404.html`, template per language: recipe `site`.
- Served file: `download`, `ref/donnees`. CSV of a list view: `download "/e.csv" () from v() as csv;` (`as csv local`: the language's format, for a spreadsheet); printing: recipe `exports`.
- `download "/e.csv" () from toutes() or miennes() as csv;`: like `load ... or`, the first view whose policy admits the caller answers, otherwise the last refusal; each view with its arguments, all of the same kind (`as csv`, `as image`, `through f` or file).
