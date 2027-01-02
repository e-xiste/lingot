# Journal

Heures de l'horloge du serveur (`date -u`), 2 janvier 2027.

- **Début : 01:37 UTC.** **Fin : 02:00 UTC**, soit environ 23 minutes.

## Étapes

1. **01:37** Lecture du cahier, versions courantes relevées par `npm view`, installation.
2. **Essai App Router contre Pages Router** sur une page de 50 lignes sans base : 115 contre 265 requêtes/s, 127 Ko contre 46 Ko de HTML, 176 Ko de JavaScript gzip contre 0. Choix : Pages Router sans script client.
3. Écriture du schéma, des requêtes, des pages, de l'API, du CSS, de l'import et de `run.sh`.
4. **01:47** Premiers imports (600 tâches, puis 1 000 000) et premier démarrage.
5. Script d'essai en boîte noire (185 contrôles, hors livraison) : 185 réussis au premier passage.
6. Mesures, profil, lignes des listes allégées, plans de requêtes lus.
7. Chrome headless avec et sans JavaScript, clair et sombre, large et étroit ; captures relues.
8. **01:58** Copie propre (`git archive`), sans base ni dépendances : import, démarrage, 185 contrôles ; puis démarrage sur base vide.

## Erreurs et temps perdu

| Erreur | Correction | Perte |
|---|---|---|
| Types générés par Next.js : `{ unstable_runtimeJS: false }` refusé | Annotation `PageConfig` | 1 min |
| Paquet navigateur tirant `postgres`, à cause de `canWrite` importé du module des requêtes | Fonction déplacée avec les règles de saisie | 1 min |
| `docker inspect` écrit une ligne vide quand le conteneur manque : `run.sh` croyait qu'il existait | Affectation séparée de l'échec | 1 min |
| Import : 1 000 hachages mis en file d'un coup bloquaient la lecture des autres CSV (groupe de fils partagé) | Quatre hachages à la fois | 2 min |
| Script de mesure : `setsid` faussait le PID noté, sept serveurs se sont accumulés sur 8100 et les mesures étaient fausses | Serveurs arrêtés par PID, mesures refaites | 4 min |
| Même incident : le lanceur relançait sans fin des processus quand le port était pris | Il s'arrête en code 1 si rien n'a encore servi | avec le précédent |

## Documentation consultée

Celle livrée dans les paquets, aucune page web : `output` (standalone), `useTypeScriptCli`, `serverExternalPackages`, auto-hébergement (Next.js) ; `COPY` et `batch` (README de `postgres`) ; types de `@node-rs/argon2`. Code source de Next.js et de React lu pour `unstable_runtimeJS` et le coût du rendu.

## Décisions

Voir `LIVRAISON.md`. S'y ajoute : le profil montre que React encode séparément chaque nom et valeur d'attribut (environ 20 % du temps d'une page de liste). D'où des lignes stylées par leur place, sans classes.

## Mesures

Jeu d'un million de tâches, 16 connexions, 4 secondes par page, machine partagée à 4 cœurs, générateur de charge sur la même machine. Ce sont des ordres de grandeur : d'une série à l'autre, l'écart a atteint un tiers.

| Page | Requêtes/s | p50 | p99 |
|---|---|---|---|
| Tableau de bord | 664 | 21 ms | 55 ms |
| Liste, 50 tâches | 336 | 42 ms | 103 ms |
| Liste, ouvertes | 369 | 39 ms | 91 ms |
| Aujourd'hui | 333 | 45 ms | 96 ms |
| `GET /api/lists` | 1 832 | 7 ms | 26 ms |
| `GET /api/lists/{id}/tasks` | 1 194 | 12 ms | 30 ms |
| `POST /api/lists/{id}/tasks` | 1 389 | 10 ms | 31 ms |

- La page d'une tâche n'a pas été mesurée sous charge : le compte d'essai n'y avait pas accès, la série a mesuré des 404.
- Import : 8,8 s à 11 s selon la charge de la machine (19 s avec l'installation et la création de la base).
- Démarrage : 1,2 s base allumée ; 5,4 s avec la compilation.
- Mémoire des quatre processus : 420 Mo au repos, 800 Mo après charge. PostgreSQL : 300 à 510 Mo.
- Page d'une liste : 45 Ko, environ 3 Ko en gzip, aucun JavaScript.

## Taille

| | Fichiers | Lignes |
|---|---|---|
| TypeScript (`.ts`) | 17 | 842 |
| Composants et pages (`.tsx`) | 16 | 775 |
| CSS | 1 | 86 |
| SQL | 2 | 93 |
| Shell | 1 | 86 |
| Configuration (JSON, `.npmrc`, `.gitignore`) | 5 | 75 |
| SVG | 1 | 1 |
| **Total** | **43** | **1 958** |

Générés : `package-lock.json` (1 800 lignes) et une partie de `tsconfig.json`, complété par Next.js.

Dépendances directes : 8 (5 à l'exécution, 3 au développement). Paquets installés : 40, pour 107 dans le verrou, variantes d'autres plateformes comprises. `node_modules` : 532 Mo. Compilation : 84 Mo.
