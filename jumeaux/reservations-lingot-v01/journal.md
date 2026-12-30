# Journal : Réservations en Lingot (v01)

- Début : 2026-12-30 02:29 (heure du serveur, UTC+1).
- Binaire : `essais/bin/lingot-a256fea`.

## Ressources MCP lues

| Ressource | Octets |
|---|---|
| initialize + resources/list + tools/list | 20 212 |
| `lingot://spec` | 12 171 |
| `lingot://exemples/notes` | 14 453 |
| `lingot://ref/vues` | 6 364 |
| `lingot://ref/expressions` | 3 470 |
| `lingot://ref/actions` | 3 355 |
| `lingot://ref/acces` | 7 457 |
| `lingot://ref/pages` | 1 958 |
| `lingot://ref/gabarits` | 3 144 |
| `lingot://ref/api` | 1 401 |
| `lingot://ref/donnees` | 2 969 |
| `lingot://recettes/creneaux` | 1 991 |
| `lingot://recettes/verifications` | 1 857 |
| `lingot://recettes/operateur` | 1 996 |
| `lingot://recettes/roles` | 5 935 |
| `lingot://recettes/comptes` | 1 789 |
| `lingot://recettes/mot-de-passe` | 1 974 |
| `lingot://recettes/fichiers` | 1 989 |
| `lingot://recettes/api` | 2 595 |
| `lingot://recettes/api-contrat` | 2 093 |
| `lingot://recettes/pagination` | 2 515 |
| `lingot://recettes/listes` | 2 457 |
| `lingot://recettes/exploitation` | 4 429 |
| `lingot://recettes/formulaires` | 2 151 |
| `lingot://recettes/gabarit-commun` | 1 991 |
| `lingot://recettes/fonctions` | 2 339 |
| `lingot://recettes/gabarits` | 2 432 |
| `lingot://recettes/auth` | 2 092 |
| `lingot://recettes/agregats` | 2 273 |
| `lingot://recettes/upsert` | 2 033 |
| `lingot://recettes/stockage` | 2 103 |
| `lingot://ui` | 6 101 |

## Déroulé

- 02:29 à 02:32 lecture du cahier des charges (28 991 octets), puis de la documentation MCP (spec, exemple, références, recettes utiles à une réservation). Décision : pas de composants `ui="..."` (la page `/` ne doit porter ni `<style>` ni `style=`, et la feuille doit être `/static/app.css`) ; une feuille écrite à la main, 51 lignes.
- 02:32 à 02:38 écriture du schéma, des règles, des vues, des actions, des pages et des gabarits d'un seul jet.

### `lingot check`

1. Échec, 24 causes : E0130 (`login_attempts_per_minute`, `signups_per_minute` bornés à 1000 ; le `fix` proposait 10, j'ai mis 1000, la borne, pour ne pas limiter les tests), E0110 (sous-requête scalaire dans un `let` : remplacée par `let pct0 = select ...` puis `coalesce`), E0105 (chaîne sur plusieurs lignes refusée : corps d'e-mail sur une ligne, parties séparées par « · »), E0101 (conséquence), E0506 (gabarits pas encore écrits), E0402 (`limit 100000` : conséquence de l'erreur du `lingot.toml`, disparue ensuite).
2. Échec, 7 erreurs : E0205 (valeur peut-être nulle pour une colonne `not null` : `check :dur is not null` ajouté, le `fix` proposait `coalesce`), E0606 (`id` à la fois retourné et paramètre : j'ai retiré le `return`, le `fix` proposait de le renommer ; les deux compilent).
3. Réussi : 7 tables, 23 vues, 16 actions, 16 pages, 12 routes d'API. Note : actions publiques sans limite de débit (`forgot_password`, `reset_password`) ; volontairement ignorée, le cahier interdit de limiter le débit.

### Essais (petit jeu, 20 comptes, 200 réservations)

- 02:39 à 02:42 (horodatage des fichiers) : scripts Python (urllib, cookies, formulaires par `data-testid`) dans un dossier temporaire. Tout passe au premier essai : réservation (créneaux, code `  hiver25 ` normalisé, 1990 à 25 % → 498 et 1492), conflit, codes inconnu, expiré, inactif, épuisé ; confirmation, annulation client (24 h) et personnel, `too_late`, `invalid_state` ; pièces jointes (PDF, PNG, JPEG, texte refusé, 2 097 152 octets acceptés, un de plus refusé, vide refusé, 3 au plus, en-têtes de téléchargement, octets identiques) ; e-mails ; tâche planifiée (`{"expired": 13, "reminded": 1}` puis `0, 0`) ; inscription, connexion sans casse, mot de passe oublié (jeton de 43 caractères, expiration à 60 min pile, lien unique, nouvelle demande qui invalide l'ancienne, sessions fermées) ; administration ; statistiques et occupation recalculées en Python à part : identiques ; recherche ; parcours complet de la pagination (200 lignes, triées, sans doublon) ; droits par rôle (403, redirection vers `/login`) ; CSRF ; écritures forgées refusées ; 30 créations simultanées sur des créneaux qui se chevauchent : une seule 201 ; code limité à 2 utilisations sous 24 demandes simultanées : 2 réussites.
- Blocage : aucun. Temps perdu : 5 min sur mon propre script d'essai (nom de fichier avec guillemet mal encodé par mon client, données non réimportées entre deux passes).

### Grand jeu (proche de l'annexe D)

- 02:42 générateur : 20 042 comptes (2 admin, 40 staff, 20 000 clients), 50 prestations, 100 codes, 200 000 réservations sur deux ans, sans chevauchement, date de référence 2027-03-01. Noms accentués, virgules, guillemets, balisage.
- Import (`./run.sh import`) : 9,8 s au total, dont 2 s de conversion Python et 6,0 s d'import Lingot (hachage des mots de passe au coût réduit : 3,2 s ; chaque compte est rehaché au coût plein à sa première connexion).
- `lingot explain` : chaque liste est servie par un index (`bookings(start)`, `(status, start)`, `(client_id, status, start)`, `(staff_id, start)`), la recherche par un index de trigrammes sur les noms, le chiffre d'affaires et l'occupation par des index comptés (`CountedRange`), les utilisations d'un code aussi. Aucun balayage non borné hors des points d'accès de test.
- Latences mesurées (une requête à la fois, médiane, après échauffement) : pages 0,4 à 0,8 ms ; `GET /api/bookings?limit=100` (staff) 1,4 ms ; tâche planifiée sur le grand jeu à la date de référence : 377 ms pour 8 026 expirations et 157 rappels, puis 20 ms à vide.
- Débit grossier (client Python, 4 processus, la machine n'a pas d'outil de charge) : 8 600 req/s sur les listes du personnel et le planning, 6 300 req/s sur les pages de créneaux ; le client est le facteur limitant. Mémoire du serveur : 48 Mo (RSS) après ces mesures.
- Captures Chrome sans tête (créneaux, réservation, planning) : rendu propre, sans JavaScript.

### Retouches

- 02:45 le champ de date et la liste du personnel des pages créneaux et planning montrent la valeur effective (aujourd'hui, staff par défaut) : `coalesce(:day, today()) as day` projeté. `lingot check` n° 4 : réussi. Tous les scénarios repassés : identiques.

## Décisions de conception

- Rôle dans `profiles` (une ligne par compte, défaut `client`) : rôle global prouvé par Lingot, aucune écriture d'administration n'a besoin d'`unscoped`.
- `end_at` stocké (calculé à l'import et à la création) : le chevauchement se teste sur l'index `(staff_id, start)` borné à 4 heures en arrière (la plus longue prestation), plus un filtre sur `end_at`.
- Utilisations d'un code : comptées par index compté (`count(*)` sur `bookings.code_id`), pas de compteur tenu à la main ; une transaction Lingot est sérialisée, donc le maximum tient sous concurrence (vérifié).
- Montants : fonction `euros(c)` en Lingot (`{{money}}` groupe les milliers avec une espace fine, ce que le cahier interdit).
- E-mails : table `outbox` écrite dans la transaction de l'action qui les provoque ; le corps tient sur une ligne (Lingot refuse une chaîne sur plusieurs lignes).
- Points d'accès de test : règle `operator` avec `[operator] token_env = "TEST_TOKEN"`, `header = "X-Test-Token"` ; horloge par les actions intégrées `clock_set`/`clock_read`, tâche par `schedule run_jobs every interval '60 seconds'` (suspendue quand l'horloge est figée, comme le demande l'annexe C).
- Codes d'erreur de l'API renommés par `[api.errors]` (`invalid_param`, `invalid_cursor` → `invalid` ; `unauthenticated` → `unauthorized`).
- Pas de composants `ui="..."` : feuille écrite à la main, 3,9 Ko.
- Code de remise créé par l'administrateur : refusé s'il contient des minuscules (pas de mise en majuscules silencieuse) ; `max_uses` doit valoir au moins 1.

## Bilan

- Fin : 2026-12-30 02:47 (environ 17 minutes d'horloge murale).
- Lignes écrites (livrées) : `.lingot` 674 (5 fichiers), gabarits HTML 424 (20 fichiers), CSS 51, `lingot.toml` 30, shell 27, Python 48 (conversion des CSV). Hors livraison : 531 lignes de Python d'essai et de génération de jeux, supprimées au ménage.
- `unscoped` : 2, tous deux de la recette « mot de passe oublié » : `forgot_password` (`password_resets`, ligne trouvée par l'adresse, pas par la session) et `reset_password` (`password_resets`, `auth_user` : la ligne est trouvée par le jeton et le mot de passe d'un compte non connecté est changé).
- `lingot check` : 4 passes, 2 en échec (première écriture, puis erreurs de nullité), 2 réussies.

## Tour 2 : correction après la suite cachée (310/312)

- Début 17:30, fin 17:32 (2026-12-30). Aucune ressource MCP relue.
- « F10 recherche : 100 caractères admis, 101 refusés ». Cause : sur `/staff/bookings`, le `check` de la vue répondait une page d'erreur 400 sans `form-error`, et le champ `search-q` portait `maxlength="100"`, qui tronque une saisie de 101 caractères (elle passait alors pour admise). Correction : `maxlength` retiré ; la vue de page filtre `coalesce(length(:q), 0) <= 100` ; une petite vue `search_check` (règle `is_staff()`) dit à la page si le terme est admis, et la page montre alors `form-error` sans aucune ligne. L'API garde son 400 `invalid` (annexe B).
- « F11 réservation inexistante : 403 forbidden ou 404 not_found ». Cause : pour `staff`/`admin`, la règle `can_see(:id)` est vraie par le rôle, et `POST /api/bookings/999/confirm` ou `/cancel` tombait sur le `check` d'état : 409 `invalid_state`. Correction : premier `check exists (...) else 'not_found' status 404` dans `confirm_booking` et `cancel_booking`.
- `lingot check` n° 5 : réussi du premier coup. Vérifié par `curl` : page avec q de 0, 3, 100 caractères (é compris) : 200 sans `form-error` ; 101 : 200 avec `form-error` et aucune ligne ; API 100 → 200, 101 → 400 `invalid` ; confirmer/annuler la réservation 999 : 404 `not_found` pour client et staff ; la réservation existante se confirme puis s'annule comme avant.
- Total `lingot check` : 5 passes, 2 en échec.
