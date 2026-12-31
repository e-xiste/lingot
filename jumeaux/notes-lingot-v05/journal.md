# Journal : Notes en Lingot (v05, agent A)

Début : 2026-12-31 03:23:54 (heure du serveur). Dernière commande horodatée du travail : 03:50:17 ; l'horloge marquait 11:04:36 au commit final (écart inexpliqué entre 03:51 et 11:04, sans travail de ma part : sans doute une mise en veille). Durée de travail mesurée : ~28 min de 03:23 à 03:51, plus ~2 min de clôture.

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
8. 03:41 — réussi (vue `me` pour `/api/me` : la vue `who` du gabarit est `public`, elle répondait 404 sans jeton au lieu de 401).
9. 03:43 — réussi (mots-clés de la note dans un `<div>` : un `<form>` dans un `<p>` fermait le `<p>` et sortait `keyword-remove` de l'élément `keyword`, vu dans Chrome).
10. 03:45 — échec : E0409 (`json_each` joint à `notes` non rattachée au compte : `where can_edit(n.notebook_id)`, ou valeurs reprises des paramètres dans `create_note`), E0207 (alias `k` déjà pris dans `columns`).
11. 03:45 — échec : E0607 (deux vues sur une route sans les mêmes paramètres : fix tel quel).
12. 03:46 — réussi, avec une note (vue `notebook_notes_kw` qui lit `notes` sans la borne du carnet : `n.notebook_id = :notebook_id` ajouté).
13. 03:46 — réussi.

Bilan : 15 `lingot check` (prototype compris), 7 en échec. Les corrections proposées ont compilé telles quelles sauf pour E0305 (j'ai choisi la seconde voie proposée, `unscoped (members)`) et E0223/E0409 (forme adaptée).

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
- Filtre `?keyword=` sur le carnet de 200 000 notes : 780 ms à froid (parcours du carnet avec un `exists` par note). Corrigé par une seconde vue lue depuis l'index des liens (`note_keywords` avec carnet, épingle et date recopiés), choisie par `load ... when (:keyword is not null) or ...` : 0,5 ms. ~10 min.
- `curl` réécrit par RTK (sortie tronquée) : `rtk proxy curl`. Pas de générateur de charge installé : petit client Node (keep-alive, 64 connexions).

## Vérifications faites

- Suites maison (Python, HTTP brut = navigateur sans JavaScript ; jetons CSRF lus dans les formulaires) : pages et testids, toutes les règles de validation (entrées invalides comprises), droits owner/editor/reader/étranger (boutons absents, requêtes forgées refusées, 404 au non-membre), versions, conflit (formulaire et 409), restauration, épingles, mots-clés et compteurs, rappels et retard, recherche (milieu de mot, termes refusés, cloisonnement), pièces jointes (octets exacts, en-têtes, 2 Mio pile admis, 2 Mio + 1 refusé, vide refusé, 10 au plus), pagination (chaque ligne une fois avec insertion entre deux pages : carnet, filtre mot-clé, recherche, rappels, historique), API complète (formes exactes, codes et statuts, curseur forgé, `limit` vide ou hors bornes), CSRF (sans jeton : 403, origine étrangère : 403), cookies `HttpOnly`, CSP.
- Concurrence : 10 PUT simultanés sur la même version → 1 × 200 + 9 × 409 ; restaurations simultanées → numéros distincts ; 40 créations simultanées → compteur +40 exact, compteurs de mots-clés exacts après 15 suppressions simultanées.
- Chrome headless, JavaScript désactivé (CDP) : inscription, carnet, note, mot-clé, épingle, modification, recherche refusée puis trouvée, déconnexion ; capture d'écran relue.
- `run.sh import` puis `run.sh start` depuis un clone propre (petit jeu), connexion d'un compte importé, noms accentués, virgules, guillemets et balisage rendus échappés ; données importées comparées à l'octet au CSV par l'API.
- Grand jeu généré (1 000 000 de notes, 200 000 dans un carnet à 5 000 membres) : import 2 min 22 s, mesures dans `LIVRAISON.md`.

## Non vérifié

- La suite cachée elle-même ; le comportement au-delà de 1 000 inscriptions ou échecs de connexion par minute depuis une adresse (limite de Lingot).
- Les mesures sur la machine du banc (les miennes partagent 4 cœurs avec le générateur de charge).

## Bilan

- Fichiers écrits : 6 `.lingot` (717 lignes), 12 gabarits HTML (312), 1 `lingot.toml` (33), 1 CSS (24), 1 shell `run.sh` (25), 1 Python `import.py` (78), plus `LIVRAISON.md` et ce journal. 0 JavaScript.
- `unscoped` : 3, tous `unscoped (members)` sur `invite_member`, `change_role`, `transfer_owner` : le rôle donné par l'`owner` doit survivre à son changement de rôle (le transfert de propriété fait de l'ancien `owner` un `editor`) ; c'est la seconde voie que propose E0305.
- Documentation lue : 122 310 octets (30 ressources + la liste initiale).

## Tour de correction (suite cachée : 152/155, essais lents 3/3)

Début 11:12, fin 11:15 (2026-12-31), ~15 min. 3 `lingot check` de plus, tous réussis.

- **F4-02** (longueurs, un refus ne crée rien). Reproduit côté serveur : toutes les bornes justes (API et formulaire, émojis, lettres combinantes, `\r\n`). Cause : les gabarits portaient `maxlength` et `required`. Un navigateur tronque le titre de 121 caractères à 120 (et compte en UTF-16), puis crée la note ; `required` bloque l'envoi d'un titre vide, donc pas de `form-error`. Correction : plus de `maxlength` ni de `required` ; c'est le serveur qui juge. Vérifié dans Chrome (JavaScript coupé) : 121 caractères et titre vide → `form-error`, rien de créé ; 120 émojis acceptés.
- **S4-05** (champs ajoutés). Reproduit : dans un formulaire, Lingot garde la dernière valeur d'un champ répété. Un `notebook_id` ajouté au formulaire de création déplaçait la note dans un autre carnet où le compte est éditeur ; un `version` ajouté au formulaire de modification la faisait échouer. Correction : actions propres aux formulaires, `add_note(in_notebook, ...)` et `edit_note(note_ref, base_version, ...)`. Les champs ajoutés (`notebook_id`, `author_id`, `version`, `created_at`...) ne sont alors le paramètre de rien et restent sans effet ; l'API refuse déjà un champ non déclaré (400).
- **F5-02** (ancienne version, 404). Je n'ai pas reproduit de défaut dans les pages : `/notes/{id}/versions/{v}` rend 200 avec titre et texte, 404 pour 0, -1, 999, `abc`. Cause supposée : la lecture d'une version par l'API, `GET /api/notes/{id}/versions/{v}`, que je n'avais pas exposée (404 pour toute version). Correction : route exposée (vue `note_version`, 200 ou 404 `not_found`). Peut-être aussi `required` et `maxlength` dans le parcours par le navigateur.
- Manque de documentation : rien dans `ref/gabarits` ni dans `recettes/formulaires` ne dit qu'un champ répété garde sa dernière valeur, ni qu'un champ non déclaré est ignoré par un formulaire mais refusé par l'API.
