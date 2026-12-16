# Livraison : Notes en Symfony (agent B)

## Pile

| Élément | Version |
|---|---|
| PHP | 8.5.13 (ZTS, image `dunglas/frankenphp:php8.5-bookworm`) |
| Symfony | 8.2 (framework-bundle 8.2.2, twig-bundle 8.2.1, runtime 8.2.1, password-hasher 8.2.0, console 8.2.2) |
| Doctrine DBAL | 4.6.0 (sans ORM) |
| Serveur | FrankenPHP 1.14.1 (Caddy 2.11.9) en mode worker, 16 workers |
| Base | PostgreSQL 18 (`postgres:18-alpine`), extensions `pg_trgm` et `pg_stat_statements` |

Dépendances Composer : 9 directes, 39 en tout ; `vendor/` : 19 Mio.

## Prérequis

Docker seulement (le moteur doit pouvoir lancer des conteneurs en réseau `host`). PHP et Composer ne sont pas nécessaires sur l'hôte : l'image de l'application les embarque. La première construction de l'image télécharge les paquets Composer et l'extension `pdo_pgsql` (accès réseau nécessaire une fois).

## Commandes

```sh
./run.sh import <dossier>   # vide tout (base, sessions, jetons, fichiers joints) puis charge les CSV de l'annexe C
PORT=8080 ./run.sh start    # au premier plan ; PORT vaut 8080 par défaut
./run.sh stop               # en plus : arrête et supprime les deux conteneurs (les volumes restent)
```

- Conteneurs : `jumeau-notes-db` (PostgreSQL, écoute 127.0.0.1:5440, variable `NOTES_DB_PORT`) et `jumeau-notes-app` (FrankenPHP). Volumes : `jumeau-notes-pgdata` (base) et `jumeau-notes-files` (pièces jointes). Image : `jumeau-notes-app:latest`.
- `start` démarre la base si elle ne tourne pas, crée le schéma si la base est vide, reconstruit l'image seulement si un fichier source a changé (somme de contrôle en étiquette), puis lance FrankenPHP. Démarrage à froid mesuré (base déjà lancée, image à jour) : 0,85 s jusqu'à la première réponse.
- Secrets : `data/secret.env` (mot de passe de la base, `APP_SECRET`), créé au premier lancement, hors de git.
- Variables facultatives : `WORKERS` (16), `NOTES_DB_PORT` (5440).

## Choix

- **Production** : `APP_ENV=prod`, `APP_DEBUG=0`, cache Symfony chauffé à la construction de l'image, `composer dump-env prod`, chargeur de classes autoritaire, opcache sans vérification des horodatages, préchargement opcache, kernel gardé en mémoire par les workers FrankenPHP.
- **Sans ORM ni Form ni SecurityBundle** : SQL écrit à la main et paramétré (DBAL), formulaires écrits en Twig. Les requêtes de lecture des chemins chauds sont des instructions préparées côté serveur, gardées par chaque worker : PostgreSQL ne les planifie qu'une fois (la planification coûtait autant que l'exécution).
- **Sessions** : table PostgreSQL ; cookie `sid` aléatoire (32 octets), `HttpOnly`, `SameSite=Lax`, la base n'en garde que le SHA-256. Une requête indexée rend l'utilisateur et son jeton CSRF. Pas de verrou de fichier de session : un même compte peut envoyer des requêtes en parallèle.
- **CSRF** : tout POST de page doit porter le jeton de la session (`_csrf`), et tout POST (connexion et inscription comprises) est refusé si `Origin` ne correspond pas à l'hôte ou si `Sec-Fetch-Site` vaut autre chose que `same-origin`/`none`.
- **API** : jetons aléatoires, seul leur SHA-256 est gardé ; chaque clic sur `create-token` en crée un nouveau.
- **Mots de passe** : composant symfony/password-hasher, réglage de production de Symfony (bcrypt, coût 13) pour l'inscription.
- **Coût de hachage à l'import** : les mots de passe de `users.csv` sont hachés en **bcrypt de coût 4** (le minimum de bcrypt, environ 1 ms par mot de passe), en parallèle sur tous les cœurs. À la première connexion réussie d'un compte importé, le hachage est refait au coût 13 (`needsRehash`, comme le PasswordUpgrader de Symfony) ; cette première connexion coûte donc un hachage de plus (environ 0,3 s).
- **Locale de la base** : fournisseur `builtin` `C.UTF-8` : `lower()` fait la conversion Unicode simple et le tri suit l'ordre des points de code (3.1). Côté PHP : `mb_convert_case(MB_CASE_LOWER_SIMPLE)`.
- **Versions** : la version courante est dans `notes`, les anciennes dans `note_versions`. Modification : `SELECT … FOR UPDATE` de la note, comparaison du numéro, écriture ; N modifications simultanées sur la même version : une seule réussit, les autres rendent `form-error` (409) ou l'erreur API `conflict`.
- **Compteurs exacts** : `notebooks.note_count` et `notebook_keywords.count` mis à jour dans la transaction de l'action (verrou de ligne), en fin de transaction pour tenir le verrou le moins longtemps. Les lignes de mots-clés à 0 restent et sont filtrées.
- **Listes** : pagination par clé (keyset) ; curseur opaque signé HMAC et lié au type de liste : un curseur forgé répond 400 `invalid` (page : 400 avec `form-error`).
- **Index** : liste d'un carnet `(notebook_id, pinned, updated_at, id)` ; filtre par mot-clé sur `note_keywords` qui recopie `pinned` et `updated_at` de la note (une plage d'index) ; rappels en index partiel lu en `LATERAL` par carnet ; recherche en index GIN `pg_trgm` sur `lower(title || '\n' || body)`.
- **Recherche** : une branche SQL par carnet de plus de 2 000 notes (identifiant écrit en clair pour que PostgreSQL utilise les statistiques de ce carnet), une branche pour les petits carnets. Un mot sans trois lettres ou chiffres consécutifs est cherché par `strpos()` (l'index trigramme ne l'aide pas). `_`, `%` et `\` sont échappés dans `LIKE`.
- **Pièces jointes** : un fichier par pièce dans le volume `jumeau-notes-files`, nommé par son identifiant ; téléchargement en `application/octet-stream`, `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff`, sans compression. PHP accepte jusqu'à 8 Mio par requête : de 2 Mio + 1 octet à 8 Mio, `form-error` ; au-delà, 413.
- **Import** : `COPY` de PostgreSQL pour les CSV (le format de l'annexe C est celui de `COPY … CSV HEADER`), clés et index créés après le chargement, l'index trigramme construit dans une seconde session pendant le reste, puis clés étrangères, séquences et `VACUUM ANALYZE`. Corps vide : `FORCE_NOT_NULL (body)`.
- **Texte des notes** : rendu échappé tel quel dans un élément `white-space: pre-wrap` (`note-body`, `version-body`) : le texte de l'élément est exactement le texte enregistré, sauts de ligne compris (correction du tour 1 ; avant : `nl2br`).
- **Codes HTTP des pages** : formulaire refusé 422 (conflit de version 409) avec la page et `form-error` ; carnet ou note d'un autre : 404 ; rôle insuffisant : 403 ; visiteur anonyme : redirection 302/303 vers `/login`.

## Mesures relevées (machine de développement, 4 cœurs, grand jeu généré d'après l'annexe C)

- Import du grand jeu (50 000 comptes, 100 000 carnets, 300 000 adhésions, 1 000 000 de notes de 400 caractères en moyenne, 1 500 000 mots-clés) : **68 à 72 s**, dont 40 s pour l'index trigramme.
- Charge (oha, 64 connexions, 10 s, compte membre du carnet à 200 000 notes, gzip) :

| Page | req/s | p50 | p99 |
|---|---|---|---|
| `/` | 2 872 | 22 ms | 44 ms |
| `/notebooks/1` (200 000 notes) | 933 | 67 ms | 111 ms |
| `/notes/{id}` | 2 389 | 26 ms | 47 ms |
| `/search?q=jardin oiseaux` | 710 | 91 ms | 116 ms |
| `/reminders` | 931 | 69 ms | 85 ms |
| `PATCH /api/notes/{id}` (même note) | 481 | 108 ms | 463 ms |

- Mémoire au repos après charge : application 97 Mio, PostgreSQL 2,1 Gio (dont `shared_buffers` de 2 Gio).

## Écarts connus et limites

- Recherche d'un mot rare de moins de 3 lettres (ou sans 3 lettres consécutives, comme `a-b`) dans le carnet à 200 000 notes : environ 0,6 s, car aucun index ne sert ; les autres recherches sont de l'ordre de 5 à 30 ms à vide.
- La page des membres du carnet à 5 000 membres n'est pas paginée (le cahier le demande ainsi) : environ 1 Mio de HTML non compressé.
- Des créations simultanées dans un même carnet se sérialisent sur la ligne du carnet (compteur exact) : environ 420 créations/s sur un seul carnet.
- `POST /api/notebooks/{id}/notes` : `body` est facultatif (vide par défaut) ; `title` est obligatoire.
- La première connexion d'un compte importé rehache le mot de passe au coût 13 (voir plus haut).
- Non fait : rien de connu dans le périmètre du cahier.
