# Recipe: a value computed per row (extension function in a view)

A value the source does not write, computed for each row returned: price from a scale, formatted amount, score. Module and declaration: `lingot://recettes/extensions`, `lingot://recettes/extensions-kit`.

```sql
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

view my_offers(nights int) as
  select l.id, l.title, quote(l.base_cents, :nights, 2, l.season) as total_cents
  from listings l
  where l.owner = session.user_id
  order by l.id
  page 20;
policy my_offers: authenticated;
```

- Place: a whole column of a view's `select`, named by `as`; or the condition of a view's `check`, to judge a parameter before the query (`check mots_valides(:q) else 'invalid'`, one call per read). Refused in `where`, `order by`, `group by`, a subquery, another expression (E0553): to filter or sort on the value, compute it in an action (`let v = f(...)`) and store it in a column.
- Arguments: columns, parameters, constants, computations, aggregates of a grouped view, with the exact types of the declaration; no `file`, no subquery. A `null` argument returns `null`, without a call.
- Purity: nothing to declare. A module has no clock, randomness or writes; each call has a fresh instance, a `static` keeps nothing from one row to the next.
- Cost: one call per row returned, after `limit` and the page: 20 calls for a page of 20, whatever the table. A landmark: 10 µs per call at least, 15 µs to format an amount, 190 µs to score 1 KiB of text.
- Bound: the calls of one read share `[extensions] view_fuel` (20,000,000 units, ceiling 1,000,000,000); a call costs 8,000 units at least. Exceeded: `too_costly` (400), the whole read refused. Panic on a row: `extension_failed` (500).
- Rate: the caller's per-minute count (`budgets_per_minute`), the one of actions; exhausted: 429 `extension_rate_limited`, `Retry-After`: what remains of the minute. The accounts of one address also share `address_budgets_per_minute` (120 budgets): a new account does not reopen it. The flip side: whoever exhausts that count closes these reads to everyone at their address (office, mobile carrier) until the end of the minute.
- Share: these reads hold at most `[extensions] view_share_percent` of the server's threads (50%); more than 1 s waiting: 429 `extension_busy`, `Retry-After`. Pages without calls and actions keep the rest.
- Layout: `layout ... load` of a view with calls spends the count on every page; an exhausted caller gets 429 everywhere. Load only a view without calls there.
- `ui="reference"`: the label may be the call (`f(...) as label`); a row whose call returns `null` is not listed. Not in `sort (...)` (E0410).
- `too_costly`: the log names the exhausted bound; `lingot logs` carries `ext_fuel=` per request, `lingot monitor` the total and the reads waiting.
- `lingot_check` announces a read's calls at most; `lingot explain <app> <view>` shows the call; `lingot access` lists these views.
- Page, API, `lingot-live` zone, `download ... as csv` (the whole export under `[extensions] fuel`). No `download ... through` on this view (E0605).
- Behind a proxy (`[server] proxies`), the address counted is that of `X-Forwarded-For`: the application's port must be reachable only through the proxy (local listening, firewall), otherwise the header can be forged and the per-address count no longer holds. A direct request without that header is reported once in the log.
