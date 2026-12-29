# Journal : Notes en Lingot (agent A, v0.3)

Début : 2026-12-29 01:36 (UTC du serveur).

Binaire : `essais/bin/lingot-34804e2`. Seule spécification : `docs/12-notes-cahier-des-charges.md` (23 494 o, lu en entier).

## Ressources MCP lues (octets)

| Ressource | Octets |
|---|---|
| initialize + resources/list + tools/list | 19 823 |
| lingot://spec | 12 099 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/donnees | 2 948 |
| lingot://ref/vues | 6 363 |
| lingot://ref/expressions | 3 469 |
| lingot://ref/actions | 3 354 |
| lingot://ref/acces | 7 456 |
| lingot://ref/pages | 1 957 |
| lingot://ref/gabarits | 3 143 |
| lingot://ref/api | 1 400 |
| lingot://recettes/exploitation | 4 339 |
| lingot://recettes/historique | 1 990 |
| lingot://recettes/recherche | 2 027 |
| lingot://recettes/fichiers | 1 988 |
| lingot://recettes/api | 2 091 |
| lingot://recettes/api-contrat | 2 092 |
| lingot://recettes/auth | 2 091 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/pagination | 2 514 |
| lingot://recettes/partage | 3 075 |
| lingot://recettes/agregats | 2 272 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/verifications | 1 856 |
| lingot://recettes/listes | 2 456 |
| lingot://recettes/collections | 2 043 |
| lingot://recettes/fonctions | 2 147 |
| lingot://recettes/fil | 1 938 |
| lingot://recettes/json | 1 966 |
| lingot://recettes/flux | 1 975 |
| lingot://recettes/stockage | 2 102 |
| lingot://ui | 6 100 |

## Décisions de conception (01:36–02:00)

- Profil (nom affiché) dans `profiles`, créé par une action `register` qui appelle `auth_signup`.
- Versions dans une table `versions` (et non `with history`) : l'import doit écrire la version 1 avec l'auteur de la note et l'instant `updated_at`, et les numéros de version sont du métier.
- Le texte courant n'est rangé que dans `versions` ; `notes` porte le titre, la version courante, `cur_vid` (id de la ligne de version courante) et `haystack` = minuscules(titre) + ' ' + minuscules(texte), colonne nue pour que `contains_all` profite de l'index de trigrammes (la recherche exige chaque mot dans le titre OU le texte).
- Mots-clés : `keywords` (un par carnet et mot) et `note_keywords` dénormalisée (`pinned`, `updated_at` recopiés) pour paginer le filtre `keyword=` sans parcourir les 200 000 notes du gros carnet ; compteur par mot par sous-requête `count(*)` (index compté).
- `run.sh import` convertit les CSV de l'annexe C en CSV par table (Python 3), puis `lingot import`.

## Vérifications (`lingot check`)

