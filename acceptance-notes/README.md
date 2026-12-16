# Suite d'acceptation de l'application Notes

Suite « boîte noire » : elle ne connaît que le contrat, `docs/12-notes-cahier-des-charges.md`, et juge une
livraison par HTTP. Elle ne suppose rien d'une pile. Les agents du banc d'essai ne la voient pas : seuls
les noms des tests en échec leur sont transmis.

## Prérequis

- Node 22 et Chrome (`/usr/bin/google-chrome`, ou `CHROME=<chemin>`). Les dépendances sont celles de la
  suite Todo (`acceptance/`) : `run.sh` les réutilise par un lien, sinon `npm ci` dans ce dossier.
- Une application importée avec `data/petit` et démarrée (groupes `functional`, `security`, `concurrence`).

## Jeux de données

```
tools/gen-data --out data/petit --small     # 40 comptes, 30 carnets, 120 membres, 500 notes, 800 mots-clés
tools/gen-data --out data/grand             # 50 000 / 100 000 / 300 000 / 1 000 000 / 1 500 000 (15 s, 600 Mo)
tools/check-data data/petit                 # contrôle indépendant du générateur
node --max-old-space-size=6000 tools/check-data data/grand
tools/gen-data --out data/reduit --reduction 20   # grand jeu au vingtième, pour essayer le groupe volume
```

Même graine (`--seed`, 42 par défaut) et même taille : fichiers identiques octet pour octet. Tous les
instants précèdent le 1er décembre 2026 ; les dates de rappel sont passées (2023 à 2026) ou futures (2030 à
2033). `data/` est ignoré par git : `users.csv` contient les mots de passe en clair, et la suite les y lit.
À côté du dossier, `<dossier>.cas.json` nomme les cas ; l'import ne le voit pas.

Petit jeu : `ana` (owner de 14 carnets, editor de `partage`, reader de `lecture`, plus de 50 rappels), `casse`
(adresse en casse mêlée), `seul` (aucun carnet), `voisin` (owner du carnet `secret`, dont `ana` n'est pas membre),
des noms affichés à guillemets, virgules et balisage. Le carnet `grand` a 150 notes (des épinglées, des instants
égaux, des identifiants sans rapport avec la date), `vingt` en a 20 tout juste, `vide` aucune. Les noms des carnets
d'`ana` couvrent l'ordre des points de code (`1er`, `<b>`, majuscules, `_`, minuscules, `Été`, `Ｚénith` en pleine
chasse, `🗒` hors du plan de base, deux homonymes). Notes nommées : balisage, multiligne, texte vide, jokers
littéraux `x_10%*`, texte long, dix mots-clés. Le mot rare `zygomatique` est dans plus de 20 notes d'`ana`, en
titre, en majuscules ou au milieu d'un mot, et dans des carnets où elle n'est pas. Mots-clés accentués (`été`,
`ñandú`, `привет`).

Grand jeu : le carnet 1 a 5 000 membres et 200 000 notes ; textes de 400 caractères en moyenne, faits de mots
fréquents, avec de rares `quetzal`, `zinzolin`, `grimoire` ; 0,2 % de notes épinglées, 3 % de rappels ; un mot-clé
rare (`éphémère`) parmi 41. Le carnet 2 (150 notes) et un compte membre du carnet partagé et d'une centaine
d'autres servent d'échantillons : leurs attentes sont dans `grand.cas.json`.

Les tests n'écrivent jamais sur les lignes du jeu (sauf `slow`, qui réimporte) : ils créent des comptes neufs,
et se relancent sans réimporter.

## Lancer

```
<livraison>/run.sh import <chemin absolu de data/petit>
PORT=8080 <livraison>/run.sh start

./run.sh functional     # F1 à F11
./run.sh security       # S1 à S8
./run.sh concurrence    # C1 à C4
./run.sh all            # les trois
LIVRAISON=<dossier> ./run.sh slow    # L1 et L2 : la suite importe, démarre, arrête elle-même
./run.sh volume         # V1, exige data/grand importé
```

| Variable | Défaut | Rôle |
|---|---|---|
| `BASE_URL` | `http://localhost:8080` | L'application jugée |
| `DATA_DIR` | `data/petit`, `data/grand` pour `volume` | Le jeu importé |
| `LIVRAISON` | aucune | Dossier de la livraison (celui de son `run.sh`), pour `slow` |
| `JS=1` | coupé | Navigue avec JavaScript, à titre indicatif : un envoi intercepté par script n'est pas une navigation |
| `TARGET_WAIT_MS` | 2 000 (120 000 pour `slow`) | Attente de la cible au démarrage |

Rapport JSON par fonctionnalité sur la sortie standard et dans `report.json` (`report-slow.json`,
`report-volume.json`) ; un test sauté figure dans `skipped_tests` et n'est ni réussi ni échoué.

**`slow` avec `LIVRAISON` vide les données.** La suite lance elle-même `run.sh import` puis `run.sh start` sur le port
de `BASE_URL` (journal : `test-results/livraison.log`), redémarre l'application (SIGTERM au groupe de processus,
SIGKILL après 30 s), et l'arrête à la fin. Arrêter d'abord toute application qui écoute sur ce port, puis réimporter
avant un autre groupe. Sans `LIVRAISON`, les deux tests sont sautés.

**`volume` juge l'exactitude seulement** (compteurs, ordres, pagination complète, recherche, rappels) ; les latences de
la section 4 sont mesurées par l'outil de mesure comparée, pas ici.

## Correspondance exigence → test

| Exigence | Tests |
|---|---|
| 3.1 longueurs en points de code, retrait des blancs, fins de ligne | F1-05, F2-02, F4-02, F4-03, F9-06 |
| 3.1 minuscules simples, ordre des points de code | F2-03, F2-04, F3-09, F6-02, F6-05, F8-01 |
| 3.2 comptes | F1-01 à F1-10 |
| 3.3 carnets, rôles, droits | F2, F3, F11, S4 |
| 3.3 invitation, rôle, retrait, départ, transfert | F3-01 à F3-08 |
| 3.3 suppression en cascade | F2-07, F9-07 |
| 3.4 notes et versions | F4, F5 |
| 3.4 modification concurrente | F5-04, F5-05, C1, C2 |
| 3.5 épingles, mots-clés, ordre, filtres | F4-06, F6 |
| 3.6 rappels | F7 |
| 3.7 recherche | F8, S3-02 |
| 3.8 pièces jointes | F9, S5 |
| 3.9 exactitude sous actions simultanées | C1 à C4 |
| 4 sécurité | S1 (échappement), S2 (CSRF), S3 (requêtes), S6 (cookie) |
| 4 exploitation, `run.sh` | L1, L2 |
| Annexe A, règles communes | F1-11 à F1-13, F11-05, F11-06 |
| Annexe A, listes paginées | F4-06 à F4-08, F5-01, F7-04, F8-03, S8 |
| Annexe B, API | F10, et les appels d'API de tous les groupes |
| Annexe C, import | F1-10, F1-14, F2-04, F3-10, F4-10, F5-09, F6-07, L1, V1 |
| F11 cloisonnement | F11, S4, S5, S7, S8 |

## Lectures tolérantes

- Un champ JSON en plus de ceux de l'annexe B est admis. L'adresse de `/api/me` est comparée sans la casse.
- Un refus par formulaire peut avoir n'importe quel statut, si `form-error` est affiché ; une action refusée est jugée à
  son effet. Un fichier trop gros : `form-error` ou statut 413.
- Une page cachée (non-membre, inexistante) : 404 ou 403. Un anonyme : redirection vers `/login`, 401 ou 403.
- CSRF : les demandes forgées portent les cookies de la victime et les en-têtes d'un autre site. Une protection par jeton,
  par `Origin` ou par `Sec-Fetch-Site` convient ; s'en remettre au seul attribut `SameSite` du cookie ne suffit pas.
- Un curseur altéré ou pris dans la liste d'un autre : 200 (sans fuite) ou 400. Seuls des curseurs grossièrement mal
  formés (`!!!`, octet nul, JSON tronqué) doivent répondre 400 `invalid`.
- Le bouton `keyword-remove` est cherché dans l'ordre des mots-clés de la note (un par mot-clé).
- Une version future dans `PUT` (au-delà de la courante) n'est pas jugée : seule une version dépassée l'est (409).
- Deux restaurations simultanées de la même version peuvent chacune enregistrer une version (la restauration n'a pas de
  contrôle de concurrence) ; seuls l'unicité et l'enchaînement des numéros sont jugés.
- Les fins de ligne `\r\n` et `\n` sont tenues pour égales à l'affichage ; les blancs de mise en page sont réduits.

## Ce qui n'est pas testé

- Le hachage des mots de passe et son coût, les requêtes paramétrées, la configuration de production, `LIVRAISON.md` : à relire dans le code.
- La durée de l'import et les latences : à mesurer à part.
- La survie des sessions et des jetons à un redémarrage (ils peuvent survivre ou non) ; l'arrêt brutal.
- Le sigma final grec et les autres minuscules contextuelles ; l'adresse `a@b@c`.
- La validité des jetons après une déconnexion.
