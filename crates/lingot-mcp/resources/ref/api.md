# Référence : API JSON

Complète `lingot://spec` (deux `expose` d'exemple). Jeton, exemples d'appels : recette `api`.

- Jeton exigé, sauf vue `public`. `post`, `put` : corps JSON (`application/json`, vide = `{}`). Sans jeton : 401.
- Paramètres : chemin, puis chaîne de requête (`get` avec `cursor`, `limit` ; `delete`) ou corps JSON.
- Réponses : `{"rows": [...], "next_cursor": ...}` (`null` sans `page`), un objet pour `returns one` ou le `return` d'une action.
- Erreurs `{"error": {"code": "..."}}` : 400 (ou le `status` du `check` : 403, 404, 409, 422), 401, 403, 404.
- Réponse d'une action par une vue : `expose action create_note as post "..." status 201 returns note_detail(note_id => id);`. Le corps est l'objet de cette vue `returns one`, lue dans la transaction de l'action (l'état qu'elle laisse, même sous concurrence), sous sa propre règle ; `id` (sans `:`) est une valeur du `return` ou un paramètre de l'action. Vue refusée ou vide : son erreur répond, l'action reste faite. Détail, `[api.errors]` : recette `api-contrat`.
- Liste sans curseur (vue à `limit`) : `expose view v as get "..." rows only;` rend `{"rows": [...]}`.
- Plusieurs vues, une route : `expose view all_bookings or my_bookings as get "/api/bookings";` (et `load`). La première vue qui admet l'appelant répond, sinon le dernier refus ; deux à quatre vues de mêmes colonnes et forme (E0607).
