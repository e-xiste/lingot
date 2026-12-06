# Recette : créneaux libres d'une journée

`generate_series(a, b[, pas])` rend les entiers de `a` à `b` inclus dans `g.value`. Première source du `from` ; ses bornes ne lisent aucune colonne.

```sql
-- 36 quarts d'heure dès 9 h, sans ceux déjà pris.
view service_slots(service_id id, staff_id id, day date) returns one as
  select array(select :day + interval '9 hours' + g.value * interval '15 minutes' as starts_at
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

Réponse : `{"slots": [{"starts_at": "2027-03-02T09:00:00Z"}, ...]}` ; 404 si la prestation manque.

- La suite mène l'`array` (tri, `limit` ≤ 100) ou la vue elle-même : `select ... from generate_series(0, 35) g where ... order by g.value limit 36`, qui rend `rows`. Jamais `page`.
- Chevauchement : commencer avant la fin du créneau et finir après son début.
- `b.staff_id = :staff_id` atteint la table ; les inégalités sur `b.start` bornent l'index `(staff_id, start)` (4 heures : la plus longue prestation).
- Plus de 1 000 valeurs, ou un pas ≤ 0 : `overflow` (400). `a > b` : rien.
- Jointure : `from generate_series(0, 6) g join shifts s on s.weekday = g.value`. Action : `insert into t (n) select g.value from generate_series(1, :n) g;`.
