# Recipe: lists without equality (catalogue, administration, totals)

A view reaches its first table by an equality (E0401). If it must read it whole, it says so last: `scan (<table>)`. The deduced index serves the equalities to literals, then the order.

```sql
-- Public catalogue: index (active, name, id).
view catalogue() as
  select s.id, s.name, s.price from services s
  where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;

-- Administration list: cursor on the index (start desc, id).
view all_bookings(q text = null) as
  select b.id, b.client, s.name as service, b.start
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q))
                    or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 20 scan (bookings);
policy all_bookings: is_staff();

-- Total per day, highest first.
view revenue(staff_id id) as
  select date(b.start) as day, sum(b.price) as total, count(*) as n
  from bookings b where b.staff_id = :staff_id
  group by date(b.start) order by total desc, day limit 100;
policy revenue: is_staff();
```

- `scan` names the first table, and only if no equality bounds it; a joined table and a subquery stay reached by an equality. Refused outside a view, in an `operator` unit, a `returns one` view without aggregate. `lingot_explain` and `lingot_access` show it.
- Staff (everything) and client (theirs, by index) on one route: `expose view all_bookings or my_bookings as get "/api/bookings";` (E0607).
- `contains(t, pattern)`: exact substring. Written as above (a bare column or under `lower`, alone or in `or`, tables joined by a key), Lingot keeps a trigram index: a rare or absent pattern reads only its rows (`Preselect` in `lingot_explain`); otherwise `lingot check` writes a note and the form to write. Field: `<form method="get" action="/admin"><input name="q" value="{{params.q}}"></form>`.
- Page N typed (`?q=…&page=3`): `page 20 numbered 50` gives the view `page int = 1`; pass `page => :page`. Cost: (N − 1) × 20 rows skipped, bound in `lingot_explain`.
- Sorting by an expression or alias (`order by total desc`): in memory, hence `limit`, never `page`.
- Read again with no write in between, a costly view is served from memory: write neither a cache nor a counts table.
