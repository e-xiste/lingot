# Journal : Fil en Symfony (agent B)

Début : 2026-12-15 16:35 (UTC du serveur).

## Étapes

- 16:35 Lecture complète du cahier `docs/11-fil-cahier-des-charges.md`.
- 16:40 Outils présents : PHP 8.5.13 (CLI hôte), Composer 2.11.4, Docker ; pas de FrankenPHP sur l'hôte. Dernière Symfony stable vérifiée par `composer show -a` : 8.2.1. Image `dunglas/frankenphp:php8.5-bookworm` tirée (FrankenPHP 1.14.1, PHP 8.5.13 ZTS, Caddy 2.11.9) ; il lui manque pdo_pgsql, pgsql, apcu, intl : image dérivée à construire.
- 16:42 `composer create-project symfony/skeleton:8.2.*`.
- 16:49 Code écrit (config, sécurité, domaine, contrôleurs, gabarits, import, Docker, run.sh). Premier build.
