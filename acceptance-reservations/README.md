# Suite d'acceptation de l'application Réservations

Suite « boîte noire » : elle ne connaît que le contrat, `docs/09-reservations-cahier-des-charges.md`
(sections 2 à 4, annexes A à D), et juge une livraison par HTTP. Elle ne suppose rien d'une pile.

## Prérequis

- Node 22. Les dépendances sont celles de la suite Todo (`acceptance/`) : si elles y sont déjà
  installées, `run.sh` les réutilise par un lien. Sinon, dans ce dossier :
  `npm ci && npx playwright install chromium`.
- Une application démarrée avec la variable `TEST_TOKEN` (annexe C), et la même valeur donnée à la suite.

Versions épinglées : `@playwright/test` 1.65.2, `typescript` 7.0.2, `@types/node` 22.20.7.

## Jeux de données

```
tools/gen-data --out data/petit --small     # 20 utilisateurs, 6 prestations, 4 codes, 200 réservations
tools/gen-data --out data/grand             # 20 042 / 50 / 100 / 200 000, environ une seconde
tools/check-data data/petit                 # contrôle de cohérence, indépendant du générateur
tools/check-data data/grand
```

Mêmes graine (`--seed`, 42 par défaut) et taille : fichiers identiques octet pour octet. Les jeux sont
datés autour d'une **date de référence fixe**, le lundi 1er mars 2027 à 08:00 UTC
(`2027-03-01T08:00:00Z`), que la suite pose par l'horloge de test avant chaque test.

`data/` est ignoré par git : il contient les mots de passe en clair des comptes (colonne `password`
de `users.csv`), tirés au hasard par le générateur. La suite les lit dans ce fichier pour se connecter.
À côté de chaque dossier, `<dossier>.cas.json` nomme les lignes dont les tests ont besoin ; il n'est
pas dans le dossier, l'import ne voit donc que les quatre fichiers CSV.

`check-data` relit les CSV avec son propre analyseur et vérifie : volumes de l'annexe D, unicité,
références (client, staff, prestation, code), bornes des prestations et des codes, horaires et quarts
d'heure, montants selon la section 3.3, état et motif, date des rappels, aucun chevauchement entre
réservations `pending` ou `confirmed` d'un même membre du personnel, utilisations de chaque code sous
son maximum et avant sa date limite, zone laissée libre aux tests, et la présence de chaque cas nommé.

### Cas du petit jeu

Comptes : `admin01@example.test` (id 1), `staff01` à `staff03` (ids 2 à 4), `client001` à `client016`
(ids 5 à 20). L'administrateur a un identifiant plus petit que le personnel : « le `staff` de plus
petit identifiant » est le 2.

| Prestation | id | Durée | Prix | |
|---|---|---|---|---|
| Vidange | 1 | 45 min | 1990 | les exemples d'arrondi du sujet |
| Diagnostic | 2 | 15 min | 1999 | |
| Conseil | 3 | 30 min | 0 | prix nul |
| Montage complet | 4 | 240 min | 1 000 000 | bornes hautes, `10000,00 €` |
| Entretien | 5 | 60 min | 4500 | |
| Ancien forfait | 6 | 30 min | 1500 | **inactive**, avec une réservation existante |

Les noms de prestations sont sans accent et l'ordre par nom diffère de l'ordre par identifiant.

| Code | | |
|---|---|---|
| `HIVER25` | 25 %, sans limite | le seul code valable |
| `EXPIRE10` | 10 %, date limite la veille de la référence | **expiré**, 2 utilisations |
| `EPUISE50` | 50 %, 3 utilisations sur 3 (dont une annulée) | **épuisé** |
| `INACTIF20` | 20 %, date limite à venir | **inactif**, 1 utilisation |

Réservations nommées (`data/petit.cas.json`, identifiants 1 à 26) :

| Cas | Ce qu'il porte |
|---|---|
| `pending_fresh` | `pending`, créée il y a 30 minutes, dans 3 jours |
| `pending_old` | `pending`, créée il y a 3 heures : la tâche planifiée l'expire |
| `pending_started` | `pending` dont le début est passé (la veille) : la tâche planifiée l'expire |
| `confirmed_far` | `confirmed`, dans 10 jours : le client peut encore annuler |
| `confirmed_soon` | `confirmed`, aujourd'hui 14:00 (moins de 24 h), sans rappel, staff 2 |
| `confirmed_reminded` | `confirmed`, aujourd'hui 16:00, `reminded_at` rempli, staff 3 |
| `confirmed_past` | `confirmed`, il y a 7 jours |
| `cancelled_client`, `cancelled_staff`, `cancelled_expired` | les trois motifs d'annulation |
| `with_code` | 1990 à 25 % : remise 498, total 1492 (l'exemple JSON du sujet) |
| `old_price` | prix repris du fichier (1800), différent du prix courant de la prestation |
| `quoted_client` | client 20, `Dupont, Jean "JD"` : virgule et guillemets dans le CSV |
| `inactive_service` | réservation confirmée d'une prestation inactive |
| `exhausted_use_1` à `_3`, `expired_code_use_1`, `_2`, `inactive_code_use` | les utilisations des codes |
| `cancelled_then_rebooked`, `rebooked` | un créneau annulé puis repris : deux lignes, même intervalle |
| `planning_1` à `_3`, `planning_cancelled` | staff 2, dix jours plus tôt : 300 minutes, 56 %, une annulée |

Et aussi : le client 5 a exactement 60 réservations (deux pages) et le client 6 exactement 50 (une
page pleine, sans `next-page`) ; eux seuls ont « martin » dans leur nom (`Ana Martin`, `Luc MARTIN`),
soit 110 résultats de recherche ; le client 19 n'a aucune réservation ; plusieurs réservations du
client 5 ont le même début (tri par identifiant). Aujourd'hui et demain ne portent que des cas
nommés confirmés. **Les jours +15 à +60 sont entièrement libres** : c'est là que les tests réservent.

Le grand jeu couvre du jour −700 au jour +49 (40 membres du personnel, 6 ou 7 réservations par
personne et par jour, identifiants sans rapport avec les dates), laisse libres les jours +50 à +60,
et donne 300 réservations au premier client (`client00001@example.test`).

## Lancer

```
<livraison>/run.sh import <chemin absolu de data/petit>      # avant CHAQUE lancement
TEST_TOKEN=secret <livraison>/run.sh start

TEST_TOKEN=secret ./run.sh functional   # F1 à F12
TEST_TOKEN=secret ./run.sh security     # S1 à S10
TEST_TOKEN=secret ./run.sh all          # les deux
TEST_TOKEN=secret ./run.sh slow         # un test, jusqu'à 90 s d'attente en horloge réelle
TEST_TOKEN=secret ./run.sh volume       # exige data/grand importé à la place du petit jeu
```

Variables : `BASE_URL` (défaut `http://localhost:8080`), `TEST_TOKEN` (obligatoire), `DATA_DIR`
(dossier du jeu importé ; défaut `data/petit`, `data/grand` pour `volume`), `JS=1` (navigateur avec
JavaScript ; par défaut il est coupé, le contrat disant que les pages fonctionnent sans).
Vérifications utiles : `npm run typecheck`, `npm run list`.

### Ce que la suite retient pour que les tests ne se gênent pas

- **Un seul test à la fois** (`workers: 1`) : l'horloge de test et la boîte d'envoi valent pour
  l'application entière. Chaque test commence par fixer l'horloge à la date de référence ; chaque
  fichier la rend réelle en finissant (`{"now": null}`), et la fin du lancement aussi.
- **Chaque test crée ses propres clients** par `/signup` (adresses uniques) et **prend ses propres
  créneaux** dans la zone libre du jeu, jamais rendus (`lib/slots.ts` : une journée entière d'un
  membre du personnel, ou un bloc de minutes dans une journée partagée). Les prestations et codes
  créés par un test portent un nom unique ; ceux du jeu ne sont jamais modifiés.
- Les comptes du jeu (`staff`, `admin`, quelques clients) ne servent qu'à lire, confirmer ou annuler
  les réservations créées par le test. Du jeu, les tests n'attendent que ce qui ne change pas :
  réservations passées, confirmées ou annulées.
- La boîte d'envoi est vidée avant chaque comptage. La tâche planifiée traite toute l'application :
  avant de compter `expired` et `reminded`, un test épuise ce qu'elle aurait à faire aux instants
  qu'il va utiliser, puis recule l'horloge pour créer ses réservations.
- **Le jeu se réimporte avant chaque lancement**, parce que les créneaux pris ne sont pas rendus.
  Seule exception : `functional` puis `security` s'enchaînent sans réimport (jours distincts).
- La suite se met en place par l'API JSON (jeton créé par `/settings`). Une livraison dont
  `POST /api/bookings` ne marche pas échoue donc largement ; les pages de réservation ont leurs
  propres tests dans F6.
- La date de référence est dans le futur. Passé le 1er mars 2027, l'horloge réelle, rendue un instant
  entre deux fichiers, pourrait laisser la tâche automatique expirer des réservations du jeu : il
  faudra alors déplacer `REF` dans `tools/gen-data` et `lib/env.ts`.

## Lire le rapport

Sortie standard et `report.json` : par fonctionnalité (`F1` à `F12`, `S1` à `S10`), `passed`, `total`
et la liste `failed` des tests en échec ; `report-volume.json` et `report-slow.json` pour ces deux
groupes. Le journal de Playwright va sur la sortie d'erreur. Code de sortie non nul au moindre échec.
Si rien n'écoute sur `BASE_URL`, tout échoue aussitôt et le rapport reste bien formé.

| | Fichier | Couvre |
|---|---|---|
| F1 | `functional/f01-comptes` | inscription, connexion, déconnexion, redirections, accès par rôle |
| F2 | `f02-mot-de-passe-oublie` | réponse identique, 60 minutes pile, usage unique, invalidation, sessions fermées |
| F3 | `f03-page-publique` | feuille de style, ni script ni style, catalogue trié, montants |
| F4 | `f04-administration` | prestations et codes : création, bornes, tri, bascule, modification sans effet sur l'existant |
| F5 | `f05-disponibilites` | les cinq conditions d'un créneau libre, pages et API, valeurs par défaut |
| F6 | `f06-reservations` | réservation, arrondi, codes, créneau pris, transitions et limites exactes, listes, concurrence |
| F7 | `f07-pieces-jointes` | type au contenu, tailles, nombre, octets identiques, en-têtes, droits |
| F8 | `f08-emails` | forme et contenu de chaque e-mail, ordre, `sent_at`, boîte d'envoi |
| F9 | `f09-tache-planifiee` | horloge, expiration, rappel unique, ordre, valeurs exactes, seconde exécution |
| F10 | `f10-espace-du-personnel` | liste, pagination, recherche, planning, taux d'occupation, chiffre d'affaires |
| F11 | `f11-api` | jetons, formes exactes, `limit` et `cursor`, tableau des erreurs |
| F12 | `f12-cloisonnement` | pages, pièces jointes et API d'un autre client |
| S1 | `security/s01-xss` | nom de client, de prestation, de fichier, terme de recherche, paramètres renvoyés |
| S2 | `s02-csrf` | formulaires rejoués sans jeton, depuis un autre site, avec le jeton d'une autre session |
| S3 | `s03-injection` | connexion, inscription, paramètres des pages et de l'API |
| S4 | `s04-ecriture-forgee` | écritures forgées par rôle, par propriétaire, hors délai, rôle à l'inscription |
| S5 | `s05-pieces-jointes` | jamais servi comme HTML, nom jamais un chemin, cloisonnement |
| S6 | `s06-cookie` | cookie de session `HttpOnly` |
| S7 | `s07-points-de-test` | `/_test/` : 404 sans le bon en-tête, et aucun effet |
| S8 | `s08-jeton-de-reinitialisation` | jeton non réutilisable, non devinable, propre à un compte |
| S9 | `s09-curseur` | curseur d'un autre ou falsifié : aucune fuite |
| S10 | `s10-api-jeton` | le jeton seul authentifie l'API, droits de son propriétaire |

## Choix d'interprétation

Là où le sujet laisse le choix, les deux réponses sont admises ; là où il se tait, la règle n'est pas
testée. Les choix faits :

1. **403 ou 404** partout où le sujet le dit (page sans le rôle, réservation ou pièce jointe d'un
   autre) ; par l'API, tout couple statut/code parmi 403/404 et `forbidden`/`not_found`.
2. **Fichier trop gros** : `form-error` ou 413 ; dans les deux cas rien n'est enregistré.
3. **Date passée** à `/services/{id}/slots` : le sujet ne dit pas si elle est « hors de la fenêtre ».
   Admis : 200 sans créneau, ou l'erreur (400 `invalid` par l'API). Le jour +61 doit être refusé.
4. **`next_cursor` à la dernière page** : quand la dernière page est exactement pleine, une page vide
   de plus est tolérée par l'API. Pour les pages HTML, le sujet est net : pas de `next-page`.
5. **Curseur mal formé** : 400 `invalid` par l'API (« paramètre mal formé ») ; sur les pages,
   seulement pas d'erreur 5xx et aucune ligne d'autrui.
6. **Formulaires en GET** (recherche, créneaux, période) : un refus se voit à `form-error`, comme
   pour les autres formulaires ; le statut HTTP de la page n'est pas jugé.
7. **Pièces jointes** : le champ `attachment-file` et le bouton `attachment-delete` sont attendus
   absents pour qui ne peut pas ajouter ou supprimer (personnel, réservation annulée, trois fichiers).
8. **`data-cancel-reason`** hors annulation : absent ou vide, les deux sont admis.
9. **Motif dans l'e-mail `booking_cancelled`** : le corps contient le mot `client`, `staff` ou `expired`.
10. **`code-percent`** : le premier entier du texte (`25` comme `25 %`). `code-max-uses`,
    `code-uses`, `stats-bookings` : l'entier seul. `code-valid-until` : la date seule, ou vide.
11. **« Réponse identique » de `/forgot`** : même chemin et même texte de page, l'adresse saisie masquée.
12. **Tri par nom** : vérifié seulement sur des noms sans accent, de même casse ; la collation est libre.
13. **Pages réservées au client** (`/bookings`, `/services/{id}/slots`, `/services/{id}/book`) :
    403 ou 404 pour le personnel et l'administrateur, comme toute page sans le rôle requis.
14. **`/` pour un utilisateur connecté** : c'est une page d'un utilisateur connecté, elle porte donc
    `logout` et `current-user`.
15. **API sans jeton mais avec un cookie de session** : 401, le jeton étant le seul moyen d'authentification.
16. **Période de 366 jours** : du jour J au jour J + 365 inclus, admise. Le refus est testé à 401
    jours, pas à la borne exacte.
17. **Contenu des fichiers** : de vrais fichiers minimaux, allongés par des octets quelconques ;
    `%PDF-` seul (5 octets) doit être accepté, puisque le type se reconnaît au début du contenu.
18. **CSRF** : jugé à l'effet. Requête venue d'un autre site sans les champs cachés secrets, puis de
    la même origine sans eux, puis avec les secrets d'une autre session quand ils se laissent
    substituer. La déconnexion compte parmi les formulaires.
19. **Longueurs** : comptées en caractères, y compris accentués (`é` × 100 est un nom valide).

Règles du sujet **non testées**, et pourquoi :

- Suspension des exécutions automatiques quand l'horloge est fixée (il faudrait attendre en temps
  réel ; seul le test `slow` attend, et il vérifie l'inverse).
- `./run.sh import` (vidage, absence d'e-mail), hachage des mots de passe, requêtes paramétrées,
  configuration de production, absence de limite de débit : hors de portée d'une boîte noire HTTP.
- Casse de l'adresse à la connexion et à `/forgot` ; code saisi en minuscules à la création d'un
  code ; `code` vide (`""`) par l'API ; nom de prestation affiché sur une réservation après un
  renommage ; sort d'un jeton d'API à la déconnexion ou au changement de mot de passe ; statut HTTP
  d'un lien de réinitialisation invalide : le sujet ne les fixe pas.
- L'exemple « 200 minutes donnent 37 » : aucune somme de durées (multiples de 15) ne fait 200. Le
  taux est testé à 90, 285, 300, 330 et 540 minutes.
