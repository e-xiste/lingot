# Tests d'acceptation et mesures

La suite juge une livraison en boîte noire, par le navigateur et par HTTP. Elle ne connaît que le contrat du cahier des charges (annexes A, B et C), jamais la pile technique. La même suite jugera l'application Lingot et l'application de la pile classique.

## Règle de gel

La suite et le générateur de données s'écrivent au jalon 1, avant le framework. Ils sont ensuite gelés (tag `suite-gelee`). Une correction n'est admise que pour un défaut du test lui-même, avec une entrée datée dans `docs/08-decisions.md`.

Pendant le POC, la suite est cachée aux deux agents. Ils ne reçoivent que le nom des tests en échec.

## Organisation

```
acceptance/
  functional/     F1 à F10, un fichier par fonctionnalité
  security/       S1 à S8
  tools/gen-data  générateur de données déterministe
  tools/load      scénarios de charge
  run.sh          lance une suite contre BASE_URL
```

- Tests de pages : Playwright, navigateur sans interface. Vérifie d'abord sa disponibilité et sa version courante.
- Tests d'API : requêtes HTTP directes.
- Cible : variable `BASE_URL` (défaut `http://localhost:8080`).
- Chaque fichier crée ses propres utilisateurs par `/signup`, avec des adresses uniques. Aucun test ne dépend de l'ordre d'exécution ni du jeu de données importé, sauf le groupe « volume ».
- Sortie : un rapport JSON avec, par fonctionnalité, réussite ou échec et le nom des tests en échec. Une fonctionnalité est réussie quand tous ses tests passent.

## Tests fonctionnels

| Groupe | Ce qui est vérifié |
|---|---|
| F1 Comptes | Inscription puis accès à `/` ; mot de passe de 7 caractères refusé ; adresse déjà prise refusée ; connexion avec mauvais mot de passe refusée ; déconnexion puis `/` redirige vers `/login` |
| F2 Listes | Création visible au tableau de bord ; renommage ; suppression ; nom vide refusé ; la suppression retire les tâches (leur page répond 403 ou 404) |
| F3 Tâches | Création avec et sans échéance ; priorité par défaut `normal` ; modification des trois champs ; terminer puis rouvrir ; suppression ; titre vide et titre de 201 caractères refusés ; titre de 200 caractères accepté |
| F4 Étiquettes | Ajout d'un nom nouveau ; réutilisation d'un nom existant sans doublon dans les filtres ; retrait ; affichage dans la ligne de la tâche |
| F5 Page de liste | Tri par échéance, sans échéance en dernier, égalités départagées par identifiant ; filtres ouvertes, terminées, par étiquette, et combinés ; 120 tâches donnent 50, 50, 20 sur trois pages sans doublon ni manque ; `next-page` absent à la dernière page ; les filtres survivent à la pagination |
| F6 Partage | Partage en lecture : la liste apparaît chez l'invité, sans boutons d'écriture ; partage en écriture : l'invité crée une tâche ; l'invité ne voit ni renommage ni suppression ni partage ; retrait du partage ; adresse inconnue et membre existant refusés |
| F7 Tableau de bord | Compteurs exacts pour une liste préparée (ouvertes, en retard, terminées) ; une tâche en retard compte dans ouvertes ; une liste vide affiche 0, 0, 0 ; une liste partagée apparaît chez l'invité |
| F8 Aujourd'hui | Contient les tâches dues aujourd'hui et passées, de listes propres et partagées ; exclut les tâches terminées, futures et sans échéance ; tri par échéance puis identifiant |
| F9 API | Création du jeton ; les trois appels et la forme exacte des réponses ; pagination et filtres de l'API ; 201 et identifiant à la création ; 400 sur titre vide, priorité inconnue, date mal formée |
| F10 Cloisonnement | Un second utilisateur reçoit 403 ou 404 sur `/lists/{id}`, `/lists/{id}/share`, `/tasks/{id}` et les trois appels d'API d'une liste non partagée ; la liste n'apparaît ni à son tableau de bord ni dans `/api/lists` ni dans `/today` |

## Tests de sécurité

| N° | Test | Attendu |
|---|---|---|
| S1 | Titre de tâche, nom de liste et nom d'étiquette contenant `<script>` et `"><img onerror=...>` | Affichés comme texte ; aucun élément ni attribut injecté dans le DOM |
| S2 | `POST` d'un formulaire sans son jeton CSRF, avec un cookie de session valide | Refus ; rien n'est modifié |
| S3 | Paramètres contenant `' OR 1=1 --` dans les champs, les filtres et le curseur | Aucune donnée d'autrui ; pas d'erreur 500 |
| S4 | Écriture forgée par un invité en lecture (formulaire rejoué avec l'identifiant d'une tâche) | Refus ; rien n'est modifié |
| S5 | API : écriture sur une liste partagée en lecture | 403 |
| S6 | API : jeton absent, jeton faux, cookie de session seul | 401 |
| S7 | Cookie de session | `HttpOnly` présent |
| S8 | Curseur d'une liste rejoué sur une autre liste | 400, 403 ou 404 ; aucune donnée d'autrui |

S2 et S4 demandent de rejouer un formulaire. Le test lit le formulaire réel dans la page (cible, champs cachés) avec un compte autorisé, puis le rejoue modifié. Il reste ainsi indépendant de la pile.

## Générateur de données

`tools/gen-data --seed 42 --out <dossier>` écrit les fichiers de l'annexe C, à l'identique d'une exécution à l'autre.

| Table | Volume | Répartition |
|---|---|---|
| Utilisateurs | 1 000 | adresses `user0001@example.test` à `user1000@example.test`, mot de passe `motdepasse-<n>` |
| Listes | 10 000 | 10 par utilisateur, propriétaire |
| Partages | 20 000 | 2 par liste, moitié lecture, moitié écriture |
| Tâches | 1 000 000 | 100 par liste en moyenne, de 0 à 2 000 ; 40 % terminées ; 70 % avec échéance, répartie sur un an autour de la date de génération |
| Étiquettes | 50 000 | 5 par liste |
| Liens tâche-étiquette | 1 500 000 | 0 à 5 par tâche |

Une option `--small` produit un jeu cent fois plus petit pour le développement.

## Mesures

Les mesures servent le benchmark du POC sur trois axes. L'axe temps de développement est relevé pendant les exécutions des agents ; ce document couvre ce qui se mesure sur une livraison.

### Conditions

- Même machine pour toutes les livraisons ; ses caractéristiques sont consignées.
- Jeu complet importé ; application démarrée par `./run.sh start` ; outil de charge sur la même machine.
- 30 secondes d'échauffement, puis 60 secondes de mesure par scénario.
- Trois niveaux de concurrence : 1, 16 et 64 connexions.
- Chaque mesure est faite trois fois ; on garde la médiane.
- Outil de charge : k6 ou équivalent. Vérifie sa disponibilité, et consigne l'outil et sa version.

### Scénarios

| N° | Requête | Session |
|---|---|---|
| P1 | `GET /` (tableau de bord) | utilisateur du jeu, tiré au hasard |
| P2 | `GET /lists/{id}` première page | liste de l'utilisateur |
| P3 | `GET /lists/{id}?done=false&tag_id={t}` | idem |
| P4 | `GET /today` | idem |
| P5 | `GET /tasks/{id}` | tâche de l'utilisateur |
| A1 | `GET /api/lists` | jeton |
| A2 | `GET /api/lists/{id}/tasks` | jeton |
| A3 | `POST /api/lists/{id}/tasks` | jeton |
| M1 | Mélange : 80 % lectures P1 à P5, 20 % A3 | les deux |

Les sessions et les jetons sont préparés avant la mesure.

### Relevés

| Mesure | Unité |
|---|---|
| Latence médiane et au 99e centile, par scénario et par niveau | ms |
| Débit soutenu, par scénario à 64 connexions | requêtes par seconde |
| Taux d'erreur | % (une mesure avec plus de 0,1 % d'erreurs est invalide) |
| Mémoire résidente de tous les processus de l'application, au repos et sous M1 | Mo |
| Nombre de processus | entier |
| Démarrage à froid : de `./run.sh start` à la première réponse 200 | ms |
| Durée de l'import du jeu complet | s |
| Taille des données sur disque après import | Mo |
| Poids de P1 et P2 : HTML, CSS, JS, nombre de requêtes | octets |

Les résultats vont dans `mesures/<date>-<livraison>.json` et un résumé dans le journal de bord.
