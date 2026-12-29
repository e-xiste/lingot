# Reference: JSON API

Completes `lingot://spec` (two example `expose`). Token, example calls: recipe `api`.

- Token required, except for a `public` view. `post`, `put`: JSON body (`application/json`, empty = `{}`). Without a token: 401.
- Parameters: path, then query string (`get` with `cursor`, `limit`; `delete`) or JSON body.
- Responses: `{"rows": [...], "next_cursor": ...}` (`null` without `page`), an object for `returns one` or an action's `return`.
- Errors `{"error": {"code": "..."}}`: 400 (or the `status` of the `check`: 403, 404, 409, 422), 401, 403, 404.
- An action's response through a view: `expose action create_note as post "..." status 201 returns note_detail(note_id => id);`. The body is the object of that `returns one` view, read in the action's transaction (the state it leaves, even under concurrency), under its own policy; `id` (without `:`) is a value of the `return` or a parameter of the action. View refused or empty: its error answers, the action stays done. Details, `[api.errors]`: recipe `api-contrat`.
- A list without cursor (a view with `limit`): `expose view v as get "..." rows only;` returns `{"rows": [...]}`.
- Several views, one route: `expose view all_bookings or my_bookings as get "/api/bookings";` (and `load`). The first view that admits the caller answers, otherwise the last refusal; two to four views with the same columns and shape (E0607).
