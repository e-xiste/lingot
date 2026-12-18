# Atlas : livraison Symfony (agent B)

## Prérequis

- Docker (rien d'autre sur l'hôte : PHP et Composer tournent dans l'image). Accès réseau au premier `build` (image de base `dunglas/frankenphp:php8.5-bookworm`, extensions `pdo_pgsql` et `apcu`, paquets Composer). L'image `postgres:18-alpine` doit être présente ou téléchargeable.
- Ports : l'application écoute sur `PORT` (8080 par défaut) ; PostgreSQL écoute sur `127.0.0.1:5440` (variable `ATLAS_PGPORT` pour en changer). Les deux conteneurs sont sur le réseau de l'hôte ; l'application parle à PostgreSQL par socket Unix (volume partagé).

## Commandes

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | démarre PostgreSQL si besoin (conteneur `jumeau-atlas-pg`, volume `jumeau-atlas-pgdata`), vide toutes les données (pays, villes, propositions, caches) et charge `countries.csv` et `cities.csv` ; construit l'image si elle manque |
| `./run.sh start` | démarre l'application au premier plan (conteneur `jumeau-atlas-app`), port `PORT` ; construit l'image si elle manque |
| `./run.sh build` | (re)construit l'image `jumeau-atlas-app` |
| `./run.sh stop` | arrête et supprime les deux conteneurs (les données restent dans le volume) |

Un import peut se faire application lancée : elle voit le changement de version à la requête suivante (pendant l'import lui-même, les pages répondent 500).

## Pile

- Symfony 8.2.2 (framework-bundle, twig-bundle, runtime, dotenv, yaml, console), PHP 8.5.13, Doctrine DBAL 4.6 (sans ORM).
- FrankenPHP 1.14.1 (Caddy 2.11.9) en mode worker, 16 workers, `APP_ENV=prod`, OPcache avec préchargement et sans revalidation, APCu.
- PostgreSQL 18.7 (`postgres:18-alpine`), locale `builtin` `C.UTF-8`.
- JavaScript : un fichier écrit à la main (`app/public/assets/app.js`, 13 Kio, 3,4 Kio compressé), aucune bibliothèque. CSS : un fichier (`app.css`, 2,9 Kio compressé). Aucune police, aucune image.

## Choix

- **Minuscules et ordre alphabétique** : la locale `builtin` `C.UTF-8` de PostgreSQL fait exactement la règle 3.1 (`lower()` en conversion simple caractère par caractère, accents gardés ; tri par point de code). Le nom en minuscules est calculé à l'import.
- **Villes en lecture seule** : l'import précalcule le rang de chaque ville dans les quatre tris, globalement et par pays (fenêtres SQL), et les comptes par pays. Une page de `/cities` sans `q`, même la dernière d'un million, est une lecture d'intervalle sur un index ; le nombre exact est lu en mémoire.
- **Recherche `q`** : index trigrammes (`pg_trgm`) sur le nom en minuscules ; PostgreSQL choisit entre l'index trigrammes et le parcours dans l'ordre du tri. Les comptes sont mis en cache (table `count_cache`, vidée par l'import) et les pages de résultats en APCu, avec la version des données dans la clé.
- **Suggestions** : table des 10 villes les plus peuplées pour chaque préfixe de 1 à 3 caractères, calculée à l'import ; au-delà, index B-tree sur le nom en minuscules ; résultats gardés en APCu.
- **Requêtes** : toutes paramétrées. Les requêtes à forme fixe sont préparées une fois par worker et gardées (plan générique) ; les requêtes `LIKE` sont planifiées sur mesure.
- **Version des données** : l'import écrit un numéro dans un fichier du volume partagé ; l'application le relit à chaque requête et recharge la liste des pays quand il change.
- **Propositions** : identité du navigateur dans un cookie `atlas_owner` (aléatoire, `HttpOnly`, `SameSite=Lax`, 400 jours, le maximum accepté par Chrome), posé à la première visite d'une page de ville ; la base ne garde que son empreinte SHA-256. Retrait : `DELETE … WHERE owner = empreinte`, sinon 403.
- **CSRF** : jeton = HMAC(secret de l'image, identité du navigateur), dans chaque formulaire qui écrit, **et** refus si `Sec-Fetch-Site` vaut autre chose que `same-origin`/`none` ou si `Origin` n'est pas le site. Le formulaire du thème (qui n'écrit qu'un cookie) n'a que la vérification d'origine.
- **Notification après proposition** : cookie de courte durée posé avec la redirection 303, effacé à l'affichage (pas de session PHP).
- **Sans JavaScript** : le script, chargé dans `<head>`, pose la classe `js` sur `<html>` avant le rendu ; la CSS cache le bouton du tiroir, le bouton d'export et `theme-submit` selon cette classe. Sans JS : navigation visible à toute largeur, liste de liens d'export, onglets en liens `?tab=`, page de confirmation du retrait, formulaire du thème.
- **Composants** : `dialog` natif avec `showModal()` plus piège de Tab explicite ; accordéon en `details`/`summary` ; infobulle en CSS (`:hover`, `:focus-within`) plus Échap en JS ; graphique SVG rendu par Twig, avec `role="img"`, un titre et le tableau des mêmes données.
- **En-têtes** : `Content-Security-Policy` sans `unsafe-inline` (ni script ni style en ligne), `X-Content-Type-Options`, `Referrer-Policy`, `X-Frame-Options`. Ressources statiques sous `/assets/` avec cache d'un an ; compression zstd/gzip par Caddy.

## Codes de réponse retenus (le cahier ne les fixe pas)

- `/cities` avec un paramètre refusé : 400 avec la page, `form-error` et zéro ligne (`result-count` à 0).
- Proposition refusée par la validation : 422 avec la page de la ville, onglet propositions, `form-error`, valeurs saisies gardées.
- Requête d'écriture sans jeton valable, d'une autre origine, ou retrait par un autre navigateur : 403 (page « Action refusée » avec `form-error`). Proposition inexistante : 404.
- `?tab=` inconnu : onglet aperçu. Export avec paramètre refusé : 400 `{"error":{"code":"invalid"}}`.

## Vérifié

Voir `journal.md` : essais au navigateur (Chrome sans tête piloté par Playwright, avec et sans JavaScript), axe-core sur chaque page en thème clair et sombre, 375 px, poids, CSRF, retrait refusé, paramètres invalides, import du grand jeu (19,5 s), mesures de débit.

## Non fait, limites connues

- Le p99 < 20 ms à 64 connexions n'est pas atteint sur la machine de développement (4 cœurs partagés) : 30 à 60 ms selon la page (voir `journal.md`).
- Une recherche `q` jamais vue sur le grand jeu coûte 40 à 60 ms la première fois (compte exact sur l'index trigrammes) ; ensuite elle sort du cache. Les pages lointaines d'une recherche `q` très fréquente (ex. `q=an&page=2000`) parcourent les résultats précédents (~50 ms la première fois).
- Toutes les propositions d'une ville sont sur sa page, comme demandé : une ville qui en reçoit des milliers a une page lourde.
- Les messages d'erreur sont en français, l'interface aussi ; pas de traduction.
