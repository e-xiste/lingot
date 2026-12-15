# Fil, livraison Symfony

## Pile

| Élément | Version |
|---|---|
| Symfony (framework, security, twig, messenger, http-client, runtime) | 8.2.1 |
| PHP | 8.5.13 (ZTS, dans l'image FrankenPHP) |
| Serveur | FrankenPHP 1.14.1 (Caddy 2.11.9), mode worker, 8 workers |
| Base | PostgreSQL 18 (`postgres:18-alpine`) |
| Accès aux données | Doctrine DBAL 4.6.0 (DoctrineBundle 3.4.2), sans ORM ; SQL écrit à la main |
| Gabarits | Twig 3.31.1 |

## Prérequis

- Linux, `bash`, Docker. Rien d'autre sur l'hôte : PHP, Composer et les extensions sont dans l'image.
- Accès réseau au premier lancement seulement : images `dunglas/frankenphp:php8.5-bookworm` et `postgres:18-alpine`, paquets Composer. La construction de l'image prend 1 à 2 minutes la première fois.
- Ports : `PORT` pour l'application (8080 par défaut) ; PostgreSQL écoute sur `127.0.0.1:5440` (`PG_PORT` pour changer). Les deux conteneurs sont en réseau hôte, donc `MAIL_URL` peut viser `127.0.0.1`.

## Commandes

```sh
./run.sh import <dossier>   # construit l'image, démarre la base si besoin, vide tout, charge les CSV
PORT=8080 MAIL_URL=http://127.0.0.1:8099/mail MAIL_KEY=... ./run.sh start   # premier plan
./run.sh build              # reconstruit l'image après une modification du code
./run.sh stop-db            # arrête la base (les données restent dans le volume)
```

- `start` démarre la base si elle ne tourne pas, puis l'application au premier plan (Ctrl-C ou `docker stop jumeau-fil-app` l'arrête). La base reste démarrée après l'arrêt de l'application.
- Variables lues : `PORT`, `MAIL_URL` (défaut `http://127.0.0.1:8099/mail`), `MAIL_KEY`, `WORKERS` (défaut 8).
- Conteneurs : `jumeau-fil-app`, `jumeau-fil-pg` ; volumes : `jumeau-fil-pg-data` (données), `jumeau-fil-pg-socket` (socket Unix partagé), `jumeau-fil-app-sessions` (sessions).
- Secrets : `run.sh` crée au premier usage `.data/app_secret` et `.data/pg_password` (hors git).

## Choix

**Données.** Tables `users`, `posts`, `follows`, `likes`, `notifications`, `api_tokens` (`app/sql/schema.sql`). Les compteurs (messages, abonnés, abonnements, « j'aime », réponses) sont stockés dans les lignes et mis à jour dans la même transaction que l'action, seulement si un `INSERT … ON CONFLICT DO NOTHING` ou un `DELETE` a vraiment changé une ligne : N demandes identiques simultanées ajoutent 1, N comptes ajoutent N. Le nombre de notifications non lues est compté à la lecture (index partiel). Suppression d'un message : ses « j'aime » et les notifications qui le citent sont supprimés, ses réponses passent à `reply_to = NULL, reply_to_deleted = true`.

**Fil.** Calculé à la lecture : un parcours d'index par compte suivi (`posts (author_id, created_at, id)`, index seul), fusion des 21 premiers, puis lecture de ces messages. Publier coûte la même chose quel que soit le nombre d'abonnés (compte à 50 000 abonnés compris) et le message est dans tous les fils dès la réponse. Pas de limite à 200 messages passés. Pagination par curseur (date, identifiant), opaque (base64).

**Requêtes préparées.** DBAL désactive par défaut les requêtes préparées de `pdo_pgsql` : chaque requête était analysée et planifiée à chaque appel, et la planification coûtait plus que l'exécution. L'option est remise et `App\Db\Sql` garde chaque requête préparée pour la vie du worker. Toutes les valeurs passent en paramètres liés.

**Fil en direct.** `live.js` (25 lignes) interroge `/feed/live` toutes les 2 secondes et insère en tête les messages absents, rendus par le même gabarit que la page (boutons compris). Le champ `post-body` n'est pas touché. Sans JavaScript, tout le reste fonctionne. Choix contre Mercure : pas de hub ni de jetons JWT à gérer pour un besoin de 5 secondes.

**E-mail de bienvenue.** Symfony Messenger, transport Doctrine (table `messenger_messages`, LISTEN/NOTIFY). Le message est écrit dans la même transaction que le compte : il survit à un redémarrage. Un processus `messenger:consume` tourne dans le conteneur à côté de FrankenPHP. Délai de 5 s par envoi ; tout statut hors 2xx, refus ou dépassement est repris toutes les 10 s, 2 000 fois (environ 5 h 30), puis le message passe dans la file `failed`. Un message en cours d'envoi lors d'un arrêt brutal est repris après 30 s (`redeliver_timeout`). L'import n'envoie rien.

**Sécurité.** Composant Security : formulaire de connexion (`form_login`), session ; API par jeton `Authorization: Bearer` (`access_token`, sans session). Jetons d'API : 32 octets aléatoires, seule leur empreinte SHA-256 est stockée, affichés une fois. CSRF : chaque POST de formulaire (connexion et déconnexion comprises) doit porter le jeton de session de la page, ou venir du même site d'après `Origin` (ou `Sec-Fetch-Site: same-origin` sans `Origin`) ; sinon 403, avant toute action. Cookie de session `HttpOnly`, `SameSite=Lax`. Twig échappe toute sortie. Refus d'agir au nom d'un autre : chaque écriture prend le compte de la session ou du jeton, jamais un identifiant venu du client.

**Mots de passe.** À l'inscription : `auto` de Symfony, soit bcrypt coût 13 (≈ 0,4 s). **À l'import : argon2id au coût minimal (8 Kio, 1 passe, ≈ 20 µs)**, pour que l'import du grand jeu ne passe pas 11 heures en hachage (bcrypt 13) ni 25 s (bcrypt 4 sur 4 cœurs). À la première connexion d'un compte importé, Symfony constate que le hachage est sous le coût de production et le refait en bcrypt 13 (`PasswordUpgraderInterface`).

**Sessions.** Fichiers, dans un volume, par un gestionnaire sans verrou (`App\Session\FileSessionHandler`) : celui de PHP verrouille la session pendant toute la requête et sérialise les requêtes parallèles d'un même utilisateur. Écriture atomique (fichier temporaire puis `rename`). L'import les efface.

**Import.** Les quatre fichiers sont envoyés en parallèle (quatre processus) à PostgreSQL par `COPY … (FORMAT csv)` ; seul `users.csv` passe par PHP pour le hachage. Compteurs calculés en SQL, index construits ensuite en parallèle, puis `VACUUM ANALYZE`. Base en `wal_level=minimal` : le chargement n'écrit pas de WAL. Les identifiants des fichiers sont gardés, les séquences repartent après le plus grand.

**Production.** `APP_ENV=prod`, `.env.local.php` compilé, cache Symfony préchauffé dans l'image, OPcache sans vérification des dates, autoloader en classmap, workers FrankenPHP (redémarrés toutes les 20 000 requêtes au lieu de 500), base atteinte par socket Unix. Aucune limite de débit.

## Mesures relevées sur la machine de développement (4 cœurs, outil `oha`, 64 connexions, grand jeu)

Indicatives : l'outil de charge, l'application et la base partagent les mêmes 4 cœurs.

| Mesure | Résultat |
|---|---|
| Import du grand jeu | 10,1 s dans la commande ; 11,7 s pour `./run.sh import` (image déjà construite, base démarrée) |
| Démarrage à froid de l'application (base démarrée) | 0,64 s jusqu'à la première page servie |
| `/` (fil, 20 messages) | 1 480 req/s, p50 43 ms, p99 58 ms |
| `/u/{handle}` | 1 850 req/s, p99 56 ms |
| `/p/{id}` | 2 240 req/s, p99 37 ms |
| `POST /api/posts`, un compte ordinaire | 1 130 req/s, p99 80 ms |
| Publier depuis le compte à 50 000 abonnés (8 connexions) pendant 32 connexions de publication ordinaire | aucun échec, p99 38 ms ; ordinaire p99 55 ms |
| Mémoire | application 80 Mio au repos, 150 Mio en charge ; PostgreSQL ≈ 500 Mio |

À 64 connexions et à saturation, la latence suit le débit : l'objectif de 20 ms au 99ᵉ centile n'est pas atteint sur cette machine.

## Écarts connus et limites

- Fil en direct par interrogation toutes les 2 s, pas par connexion permanente.
- Un formulaire refusé répond avec le statut 422 et la page qui contient `form-error`.
- Supprimer le message d'un autre : 403 sur les pages, 404 `not_found` dans l'API (le cahier admet les deux). Suivre son propre compte par une requête forgée : 403 ; par l'API : 400 `invalid`.
- `GET /logout` répond 405 : la déconnexion passe par le bouton (POST).
- Une adresse e-mail de plus de 254 caractères est refusée.
- Un curseur mal formé donne 400 aussi sur les pages HTML.
- Un compte importé garde un hachage faible jusqu'à sa première connexion.
- Les e-mails en échec plus de 5 h 30 vont dans la file `failed` (`bin/console messenger:failed:retry` pour les relancer).

## Vérifié et non vérifié

Vérifié par HTTP (script Python, plusieurs comptes, petit jeu) : F1 à F5 et F7 à F11, chaque refus de sécurité du cahier (anonyme, requête forgée sans jeton ou d'une autre origine, message d'un autre, curseur, limites), compteurs exacts sous requêtes simultanées. F6 vérifié dans Chrome sans interface (protocole DevTools) : message d'un compte suivi en 0,6 s, message de soi depuis ailleurs en 1,9 s, brouillon conservé. E-mail : service en 503, puis muet, application redémarrée pendant la panne, service revenu, e-mails reçus une seule fois en moins de 15 s. `run.sh import` puis `run.sh start` depuis un clone propre, volumes et image supprimés.

Non vérifié : HTTPS ; le comportement sur une machine sans cache Docker (construction complète de l'image) ; une panne du service d'e-mail de plus de 10 minutes.
