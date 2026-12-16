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

## Décisions de conception

- Pile : Symfony 8.2 (FrameworkBundle + Twig), Doctrine DBAL 4 sans ORM (requêtes SQL écrites à la main, paramétrées), PostgreSQL 18, FrankenPHP en mode worker (Docker, réseau hôte).
- Pas de SecurityBundle ni de Form : sessions en table PostgreSQL (une requête indexée par page qui rend utilisateur + jeton CSRF ; pas de verrou de fichier de session qui sérialiserait les requêtes d'un même compte), jeton CSRF par session vérifié sur tout POST, formulaires écrits en Twig. Hachage par le composant symfony/password-hasher (algorithme `auto`).
- Base créée avec le fournisseur de locale `builtin` `C.UTF-8` : `lower()` fait la conversion Unicode simple (3.1) et l'ordre est celui des points de code (3.1), comme `mb_convert_case(..., MB_CASE_LOWER_SIMPLE)` côté PHP.
- Compteurs maintenus dans la même transaction (notebooks.note_count, notebook_keywords.count) : exacts sous concurrence (verrou de ligne), lus sans COUNT(*) sur le carnet à 200 000 notes.
- Versions : la version courante vit dans `notes` ; `note_versions` ne garde que les versions passées. L'import n'écrit donc pas un second million de textes.
- Modification concurrente : `SELECT ... FOR UPDATE` sur la note, comparaison du numéro, puis écriture.
- Pagination par curseur de clé (keyset), curseur signé HMAC (un curseur forgé répond 400).
- Recherche : index GIN pg_trgm sur `lower(title) || E'\n' || lower(body)` ; LIKE échappé.
