# Recette : une valeur calculée par ligne (fonction d'extension dans une vue)

Une valeur que la source n'écrit pas, calculée pour chaque ligne rendue : prix selon un barème, montant mis en forme, note. Module et déclaration : `lingot://recettes/extensions`, `lingot://recettes/extensions-kit`.

```sql
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

view my_offers(nights int) as
  select l.id, l.title, quote(l.base_cents, :nights, 2, l.season) as total_cents
  from listings l
  where l.owner = session.user_id
  order by l.id
  page 20;
policy my_offers: authenticated;
```

- Place : une colonne entière du `select` d'une vue, nommée par `as`. Refusé dans `where`, `order by`, `group by`, une sous-requête, une autre expression (E0553) : pour filtrer ou trier sur la valeur, calcule-la dans une action (`let v = f(...)`) et range-la dans une colonne.
- Arguments : colonnes, paramètres, constantes, calculs, agrégats d'une vue groupée, aux types exacts de la déclaration ; ni `file` ni sous-requête. Un argument `null` rend `null`, sans appel.
- Pureté : rien à déclarer. Un module n'a ni horloge, ni aléa, ni écriture ; chaque appel a une instance neuve, un `static` ne garde rien d'une ligne à l'autre.
- Coût : un appel par ligne rendue, après `limit` et la page : 20 appels pour une page de 20, quelle que soit la table. Repère : 10 µs l'appel au moins, 15 µs pour mettre un montant en forme, 190 µs pour noter 1 Kio de texte.
- Borne : les appels d'une lecture partagent `[extensions] view_fuel` (20 000 000 d'unités, plafond 1 000 000 000) ; un appel coûte 8 000 unités au moins. Dépassée : `too_costly` (400), lecture refusée entière. Panique sur une ligne : `extension_failed` (500).
- Débit : le compte par minute de l'appelant (`budgets_per_minute`), celui des actions ; épuisé : 429 `extension_rate_limited`.
- `lingot_check` annonce les appels d'une lecture au plus ; `lingot explain <app> <vue>` montre l'appel ; `lingot access` liste ces vues.
- Page, API, zone `lingot-live`, `download ... as csv` (tout l'export sous `[extensions] fuel`). Pas de `download ... through` sur cette vue (E0605).
