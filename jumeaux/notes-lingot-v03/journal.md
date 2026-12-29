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
| 22 | 02:18 | ok | — (`cur_vid references versions(id) on delete set null`, pour ôter le « by value » de `lingot access`) | — |
| 23 | 02:19 | ok | — (copie d'essai sans trigrammes) | — |
| 24 | 02:21 | ok | — (liste de mots-clés non tableau refusée) | — |

## Blocages et temps perdu

- 01:40, 2 min : pas de saut de ligne ni d'échappement dans une chaîne Lingot ; je ne peux pas ramener `\n` à une espace dans le terme de recherche. Contournement : tabulation littérale admise ; `word_count` découpe déjà à tous les blancs ; reste un écart minime (un mot d'un caractère séparé par un saut de ligne n'est pas refusé).
- 01:48, 3 min : texte de 20 000 « é » refusé 413 `body_too_large` par un formulaire : le corps admis suit la colonne remplie par le paramètre, mais pas à travers un `let b = trim(:body)`. Contournement : écrire `trim(:body)` directement dans l'`insert` et l'`update`.
- 01:52, 5 min : `data_file_in_use` à l'import ; un serveur relancé trop vite (port encore pris) avait laissé l'ancien tourner, et le `ps` filtré par RTK ne le montrait pas. Ma faute ; trouvé par `rtk proxy ps`, arrêté par son PID. `run.sh import` vide désormais tout `data/`.
- 01:57–02:15, ~15 min : décision sur l'index de trigrammes. Mesuré sur le grand jeu, avec et sans (deux copies, deux imports) : sans, un terme absent coûte 0,5 à 3 s (balayage des 200 000 notes du gros carnet) ; avec, 2 ms, mais `lingot import` passe de ~80 s à ~130–190 s et les écritures de ~3 100 à ~800–2 300 req/s. Gardé : le pire cas de la recherche l'emporte. Dans ces essais, deux serveurs lancés par `(cd … && serveur &)` avaient un `$!` qui désignait le sous-shell : arrêtés ensuite par leur vrai PID (`rtk proxy ps`).
- 02:16, 5 min : Chrome headless sur la page des membres du carnet de 5 000 membres (9 Mo de HTML vu par l'owner) : la capture d'écran dépasse mon délai ; le processus Chrome laissé a été arrêté par son PID.

## Autres décisions

- Conversion de l'import en Python (bibliothèque standard), car `lingot import` attend un CSV par table avec ses colonnes ; `str.lower()` plutôt qu'une boucle par caractère (70 s → 24 s).
- Recherche : la page charge une vue sans `check` (terme refusé : liste vide) et une vue `search_meta` qui projette le drapeau `ok` pour afficher `form-error` avec un statut 200 ; l'API a sa vue avec `check q_ok(:q) else 'invalid'` (400).
- Filtre `keyword=` : la page choisit la vue par `load ... when (:keyword is not null) or ...` ; l'API par `expose view keyword_notes or notebook_notes`, la règle de la première exigeant `:keyword is not null`.
- Aucun composant `ui="..."` : une feuille de 1,8 Ko suffit à des pages légères, et les champs restent sans attributs HTML5 bloquants (`required`, `type=email`) pour que `form-error` soit joignable.

## Mesures finales (grand jeu, base fraîche)

Import 2 min 32 s (conversion 24 s, `lingot import` 128 s), base 1,85 Go ; démarrage à froid 40 ms ; mémoire 22 Mo au départ, 573 Mo après charge. À 64 connexions : carnet de 200 000 notes p99 14 ms, note p99 12,5 ms, mes carnets p99 12 ms, recherche de mots fréquents p99 61 ms, terme absent p99 14 ms, modification p50 16 ms / p99 389 ms. Détail dans `LIVRAISON.md`.

## Bilan

Fin du travail : 2026-12-29 02:25 (début 01:36), soit environ 50 minutes. Le ménage final (arrêt du serveur, effacement des fichiers d'essai, dernier commit) a été fait à 22:29 : la session est restée suspendue entre-temps, sans travail de ma part ; le serveur de mesure a tourné pendant cette pause.

Ressources MCP lues : 33 lectures, 129 454 octets (dont 19 823 pour initialize + listes) ; plus le cahier des charges (23 494 octets).

`lingot check` : 24 lancés à la main (plus 6 `explain` et 1 `access`), 9 en échec. Les corrections proposées ont compilé telles quelles sauf : saut de ligne dans une chaîne (aucune correction possible), `expose ... when` (n'existe pas), et un E0409 où ma propre tentative a échoué avant que j'applique l'option `unscoped` du `fix`.

Fichiers et lignes écrits par moi :

| Type | Fichiers | Lignes |
|---|---|---|
| `.lingot` | 5 | 659 |
| gabarits HTML | 13 | 306 |
| `lingot.toml` | 1 | 28 |
| CSS | 1 | 31 |
| SVG (icône) | 1 | 1 |
| shell (`run.sh`) | 1 | 23 |
| Python (`convert.py`) | 1 | 75 |
| JavaScript | 0 | 0 |

Hors livraison (essais, effacés à la fin) : générateur de jeux, client de charge `node`, scripts d'essais Python, pilote Chrome.

`unscoped` : 4. `invite_member`, `set_role`, `transfer_owner` (`members`) : un rôle donné par l'owner survit à un changement de propriétaire ; `patch_note` (`keywords`) : la jointure par le carnet de la note prouvée n'est pas visible de Lingot à travers `json_each`. `unguarded` : 2 (`notebook`, `search_index`).

## Tour de correction (2026-12-29, 22:37–22:45, environ 8 minutes)

Échecs annoncés : F4-02, F5-02, F6-05, S4-05 (151/155).

- Sondes par `curl`/Python sur une base vide : longueurs en points de code justes ; titre `\u00a0` refusé (le `trim()` de Lingot retire tous les blancs Unicode) → F4-02. PATCH : `["😀"]`, `null`, `{"a":1}` acceptés → F6-05. Formulaire de création avec un `notebook_id` ajouté (dernière valeur gardée par Lingot) → note créée dans un autre carnet → S4-05. Page de version : aucun écart trouvé → ajout de la route d'API d'une version (hypothèse).
- Corrections : `ws_trim` (blancs Unicode non ASCII mis à l'abri autour de `trim()`), module d'extension Rust `kw` (validation des mots-clés), champs de formulaire `nb` et `base` (action `edit_note`), vue `version_api`.
- `lingot check` : 3 lancés, 2 en échec : E0106 (expression de plus de 32 niveaux : correction proposée, fonctions nommées, appliquée) ; E0204/E0211 (mon script de modification avait coupé les actions des carnets : erreur de ma part, réparée depuis git). Le module d'extension a passé `check` du premier coup.
- Ressources MCP relues ou lues : `lingot://recettes/extensions` (3 083 o), `lingot://recettes/extensions-kit` (3 224 o), soit 6 307 octets.
- Lignes écrites en plus : Rust 99 (`app/ext-src/kw/src/lib.rs`, tests compris ; le kit est généré par `lingot ext new`) ; `.lingot` 659 → 674 ; `lingot.toml` 28 → 32. `unscoped` : toujours 4.
- Ménage : serveur d'essai arrêté par PID, `data/` et fichiers d'essai effacés.
