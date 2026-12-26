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

- Place : une colonne entière du `select` d'une vue, nommée par `as` ; ou la condition d'un `check` de la vue, pour juger un paramètre avant la requête (`check mots_valides(:q) else 'invalid'`, un appel par lecture). Refusé dans `where`, `order by`, `group by`, une sous-requête, une autre expression (E0553) : pour filtrer ou trier sur la valeur, calcule-la dans une action (`let v = f(...)`) et range-la dans une colonne.
- Arguments : colonnes, paramètres, constantes, calculs, agrégats d'une vue groupée, aux types exacts de la déclaration ; ni `file` ni sous-requête. Un argument `null` rend `null`, sans appel.
- Pureté : rien à déclarer. Un module n'a ni horloge, ni aléa, ni écriture ; chaque appel a une instance neuve, un `static` ne garde rien d'une ligne à l'autre.
- Coût : un appel par ligne rendue, après `limit` et la page : 20 appels pour une page de 20, quelle que soit la table. Repère : 10 µs l'appel au moins, 15 µs pour mettre un montant en forme, 190 µs pour noter 1 Kio de texte.
- Borne : les appels d'une lecture partagent `[extensions] view_fuel` (20 000 000 d'unités, plafond 1 000 000 000) ; un appel coûte 8 000 unités au moins. Dépassée : `too_costly` (400), lecture refusée entière. Panique sur une ligne : `extension_failed` (500).
- Débit : le compte par minute de l'appelant (`budgets_per_minute`), celui des actions ; épuisé : 429 `extension_rate_limited`, `Retry-After` : ce qui reste de la minute. Les comptes d'une même adresse partagent en plus `address_budgets_per_minute` (120 budgets) : un compte neuf n'en rouvre pas. Revers : qui épuise ce compte ferme ces lectures à tous ceux de son adresse (bureau, opérateur mobile) jusqu'à la fin de la minute.
- Part : ces lectures tiennent au plus `[extensions] view_share_percent` des fils du serveur (50 %) ; plus de 1 s d'attente : 429 `extension_busy`, `Retry-After`. Pages sans appel et actions gardent le reste.
- Mise en page : `layout ... load` d'une vue à appels dépense le compte à chaque page ; l'appelant épuisé reçoit 429 partout. N'y charge qu'une vue sans appel.
- `ui="reference"` : le libellé peut être l'appel (`f(...) as label`) ; une ligne dont l'appel rend `null` n'est pas listée. Pas dans `sort (...)` (E0410).
- `too_costly` : le journal nomme la borne épuisée ; `lingot logs` porte `ext_fuel=` par requête, `lingot monitor` le total et les lectures en attente.
- `lingot_check` annonce les appels d'une lecture au plus ; `lingot explain <app> <vue>` montre l'appel ; `lingot access` liste ces vues.
- Page, API, zone `lingot-live`, `download ... as csv` (tout l'export sous `[extensions] fuel`). Pas de `download ... through` sur cette vue (E0605).
- Derrière un proxy (`[server] proxies`), l'adresse comptée est celle de `X-Forwarded-For` : le port de l'application ne doit s'atteindre que par le proxy (écoute locale, pare-feu), sinon l'en-tête se forge et le compte par adresse ne tient plus. Une requête directe sans cet en-tête est signalée une fois au journal.
