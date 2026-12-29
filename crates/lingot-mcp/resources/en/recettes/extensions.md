# Recipe: business code in Rust (extension function)

A computation the source does not write: a function of the module `ext/tarifs.wasm`, written with the kit (`lingot://recettes/extensions-kit`). Sandbox: no network, disk, database or clock.

```sql
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

action quote_stay(listing_id id, nights int, guests int) as
begin
  let base = select l.base_cents from listings l where l.id = :listing_id and l.owner = session.user_id;
  check :base is not null else 'not_found' status 404;
  let total = quote(coalesce(:base, 0), :nights, :guests, 'high');
  check :total >= 0 else 'out_of_range';
  insert into quotes (listing_id, total_cents) values (:listing_id, :total);
  return :total as total_cents;
end;
```

- Types: `int`, `decimal(s)`, `bool`, `text`, `json`, `file` (E0552); an `id` does not go through and is not converted (pass another column); a `date`: `extract(field from x)`, an `int`. File received, file produced, export: `lingot://recettes/extensions-fichiers`.
- Call: `let v = f(args);` in an action, or a column of a view (`lingot://recettes/extensions-vues`), nothing else (E0553). An argument does not read a table; `null` returns `null`, without a call. A `text`, `json`, `file` result: `null` allowed; after `check :v is not null else '...'`, it no longer is.
- Several rows: return a `json`, then `insert ... select ... from json_each(:doc, '') e`.
- Where: arguments drawn from the parameters only: before the transaction, without holding back the other writes. An argument from a `let ... = select`: inside the transaction, keep it short (`lingot explain <app> <action>`).
- Default bounds, per action: 100,000,000 fuel units before the transaction, as many inside; 32 MiB; a `text` result of 1 MiB, `json` of 65,536 bytes, `file` of 2 MiB. Otherwise `too_costly` (400). Panic, malformed result: `extension_failed` (500). Action undone.
- Raising a bound, in `lingot.toml`: `[extensions]` `fuel`, `transaction_fuel`, `memory_bytes`, `text_bytes`, `json_bytes`, `file_bytes` (ceilings: E0130). A landmark: reading a 10,000-row CSV costs 900 million units, so `fuel = 1000000000`. `lingot access` lists the bounds.
- `too_costly`: the server log names the bound exceeded and the key to raise.
- Rate, per account (otherwise per address) and per minute: 30 budgets (`fuel`) in all, and 30 × 100,000,000 units inside the transaction (about 2.2 s of the write thread), which `fuel` and `transaction_fuel` do not raise; then 429 `extension_rate_limited`. Only `[extensions] budgets_per_minute` raises both.
- Queue: 16 requests with a call running or waiting per caller (the anonymous visitors of one address: a single one), then 429 `extension_queue_full`. Raise `caller_waiting` (up to 1,024) and `caller_share_percent` (25%).
- `lingot_check` checks module, bounds and signatures (E0550, E0551), notes the fingerprint in `ext/modules.lock`; `lingot serve` refuses a module changed since (E0554).
