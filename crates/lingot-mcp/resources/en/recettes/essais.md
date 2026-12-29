# Declared tests: `lingot test`

Tests are written in Lingot, in a `.lingot` file of the application (`tests.lingot`). `lingot check` checks them and the server ignores them. `lingot test <app> [<name>] [--json]` runs each one on a fresh database, then deletes it. Exit code 1 on the slightest failure.

```
test "a reader cannot edit" seed "tests/seed" as
begin
  as 'ana@example.com';
  let nb = do create_notebook(name => 'Perso') expect ok;
  let n = do create_note(notebook_id => :nb.id, title => 'Hi');
  see note(id => :n.id) expect (title = 'Hi', author.email = 'ana@example.com');
  do share(notebook_id => :nb.id, email => 'bob@example.com', role => 'reader');
  as 'bob@example.com';
  see notes(notebook_id => :nb.id) expect rows 1;
  do edit_note(note_id => :n.id, title => 'X') expect 403;
  get "/notes/{n.id}" expect 200 contains 'Hi' lacks 'Edit';
  as anonymous;
  get "/notes/{n.id}" expect 303;
end;
```

- `as '<email>'` creates the account before the first step; `as anonymous`, `as operator`.
- `at '2027-03-01T08:00:00Z'` fixes the clock (`now()`, `today()`, `default now()`) until the next `at`.
- `do` goes through the path of `lingot try`: policy, `check`, constraints. The result is the action's `return`.
- `see` reads the view under its policy; `let` binds its first row.
- `get` sends a request to the server with the account's session, without following redirects.
- `expect` is followed by: `ok`, a status (`404`), a code (`'invalid_title'`), `rows n`, `(field = value, ...)`, `contains 'text'` or `lacks 'text'`. Without an expectation, the step must succeed. Numbers compare by value (`12.5` equals `12.50`).
- `seed "<folder>"` imports CSVs in the format of `lingot import`.
- A `null` leaves the parameter absent.
- Not in tests: a file sent, the later batches of an `in batches`.

A failing step shows its position, what was expected and what came; the test stops at the first one.
