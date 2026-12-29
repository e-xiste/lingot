# Reference: actions

Completes `lingot://spec` (an example action, the list of statements). What an action is allowed to write: `ref/acces`.

## Statements

- After `check :x is not null else '...';`, `:x` is no longer `null`.
- `insert into t (cols) select ...`: `order by`, `limit` allowed. After the `insert`: `on conflict do nothing` or `on conflict (k) do update set c = excluded.c` (recipe `upsert`).
- `let name = insert ... returning col;`, `let name = select <expr> from ... where ...;`, `let name = <expr>;` (read afterwards as `:name`).
- Randomness: `let token = random_token();` (43 characters, recipe `mot-de-passe`), `let code = random_code(6);` (4 to 12 digits, recipe `code`); nothing else around it.
- `let ... = select` reads, the action's own writes included, a lone aggregate (`let n = select count(*) from ...;`) or an expression of one row designated by `x.id = ...` or by a whole `unique` constraint (`null` without a row); no `as`, no `group by`, `order by`, `limit`.
- A refused `check` undoes everything. Counting a failure (attempts at a code): write without refusing, recipe `code`.
- A write that touches no row: succeeds; `let n = update ...;` (or `delete`) counts them: `check :n = 1 else 'not_found';`.
- `let n = insert ...;` without `returning` counts the rows written: 0 after `on conflict do nothing` when the row existed, 1 after `do update` (0 if its `where` is false), the number of rows of an `insert ... select`. An exact counter, without reading back: `let n = insert into likes (...) values (...) on conflict do nothing; update posts set likes = likes + :n where id = :post_id;`. Not with `in batches`.
- Opening the created row: `return '/items/' || :id as redirect;`: a returned `redirect` (non-`null` `text`, a local path, otherwise `invalid_redirect`) replaces `lingot-then`, and only it joins an `id` with `||`. Through the API: an ordinary key.

Lingot's codes: `invalid_param`, `unique_violation`, `foreign_key_violation`, `overflow`, `division_by_zero`, `file_too_large`, `file_empty`, `quota_exceeded`.

## Built-in actions

`auth_signup(email, password)` (`email_invalid`, `email_taken`, `password_too_short`), `auth_login(email, password)` (`invalid_credentials`), and `rate_limited`, `auth_logout()`, `auth_create_token(label)` returns `token`, `auth_revoke_tokens(label)` (recipe `api`). Inside an action: recipes `comptes`, `mot-de-passe`; OIDC: recipe `oidc`.

## Beyond

Operator (recipe `operateur`): `policy x: operator;` (header `[operator]`), settable clock, `schedule <action> every interval '60 seconds';`. HTTP call (`effect`): recipe `effets`; `json_each`: recipes `flux`, `mentions`; `in batches`: recipe `lots`; Rust (`extern function`): recipe `extensions`.
- Partial update: `action edit(id id, title text = absent, remind_on date = absent)`, then `update notes set title = :title, remind_on = :remind_on where id = :id;`, exposed `as patch "/api/notes/{id}"`. Key omitted (or form field not sent): column kept; `null` sent: cleared (refused for a `not null` column). `:title is [not] absent` tests it; elsewhere, an absent parameter is `null`. A text field emptied: `''`. Also absent: not passed by a schedule or a `then`/`else`. Same rule for `on conflict … do update set`. Only on an action (E0215).
