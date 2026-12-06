# Recette : opérateur, horloge, planification

```toml
[operator]
token_env = "OPS_TOKEN" # nom d'une variable d'environnement, lue au démarrage
header = "X-Ops-Token"  # commence par X-
```

```sql
view outbox_all() as select o.id, o.kind, o.body from outbox o order by o.id limit 1000;
policy outbox_all: operator;
expose view outbox_all as get "/_ops/outbox";

action purge() as
begin
  let n = delete from outbox where sent = true and sent_at <= now() - interval '30 days';
  return :n as deleted;
end;
policy purge: operator;
expose action purge as delete "/_ops/outbox";
schedule purge every interval '1 hour';

expose action clock_set as put "/_ops/clock";
expose action clock_read as get "/_ops/clock";
```

- `operator` : la requête passe si l'en-tête vaut la variable (définie, non vide) ; sinon 404, comme une route inconnue. Ni session ni jeton ; `session.user_id` vaut `null`.
- Une unité `operator` ne s'atteint que par `expose` (chemin libre hors `/_action/`, `/_lingot/`, `/static/`) ou `schedule` : ni `load`, ni formulaire.
- Elle parcourt une table entière sans `scan (...)` : `where` facultatif, aucune égalité exigée ; `lingot_explain` et `lingot_access` le signalent. Une vue garde `limit`, `page` ou `returns one`.
- Dans toute action : `let n = update ...;` ou `let n = delete ...;` (lignes touchées, `int`) ; `expose ... as put` (corps JSON, vide = `{}`) ou `as delete` (paramètres en chaîne de requête).
- Horloge, actions intégrées sans `policy` : `PUT {"now": "2027-03-01T08:00:00Z"}` fige `now()`, `today()` et les défauts de colonne ; `{"now": null}` rend l'heure réelle. Réponse des deux : `{"now": "...", "fixed": true}` (heure réelle : à la seconde). Sessions et jetons restent à l'heure réelle.
- `schedule` : action `operator` sans paramètre obligatoire, une seule fois, de 1 seconde à 1 jour. Premier passage un intervalle après le démarrage ; suspendue tant que l'horloge est figée ; un échec est écrit dans la sortie d'erreur.
