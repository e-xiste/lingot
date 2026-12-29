# Recipe: history of a row and its authors (`with history`)

```lingot
table notes (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  title text not null
) with history;

view note_history(id id) as
  select h.id, h.at, h.kind, h.action, u.email as author, h.title
  from history(notes) h
  left join auth_user u on u.id = h.author
  where h.row_id = :id
  order by h.id desc
  page 20;
policy note_history: can_read_note(:id);
```

- Every `insert`, `update` (if a value changes) and `delete` of a row writes an entry, in the same transaction: nothing for a refused or undone write.
- Columns of `history(t)`: `id`, `row_id` (the row), `at` (second), `author` (`session.user_id`, `null` for the operator, a scheduled job or an import), `action` (its name), `kind` (`insert`, `update`, `delete`), then the columns of `t` (values after the write, before for `delete`). A `file` keeps only name, size and type there: do not project it bare.
- Reading: in a view only, as first table, with `h.row_id = :p` at the top level of the `where`, and a policy that checks `:p` for `t` (like `can_read_note`). Otherwise E0224. No `scan`: even the operator reads row by row.
- A deleted row no longer passes the policy: its history is readable only by the operator.
- Neither `auth_user` nor a `random_token()` token in a table with history.
- Adding or removing `with history`: `lingot migrate` (removal: `migrate drop table history(notes);`). Renames follow on their own.
- Cost: one more write per row written, counted in the budgets.
- Retention: `) with history keep 90 days;` (days, 1 to 36,500). At startup then every 10 min, the server removes the older entries in short slices, deleted rows included; nothing while the clock is fixed. Adding or changing `keep`: `lingot migrate`.
- `lingot-live` on the history page follows on its own.
