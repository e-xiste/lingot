# Journal : Atlas en Symfony (agent B)

Heures en UTC, horloge du serveur (`date -u`).

- **09:22** Début. Lecture complète du cahier des charges (`docs/13-atlas-cahier-des-charges.md`).
- **09:25** Versions vérifiées : Symfony 8.2.2 (dernière stable, `composer show -a`), PHP 8.5.13, Composer 2.11.4, image `dunglas/frankenphp:php8.5-bookworm` (FrankenPHP 1.14.1, Caddy 2.11.9), `postgres:18-alpine` (PostgreSQL 18.7). `symfony/runtime` 8.2 contient `FrankenPhpWorkerRunner` : pas de paquet runtime tiers.
- **09:26** `composer create-project symfony/skeleton:8.2.*`, puis `symfony/twig-bundle` et `doctrine/dbal` (4.x). Pas d'ORM : données en lecture seule, requêtes écrites à la main.
- **09:26** Décision : base initialisée avec le fournisseur de locale `builtin` `C.UTF-8` de PostgreSQL. Vérifié : `lower('ÉCOLE İSTANBUL ΣΑΣ')` = `école istanbul σασ` (conversion simple, caractère par caractère, sans retrait d'accent) et le tri suit l'ordre des points de code, exactement les règles 3.1.
- **09:27** Décision de performance : les villes ne changent jamais entre deux imports. L'import précalcule, par fenêtres SQL, le rang de chaque ville dans les quatre tris (global et par pays). Une page sans `q`, même lointaine, devient une lecture d'intervalle sur un index (`WHERE r_pd BETWEEN …`), et les nombres exacts sans `q` sont stockés (pays, total). Avec `q` : index trigrammes (`pg_trgm`) sur le nom en minuscules, et cache des comptes dans une table vidée par l'import. Suggestions : table des 10 meilleures villes par préfixe de 1 à 3 caractères, au-delà index B-tree sur le nom en minuscules.
- **09:28–09:34** Écrits : `sql/schema.sql` (schéma + chargement par `COPY` + rangs précalculés), `run.sh`, `docker/` (Dockerfile FrankenPHP + pdo_pgsql, Caddyfile en mode worker, php.ini opcache/preload), `outils/genere.py` (jeux d'essai), code PHP (`Atlas`, `CityQuery`, `Csrf`, `Text`, contrôleurs page et API, écouteur HTTP), gabarits Twig, CSS. Import du petit jeu vérifié en base (rangs, minuscules, balisage).
- Erreur : premier `docker build` en échec (application pas encore écrite, `DATABASE_URL` absent) : attendu, ~1 min.
- **PAUSE 09:34 → 10:07** : session coupée par l'arrêt du processus parent (pas de mon fait). 33 min à retirer de la durée.
- **10:07** Reprise. Commit de l'existant, puis JavaScript, construction de l'image et essais.
- **10:08** JavaScript écrit (`public/assets/app.js`, sans dépendance) : onglets, menu d'export, dialogue modal (piège de Tab, Échap, focus rendu), tiroir, infobulle, combobox, notification, thème.
- **10:08** Erreurs : `owner` encore en `bytea` dans la base (schéma modifié après le premier import, `hash_equals` reçoit une ressource) : réimport, 2 min. Autoload en `--classmap-authoritative` local qui ne voyait pas les nouvelles classes : 2 min ; désormais l'optimisation de l'autoload se fait dans l'image. `cache:warmup` de l'image en échec (`DEFAULT_URI` absent de mon `.env.local.php` compilé à la main) : script `docker/dump-env.php`, 3 min. `APP_RUNTIME_OPTIONS ""` dans le Caddyfile cassait `autoload_runtime.php` (JSON vide) : retiré, 2 min.
- **10:10** Essais : petit jeu importé, image construite, application servie par FrankenPHP (worker) sur 8102. Script Playwright (Chrome installé, `playwright` et `axe-core` par npm, hors livraison) : axe-core WCAG 2.1 A/AA sur 10 pages × 2 thèmes, largeur 375 px avec et sans JS, poids (< 100 Kio), clavier de chaque composant, parcours sans JS (onglets, proposition, retrait par page de confirmation, filtre, tri, aller à, thème). Tout passe du premier coup sauf l'outil (CSP bloque l'injection d'axe : `bypassCSP` dans l'essai).
- **10:13** Import du grand jeu (1 000 000 de villes, 200 000 dans un pays, fabriqué par `outils/genere.py`) : **19,5 s** de bout en bout (`COPY`, rangs par fenêtres, 10 index dont trigrammes, table des préfixes).
- **10:14–10:24** Mesures et réglages de performance (oha, 64 connexions, 4 cœurs partagés avec PostgreSQL et l'injecteur) :
  - départ : `/cities` 1 300 req/s, `/cities?q=ber&sort=name` 334 req/s, suggestions 2 700 req/s ; l'application consomme 2,9 cœurs pour 1 200 req/s.
  - nombre de workers (4, 8, 16) : sans effet.
  - version des données lue dans un fichier écrit par l'import (volume du socket partagé) au lieu d'une requête par page ; options du choix du pays échappées une fois par import ; page de ville en une requête (propositions en `json_agg`) ; résultats avec `q` et suggestions gardés en APCu, clé = version des données.
  - **erreur coûteuse (≈ 6 min)** : DBAL 4 force `ATTR_DISABLE_PREPARES` à vrai ; chaque requête était replanifiée par PostgreSQL (0,15 à 0,3 ms de planification, plus que l'exécution). Fausse piste en chemin : les marqueurs `$1` semblaient 4 fois plus rapides, mais PDO ne les lie pas (zéro ligne rendue). Correctif : `ATTR_DISABLE_PREPARES => false`, requêtes à forme fixe préparées une fois par worker et gardées, `plan_cache_mode = force_generic_plan` sur la connexion, plan sur mesure seulement pour les motifs LIKE.
  - arrivée : `/cities` 2 120 req/s (p50 29 ms, p99 58 ms), page lointaine pareil, `q` 2 380 req/s, ville 2 810 req/s, pays 2 880 req/s, suggestions 4 840 req/s (p99 26 ms). Plafond du serveur seul (`/about`, sans base) : 4 900 req/s. Le p99 < 20 ms à 64 connexions n'est pas atteignable sur cette machine avec Symfony : la latence suit 64 / débit.
- **10:24** Thème : valeur invalide → 400 (au lieu de 403). Réimport du petit jeu, suite Playwright complète : tout passe. Vérifications `curl` des règles 3.2 (chaque paramètre invalide → 400 + `form-error` + zéro ligne ; `q` blanc = pas de filtre ; page au-delà = zéro ligne ; `%` et `_` pris littéralement ; `ÉVRY` = `évry`), de l'API (400/404 JSON), du CSRF (`Sec-Fetch-Site: cross-site`, `Origin` étranger, jeton faux → 403), du retour du thème (`back=//evil.test` → `/`), de la CSP sur la page 404.
- **10:25** Suite Playwright sur le grand jeu, importé pendant que l'application tournait (rechargement par le fichier de version) : tout passe. Démarrage à froid (`run.sh start` → première réponse 200) : **1,0 s**. Mémoire au repos : application 69 Mio, PostgreSQL 280 Mio. Propositions sous charge (64 connexions) : 3 040 req/s, p99 41 ms.
- **10:26** Composer déplacé dans l'image (plus besoin de PHP sur l'hôte), `LIVRAISON.md`. Essai depuis un clone propre : conteneurs, volumes et image supprimés, `run.sh import` (petit jeu) puis `PORT=8103 run.sh start` : suite Playwright entière verte. `HEALTHCHECK NONE` (celui de l'image de base visait l'API d'administration de Caddy, désactivée).
- **10:28** Conteneurs arrêtés et supprimés (`run.sh stop`), serveur de développement `php -S` arrêté par PID. Restent : l'image `jumeau-atlas-app`, les volumes `jumeau-atlas-pgdata` et `jumeau-atlas-pgsock`.
- **Fin : 10:28 UTC.** Durée : 09:22 → 10:28 = 66 min, moins la pause de 33 min = **33 min de travail**.

## Ce que je n'ai pas pu vérifier

- Lecteur d'écran réel (seulement axe-core et les attributs ARIA).
- Navigateurs autres que Chrome (Firefox, Safari : `dialog`, `details`, `scripting` non utilisés, mais pas essayés).
- La suite cachée elle-même : les codes de réponse non fixés par le cahier (400 pour `/cities` invalide, 422 pour une proposition refusée, 403) sont des choix.
- Le p99 < 20 ms à 64 connexions : non atteint ici (30 à 60 ms ; machine de 4 cœurs partagée avec PostgreSQL et l'injecteur).

## Comptes

Écrit à la main (hors `vendor/`, hors fichiers générés par Symfony Flex) :

| Langage | Fichiers | Lignes |
|---|---|---|
| PHP (`src/`, sans `Kernel.php` généré) | 9 | 1 064 |
| Twig | 10 | 327 |
| CSS | 1 | 119 |
| JavaScript | 1 | 227 |
| SQL | 1 | 84 |
| Shell (`run.sh`) | 1 | 75 |
| Docker, Caddyfile, php.ini, script d'env | 4 | 67 |
| Configuration Symfony (ajouts à `services.yaml` et `.env`) | 2 | 11 |
| Python (générateur de jeux d'essai, outil) | 1 | 39 |

Généré par les outils, non compté : squelette Symfony (`Kernel.php`, `public/index.php`, `config/*`, `bin/console`, `.env`).

Dépendances Composer : 8 directes (symfony/framework-bundle, twig-bundle, runtime, console, dotenv, yaml, flex 8.2.x ; doctrine/dbal 4.6.0), 38 au total. `vendor/` : 19 Mio. npm : aucune dans la livraison (Playwright et axe-core seulement pour mes essais, hors dépôt).

## Tour de correction (suite cachée : 143/144 petit jeu, 8/8 volume)

- **10:42:03** Début. Test en échec : « S5-01 Filtre q hostile : lu comme du texte littéral ».
- Essai de motifs hostiles (`%%`, `\\`, `' OR '1'='1`, `<script>`, `.*`, `[]`, octet nul) sur `/cities` et `/api/cities`. Cause trouvée : l'**octet nul** (`q=a%00b`). PDO tronque le paramètre au premier octet nul : `a%00b` cherchait `a` (406 villes au lieu de 0), `%00a` ne filtrait plus rien (3 000). Les jokers `%`, `_`, `\\` étaient déjà échappés.
- Correctif : un `q` qui contient l'octet nul est un texte qu'aucun nom ne contient → 0 résultat, sans requête (compte, lignes, exports, suggestions). Les champs d'une proposition qui en contiennent sont refusés (`form-error`) au lieu d'être enregistrés tronqués.
- Vérifié : `curl` sur les 4 points d'entrée, suite Playwright complète (verte, hormis le 422 attendu dans la console). Conteneurs arrêtés et supprimés.
- **10:43** Fin du tour.
