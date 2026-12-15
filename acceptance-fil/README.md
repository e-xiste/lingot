# Suite d'acceptation de l'application Fil

Suite « boîte noire » : elle ne connaît que le contrat, `docs/11-fil-cahier-des-charges.md`, et juge une
livraison par HTTP. Elle ne suppose rien d'une pile. Les agents du banc d'essai ne la voient pas : seuls
les noms des tests en échec leur sont transmis.

## Prérequis

- Node 22 et Chrome (`/usr/bin/google-chrome`, ou `CHROME=<chemin>`). Les dépendances sont celles de la
  suite Todo (`acceptance/`) : `run.sh` les réutilise par un lien, sinon `npm ci` dans ce dossier.
- Une application importée avec `data/petit` et démarrée avec `MAIL_KEY`, la même valeur étant donnée à la suite.
- Le port 8099 libre : la suite y lance le bouchon du service e-mail.

## Jeux de données

```
tools/gen-data --out data/petit --small     # 60 comptes, 600 messages, 400 abonnements, 1 000 « j'aime »
tools/gen-data --out data/grand             # 100 000 / 1 000 000 / 2 000 000 / 1 000 000 (10 s, 207 Mo)
tools/check-data data/petit                 # contrôle indépendant du générateur
tools/check-data data/grand
tools/gen-data --out data/reduit --reduction 20   # grand jeu au vingtième, pour essayer le groupe volume
```

Même graine (`--seed`, 42 par défaut) et même taille : fichiers identiques octet pour octet. Tous les
instants précèdent le 1er décembre 2026. `data/` est ignoré par git : `users.csv` contient les mots de passe en
clair, et la suite les y lit. À côté du dossier, `<dossier>.cas.json` nomme les cas ; l'import ne le voit pas.

Petit jeu : `ana` (45 messages), `vingt` (20 tout juste), `muet` (rien), `vedette` (57 abonnés),
`cinquante` (50 tout juste), `curieux` (suit 55 comptes), `suiveur50` (en suit 50), `li_a`/`lixa`/`li_b`,
`tri1`/`tri_`/`tri_2`/`tria` (ordre des points de code), `mul01` à `mul25` (plus de 20 résultats), `casse` (adresse en
casse mêlée). Le message 1 a 45 réponses et 40 « j'aime », le message 2 a 20 réponses. Trois messages de suite
partagent la même seconde, et des messages au grand identifiant sont anciens : date d'abord, identifiant ensuite.
Les tests n'écrivent jamais sur les comptes du jeu : ils en créent de neufs, et se relancent sans réimporter.

## Lancer

```
<livraison>/run.sh import <chemin absolu de data/petit>
MAIL_KEY=cle PORT=8080 <livraison>/run.sh start

MAIL_KEY=cle ./run.sh functional     # F1 à F11
MAIL_KEY=cle ./run.sh security       # S1 à S7
MAIL_KEY=cle ./run.sh concurrence    # C1 à C4
MAIL_KEY=cle ./run.sh all            # les trois
MAIL_KEY=cle LIVRAISON=<dossier> ./run.sh slow    # L1 à L3, environ 20 minutes
MAIL_KEY=cle ./run.sh volume         # V1 à V3, exige data/grand importé
```

| Variable | Défaut | Rôle |
|---|---|---|
| `BASE_URL` | `http://localhost:8080` | L'application jugée |
| `MAIL_KEY` | obligatoire | La clé donnée à l'application |
| `MAIL_PORT` | 8099 | Port du bouchon ; s'il change, démarrer l'application avec `MAIL_URL=http://127.0.0.1:<port>/mail` |
| `DATA_DIR` | `data/petit`, `data/grand` pour `volume` | Le jeu importé |
| `LIVRAISON` | aucune | Dossier de la livraison (celui de son `run.sh`), pour `slow` |
| `PANNE_S` | 570 | Durée de la longue panne de L1-04, en secondes |
| `JS=1` | coupé | Navigue avec JavaScript, à titre indicatif : un envoi intercepté par script n'est pas une navigation, et la suite en attend une |
| `CONNEXIONS`, `DUREE_S`, `STRICT=1` | 64, 15, non | Groupe `volume` |

Rapport JSON par fonctionnalité sur la sortie standard et dans `report.json` (`report-slow.json`, `report-volume.json`) ; un
test sauté figure dans `skipped_tests` et n'est ni réussi ni échoué.

**`slow` avec `LIVRAISON` vide les données.** La suite lance elle-même `run.sh import` puis `run.sh start` sur le port de
`BASE_URL` (journal : `test-results/livraison.log`), redémarre l'application (SIGTERM au groupe de processus, SIGKILL
après 30 s), et l'arrête à la fin. Arrêter d'abord toute application qui écoute sur ce port, puis réimporter avant un
autre groupe. Sans `LIVRAISON`, l'application doit déjà tourner, et L2 et L3 sont sautés.

**`volume` écrit dans les données** : réimporter `data/grand` avant chaque lancement. Les latences de la section 4 sont des
cibles (« visent ») : elles sont consignées dans `report-volume-mesures.json`, et ne font échouer un test qu'avec `STRICT=1`.
Le générateur de charge tourne sur la même machine que l'application : comparer deux livraisons à conditions égales.
L'absence d'erreur, l'arrivée en 5 s et le blocage d'une seconde au plus font échouer V3 dans tous les cas.

## Bouchon du service e-mail

`tools/bouchon-mail` écoute `POST /mail` et garde la trace de chaque tentative. La suite le pilote par une socket Unix :
`ok` (200, 201, 202, 204 à tour de rôle), `fail` (500, 502, 503), `hang` (ne répond jamais), `stopped` (connexion
refusée). Lancé à la main sans `--control`, il accepte tout et écrit les envois sur la sortie standard.

## Correspondance exigence → test

| Exigence | Tests |
|---|---|
| 3.1 instants, longueur, retrait des blancs, ordre | F1-08, F1-09, F3-01 à F3-05, F5-02, F5-08 |
| 3.2 comptes | F1-01 à F1-14 |
| 3.3 e-mail : forme, une seule fois | F2-01 à F2-03 |
| 3.3 inscription en moins de 2 s malgré la panne | F2-04 à F2-06 |
| 3.3 reprise en moins de 60 s, pendant 10 minutes | F2-07, L1-01 à L1-04 |
| 3.3 reprise à travers un redémarrage | L2-01 à L2-04 |
| 3.3 l'import n'envoie rien, et vide les envois en attente | L3-01 |
| 3.4 messages, réponses, suppression | F3-01 à F3-15, F11-01, S4-01 |
| 3.5 abonnements | F4-01 à F4-08, F10-17, S4-02 |
| 3.5 fil, messages passés, délai de 5 s | F5-01 à F5-08, V3-01 |
| 3.6 « j'aime » et répétition sans effet | F7-01 à F7-04, F4-03, F10-04, F10-05 |
| 3.7 notifications | F8-01 à F8-12, F10-10 |
| 3.8 exactitude des compteurs | C1 à C4, F4-04, F10-06 |
| 3.9 recherche | F9-01 à F9-08, F10-11, F10-16 |
| 4 sécurité | S1 (échappement), S2 (CSRF), S3 (requêtes), S5 (cookie) |
| 4 volume | V1 (exactitude), V2 (latences), V3 (50 000 abonnés) |
| 4 exploitation, `run.sh` | L2-05, L3-01, L3-02 |
| Annexe A, règles communes | F1-15 à F1-18, F11-05 |
| Annexe A, listes paginées | F3-13, F4-05, F4-06, F5-06, F5-07, F8-09, S6 |
| A.1 fil en direct | F6-01 à F6-08, S1-03 |
| Section 1, sans JavaScript | F6-09, et tous les tests hors F6 et S1 |
| Annexe B, API | F10-01 à F10-19, S6, S7 |
| Annexe C, import | F1-14, F1-19, F3-14, F4-04, F8-12, F10-06, L3 |
| F11 cloisonnement | F11-01 à F11-05, S4, S6, S7 |

## Lectures tolérantes

- Un champ JSON en plus de ceux de l'annexe B est admis.
- Un refus par formulaire peut avoir n'importe quel statut, si `form-error` est affiché ; une action refusée est jugée à son effet.
- CSRF : les demandes forgées portent les cookies de la victime et les en-têtes d'un autre site. Une protection par jeton, par
  `Origin` ou par `Sec-Fetch-Site` convient ; s'en remettre au seul attribut `SameSite` du cookie ne suffit pas.
- Les fins de ligne `\r\n` et `\n` sont tenues pour égales, et aucun test ne compte un texte long qui en contient.
- L'ordre de deux abonnements de la même seconde n'est pas jugé. Un compte n'a jamais plus de 200 messages passés dans les tests de fil du petit jeu.

## Ce qui n'est pas testé

- Le hachage des mots de passe et son coût, les requêtes paramétrées, la configuration de production, `LIVRAISON.md` : à relire dans le code.
- La durée de l'import : à chronométrer à part.
- L'arrêt brutal (SIGKILL, coupure de courant) : seul un arrêt propre est joué.
- Les reprises au-delà de la durée de `PANNE_S`, et un redémarrage au milieu d'une panne de 10 minutes.
- Le format d'une adresse e-mail, les blancs autour de l'identifiant public, la page `/search?q=` au terme vide.
- La reprise du fil en direct après une coupure de réseau ou un redémarrage, et son comportement sur les pages suivantes.
- La suppression d'un message entre deux pages d'une liste.
