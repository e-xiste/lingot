# Recette : code métier en Rust (fonction d'extension)

Un calcul que la source n'écrit pas : une fonction du module `ext/tarifs.wasm`, écrit avec le kit (`lingot://recettes/extensions-kit`). Bac à sable : ni réseau, ni disque, ni base, ni horloge.

```sql
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

action quote_stay(listing_id id, nights int, guests int) as
begin
  let base = select l.base_cents from listings l where l.id = :listing_id and l.owner = session.user_id;
  check :base is not null else 'not_found' status 404;
  let total = quote(coalesce(:base, 0), :nights, :guests, 'high');
  check :total >= 0 else 'out_of_range';
  insert into quotes (listing_id, total_cents) values (:listing_id, :total);
  return :total as total_cents;
end;
```

- Types : `int`, `decimal(s)`, `bool`, `text`, `json`, `file` (E0552) ; un `id` n'y passe pas et ne se convertit pas (passe une autre colonne) ; une `date` : `extract(champ from x)`, un `int`. Fichier reçu, fichier produit, export : `lingot://recettes/extensions-fichiers`.
- Appel : `let v = f(args);` dans une action, ou colonne d'une vue (`lingot://recettes/extensions-vues`), rien d'autre (E0553). Un argument ne lit pas de table ; `null` rend `null`, sans appel. Résultat `text`, `json`, `file` : `null` admis ; après `check :v is not null else '...'`, il ne l'est plus.
- Plusieurs lignes : rends un `json`, puis `insert ... select ... from json_each(:doc, '') e`.
- Où : arguments tirés des seuls paramètres : avant la transaction, sans retenir les autres écritures. Argument venu d'un `let ... = select` : dans la transaction, garde-le court (`lingot explain <app> <action>`).
- Bornes par défaut, par action : 100 000 000 unités de carburant avant la transaction, autant dedans ; 32 Mio ; résultat `text` d'1 Mio, `json` de 65 536 octets, `file` de 2 Mio. Sinon `too_costly` (400). Panique, résultat mal formé : `extension_failed` (500). Action défaite.
- Relever une borne, dans `lingot.toml` : `[extensions]` `fuel`, `transaction_fuel`, `memory_bytes`, `text_bytes`, `json_bytes`, `file_bytes` (plafonds : E0130). Repère : lire un CSV de 10 000 lignes coûte 900 millions d'unités, soit `fuel = 1000000000`. `lingot access` liste les bornes.
- `too_costly` : le journal du serveur nomme la borne dépassée et la clé à relever.
- Débit, par compte (sinon par adresse) et par minute : 30 budgets (`fuel`) en tout, et 30 × 100 000 000 unités dans la transaction (environ 2,2 s du fil d'écriture), que `fuel` et `transaction_fuel` ne relèvent pas ; puis 429 `extension_rate_limited`. Seul `[extensions] budgets_per_minute` relève les deux.
- File : 16 requêtes à appel en cours ou en attente par appelant (les anonymes d'une adresse : un seul), puis 429 `extension_queue_full`. Relever `caller_waiting` (jusqu'à 1 024) et `caller_share_percent` (25 %).
- `lingot_check` contrôle module, bornes et signatures (E0550, E0551), note l'empreinte dans `ext/modules.lock` ; `lingot serve` refuse un module changé depuis (E0554).
