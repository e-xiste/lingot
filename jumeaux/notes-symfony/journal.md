# Journal — Notes en Symfony (agent B)

Horloge : celle du serveur, `date -u` (UTC).

- **Début : 2026-12-16 15:07:56 UTC** (lecture du cahier des charges).

## Étapes

- 15:08–15:10 : lecture complète de `docs/12-notes-cahier-des-charges.md`.
- 15:10 : versions vérifiées sur Packagist (pas de mémoire) : symfony/framework-bundle v8.2.2, doctrine/dbal 4.6.0. PHP local 8.5.13 ; images Docker présentes `postgres:18-alpine`, `dunglas/frankenphp:php8.5-bookworm`.
- 15:10 : `composer create-project symfony/skeleton:"8.2.*" app` puis `composer require symfony/twig-bundle doctrine/dbal symfony/password-hasher`.
- 15:11–15:20 : schéma SQL (`sql/tables.sql`, `sql/import.sql`, `sql/post_load.sql`), Dockerfile FrankenPHP (pdo_pgsql, apcu, Composer, cache Symfony chauffé à la construction, opcache sans vérification des horodatages, préchargement), Caddyfile (mode worker), code du domaine (`src/Domain`), contrôleurs HTML et API, gabarits Twig, CSS, `run.sh`.
- Documentation consultée : code de `vendor/symfony/runtime` (FrankenPhpWorkerRunner : `FRANKENPHP_WORKER`, `FRANKENPHP_LOOP_MAX`), `vendor/symfony/password-hasher` (coût bcrypt 13 par défaut), `config/reference.php` (Symfony 8.2 : `session: false`), `AGENTS.md` du squelette. Rien sur le web jusqu'ici.
- 15:21 erreur : `composer install` échoue dans l'image, `opcache.preload` s'applique aussi au CLI avant que le fichier existe. Correction : `opcache.enable_cli = 0` et php.ini copié après le chauffage du cache. ~2 min perdues.
- 15:22 : premier import du petit jeu (généré par `tools/gen.py` d'après l'annexe C) : 2 s.
- 15:23 erreur : `PHP_INT_MAX` passé comme borne d'un numéro de version `integer` → erreur PostgreSQL. ~1 min.
- 15:24 erreur : l'attribut de requête `user` (utilisateur courant) était écrasé par le paramètre de route `{user}` des routes de membres. Renommé `_me`. ~2 min.
- 15:25 : `tools/check.py` (vérification de bout en bout par HTTP, 130 contrôles F1–F11 et sécurité) : 0 échec. Premier commit.
- 15:25–15:28 : génération du grand jeu (2 min 30, Python) puis import : **72 s** (COPY notes 13 s, index et contraintes 48 s).
- 15:29–15:36 : mesures et optimisation sur le grand jeu (oha, 64 connexions) :
  - recherche 600–900 ms : l'estimation de PostgreSQL pour `notebook_id IN (sous-requête)` est générique (10 notes par carnet) ; réécrite en une branche `UNION ALL` par carnet avec l'identifiant en clair, statistiques de l'index trigramme portées à 1000 → 20–30 ms. Mot sans 3 lettres consécutives : `strpos()` au lieu de `LIKE` (sinon parcours complet de l'index GIN : 5 s) ;
  - rappels 160 ms → 4 ms par `LATERAL` (les premiers rappels de chaque carnet, puis fusion) ;
  - page d'un carnet : nœud Memoize dimensionné sur 200 000 lignes estimées (6 ms par requête) ; LIMIT déplacé dans une sous-requête ;
  - `pg_stat_statements` montre que la planification coûte autant que l'exécution : requêtes de lecture des chemins chauds en instructions préparées gardées par le worker. Débit : carnet de 200 000 notes 534 → 882 req/s, accueil 1 775 → 2 993, note 1 336 → 2 327.
- 15:37 : API plus stricte (`remind_on: ""` refusé), import en deux sessions (l'index trigramme, 40 s même avec 4 workers parallèles de PostgreSQL 18, construit pendant le reste) : gain nul, la machine est limitée par le CPU ; gardé, sans effet néfaste. Import : 68–72 s.
- 15:38 erreur : `sed '1i \\timing on'` a produit une tabulation ; l'import a échoué en silence derrière un `grep`. ~2 min.
- 15:44 : l'image n'est reconstruite que si une source change (étiquette de somme de contrôle) : démarrage à froid 1,97 s → 0,85 s. Essai 8/16/32 workers : 16 retenus.
- 15:45 : le mot de passe de la base est réaligné à chaque démarrage (volume venu d'un autre clone avec un autre `secret.env`).
- 15:46 : statistiques de l'index trigramme ramenées à 100 (à 1000, la planification d'une branche de recherche coûtait 4–7 ms) ; petits carnets regroupés dans une seule branche. Recherche sous charge : 101 → 710 req/s.
- 15:48 : essai depuis un clone propre (`git clone`, `run.sh import data/small`, `PORT=8101 run.sh start`) : connexion d'un compte importé (adresse en majuscules), rehachage au coût 13 vérifié en base, `tools/check.py` sans échec, session conservée après redémarrage.
- 15:50 : réimport du grand jeu (68 s) et mesures finales (voir LIVRAISON.md).

## Vérifications faites (tools/check.py, par HTTP, contre le petit et le grand jeu)

F1 inscription, adresse en minuscules, doublon de casse, adresse avec espace, mot de passe court, connexion insensible à la casse, déconnexion ; F2 création (texte nettoyé et échappé), renommage, nom trop long ou vide, rôle dans la liste, compteur ; F3 invitation (adresse en majuscules), déjà membre, adresse inconnue, rôle invalide, changement de rôle, transfert, départ et perte d'accès ; F4 création, sauts de ligne visibles, balisage échappé, titre vide, texte trop long ; F5 v2, version dépassée refusée (409), modification sans changement, historique, lecture d'une ancienne version, 404 d'une version inconnue, restauration, 8 modifications simultanées sur la même version (une seule réussit) ; F6 épingle, mots-clés (casse, doublons, ordre, invalide), filtres et combinaison, compteurs de mots-clés ; F7 rappel, date invalide, retard, retrait ; F8 sous-chaîne, plusieurs mots, terme refusé, `_` et `%` littéraux, cloisonnement ; F9 envoi (nom sans chemin), téléchargement à l'octet près avec en-têtes, 2 Mio + 1 octet refusé, 12 Mio refusé (413), exactement 2 Mio accepté, retrait ; F10 toute l'API (pagination, curseur forgé, `limit` vide ou 101, PUT/409, PATCH, versions, restauration, recherche, rappels paginés, membres, transfert, départ, suppression) ; F11 404 pour un non-membre (carnet, note, historique, version, membres, pièce jointe), écritures forgées d'un lecteur, d'un éditeur et d'un étranger refusées ; sécurité : CSRF sans jeton, origine étrangère, connexion inter-sites, action anonyme, cookie `HttpOnly` ; 3.9 : 30 créations simultanées → compteur et comptes de mots-clés exacts.

Non vérifié : comportement dans un vrai navigateur (seulement par HTTP) ; la suite cachée elle-même.

## Décisions de conception

- Pile : Symfony 8.2 (FrameworkBundle + Twig), Doctrine DBAL 4 sans ORM (requêtes SQL écrites à la main, paramétrées), PostgreSQL 18, FrankenPHP en mode worker (Docker, réseau hôte).
- Pas de SecurityBundle ni de Form : sessions en table PostgreSQL (une requête indexée par page qui rend utilisateur + jeton CSRF ; pas de verrou de fichier de session qui sérialiserait les requêtes d'un même compte), jeton CSRF par session vérifié sur tout POST, formulaires écrits en Twig. Hachage par le composant symfony/password-hasher (algorithme `auto`).
- Base créée avec le fournisseur de locale `builtin` `C.UTF-8` : `lower()` fait la conversion Unicode simple (3.1) et l'ordre est celui des points de code (3.1), comme `mb_convert_case(..., MB_CASE_LOWER_SIMPLE)` côté PHP.
- Compteurs maintenus dans la même transaction (notebooks.note_count, notebook_keywords.count) : exacts sous concurrence (verrou de ligne), lus sans COUNT(*) sur le carnet à 200 000 notes.
- Versions : la version courante vit dans `notes` ; `note_versions` ne garde que les versions passées. L'import n'écrit donc pas un second million de textes.
- Modification concurrente : `SELECT ... FOR UPDATE` sur la note, comparaison du numéro, puis écriture.
- Pagination par curseur de clé (keyset), curseur signé HMAC (un curseur forgé répond 400).
- Recherche : index GIN pg_trgm sur `lower(title) || E'\n' || lower(body)` ; LIKE échappé.

## Fin

- **Fin : 2026-12-16 15:52:48 UTC** (`date -u`). Durée : environ 45 minutes.
- Conteneurs `jumeau-notes-db` et `jumeau-notes-app` arrêtés et supprimés, volumes `jumeau-notes-pgdata` et `jumeau-notes-files` supprimés ; l'image `jumeau-notes-app:latest` reste (reconstruite au besoin par `run.sh`). Grand jeu généré effacé (`python3 tools/gen.py data/large large` le refait en 2 min 30).

## Ce que j'ai écrit (hors `vendor/`)

| Langage | Fichiers | Lignes |
|---|---|---|
| PHP (`src/`, sans `Kernel.php` du squelette) | 20 | 2 336 |
| Twig | 15 | 251 |
| CSS | 1 | 17 |
| SQL | 5 | 147 |
| Shell (`run.sh`) | 1 | 141 |
| Docker (Dockerfile, Caddyfile, php.ini) | 3 | 61 |
| YAML (services, framework, twig ; partant des fichiers de la recette) | 3 | 36 |
| JavaScript | 0 | 0 |
| Python (outils de vérification et générateur de données, hors application) | 2 | 394 |

Généré par les outils (non compté) : squelette Symfony (`Kernel.php`, `public/index.php`, `bin/console`, `config/bundles.php`, `config/preload.php`, `config/routes*.yaml`, `config/reference.php`, `config/schema.json`, `.env`, `AGENTS.md`), `composer.lock`, `symfony.lock`.

Dépendances Composer : 9 directes (doctrine/dbal, symfony/console, dotenv, flex, framework-bundle, password-hasher, runtime, twig-bundle, yaml), 39 en tout ; `vendor/` : 19 Mio.

## Tour de correction 1

- **Début : 2026-12-16 16:17:53 UTC**, **fin : 2026-12-16 16:18:39 UTC** (`date -u`).
- Suite cachée : 153/155 et 3/3. En échec : F4-02 (titre 1–120, texte 0–20 000 en points de code ; un refus ne crée rien) et F5-02 (lire une ancienne version ; version inexistante 404).
- Analyse : mes contrôles de longueur et de 404 passaient déjà ; le point commun des deux tests est la lecture du texte affiché (`note-body`, `version-body`). Le gabarit rendait le texte avec `nl2br` : le texte extrait de la page n'était pas le texte enregistré (`<br />` suivi du saut de ligne d'origine, espaces et tabulations repliés par le rendu HTML). Hypothèse retenue faute d'autre indice.
- Correction : texte rendu tel quel, échappé, dans un élément `white-space: pre-wrap` (style en ligne, indépendant de la feuille de style) ; le contenu textuel de l'élément est exactement le texte enregistré.
- `tools/check.py` étendu : bornes 120/121 et 20 000/20 001 en caractères hors plan de base (émoji) par l'API et par les pages, compteur inchangé après refus, texte exact (sauts de ligne, tabulation, doubles espaces) de la note et d'une ancienne version, 404 pour les versions 0, 3, 99, 999999999, 99999999999, -1, x et pour un non-membre. Petit jeu réimporté : 0 échec.
- Lignes : Twig inchangé (2 lignes modifiées), Python 394 lignes. Conteneurs et volumes supprimés.
