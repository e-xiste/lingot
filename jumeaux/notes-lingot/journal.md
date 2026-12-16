# Journal : Notes en Lingot (agent A)

Début : 2026-12-16 15:38:38 (UTC du serveur).

## Documentation lue (serveur MCP, `lingot-e460cd6 mcp`)

| Ressource | Octets |
|---|---|
| lingot://spec | 11 993 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/donnees | 2 832 |
| lingot://ref/vues | 5 663 |
| lingot://ref/expressions | 2 854 |
| lingot://ref/actions | 2 747 |
| lingot://ref/acces | 7 064 |
| lingot://ref/pages | 1 424 |
| lingot://ref/gabarits | 3 127 |
| lingot://ref/api | 1 337 |
| lingot://recettes/historique | 1 990 |
| lingot://recettes/recherche | 2 027 |
| lingot://recettes/fichiers | 1 988 |
| lingot://recettes/partage | 3 075 |
| lingot://recettes/pagination | 1 943 |
| lingot://recettes/verifications | 1 856 |
| lingot://recettes/api | 1 998 |
| lingot://recettes/api-contrat | 1 997 |
| lingot://recettes/auth | 1 973 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/exploitation | 4 035 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/agregats | 1 987 |
| lingot://recettes/collections | 1 437 |
| lingot://recettes/listes | 2 153 |
| lingot://recettes/fonctions | 1 933 |
| lingot://recettes/upsert | 2 032 |
| lingot://recettes/fil | 2 612 |
| lingot://recettes/extensions-vues | 3 531 |
| lingot://recettes/extensions | 2 867 |
| lingot://recettes/json | 1 966 |
| lingot://erreurs/E0305 | 2 220 |

(resources/list et tools/list lus aussi, ~12 Ko.)

## Fil de l'eau

- 15:38 lecture du cahier (23 494 octets).
- 15:45 lecture de la doc MCP (cœur, exemple, références, recettes ci-dessus).
- 16:05 prototype (dossier de brouillon) pour éprouver trois points à risque :
  - `expose action ... as patch` : **refusé**, E0101 « views are exposed with get, actions with post, put or delete (no patch) ». Trois routes de l'annexe B (`PATCH` carnet, membre, note) sont donc impossibles. Manque de Lingot.
  - règle `can_read(:nb) or not exists (...)` pour obtenir 404 (non-membre) et 403 (rôle) : E0305 (la branche `not exists` ne prouve rien). Décision : règles `authenticated` + `check ... else 'not_found' status 404` puis `check ... else 'forbidden' status 403` dans chaque action et vue ; `unscoped` là où le compilateur l'exige.
  - recherche `contains(lower(n.title), lower(:q)) or contains(lower(n.body), ...)` + `can_read(n.notebook_id)` + `scan (notes)` : acceptée.
  - Manque : aucune fonction pour découper un texte en mots (ni `split`, ni sous-chaîne), et `matches` (plein texte) n'admet pas la recherche hors d'un carnet (E0225) ni le milieu de mot. La recherche multi-mots exacte du cahier (3.7) n'est donc pas exprimable : je cherche le terme entier comme une sous-chaîne.
