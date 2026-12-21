# Recette : fichier reçu, fichier produit, export par un module

Module écrit avec le kit : `lingot://recettes/extensions-kit`. Un `file` en argument : les octets du fichier envoyé. Un `file` en résultat : un nom et un contenu.

```sql
table imports (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc file not null,
  report file not null
);
extern function read_listings(doc file) returns json from "tarifs.wasm";
extern function import_report(doc file) returns file from "tarifs.wasm";
extern function listings_csv(doc json) returns file from "tarifs.wasm";

action import_file(doc file) as
begin
  let rows = read_listings(:doc);
  check :rows is not null else 'bad_file';
  let report = import_report(:doc);
  check :report is not null else 'bad_file';
  insert into listings (reference, title)
    select coalesce(json_text(e.value, '/reference'), ''), coalesce(json_text(e.value, '/title'), '')
    from json_each(:rows, '') e
    on conflict (owner, reference) do update set title = excluded.title;
  insert into imports (doc, report) values (:doc, :report);
end;
policy import_file: authenticated;

view all_listings() as
  select l.id, l.reference, l.title from listings l
  where l.owner = session.user_id order by l.reference, l.id page 500;
policy all_listings: authenticated;
download "/exports/listings.csv" () from all_listings() through listings_csv;
```

Formulaire : `<form lingot-action="import_file"><input type="file" name="doc"><button>Importer</button></form>`. Le fichier produit se sert comme un fichier reçu (`lingot://recettes/fichiers`).

- Argument `file` : un paramètre `file` de l'action ou le `file` d'un appel précédent (E0553) ; un fichier rangé ne se relit pas.
- Résultat `file` : rangé dans une colonne `file` (`values (:f)`, `set doc = :f`), lu par `file_name`, `file_size`, `file_type`. Entrée non fiable : nom nettoyé, type lu au contenu, servi en pièce jointe, jamais en HTML.
- L'appel qui rend un `file` n'a que des arguments connus avant la transaction (paramètres, constantes, résultats d'appels) ; sinon E0553 : sers le fichier à la demande par `through`.
- `download ... through f` : `f(doc json) returns file` reçoit la réponse de la vue, `{"rows": [...]}` (toutes les pages), ou un objet pour `returns one` ; règle de la vue jugée avant l'appel ; rien n'est rangé. `null` : 404. Sans `cursor`, `limit` ni `sort` (E0605). Type servi : `through f type "text/csv"` (liste fermée de formats de données, E0605 sinon). CSV simple : `as csv` suffit (`lingot://recettes/exports`).
- Bornes, `[extensions]` : `file_bytes` (2 Mio : fichier en argument, en résultat, JSON d'un `through`), `json_bytes` (65 536 ; un `json` plus large se parcourt par `json_each`, 10 000 éléments, mais ne se range pas dans une colonne), `fuel`. Au-delà : `too_costly` ; le journal du serveur et la réponse d'un `through` nomment la borne et la clé à relever. Par défaut, un import de CSV passe à 1 000 lignes.
- `through` : la part de l'appelant et son débit sont jugés avant la lecture de la vue ; mémoire des exports en cours bornée (`503 busy`, `Retry-After`). `HEAD`, `If-None-Match` et `Range` relisent la vue et rappellent le module : une vue lourde se range plutôt par une action.
- Un fichier en cours de rangement compte dans les quotas ; requête coupée : rien ne reste.
