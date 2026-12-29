# Recipe: operator, clock, scheduling

```toml
[operator]
token_env = "OPS_TOKEN" # name of an environment variable, read at startup
header = "X-Ops-Token"  # starts with X-
```

```sql
view outbox_all() as select o.id, o.kind, o.body from outbox o order by o.id limit 1000;
policy outbox_all: operator;
expose view outbox_all as get "/_ops/outbox";

action purge() as
begin
  let n = delete from outbox where sent = true and sent_at <= now() - interval '30 days';
  return :n as deleted;
end;
policy purge: operator;
expose action purge as delete "/_ops/outbox";
schedule purge every interval '1 hour';

expose action clock_set as put "/_ops/clock";
expose action clock_read as get "/_ops/clock";
```

- `operator`: the request goes through if the header equals the variable (defined, non-empty); otherwise 404, like an unknown route. No session or token; `session.user_id` is `null`.
- An `operator` unit is reached only by `expose` (any path outside `/_action/`, `/_lingot/`, `/static/`) or `schedule`: no `load`, no form.
- It scans a whole table without `scan (...)`: `where` optional, no equality required; `lingot_explain` and `lingot_access` flag it. A view keeps `limit`, `page` or `returns one`.
- In any action: `let n = update ...;` or `let n = delete ...;` (rows touched, `int`); `expose ... as put` (JSON body, empty = `{}`) or `as delete` (parameters in the query string).
- Clock, built-in actions without `policy`: `PUT {"now": "2027-03-01T08:00:00Z"}` fixes `now()`, `today()` and column defaults; `{"now": null}` gives back real time. Response of both: `{"now": "...", "fixed": true}` (real time: to the second). Sessions and tokens stay on real time.
- `schedule`: an `operator` action without required parameter, once only, from 1 second to 1 day. First run one interval after startup; suspended while the clock is fixed; a failure is written to the error output.
