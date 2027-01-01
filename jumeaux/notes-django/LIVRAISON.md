# Notes en Django : livraison

## Prérequis

- Linux, Docker (image `postgres:18-alpine`, téléchargée si elle manque), `bash`, `cmp`, `od`.
- `uv` (qui installe Python 3.14 au besoin), ou à défaut `python3` 3.12 ou plus avec `venv`.
- Accès à PyPI au premier lancement seulement. Aucun service en ligne à l'exécution.

## Commandes

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Prépare Python et la base s'ils manquent, vide tout, charge les CSV de l'annexe C |
| `./run.sh start` | Prépare de même, applique les migrations manquantes, sert au premier plan sur `PORT` (8080) |

Variables facultatives : `HOST` (0.0.0.0), `WORKERS` (4 processus), `THREADS` (2 fils par processus), `PGPORT` (5440), `DB_CONTAINER` (`jumeau-notes-django-db`, aussi le nom du volume), `ALLOWED_HOSTS`, `SECURE_COOKIES=1` derrière du HTTPS. Avec `PGHOST`, `PGUSER`, `PGPASSWORD`, `PGDATABASE`, l'application emploie un PostgreSQL 18 existant ; sa base doit être créée avec `LOCALE_PROVIDER builtin BUILTIN_LOCALE 'C.UTF-8'`.

`var/` (hors de git) contient l'environnement Python, le mot de passe de la base et `SECRET_KEY`. Le conteneur PostgreSQL reste en marche après l'arrêt de l'application ; `docker rm -f jumeau-notes-django-db && docker volume rm jumeau-notes-django-db` efface tout.

## Pile

Python 3.14, Django 6.1.4, PostgreSQL 18, psycopg 3.3.11, Granian 3.0.0 (serveur WSGI), Jinja2 3.1.6, orjson 3.13.0, argon2-cffi 25.1.0. Versions et empreintes figées dans `app/requirements.txt`.

## Choix

- **Mots de passe.** Inscription : Argon2id aux réglages de Django (100 Mio, 2 passes, 8 voies). **Import : PBKDF2-SHA256 à 1 000 itérations**, sel propre à chaque compte, soit moins de 1 ms par compte ; c'est bien moins que le million d'itérations de Django par défaut. Chaque compte importé est rehaché en Argon2id à sa première connexion réussie.
- **Base.** Conteneur sur le réseau de l'hôte, à l'écoute de 127.0.0.1 seulement. Locale `C.UTF-8` intégrée : tri par point de code et `lower()` Unicode simple, comme le cahier.
- **Lectures** en SQL préparé (`queries.py`), à plan générique ; **écritures** par l'ORM (`services.py`), sauf la modification d'une note, faite en une instruction conditionnée par la version.
- **Compteurs** tenus dans la transaction de l'écriture, sous le verrou de la ligne du carnet ou de la note.
- **Versions.** La courante est dans `notes`, les dépassées dans `note_versions`.
- **Recherche.** Les notes d'un petit carnet sont lues directement. À partir de 2 000 notes, un carnet entre dans des index partiels (trigrammes, récence, mots-clés) : la recherche lit d'abord ses notes les plus récentes, puis l'index de trigrammes si elles ne suffisent pas. Un carnet n'en ressort pas s'il rétrécit.
- **Pièces jointes** en base (`bytea`), donc atomiques avec la note.
- **CSRF** par le jeton de Django. Sessions et jetons d'API : la base ne garde que leur SHA-256. Session de 30 jours.
- **Import** en une transaction : un échec laisse les données précédentes.

## Écarts et interprétations

- Adresse e-mail : un seul `@` admis ; 500 caractères au plus pour l'adresse, que le cahier ne borne pas.
- Le caractère NUL est refusé dans tout texte, et les caractères de contrôle dans un nom de fichier.
- Formulaire refusé : statut 422 (409 pour une modification concurrente) avec `form-error`. Curseur invalide sur une page : 400.
- API : `pinned=false` est accepté (pas de filtre), une autre valeur que `true` ou `false` est `invalid` ; un `keyword` vide aussi.
- Un envoi de plus de 50 Mio est refusé en 413 sans être lu ; la connexion peut être coupée avant la réponse.
- Recherche dans un grand carnet dont **tous** les mots ont 2 caractères et sont absents ou très rares : les trigrammes ne servent pas, tout le carnet est lu (environ 0,5 s pour 200 000 notes).
- La page des membres n'est pas paginée (le cahier ne le prévoit pas) : 5,5 Mo de HTML, 127 Ko compressés, pour l'`owner` d'un carnet de 5 000 membres.
- L'objectif de latence à 64 connexions n'est pas atteint sur la machine d'essai partagée, à saturation (mesures dans `journal.md`).
