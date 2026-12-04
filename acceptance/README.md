# Suite d'acceptation de l'application Todo

Suite « boîte noire » : elle ne connaît que le contrat (`docs/04-todo-cahier-des-charges.md`,
annexes A, B, C) et ce que `docs/05-tests-et-mesures.md` demande de vérifier.

## Prérequis

- Node 22, puis dans ce dossier : `npm ci && npx playwright install chromium`
- Charge : `tools/load/install-k6` (télécharge k6 v2.4.0 dans `tools/bin/`, empreinte vérifiée)

Versions épinglées : `@playwright/test` 1.65.2, `typescript` 7.0.2, `@types/node` 22.20.7, k6 v2.4.0.

## Tests

```
BASE_URL=http://localhost:8080 ./run.sh functional   # F1 à F10
BASE_URL=http://localhost:8080 ./run.sh security     # S1 à S8
BASE_URL=http://localhost:8080 ./run.sh all          # les deux
BASE_URL=http://localhost:8080 ./run.sh volume       # facultatif : exige le jeu importé
```

Sortie standard et `report.json` : par fonctionnalité, `passed` et la liste `failed` des tests en
échec (`report-volume.json` pour le groupe volume). Le journal de Playwright va sur la sortie
d'erreur. Code de sortie non nul au moindre échec. Si rien n'écoute sur `BASE_URL`, tout échoue
aussitôt et le rapport reste bien formé.

Variables : `WORKERS` (4 fichiers de front par défaut), `JS=1` (navigateur avec JavaScript ; par
défaut il est coupé, le contrat disant que les pages fonctionnent sans), `VOLUME_USER` (numéro de
l'utilisateur du jeu pour le groupe volume, défaut 1).

Chaque test crée ses utilisateurs par `/signup` (adresses uniques) : aucun ordre, aucun jeu requis.
Vérifications utiles : `npm run typecheck`, `npm run list`.

## Jeu de données

```
tools/gen-data --seed 42 --out ../jeux/complet            # 1 000 000 de tâches, environ 2 s
tools/gen-data --seed 42 --out ../jeux/petit --small      # cent fois plus petit
```

`--date AAAA-MM-JJ` fixe la date de génération (défaut : aujourd'hui UTC). Mêmes graine, date et
taille : fichiers identiques octet pour octet. Mots de passe : `motdepasse-<n>` sans zéros de tête
(`user0042@example.test` / `motdepasse-42`).

## Charge et relevés

```
tools/load/run-all --livraison lingot --data ../jeux/complet \
    --delivery <dossier de la livraison> --pattern '<motif des processus>' --data-path <données sur disque>
```

Avec `--delivery`, `run-all` chronomètre `./run.sh import`, puis `./run.sh start` jusqu'à la
première réponse 200, mesure, et arrête l'application. Sans `--delivery`, l'application doit déjà
tourner (import et démarrage à froid non mesurés). Il prépare l'échantillon (`prepare`), ouvre les
sessions et crée les jetons (`sessions.mjs`, par les formulaires réels), puis joue P1 à P5, A1 à A3
et M1 à 1, 16 et 64 connexions : 30 s d'échauffement, 60 s de mesure, 3 répétitions, médiane
(environ 2 h 05 au complet). Résultat : `mesures/<date>-<livraison>.json` à la racine du dépôt.
Une mesure à plus de 0,1 % d'erreurs est marquée invalide.

Essai court : `--levels 1,8 --warmup 1 --duration 3 --reps 1`. Toutes les options : `run-all --help`.

Outils séparés : `tools/load/releves machine|memory|disk|import|cold-start`,
`node tools/load/page-weight.mjs`, `tools/bin/k6 run ... tools/load/scenarios.js`.
