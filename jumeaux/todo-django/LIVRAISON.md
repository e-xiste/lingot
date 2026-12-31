# Livraison : Todo en Django

## Prérequis

- Linux x86-64, Docker (image `postgres:18-alpine`), un accès à PyPI au premier lancement.
- [uv](https://docs.astral.sh/uv/), qui installe Python 3.14.11 dans `.data/python`. Sans uv, un `python3` ≥ 3.12 muni de `venv` suffit.

Le premier lancement crée `.venv/`, les secrets (`.data/env`, lisible par vous seul), le conteneur et le volume `jumeau-todo-django-<empreinte du dossier>`. Rien n'est à préparer à la main.

## Commandes

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide la base et charge les six CSV de l'annexe C |
| `./run.sh start` | Sert l'application au premier plan |
| `./run.sh manage <…>` | Commande Django (`check --deploy`, `clearsessions`…) |
| `./run.sh stop-db` | Arrête PostgreSQL ; les données restent |
| `./run.sh destroy` | Supprime la base, ses données et l'environnement Python |

Variables de `start` : `PORT` (8080), `HOST` (127.0.0.1), `WEB_WORKERS` (nombre de cœurs), `WEB_THREADS` (2 par processus), `ALLOWED_HOSTS` (`localhost,127.0.0.1,[::1]`), `CSRF_TRUSTED_ORIGINS`, `HTTPS=1` derrière un mandataire TLS (cookies `Secure`, HSTS).

PostgreSQL continue de tourner après l'arrêt de l'application.

## Pile

Django 6.1.4, Python 3.14.11, PostgreSQL 18, psycopg 3.3.11 (binaire), granian 2.8.9 (WSGI), Jinja2 3.1.6, argon2-cffi 25.1.0. Versions et empreintes figées dans `requirements.txt`. Aucun JavaScript.

## Choix

- **Hachage** : Argon2id, 19 Mio, 2 passes, 1 fil (minimum recommandé par l'OWASP), le même à l'import et à l'inscription. Environ 7 s des 12 s d'import du grand jeu (1 000 comptes, 4 cœurs). Le réglage par défaut de Django prendrait 100 Mio par vérification.
- **Import** : une seule transaction. Index et contraintes sont retirés, les CSV passent tels quels à `COPY`, puis tout est reconstruit et vérifié. Un fichier fautif laisse la base d'avant intacte. Sessions et jetons d'API sont vidés aussi.
- **Tri des tâches** : une colonne calculée `due_rank` (jours depuis 1970, maximum sans échéance) évite les `NULL` ; le curseur est `(due_rank, id)` et descend dans l'index.
- **Lectures en SQL paramétré et préparé** (`todo/queries.py`), écritures par l'ORM. Session et utilisateur sont relus sans l'ORM (`todo/auth.py`) ; tout le reste de l'authentification est celui de `django.contrib`.
- **Base** jointe par une socket Unix, dans un conteneur sans réseau, avec un rôle non superutilisateur. Commits durables (`synchronous_commit` laissé actif).
- **Connexions** gardées sans vérification préalable : après un redémarrage de PostgreSQL, chaque fil (8 par défaut) rend une erreur 500 puis se reconnecte.
- **CSP** : `default-src 'none'`, feuille de style du site seulement.

## Interprétations du cahier

- Étranger à une liste : 404. Membre sans le droit requis : 403.
- Formulaire refusé : la page est réaffichée avec le statut 422. Filtre ou curseur mal formé : 400.
- Le tri par nom suit l'ordre alphabétique français (« Épicerie » avant « Travaux »), pas celui des octets.
- Les adresses e-mail sont comparées sans tenir compte de la casse et affichées telles que saisies.
- Titres, noms et étiquettes perdent leurs espaces de début et de fin. Un nom de liste est limité à 200 caractères (le cahier ne dit rien).
- Retirer une étiquette d'une tâche la laisse dans la liste, donc dans les filtres.
- `task-toggle` envoie l'état voulu : un double clic ne rouvre pas la tâche.
- Un import doit donner un seul propriétaire par liste et des adresses distinctes à la casse près ; sinon il est refusé.

## Écarts connus

Aucun écart au cahier connu. Absents, car non demandés : limite du nombre d'essais de connexion, liste et révocation des jetons d'API, purge automatique des sessions expirées (`./run.sh manage clearsessions`).
