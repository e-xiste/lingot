# Recette : créneaux libres d'une journée

`generate_series(a, b[, pas])` rend les entiers de `a` à `b` inclus dans `g.value`. Première source du `from` ; ses bornes ne lisent aucune colonne.

```sql
-- 36 quarts d'heure dès 9 h, moins ceux qui chevauchent une réservation.
view free_slots(staff_id id, day date, minutes int) as
  select :day + interval '9 hours' + g.value * interval '15 minutes' as start
  from generate_series(0, 35) g
  where :day + interval '9 hours' + g.value * interval '15 minutes'
          + :minutes * interval '1 minute' <= :day + interval '18 hours'
    and not exists (select 1 from bookings b
      where b.staff_id = :staff_id
        and b.start < :day + interval '9 hours' + g.value * interval '15 minutes'
                      + :minutes * interval '1 minute'
        and b.start > :day + interval '9 hours' + g.value * interval '15 minutes'
                      - interval '4 hours'
        and b.start + b.duration_min * interval '1 minute'
              > :day + interval '9 hours' + g.value * interval '15 minutes')
  order by g.value limit 36;
policy free_slots: public;
```

- Chevauchement : commencer avant la fin du créneau et finir après son début. Se toucher n'est pas se chevaucher.
- L'égalité `b.staff_id = :staff_id` atteint la table ; les deux inégalités sur `b.start`, calculées depuis `g.value`, bornent l'index `(staff_id, start)`. La borne basse (4 heures : la plus longue prestation) évite de relire le passé ; la fin, calculée sur une colonne, est un filtre.
- `order by g.value` suit la suite ; tout autre tri est en mémoire. `limit` (ou `returns one` avec agrégat), jamais `page`.
- Plus de 1 000 valeurs, ou un pas nul ou négatif : `overflow` (400). `a > b` : aucune ligne.
- Une table se joint par une égalité : `from generate_series(0, 6) g join shifts s on s.weekday = g.value`. Dans une action : `insert into t (n) select g.value from generate_series(1, :n) g;`, ou `let` avec un agrégat.
