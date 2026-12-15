# Réservations — livraison Symfony

Application du cahier des charges `docs/09-reservations-cahier-des-charges.md`, écrite avec Symfony.

## Prérequis

Sur la machine, avant le premier lancement :

- **Docker** (image `postgres:18-alpine`, tirée au besoin) ;
- **PHP ≥ 8.4 en ligne de commande et Composer 2**, pour installer `vendor/` (l'application elle-même tourne sur le PHP 8.6 embarqué dans FrankenPHP) ;
- `bash`, `curl`, `bc`, `sed` ;
- un accès réseau **au premier lancement seulement** : `run.sh` télécharge le binaire FrankenPHP 1.14.1 (179 Mo, depuis GitHub) dans `bin/` et lance `composer install`. Ensuite, plus rien ne sort de la machine.

Rien d'autre à installer : `run.sh` prépare tout ce qui manque (binaire, `vendor/`, secrets, cache de production, conteneur PostgreSQL, schéma).

## Commandes

```sh
./run.sh import <dossier>    # vide toutes les données, puis charge users.csv, services.csv, codes.csv, bookings.csv
./run.sh start               # démarre l'application au premier plan, tâche planifiée comprise
./run.sh stop                # (facultatif) supprime le conteneur PostgreSQL et son volume
```

Variables d'environnement :

| Variable | Défaut | Rôle |
|---|---|---|
| `PORT` | `8080` | Port HTTP de l'application |
| `TEST_TOKEN` | vide | Active les points `/_test/` (annexe C). Vide ou absente : ils répondent 404 |
| `DB_PORT` | `5440` | Port de PostgreSQL, sur `127.0.0.1` seulement |
| `PG_CONTAINER` | `jumeau-resa-pg` | Nom du conteneur PostgreSQL (son volume : `<nom>-data`) |
| `WORKERS` | 2 × cœurs | Nombre de workers PHP |

`./run.sh start` s'arrête par `Ctrl-C` ou `SIGTERM` (le serveur et la boucle de la tâche planifiée s'arrêtent ensemble). Le conteneur PostgreSQL reste en marche entre deux démarrages, pour que les données importées survivent ; `./run.sh stop` le supprime.

## La pile

| Élément | Version | Rôle |
|---|---|---|
| Symfony | 8.2.1 (`framework-bundle`, `twig-bundle`, `console`, `runtime`, `yaml`) | Noyau HTTP, routage par attributs, conteneur, gabarits |
| Twig | 3.x (voir `composer.lock`) | Pages rendues côté serveur, échappement automatique |
| Doctrine DBAL | 4.6.0 | Accès à la base, requêtes paramétrées. Pas d'ORM |
| PHP | 8.6.0 (embarqué dans FrankenPHP, ZTS, OPcache) | Exécution |
| FrankenPHP | 1.14.1 (Caddy 2.11), **mode worker** | Serveur HTTP ; le noyau Symfony reste chargé entre les requêtes |
| PostgreSQL | 18 (`postgres:18-alpine`) | Toutes les données, pièces jointes comprises |

Dépendances Composer directes : 7 (dont `symfony/flex`, greffon d'installation). Aucun JavaScript, aucune dépendance côté client.

## Choix de conception

**Tout l'état est dans PostgreSQL**, sauf l'horloge de test. Comptes, sessions, jetons d'API (hachés en SHA-256), jetons de réinitialisation (hachés), réservations, pièces jointes (`bytea`), boîte d'envoi. L'import n'a donc qu'un endroit à vider, et plusieurs processus voient le même état.

**DBAL sans ORM.** L'application est faite de listes paginées, d'agrégats et de transitions gardées : du SQL écrit à la main, paramétré, est plus court et plus rapide que des entités. Les instants sont stockés en secondes Unix (`bigint`) : tout est en UTC à la seconde, et les règles (quart d'heure, 09:00–18:00, 24 h, 60 jours) deviennent de l'arithmétique entière.

**Requêtes préparées gardées par worker** (`PreparedConnection`). En mode worker la connexion vit autant que le processus. Chaque texte SQL est préparé une fois côté serveur, puis réexécuté : PostgreSQL ne refait ni l'analyse ni, après quelques exécutions, le plan. C'est le gain le plus net mesuré (liste de 50 réservations : 2,4 ms → 1,1 ms par requête).

**Sessions et CSRF faits main, sans SecurityBundle.** Cookie `sid` `HttpOnly`, `SameSite=Lax`, dont seul le hachage est en base : une requête SQL par page authentifiée, fermeture de toutes les sessions d'un compte par un `DELETE`, aucune expiration liée à l'horloge de test. Le jeton CSRF de chaque formulaire est un HMAC (clé `APP_SECRET`) d'un cookie `csrf` aléatoire et de la session courante ; il est vérifié sur tous les `POST`, formulaires anonymes compris.

**Concurrence.** Toute création prend un verrou consultatif PostgreSQL sur le membre du personnel (`pg_advisory_xact_lock`), puis vérifie le chevauchement et insère dans la même transaction : sous N créations simultanées du même créneau, une seule passe. Le code de remise est consommé par un `UPDATE ... WHERE uses < max_uses RETURNING` atomique, annulé avec la transaction si le créneau est pris. Confirmer et annuler verrouillent la ligne (`FOR UPDATE`).

**Tâche planifiée.** Deux requêtes ensemblistes (`UPDATE ... RETURNING` chaîné à l'`INSERT` dans la boîte d'envoi), sous un verrou consultatif : deux exécutions simultanées ne doublent rien. `run.sh start` lance une boucle qui exécute `bin/console app:jobs:run --auto` toutes les 60 secondes ; l'option `--auto` ne fait rien quand l'horloge est fixée.

**Horloge de test** : un fichier (`var/clock`) écrit par renommage atomique et lu à chaque requête, donc vu aussitôt par tous les workers et par la tâche planifiée. Il est supprimé à chaque `start` (l'horloge démarre réelle).

**Index** : `(start_at, id)` pour les listes du personnel, `(client_id, start_at, id)` pour celles du client, `(status, start_at, id)` couvrant les montants pour le filtre d'état et le chiffre d'affaires (parcours d'index seul), index partiels pour les créneaux actifs d'un membre, les `pending` à expirer et les rappels à envoyer, trigrammes sur le nom des comptes pour la recherche. Pagination par curseur `(start, id)`, jamais par `OFFSET`.

**Recherche** : `ILIKE` avec `%`, `_` et `\` échappés. Trois chemins selon le terme : quelques clients (on part de leurs réservations), une prestation (parcours dans l'ordre, court), un nom fréquent (parcours dans l'ordre avec lecture du nom ligne à ligne). Aucun ne lit toute la table.

**Import** : `COPY` vers des tables de transit, puis index créés après le chargement et `VACUUM ANALYZE`. Les mots de passe sont hachés en bcrypt par `pgcrypto`, sur quatre sessions parallèles.

**Production** : `APP_ENV=prod`, `APP_DEBUG=0`, conteneur et gabarits compilés à l'installation (`cache:warmup`), autochargeur en classmap autoritaire, OPcache sans revalidation des fichiers, pas de `.env` lu à l'exécution (les variables viennent de `run.sh`), secrets générés dans `var/` (hors de git), réponses compressées (zstd, gzip) quand le client le demande, en-têtes `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`.

## Écarts connus et choix à signaler

1. **Coût du hachage à l'import.** Les mots de passe importés sont hachés en bcrypt de coût 4 (le minimum), pour que le grand jeu (20 042 comptes) s'importe en quelques secondes ; un coût de production (10) demanderait quatre à cinq minutes sur quatre cœurs (extrapolé du coût unitaire mesuré, 0,83 ms au coût 4). À la première connexion réussie, le hachage est refait au coût 10 (`password_needs_rehash`). Inscription et réinitialisation hachent directement au coût 10.
2. **Pas de contrainte d'exclusion en base** sur les créneaux. Le non-chevauchement est tenu par le verrou consultatif décrit plus haut. Une contrainte `EXCLUDE USING gist` le doublerait, mais sa construction coûtait 6 s sur les 13 de l'import du grand jeu ; je l'ai retirée.
3. **Formulaire refusé : réponse 200** avec l'élément `form-error` (le cahier des charges ne fixe pas le statut). Jeton CSRF absent ou faux : 403, avec `form-error`. Envoi de plus de 16 Mio : 413.
4. **Réservation ou pièce jointe d'un autre client : 404** (pages et API, code `not_found`), pour ne pas révéler son existence. Mauvais rôle : 403.
5. **Création d'un code de remise** : le code saisi doit déjà être en majuscules (`A-Z`, `0-9`, 3 à 20 caractères) ; une saisie en minuscules est refusée. La mise en majuscules ne vaut que pour le code saisi à la réservation, comme l'écrit la section 3.3. Un maximum d'utilisations de 0 est accepté (le code n'est alors jamais valable).
6. **Lien de réinitialisation** : toujours `http://localhost:8080/reset/<jeton>`, comme l'écrit la section 3.7, même quand `PORT` vaut autre chose.
7. **Cookie de session sans attribut `Secure`** : l'application est servie en HTTP sur la machine de test.
8. **`./run.sh import` pendant que l'application tourne** fonctionne (vérifié), mais les sessions et jetons sont vidés, comme demandé.
9. **Recherche et accents** : `é` et `e` sont distincts ; la casse est ignorée (y compris, par `ILIKE`, pour les lettres accentuées quand la collation de la base le permet).
10. **Nom de fichier téléversé** : gardé tel qu'il est envoyé, séparateurs `/` et `\` compris (`../../x.pdf` s'affiche `../../x.pdf`). Ce n'est qu'un libellé : le contenu est en base, rien n'est écrit sur disque sous ce nom. L'en-tête `Content-Disposition` du téléchargement ne propose, lui, que le dernier segment du nom, sans `..` ni point initial (`../../etc/passwd.pdf` donne `filename=passwd.pdf` ; un nom sans segment utilisable donne `fichier`).
11. **Chemins d'URL non normalisés** : `/static/app.css` n'est servie que pour cette URL exacte. `/x/../static/app.css`, `/static/./app.css`, `/static//app.css` répondent 404, comme toute URL à `..` ; `/index.php` et `/index.php/...` répondent 404.

## Ce qui a été vérifié, et comment

Par des scripts qui jouent le rôle d'un client HTTP (cookies, champs cachés, envois `multipart`), sur un petit jeu fabriqué d'après l'annexe D (20 comptes, 6 prestations, 4 codes, 200 réservations) et sur un grand jeu (20 042 comptes, 200 000 réservations) : voir `journal.md` pour le détail et les mesures.

## Ce qui n'a pas été vérifié

- Aucun navigateur réel n'a été utilisé : les pages ont été lues par expressions régulières sur le HTML.
- Les jeux de données officiels : je n'ai eu que ceux que j'ai fabriqués d'après l'annexe D.
- Un premier lancement sans cache Composer ni réseau rapide (le téléchargement de 179 Mo domine alors le premier démarrage).
- Une machine où le port `DB_PORT` (5440) serait déjà pris : il faut alors le changer par la variable.
