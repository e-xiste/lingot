# Journal : Fil en Symfony (agent B)

Début : 2026-12-15 16:35 (UTC du serveur).

## Étapes

- 16:35 Lecture complète du cahier `docs/11-fil-cahier-des-charges.md`.
- 16:40 Outils présents : PHP 8.5.13 (CLI hôte), Composer 2.11.4, Docker ; pas de FrankenPHP sur l'hôte. Dernière Symfony stable vérifiée par `composer show -a` : 8.2.1. Image `dunglas/frankenphp:php8.5-bookworm` tirée (FrankenPHP 1.14.1, PHP 8.5.13 ZTS, Caddy 2.11.9) ; il lui manque pdo_pgsql, pgsql, apcu, intl : image dérivée à construire.
- 16:42 `composer create-project symfony/skeleton:8.2.*`.
- 16:49 Code écrit (config, sécurité, domaine, contrôleurs, gabarits, import, Docker, run.sh). Premier build.
- 16:50 Premier build de l'image (1 min 09 s), import du petit jeu (0,3 s dans la commande, 4,8 s avec Docker), démarrage. Script de vérification par HTTP (requests) : 2 échecs sur ~110, tous deux des erreurs du script lui-même (hypothèses fausses sur le petit jeu). E-mail de bienvenue reçu avec le bon en-tête et le bon corps.
- 16:55 Commit de la première version.
- 16:53 E-mail : service en panne (503) puis muet (8 s) à l'inscription ; l'inscription répond en 0,41 s ; reprises toutes les ~11 s ; application arrêtée et relancée pendant la panne ; service revenu → les deux e-mails arrivent ~10 s après, une seule fois. File vide ensuite.
- 16:55 Grand jeu généré (script Python, 100 000 / 1 000 000 / 2 000 000 / 1 000 000, 50 000 abonnés vers le compte 1) ; import : 10,9 s dans la commande, 14,8 s pour `run.sh import`.
- 16:56 Mesures (outil `oha` en conteneur, 64 connexions) : fil 680 req/s, p99 139 ms ; profil 930 ; message 950. Trop lent.
- 16:57–17:07 Recherche du goulot (≈ 10 min) :
  - `docker-proxy` entre l'application et la base (port publié) : 23 % d'un cœur → base en réseau hôte, puis socket Unix partagé par un volume. Gain faible.
  - Journal des requêtes PostgreSQL : chaque requête est analysée et planifiée à chaque appel (planification 0,3 à 0,6 ms, plus que l'exécution). Cause : DBAL active par défaut `Pdo\Pgsql::ATTR_DISABLE_PREPARES` (lu dans `vendor/doctrine/dbal/src/Driver/PDO/PgSQL/Driver.php`). Erreur de ma part au passage : j'avais d'abord moi-même activé cette option en croyant gagner un aller-retour. Correction : option à `false` et petite couche `App\Db\Sql` qui garde les requêtes préparées d'une requête HTTP à l'autre (mode worker). Micro-mesure : 0,16 ms par requête au lieu de 0,6 ms.
  - Profilage xhprof (extension installée dans un conteneur jetable) : seules les fonctions natives apparaissent ; utile quand même pour voir que `PDOStatement::execute` dominait.
  - Fil : requête en deux temps (identifiants par parcours d'index seul, puis lecture des 20 messages) et `VACUUM ANALYZE` à l'import pour la carte de visibilité.
  - Gabarits : un seul jeton CSRF par page, boucle des messages en ligne au lieu d'un `include` par message.
  - Résultat : fil 1 400 req/s, profil 1 750, message 2 090. 8 workers aussi rapides que 16 ou 24, p99 meilleur : 8 retenus.
- 17:08 Publication sous charge : compte ordinaire 1 130 req/s (p99 80 ms) ; compte à 50 000 abonnés pendant des publications ordinaires : aucun échec, p99 38 ms.
- 17:09 Fil en direct vérifié dans Chrome sans interface par le protocole DevTools (script Node, pas de Playwright disponible hors des dossiers interdits) : 0,6 s pour un compte suivi, 1,9 s pour soi depuis ailleurs, brouillon conservé.
- 17:10 `FRANKENPHP_LOOP_MAX` porté à 20 000 (Symfony redémarre un worker toutes les 500 requêtes par défaut, lu dans `vendor/symfony/runtime/SymfonyRuntime.php`) ; page d'erreur avec l'en-tête du compte. Mesures finales : fil 1 480 req/s p99 58 ms ; profil 1 850 p99 56 ms ; message 2 240 p99 37 ms. Import du grand jeu 10,1 s (11,7 s par `run.sh`). Démarrage à froid 0,64 s. Mémoire 80 Mio au repos, 150 Mio en charge.
- 17:11 Clone propre, image et volumes supprimés : `run.sh import` puis `run.sh start`, script de vérification sans échec, e-mail reçu.
- 17:12 Contraintes Composer de Doctrine fixées (`*` laissé par `composer require` → `^4.6`, `^3.4`). `LIVRAISON.md`.
- 17:13 Conteneurs, volumes et récepteur d'e-mail arrêtés et supprimés.

Fin : 2026-12-15 17:13. Durée : 1 h 38.

## Erreurs et temps perdu

- `composer require` a appliqué la recette DoctrineBundle avec une section `orm` : `cache:clear` échoue sans doctrine/orm (2 min).
- Heredoc mal placé derrière un `||` dans le shell : fichier Twig écrit par erreur, vérifié (1 min).
- `grep` réécrit en `rg` par l'outil RTK : motif `?::bigint` refusé, chaîne de commandes interrompue (1 min).
- Option `ATTR_DISABLE_PREPARES` mise à `true` par moi en croyant gagner un aller-retour, alors que DBAL l'active déjà : requêtes planifiées à chaque appel ; trouvé par le journal de PostgreSQL (≈ 10 min avec l'enquête de performance).
- `INSERT … SELECT ?` : paramètre non typé dans une liste de sélection, il fallait `?::bigint` (repéré à la relecture, 0 min).
- Deux assertions fausses dans mon script de vérification (hypothèses sur le petit jeu), corrigées dans le script.

## Recherches de documentation

Aucune page web consultée. Lu dans `vendor/` : `AGENTS.md` du squelette (clés de configuration à la racine en 8.2), `NativePasswordHasher` (coût bcrypt 13, vérification argon2 par sodium), `PostgreSqlConnection` de doctrine-messenger (`check_delayed_interval` à 60 s par défaut : ramené à 2 s, sinon une reprise attend jusqu'à une minute), `Connection` (`redeliver_timeout`), `AccessTokenAuthenticator`, `SymfonyRuntime` (mode worker FrankenPHP natif, `FRANKENPHP_LOOP_MAX`), pilote PDO PgSQL de DBAL.

## Décisions de conception

- DBAL sans ORM, SQL à la main ; compteurs dénormalisés mis à jour seulement si l'insertion ou la suppression a eu lieu.
- Fil calculé à la lecture (pas de table de fil par abonné) : publier ne dépend pas du nombre d'abonnés, l'import reste court.
- Messenger + transport Doctrine pour l'e-mail, dans la transaction de l'inscription.
- Fil en direct par interrogation (2 s) plutôt que Mercure.
- CSRF par jeton de session ou même origine ; écouteur avant le pare-feu.
- Sessions en fichiers sans verrou ; requêtes préparées gardées par worker ; base par socket Unix ; 8 workers.
- Import : `COPY` CSV en parallèle, argon2id minimal pour les mots de passe importés, mise à niveau en bcrypt 13 à la première connexion.

## Volume écrit

Écrit à la main (hors `vendor/`) :

| Langage | Fichiers | Lignes |
|---|---|---|
| PHP (`src/`) | 20 | 1 729 |
| Twig | 15 | 185 |
| YAML (configuration réécrite) | 6 | 86 |
| Docker (Dockerfile, Caddyfile, php.ini, .dockerignore) | 4 | 57 |
| CSS | 1 | 34 |
| JavaScript | 1 | 25 |
| SQL | 1 | 74 |
| Shell (`run.sh`, `entrypoint.sh`) | 2 | 114 |
| Total | 50 | 2 304 |

Généré par les outils (non compté) : `Kernel.php` (19), `public/index.php` (9), `bin/console` (21), `config/reference.php` (1 537), `config/schema.json` (8 887), `.env` (retouché de 6 lignes), `services.yaml`, `routes*.yaml`, `bundles.php`, `composer.lock`, `symfony.lock`.

Dépendances Composer : 13 directes (hors `php`, `ext-*`), 57 installées en tout (aucune de développement). `vendor/` : 27 Mio. Image Docker : 934 Mo (base FrankenPHP).

Outils jetables non commités (dossier temporaire) : générateur de jeux CSV (Python), récepteur d'e-mail (Python, port 8099), script de vérification HTTP (Python, ≈ 170 lignes), script Chrome DevTools (Node), micro-mesures PHP.
