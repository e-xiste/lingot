# Recette : contrat JSON

## Objet imbriqué : alias pointé

```sql
view staff_bookings(staff_id id) as
  select b.id, s.id as service.id, s.name as service.name, c.name as client.name
  from bookings b join services s on s.id = b.service_id
    left join clients c on c.id = b.client_id
  where b.staff_id = :staff_id order by b.start, b.id page 20;
```

```
{"rows": [{"id": 41, "service": {"id": 3, "name": "Coupe"}, "client": {"name": null}}], "next_cursor": null}
```

- `as objet.clé`, un seul niveau. L'objet prend la place de sa première clé ; ses clés suivent l'ordre du `select`.
- `left join` sans ligne : l'objet reste, ses valeurs sont `null` (jamais `"client": null`).
- Dans une vue (`returns one`, `page`, `limit`) et dans un `array(select ...)` ; ni dans une action, ni dans une autre sous-requête (E0220).
- Un nom est une colonne ou un objet, pas les deux ; un objet ne porte pas le nom d'un alias de table.
- Tri : `order by service.name`. Gabarit : `{{b.service.name}}` ; `{{b.service}}` seul est refusé.

## Réponse d'une action : `returns vue(...)`

```sql
expose action create_booking as post "/api/bookings" status 201 returns booking(id => id);
```

- La vue `returns one` est lue dans la transaction de l'action, juste après elle (l'état qu'elle laisse, même sous concurrence), sous sa règle et ses `check` : corps de son `GET`, statut de l'`expose`.
- `param => nom` : valeur du `return` ou paramètre de l'action, sans `:` ni littéral.
- La vue refuse (403, 404, `check`) : son erreur répond, **l'action reste faite**.
- Action `operator` : vue `operator` (E0606).

## Renommer les codes du serveur

```toml
[api.errors]
invalid_param = "invalid"
```

JSON des `expose` ; statut et en-tête `X-Lingot-Error` gardés. Pas les codes des `check`. Clés : `bad_path bad_query body_too_large division_by_zero forbidden foreign_key_violation internal invalid_cursor invalid_json invalid_param invalid_redirect method_not_allowed no_browser not_found overflow password_too_short timeout too_costly unauthenticated unique_violation unsupported_media_type`.
