# Réservations, livraison Lingot

## Prérequis

- Le binaire `lingot` (version `7b91dd0`), donné par la variable `LINGOT` (défaut : `lingot` du `PATH`).
- `sh`, `sed`, et `python3` (bibliothèque standard seule) pour préparer les CSV à l'import.
- Rien d'autre : ni base de données, ni serveur web, ni tâche cron. Les données vivent dans `data/` (hors git).

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import <dossier>   # vide tout, puis charge users/services/codes/bookings.csv
LINGOT=/chemin/lingot TEST_TOKEN=secret ./run.sh start   # port 8080, premier plan, tâche planifiée comprise
```

- `PORT` change le port (défaut 8080). Lingot lit le port dans `lingot.toml` : pour un autre port, `run.sh` sert une copie de `app/` (dans `data/app-<port>/`) où seule cette ligne change.
- Sans `TEST_TOKEN`, les points `/_test/…` répondent 404.
- L'import se lance serveur arrêté. Il supprime tout `data/` sauf le fichier de verrou (un serveur qui finit de s'arrêter le tient encore ; `lingot import` attend sa libération).

## Organisation

| Fichier | Contenu |
|---|---|
| `app/lingot.toml` | port, bornes, opérateur (`X-Test-Token` / `TEST_TOKEN`), codes d'erreur de l'API renommés |
| `app/schema.lingot` | tables, énumérations, fonctions (`euros`, `ends`, `slot_at`), prédicats de rôle |
| `app/views.lingot` | toutes les lectures (pages et API), avec leur règle d'accès |
| `app/actions.lingot` | toutes les écritures, la tâche planifiée, la boîte d'envoi |
| `app/pages.lingot` | pages, téléchargement, routes d'API et points `/_test/` |
| `app/templates/`, `app/static/app.css` | gabarits HTML (aucun JavaScript), feuille de style |

## Choix

- **Comptes** : `auth_user` de Lingot (hachage, sessions `HttpOnly`, jetons d'API, CSRF) et une table `profiles` (nom, rôle), une ligne par compte. Les rôles `staff` et `admin` ne s'écrivent que par l'import : Lingot les tient pour « prouvés », aucune action ne peut se les donner.
- **`bookings`** reprend les colonnes de `bookings.csv`, plus `attachment_count` (compteur tenu par les actions) et `client_key` (nom du client en minuscules, écrit à la création et à l'import : la recherche ne lit plus le profil de chaque ligne). Les noms affichés viennent toujours des tables d'origine (nom courant de la prestation).
- **Concurrence** : une action Lingot est une transaction sérialisée. Le contrôle de chevauchement, le compteur du code et l'insertion sont dans la même action : une seule création gagne, un code ne dépasse jamais son maximum.
- **Créneaux** : `generate_series(0, 35)` et un `not exists` borné par l'index `(staff_id, start)` sur une fenêtre de 4 heures (durée maximale d'une prestation).
- **Listes** : curseurs de Lingot (opaques, signés). Sans filtre d'état : index `(start, id)`. Avec : une seconde vue servie par l'index `(status, start, id)`, choisie par sa règle (`load a or b`). Client : index `(client_id, start, id)`.
- **Tâche planifiée** : une action `operator` planifiée toutes les 60 s (suspendue par Lingot quand l'horloge est figée), exposée aussi en `POST /_test/jobs/run`. Elle lit par les index `(status, start)` et `(status, created_at)`.
- **Horloge** : celle de Lingot (`clock_set`, `clock_read`), exposée sur `/_test/clock`. `now()` et `today()` la lisent partout.
- **E-mails** : table `outbox`, écrite dans la transaction de l'action qui provoque l'e-mail.
- **Pièces jointes** : type `file` de Lingot (magasin d'objets local, nommé par empreinte : le nom envoyé ne sert jamais de chemin), type reconnu au contenu, servies par `download` (`Content-Disposition: attachment`, `nosniff`).
- **Premier staff par défaut** (`/services/{id}/slots`, `/staff/planning`) : table `defaults` d'une ligne, écrite par l'import, puisque les rôles ne changent jamais ensuite.
- **Débit** : aucune limite déclarée ; `lingot check` le signale pour `forgot_password` et `reset_password`, c'est voulu (section 4 du cahier des charges).

## Écarts connus au cahier des charges

1. **Liens de créneau** : Lingot encode les deux-points dans un attribut d'URL. Le lien `slot-link` est `…/book?staff_id=2&start=2027-03-01T09%3A00%3A00Z` ; `data-start` porte l'instant tel quel.
2. **`GET /_test/outbox`** rend au plus 1000 e-mails (les plus anciens d'abord) : une vue Lingot à `limit` est bornée à 1000 lignes.
3. **Limites de connexion et d'inscription** : celles des actions intégrées de Lingot ne se retirent pas ; elles sont au maximum admis (1000 par minute ; pour la connexion, seuls les échecs d'une même adresse comptent).
4. **Adresse e-mail** : rangée et rendue en minuscules (`to` de la boîte d'envoi compris).
5. **Code de remise créé par l'administrateur** : refusé s'il n'est pas déjà en majuscules (`A-Z`, `0-9`) ; seul le code saisi à la réservation est normalisé. `max_uses`, s'il est donné, vaut au moins 1.
6. **Pages avec un paramètre mal formé** hors des cas cités (`status` inconnu, `cursor` forgé, `staff_id` non entier sur le planning) : 400.
7. **Rôle requis** : `/bookings`, `/services/{id}/slots` et `/services/{id}/book` répondent 403 au personnel (pages « client »).
8. **Recherche** : sans casse pour toutes les lettres, accents compris tels quels (« é » trouve « É », pas « e »).

## Manques de Lingot rencontrés

- **Import des mots de passe** : le hachage coûte environ 30 ms de processeur par compte et ne se règle pas. 20 042 comptes : environ 150 s sur 4 cœurs, soit presque tout le temps d'import du grand jeu (les 200 000 réservations prennent quelques secondes).
- **Pas de valeur calculée par une requête pour le défaut d'un paramètre** (« le staff de plus petit identifiant ») : contourné par la table `defaults`.
- **Recherche par sous-chaîne** : `contains` ne s'indexe pas ; un terme rare parcourt toute la table (voir les mesures du journal).
- **Port** : pas de variable d'environnement ni d'option pour le port de `lingot serve` ; `run.sh` copie l'application.
- **Montant formaté** : pas d'aide de gabarit ; chaque vue de page projette `euros(x) as …`, d'où des vues de page distinctes des vues d'API.
- **Vue `limit`** bornée à 1000 lignes (boîte d'envoi complète impossible au-delà).
- **Limites de connexion et d'inscription** non désactivables.
