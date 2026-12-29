# Recipe: free slots of a day

`generate_series(a, b[, step])` returns the integers from `a` to `b` included in `g.value`. First source of the `from`; its bounds read no column.

```sql
-- 36 quarter hours from 9 am, without those already taken.
view service_slots(service_id id, staff_id id, day date) returns one as
  select array(select :day + interval '9 hours' + g.value * interval '15 minutes'
    from generate_series(0, 35) g
    where :day + interval '9 hours' + g.value * interval '15 minutes'
            + s.minutes * interval '1 minute' <= :day + interval '18 hours'
      and not exists (select 1 from bookings b
        where b.staff_id = :staff_id
          and b.start < :day + interval '9 hours' + g.value * interval '15 minutes'
                        + s.minutes * interval '1 minute'
          and b.start > :day + interval '9 hours' + g.value * interval '15 minutes'
                        - interval '4 hours'
          and b.start + b.duration_min * interval '1 minute'
                > :day + interval '9 hours' + g.value * interval '15 minutes')
    order by g.value limit 36) as slots
  from services s where s.id = :service_id and s.active = true;
policy service_slots: public;
```

Response: `{"slots": ["2027-03-02T09:00:00Z", ...]}`: without alias, values (`{{#each v.slots as s}}{{s}}{{/each}}`); with `as starts_at`, objects. 404 if the service is missing.

- The series leads the `array` (order, `limit` ≤ 100) or the view itself: `select ... from generate_series(0, 35) g where ... order by g.value limit 36`, which returns `rows`. Never `page`.
- `b.staff_id = :staff_id` reaches the table; the inequalities on `b.start` bound the index `(staff_id, start)` (4 hours: the longest service); overlapping means starting before the slot ends and ending after it starts.
- Join: `from generate_series(0, 6) g join shifts s on s.weekday = g.value`. Action: `insert into t (n) select g.value from generate_series(1, :n) g;`.
