# Réservations en Lingot : livraison

## Prérequis

- Le binaire `lingot` (par défaut `../../essais/bin/lingot-2ccf7e4`, ou la variable `LINGOT`).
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
- `GET /api/bookings` lit la table dans l'ordre du tri et filtre par propriétaire ou rôle,
  d'où `max_rows_read = 2000000`.

## Écarts connus au cahier des charges (manques de Lingot v0)

- `POST` sans corps refusé par le serveur (`confirm`, `cancel`, `/_test/jobs/run`) : envoyer `{}`
  avec `Content-Type: application/json`.
- `GET /api/services/{id}/slots` rend `{"slots": [{"start": "..."}]}` et non une liste de chaînes.
- `/admin/stats` lit `from_` et `to` : `from` est un mot réservé.
- Un paramètre de page mal formé répond 400 sans élément `form-error`.
- Le jeu de caractères d'un code de remise n'est vérifié qu'en partie.
- L'horloge réelle est rendue avec des microsecondes.
