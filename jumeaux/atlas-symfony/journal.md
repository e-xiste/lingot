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
