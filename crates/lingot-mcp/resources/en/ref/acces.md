# Reference: access policies

Completes `lingot://spec` (shape of a policy, the write rule in one sentence).

## Refusals

A write refused by its policy: 403 even without a row (API: `forbidden`; form: 403 page, without `request.error`); offer the form only to whoever has the right. `policy a: <condition> else not_found;` answers 404 `not_found` instead, like a missing row. `is_member(:id) else not_found and can_edit(:id)`: 404 to the non-member, 403 to the member without the role.

## Writes (E0305)

Outside `operator`, `public` included, the `where` of every `update` and `delete` carries, under `and`, one of these equalities:

- `<account column> = session.user_id` (a column `references auth_user(id)` or `default session.user_id`). A **free** column (an `update` puts an account there under `unscoped`, without a proven role): it covers neither the `set` of an account or a foreign key, nor issuing a token. A free foreign key (`update cases set client_ref = :c` under `unscoped (cases)`) proves nothing, neither in an `exists`, nor in a policy, nor through a chain: have the policy check the row (`policy attach: manages(:case_id) and my_client(:c);`), without `unscoped`, or write it only by `insert`;
- an `exists` tied to the row by a foreign key with the same target, and that carries that equality: `and can_read(notebook_id)`;
- `<id or foreign key> = :p`, if an `exists` of the policy compares `:p` to a column with the same target and carries the session equality (each branch of an `or`): `policy a: can_read(:notebook_id);` covers `where notebook_id = :notebook_id`;
- `id = :x` of a `let x = insert ... returning id` into that table.

A value copied from a row read by its key (`insert into members (...) select r.notebook_id, ... from requests r where r.id = :p`): checked if the policy proves that row and that column, `exists (select 1 from requests r where r.id = :p and can_edit(r.notebook_id))` (or through a `join`), in each branch of an `or`; recipe `partage`.

A column that ties an `exists` counts if every write puts a checked value there (`lingot access`): no row chosen by `then`/`schedule`, no account changed by `update`. An `insert` or `set` into a table that a view places under its policy puts a checked key there, or `unscoped (target)`. A tested role (`m.role = 'owner'`) is written under a role at least equal, by creating each compared row (`references`), or as the default; given by a member, with its row as `references members(id) on delete cascade` (demoting, moving: `delete`) or `unscoped`. A policy reads the members, not a table filled thanks to them (unless linked `on delete cascade`).

A write that does not depend on the user (stock, counter) is declared: `policy a: authenticated unscoped (stock);`. Never as a precaution: the error gives the line to write. A view that reads a table without the predicate the other views apply to it, on purpose: `policy stats: is_admin() unguarded (posts);` (note silenced, `lingot access` reports it). Also guarding: membership through a join (`members m join notes n on n.notebook_id = m.notebook_id where m.user_id = session.user_id`), a policy `can_read_note(:id)` with `n.id = :id`. Not counting: `is not null`, `<>`, `or`, a value read by `let ... = select`, an `id` without `references`.

## Proven global role (administrator)

`predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');` A policy, or a branch of an `or` (`can_manage(:id) or is_admin()`, also inside an `exists`: `exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id))`), that requires this role covers **all** the action's writes for whoever holds it, without `unscoped`. The other branches still tie the row to the account. The role is proven when nobody can give it to themselves:

- the role's table has one row per account: a single column `references auth_user(id)`, `unique` on its own;
- the required value is not the column's default;
- every action that can write that value into the column, or change the account of a row, itself requires the role: `policy set_role: is_admin() unscoped (profiles);` (`unscoped`: the role given outlives whoever gave it). A sign-up writes the default, or bounds with `check :role in ('client')`.

The first holder comes from `lingot import` or an `operator` action. `lingot access` writes `global role proven: profiles.role = 'admin'`, the actions covered and the one that, setting someone else's password, gives the role; a useless `unscoped` is noted. Not proven: **a single** E0305 names the faulty action and lists the actions affected.

A global role does not partition its holders from each other: under `policy a: is_staff();`, each one writes another's row. `lingot check` names the proven roles and notes the action that writes such a row (or its child through `references`) whose account column, proven elsewhere (`c.staff_id = session.user_id`), designates holders of the same role. To partition: the owner, `or` a role above (`exists (... x.staff_id = session.user_id) or is_admin()`, never noted); intended: `unscoped (cases)`. Still to declare: `auth_set_password` and `auth_revoke_tokens` of another account (`unscoped (auth_user)`). Recipe `roles`.

## Proven token (invitation, single-use link)

`update cases set client_id = :uid, invite = null where invite = :token and invite_until > now();` (or `delete`) is covered without `unscoped`, under any policy, `public` included: whoever presents the token writes, once, the row it names. Proven when:

- `:token` is a declared `text` parameter; `invite` is `text`, without default or `references`, `unique (invite)` on its own, in a table without history;
- the column receives only `null` or a `let t = random_token();` of the same action (no parameter, no `random_code`, no computation, no copy, no `do update`);
- the action that draws the token checks the row (ordinary form or proven role; no free column, no `schedule`/`then`, no `in batches`), writes the deadline in the same statement, and uses `:t` only there, in `return` and in `perform`;
- the column is never read: no `select`, sort, bound, `matches` or `returning`. Allowed: `invite = :param` and `invite is [not] null`;
- the write consumes the token (`invite = null`, or `delete`) and bounds the deadline (`> now()` on a `timestamp`, `>= today()` on a `date`), at the top level of the `where`; no `unscoped` action names the row by it without consuming it.

`lingot access`: `token proven: cases.invite`. A condition missing: E0305 names it. Still to declare: `auth_set_password` through a token. Recipe `roles`.

Reading by a value: a table joined (or read by `array`, `(select ...)`) on a column that is neither key nor reference (`x.client_name = w.name`), or by the value of a series (`x.day = today() - g.value`), returns the rows of every container that carries that value; `lingot access` writes it (`by value: ...`, `--json`: `"by_value"`) and lists it first. Link through the foreign key, or check that it is intended.

Members and roles per container: recipe `partage`. `operator` policy: recipe `operateur`. Writing for other accounts (notifying): recipe `mentions`.
