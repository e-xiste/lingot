# Recette : API JSON

```sql
expose view my_notebooks   as get  "/api/notebooks";
expose view notebook_notes as get  "/api/notebooks/{notebook_id}/notes";
expose action create_note  as post "/api/notebooks/{notebook_id}/notes" status 201;
```

Une vue s'expose en `get`, une action en `post`, `put`, `patch` ou `delete`, sous sa règle (`policy`). `expose view a or b as get "..."` : la première vue dont la règle admet l'appelant répond ; `a when (:q is not null) or b` saute `a` sans `?q=` (E0607).

Jeton : l'utilisateur le crée par un formulaire `auth_create_token` (`lingot://recettes/formulaires`) et l'envoie dans `Authorization: Bearer lgt_...`. Les cookies sont ignorés sous `/api/`. Révoquer : formulaire `auth_revoke_tokens` (`label` vide : tous ses jetons).

```
GET /api/notebooks/7/notes?pinned=true&cursor=...
200 {"rows": [{"id": 1, "title": "Idée", "pinned": true, "remind_on": null}], "next_cursor": null}

POST /api/notebooks/7/notes      Content-Type: application/json
{"title": "Idée", "remind_on": "2027-01-15"}
201 {"id": 2}
```

- Clés JSON : les noms des colonnes projetées, dans l'ordre du `select`. Types : nombre pour `id` et `int`, booléen, chaîne pour `text`, `date`, `timestamp` et énumération, `null`.
- Vue `returns one` : l'objet seul. Action sans `return` : `{}`. Corps vide d'un `post`, `put` : `{}`.
- Un paramètre de chemin ne se répète pas dans le corps.

| Statut | Corps | Cause |
|---|---|---|
| 400 | `{"error": {"code": "invalid_param", "param": "day", "expected": "date (YYYY-MM-DD)"}}` | paramètre absent, inconnu, mal formé |
| 405 | `method_not_allowed` | mauvaise méthode ; l'en-tête `Allow` donne la bonne |
| 415 | `unsupported_media_type` | corps non JSON, ou corps sur `get`/`delete` (`?label=x`) |
| 400 | `title_length` | le code du `check` échoué |
| 400 | `invalid_cursor` | curseur d'une autre requête |
| 401 | `unauthenticated` | jeton absent (jugé avant toute validation) ou invalide |
| 403 | `forbidden` | règle refusée |
| 404 | `not_found` | `returns one` sans ligne |

Modification partielle (`patch`, paramètres `= absent`) : `lingot://ref/actions`.

Refus souvent demandés :
- Clé exigée : un paramètre sans défaut (`body text`). Absente du JSON : 400 `invalid_param`. Un champ de formulaire vide vaut `''`. Avec `= ''`, la clé absente passe.
- `PATCH {}` refusé : `check :title is not absent or :body is not absent else 'invalid';`.
- 404 pour une ligne absente comme pour un appelant refusé : `policy restore: can_edit_note(:note_id) else not_found;` (sans `else`, le refus répond 403).
