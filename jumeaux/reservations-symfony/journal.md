# Journal — Réservations, jumeau Symfony (agent B)

Début : 15 décembre 2026, 02:18 (heure du serveur).

## Fil des étapes

- 02:18 — Lecture complète du cahier des charges (`docs/09-reservations-cahier-des-charges.md`), seul document lu.
- 02:22 — Vérification des versions, sans me fier à ma mémoire : `composer show -a symfony/framework-bundle` (dernière stable : 8.2.1), en-tête `Location` de `github.com/php/frankenphp/releases/latest` (1.14.1, PHP 8.6.0 embarqué), PHP 8.5.13 et Composer 2.11.4 sur la machine, image `postgres:18-alpine` présente.
- 02:24 — Décisions de conception (voir plus bas), puis `composer create-project symfony/skeleton:8.2.*`, ajout de `symfony/twig-bundle` et `doctrine/dbal`, retrait de `symfony/dotenv`.
- 02:25 à 02:31 — Écriture du schéma SQL, des services (`Clock`, `Auth`, `Bookings`, `Jobs`, `Outbox`), des sept contrôleurs, des gabarits Twig, de la feuille de style, du `Caddyfile` et de `run.sh`.
- 02:32 — Premier `run.sh import` (petit jeu fabriqué d'après l'annexe D) : passe du premier coup.
- 02:33 — Premier `run.sh start` : deux erreurs (ci-dessous), puis la page d'accueil répond.
