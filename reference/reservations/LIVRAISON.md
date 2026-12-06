# Réservations en Lingot : livraison

## Prérequis

- Le binaire `lingot` dans le `PATH` (ou son chemin dans la variable `LINGOT`), avec les suites du
  premier jet (6 décembre 2026).
- `sh`, `sed`, `cp` pour `run.sh import`. Rien d'autre à installer.

## Commandes

- `./run.sh import <dossier>` : supprime `data/`, transforme `users.csv` en `auth_user.csv`
  (comptes intégrés) et `profiles.csv` (nom et rôle), copie les trois autres fichiers tels quels,
  puis lance `lingot import`.
- `TEST_TOKEN=<secret> ./run.sh start` : `lingot serve app` sur le port 8080, planificateur compris.
  Sans `TEST_TOKEN`, les points `/_test/` répondent 404.

## Choix

- Le compte est `auth_user` ; `profiles` porte le nom et le rôle. Les réservations désignent
  leurs client et membre du personnel par l'identifiant du compte.
- Le nombre d'utilisations d'un code est compté sur les réservations qui le citent.
- `GET /api/bookings` joint deux vues par `or` : le personnel lit tout (`api_bookings_all`, parcours
  déclaré), un client lit les siennes par son index (`api_bookings_mine`).
- `max_rows_read = 2000000` reste nécessaire à la recherche du personnel (`staff_bookings` et
  `api_bookings_all` avec `q`) : un terme que rien ne contient lit les 200 000 réservations du grand
  jeu et leurs lignes jointes, au-delà des 200 000 lignes du budget par défaut.
- Créneaux : la prestation est jointe par le paramètre (`join services s on s.id = :service_id`).
  Le taux d'occupation est un total par ligne du planning.
- Un jour, un membre du personnel ou une date de période mal écrits rendent la page avec
  `form-error` (`else '<code>'` sur les paramètres de `/services/{id}/slots` et `/admin/stats`).

## Écarts connus au cahier des charges (manques de Lingot v0)

- `GET /_test/outbox` rend `{"rows": [...], "next_cursor": null}` : une vue à `limit` porte toujours
  `next_cursor`, que l'annexe C ne prévoit pas.
- `POST /api/bookings` par le personnel avec un champ inconnu répond 400 `invalid` et non 403 : la
  règle est jugée après la validation des paramètres.
- Le jeu de caractères d'un code de remise n'est vérifié qu'en partie.
