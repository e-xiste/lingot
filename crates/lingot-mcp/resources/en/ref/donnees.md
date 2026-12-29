# Reference: data

Completes `lingot://spec` (lexicon, types, a table and its constraints, `auth_user`, a predicate).

## Types

- `decimal(2)`: exact, recipe `decimaux`. `json`: recipe `json`.
- `text`: 1 MiB at most per column, 64 KiB per request; beyond, `too_costly` (column) or 413 (body). Declare: `body text max_bytes 262144` (from 65,537 to 16 MiB, listed by `lingot access`): what the column keeps, and what a request brings to it. The body follows: 64 KiB, plus three times the column a `text` parameter fills, as is or in the computation of the value (`values (trim(:body))`, `set body = :a || :b`: computed text follows the column's limit; through a `let`, 64 KiB at most, beyond that `overflow`). In `dev`, `X-Lingot-Error` names the bound and the key. A row is read and written whole: at 16 MiB, 40 ms to render it, 4 ms per row scanned even without that column; on disk, the power of two above its size (exactly 16 MiB: 32). No `unique` nor sorting on a raised column (a note of `lingot check`). Lowering the limit does not touch existing values. Bigger content is a `file`.
- Enumeration order: the declared order. An enumeration as a parameter: outside the list, 400.
- File (recipes `fichiers`, `stockage`): type `file` (column, action parameter, `<input type="file">`), read with `f is [not] null`, `file_name(f)` (the name received, 1,024 characters at most; bound it with `check length(file_name(:f)) <= 255 else 'name_too_long'`), `file_size(f)`, `file_type(f)`, served by `download "/f/{id}" (id id) from vue(id => :id);`; `... as image;` displays it, `p file as image(1600)` shrinks it (recipe `images`).

## Tables

- History with authors: `table t (...) with history [keep 90 days];`, recipe `historique`.
- Changing the schema of a filled database: recipe `migrations`.

## Named expressions, reused columns

- Named expression, of any type: `function euros(c int) as (:c / 100) || ',' || lpad(:c % 100, 2, '0') || ' €';`, called as `euros(sum(b.price))`.
- Reused columns: `columns card(p, a) as p.id, a.name;`, `select card(p, a), ...` (recipe `fil`).
- Names taken by built-in functions, refused for yours (E0207): recipe `fonctions`.

## Parameters

- A `timestamp` received from an action's form or a page's address: RFC 3339 (`2027-03-02T09:00:00Z`), or what `<input type="datetime-local">` sends (`2027-03-02T10:00`), read in the application's time zone (`[server] timezone`). API route, query or JSON body: RFC 3339 only.
- Prefill: `<input type="datetime-local" value="{{e.at}}">` writes a `timestamp` as `2027-03-02T10:00`, application time; `type="date"`: `2027-03-02`; `type="time"`: `10:00`. The field's type decides, nothing else to write.
- Parameter default: a literal (`= null`, `= 0`, `= 'x'`), never `today()`: `day date = null`, then `coalesce(:day, today())`.
