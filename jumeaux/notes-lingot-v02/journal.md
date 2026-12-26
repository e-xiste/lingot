# Journal : Notes en Lingot (agent A, v02)

Début : 2026-12-26 20:34:52 (UTC du serveur).

## Lecture

- `docs/12-notes-cahier-des-charges.md` : 23 494 octets, lu en entier.

Ressources MCP lues (taille en octets du texte rendu) :

| Ressource | Octets |
|---|---|
| lingot://spec | 12 060 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/donnees | 2 948 |
| lingot://ref/vues | 5 826 |
| lingot://ref/expressions | 3 426 |
| lingot://ref/actions | 3 354 |
| lingot://ref/acces | 7 266 |
| lingot://ref/pages | 1 727 |
| lingot://ref/gabarits | 3 143 |
| lingot://ref/api | 1 400 |
| lingot://recettes/api | 2 091 |
| lingot://recettes/api-contrat | 2 092 |
| lingot://recettes/historique | 1 990 |
| lingot://recettes/recherche | 2 027 |
| lingot://recettes/fichiers | 1 988 |
| lingot://recettes/listes | 2 456 |
| lingot://recettes/partage | 3 075 |
| lingot://recettes/pagination | 2 514 |
| lingot://recettes/exploitation | 4 108 |
| lingot://recettes/auth | 2 091 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/verifications | 1 856 |
| lingot://recettes/fonctions | 1 974 |
| lingot://ui | 6 100 |
| lingot://recettes/interface | 2 290 |
| lingot://recettes/fil | 1 938 |
| lingot://recettes/flux | 1 938 |
| lingot://recettes/collections | 1 876 |
| lingot://recettes/extensions | 3 083 |
| lingot://recettes/extensions-kit | 3 224 |
| lingot://recettes/extensions-vues | 3 531 |
| lingot://recettes/upsert | 2 032 |
| lingot://recettes/production | 1 899 |
| lingot://recettes/migrations | 1 938 |
| **Total** | **119 641** |

(Tailles mesurées après coup par `resources/read` ; lecture une fois chacune.)

Outils MCP employés : aucun en dehors de `resources/read` (le binaire en ligne de commande a servi pour `check`, `explain`, `access`, `ext new`, `ext build`, `import`, `serve`).

## Fil des travaux (heures du serveur)

- 20:35 – 20:38 : lecture du cahier, du cœur, de l'exemple (une application « carnets partagés » très proche du cahier), des références et recettes utiles.
- 20:38 – 20:42 : conception, module d'extension `textes` (Rust → wasm, `lingot ext new/build`, tests `cargo test`), schéma, prédicats, vues ; `lingot explain` sur chaque liste.
- 20:42 – 20:46 : actions, pages, API, gabarits ; `lingot check` vert.
- 20:46 – 20:51 : `run.sh`, `outils/convertir.py`, `outils/generer.py`, `outils/client.py`, `outils/verifier.py` (174 contrôles HTTP).
- 20:51 : premier passage de la vérification : un défaut réel (texte de 20 000 « é » refusé en 413), corrigé ; 174/174.
- 20:52 – 20:56 : grand jeu généré (1 min 49 s) et importé (3 min 18 s).
- 20:57 – 21:02 : mesures sous charge ; recherche lente (360 ms) pour un membre du gros carnet → vue `search_dense` (1 à 2 ms) ; écritures : arrêts périodiques, expérience sans index de trigrammes sur une copie de la base (pas mieux : manque de Lingot).
- 21:02 – 21:04 : Chrome headless avec et sans JavaScript (`outils/navigateur.py`), captures relues ; contrôles de bords (adresses, longueurs en caractères accentués, API).
- 21:04 – 21:06 : copie propre du dépôt, `run.sh import` + `run.sh start`, 174/174 ; `LIVRAISON.md`.

## Blocages et contournements

- 413 `body_too_large` pour un texte de 20 000 « é » (6 octets par caractère en formulaire encodé) : `max_bytes 131072` sur les colonnes de texte, puis passer `trim(:body)` directement dans l'écriture (un `let` garde la borne de 64 Kio). 3 minutes.
- E0409 (`json_each` joint `notes`) et E0305 (valeur de `notebook_id` recopiée) : relecture par `let`, `notebook_id` sans `references` dans `note_keywords`, `notebook_id` relu de `notes` jointe pour les compteurs. Les corrections proposées (colonne de compte, `unscoped (notebooks)`) ne convenaient pas. 4 minutes.
- Recherche dans le gros carnet : la présélection par trigrammes de la jointure fusionnée ne sert pas (360 ms quel que soit le mot) ; elle sert dans une vue `scan`. Deux vues choisies par la règle (`load a or b`). 5 minutes.
- p99 des écritures à 1,2 s sous 64 connexions : arrêts périodiques du stockage, même sans index de trigrammes. Non contourné. 4 minutes.
- Pas de bibliothèque de navigateur (ni Playwright ni Selenium) : petit client du protocole DevTools en bibliothèque standard. 3 minutes.

## Décisions de conception

- Accès : une table `members` (owner compris), prédicats `is_member`, `can_edit`, `owns`, `can_read_note`, `can_edit_note`. Règles `is_member(...) else not_found and can_edit(...)` : 404 au non-membre, 403 au membre sans le rôle (annexe B).
- Codes d'erreur : chaque `check` rend directement le code de l'annexe B (`invalid`, `not_found` 404, `conflict` 409) ; les codes du serveur sont renommés par `[api.errors]` (`invalid_param`→`invalid`, `unauthenticated`→`unauthorized`...). Les formulaires affichent un message selon le code (`form-error` dans le gabarit commun).
- Compteurs exacts sans balayage : `notebooks.note_count` tenu par création/suppression de note ; `notebook_keywords(notebook_id, word, note_count)` tenu par chaque action qui touche les mots-clés (upsert `on conflict do update set note_count = note_count ± 1`, en `insert ... select` pour plusieurs mots d'un coup). Le carnet de 200 000 notes ne se recompte jamais.
- Filtre par mot-clé : `note_keywords` porte une copie de `notebook_id`, `pinned` et `updated_at` de sa note, d'où l'index (carnet, mot, épingle, date, note) ; la page charge `keyword_notes or notebook_notes`, la première vue n'admettant l'appelant que si `:keyword is not null`. Un mot-clé rare ou inconnu ne lit que ses lignes.
- Ordre des membres « owner d'abord puis adresse » : colonne `rank` (0/1) et copie de l'adresse dans `members`, d'où un index.
- Versions : table `note_versions` explicite (l'import doit y écrire la version 1 ; `with history` ne s'importe pas). Après l'`update` conditionnel (`title <> ... or body <> ...`), un `insert ... select ... where not exists (version courante)` écrit la version : rien si rien n'a changé. Contrôle de concurrence : `check exists (... n.version = :version) else 'conflict' status 409` en tête d'action, dans la transaction (écritures sérialisées).
- Recherche : colonne `search = lower(title || ' ' || body)` et `contains_all(n.search, lower(trim(:q)))` ; jointure fusionnée membres → notes (recette `fil`), triée par date. Une vue sans route `search_index` (`scan`) fait exister l'index de trigrammes, que la recherche par carnet emploie ensuite pour un mot rare (« Preselect by trigrams » dans `lingot explain`).
- Rappels : même jointure fusionnée, bornée par `remind_on >= '0001-01-01'` pour que l'index saute les notes sans rappel.
- Module d'extension `textes` (Rust, 4 fonctions) pour ce que les expressions de Lingot n'écrivent pas : lettre Unicode d'un mot-clé, liste JSON de mots-clés (minuscules, doublons fusionnés, 10 au plus), nom de fichier sans chemin, mots de 2 caractères au moins d'un terme de recherche (page `/search`).
- Champs de formulaire sans `type="email"`, `type="date"`, `maxlength` ni `required` : la validation du navigateur empêcherait la requête et donc l'affichage de `form-error`.
- Mots de passe importés : `[auth] import_password_cost = "reduced"` (40 fois plus rapide ; refait au coût entier à la première connexion).

## `lingot check`

25 passages, 13 en échec (détail ci-dessous), le dernier vert.

| N° | Résultat | Codes | La correction proposée a-t-elle compilé telle quelle ? |
|---|---|---|---|
| 1 | échec | E0130 ×2, E0101 | oui (E0101 : `on delete restrict`) ; E0130 : valeur prise au plafond (1 000) plutôt que la proposée |
| 2 | échec | E0207, E0403 | oui |
| 3 | échec | E0403 | oui (`k.id` en fin de tri) |
| 4 | vert | | |
| 5 | échec | E0130 ×2 (`[extensions]`) | valeur prise au plafond (100 000) |
| 6 | échec | E0205 ×7, E0305 ×4, E0223 ×3 | oui : `coalesce`, `unscoped (members)` (le rôle survit à son donneur, voulu), `unscoped (notebook_keywords)` (compteur), `json_get` |
| 7 | échec | E0409 | non : contourné par `let ... = select` |
| 8 | échec | E0305 | non : contourné (copie de `notebook_id` sans `references`) |
| 9 | échec | E0305 ×4 | non : contourné (`notebook_id` relu de `notes` jointe) |
| 10 | échec | E0305 (`unscoped` inutile) | oui |
| 11 | échec | E0305 ×4 | essai volontaire de retirer `unscoped (notebook_keywords)` : bien nécessaire, remis |
| 12 | vert | | |
| 13 | échec | E0506 ×13 | oui (gabarits pas encore écrits) |
| 14 | échec | E0517 ×5 | oui |
| 15 | échec | E0517 | non : `ui="form"` proposé, remplacé par des classes |
| 16 – 25 | verts | | (dont 7 notes « reads `notes` without `is_member` », faux positifs) |

## Bilan

Fin : 2026-12-26 21:06 (durée : 31 minutes d'horloge du serveur).

Écrit par moi :

| Sorte | Fichiers | Lignes |
|---|---|---|
| `.lingot` | 5 | 684 |
| Gabarits HTML | 12 | 376 |
| Configuration (`lingot.toml`, `.gitignore`) | 2 | 40 |
| SVG (icône) | 1 | 1 |
| Rust (module d'extension) | 1 | 121 |
| Shell (`run.sh`) | 1 | 24 |
| Python (conversion, jeu d'essai, client, vérification, charge, navigateur) | 7 | 1 008 |
| CSS, JavaScript | 0 | 0 |

Le reste de `app/ext-src/textes/` (kit, `Cargo.toml`) est écrit par `lingot ext new`.

`unscoped` : 7.
- `unscoped (members)` ×3 (`invite_member`, `change_role`, `transfer_owner`) : Lingot veut lier le rôle donné à la ligne de celui qui le donne (suppression en cascade) ; or un membre invité doit rester quand l'owner qui l'a invité cède la propriété puis quitte le carnet.
- `unscoped (notebook_keywords)` ×4 (`patch_note`, `add_keyword`, `remove_keyword`, `delete_note`) : compteur de notes par mot-clé, partagé par le carnet ; la clé `(notebook_id, word)` est relue de la note que la règle contrôle.

## Tour de correction

Début 21:12, fin 21:17 (5 minutes d'horloge du serveur). Suite cachée : 150/155, lent 3/3. Essais en échec et suite donnée :

- **F8-04** (mot d'un caractère) : l'API ne refusait pas « ab c ». Cause : une vue ne découpe pas un texte, et `lpad` ne tronque pas (essayé : pas d'extraction de préfixe possible). Correction : une `function short_word(q)` qui cherche `' x '` dans `' ' || unaccent(trim(q)) || ' '` pour chaque caractère imprimable ASCII (lettres accentuées pliées par `unaccent`), ajoutée au `check` des deux vues d'API. Reste : un mot d'un caractère hors ASCII (non latin), ou séparé par une tabulation ou un saut de ligne, passe encore par l'API (la page, elle, le refuse par l'extension).
- **F6-05** (PATCH des mots-clés) : la liste de l'API retirait les blancs de début et de fin, donc acceptait `" a"`. Le blanc est maintenant refusé dans l'API (le champ du formulaire retire toujours les blancs). Doublons fusionnés, plus de 10, non-texte, `null` : 400, rien de changé (vérifié).
- **S4-05** (champs ajoutés au formulaire) : Lingot garde la dernière valeur d'un champ répété ; un `notebook_id` ajouté au formulaire de création changeait le carnet, un `version` ajouté à celui de modification forçait un conflit. Correction : le paramètre du carnet de `create_note` s'appelle `nb` (route d'API `/api/notebooks/{nb}/notes`, même URL), et le formulaire de modification passe par une action `edit_note` dont la version portée s'appelle `base_version` ; `update_note` reste celle de l'API (`version`). Vérifié : `notebook_id`, `author_id`, `version` ajoutés sont ignorés.
- **F5-02** (ancienne version, 404) : page et 404 déjà justes à l'essai ; cause supposée : lecture par `GET /api/notes/{id}/versions/{version}`, route absente. Ajoutée (vue `api_version`, forme d'une version de l'annexe B, 404 si inexistante). Non certain.
- **F4-02** (longueurs en points de code) : cause non trouvée. Essayé sans défaut : 120 et 20 000 caractères d'émoji ou de « é » (API, formulaire, création, modification), formes décomposées, `\r`, texte vide, refus sans création. Seul écart connu : `trim` de Lingot retire aussi les blancs Unicode (espace insécable, espace cadratin), que le cahier ne retire pas ; non corrigé (un `let` d'extension serait borné à 64 Kio).

`lingot check` : 3 passages, tous verts (le premier avec une vue d'essai `lp_test`, retirée). Vérification : 174/174 après correction, navigateur sans JavaScript 8/8, essais ciblés de chaque correction.
