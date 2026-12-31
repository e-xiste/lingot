# Journal : Atlas en Lingot, v04

Début : 31 décembre 2026, 11:48. Fin : 12:13. Binaire `lingot-a256fea`.

## Documentation MCP lue

Total lu, relectures comprises : 180021 octets ; ressources distinctes : 49, 156574 octets.

| Ressource | Octets |
|---|---|
| `lingot://spec` | 12170 |
| `lingot://exemples/notes` | 14452 |
| `lingot://ui` | 6100 |
| `lingot://recettes/listes` | 2456 |
| `lingot://ref/vues` | 6363 |
| `lingot://ref/expressions` | 3469 |
| `lingot://ref/pages` | 1957 |
| `lingot://ref/gabarits` | 3143 |
| `lingot://ref/api` | 1400 |
| `lingot://recettes/verifications` | 1856 |
| `lingot://recettes/visiteur` | 1709 |
| `lingot://recettes/pagination` | 2514 |
| `lingot://recettes/tableau` | 1966 |
| `lingot://recettes/exports` | 2291 |
| `lingot://recettes/exploitation` | 4428 |
| `lingot://recettes/decimaux` | 2159 |
| `lingot://recettes/interface-riche` | 1972 |
| `lingot://recettes/interface` | 2290 |
| `lingot://recettes/modules-client` | 1996 |
| `lingot://recettes/ecran-crud` | 1998 |
| `lingot://recettes/gabarits` | 2431 |
| `lingot://recettes/gabarit-commun` | 1990 |
| `lingot://recettes/formulaires` | 2150 |
| `lingot://recettes/api-contrat` | 2092 |
| `lingot://recettes/api` | 2594 |
| `lingot://recettes/fonctions` | 2338 |
| `lingot://recettes/agregats` | 2272 |
| `lingot://ref/donnees` | 2968 |
| `lingot://ref/actions` | 3354 |
| `lingot://ref/acces` | 7456 |
| `lingot://recettes/site` | 2008 |
| `lingot://recettes/production` | 1899 |
| `lingot://recettes/recherche` | 2027 |
| `tool:ui_component {"name":"tabs menu dialog drawer accordion tooltip toast chart"}` | 7686 |
| `tool:ui_component {"name":"select reference datatable sort paginator button error form"}` | 7223 |
| `lingot://recettes/selecteurs` | 1995 |
| `lingot://recettes/extensions-vues` | 3680 |
| `lingot://recettes/essais` | 1934 |
| `lingot://recettes/collections` | 2043 |
| `lingot://recettes/extensions-fichiers` | 3406 |
| `lingot://recettes/supervision` | 1973 |
| `lingot://erreurs/E0404` | 1407 |
| `lingot://erreurs/E0221` | 982 |
| `lingot://erreurs/E0523` | 699 |
| `lingot://recettes/deploiement` | 2093 |
| `lingot://recettes/direct` | 2739 |
| `lingot://erreurs/E0605` | 1219 |
| `lingot://recettes/stockage` | 2102 |
| `lingot://recettes/debit` | 3125 |

Deux relectures viennent d'une sortie de terminal tronquée (`ref/actions`, `recettes/site`, `ref/acces`). La liste des ressources et des outils (`resources/list`, `tools/list`) n'est pas comptée.

## `lingot check`

23 lancements consignés, 11 en échec, plus quelques `explain` sur des essais jetables qui rendent les mêmes erreurs.

| Heure | Résultat | Correction proposée |
|---|---|---|
| 11:50 | E0207, alias `c` pris dans une sous-requête | bonne, appliquée |
| 11:50 | E0401, `array` sans égalité | bonne direction ; il a fallu une table `worlds` d'une ligne pour avoir l'égalité |
| 11:50 | E0405, `returns one` sur `generate_series(1, 1)` | ne convient pas (la suite ne rend qu'une ligne) ; remplacée par `worlds` |
| 11:51 | E0101, `references` sans `on delete` | bonne telle quelle |
| 11:51 | E0401 (`c.world = 1`), E0402 (`numbered 200000`) | bonnes telles quelles |
| 11:54 | E0404, sous-requête dans un calcul | conseil juste, colonne calculée à l'import à la place |
| 11:55 | E0207, E0204, E0506, E0607 | E0204, E0207 bonnes ; E0607 (vues de pages différentes) sans issue, conception changée |
| 11:55 | E0212 (`limit` littéral), E0607 | E0212 a mis sur la voie : `limit => :size` |
| 11:55 | E0506, gabarits pas encore écrits | attendu |
| 12:01, 12:02 | E0205, paramètre nullable passé à un requis | la vraie issue (ajouter `is not null` au `when`) n'est pas dans le `fix` |

Les gabarits, la feuille et le module client ont passé au premier essai.

## Blocages

1. **Réponse `{count, page, rows}` filtrée par nom** (5 min). `array(select ...)` exige une égalité avec la ligne extérieure et n'emploie pas l'index de trigrammes. Contournement : table `worlds` et colonnes `world`, `atlas`. Reste 0,45 s à froid pour un terme fréquent, 1,4 s pour un terme absent, sur un million de villes.
2. **Réponses non gardées en mémoire** (5 min). Une vue choisie par `when` dans un `or` est recalculée à chaque requête ; seule la dernière vue de l'`or` est gardée. Trouvé par mesure, pas par la documentation. La vue coûteuse est placée en dernier.
3. **`lower()` et le sigma final** (2 min). `lower('ΑΣ')` rend `ας`, pas une conversion caractère par caractère. Contourné par la fonction `fold` et la même règle à l'import.
4. **Page d'erreur sans module client** (2 min). La 404 porte l'hôte `lingot-module` mais pas son script. Le tiroir s'y ouvre par `commandfor`, et le bouton du thème y reste visible.

## Décisions

- Colonnes calculées à l'import (nom en minuscules, rang, totaux du pays) : les villes ne changent qu'à l'import, et le rang calculé à la lecture coûtait 0,3 s dans le pays de 200 000 villes.
- Le compte d'un filtre est une vue sans page, taille ni tri : une réponse gardée sert à toutes les pages.
- Coordonnées en `json` : le nombre sort tel qu'il est écrit dans le fichier.
- Pas de `[ui]` : `dark = "auto"` suit le système et ne se commande pas par `data-theme`. Feuille écrite à la main, avec `light-dark()`.
- Thème dans une table, attaché au cookie du navigateur : Lingot ne pose pas de cookie de préférence propre à l'application.
- Ni `required` ni `maxlength` : le serveur juge et explique.

## Écrit

| Type | Fichiers | Lignes |
|---|---|---|
| `.lingot` | 7 | 353 |
| Gabarits | 13 | 311 |
| Configuration (`lingot.toml`) | 1 | 15 |
| CSS | 2 | 158 |
| SVG | 1 | 1 |
| JavaScript | 1 | 205 |
| Shell | 1 | 32 |
| Python (import) | 1 | 61 |

`unscoped` : aucun.
