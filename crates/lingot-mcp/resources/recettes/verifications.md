# Recette : refuser un paramètre dans une vue (`check`)

Un filtre rend une liste vide ; un `check` répond « paramètre invalide ». Il s'écrit avant le `select`, sans `;`, comme dans une action :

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

- Ordre : la règle d'accès (401, 403 : un appelant refusé n'apprend rien), puis chaque `check` dans l'ordre, puis le curseur et la requête.
- Statut : 400, ou `status` 403, 404, 409, 422. Un code (minuscules, chiffres, `_`) a un seul statut par vue. Huit `check` au plus.
- La condition lit les paramètres, `session.user_id`, `now()`, `today()`, des prédicats, des `exists (...)` bornés (E0401) ; ni colonne de la vue, ni agrégat, ni `generate_series`. `null` échoue : pour un paramètre optionnel, `check :n is null or :n > 0 else 'bad_n'`.
- Toute vue : `returns one`, `page`, `limit`. Un prédicat n'a pas de `check`.
- Page HTML (`load`) et `download` : la page d'erreur du statut ; le code est dans l'en-tête `X-Lingot-Error`. Un gabarit ne le lit pas : pour le dire dans la page, projette un drapeau (`:day >= today() as day_ok`) et teste-le.
- Paramètre de page mal formé : `page "/slots" (day date = null else 'bad_day')` rend la page avec le défaut et `{{#if request.error == 'bad_day'}}` (`lingot://erreurs/E0510`).
- `lingot_explain` liste les `check`. Erreurs : `lingot://erreurs/E0221`.
