# Recette : code métier en Rust (fonction d'extension)

Un calcul que la source n'écrit pas (barème, flux à lire, algorithme) : une fonction du module `ext/tarifs.wasm` (`lingot://recettes/extensions-module`). Bac à sable : ni réseau, ni disque, ni base, ni horloge, ni état entre deux appels.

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

- Types : `int`, `decimal(s)`, `bool`, `text`, `json` (E0552). Ni `id`, ni `date`, ni `file` : passe un `int` ou un `text`.
- Appel : `let v = f(args);` dans une action, nulle part ailleurs (E0553). Un argument ne lit pas de table. Argument `null` : `null`, sans appel. Un résultat `text` ou `json` peut être `null`.
- Plusieurs lignes : rends un `json` (65 536 octets au plus), puis `insert ... select ... from json_each(:doc, '') e`.
- Où : arguments tirés des seuls paramètres de l'action, l'appel se fait avant la transaction et ne retarde aucune écriture. Un argument venu d'un `let ... = select` : dans la transaction, garde-le court. `lingot explain <app> <action>` le dit.
- Bornes, par action : 100 000 000 unités de carburant avant la transaction, autant dedans ; 32 Mio ; résultat d'1 Mio. Au-delà `too_costly` (400). Panique, résultat mal formé : `extension_failed` (500). L'action est défaite.
- `lingot_check` contrôle module et signatures (E0550, E0551), note l'empreinte dans `ext/modules.lock` ; `lingot serve` refuse un module changé depuis (E0554). `lingot_access` liste les modules.
