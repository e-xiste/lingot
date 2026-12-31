# Journal : Todo en Lingot (agent A, v01)

Début : 2026-12-31 02:51:41 (heure du serveur).
Binaire : `essais/bin/lingot-a256fea`.

## Ressources MCP lues (octets)

| Ressource | Octets |
|---|---|
| lingot://spec | 12170 |
| lingot://exemples/notes | 14452 |
| lingot://ref/vues | 6363 |
| lingot://ref/actions | 3354 |
| lingot://ref/acces | 7456 |
| lingot://ref/pages | 1957 |
| lingot://ref/gabarits | 3143 |
| lingot://ref/api | 1400 |
| lingot://ref/expressions | 3469 |
| lingot://ref/donnees | 2968 |
| lingot://recettes/partage | 3075 |
| lingot://recettes/agregats | 2272 |
| lingot://recettes/pagination | 2514 |
| lingot://recettes/api | 2594 |
| lingot://recettes/auth | 2091 |
| lingot://recettes/exploitation | 4428 |
| lingot://recettes/formulaires | 2150 |
| lingot://recettes/collections | 2043 |
| lingot://recettes/gabarit-commun | 1990 |
| lingot://recettes/api-contrat | 2092 |
| lingot://recettes/verifications | 1856 |
| lingot://recettes/fil | 1938 |
| resources/list | 15029 |
| tools/list | 4487 |
| **Total** | **~105 300** (85 775 de ressources + 19 516 de listes) |

## Décisions de conception

- Les tables portent exactement les noms et colonnes des CSV de l'annexe C (`lists`, `members`, `tasks`, `tags`, `task_tags`, plus `auth_user` intégrée) : `lingot import` charge un `<table>.csv` par table, sans script de conversion.
- Énumérations : `member_role ('owner','write','read')`, `priority ('low','normal','high')`, valeurs du cahier telles quelles (JSON et attributs sans traduction).
- Tous les accès passent par `members`, propriétaire compris (rôle `owner`).
- Une seule vue `list_tasks` sert la page d'une liste et l'API (mêmes colonnes que le contrat JSON).

## Vérifications (`lingot check`)

1. 02:55 `lingot check app` : réussi du premier coup (5 tables, 9 vues, 11 actions, 8 pages, 3 routes d'API).
2. 02:56 après retrait de `required`, `maxlength`, `type="email"` des gabarits : réussi.
3. 02:56 `lingot check --json` : réussi, aucune note.
4. 02:57 `today_tasks` passée de `limit 200` à `page 200` (pour une lecture bornée) : **échec E0403** (« the sort of paged view cannot be served by an index »). Correction proposée : trier sur `members` ou revenir à `limit n` ; elle aurait compilé mais gardé le tri en mémoire. Contournement (1 min) : relire la recette `fil` et joindre `tasks` directement à `members` (`join tasks t on t.list_id = m.list_id`, puis `lists`) : plan `Merge`, lecture bornée.
5. 02:57 après ce changement : réussi.
6. 02:59 messages d'erreur en français dans `base.html` : réussi.

Total : 6 `lingot check`, 1 en échec. `lingot access` lu une fois avant tout essai : aucune fuite, aucun `guessable`, une seule note de réglage (`import_password_cost = "reduced"`, voulu).

## Autres décisions

- Gabarits sans `required`, `maxlength` ni `type="email"` : une suite de tests dans un vrai navigateur qui soumet un titre vide ou une adresse mal formée doit voir `form-error`, pas la bulle de validation du navigateur.
- `import_password_cost = "reduced"` : import du grand jeu en 7 à 12 s au lieu d'environ 40 s ; rehachage au coût entier à la première connexion (coût documenté dans LIVRAISON.md).
- Bascule terminer/rouvrir par une valeur explicite (`set_done(task_id, done)`, champ caché) : idempotente sous concurrence (double clic).
- `form-error` traduit les codes connus en français, sinon affiche le code.

## Blocages

- Aucun bloquant. Seul temps perdu : E0403 ci-dessus (~1 min).
- Chrome headless ne peut pas se connecter seul (pas de client CDP installé) : contourné par un petit mandataire local qui ajoute le cookie de session, pour les captures des pages connectées.

## Vérifications faites

- Jeu réduit (5 comptes, 6 listes aux noms accentués, à virgule, guillemets et balisage, 130 tâches, partages) et grand jeu (1 000 comptes, 10 000 listes, 1 000 000 de tâches, 15 230 étiquettes, 456 266 liens).
- Scripts Python (requests + analyse HTML) : inscription (mot de passe court, adresse prise, adresse invalide), connexion (faux identifiants, casse de l'adresse), déconnexion et session invalidée, redirections anonymes vers `/login` (6 pages), création/renommage/suppression de liste en cascade (tâches, étiquettes, partages), tâches (titre vide, 201 caractères, 200 « é », date invalide, tri par échéance sans échéance en dernier, bascule, filtres, modification, suppression), étiquettes (création à la volée, doublon, vide, 51 caractères, 21e refusée, retrait, filtre), partage (inconnue, déjà membre, propriétaire, révocation, passage en écriture), droits propriétaire / écriture / lecture / étranger par pages et requêtes forgées (403, rien d'écrit), CSRF absent (403), page 403 avec bouton `logout`, pagination HTML (filtre conservé) et API (123 tâches, ordre exact, curseur forgé 400), API (401 sans jeton ou jeton faux, 403 écriture en lecture, 400 titre/priorité/date, 415 corps non JSON, 201 `{"id": n}`), en-têtes (CSP, `HttpOnly`), identifiants neufs au-delà de ceux du fichier.
- Grand jeu : compteurs du tableau de bord, ordre des listes et page Aujourd'hui comparés au CSV : identiques.
- Concurrence : 400 créations par l'API sur 16 fils (aucune perte), même étiquette neuve ajoutée en parallèle à 16 tâches (une seule étiquette créée), 40 bascules concurrentes.
- `run.sh import` puis `run.sh start` depuis une copie propre (`git archive`) : suite rejouée, conforme.
- Captures Chrome headless des 6 pages connectées : lisibles.

## Non vérifié

- Débit sous charge réelle (pas d'outil de charge sur la machine : latences mesurées une requête à la fois).
- Comportement d'une liste de plus de 200 000 tâches filtrée par étiquette (borne `too_costly`).
- Interaction dans Chrome avec clics réels (seulement des captures ; les formulaires ont été soumis par HTTP comme le ferait un navigateur sans JavaScript ; l'application n'a aucun JavaScript).

## Lignes écrites

| Type | Fichiers | Lignes |
|---|---|---|
| `.lingot` | 5 | 299 |
| Gabarits HTML | 9 | 197 |
| CSS | 1 | 14 |
| `lingot.toml` | 1 | 12 |
| Shell (`run.sh`) | 1 | 26 |
| Total livré | 17 | 548 |

Hors livraison (essais, supprimés au ménage) : générateur de CSV et scripts de test Python, ~330 lignes.

`unscoped` : 0.

Fin : 2026-12-31 03:01 (heure du serveur), soit environ 10 minutes d'horloge.
