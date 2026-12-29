# Recipe: JSON API

```sql
expose view my_notebooks   as get  "/api/notebooks";
expose view notebook_notes as get  "/api/notebooks/{notebook_id}/notes";
expose action create_note  as post "/api/notebooks/{notebook_id}/notes" status 201;
```

A view is exposed as `get`, an action as `post`, `put`, `patch` or `delete`, under its policy (`policy`). `expose view a or b as get "..."`: the first view whose policy admits the caller answers; `a when (:q is not null) or b` skips `a` without `?q=` (E0607).

Token: the user creates it through an `auth_create_token` form (`lingot://recettes/formulaires`) and sends it in `Authorization: Bearer lgt_...`. Cookies are ignored under `/api/`. Revoking: an `auth_revoke_tokens` form (empty `label`: all their tokens).

```
GET /api/notebooks/7/notes?pinned=true&cursor=...
200 {"rows": [{"id": 1, "title": "Idée", "pinned": true, "remind_on": null}], "next_cursor": null}

POST /api/notebooks/7/notes      Content-Type: application/json
{"title": "Idée", "remind_on": "2027-01-15"}
201 {"id": 2}
```

- JSON keys: the names of the projected columns, in the order of the `select`. Types: number for `id` and `int`, boolean, string for `text`, `date`, `timestamp` and enumeration, `null`.
- A `returns one` view: the object alone. An action without `return`: `{}`. Empty body of a `post`, `put`: `{}`.
- A path parameter is not repeated in the body.

| Status | Body | Cause |
|---|---|---|
| 400 | `{"error": {"code": "invalid_param", "param": "day", "expected": "date (YYYY-MM-DD)"}}` | parameter missing, unknown, malformed |
| 405 | `method_not_allowed` | wrong method; the `Allow` header gives the right one |
| 415 | `unsupported_media_type` | body not JSON, or a body on `get`/`delete` (`?label=x`) |
| 400 | `title_length` | the code of the failed `check` |
| 400 | `invalid_cursor` | cursor from another request |
| 401 | `unauthenticated` | token missing (judged before any validation) or invalid |
| 403 | `forbidden` | policy refused |
| 404 | `not_found` | `returns one` without a row |

Partial update (`patch`, parameters `= absent`): `lingot://ref/actions`.

Refusals often asked for:
- Required key: a parameter without default (`body text`). Missing from the JSON: 400 `invalid_param`. An empty form field is `''`. With `= ''`, a missing key goes through.
- `PATCH {}` refused: `check :title is not absent or :body is not absent else 'invalid';`.
- 404 for a missing row as for a refused caller: `policy restore: can_edit_note(:note_id) else not_found;` (without `else`, the refusal answers 403).
