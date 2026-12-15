# Journal : Fil en Lingot (agent A)

Début : 2026-12-15 14:55 (heure de la machine).

## Ressources MCP lues (taille en octets)

| Ressource | Octets |
|---|---|
| resources/list + tools/list | ~22 000 (liste) |
| lingot://spec | 11 994 |
| lingot://exemples/notes | 14 453 |
| lingot://recettes/fil | 2 613 |
| lingot://recettes/direct | 2 740 |
| lingot://recettes/effets | 1 996 |
| lingot://recettes/lots | 1 999 |
| lingot://recettes/comptes | 1 789 |
| lingot://recettes/auth | 1 974 |
| lingot://recettes/gabarit-commun | 1 991 |
| lingot://recettes/exploitation | 4 036 |
| lingot://ref/vues | 5 664 |
| lingot://ref/actions | 2 748 |
| lingot://ref/acces | 7 065 |
| lingot://ref/api | 1 338 |
| lingot://ref/pages | 1 425 |
| lingot://ref/gabarits | 3 128 |
| lingot://recettes/api | 1 999 |
| lingot://recettes/api-contrat | 1 998 |
| lingot://recettes/pagination | 1 944 |
| lingot://recettes/formulaires | 2 151 |
| lingot://recettes/verifications | 1 857 |
| lingot://recettes/mentions | 1 832 |
| lingot://ref/expressions | 2 855 |

## Décisions de conception

- Compteurs (messages, abonnés, abonnements, « j'aime », réponses) tenus à l'écriture dans `profiles` et `posts` : lecture en O(1) même pour le compte aux 50 000 abonnés ; exacts car chaque action est une transaction et `let n = insert ... on conflict do nothing` compte les lignes réellement écrites. Non lues : `count(*)` borné au compte (pas de compteur à tenir à travers les cascades).
- Fil : table `timeline` écrite à la publication (recette `fil`), la diffusion aux abonnés `in batches`. Suivre recopie les 200 derniers messages du compte suivi ; ne plus suivre les retire.
- Réponse dont l'origine est supprimée : `reply_to ... on delete set null` + `is_reply` ; `reply_to_deleted = is_reply and reply_to is null`, sans écriture chez les autres.
- Mot de passe importé : `[auth] import_password_cost = "reduced"` (40 fois plus rapide ; la première connexion refait le hachage au coût entier).
- Codes d'erreur de l'API renommés par `[api.errors]` (`unauthenticated` → `unauthorized`, `invalid_param`/`invalid_cursor` → `invalid`).

## lingot check

| # | Heure | Résultat | Code | Correction proposée compilée telle quelle ? |
|---|---|---|---|---|
| 1 | 14:58 | ok (schéma seul) | | |
| 2 | 14:59 | échec (17) | E0301 ×17 (vue sans règle) | oui (règles ajoutées) |
| 3 | 14:59 | échec | E0405 (`returns one` sur generate_series) | oui (`limit 1`) |
| 4 | 14:59 | ok | | |
| 5 | 15:00 | échec (6) | E0305 ×5 (écriture d'une ligne d'autrui : compteurs), E0205 (`:uid` peut être null) | E0305 : oui (`unscoped (posts)` / `(profiles)`) ; E0205 : non, `coalesce` proposé, j'ai préféré `check :uid is not null else 'not_found' status 404` |
| 6 | 15:00 | échec | E0305 (follow) | oui |
| 7 | 15:00 | ok | | |
| 8 | 15:01 | échec (3) | E0520 ×2 (page sans `<h1>`), E0517 (`ui="form"` exige `[ui]`) | E0520 : oui (`sr-only`, classe déclarée dans app.css) ; E0517 : non, j'ai retiré `ui="form"` plutôt que d'ajouter `[ui]` (poids) |
| 9 | 15:01 | ok | | |
| 10 | 15:02 | échec (2) | E0505 (`params.post_id` lu par un partiel inclus ailleurs) | non : contourné par deux partiels |
| 11 | 15:02 | échec | E0120 (bloc `{{#if}}` ouvert dans un partiel, fermé dans un autre) | oui (restructuré) |
| 12 | 15:02 | ok | | |
| 13 | 15:04 | échec | E0212 (`limit => 50` littéral refusé dans un `load`) | non : vue dédiée `page 50` pour la page HTML, `page 20 max 100` pour l'API |
| 14 | 15:04 | ok | | |
