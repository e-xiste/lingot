# Recipe: CSV or JSON export, printable document

```sql
view my_entries(q text = null) as
  select e.id, e.created_at, e.label, e.amount
  from entries e
  where e.owner = session.user_id and (:q is null or contains(lower(e.label), lower(:q)))
  order by e.created_at desc, e.id desc
  page 500;
policy my_entries: authenticated;
download "/exports/entries.csv" (q text = null) from my_entries(q => :q) as csv;
```

```html
<a href="/exports/entries.csv?q={{params.q}}" download>CSV</a>
```

- A list view: `page n` (all pages are read) or `limit n`, one value per column (no `array`). Last segment of the path = file name, literal: lower case, digits, `.`, `_`, `-`, ending `.csv`. No `cursor` or `limit` (E0605).
- Access: the view's policy, a page's responses (login, 403, 400, a `check`'s code).
- File: UTF-8 with BOM, CRLF line ends, headers = column names. A text starting with `=`, `+`, `-`, `@`, a tab or a line end gets a leading `'`: never a formula. Timestamps in `[server] timezone` time (`2026-12-08 14:05:09`).
- With `[i18n]`: header = message `csv.<view>.<column>`, required. Separator `,` and decimal point in every language; `as csv local`: `;` and decimal comma in `fr`, `de`, `es`, `it`, `pt`, `nl` (Excel).
- Read in chunks of 1,000 rows: bounded memory. Beyond `[server] max_export_rows` (1,000,000), or if the policy refuses midway, the response is cut: the download fails, never silently truncated. 2 exports at a time per account, 8 in all (503 `busy`): `[server] max_exports_per_client`, `max_exports`, 1 to 64.
- `as csv plain`: without BOM. `as json` (a `.json` file): `{"rows": [...]}`, rows written like the API, `array` allowed. `max 10000` after either: the first 10,000 rows, a complete file. `(sort text = null) ... from v(sort => :sort)`: an order of `sort (...)`, otherwise 400.

Printable document (invoice, record, report): an ordinary page and a print stylesheet in `static/`. The browser prints or saves as PDF (Ctrl+P); no button, for lack of JavaScript.

```css
@page { size: A4; margin: 15mm; }
@media print {
  header, nav, form { display: none; }
  tr, .line { break-inside: avoid; }
  .invoice + .invoice { break-before: page; }
}
```
