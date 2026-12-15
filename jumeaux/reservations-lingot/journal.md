# Journal : Réservations en Lingot (agent A)

- Début : 15 décembre 2026, 03:17 (CET). Fin : 03:41. Durée : environ 24 minutes, dont 5 d'attente sur deux imports du grand jeu.
- Binaire : `essais/bin/lingot-7b91dd0`. Machine : 4 cœurs.

## Documentation lue (serveur MCP, `resources/read`)

| Ressource | Octets |
|---|---|
| `lingot://spec` | 11 993 |
| `lingot://exemples/notes` | 14 452 |
| `lingot://ref/donnees` | 2 832 |
| `lingot://ref/vues` | 5 663 |
| `lingot://ref/expressions` | 2 686 |
| `lingot://ref/actions` | 2 747 |
| `lingot://ref/acces` | 7 064 |
| `lingot://ref/pages` | 1 424 |
| `lingot://ref/gabarits` | 3 106 |
| `lingot://ref/api` | 1 337 |
| `lingot://recettes/creneaux` | 1 990 |
| `lingot://recettes/verifications` | 1 856 |
| `lingot://recettes/roles` | 5 934 |
| `lingot://recettes/comptes` | 1 788 |
| `lingot://recettes/mot-de-passe` | 1 973 |
| `lingot://recettes/operateur` | 1 995 |
| `lingot://recettes/exploitation` | 3 609 |
| `lingot://recettes/fichiers` | 1 988 |
| `lingot://recettes/api` | 1 998 |
| `lingot://recettes/api-contrat` | 1 997 |
| `lingot://recettes/pagination` | 1 943 |
| `lingot://recettes/listes` | 1 961 |
| `lingot://recettes/formulaires` | 2 150 |
| `lingot://recettes/gabarit-commun` | 1 990 |
| `lingot://recettes/gabarits` | 1 994 |
| `lingot://recettes/debit` | 3 125 |
| `lingot://recettes/auth` | 1 973 |
| `lingot://recettes/agregats` | 1 987 |
| `lingot://recettes/upsert` | 2 032 |
| `lingot://recettes/fonctions` | 1 933 |
| `lingot://recettes/lots` | 1 998 |
| `lingot://recettes/stockage` | 2 062 |
| `lingot://recettes/collections` | 1 437 |
| `lingot://recettes/production` | 1 899 |
| `lingot://erreurs/E0130` | 1 139 |
| **Total (35 ressources)** | **108 055** |

En plus : `resources/list` et `tools/list` (deux fois), `lingot --help`. Lues sans servir ensuite : `upsert`, `lots`, `collections`, `production`. Aucun composant `ui="…"` ni ressource d'interface : une feuille de style à moi, pour le poids des pages.

## `lingot check` (8 passages, 4 en échec)

| N° | Résultat | Codes | La correction proposée a-t-elle compilé telle quelle ? |
|---|---|---|---|
| 1 | échec, 6 erreurs | E0130 ×2 (`login_attempts_per_minute`, `signups_per_minute` hors de 1 à 1000) ; E0203 ×3 (`:one` inconnu) ; E0405 (`returns one` sur `generate_series`) | E0130 : oui pour la forme, mais la valeur proposée (10) n'était pas celle voulue, j'ai mis la borne haute (1000) que le message donnait. E0203 : non appliquée, j'ai écrit le littéral `d.id = 1`, accepté. E0405 : non appliquée, j'ai fondu la vue dans `stats` |
| 2 | réussi (vues seules) | | |
| 3 | échec, 4 erreurs | E0205 ×4 (valeur d'un `let … = select` peut-être `null` vers une colonne `not null`) | Pas telle quelle : j'ai ajouté `check :price is not null else 'invalid';` (forme de `ref/actions`) plutôt que `coalesce` |
| 4 | échec, 1 erreur | E0205 (même cause, `:sname`) | idem |
| 5 | réussi (actions) | | |
| 6 | échec, 2 erreurs | E0606 (`id` à la fois paramètre et valeur rendue, pour `returns booking(id => id)`) | Non appliquée : j'ai retiré le `return`, le paramètre suffit |
| 7 | réussi (pages, API) | | |
| 8 | réussi (après `client_key` et les vues par état) | | |

`lingot explain` sur 13 vues et actions, `lingot access` une fois : aucune fuite, les lectures « non bornées par le compte » sont celles voulues (catalogue, créneaux, rôles du personnel).

## Décisions de conception

- `auth_user` + `profiles` (nom, rôle) ; rôles `staff` et `admin` prouvés par Lingot puisque seul l'import les écrit.
- `bookings` aux colonnes de `bookings.csv` : l'import ne transforme presque rien.
- Vues de page (montants formatés par `euros()`, drapeaux `can_confirm`, `can_cancel`…) séparées des vues d'API (contrat JSON strict, objets imbriqués `as service.id`).
- Erreurs d'API : `[api.errors]` renomme `unauthenticated` en `unauthorized`, `invalid_param` et `invalid_cursor` en `invalid` ; le reste par les `check … else 'code' status n`.
- Une seule action par transition, employée par le formulaire et par l'API (`expose … returns booking(id => id)`).
- Première mesure sur le grand jeu, puis deux corrections :
  - filtre d'état : 35 ms (filtre sur l'index `(start)`) ramené à 2 ms par une seconde vue `…_in` à égalité `b.status = :status`, choisie par sa règle (`is_staff() and :status is not null`) dans `load a or b` et `expose view a or b or c` ;
  - recherche sans résultat : 650 ms (3 jointures par ligne lue) ramené à 230-290 ms par la colonne `client_key` et l'ordre des jointures (le filtre passe avant les profils).

## Blocages

| Blocage | Temps perdu | Contournement |
|---|---|---|
| « Le staff de plus petit identifiant » comme défaut d'un paramètre : ni sous-requête d'agrégat libre, ni `load` lisant un autre `load` | 2 min de réflexion | Table `defaults` d'une ligne, écrite par l'import |
| `run.sh import` lancé juste après l'arrêt du serveur : `rm -rf data` échouait (« Directory not empty », le serveur écrivait encore) | 3 min | L'import garde le verrou, supprime le reste avec reprise ; `lingot import` attend le verrou |
| Import du grand jeu : 152 s, dont environ 147 s de hachage des 20 042 mots de passe (aucun réglage) | 5 min d'attente (deux imports) | Aucun |
| Vérifier la tâche planifiée à l'heure réelle : les données du jeu sont en 2027, rien à expirer en décembre 2026 | 3 min | Jeu d'essai avec deux réservations datées de décembre 2026 : expirée et rappelée 60 s après le démarrage |

## Mesures (grand jeu : 20 042 comptes, 50 prestations, 100 codes, 200 000 réservations ; horloge au 2027-03-01)

| Mesure | Valeur |
|---|---|
| `run.sh import` | 152 s (hachage : ~147 s ; le reste : ~5 s) ; base de 70 Mo |
| Démarrage à froid jusqu'à la première réponse | 31 ms |
| Mémoire résidente après les essais | 88 Mo |
| `/` (45 prestations actives) | 0,7 ms, 16 155 octets, CSS 1 164 octets |
| `GET /api/bookings` (personnel, 50 lignes) | 1,2 ms ; avec `status=pending` : 2,0 ms |
| `GET /api/bookings` (client) | 0,8 ms |
| `GET /api/bookings?q=petit` (fréquent) | 5,7 ms |
| `GET /api/bookings?q=zzzz` (aucun résultat, table entière) | 230 à 290 ms |
| Créneaux (API et page) | 0,6 à 0,8 ms |
| Planning d'un jour | 0,8 ms |
| Chiffre d'affaires sur un an (70 821 réservations) | 64 ms ; sur un jour : 0,8 ms |
| `POST /_test/jobs/run` (1020 expirations, 157 rappels) | 65 ms ; passage suivant : 2 ms |

Mesures prises par un client Python séquentiel, une requête à la fois : pas de mesure de débit sous charge.

## Vérifié par HTTP (petit jeu fabriqué d'après l'annexe D, 20 comptes, 200 réservations)

Comptes client, staff, admin et anonyme : inscription (nom vide, 100 et 101 caractères, mot de passe court, adresse déjà prise sans casse), connexion sans casse et redirection selon le rôle, déconnexion, accès par rôle à chaque page, page publique (ordre par point de code, montants, pas de script ni de style en ligne), créneaux (défauts, date hors fenêtre, mal formée, `staff_id` qui n'est pas un staff), réservation avec code (` hiver25 ` : 1990 → 498 / 1492), créneau pris, chevauchement, codes expiré, inactif, inconnu, épuisé, 12 créations simultanées du même créneau (1 × 201, 11 × 409), 12 créations simultanées avec un code à 3 utilisations (3 réussies), confirmation, annulation (client à 24 h pile et 1 s après, staff au début et 1 s avant), boutons présents selon le droit, pièces jointes (PDF, PNG de 2 Mio pile, JPEG au nom en `../`, texte refusé, vide refusé, 2 Mio + 8 octets refusé, 8 Mio refusé, quatrième impossible, nom de 100 et 101 caractères, téléchargement à l'octet près avec ses en-têtes, refus pour un autre client, suppression), cloisonnement (page, API, pièce jointe, écriture forgée avec et sans jeton CSRF), listes (pagination de 201 lignes sans doublon, filtres conservés, recherche avec `%`, `_`, majuscules accentuées), planning et occupation, administration (création, modification, bascule, validations, code en double), chiffre d'affaires (période invalide, plus de 365 jours, vide), mot de passe oublié (réponse identique, lien précédent invalidé, 59 min 59 s valable, 60 min expiré, usage unique, sessions fermées, jeton d'API gardé, ancien mot de passe refusé), API (401, 403, 404, 400 `invalid`, `invalid_code`, 409 `slot_taken`, `invalid_state`, `too_late`, `limit` 0 et 101, curseur forgé), points `/_test/` (404 sans en-tête ou avec un mauvais, horloge fixée puis rendue, boîte d'envoi, tâche deux fois de suite), tâche planifiée à l'heure réelle (60 s), `run.sh import` puis `run.sh start` depuis un `data/` vide et juste après l'arrêt du serveur.

## Non vérifié

- Le port 8080 par défaut (`./run.sh start` sans `PORT`) : les ports permis étaient 8100 à 8103. Ce chemin sert `app/` directement, sans la copie.
- Le débit et la latence sous charge, la mémoire sous charge.
- Un navigateur réel (tout a été essayé par HTTP).
- `python3` absent de la machine de mesure : l'import échouerait (prérequis écrit dans `LIVRAISON.md`).

## Ce que j'ai écrit

| Type | Fichiers | Lignes |
|---|---|---|
| `.lingot` | 4 | 687 |
| Gabarits `.html` | 18 | 268 |
| `lingot.toml` | 1 | 28 |
| CSS | 1 | 21 |
| Shell (`run.sh`, Python d'import compris) | 1 | 89 |
| **Total** | **25** | **1 093** |

`unscoped` : 3.

- `forgot_password` : `unscoped (password_resets)`, la demande est anonyme et supprime les liens précédents du compte trouvé par son adresse.
- `reset_password` : `unscoped (password_resets, auth_user)`, la ligne et le compte sont trouvés par le jeton, pas par la session (forme de la recette `mot-de-passe`).
- `create_booking` : `unscoped (codes)`, le compteur d'utilisations d'un code n'appartient à aucun compte.

## Tour 1 de la suite cachée (311 sur 312)

- 15 décembre 2026, 03:43 à 03:46 : environ 3 minutes.
- Test en échec : « F10 recherche : 100 caractères admis, 101 refusés ».
- Cause : la limite de 100 caractères de `q` n'était contrôlée que par l'API (`check` des vues `all_bookings*`, 400 `invalid`). La page `/staff/bookings` acceptait un terme de 101 caractères et rendait une liste vide sans `form-error` ; seul un `maxlength` du champ la bornait, côté navigateur.
- Correction : vue `search_check` (drapeau `too_long`), chargée par la page, qui affiche `form-error` ; les vues `staff_rows` et `staff_rows_in` ne rendent aucune ligne pour un terme trop long ; `maxlength` retiré. Un `check` de vue aurait rendu la page d'erreur 400 sans `form-error`, d'où le drapeau.
- `lingot check` : 1 passage, réussi (9 en tout, 4 en échec). Aucune ressource MCP relue.
- Vérifié par HTTP : 100 caractères (ASCII et accentués) admis, 101 refusés avec `form-error` et aucune ligne, avec et sans filtre d'état ; API inchangée (200 et 400 `invalid`, personnel et client).
- Lignes : +9 (`views.lingot`), +1 (`pages.lingot`), +1 (gabarit).
