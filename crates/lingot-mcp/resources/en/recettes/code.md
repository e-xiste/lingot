# Recipe: one-time code, counted attempts

A refused `check` undoes the whole action, counter included. To count a failure, the action does not refuse: it writes the counter, acts only if the code is right, and tells the result. The cap is **per account and per window**: a single live code per account, no new code before ten minutes, and the counter goes back to zero only with it.

```sql
table codes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  order_id id references orders(id) on delete set null,
  code text not null,
  sent_at timestamp not null default now(),
  tries int not null default 0,
  unique (owner)
);

action ask_code(order_id id) as
begin
  let live = select count(*) from codes c
    where c.owner = session.user_id and c.sent_at > now() - interval '10 minutes';
  check :live = 0 else 'code_already_sent' status 409;
  let code = random_code(6);
  insert into codes (order_id, code) values (:order_id, :code)
    on conflict (owner) do update
      set order_id = excluded.order_id, code = excluded.code, sent_at = now(), tries = 0;
end;
policy ask_code: owns_order(:order_id);

action confirm(order_id id, code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'bad_code';
  let good = select count(*) from codes c
    where c.owner = session.user_id and c.order_id = :order_id and c.code = :code
      and c.sent_at > now() - interval '10 minutes' and c.tries < 5;
  update codes set tries = tries + 1 where owner = session.user_id and :good = 0;
  delete from codes where owner = session.user_id and :good = 1;
  delete from orders where id = :order_id and owner = session.user_id and :good = 1;
  return case when :good = 1 then '/orders' else '/orders/' || :order_id || '/confirm?wrong=1' end as redirect;
end;
policy confirm: authenticated;
```

- Bound: five attempts per account and per ten minutes, whatever the number of requests (six digits: one chance in 200,000 per window). `unique (owner)` and not `(owner, order_id)`: otherwise each order reopens five attempts. `ask_code` resets `tries` to 0 only once the window has passed; before, it answers 409.
- `on delete set null`, not `cascade`: deleting the order must not erase the counter. A right code deletes its row: it serves only once, and the next one can be requested.
- `random_code(n)`: `n` digits (4 to 12), leading zeros kept, same randomness as `random_token()`; only `let code = random_code(6);`. The code is sent by an `effect` (recipe `effets`); a history table does not keep it.
- `:good` is 0 or 1: every write that follows carries it in its `where`.
- The page reads `wrong` (`page "/orders/{order_id}/confirm" (order_id id, wrong int = null)`) and says "wrong code"; through the API, `return :good as ok;`.
- Field: `lingot://ui/composants/inputotp`.
