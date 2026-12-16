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
- 15:42 vues écrites (17) : `lingot check` réussi du premier coup, 3 notes (vues sans `can_read`, gardées par `check` : déclarées `unguarded` ensuite). `lingot explain` : index déduits corrects, recherche avec présélection par trigrammes.
- 15:44 actions de carnet. `check` en échec (7 erreurs) :
  - E0217 (`auth_signup` exige `:email` tel quel) : correction proposée appliquée telle quelle, compile.
  - E0305 ×5 : la confiance dans `members` tombe parce que `invite_member` (règle `authenticated`) y écrit un carnet non contrôlé. Correction : `invite_member` sous `owns(:notebook_id)` (non-membre : 403 au lieu de 404, écart accepté). Les autres actions passent alors avec `owns(id)` dans le `where`.
  - E0205 (valeur peut-être nulle) : `coalesce` proposé, compile tel quel.
- 15:45 E0305 (transfer_owner : le rôle donné doit être lié au donneur, ou `unscoped (members)`). La propriété transférée doit survivre à l'ancien propriétaire : `unscoped (members)`, accepté tel quel. E0305 sur `create_note` (insert dans un carnet non prouvé) : `unscoped (notebooks)` choisi pour garder 404/403.
- 15:46 actions de note. Échecs : E0205 ×4 (`let` nullables : `check :x is not null` ajouté), E0305 « unscoped inutile » (retiré, comme proposé), E0210 (colonne à qualifier, proposé tel quel, compile), puis E0305 ×3 (insert dans `note_versions`/`note_keywords` d'une note non prouvée par la règle) : `unscoped (notes)` proposé, appliqué.
- 15:47 pages et gabarits : E0506 ×12 (gabarits absents, attendu), E0212 (`limit` d'un `load` doit être un paramètre de page ; contourné par une vue `page 50`), E0501 (bloc dans un attribut ; correction appliquée), puis réussite.
- 15:49 import du petit jeu (0,1 s), serveur sur 8100, essais par un client Python (cookies, CSRF, champs cachés) et l'API. 66 vérifications : tout passe sauf `limit=` vide (Lingot le lit comme absent) et la recherche à plusieurs mots non adjacents (manque connu).
- 15:51 pages : un seul défaut, `/search?q=x` répondait 400 (check de vue) au lieu de `form-error` : vue de page sans `check` et drapeau `search_term.ok`.
- 15:52 **blocage** : créations simultanées d'un même compte, 503 `busy` (`Retry-After: 5`), rien dans la doc. Cherché par grep dans les 197 Ko de ressources MCP (le mot n'y apparaît que pour les fichiers et exports), essayé les clés `[extensions] caller_waiting` / `caller_share_percent` (sans effet, retirées), listé les clés admises via une erreur E0130 volontaire. 15 min perdues. Pas de contournement côté application ; consigné comme manque. Avec 30 comptes différents : 30 succès, compteur exact.
- 15:55 grand jeu généré (29 s), importé : 117 s, 2,2 Go au plus. Mesures à l'unité : pages sous 2 ms, mais pour un compte hors du grand carnet, recherche d'un mot courant et rappels : 400 `too_costly` (balayage de toute la table). Le filtre `?keyword=` rare sur le carnet de 200 000 notes : 400 `too_costly`.
- 15:57 **E0607** : `expose view a or b` exige la même forme (`page`/`limit`), donc pas de plan hybride sur une route. Décision : pages à deux `load` dont un seul s'exécute (filtre « once » sur `scan_is_cheap()`), API paginée et juste (`max_rows_read` 2 000 000), filtre par mot-clé dénormalisé (`note_keywords.pinned/updated_at`) choisi par `or` sur la présence de `keyword`. E0207 (alias `k` déjà pris par `columns`) : renommé, compile.
- 16:00 réimport du grand jeu (118 s). Mesures à 64 connexions : toutes les pages mesurées sous 20 ms au p99 ; PUT ~800/s, p99 250 ms à 64 écritures simultanées (écritures sérialisées).
- 16:05 `keywords` non-liste acceptée : `check` de type ajouté. `run.sh import` puis `start` depuis un clone propre : import, connexion d'un compte importé, redémarrage (données gardées), réimport (données vidées).

## Vérifié en vrai (curl et client Python, 4 comptes, 3 rôles et un non-membre)

F1 (inscription, doublon sans casse, mot de passe court, adresse invalide, nom vide ou trop long, connexion sans casse, déconnexion, anonyme renvoyé à /login), F2 (créer, renommer, supprimer, ordre alphabétique, rôle et compteur), F3 (inviter editor/reader, doublon, inconnu, rôle owner refusé, changer le rôle, retirer, quitter, transférer, owner qui quitte : 400), F4 (créer, lire, modifier, supprimer, titres et textes trop longs, 20 000 « é », trim), F5 (versions, lecture d'une ancienne version, restauration, restauration sans effet, conflit 409 dépassé et futur, 20 modifications simultanées : 1 succès et 19 × 409, deux formulaires sur la même version : form-error, restaurations simultanées aux numéros distincts), F6 (épingle, mots-clés en minuscules, doublons, 11 mots refusés, filtres combinés, compteurs par mot), F7 (rappel, retrait, en retard), F8 (sous-chaîne au milieu d'un mot, non-membre exclu, terme trop court), F9 (pièce jointe téléchargée à l'octet près, nom sans chemin, 2 Mio pile accepté, 2 Mio + 1 refusé `file_too_large`, fichier vide refusé, retrait, non-membre 403), F10 (jeton, deux jetons valides, pagination, curseur forgé 400, limit 0/101 400, curseur repris sans le filtre 400, pagination stable pendant des créations), F11 (non-membre 404 partout sauf l'invitation, lecteur 403, CSRF sans jeton 403, écriture forgée d'un lecteur refusée, balisage échappé, cookie de session HttpOnly).

Non vérifié : PATCH (impossible), recherche multi-mots exacte (impossible), comportement d'un navigateur réel (seulement HTTP), charge mêlant lectures et écritures de nombreux comptes, jeu de données réel de la suite (le mien est synthétique : 20 mots de vocabulaire, ce qui force le pire cas de la présélection par trigrammes).

## Bilan

Fin : 16:08 (environ 2 h 30 depuis 15:38).

- `lingot check` : 22 exécutions, 10 en échec (dont 3 essais volontaires : prototype `patch`, clés de `lingot.toml`, `or` de formes différentes). Codes : E0101, E0305 (×4 passages), E0217, E0205 (×2), E0210, E0506, E0212, E0501, E0130, E0607, E0207. Les corrections proposées ont compilé telles quelles pour E0217, E0205, E0210, E0501, E0207 et les `unscoped` proposés par E0305 ; pour E0212 et une partie des E0305 (404/403), j'ai pris une autre voie.
- Documentation lue : 33 ressources, 105 041 octets (tableau ci-dessus), plus `resources/list`/`tools/list` (~12 Ko), 4 recettes parcourues par grep (production, supervision, lots, stockage : 8 Ko) et un grep de toutes les ressources (197 Ko, non lues).
- Écrit par moi (premier tour) : 5 fichiers `.lingot` (748 lignes), 13 gabarits HTML (303 lignes), `lingot.toml` (25), CSS (16), `run.sh` (28), Python 2 fichiers (181 : prep 90, gen 91), plus LIVRAISON.md et ce journal.
- `unscoped` : 7 actions (11 tables exemptées). Raisons : compteurs partagés (`kw_counts`, `app_stats`), contrôle par `check` pour répondre 404 puis 403 (`notebooks`, `notes`), propriété transférée qui survit à l'ancien propriétaire (`members`). Détail dans LIVRAISON.md. `unguarded` : 6 vues, gardées par `check` ou par une jointure de session.

## Second tour (correction) : 17:05:54 → 17:18

Retour de la suite cachée (petit jeu de l'annexe C) : 128/155, et 2/3 pour import et redémarrage. Corrections faites dans l'ordre suivant.

**Ressources MCP lues pendant ce tour** (octets) :
- lue en entier : `lingot://recettes/extensions-kit` (3 224) ;
- parcourues par grep : `ref/acces` (7 064), `ref/donnees` (2 832), `recettes/exploitation` (4 035), `recettes/debit` (≈3 125), `recettes/production` (≈1 900), `ref/pages` (≈1 410), `ref/expressions` (≈2 840), `ref/api` (≈1 340) ;
- `resources/list`.

Total lu : environ 28 Ko.

**`lingot check` pendant ce tour** : 13 exécutions, 3 en échec.

- Copie d'essai `try/` : E0305 « `unscoped` names `kw_counts` … nothing to exempt », dont la correction proposée a compilé telle quelle ; puis 5 réussites.
- Application, avec E0130 et E0305 dans la même exécution :
  - E0130 (`budgets_per_minute` au-delà de 100 000) : la correction proposée (`= 30`) n'a pas été suivie ; j'ai mis la borne, 100 000.
  - E0305 : `authenticated unscoped (members)` sur l'invitation retire la confiance dans `members` à 5 actions. Je n'ai pas suivi les corrections proposées : la règle reste `authenticated`, et l'`insert` tire `notebook_id` de la ligne `owner` de l'appelant, ce qui compile.
- Application, E0305 « `unscoped` names `members` … nothing to exempt » pour `transfer_owner` : la correction proposée a compilé telle quelle. Un `unscoped` de moins.
- 5 réussites.

**Constats et corrections :**
- **`503 busy`** (C3-01, C3-02, C4-02) : sa cause est `notes.body max_bytes`. Une colonne relevée et remplie depuis un paramètre relève la taille de requête admise (64 Kio plus 3 fois la colonne) et réserve la mémoire par compte. Mesures :
  - avec `max_bytes 65537` ou `131072` : 2 à 5 créations simultanées réussies sur 20 ;
  - sans `max_bytes` : 20 sur 20, puis 30 sur 30, compteur exact.

  Je retire `max_bytes`. Contrepartie : 413 au-delà de 64 Kio. Passer le texte par un `let` ne relève pas la limite : le `let` reste à 64 Kio, vérifié.
- **Module wasm `txt`** (`lingot ext new/build`, 50,7 Ko, `cargo test` 3 sur 3) :
  - `trim` du cahier : `\r\n` normalisé, blancs Unicode gardés ;
  - mot-clé en lettres Unicode ;
  - liste `keywords` de l'API : dédoublonnée, 10 au plus, éléments non textuels refusés ;
  - découpage du terme de recherche.
- **Recherche par formulaire** : action `search_go`, puis redirection vers `/search?q&w1..w5` ; la vue exige tous les mots. Vérifié sur le petit jeu : un mot, deux mots, trois mots comparés à un calcul Python, et une page de 20 avec `next-page`.
- **Invitation par un non-membre** : 404 (était 403).
- **Champs forgés** (`author_id`, `notebook_id`, `version`, dates) acceptés et ignorés par `create_note` et `update_note`.
- **Vérifié sans changement** :
  - 11ᵉ mot-clé et 11ᵉ pièce jointe refusés, ordre d'ajout gardé ;
  - dates invalides par la page ;
  - épingle, rappel et pièce jointe ne créent pas de version et ne changent pas la date ;
  - compteurs après retrait et suppression ;
  - redémarrage : jeton, session, versions, rappels, mots-clés et pièce jointe à l'octet ;
  - textes hostiles relus tels quels ; recherches hostiles sans erreur 500 ;
  - boutons par rôle (A.1 à A.3, `restore` sauf version courante) ;
  - 404 et 403 de l'API, route par route, pour un non-membre, un lecteur et un éditeur.
- **Impossible en Lingot** : PATCH ; `limit=` vide ; nom de fichier de plus de 255 caractères (tronqué avant l'action) ; recherche à plusieurs mots par URL directe ou par l'API. Détail et ce qu'il faudrait au langage : LIVRAISON.md.

**Lignes écrites (total après ce tour)** :
- `.lingot` : 776 ;
- HTML : 303 ;
- `lingot.toml` : 28 ;
- CSS : 16 ;
- `run.sh` : 28 ;
- Python : 181 ;
- Rust du module : 146 (le kit `ext-src/txt/kit/` est généré par `lingot ext new`).

**`unscoped`** : 6 actions, `transfer_owner` n'en a plus besoin.
