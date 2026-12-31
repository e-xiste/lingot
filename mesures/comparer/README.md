# Mesure comparée des démos

Mesure deux livraisons du même cahier des charges (une en Lingot, sa jumelle sur une pile classique) dans les mêmes conditions, puis écrit un compte rendu comparé. Le protocole reprend celui du POC d'origine (`docs/05-tests-et-mesures.md`, `acceptance/tools/load/`), par copie adaptée : rien n'est modifié sous `acceptance*/`.

## Ce qui est mesuré

Par livraison : import du grand jeu (durée, sortie de la livraison, taille sur disque), démarrage à froid jusqu'au premier 200 (par variante : base arrêtée, base lancée), mémoire résidente au repos et sous charge (tous les processus de la pile, base comprise), débit et latence (p50, p95, p99) par scénario et par niveau de concurrence, poids des pages dans Chromium (brut et transmis), taille du livrable (lignes écrites par type, dépendances, processus).

Résultats : `mesures/<date>-<démo>-<livraison>.json` (bruts, même schéma pour toutes les livraisons) et `mesures/<date>-<démo>.md` (tableaux comparés).

## Sur une machine partagée

Depuis le 31 décembre 2026, l'outil attend le calme avant l'import, les démarrages à froid et chaque tir (au plus 30 minutes) : aucun processus étranger au-dessus d'un quart de cœur au total. Un tir pendant lequel ce seuil est dépassé est refait, au plus cinq fois. Le résultat porte le compte (`machine_load.calme` : tirs refaits, secondes attendues, tirs restés perturbés).

## Relancer une campagne (Fil)

```sh
acceptance-fil/tools/gen-data --out jeux/fil-grand && acceptance-fil/tools/check-data jeux/fil-grand
LINGOT=/chemin/vers/lingot mesures/comparer/comparer campagne --demo fil --livraison lingot --data jeux/fil-grand --warmup 15 --duration 30
mesures/comparer/comparer campagne --demo fil --livraison symfony --data jeux/fil-grand --warmup 15 --duration 30
mesures/comparer/comparer rapport --demo fil
mesures/comparer/comparer arreter --demo fil --livraison symfony --liberer   # supprime les conteneurs jumeau-fil-pg et jumeau-fil-app
```

Huit scénarios à 1, 16 et 64 connexions, plus V1 (publication du compte aux 50 000 abonnés, une connexion, 5 publications par répétition, avec le délai d'arrivée dans le fil de 4 abonnés). `demos/fil/demo.js` dit quels comptes servent à quoi.

## Relancer une campagne (Notes)

```sh
acceptance-notes/tools/gen-data --out acceptance-notes/data/grand       # 15 s, 600 Mo
LINGOT=/chemin/vers/lingot mesures/comparer/comparer campagne --demo notes --livraison lingot --data acceptance-notes/data/grand --warmup 15 --duration 30
mesures/comparer/comparer campagne --demo notes --livraison symfony --data acceptance-notes/data/grand --warmup 15 --duration 30 --liberer
mesures/comparer/comparer rapport --demo notes
```

Seize scénarios à 1, 16 et 64 connexions : six pages (mes carnets, carnet aux 200 000 notes, carnet ordinaire, note, historique, rappels), la liste des notes par l'API, six recherches par l'API (mot rare, mot fréquent, deux mots ; par un membre du grand carnet et par un compte ordinaire) et trois écritures (création dans un carnet ordinaire, modification avec la version courante, création dans le grand carnet). Avant les tirs, 1 600 modifications par l'API donnent 26 versions aux notes d'historique. `--liberer` supprime les conteneurs et les volumes `jumeau-notes-*`. `demos/notes/demo.js` dit quels comptes servent à quoi.

## Relancer une campagne (Atlas)

```sh
node --max-old-space-size=6000 acceptance-atlas/tools/gen-data --out acceptance-atlas/data/grand   # 12 s, 43 Mo
LINGOT=/chemin/vers/lingot mesures/comparer/comparer campagne --demo atlas --livraison lingot --data acceptance-atlas/data/grand --warmup 15 --duration 30
mesures/comparer/comparer campagne --demo atlas --livraison symfony --data acceptance-atlas/data/grand --warmup 15 --duration 30 --liberer
mesures/comparer/comparer rapport --demo atlas
```

Dix-neuf scénarios à 1, 16 et 64 connexions : accueil, `/cities` par défaut, page du milieu pour chacun des quatre tris, grand pays (page 1 et page du milieu), recherche `q` d'un terme rare et d'un terme fréquent (page 1 seulement), page d'une ville (aperçu, chiffres), page du grand pays et d'un petit pays, deux suggestions, `/api/cities`, export CSV plafonné, et l'envoi d'une proposition (chaque client virtuel a son navigateur : il lit la page de la ville, puis envoie le formulaire avec son jeton CSRF). Atlas n'a pas de comptes : pas de `connexion` dans `demo.js` ; `sessionsAnonymes` prépare le navigateur qui a fait une proposition, pour peser la page de confirmation du retrait. `--liberer` supprime les conteneurs et les volumes `jumeau-atlas-*`. `demos/atlas/demo.js` dit quelles villes servent à quoi.

## Relancer une campagne (Todo)

La Todo du POC du 5 décembre 2026 : livraisons `poc/a` (Lingot) et `poc/b` (Symfony), gelées.

```sh
acceptance/tools/gen-data --seed 42 --date "$(date -u +%F)" --out jeux/todo-grand   # 2 s, 106 Mo
LINGOT=/chemin/vers/lingot mesures/comparer/comparer campagne --demo todo --livraison lingot --data jeux/todo-grand --warmup 15 --duration 30
mesures/comparer/comparer campagne --demo todo --livraison symfony --data jeux/todo-grand --warmup 15 --duration 30 --liberer
mesures/comparer/comparer rapport --demo todo
```

Les scénarios du POC (`acceptance/tools/load/scenarios.js`) à 1, 16 et 64 connexions : cinq pages (tableau de bord, page d'une liste, liste filtrée, aujourd'hui, tâche), deux lectures et une création par l'API, et le mélange M1 (80 % de lectures, 20 % de créations). L'échantillon est celui du POC (64 comptes, `acceptance/tools/load/prepare`, graine 1). « Aujourd'hui » et « en retard » se rapportent à la date de génération du jeu : générer le jeu le jour de la campagne (`--date`).

`poc/` étant gelé, les deux livraisons passent par un emballage, `demos/todo/emballage-{lingot,symfony}.sh`, qui en sert une copie dans `.travail/livraison-todo-*` avec le `run.sh` de la livraison : côté Lingot, seul le port de `lingot.toml` change (8108) et `LINGOT` est mis dans le `PATH` sous le nom `lingot` ; côté Symfony, rien ne change dans la copie : conteneur `jumeau-todo-pg`, volume `jumeau-todo-pgdata`, port 5440 et `DATABASE_URL` passent par l'environnement, FrankenPHP 1.14.1 (statique, PHP 8.6) et `vendor/` sont installés par `preparer`, l'image `postgres:18` est celle du POC. Avant l'import, `base-neuve` supprime la base puis la relance vide, hors chronométrage. `--liberer` supprime le conteneur et le volume.

## Relancer une campagne (Réservations)

```sh
acceptance/tools/load/install-k6                                   # k6 épinglé, empreinte vérifiée
(cd acceptance && npm ci && npx playwright install chromium)       # si Playwright n'est pas déjà là
acceptance-reservations/tools/gen-data --out jeux/reservations-grand

# Une livraison à la fois ; l'autre est arrêtée, base comprise.
LINGOT=/chemin/vers/lingot mesures/comparer/comparer campagne --demo reservations --livraison lingot  --data jeux/reservations-grand
mesures/comparer/comparer campagne --demo reservations --livraison symfony --data jeux/reservations-grand
mesures/comparer/comparer rapport --demo reservations

mesures/comparer/comparer arreter --demo reservations --livraison symfony --liberer   # supprime le conteneur de base
```

La campagne vérifie d'abord que rien ne répond sur le port, relève la charge de la machine, puis enchaîne : import, démarrages à froid, sessions par les formulaires réels, poids des pages, mémoire au repos, tirs, mémoire après charge. Avant chaque tir, elle attend que l'application réponde de nouveau à `url_froid` (au plus 10 minutes) : des requêtes de plusieurs secondes abandonnées par k6 peuvent encore l'occuper ; une attente de 3 s ou plus est notée dans le compte rendu. À la fin elle arrête l'application par le PID de son groupe de processus, puis la base (`arreter_base`). `--liberer` lance aussi les commandes `liberer` (suppression de la base). Options : `comparer --help` (`--warmup`, `--duration`, `--reps`, `--levels`, `--scenarios`, `--skip-import`, `--date`).

Des observations écrites à la main pour une campagne (réductions, contrôles faits à côté) vont dans `demos/<démo>/notes-<date>.md` : `rapport` les reprend dans une section à part.

Défauts : 20 s d'échauffement, 40 s de mesure, 3 répétitions, niveaux 1, 16 et 64 (Réservations, 11 scénarios : environ 105 minutes par livraison ; la campagne du 15 décembre 2026 a pris `--warmup 15 --duration 30` pour tenir en 90 minutes). Une mesure à plus de 0,1 % d'erreurs est marquée invalide. Le générateur de charge tourne sur la machine mesurée : le compte rendu le dit.

## Publier la comparaison sur le site

1. Copier `site/compare/reservations.json`, `reservations.fr.html` et `reservations.en.html` sous le nom de la démo ; dans le `.json`, donner la campagne (`mesures`), la page (`demos-<démo>`), les adresses en ligne (vide tant qu'une version n'est pas servie) et les libellés des scénarios et des pages dans les deux langues ; dans les deux pages, réécrire le texte et le tableau de développement.
2. `python3 site/compare.py` remplace les blocs `{{cmp ...}}` (tableaux, barres ; liste en tête du script) par les chiffres des deux JSON et écrit `site/pages/{fr,en}/demos-<démo>.html`. Ajouter à la main l'encart `<aside class="versus">` de `site/pages/{fr,en}/demos.html`.
3. `python3 site/build.py && python3 scripts/check-site.py` (refuse une page produite qui n'est plus à jour, une section manquante, un lien vers une jumelle absente de `SYMFONY_LIVE`), puis `python3 examples/lingot-run/tools/import.py`.

## Ajouter une démo

Créer `demos/<démo>/` avec trois sortes de fichiers.

1. **`demo.js`**, commun aux livraisons de la démo. Il exporte :
   - `nom`, `titre`, `contrat` ;
   - `jeu` : `fichiers` attendus dans le dossier du jeu, `description` ;
   - `env` : variables données à toutes les livraisons et à k6 (par exemple `TEST_TOKEN`) ;
   - `scenarios` : `[{ id, titre, ecriture?, niveaux?, iterations?, extras? }]` (les scénarios d'écriture passent en dernier) et `k6`, chemin du fichier de scénarios. `niveaux` restreint les niveaux de concurrence d'un scénario ; `iterations` remplace le tir à durée fixe par un nombre d'itérations par utilisateur virtuel, sans échauffement (le faire dans `setup()`), le débit étant rapporté à la durée réelle ; `extras` : `{ x_nom: libellé }`, tendances k6 propres au scénario (métriques nommées `x_*`), reprises dans le compte rendu (« Mesures propres à la démo ») ;
   - `connexion` et `jeton` : `data-testid` du formulaire de connexion et de la page qui crée un jeton d'API ; sans `connexion`, aucune session n'est ouverte par formulaire (démo sans comptes) ;
   - `sessionsAnonymes({ baseUrl, env, params })`, facultatif : rend des sessions de visiteur (`{ role, cookies, … }`) préparées par la démo ; un `{clé}` dans l'URL d'une page à peser est remplacé par le champ de la session de son rôle ;
   - `echantillon(dossierDuJeu)` : rend `{ comptes, params, pages }`, tirés du jeu sans hasard. `comptes` : `[{ email, password, role, … }]` ; `params` : paramètres passés aux scénarios ; `pages` : `[{ id, titre, url, role }]`, les pages à peser ;
   - `apresDemarrage({ baseUrl, env })`, facultatif (horloge de test, par exemple) ;
   - `apresSessions({ baseUrl, env, sessions, params })`, facultatif : écritures préalables, identiques pour toutes les livraisons, faites après l'ouverture des sessions et avant la pesée des pages (Fil : notifications à lire). Rend une liste de notes, reprises dans le compte rendu ;
   - `limites` : limites de mesure propres à la démo, reprises dans le compte rendu.
2. **`scenarios.js`**, pour k6. Il importe `../../lib/k6-harnais.js` (phases, métriques, résumé) et exporte `options`, `setup`, `warmup`, `measure`, `handleSummary`, plus `pivot` si un scénario d'écriture a besoin d'un état neuf entre l'échauffement et la mesure. Il lit les sessions et `params` dans le fichier `SESSIONS`, et `WRITE_SEQ`, numéro de l'exécution d'écriture, unique depuis le dernier import (pour ne jamais écrire deux fois au même endroit).
3. **`<livraison>.json`**, un par livraison :

| Clé | Rôle |
|---|---|
| `nom`, `titre`, `pile` | Nom de fichier, nom affiché, description de la pile |
| `dossier`, `port` | Dossier de la livraison (relatif au dépôt), port d'écoute (donné par `PORT`) |
| `env` | Variables propres à la livraison ; `{env:NOM}` reprend une variable de l'appelant et l'exige |
| `preparer` | Commandes hors mesure, lancées d'abord (téléchargements, installation des dépendances) |
| `avant_import` | Commandes lancées avant l'import, pour partir du même état (base supprimée) |
| `importer`, `demarrer` | Commandes, lancées dans le dossier ; `{data}` est le dossier du jeu |
| `url_froid`, `froid` | URL attendue en 200 et variantes du démarrage à froid : `[{ id, titre, avant: [commandes] }]` |
| `processus` | Groupes à peser : `{ nom: { arbre: true } }` (le processus lancé et ses descendants) ou `{ motifs: [regex de ligne de commande] }` (base de données) |
| `disque` | `[{ nom, chemin }]` ou `[{ nom, commande }]` (rend des octets) ; `compte: false` pour un détail hors total |
| `arreter_base`, `liberer` | Commandes d'arrêt de la base (données gardées) et de suppression |
| `livrable` | `exclure` (documents), `genere` (fichiers d'un outil, comptés à part), `dependances` (`fichier`, `dossier` + `paquets`, ou `image` Docker), `prerequis` |

## Fichiers

| Fichier | Rôle |
|---|---|
| `comparer` | Moteur : `campagne`, `rapport`, `arreter` |
| `lib/releves.js` | Machine, charge, mémoire par groupe (RSS, Pss, cgroup du conteneur), disque, import, démarrage à froid |
| `lib/k6-harnais.js` | Harnais k6 commun |
| `lib/sessions.mjs`, `lib/page-weight.mjs`, `lib/navigateur.mjs` | Sessions par formulaire et pesée des pages dans Chromium (Playwright de `acceptance/`) |
| `lib/livrable.js`, `lib/rapport.js`, `lib/csv.js` | Taille du livrable, compte rendu comparé, lecture des CSV (`each` lit par morceaux : un fichier de plus de 512 Mio passe) |
| `.travail/` | État d'une campagne (journal de l'application, PID, compteur des exécutions d'écriture) ; hors git |
