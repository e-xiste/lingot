# Recipe: declared rate limit (anonymous or account)

A `public` action that judges a code or writes for an anonymous visitor is bounded in its policy, without table or counter:

```sql
action open_tracking(code text) as
begin
  let pid = select p.id from parcels p where p.code = :code;
  check :pid is not null else 'unknown_code' status 404;
  let token = random_token();
  insert into visits (parcel_id, token) values (:pid, :token);
  return :token as token;
end;
policy open_tracking: public limit 10 failures per interval '10 minutes';
```

```html
{{#if request.error == 'rate_limited'}}<p>Trop d'essais : réessayez dans {{request.retry_after}} s.</p>{{/if}}
```

- `limit <n> [failures] per interval '<duration>' [by account]`, after the policy, before `unscoped` / `unguarded` (not on a page or a `download`: in the view's policy). `n` from 1 to 100,000, duration from one second to one day, sliding window.
- Counted **per client address**: IPv4 address, /64 in IPv6 (behind `[server] proxies`, the address the proxy forwards). `by account`: per account, a non-`public` policy.
- Guaranteed: never more than `n` counted calls per key within the window. Up to 16, exact count; beyond, by 31 periods: a refusal may last one period more (`lingot check` notes it when that exceeds a minute).
- Whoever exhausts their count closes nothing to others, within these bounds: beyond 64 /64s tracked in a /48, the next ones count together; beyond 32,768 addresses tracked per policy, a new address counts with its prefix (/24 then /16; /48 then /32), under the same limit. Never wider than a per-address limit; an address behind a shared prefix (school, carrier) may be refused earlier.
- `failures`: only a refused call counts, at its end (a `check`, an error, the policy for a signed-in account: 403). An anonymous visitor sent to login (401) is not counted. Once the limit is reached, even the right code is refused. Simultaneous calls are never judged beyond `n`: past it, the call waits for another to end (1 s at most, then 429 `Retry-After: 1`); correct calls all go through. Without `failures`, every call counts (e-mail, sign-up).
- Beyond: code `rate_limited`. API and route: 429 with `Retry-After` (seconds). Form: 303 to the page, `request.error` is `rate_limited` and `request.retry_after` the seconds.
- A view is bounded the same way (`policy by_code: public limit 60 per interval '1 minute';`): its page or route answers 429. `failures` only makes sense there with a `check` or `returns one`.
- The operator, `schedule` and `effect` are not counted. The counters are in memory: a restart empties them, `lingot dev` too on each source reload; several servers each count on their own.
- `lingot access` lists each limit (`--json`: `"limit"`). `lingot check` notes a `public` action that writes or judges input without a limit, with the line to write. `auth_login` and `auth_signup` already have theirs.
- A per-account cap tied to data (one live code, five attempts): recipe `code`.
- Public form (contact, comment): the limit, plus a trap field that a robot fills. `action contact(body text, website text = '')`, at the top of `begin`: `check :website = '' else 'invalid';`. In the form: `<input name="website" value="" hidden tabindex="-1" autocomplete="off">`.
