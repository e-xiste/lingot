# Recipe: file received, file produced, export through a module

Module written with the kit: `lingot://recettes/extensions-kit`. A `file` as argument: the bytes of the file sent. A `file` as result: a name and a content.

```sql
table imports (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc file not null,
  report file not null
);
extern function read_listings(doc file) returns json from "tarifs.wasm";
extern function import_report(doc file) returns file from "tarifs.wasm";
extern function listings_csv(doc json) returns file from "tarifs.wasm";

action import_file(doc file) as
begin
  let rows = read_listings(:doc);
  check :rows is not null else 'bad_file';
  let report = import_report(:doc);
  check :report is not null else 'bad_file';
  insert into listings (reference, title)
    select coalesce(json_text(e.value, '/reference'), ''), coalesce(json_text(e.value, '/title'), '')
    from json_each(:rows, '') e
    on conflict (owner, reference) do update set title = excluded.title;
  insert into imports (doc, report) values (:doc, :report);
end;
policy import_file: authenticated;

view all_listings() as
  select l.id, l.reference, l.title from listings l
  where l.owner = session.user_id order by l.reference, l.id page 500;
policy all_listings: authenticated;
download "/exports/listings.csv" () from all_listings() through listings_csv;
```

Form: `<form lingot-action="import_file"><input type="file" name="doc"><button>Importer</button></form>`. The file produced is served like a received file (`lingot://recettes/fichiers`).

- A `file` argument: a `file` parameter of the action or the `file` of a previous call (E0553); a stored file is not read back.
- A `file` result: stored in a `file` column (`values (:f)`, `set doc = :f`), read by `file_name`, `file_size`, `file_type`. Untrusted input: name cleaned, type read from the content, served as an attachment, never as HTML.
- The call that returns a `file` has only arguments known before the transaction (parameters, constants, results of calls); otherwise E0553: serve the file on demand through `through`.
- `download ... through f`: `f(doc json) returns file` receives the view's response, `{"rows": [...]}` (all pages), or an object for `returns one`; the view's policy judged before the call; nothing is stored. `null`: 404. Without `cursor`, `limit` or `sort` (E0605). Type served: `through f type "text/csv"` (a closed list of data formats, E0605 otherwise). Plain CSV: `as csv` is enough (`lingot://recettes/exports`).
- Bounds, `[extensions]`: `file_bytes` (2 MiB: file as argument, as result, JSON of a `through`), `json_bytes` (65,536; a wider `json` can be walked by `json_each`, 10,000 elements, but is not stored in a column), `fuel`. Beyond: `too_costly`; the server log and a `through` response name the bound and the key to raise. By default, a CSV import goes through at 1,000 rows.
- `through`: the caller's share and rate are judged before reading the view; memory of exports in progress bounded (`503 busy`, `Retry-After`). `HEAD`, `If-None-Match` and `Range` reread the view and call the module again: a heavy view is better stored through an action.
- A file being stored counts in the quotas; request cut: nothing stays.
