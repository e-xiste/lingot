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
| resources/list + tools/list | ~12000 (estimé) |

## Décisions de conception

- Les tables portent exactement les noms et colonnes des CSV de l'annexe C (`lists`, `members`, `tasks`, `tags`, `task_tags`, plus `auth_user` intégrée) : `lingot import` charge un `<table>.csv` par table, sans script de conversion.
- Énumérations : `member_role ('owner','write','read')`, `priority ('low','normal','high')`, valeurs du cahier telles quelles (JSON et attributs sans traduction).
- Tous les accès passent par `members`, propriétaire compris (rôle `owner`).
- Une seule vue `list_tasks` sert la page d'une liste et l'API (mêmes colonnes que le contrat JSON).

## Vérifications (`lingot check`)

