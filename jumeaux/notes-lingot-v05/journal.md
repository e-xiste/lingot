# Journal : Notes en Lingot (v05, agent A)

Début : 2026-12-31 03:23:54 (heure du serveur).

## Ressources MCP lues (octets)

| Ressource | Octets |
|---|---|
| resources/list + tools/list (initialize) | 20 212 |
| lingot://spec | 12 170 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/donnees | 2 968 |
| lingot://ref/vues | 6 363 |
| lingot://ref/expressions | 3 469 |
| lingot://ref/actions | 3 354 |
| lingot://ref/acces | 7 456 |
| lingot://ref/pages | 1 957 |
| lingot://ref/gabarits | 3 143 |
| lingot://ref/api | 1 400 |
| lingot://recettes/historique | 1 990 |
| lingot://recettes/recherche | 2 027 |
| lingot://recettes/fichiers | 1 988 |
| lingot://recettes/partage | 3 075 |
| lingot://recettes/exploitation | 4 428 |
| lingot://recettes/listes | 2 456 |
| lingot://recettes/fil | 1 938 |
| lingot://recettes/pagination | 2 514 |
| lingot://recettes/fonctions | 2 338 |
| lingot://recettes/auth | 2 091 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/api | 2 594 |
| lingot://recettes/api-contrat | 2 092 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/verifications | 1 856 |
| lingot://recettes/json | 1 966 |
| lingot://recettes/flux | 1 975 |
| lingot://recettes/stockage | 2 102 |
| lingot://recettes/site | 2 008 |

## lingot check

1. 03:29 — échec, 11 erreurs / 6 causes : E0130 (bornes de `login_attempts_per_minute`, `signups_per_minute` : fix appliqué tel quel), E0204 (fonction inconnue : conséquence d'une chaîne non fermée), E0305 (rôle `owner` donné sans lien au donneur : j'ai pris la 2ᵉ voie du fix, `unscoped (members)`, la propriété transférée doit survivre), E0216 (colonne oubliée), E0404 (`(select count(*))` dans un `check` : fix `let n = select count(*)` appliqué tel quel), E0210 (colonne à qualifier : fix tel quel), E0223 (json testé dans un `where` : `json_get(:k, '') is not null`), E0105 (chaîne sur plusieurs lignes : pas d'échappement `\n` dans les chaînes Lingot).
2. 03:30 — échec : E0205 ×3 (valeur peut-être nulle : `coalesce` du fix, tel quel), E0101 (`references auth_user(id)` sans `on delete`), E0402 (`limit 10000` : fix `max_view_rows` tel quel), E0501 (`{{#if}}` autour de `class` : remplacé par un sélecteur CSS sur `data-overdue`).
3. 03:30 — échec : E0204 (parenthèse mal placée dans ma fonction), E0305 ×2 (même cause, `change_role` puis `invite_member` : `unscoped (members)`), E0205 ×6 (coalesce), E0403 (tri d'une vue paginée sans colonne unique : fix tel quel), E0303 (règle pour une action supprimée).
4. 03:31 — échec : E0305 (invite_member), E0303.
5. 03:31 — réussi.
6. 03:33 — prototype de l'index de trigrammes : E0306 (`[operator]` manquant : fix tel quel), E0406 (`scan` inutile sous `operator` : fix tel quel) ; puis réussi.
7. 03:40 — réussi (colonnes `max_bytes`).

## Blocages et contournements

- Chaînes Lingot sans échappement ni saut de ligne : impossible d'écrire `'\n'`, `'\r'`, `'\t'` pour normaliser les fins de ligne et découper le terme de recherche. Contournement : `json_text('["\n","\r","\t","\r\n"]', '/0')` (un littéral JSON lu comme texte). ~5 min.
- Limite de 64 Kio par requête : un texte de 20 000 « é » encodé dans un formulaire fait 120 Kio → 413. Correction : `max_bytes 262144` sur `notes.body`, `notes.ft`, `versions.body`. ~3 min.

## Décisions de conception

- `members` porte tous les accès (owner compris), comme la recette `partage`. Règles `is_member(...) else not_found and <rôle>` : 404 au non-membre, 403 au membre sans le rôle.
- Versions : table `versions` explicite (pas `with history`, qui noterait aussi l'épingle et le rappel) ; la version courante est recopiée dans `notes` (titre, texte, numéro). Concurrence : `check` sur le numéro avant toute écriture, dans la transaction de l'action (exactement une réussite sur N).
- Compteurs exacts tenus à l'écriture : `notebooks.note_count`, `keywords.note_count` (un carnet de 200 000 notes ne se recompte pas à chaque page).
- Recherche : colonne `notes.ft` = minuscules(titre + ' ' + texte), `contains_all` dessus ; index de trigrammes déclaré par une vue `operator` (`ft_index`), lu par la page fusionnée membres → notes (`Preselect` dans `lingot explain`). Validité du terme calculée une fois (`Filter (once)`).
- Terme refusé dans la page : la vue `search_term` projette un drapeau `ok` (un `check` de vue rendrait une page d'erreur sans `form-error`).
- Rappels : `n.remind_on >= '0001-01-01'` plutôt que `is not null`, pour borner l'index (notebook_id, remind_on).
- Import : `import.py` convertit l'annexe C en un CSV par table (auth_user, profiles, members avec id, notes + ft, versions, keywords avec compteurs, note_keywords), puis `lingot import`. Hachage réduit (`import_password_cost = "reduced"`).
