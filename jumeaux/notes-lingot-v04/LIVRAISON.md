# Notes en Lingot (v0.4) : livraison

## Prérequis

- Le binaire Lingot (essayé : `lingot-7c291f4`), désigné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seule) pour convertir les CSV de l'annexe C à l'import.
- Rien d'autre : le module d'extension `app/ext/txt.wasm` est livré construit. Le reconstruire (facultatif) demande Rust stable et la cible `wasm32-unknown-unknown` : `$LINGOT ext build app txt`, puis `$LINGOT check app`.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot
./run.sh import <dossier>   # vide data/ (base, fichiers joints, jetons, sessions), puis charge les CSV
PORT=8080 ./run.sh start    # sert au premier plan (mode production)
```

`run.sh` se lance de n'importe où : il se place dans son dossier. Les données vont dans `data/` (hors git). L'arrêt : SIGTERM ou SIGINT.

## Choix

- **Structure** : `members` porte tous les accès (owner compris) ; une note garde son texte courant dans `notes` et toutes ses versions, la courante comprise, dans `note_versions` (unique `(note_id, version)`). Les mots-clés sont des lignes `keywords (notebook_id, word)` reliées par `note_keywords`, ce qui donne les compteurs par mot et par carnet par un index compté (aucun compteur tenu à la main). Le nom affiché vit dans `profiles`, l'inscription passe par une action `register` qui appelle `auth_signup`.
- **Concurrence** : `update_note` lit le numéro courant et le compare au numéro porté avant toute écriture (`check ... else 'conflict' status 409`) ; les écritures Lingot sont des transactions sérialisées, et l'unicité `(note_id, version)` garde deux versions de partager un numéro. Vérifié : 20 `PUT` simultanés sur la même version donnent un 200 et dix-neuf 409 ; 30 créations simultanées ajoutent exactement 30 au compteur.
- **Texte** : un petit module Rust (`app/ext-src/txt`, compilé en `app/ext/txt.wasm`) applique les règles que le langage n'écrit pas : retrait des seuls espaces, tabulations et sauts de ligne (l'espace insécable reste), `\r\n` et `\r` ramenés à `\n` (aussi par l'API JSON), mots-clés faits de lettres Unicode, chiffres, `-` et `_`, mise en minuscules caractère par caractère, adresse e-mail (`@` entouré, sans blanc), terme de recherche (2 à 100 caractères, 1 à 5 mots de 2 caractères au moins). Pour qu'un texte de 20 000 caractères multioctets passe la borne de corps de requête, la fonction `fix` rend `null` quand le texte est déjà propre et la valeur écrite est `coalesce(:fixed, :param)`.
- **Ordre** : tri des textes octet par octet, donc par point de code. Liste d'un carnet : index `(notebook_id, pinned desc, updated_at desc, id desc)`. Filtre par mot-clé de la page : la vue part de l'index du mot (`note_keywords`, qui recopie `pinned` et `updated_at` de la note) et ne relit pas le carnet entier.
- **Recherche** : `contains_all(lower(titre || ' ' || texte), lower(:q))` sur les notes de mes carnets (page fusionnée membres → notes, triée par dernière modification). Pas d'index de trigrammes (il aurait demandé une colonne de plus de 400 Mo sur le grand jeu et alourdi l'import).
- **Erreurs d'API** : les codes du serveur sont ramenés à ceux du cahier par `[api.errors]` (`invalid_param`, `invalid_cursor`, `invalid_json`… → `invalid`, `unauthenticated` → `unauthorized`) ; les `check` écrivent directement `invalid`, `conflict`, `forbidden`, `not_found`. Non-membre : 404 (`else not_found` sur chaque règle) ; membre sans le rôle : 403.
- **Sécurité** : jeton CSRF et contrôle d'origine de Lingot sur chaque formulaire, cookie de session `HttpOnly; SameSite=Lax`, CSP `default-src 'self'`, sortie échappée, aucune ligne de JavaScript (toutes les actions marchent sans).
- **Import** : `tools/convert.py` réécrit les CSV de l'annexe C en un CSV par table Lingot (identifiants conservés, version 1 de chaque note à l'instant `updated_at`, mots-clés regroupés par carnet), puis `lingot import`. **Coût de hachage des mots de passe importés** : `[auth] import_password_cost = "reduced"` (environ 40 fois moins coûteux que le coût normal) ; chaque compte importé est re-haché au coût normal de production à sa première connexion réussie. Un mot de passe choisi à l'inscription est haché au coût normal.
- **Bornes relevées** (`lingot.toml`) : `max_view_rows = 10000` (liste des membres d'un carnet à 5 000 membres, non paginée par le cahier), `max_rows_read = 2000000` (une recherche sans résultat parcourt les 200 000 notes du gros carnet), budgets et files des extensions relevés (les tests envoient beaucoup de requêtes d'une seule adresse).
- **Interface** : composants `ui="..."` de Lingot (thème aura, indigo), une feuille de 27 Ko (4,8 Ko gzip), aucune image hors l'icône.

## Mesures (machine de développement, 4 cœurs, grand jeu généré : 50 000 comptes, 100 000 carnets, 300 000 membres dont 5 000 dans un carnet, 1 000 000 de notes dont 200 000 dans ce carnet, 1 500 000 mots-clés)

- Import : 81 s au total (22 s de conversion Python, 59 s de `lingot import`, dont 8 s de hachage réduit). Base : 1,5 Go.
- Démarrage à froid : moins de 0,3 s jusqu'à la première réponse. Mémoire résidente après les essais : 55 Mo.
- Temps serveur (journal `total_us`, compte membre du gros carnet) : page du carnet 0,7 ms (p99 1,1 ms), page d'une note 0,2 ms, liste de mes carnets 0,2 ms, `PUT` d'une note 1 ms ; recherche trouvant 20 notes 3 à 5 ms. Poids : page du carnet 19 Ko, page d'une note 8 Ko.
- Limite connue : une recherche **sans résultat** pour un membre du carnet de 200 000 notes lit tout le carnet : environ 520 ms (puis reprise de mémoire tant que rien n'est écrit). Pour un compte ordinaire : 3 ms.

## Tour de correction (4 échecs sur 155)

- F6-07 (mots-clés et filtres d'un carnet importé) : `tools/convert.py` numérote désormais `note_keywords` par note croissante (les égalités de dernière modification se départagent par id de note) ; le filtre `keyword=` accepte aussi une casse différente (`lower`).
- S4-05 (champs ajoutés au formulaire) : les formulaires de création et de modification passent par deux actions propres (`create_note_form(in_notebook, title, body)`, `edit_note_form(note_ref, base_version, title, body)`) sans autre paramètre ; un `notebook_id`, `author_id`, `version`, `pinned` ou `created_at` ajouté ne correspond plus à rien (auparavant un `notebook_id` ou un `version` en double l'emportait, et `pinned` était accepté). L'API garde `create_note` et `update_note`.
- F5-02 (ancienne version) : ajout de `GET /api/notes/{id}/versions/{version}` (objet version, 404 sinon) ; la page `/notes/{id}/versions/{v}` répondait déjà 404.
- F4-02 (longueurs) : non reproduit (essais par formulaire et API : 120/121 et 20 000/20 001 points de code avec émojis, combinants, ZWJ, CRLF, espaces insécables ; rien n'est créé sur refus). Les nouvelles actions de formulaire peuvent l'avoir corrigé si l'essai ajoutait des champs ; sinon la cause reste inconnue.

## Écarts connus au cahier

- Filtre par mot-clé dans la **page** d'un carnet : à égalité exacte d'épingle et de dernière modification (même seconde), l'ordre suit l'id de la ligne `note_keywords` (Lingot exige que le tri d'une vue paginée finisse par l'`id` de la table qui la pilote). L'import numérote ces lignes dans l'ordre des notes, donc l'ordre est exact pour les données importées ; pour des mots-clés ajoutés ensuite, il suit l'ordre d'ajout. Sans filtre, et par l'API, l'ordre est toujours exact.
- La page des membres d'un carnet à 5 000 membres pèse 7,9 Mo pour l'owner (un formulaire de rôle par ligne, exigé par le cahier) et se rend en 1,1 s.
- Minuscules : celles du module (première lettre de `to_lowercase`) pour les mots-clés ; celles de Lingot (`lower`) pour les adresses et la recherche. Elles ne diffèrent que pour de rares caractères (ex. `İ`).
- Le contrôle de l'adresse e-mail à l'inscription est le mien (`@` entouré, sans blanc) ; `auth_signup` accepte ce qui le passe (essayé : `z@y`).

## Manques de Lingot rencontrés

- Ni retrait des seuls blancs ASCII (`trim` retire aussi l'espace insécable), ni classe de caractères Unicode (lettre), ni découpage en mots exploitable dans une condition : module d'extension Rust nécessaire pour trois règles de validation.
- Un `let` venu d'une extension ne compte pas pour élargir la borne de corps de requête ; il faut que le paramètre lui-même aille à la colonne (contournement `coalesce(:fixed, :param)`).
- `expose view a when (...) or b` n'existe pas (seul `load` le permet) : l'API filtre par mot-clé avec un `exists` par note.
- `limit => 50` littéral refusé dans un `load` (E0212) : deux vues pour les rappels (50 par page sur la page, 20 par défaut dans l'API).
- Une vue `page` pilotée par une table de liaison doit finir son tri par l'`id` de cette table (E0403), d'où l'écart d'ordre ci-dessus.
- Pas d'index de trigrammes sur une expression `titre || texte` : la recherche sans résultat dans un très gros carnet reste un parcours.

## Ce qui n'est pas fait

- Pas de mesure sous charge par un outil dédié (aucun `wrk`/`oha` sur la machine) : seulement un client Python à 64 fils, limité par le client lui-même (~1 000 requêtes/s, aucune erreur), et les temps serveur du journal de Lingot.
