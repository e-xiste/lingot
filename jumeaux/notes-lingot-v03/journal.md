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

## Décisions de conception (01:36–01:38)

- Profil (nom affiché) dans `profiles`, créé par une action `register` qui appelle `auth_signup`.
- Versions dans une table `versions` (et non `with history`) : l'import doit écrire la version 1 avec l'auteur de la note et l'instant `updated_at`, et les numéros de version sont du métier.
- Le texte courant n'est rangé que dans `versions` ; `notes` porte le titre, la version courante, `cur_vid` (id de la ligne de version courante) et `haystack` = minuscules(titre) + ' ' + minuscules(texte), colonne nue pour que `contains_all` profite de l'index de trigrammes (la recherche exige chaque mot dans le titre OU le texte).
- Mots-clés : `keywords` (un par carnet et mot) et `note_keywords` dénormalisée (`pinned`, `updated_at` recopiés) pour paginer le filtre `keyword=` sans parcourir les 200 000 notes du gros carnet ; compteur par mot par sous-requête `count(*)` (index compté).
- `run.sh import` convertit les CSV de l'annexe C en CSV par table (Python 3), puis `lingot import`.

## Vérifications (`lingot check`)

| # | Heure | Résultat | Codes | La correction proposée a-t-elle compilé telle quelle ? |
|---|---|---|---|---|
| 1 | 01:39 | échec | E0130 ×2 (`signups_per_minute`, `login_attempts_per_minute` > 1000), E0101 (`references` sans `on delete`) | oui (valeur 1000 ; `on delete restrict`) |
| 2 | 01:39 | ok | — | — |
| 3 | 01:40 | échec | E0105 : saut de ligne dans une chaîne (je voulais remplacer `\n` dans le terme de recherche) | sans objet : aucune façon d'écrire un saut de ligne ; contourné (voir blocages) |
| 4 | 01:40 | ok | — | — |
| 5 | 01:41 | échec | E0207 : alias `x`, `k` repris dans un `columns` | oui (alias renommés) |
| 6 | 01:41 | échec | E0403 : tri paginé de `keyword_notes` sans colonne unique finale | oui (`, x.id desc`) |
| 7 | 01:41 | ok + 2 notes | notes « reads notes without is_member » | une oui (`n.notebook_id = :notebook_id`), l'autre non : sous-requête de total, j'ai pris `unguarded (notes)` |
| 8–10 | 01:41–01:42 | ok | — (explain des vues) | — |
| 11 | 01:43 | échec | E0305 (rôle donné par un membre), E0205 ×4 (valeur peut-être nulle), E0216 (`let` sur un `insert ... select`) | oui pour les trois (`unscoped (members)` ×3 ; `coalesce` ; `let n = insert` sans `returning` puis `let vid = select`) |
| 12 | 01:43 | échec | E0110 (sous-requête scalaire dans `coalesce`), E0409 (jointure `keywords` dans `json_each`) | E0110 : oui (deux `let`) ; E0409 : la première suggestion (`can_edit(k.notebook_id)`, de moi) ne suffit pas |
| 13 | 01:44 | échec | E0409 | oui (`unscoped (keywords)`, option du `fix`) |
| 14 | 01:44 | ok | — | — |
| 15 | 01:45 | échec | E0506 (gabarit vide), E0212 (`limit` littéral dans un `load`), E0101 (`expose view ... when`) | E0506, E0212 : oui ; `when` n'existe pas sur `expose` : remplacé par `expose view a or b` avec `:keyword is not null` dans la règle de `a` |
| 16 | 01:45 | échec | E0607 (paramètres différents entre les deux vues d'une route) | oui |
| 17 | 01:46 | ok (gabarits écrits d'un coup, passés du premier coup) | — | — |
| 18–20 | 01:48–01:50 | ok | — (texte via `trim(:body)` direct) | — |
| 21 | 02:00 | ok | — (vue `search_index`, index de trigrammes) | — |

## Blocages et temps perdu

- 01:40, 2 min : pas de saut de ligne ni d'échappement dans une chaîne Lingot ; je ne peux pas ramener `\n` à une espace dans le terme de recherche. Contournement : tabulation littérale admise ; `word_count` découpe déjà à tous les blancs ; reste un écart minime (un mot d'un caractère séparé par un saut de ligne n'est pas refusé).
- 01:48, 3 min : texte de 20 000 « é » refusé 413 `body_too_large` par un formulaire : le corps admis suit la colonne remplie par le paramètre, mais pas à travers un `let b = trim(:body)`. Contournement : écrire `trim(:body)` directement dans l'`insert` et l'`update`.
- 01:52, 5 min : `data_file_in_use` à l'import ; un serveur relancé trop vite (port encore pris) avait laissé l'ancien tourner, et le `ps` filtré par RTK ne le montrait pas. Ma faute ; trouvé par `rtk proxy ps`, arrêté par son PID. `run.sh import` vide désormais tout `data/`.
