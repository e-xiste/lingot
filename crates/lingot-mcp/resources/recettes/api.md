# Recette : API JSON

```sql
expose view my_notebooks   as get  "/api/notebooks";
expose view notebook_notes as get  "/api/notebooks/{notebook_id}/notes";
expose action create_note  as post "/api/notebooks/{notebook_id}/notes" status 201;
```

Une vue s'expose en `get`, une action en `post`, `put` ou `delete`. La règle (`policy`) de la vue ou de l'action s'applique telle quelle.

Jeton : l'utilisateur le crée par un formulaire `auth_create_token` (voir `lingot://recettes/formulaires`) et l'envoie dans `Authorization: Bearer lgt_...`. Les cookies sont ignorés sous `/api/`.

```
GET /api/notebooks/7/notes?pinned=true&cursor=...
200 {"rows": [{"id": 1, "title": "Idée", "pinned": true, "remind_on": null}], "next_cursor": null}

POST /api/notebooks/7/notes      Content-Type: application/json
{"title": "Idée", "remind_on": "2027-01-15"}
201 {"id": 2}
```

- Clés JSON : les noms des colonnes projetées, dans l'ordre du `select`. Types : nombre pour `id` et `int`, booléen, chaîne pour `text`, `date`, `timestamp` et énumération, `null`.
- Vue `returns one` : l'objet seul. Action sans `return` : `{}`.
- Un paramètre de chemin ne se répète pas dans le corps. Un paramètre inconnu est refusé.

| Statut | Corps | Cause |
|---|---|---|
| 400 | `{"error": {"code": "invalid_param", "param": "day", "expected": "date (YYYY-MM-DD)"}}` | paramètre absent, inconnu ou mal formé |
| 405 | `method_not_allowed` | mauvaise méthode ; l'en-tête `Allow` donne la bonne |
| 413 | `body_too_large` | corps trop gros |
| 415 | `unsupported_media_type` | `post`, `put` sans `Content-Type: application/json` |
| 400 | `{"error": {"code": "title_length"}}` | le code du `check` échoué |
| 400 | `{"error": {"code": "invalid_cursor"}}` | curseur d'une autre requête |
| 401 | `{"error": {"code": "unauthenticated"}}` | jeton absent ou invalide |
| 403 | `{"error": {"code": "forbidden"}}` | règle refusée |
| 404 | `{"error": {"code": "not_found"}}` | `returns one` sans ligne |
