# Recipe: built-in functions, what they return, reserved names

Returns a `bool`, so it is written alone in a `check`, a `where`, or projected (`... as ok`); never compared to a text (E0205):

- `only(t, 'abc')`: `t` has only these characters; `only_alnum(t, '-_')`: Unicode letters and digits, and these characters; `contains(t, m)`; `starts_with(t, p)`; `matches(col, :q)`; `within(...)`, `inside(...)` (recipe `geo`); `json_bool(j, '/p')`;
- any predicate, any comparison, `exists (...)`, `x is [not] null` (a `file` too: "is there a file?").

```sql
check only(lower(:handle), 'abcdefghijklmnopqrstuvwxyz0123456789_') else 'handle_chars';
select p.avatar is not null as has_avatar, can_see(p.user_id) as visible,
       p.user_id = session.user_id as mine ...
insert into follows (followee, accepted) values (:user_id, :priv = false);
```

Others:

- `int`: `length(t)`, `word_count(t)`, `strpos(t, s)` (1 = start, 0 = absent), `extract(field from x)`, `count(*)`, `file_size(f)`, `json_int(j, '/p')`;
- `text`: `lower`, `upper`, `trim`, `trim_ascii` (ASCII blanks only: a no-break space stays; a received `\r\n` is already `\n`), `chr(10)` (line feed: `'a' || chr(10) || 'b'`; a string literal stays on one line), `lpad(x, n, 'c')`, `replace(t, a, b)`, `substring(t, start, n)`, `split_part(t, sep, n)` (n < 0: from the end), `a || b`, `file_name(f)`, `file_type(f)`, `json_text(j, '/p')`, `random_token()` (alone in a `let`);
- `timestamp`: `now()`; `date`: `today()`, `date(ts)`;
- `decimal`: `round(d, s)`, `json_decimal(j, '/p', 2)`; `json`: `json_get`; `id`: `json_id`;
- the argument's type: `coalesce(a, b)`, `sum`, `min`, `max`, `case`.

Taken names, refused for a `function`, a `predicate`, an `extern function`, a `columns` list (E0207): `round matches within inside json_text json_int json_decimal json_bool json_get json_id contains contains_all starts_with only only_alnum file_name file_size file_type now today date extract lower upper trim trim_ascii chr lpad length word_count replace substring split_part strpos coalesce count sum min max random_token secret decimal`. Prefix your name: `app_extract`.

Reserved words, refused as a table, column or alias name (E0101): the list in `lingot://spec`, section Lexicon.

Optional file: `action a(avatar file as image(1200) = null)`. Import CSV: `true`, `false` for a `bool`.
