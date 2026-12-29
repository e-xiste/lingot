# Recipe: change the schema of a filled database

The source is the truth: no migration file. You change the `table`s and `enum`s; Lingot compares with the database's schema.

- `lingot migrate <app> --dry-run` shows the plan and checks it against the rows without writing anything; `lingot migrate <app>` applies it, in one transaction: all or nothing.
- `lingot serve` never migrates: if the schema differs, it refuses and shows the plan. `lingot dev` (and `lingot_dev`) applies it on its own.
- Goes through alone: a new table; a new column, filled with its default (a literal; `now()`, `today()`: the instant of the migration, the same for all rows), otherwise `null`; a value added at the end of an `enum`; `not null` or `references` removed.
- Requires a declaration in the source, which may stay there afterwards:

```lingot
migrate drop table drafts;
migrate drop column notes.body;
migrate rename table lists to notebooks;
migrate rename column notes.title to name;
```

`drop` names what the source no longer has; `rename` goes from a name it no longer has to a name it declares. Identifiers, rows and indexes follow. A second rename adds to the first (`title to name;` then `name to label;`): a database lagging behind follows the chain.

- Refused, with the faulty row as an example: a new `not null` column without a literal default on a filled table; `not null` added while a row holds `null`; `references` or `unique` added that rows violate; an `enum` value removed, renamed or moved.
- Changing a type: refused. Add a column of the new type, migrate, copy over with an action, remove the old one and declare its `migrate drop column`.
- `auth_user` is neither renamed nor deleted.
- Do not give a table or column the name of another one you deleted while some database has not yet received that deletion: it would take the old one for the new one and keep its rows.
