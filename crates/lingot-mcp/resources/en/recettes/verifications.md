# Recipe: refuse a parameter in a view (`check`)

A filter returns an empty list; a `check` answers "invalid parameter". It is written before the `select`, without `;`, as in an action:

```sql
view free_slots(staff_id id, day date) as
  check :day between today() and today() + 60 else 'day_out_of_range'
  check exists (select 1 from staff s where s.id = :staff_id) else 'unknown_staff' status 404
  select b.id, b.start from bookings b
  where b.staff_id = :staff_id and b.day = :day
  order by b.start, b.id limit 50;
policy free_slots: public;
```

```
GET /api/staff/7/slots?day=2019-01-01   400 {"error": {"code": "day_out_of_range"}}
GET /api/staff/999/slots?day=2027-03-02 404 {"error": {"code": "unknown_staff"}}
```

- Order: the access policy (401, 403: a refused caller learns nothing), then each `check` in order, then the cursor and the query.
- Status: 400, or `status` 403, 404, 409, 422. A code (lower case, digits, `_`) has a single status per view. Eight `check`s at most.
- The condition reads the parameters, `session.user_id`, `now()`, `today()`, predicates, bounded `exists (...)` (E0401); no column of the view, no aggregate, no `generate_series`. `null` fails: for an optional parameter, `check :n is null or :n > 0 else 'bad_n'`.
- Any view: `returns one`, `page`, `limit`. A predicate has no `check`.
- HTML page (`load`) and `download`: the status's error page; the code is in the `X-Lingot-Error` header. A template does not read it: to say it in the page, project a flag (`:day >= today() as day_ok`) and test it.
- A malformed page parameter: `page "/slots" (day date = null else 'bad_day')` renders the page with the default and `{{#if request.error == 'bad_day'}}` (`lingot://erreurs/E0510`).
- `lingot_explain` lists the `check`s. Errors: `lingot://erreurs/E0221`.
