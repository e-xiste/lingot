# Lingot v0: the core

Declarations and HTML templates, checked by `lingot check`, served by one binary. Anything else is refused: a code, a `fix`. This core is enough to start; the index, at the end, says what to read for each topic when you reach it. `ref/vues` reads at `lingot://ref/vues`, `recettes/api` at `lingot://recettes/api`.

## Project

```
app/lingot.toml configuration
app/*.lingot declarations, any order and split
app/templates/*.html templates
app/static/* styles, images, fonts
```

```toml
name = "notes"
[server]
port = 8080
timezone = "Europe/Paris" # optional, IANA; default UTC
proxies = 1 # optional: proxies in front of Lingot
[auth]
login_page = "/login" # a declared page; not needed without accounts
password_min_length = 8
[data]
path = "data/notes.redb" # from the folder lingot is started in
```

## Lexicon and types

Keywords and identifiers in lower case (`[a-z_][a-z0-9_]*`), prefix `auth_` reserved. Reserved words (except as a parameter, `:from`): `select from where join left on and or not is null in exists between as order group by limit true false insert update delete into values set session`. Comments `--`. Strings `'...'` (`''`: an apostrophe). Parameters `:name`. Current account: `session.user_id` (`null` when anonymous). Every declaration ends with `;`.

Types: `id`, `int`, `bool`, `text`, `date` (`YYYY-MM-DD`), `timestamp` (UTC, rendered `2027-03-02T09:00:00Z`), `decimal(2)`, `json`, `file`, enumerations. `null` allowed unless `not null`.

## Declarations

```sql
enum role ('owner', 'editor', 'reader');

table notes (
  id id primary key, -- first, assigned by Lingot
  notebook_id id not null references notebooks(id) on delete cascade, -- or set null; restrict: deletion refused, foreign_key_violation
  title text not null,
  pinned bool not null default false,
  remind_on date,
  created_at timestamp not null default now(), -- or today(), session.user_id, a literal
  unique (notebook_id, title)
);
```

Indexes are deduced. Built-in table, read only: `auth_user (id, email, created_at)`, addresses in lower case.

```sql
predicate can_read(notebook_id id) as
  exists (select 1 from members m
    where m.notebook_id = :notebook_id and m.user_id = session.user_id);
```

Predicate: a named condition, called as `can_read(n.notebook_id)`; no recursion.

```sql
view notebook_notes(notebook_id id, pinned bool = null) as
  select n.id, n.title, lower(n.title) as sort_key
  from notes n
  where n.notebook_id = :notebook_id
    and (:pinned is null or n.pinned = :pinned)
  order by n.created_at desc, n.id
  page 20;

view note_detail(note_id id) returns one as
  select n.id, n.title from notes n where n.id = :note_id;
```

- Every view carries `returns one` (an object), `page n` (cursor; the order ends with a unique column, often `id`) or `limit n` (n ≤ 1000, raised by `[server] max_view_rows`).
- Every column is written with its table alias (`n.title`). An expression needs `as name`.
- `from`: one table with an alias, then `join` / `left join` on an equality between columns or with a parameter.
- `where`: `and or not = <> < <= > >= between`, `is [not] null`, `in ('a', 'b')`, `[not] exists (select 1 ...)`, predicates.
- Optional filter, the only form allowed: `(:p is null or <condition with :p>)`.
- Every table is reached by an equality on a parameter, `session.user_id` or a join column (E0401); a list without equality: `scan (...)`.
- Also available (`ref/vues`): aggregates `count(*)`, `sum`, `min`, `max` with `filter (where ...)`, `group by`, `order by ... nulls last`, `array(select ...)` (nested rows), total per row, nested object, `check` before the `select`, `generate_series`. Functions (`today()`, `coalesce`, `contains`, `case`...), arithmetic, durations, text: `ref/expressions`.

```sql
action create_note(notebook_id id, title text, remind_on date = null) as
begin
  check length(:title) between 1 and 120 else 'title_length';
  let note_id = insert into notes (notebook_id, title, remind_on)
    values (:notebook_id, :title, :remind_on) returning id;
  return :note_id as id;
end;
```

An action is one transaction, all or nothing: `check <cond> else '<code>' [status 409];` · `insert into t (cols) values (...)` or `... select ...`, then `on conflict do nothing` if needed · `let name = ...;` (read afterwards as `:name`) · `update t set c = expr, ... where <cond>;` · `delete from t where <cond>;` · `return <expr> as name, ...;` last. The `where` is required and bounded like a view. Details, Lingot's error codes: `ref/actions`.

Built-in actions: `auth_signup(email, password)`, `auth_login(email, password)`, `auth_logout()`, `auth_create_token(label)`; pages: `recettes/auth`.

```sql
policy notebook_notes: can_read(:notebook_id);
policy my_notebooks: authenticated;
```

`policy <view or action>: public | authenticated | operator | <condition>;` **Every view and every action has exactly one policy.** A condition reads the parameters, `session.user_id`, predicates, `exists (...)`; it must depend on `session.user_id`.

Writes (E0305): outside `operator`, the `where` of every `update` and `delete` carries, under `and`, an equality that ties the row to the account: `<account column> = session.user_id`, a predicate (`and can_read(notebook_id)`), or `notebook_id = :notebook_id` when the action's policy proves that parameter (`policy a: can_read(:notebook_id);`). Other cases, `unscoped`: `ref/acces`.

```sql
page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notebook = notebook_detail(notebook_id => :notebook_id)
  load notes = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html" layout "base.html";

page "/settings" () authenticated render "settings.html" layout "base.html";
```

- `{name}` in the path: a parameter without default. The others: query string; empty means `null`.
- `load name = view(param => value, ...)`: named arguments, optional ones omitted; a value is a `:param` of the page, a literal or `session.user_id`.
- Access follows from the loaded views: anonymous sent to `login_page`, policy refused 403, empty `returns one` 404. A page without `load` is public, unless `authenticated`.
- The `layout` places the content with `{{> content}}`. More: `ref/pages`.

```sql
expose view notebook_notes as get "/api/notebooks/{notebook_id}/notes";
expose action create_note as post "/api/notebooks/{notebook_id}/notes" status 201;
```

JSON API under `/api/` (a view as `get`, an action as `post`, `put`, `patch` or `delete`), token `Authorization: Bearer <token>`. Responses, errors: `ref/api`.

## Templates

`{{path}}` (escaped), `{{#if cond}}...{{else if c}}...{{else}}...{{/if}}`, `{{#each list as x}}...{{else}}...{{/each}}`, `{{> name}}` (`templates/_name.html`).

- Paths: names of the `load`s, `params.<name>`, `session.user_id`, `request.path`, `request.error`, `request.result.<name>` (last action, read once).
- A `returns one` view: `{{note.title}}`. Otherwise: `{{#each notes.rows as n}}`, and for `page`, `{{notes.next_cursor}}` (empty at the end).
- Conditions: a path (false when `null`, `false`, `0`, empty), `== != < <= > >=` between paths or literals, `and`, `or`, `not`.
- Forbidden: `<script>`, `on*`, `style=`. A URL attribute starts with `/`, `?` or `#`: `href="/notes/{{n.id}}"`. `{{#if}}`, `{{#each}}` wrap whole tags; inside a tag, only a boolean attribute: `<input type="checkbox" name="pinned" {{#if n.pinned}}checked{{/if}}>`.

```html
<form lingot-action="create_note" lingot-then="/notebooks/{{notebook.id}}">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  <input name="title">
  <button>Ajouter</button>
</form>
```

Every `name` is a parameter; every parameter without default has its own. Lingot adds method, target, CSRF token. Success: to `lingot-then` (default: this page). Failure: back to the page, `request.error` (code). More: `ref/gabarits`, `recettes/formulaires`.

## Tools

`lingot_check` after every change: follow the `fix`, or read `lingot://erreurs/<code>`; its `notes` name a view that reads a table without the predicate the others apply to it. **Before trying the application, `lingot_access`**: what each policy lets read and write (`guessable`: fix it unless sharing is intended); a leak shows there, not in a browser. `lingot_explain`: plan of a view. `lingot_dev` serves; `lingot try <app> <action> --as <email> name=value` runs an action under its policy (`recettes/exploitation`).

## Index: what to read, when

Whole application: `lingot://exemples/notes`, before your first application.

By kind of application:

- Social network, messaging: `fil`, `mentions`, `direct`, `images`, `recherche`.
- Internal tool, CRUD: `ecran-crud`, `tableau`, `partage`, `exports`.
- Booking, calendar: `creneaux`, `verifications`, `upsert`.
- Public site, blog: `site`, `markdown`, `traductions`.
- Dashboard: `agregats`, `modules-client`, `direct`.
- API only: `api`, `api-contrat`.

References, before writing the part:

- `ref/donnees`: files, history, `function`, `columns`, parameter defaults.
- `ref/vues`: as soon as a view joins, counts, sorts or nests; performance.
- `ref/expressions`: functions, arithmetic, dates and durations, text.
- `ref/actions`: `let`, `on conflict`, counted rows (`let n = insert`), `redirect`, codes, accounts.
- `ref/acces`: as soon as an action writes for a role or for other accounts.
- `ref/pages`: query parameters, `load ... or`, `layout ... load`, `download`.
- `ref/gabarits`: `request.*` paths, conditional attribute, your own classes, forbidden things, forms.
- `ref/api`: parameters, responses, errors, `returns`, `rows only`.

Interface: `lingot://ui` (components `ui="..."`, `[ui]`), then the tools `ui_component`, `ui_class`, `ui_icon` (does this icon name exist); `lingot://ui/classes` (Tailwind 4). `recettes/interface`, `recettes/interface-riche` (dialog, menu, tabs), `recettes/ecran-crud` (a full screen), `recettes/tableau`, `recettes/tableau-editable`, `recettes/icones`, `recettes/icones-suite`, `recettes/selecteurs`, `recettes/markdown`, `recettes/carte`.

Recipes, as needed:

- Accounts: `recettes/auth`, `recettes/comptes` (profile, role), `recettes/mot-de-passe`, `recettes/code`, `recettes/debit`, `recettes/oidc`, `recettes/visiteur` (no account).
- Sharing: `recettes/partage`; roles: `recettes/roles`; notifying other accounts: `recettes/mentions`.
- Lists: `recettes/pagination`, `recettes/listes` (`scan`, `contains`), `recettes/agregats`, `recettes/collections` (`array`), `recettes/fil`, `recettes/creneaux` (`generate_series`), `recettes/verifications` (view `check`).
- Search: `recettes/recherche` (full text), `recettes/geo`.
- Types: `recettes/decimaux`, `recettes/json`, `recettes/fonctions` (returned type, taken names), `recettes/historique`.
- Writes: `recettes/upsert`, `recettes/lots` (`in batches`), `recettes/flux` (`json_each`), `recettes/effets` (HTTP call), `recettes/extensions`, `recettes/extensions-kit`, `recettes/extensions-fichiers`, `recettes/extensions-module`, `recettes/extensions-vues`.
- Templates: `recettes/formulaires` (error, input rendered back), `recettes/gabarits` (partial with argument, `{{date}}`, `{{links}}`), `recettes/gabarit-commun` (current user), `recettes/formulaire-direct`, `recettes/direct` (`lingot-live`, action button without reload), `recettes/traductions`, `recettes/site` (public site, cache), `recettes/modules-client` (JavaScript).
- Files: `recettes/fichiers`, `recettes/images`, `recettes/stockage`, `recettes/exports` (CSV, printing).
- API: `recettes/api`, `recettes/api-contrat`.
- Operating: `recettes/essais` (`lingot test`), `recettes/exploitation` (serve, import, try), `recettes/migrations`, `recettes/operateur` (`operator` policy, clock, `schedule`), `recettes/deploiement` (container), `recettes/production`, `recettes/supervision`.
