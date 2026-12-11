# Recette : code métier en Rust (fonction d'extension)

Un calcul que la source n'écrit pas : une fonction du module `ext/tarifs.wasm` (`lingot://recettes/extensions-module`). Bac à sable : ni réseau, ni disque, ni base, ni horloge.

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

- Types : `int`, `decimal(s)`, `bool`, `text`, `json` (E0552) ; un `id`, une `date` : en `int` ou `text`.
- Appel : `let v = f(args);` dans une action, rien d'autre (E0553). Un argument ne lit pas de table ; `null` rend `null`, sans appel. Résultat `text`, `json` : `null` admis.
- Plusieurs lignes : rends un `json` (65 536 octets, 32 niveaux au plus), puis `insert ... select ... from json_each(:doc, '') e`.
- Où : arguments tirés des seuls paramètres : avant la transaction. Argument venu d'un `let ... = select` : dans la transaction, garde-le court (`lingot explain <app> <action>`).
- Bornes, par action : 100 000 000 unités de carburant avant la transaction, autant dedans (copie : 1 par 8 octets) ; 32 Mio, 4 tables de 65 536 éléments ; résultat d'1 Mio. Sinon `too_costly` (400). Panique, résultat mal formé : `extension_failed` (500). Action défaite.
- Débit : 30 budgets par minute et par compte (sinon par adresse), puis 429 `extension_rate_limited` ; `[extensions] budgets_per_minute`.
- `lingot_check` contrôle module, bornes et signatures (E0550, E0551), note l'empreinte dans `ext/modules.lock` ; `lingot serve` refuse un module changé depuis (E0554).
