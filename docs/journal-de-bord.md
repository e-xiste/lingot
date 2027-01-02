# Journal de bord

Une entrée par jalon : ce qui est fait, les écarts à la spécification, les mesures, les questions ouvertes. Les décisions détaillées sont dans `docs/08-decisions.md`.

## Jalon 0 : socle (4 décembre 2026)

- Dossier de démarrage déversé à la racine, espace de travail Cargo (édition 2024, `unsafe` interdit par lint), sept crates, `scripts/check.sh` (fmt, clippy, tests).
- Versions des dépendances relevées sur crates.io et consignées.
- Machine : 8 cœurs, 62 Go, Fedora 45, rustc 1.94.1, Node 22.

## Jalon 1 : suite d'acceptation (4 décembre 2026)

- Écrite par un agent séparé, d'après `docs/04` et `docs/05` seuls, pendant les jalons 2 et 3 (écart d'ordre consigné). 95 tests : 63 fonctionnels (F1 à F10), 32 de sécurité (S1 à S8), plus 4 tests de volume.
- Générateur déterministe : deux exécutions de même graine donnent les mêmes fichiers ; 2,3 s pour le jeu complet (107 Mo).
- Contre une cible absente : rapport JSON bien formé, 18 fonctionnalités en échec. Contre une application témoin jetable : 95 sur 95, et chaque défaut injecté fait échouer la fonctionnalité attendue.
- Chaîne de charge k6 2.4.0 prête. Gel au tag `suite-gelee`.
- Question ouverte : S8 accepte 200 pour un curseur d'une autre liste de l'utilisateur, pourvu qu'aucune donnée d'autrui ne sorte. Lingot répond 400.

## Jalon 2 : syntaxe (4 décembre 2026)

- Analyseurs à la main pour les `.lingot` et les gabarits ; AST avec positions ; erreurs E01xx avec correction. La référence s'analyse sans erreur.

## Jalon 3 : vérification (4 décembre 2026)

- Noms, types, règles d'accès, formulaires, déduction des index, plans. `lingot check`, `lingot access`, `lingot explain`, avec `--json`.
- `lingot check reference/todo/app` : aucune erreur, 5 tables, 8 vues, 11 actions, 8 pages, 3 routes d'API. Neuf index déduits.
- 47 codes d'erreur, chacun déclenché par une source minimale dans les tests, chacun avec sa correction.
- Mesure : `lingot check` sur la référence prend moins de 10 ms (binaire optimisé ; `time` affiche 0,00 s).
- Écarts : voir les décisions (colonnes qualifiées, alias uniques, `returns one` strict, E0304, E0305).

### Test n°1 par un agent utilisateur

Un agent neuf, avec `docs/02` et le compilateur pour seules sources, a écrit un carnet d'adresses partagé (5 tables, 7 vues, 12 actions, 7 pages, 5 routes) en deux exécutions de `check` : quatre erreurs à la première, zéro à la seconde. Il a ensuite tenté environ 420 sources fautives.

Corrigé à la suite de son rapport : dépassement de pile sur une source démesurée (E0106) ; inégalité sur `id` perdue par le plan ; `limit` et `page` ensemble ; erreurs en cascade après une erreur de syntaxe ; faux E0216 ; fichier non UTF-8 (E0107) ; segments `..` ; `xlink:href` et autres attributs d'URL ; `<meta>` interpolé ; règles tautologiques (E0304) ; écritures non couvertes par la règle (E0305) ; sept messages reformulés ; trous de la spécification comblés.

Retenu pour le compte rendu final, sans changer le langage : recherche par préfixe, pagination triée par une colonne jointe, lecture d'une valeur dans une action, présélection d'une option de formulaire, enchaînement de deux `load`, adresse de la session.

## Jalon 4 : stockage (4 décembre 2026)

- Lignes : bitmap de nuls, zone fixe, décalages, données variables ; l'identifiant est la clé. Clés d'index comparables octet par octet.
- Contraintes `unique`, clés étrangères, cascade et `restrict`, compteurs, journal d'annulation par action, import CSV avec index triés construits à la fin.
- Tests : propriété sur l'ordre des clés ; opérations aléatoires comparées à un modèle naïf, index recontrôlés après chaque lot ; copie du fichier au milieu d'une transaction rouverte sur le dernier état validé.

## Jalon 5 : vues (4 décembre 2026)

- Interpréteur : accès par identifiant ou par intervalle d'index, jointures par boucles imbriquées, `exists`, `array`, agrégats avec `filter`, tri en mémoire, limite, curseur.
- Les huit vues de la référence rendent, sur le petit jeu (10 000 tâches), le résultat d'un calcul naïf en mémoire, pour dix utilisateurs, tous les filtres et toutes les pages (plus de 600 pages lues).
- Lignes lues bornées : une page de `list_tasks` lit au plus 562 lignes ; `list_detail` en lit 3.
- Un curseur d'une autre liste, tronqué ou forgé est refusé.

## Jalon 6 : actions (4 décembre 2026)

- Une action s'exécute dans la transaction du fil écrivain : règle d'accès, `check`, `let`, écritures, `return`. Un échec défait ses écritures par le journal d'annulation.
- Actions `auth_*` : Argon2id (m = 19 Mio, t = 2), sessions de 30 jours, jetons d'API dont seule l'empreinte SHA-256 est gardée.
- Onze tests : réussite, chaque code d'erreur, chaque refus d'accès, et l'empreinte de la base inchangée après un échec.

## Jalon 7 : web (4 décembre 2026)

- Serveur hyper, routeur en arbre de segments, sessions, CSRF, messages signés, rendu des gabarits compilés, formulaires, passerelle JSON, en-têtes de sécurité, `lingot serve`, `lingot dev` (rechargement à chaud), `lingot import`.
- Fil écrivain unique : les écritures en attente partagent une transaction et un `fsync` ; chaque réponse part après la validation.
- **Suite d'acceptation : 95 tests sur 95** (F1 à F10, S1 à S8) sur une base vide, du premier lancement, sans toucher à la suite gelée.
- Trois tests de bout en bout dans `cargo test` : pages et formulaires, API, 120 écritures concurrentes toutes appliquées.
- Mesures : import du petit jeu (10 000 tâches, 25 910 lignes) en 0,2 s ; suite d'acceptation complète en 31 s.
- Aucun JavaScript envoyé ; aucun écart à la spécification.
- Questions ouvertes : la limite de connexion est par adresse e-mail, pas par adresse IP ; `Secure` n'est posé sur les cookies que derrière un mandataire qui envoie `X-Forwarded-Proto: https`.

### Test n°2 par un agent utilisateur (serveur HTTP)

Environ 600 requêtes hostiles contre son application servie : aucun 500, aucune XSS (25 charges, 14 contextes), 20 variantes CSRF refusées, aucune redirection ouverte, aucun IDOR, curseurs forgés refusés, 40 écritures concurrentes sur une contrainte unique sans doublon.

Corrigé à la suite de son rapport : panique du rechargement à chaud ; contrainte `unique` ajoutée à chaud sur des doublons (des lignes disparaissaient des vues) ; case à cocher sans `value` ; verrouillage d'un compte par un tiers ; cookie étranger mal encodé ; `HEAD`, `Allow`, JSON sous `/api` ; paramètres répétés. Surtout, les erreurs disent maintenant quoi corriger : paramètre nommé, raison du 403, issue des actions au journal, état périmé du mode `dev`. Le protocole des formulaires est décrit dans `docs/02`.

Non traités, notés pour la suite : cookie de message rejouable 60 s par le même navigateur ; pas de limite sur les inscriptions ni sur le nombre de connexions ouvertes ; adresses e-mail validées sommairement ; faux E0203 en cascade après un `let` en erreur ; `lingot dev --reset`.

## Jalon 9 : documentation MCP (4 décembre 2026)

- `lingot mcp` : JSON-RPC sur l'entrée et la sortie standard, écrit à la main. Neuf ressources fixes (spécification, application d'exemple, sept recettes), une fiche par code d'erreur (47), quatre outils (`lingot_check`, `lingot_explain`, `lingot_access`, `lingot_dev`), journal d'usage dans `.lingot/mcp-log.jsonl`.
- `examples/notes/` : carnets de notes partagés, passe `lingot check`, essayée de bout en bout avec `lingot dev`.
- Tests : chaque ressource répond ; chaque code du catalogue a sa fiche, dont l'exemple fautif rend ce code et l'exemple corrigé compile ; aucun mot du domaine de la référence ; la spécification nomme chaque construction de la référence ; `lingot_check` répond en moins de 100 ms et s'arrête à 20 erreurs.
- Tailles : spécification environ 10 000 octets (près de 3 000 tokens estimés, cible 5 000) ; exemple environ 14 000 octets (près de 4 200 tokens estimés, cible 4 000, légèrement dépassée). Estimation sans tokeniseur.

### Épreuve à blanc

Un agent neuf, avec le seul serveur MCP, a reçu le cahier des charges d'une application de dépenses partagées (groupes, rôles, dépenses paginées et filtrées, compteurs, API). Résultat : `lingot check` sans erreur au **deuxième appel**. Un seul défaut au premier (E0101, deux fois) : `group` pris comme nom de `load`, mot réservé que la documentation ne listait pas. Le message et le `fix` ont suffi ; la fiche E0101 n'en parlait pas. Huit ressources lues avant d'écrire, une fiche après l'erreur. L'application n'a pas été servie pendant l'épreuve.

Corrigé à la suite : liste des mots réservés dans la spécification, fiche E0101, valeur de `sum` sur un groupe vide, tri `desc` et jointure dans une vue paginée, filtre optionnel sur une énumération.

Limite de l'épreuve, relevée par l'agent : le cahier des charges ressemblait beaucoup à l'exemple, elle mesure donc surtout la transposition.

## Jalon 8 : mesures (4 décembre 2026)

Campagne complète (`acceptance/tools/load/run-all`, k6 2.4.0, jeu d'un million de tâches, 30 s de chauffe, 60 s de mesure, 3 répétitions, médiane des répétitions). Fichier : `mesures/2026-12-04-lingot.json`. Machine : i7-9700KF, 8 cœurs, 64 Go. Campagne valide, **0 % d'erreurs** sur les 81 mesures.

Médiane / p99 en millisecondes, débit en requêtes par seconde :

| Scénario | 1 connexion | 16 connexions | 64 connexions |
|---|---|---|---|
| P1 | 1,28 / 2,18, 729 | 2,94 / 6,89, 5 079 | 12,11 / 24,19, 5 194 |
| P2 | 0,38 / 0,50, 2 459 | 0,93 / 2,80, 14 993 | 3,55 / 9,50, 16 594 |
| P3 | 0,37 / 1,01, 2 093 | 1,09 / 3,18, 12 925 | 4,23 / 10,74, 14 070 |
| P4 | 1,11 / 1,78, 840 | 3,33 / 7,97, 4 429 | 14,11 / 29,12, 4 436 |
| P5 | 0,08 / 0,16, 7 087 | 0,25 / 1,26, 43 914 | 1,05 / 4,37, 48 036 |
| A1 | 0,11 / 0,20, 5 986 | 0,33 / 1,47, 36 264 | 1,24 / 4,98, 41 328 |
| A2 | 0,36 / 0,49, 2 603 | 0,90 / 2,73, 15 350 | 3,46 / 9,06, 17 178 |
| A3 | 9,41 / 15,00, 102 | 20,06 / 31,44, 774 | 23,36 / 43,35, 2 606 |
| M1 | 3,94 / 11,80, 231 | 5,45 / 26,44, 2 145 | 25,80 / 62,22, 2 312 |

Autres relevés : import 14,1 s ; démarrage à froid 26 ms ; un seul processus ; mémoire 125 Mo au repos, 553 Mo au maximum sous M1 ; 816 Mo sur disque après la campagne ; page P1 9,4 Ko, page P2 64,5 Ko, une requête chacune, aucun JavaScript.

Lecture des chiffres :

- Les écritures (A3) sont durables une à une : à une connexion, chaque requête attend sa synchronisation sur disque (9 ms). Le commit groupé fait monter le débit avec la concurrence (102, puis 774, puis 2 606 requêtes par seconde).
- P1 et P4 plafonnent vers 5 000 requêtes par seconde dès 16 connexions : la limite est le processeur, pas l'attente.
- Lectures en ligne ou en section bloquante (`LINGOT_READS=blocking`) : essai court à 64 connexions, les lectures en ligne donnent 10 à 20 % de débit en plus et un p99 environ deux fois plus bas. Le défaut reste les lectures en ligne ; le commutateur est gardé pour refaire la comparaison.

Questions ouvertes : le fichier de données grossit de 544 à 816 Mo pendant la campagne (pas de compactage dans le v0) ; M1 à 64 connexions a le p99 le plus élevé (62 ms), les lectures y attendent derrière les commits.

## Test n°3 de l'agent testeur : serveur MCP (4 décembre 2026)

Application de réservation de créneaux (3 tables, 8 vues, 7 actions, 9 pages, 5 routes d'API) écrite avec la seule documentation MCP : acceptée au **premier appel** de `lingot_check`, servie par `lingot_dev`, conforme sur une quarantaine de requêtes. Réserve du testeur : il n'était pas un agent neuf, c'est une borne basse. Vingt-sept fautes provoquées : message et `fix` suffisent dans 20 cas sur 22 sans lire la fiche.

Deux défauts hauts corrigés (erreurs en cascade qui masquaient la cause, `lingot_dev` ambigu avec deux applications), plus les moyens et bas listés dans `docs/08-decisions.md`. La spécification MCP gagne une section « Précisions » de quinze règles que le testeur avait dû deviner (12 500 octets, environ 3 700 tokens estimés, sous la cible de 5 000).

Vérifications après corrections : 90 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation rejouée sur base vide : 95 sur 95.

Questions ouvertes : rediriger vers la ligne créée ; styles et fichiers statiques ; capacité ou quota dans une action ; une épreuve par un agent qui n'a jamais vu Lingot, sur un cahier des charges éloigné de l'exemple.

## Épreuve par un agent neuf (5 décembre 2026)

Un agent qui n'avait jamais vu Lingot, avec le seul serveur MCP, a écrit « Réserve », une gestion de stock choisie loin de l'exemple : produits, fournisseurs, mouvements signés dont la somme fait le stock, commandes à statuts avec lignes imbriquées, tableau de bord, catalogue public, API par jeton. 5 tables, 15 vues, 10 actions, 10 pages, 5 routes d'API.

- **`lingot check` sans erreur au 5ᵉ appel**, aucune retouche ensuite. Environ quatre minutes et demie en tout (lecture 1 min, écriture 1 min, corrections 45 s, essais HTTP 2 min), d'après l'horloge relevée par l'agent.
- Appels : 1) E0101, E0404, E0405 ; 2) E0214 ×2 ; 3) E0404 ×2 ; 4) E0214 ×7 ; 5) ok. Une faute d'inattention (`order` comme nom de `load`, mot réservé listé). Toutes les autres viennent d'une seule question sans réponse dans la documentation : projeter un total par ligne.
- Servie puis vérifiée par HTTP par l'agent : comptes, stock (36 puis 40 après un mouvement par l'API), pagination filtrée (20 puis 5), transitions de commande permises et refusées, suppression refusée, cloisonnement entre deux utilisateurs (404 en lecture, 403 en écriture, API comprise), catalogue sans cookie, API (401, 201, 404, 415, 405). Aucune erreur 500.
- Une exigence en variante : liste paginée des produits avec leur stock. Une vue groupée ne se pagine pas et le langage n'a pas d'arithmétique pour tenir un stock à jour. Limite du v0, pas de la documentation.
- Un écart entre documentation et exécution : la recette pagination promettait 400 pour un curseur réutilisé avec d'autres filtres ; le serveur rend 200. La recette est corrigée (un curseur est une position, pas une preuve).

Corrigé à la suite :

- `array(select ...)` avec agrégat : le refus est dit dès la première erreur, avec la marche à suivre, au lieu d'arriver après deux autres messages.
- Colonnes ni groupées ni agrégées : une erreur par requête au lieu d'une par colonne.
- Spécification MCP : total par ligne, agrégat sans `group by`, « aujourd'hui par défaut », fuseau UTC, tri d'une énumération, expressions d'un `check`, case à cocher, `<meta>` littéral permis (la phrase le disait interdit, l'exemple l'utilisait). Recette agrégats : section « total par ligne ». Fiche E0404 complétée. Spécification : 13 600 octets, environ 4 000 tokens estimés.

Questions ouvertes relevées : total par ligne dans une vue paginée ; `today()` en UTC pour une application locale ; 403 plutôt que 404 quand une règle par prédicat porte sur une ligne absente.

## Questions ouvertes traitées (5 décembre 2026)

- Total par ligne dans une vue paginée ou `returns one` : `(select <agrégat> ...) as nom`. Essayé sur l'application de stock de l'épreuve : la liste paginée des produits rend le stock (40) et le nombre de mouvements (30) par l'API.
- Fuseau de `today()` : `[server] timezone`. Essayé de bout en bout à 23 h 41 UTC le 4 décembre : un mouvement créé porte le 4 en `Pacific/Pago_Pago` et le 5 en `Pacific/Kiritimati`.
- 403 sur écriture refusée : conservé et documenté.
- Vérifications : 94 tests unitaires, `fmt` et `clippy` propres, `reference/todo` et `examples/notes` passent `check`, suite d'acceptation rejouée sur base vide : 95 sur 95.
- Non mesuré : le coût d'un total par ligne sur de gros volumes. L'effet du fuseau sur le débit a été mesuré et corrigé depuis (voir « Campagne de charge rejouée »).

## Campagne de charge rejouée (5 décembre 2026)

Rejouée deux fois avec les mêmes conditions que celle du jalon 8. Les deux sont valides, 0 % d'erreurs sur les 81 mesures.

- **Première reprise** (`mesures/2026-12-05-lingot-avant-correctif.json`, commit `1efdac7`) : P1 perd 13,7 % de débit à 64 connexions (5 194, puis 4 481 requêtes par seconde). Cause : depuis l'ajout du fuseau, `today()` lisait un verrou partagé à chaque ligne comptée par le tableau de bord. Essai croisé sur P1 à 16 connexions, même base : binaire du jalon 8, 769 et 762 ; binaire fautif, 529 et 524 ; binaire corrigé, 771 et 765.
- **Correctif** : le jour courant est calculé une fois par exécution (`Exec::today`), plus aucun verrou par ligne.
- **Seconde reprise** (`mesures/2026-12-05-lingot.json`, commit `eb04cd1`), débit à 64 connexions, entre parenthèses l'écart au 4 décembre : P1 4 970 (−4,3 %), P2 15 196 (−8,4 %), P3 13 027 (−7,4 %), P4 4 552 (+2,6 %), P5 47 306 (−1,5 %), A1 40 544 (−1,9 %), A2 16 959 (−1,3 %), A3 2 628 (+0,8 %), M1 2 325 (+0,6 %). Import 14,3 s, démarrage à froid 33 ms, mémoire 127 Mo au repos et 565 Mo au maximum, 816 Mo sur disque.
- **Écart restant sur P2 et P3** : il ne vient pas du code. Essai croisé à 64 connexions, même base, binaire du jalon 8 contre binaire courant : P2 14 236 et 14 544 contre 14 452 et 14 522 ; P3 917 et 901 contre 920 et 912. Le binaire du jalon 8 ne retrouve donc pas non plus ses chiffres du 4 décembre : l'écart tient à l'état de la machine (poste de bureau, pas de machine dédiée). La cause exacte n'est pas cherchée.

Enseignement : une campagne ne se compare à une autre qu'avec un essai croisé des deux binaires le même jour. Les essais croisés tournent sur la base laissée par la campagne (plus de tâches par liste), leurs débits absolus ne se comparent pas à ceux des campagnes.

## Seconde épreuve par un agent neuf (5 décembre 2026)

Un autre agent neuf, avec le seul serveur MCP, a écrit « Prêts », la bibliothèque d'objets d'une association : objets, adhérents, prêts avec retour, retards, tableau de bord, vitrine publique, API par jeton. Le cahier des charges exigeait sans les nommer les deux nouveautés : un compteur par ligne dans trois listes paginées, et « aujourd'hui » à l'heure de Kiritimati (UTC+14).

- **`lingot check` sans erreur au premier appel.** Un seul appel en tout. Moins de trois minutes d'après l'horloge relevée par l'agent (12:55:52 au début, 12:57:20 au premier `check`, 12:58:35 à la fin). `check` rejoué ici sur son application : ok.
- Les douze exigences sont faites, aucune en variante. Les totaux par ligne sont écrits par `(select count(*) filter (...) ...)` et `(select min(...) filter (...) ...)`, y compris dans la vitrine et l'API.
- Vérifié par HTTP par l'agent : compteurs par objet et par adhérent avant et après un retour, pagination et filtre conservé, double retour refusé, prêt d'un objet cassé ou retiré refusé, suppression d'adhérent refusée, retards triés, cloisonnement entre deux utilisateurs (404 en lecture, 403 en écriture, API comprise), vitrine sans cookie, API (401, 201, 404, 400). Aucune erreur 500.
- Fuseau : la date UTC valait 2026-12-05 et celle de Kiritimati 2026-12-06 ; l'application a enregistré 2026-12-06.
- Non vérifié par l'agent : pagination de la vitrine, des adhérents et des retards au-delà d'une page ; limitation de débit ; rechargement à chaud. Les messages d'erreur du compilateur n'ont pas été exercés, faute d'erreur.

Précisions ajoutées à la spécification MCP d'après ses remarques : `filter` admis dans le total par ligne, avec un exemple ; `is null` est un filtre après lecture de l'index ; un formulaire refusé par une règle rend une page 403 nue, l'API rend `forbidden` ; `request.error` ne porte pas le nom du champ fautif. Spécification : 14 700 octets.

Questions ouvertes : `request.error` ne dit pas quel champ est fautif pour `invalid_param` ; un refus de règle sur un formulaire sort de la mise en page de l'application ; un champ obligatoire vide et une date mal formée donnent le même message.

## POC : Lingot contre Symfony (5 décembre 2026)

Protocole dans `docs/08-decisions.md`. Deux agents Claude Opus 5.5, le même cahier des charges, la suite gelée cachée, un essai par pile. Livraisons et traces du jury gardées dans `essais/poc/` (hors dépôt).

Développement :

| | A, Lingot | B, Symfony 8.2, Doctrine, PostgreSQL 18, FrankenPHP |
|---|---|---|
| Tours de jury pour 95 sur 95 | 1 | 2 (80 sur 95 au premier) |
| Durée de travail de l'agent | 8 min 27 s | 39 min 17 s |
| Tokens | 117 000 | 300 000 |
| Appels d'outils | 42 | 135 |
| Lignes écrites | 568 | environ 2 680 |

Les 15 échecs de B au premier tour : 14 venaient du refus d'une adresse accentuée à l'inscription (d'après son propre diagnostic), un d'un formulaire placé dans un paragraphe.

Charge (`mesures/2026-12-05-poc-a-lingot.json`, `mesures/2026-12-05-poc-b-symfony.json`), campagnes valides, 0 % d'erreurs des deux côtés. Débit à 64 connexions, médiane / p99 en ms :

| Scénario | A | B | Rapport de débit |
|---|---|---|---|
| P1 | 5 332, 11,8 / 23,6 | 1 758, 29,1 / 228 | 3,0 |
| P2 | 16 881, 3,5 / 9,5 | 1 878, 28,2 / 193 | 9,0 |
| P3 | 13 998, 4,2 / 11,0 | 1 949, 26,5 / 227 | 7,2 |
| P4 | 5 070, 12,4 / 24,9 | 1 625, 32,2 / 257 | 3,1 |
| P5 | 51 627, 1,0 / 4,1 | 3 058, 16,0 / 177 | 16,9 |
| A1 | 44 219, 1,2 / 4,7 | 5 423, 11,1 / 26,2 | 8,2 |
| A2 | 18 380, 3,2 / 8,7 | 3 116, 19,4 / 42,7 | 5,9 |
| A3 | 2 607, 23,7 / 45,5 | 1 897, 32,2 / 56,6 | 1,4 |
| M1 | 2 442, 24,6 / 59,6 | 830, 51,4 / 408 | 2,9 |

B est devant sur un point : A3 à 16 connexions (1 051 contre 760 requêtes par seconde) ; à une connexion les deux sont à égalité (104 contre 102).

Autres relevés : import 12,9 s (A) et 12,3 s (B) ; démarrage à froid 27 ms et 908 ms ; processus 1 et 14 au repos (43 sous M1) ; données sur disque après campagne 1 090 Mo et 694 Mo (B : `pg_database_size`, relevé à la main) ; page P1 8,8 Ko en une requête et 15,1 Ko en deux (B sert une feuille de style, A n'en a pas).

Mémoire : A 94 Mo au repos, 549 Mo sous M1. Pour B le relevé (911 Mo au repos, 16,8 Go sous M1) additionne la mémoire résidente de chaque processus PostgreSQL, qui compte plusieurs fois les 2 Go de tampons partagés : il surestime, et le PSS n'a pas pu être lu. Non comparable en l'état.

Limites : un essai par pile, pas de variance ; les deux agents développaient en même temps sur la même machine ; le jury est l'auteur de Lingot ; la livraison B a des pages stylées, la A non (Lingot ne sert pas de fichier statique) ; B a choisi au second tour des sessions verrouillées, qui coûtent en charge ; machine de bureau non dédiée.

Défauts de Lingot relevés par l'agent A : la limite de vingt étiquettes ne s'exprime qu'en variante (colonne d'emplacements), et ne tient pas pour les tâches importées ; la limite de connexions compte les connexions réussies et ne se règle pas ; le port de `lingot dev` ne se choisit que dans `lingot.toml` ; le sort des colonnes absentes d'un CSV à l'import n'est pas documenté.

## Site lingot.run (5 décembre 2026)

Site statique dans `site/` : accueil, page du POC et des tests, quatre pages de documentation (démarrer, langage, brancher un agent, commandes et production), page 404. Six pages par langue (anglais et français), aucun JavaScript. En ligne sur https://lingot.run depuis le 6 décembre. Décisions dans `docs/08-decisions.md`.

Questions ouvertes : les ressources MCP et les documents du dépôt restent en français seulement ; les chiffres des pages sont recopiés à la main depuis `mesures/`.

## Démonstration en ligne du POC (6 décembre 2026)

Les deux livraisons tournent sur https://todo-lingot.lingot.run et https://todo-symfony.lingot.run (VM mutualisée, jeu réduit, remise à zéro nocturne), liées depuis la page du POC. Les deux images passent les 95 tests d'acceptation en local avant envoi. Sources dans `poc/`.

Défaut relevé : Lingot ne lit pas l'adresse du client transmise par un mandataire (`X-Forwarded-For`), alors qu'il en exige un pour le TLS ; la limite de connexions ne distingue donc plus les visiteurs.

## Fichiers statiques (6 décembre 2026)

`static/` servi sous `/static/<nom>` : erreurs E0108 et E0509, routage, `ETag` et 304, rechargement en `dev`, feuille de style dans `examples/notes`, spécification et fiches MCP à jour. 96 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée sur la référence.

Questions ouvertes : pas d'adresse à empreinte (cache long) ; pas de sous-dossiers ; les livraisons du POC restent non stylées, par fidélité à l'essai.

## Mandataire et limite de connexion (6 décembre 2026)

`[server] proxies` et `[auth] login_attempts_per_minute` ; la limite ne compte que les échecs. 99 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée. Spécification MCP : 15 000 octets de budget tenus par deux coupes.

## Arithmétique et intégration continue (6 décembre 2026)

Arithmétique `+ - *` de bout en bout (analyse, typage, plans, exécution, `explain`), écrite par un sous-agent sur spécification stricte puis relue ; `sum` passe en addition vérifiée. 112 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée. Intégration continue GitHub en place. Non fait : campagne de charge après ce changement (l'évaluation gagne une branche, aucune allocation par ligne) ; test dédié du débordement par formulaire HTML.

Questions ouvertes : division et arrondi (à trancher avec les montants) ; second cahier des charges rédigé (`docs/09-reservations-cahier-des-charges.md`), à relire avant d'écrire sa suite de tests.

## Calcul, seconde tranche (6 décembre 2026)

Division, modulo, durées, `extract`, `date(ts)` ; durcissement de `static/` après le rapport n° 4 du testeur. 127 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée. Une application de créneaux (fin de créneau, quart d'heure, chevauchement, jour local borné par l'index) compile au premier essai. Non fait : mesure de performance ; `serve` de bout en bout avec un fuseau lu dans `/usr/share/zoneinfo` pour `extract` (les tests passent par une règle POSIX).

## Texte et lecture dans une action (6 décembre 2026)

`||`, `upper`, `trim`, `lpad`, `let nom = select`. 145 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée. Spécification MCP : 14 969 octets. Pas de mesure de performance depuis l'arithmétique : à faire avant le prochain banc d'essai.

## Opérateur, et faille E0305 (6 décembre 2026)

Règle `operator`, horloge de test, `schedule`, `let n = update|delete`, `put` et `delete` ; E0305 resserrée après le rapport n° 5 du testeur. 162 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée. Non vérifié : le saut d'une exécution planifiée plus longue que son intervalle (codé, sans test) ; le rechargement des planifications par le surveillant de fichiers de `dev` (testé par appel direct). Les rapports du testeur sont dans `essais/`, hors dépôt.

## Comptes, et refonte du contrôle des écritures (6 décembre 2026)

`case`, `let` calculé, `random_token()`, appels `auth_*` dans une action, `redirect`, `status` ; contrôle E0305 réécrit après le rapport n° 6 (`unscoped`, `public` soumis à la règle). 204 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée, les trois applications du dépôt compilent sans changement. À faire : nouveau passage du testeur sur la règle refondue ; mesure de performance, aucune depuis le début de la journée.

## Fichiers téléversés, troisième passe du contrôle des écritures (6 décembre 2026)

Type `file`, `download`, formulaire multipart ; contrôle des écritures resserré après le rapport n° 7 ; budget de la spécification MCP porté à 6 500 tokens. 231 tests unitaires, `fmt` et `clippy` propres, suite d'acceptation gelée repassée, les trois applications du dépôt compilent sans changement. Campagne de charge courte : pas de régression (détail dans `docs/08-decisions.md`).

Reste pour livrer le sujet Réservations : suite de valeurs (créneaux d'un jour), recherche de texte, tri et regroupement calculés, objets imbriqués et paramètre `limit` dans l'API, forme `{"slots": [...]}`. Puis écrire l'application de référence du sujet et passer `acceptance-reservations/`.

## Requêtes et disponibilité des envois (6 décembre 2026)

Tri et regroupement calculés, `generate_series`, `scan (...)`, `contains` ; envois de fichiers bornés en mémoire et en durée après le rapport n° 8 du testeur. 261 tests, `fmt` et `clippy` propres, suite d'acceptation gelée repassée, trois applications inchangées.

Reste pour le sujet Réservations : objets imbriqués, paramètre `limit` et formes JSON de l'API ; envoi d'e-mails. Ensuite : écrire l'application de référence du sujet et lancer `acceptance-reservations/` pour la première fois.

## Budget de lecture, forme des réponses de l'API (6 décembre 2026)

Budget de lecture par exécution (`too_costly`), envois bornés par client, objets imbriqués, `page n max m`, `check` de vue, `expose ... returns`, `[api.errors]`. 300 tests, `fmt` et `clippy` propres, suite d'acceptation gelée repassée, campagne de charge courte sans régression.

Reste avant d'écrire l'application Réservations : liste de valeurs nues en JSON, heure locale d'un jour (`date + interval`), envoi d'e-mails (boîte d'envoi : une table suffit pour le sujet).

## Réservations, premier jet (6 décembre 2026)

Le second sujet est écrit en Lingot par un agent qui n'avait que la documentation servie aux agents : `reference/reservations/`, 1 171 lignes, 12 appels à `lingot check`. Première exécution de `acceptance-reservations/` : 250 tests sur 312 (fonctionnel 190/241, sécurité 60/71), aucune erreur 500, aucun échec dû à une règle métier. Les 62 échecs désignent six manques du langage ou du serveur, dont un seul (`POST` sans corps) en explique 41 ; le détail est dans `docs/08-decisions.md`.

Le même jour : budget de lecture par requête après deux rapports du testeur, `date ± interval` à l'horloge murale. Questions ouvertes : limite de débit ; cahier à préciser sur les `POST` sans corps ; relecture du code de la tranche API, écrite par des sous-agents.

## Réservations, second jet et revue du testeur (6 décembre 2026)

- **Fait** : les manques du premier jet comblés (corps vide, 401 avant 400, liste de valeurs, mots réservés en paramètres, `else` sur un paramètre de page, jointure par paramètre, `or` de vues, calcul entre agrégats). Rapport n° 11 du testeur sur l'application : cloisonnement et règles métier tiennent ; une action n'a plus de route de formulaire qu'aucun gabarit ne poste. Le site refuse de se construire si une page est mal formée.
- **Mesures** : suite Réservations 312/312 (250 au premier jet) ; 330 tests cargo ; suite gelée 95/95 ; spec servie aux agents 19 358 octets, 18 ressources MCP.
- **Écarts** : aucun nouveau hors ceux de `docs/08-decisions.md`.
- **Questions ouvertes** : `lingot access` insuffisant pour un relecteur (filtres, routes, réglages) ; microsecondes d'un `timestamp` ; relecture du code de la tranche ; campagne de charge non refaite après cette tranche.

## Liste sans curseur, rapport n° 12 (6 décembre 2026)

- **Fait** : `expose view ... rows only` ; cahier de Réservations précisé (appels sans corps, expiration) ; rapport n° 12 du testeur traité : 403 avant tout paramètre fautif sur l'API et les formulaires, noms de paramètres en `_` refusés. Rapport n° 13 : anonyme sur un formulaire renvoyé à la connexion avant tout détail, actions à fichier couvertes.
- **Mesures** : suite Réservations 312/312 ; suite gelée 95/95 ; 332 tests cargo ; spec 19 358 octets. Campagne courte à 64 connexions, binaire d'avant la tranche puis binaire courant : P1 4 769 → 4 744, P2 16 427 → 16 743, P3 13 856 → 13 850, P4 4 910 → 5 196, P5 48 168 → 48 609, A1 41 746 → 42 091, A2 17 731 → 18 015, A3 4 526 → 4 637, M1 6 411 → 6 574 req/s, 0 erreur (machine chargée par ailleurs : à lire en relatif).
- **Questions ouvertes** : les points non corrigés du rapport n° 12 (`docs/08-decisions.md`) ; `lingot access` pour un relecteur ; limite de débit ; relecture ligne à ligne de la tranche ; répétition du POC sur le second sujet.

## `lingot access` pour un relecteur, rapport n° 13 (6 décembre 2026)

- **Fait** : `lingot access` montre le filtre par utilisateur de chaque vue, le corps des prédicats, toutes les routes et les réglages de sécurité changés. Rapport n° 13 : anonyme sur formulaire, actions à fichier, `case` dans une règle.
- **Mesures** : 344 tests cargo ; suite gelée 95/95 ; Réservations 312/312 ; le rapport d'accès de Réservations fait 307 lignes.
- **Écart corrigé** : la ligne `scope` de `lingot access` annonçait cloisonnées des vues qui ne l'étaient pas (rapport n° 14) ; constat refait table par table, 345 tests.
- **Questions ouvertes** : page HTML qui répond 400 avant la règle ; refus sur requête valide par la transaction d'écriture ; limite de débit ; relecture ligne à ligne des deux tranches écrites par sous-agents ; répétition du POC sur le second sujet.

## `lingot access` : le constat de cloisonnement, quatre versions (6 décembre 2026)

- **Fait** : la ligne `scope` refaite trois fois après les rapports n° 14, n° 15 et n° 16 du testeur ; résumé `review first` ; lignes `chosen` et `filters`.
- **Mesures** : 346 tests cargo ; rapport n° 17 : 107 vues rejouées par HTTP, zéro `user` à tort.
- **Écarts** : les deux premières versions annonçaient cloisonnées des vues qui ne l'étaient pas ; restées en ligne environ trois heures.
- **Questions ouvertes** : clé unique non primaire reconnue comme référence ; paramètres des actions, colonnes rendues et détail des écritures `unscoped` dans le rapport ; suites d'acceptation non relancées depuis le commit 7fd0676 (seul le rapport a changé depuis).

## Second jet indépendant de Réservations (6 décembre 2026)

- **Fait** : un agent neuf réécrit Réservations avec la seule documentation servie aux agents.
- **Mesures** : 311/312 au premier lancement de la suite (250/312 pour le premier jet du matin) ; 4 appels à `lingot check` dont 1 en erreur (12 dont 6) ; 800 lignes de source, 375 de gabarits ; 13 min 41 s.
- **Écarts** : aucun.
- **Questions ouvertes** : les huit points de coût relevés par l'agent (`docs/08-decisions.md`), en tête l'utilisateur courant dans le gabarit commun et la troncature de `now()` à la seconde ; répéter l'essai pour connaître la variance ; même sujet sur une pile classique pour comparer.

## Suites du second jet (6 décembre 2026)

- **Fait** : `function`, `only`, `layout ... load` (E0511), `now()` à la seconde ; recette `gabarit-commun` ; recettes `exploitation` et `verifications` complétées.
- **Mesures** : 350 tests cargo ; suite Réservations 312/312 ; suite gelée Todo 95/95 ; spec 19 490 octets, 19 ressources MCP.
- **Écarts** : aucun.
- **Questions ouvertes** : l'application de référence Réservations n'utilise pas encore ces ajouts ; aucun agent neuf ne les a encore essayés ; campagne de charge non refaite.

## Mise à jour en direct et troisième jet (6 décembre 2026)

- **Fait** : zones `lingot-live` (flux `/_lingot/live`, script servi par Lingot) ; plafond de recopie des fonctions, gabarit commun sans `scan`, `created_at` à la seconde (rapport n° 18) ; recette `direct`.
- **Mesures** : 351 tests cargo ; troisième jet indépendant 311/312, 3 appels à `check`, 11 min 22 s ; mise à jour vue dans Chrome en 50 ms ; spec sous 19 500 octets, 20 ressources MCP.
- **Écarts** : D10 levée pour le seul script du direct.
- **Questions ouvertes** : signal par table ; charge avec beaucoup de flux ; attaque du direct par le testeur ; le même échec F10 dans deux jets (le cahier ou la recette `listes` ne dit pas assez de refuser une recherche trop longue sur une page).

## Cible d'envergure et migrations de schéma (7 décembre 2026)

- **Fait** : corrections du rapport n° 19 sur le direct ; inventaire des deux applications cibles et feuille de route réordonnée ; migrations de schéma (`lingot migrate`, déclarations `migrate`, E0701, recette `migrations`).
- **Mesures** : 375 tests cargo ; Réservations 312/312, y compris sur une base migrée ; Todo 95/95 ; spec 19 499 octets, 21 ressources MCP ; nouveau script du direct vu dans Chrome (mise à jour en 20 ms, aucune relecture après une action refusée).
- **Écarts** : un commit poussé avec un test en échec (budget d'une recette), corrigé au commit suivant.
- **Questions ouvertes** : attaque des migrations par le testeur ; forme du point d'extension pour le code métier ; façon de fournir une interface riche.

## Rapport n° 20 et effets externes (7 décembre 2026)

- **Fait** : migration à chaud sûre sous écritures et renommages en chaîne (rapport n° 20 et son contre-essai) ; effets externes (`effect`, `perform`, file durable, client HTTPS, `/_lingot/jobs`, recette `effets`).
- **Mesures** : 425 tests cargo ; binaire 5,5 Mo (3,8 avant TLS) ; spec 19 499 octets, 22 ressources MCP ; un appel `https://` réel et un certificat expiré refusé, essayés à la main.
- **Écarts** : trois dépendances ajoutées pour TLS.
- **Questions ouvertes** : nom supprimé puis réutilisé sur une base en retard (migrations) ; lecture du JSON d'une réponse ; attaque des effets par le testeur.

## Rapport n° 21 et troisième sujet d'épreuve (7 décembre 2026)

- **Fait** : file des effets équitable, plafonnée, paramètres par nom (rapport n° 21 et contre-essai) ; cahier des charges du réseau social réduit ; premier jet par un agent neuf ; mesures sur un million de messages.
- **Mesures** : 427 tests cargo ; écritures simples 157 par seconde à 1 connexion, 15 777 à 256 ; réseau social : fil d'accueil 44 242 requêtes par seconde (99e centile 3 ms) sur 30,5 millions de lignes de fil, publication 2 305 par seconde (33 ms), diffusion à 50 000 abonnés en 25 s sans retenir les autres écritures plus de 362 ms.
- **Écarts** : écritures concurrentes et vues maintenues à l'écriture retirées de l'ordre de travail, sur mesure ; un commit poussé avant lecture d'une suite faussée par une collision de port (suite repassée : 312/312).
- **Questions ouvertes** : travaux par lots ; signal du direct par table ; nom supprimé puis réutilisé (migrations) ; forme du point d'extension ; interface riche.

## Rapport n° 22 et écritures par lots (7 décembre 2026)

- **Fait** : clé unique d'une table jointe, `on delete set null`, `starts_with` ; suppression en cascade sans récursion et plafonnée ; curseurs longs ; `in batches`.
- **Mesures** : 478 tests cargo ; diffusion à 50 000 abonnés en 4,3 à 4,8 s (25 s à la main), autres écritures au 99e centile à 90–100 ms pendant ce temps.
- **Écarts** : le langage est étendu (`in batches`, quatre codes E09xx) ; plafond de 100 000 lignes dépendantes par suppression.
- **Questions ouvertes** : quotas par compte sur les travaux par lots ; arrêt propre (24 s de réouverture après un signal sur 7,3 Go) ; signal du direct par table.

## Arrêt propre, direct ciblé, second jet du réseau social (7 décembre 2026)

- **Fait** : bornes des écritures par lots (rapports n° 23 et contre-essai) ; arrêt propre ; direct ciblé par table ; second jet du troisième sujet.
- **Mesures** : 528 tests cargo ; arrêt en 0,05 s et redémarrage en 0,2 s sur 7,3 Go ; second jet écrit en 9 min 30 s et 365 lignes (30 min et 489) ; diffusion à 50 000 abonnés en 3,5 s (25 s).
- **Écarts** : aucun nouveau.
- **Questions ouvertes** : corrections du rapport n° 24 en cours (direct : inscription, flux anonyme) ; chargement d'une vue sous condition ; import qui calcule ; test d'arrêt instable.

## Jetons révocables, flux jugé comme la page, type décimal (7 décembre 2026)

- **Fait** : corrections du rapport n° 24 et de son contre-essai (flux jugé comme la page, E0512 par inclusion) ; `auth_revoke_tokens` ; corrections du rapport n° 25 et de son contre-essai (index des jetons et compteurs de lots après un retour arrière, corps refusé sur `delete`) ; type `decimal(s)`.
- **Mesures** : 582 tests cargo ; suites Todo et Réservations (312/312) passées ; révocation de 10 000 jetons en 21 ms.
- **Écarts** : aucun.
- **Questions ouvertes** : retour arrière de binaire à refuser proprement ; sessions expirées jamais purgées ; liste des jetons d'un compte ; décimal pas encore attaqué par le testeur.

## Format de données et retours arrière (7 décembre 2026)

- **Fait** : format de données (un binaire plus ancien refuse la base) ; index des jetons jugé à ses comptes ; purge des sessions expirées ; corrections des rapports n° 26 (décimaux) et n° 27 (retours arrière), avec contre-essai.
- **Mesures** : 601 tests cargo ; suites Todo et Réservations (312/312) ; connexion à 27,1 ms avec 100 000 sessions en base ; reconstruction de 100 000 jetons en 107 ms.
- **Écarts** : aucun.
- **Questions ouvertes** : perte des travaux par lots en attente au second saut entre binaires publiés (limite connue) ; limite de connexion par minute d'horloge (vingt essais possibles à cheval sur deux minutes) ; la session du testeur `lingot-c4` a disparu, les tests adverses passent par des sous-agents.

## Limite de connexion, JSON, flux et démos en ligne (7 décembre 2026)

- **Fait** : limite de connexion sur fenêtre glissante, réservée avant hachage, file de hachage par client et par /48, inscriptions limitées (rapport n° 28 et deux contre-essais) ; type `json` et lectures `json_*` ; `json_each` pour ingérer une liste dans un `insert ... select` ; corrections des rapports n° 29 (json) et n° 30 (json_each) : refus d'un `json` dans un en-tête, un chemin ou une `query` d'effet, lectures sans réanalyse, lecture invariante calculée une fois, `null` unique par tous les canaux ; démos en ligne de Réservations, Fil et Notes sur `*.lingot.run` (page Démos du site), avec comptes de démonstration publics remis à zéro chaque nuit.
- **Mesures** : 678 tests cargo ; suites Todo et Réservations (312/312) ; vue de 300 documents de 64 Kio : 3 s → 10 ms ; ingestion piégée de 10 000 éléments : 24,6 s → 99 ms ; 10 000 éléments ingérés en 85 à 93 ms ; un visiteur passe 32 fois sur 32 sous 70 connexions d'une même adresse.
- **Écarts** : deux tests modifiés pour un changement délibéré de règle (document `null`, clé étrangère sur `json`), consignés dans `docs/08-decisions.md`.
- **Questions ouvertes** : désigner une ligne existante depuis un élément de flux (`json_id`, en cours) ; mise à jour depuis un flux (`on conflict do update`) ; plafond de 64 Kio pour `response.json` ; déni de service réparti sur la connexion (une quarantaine de clients) ; deux tests sensibles au temps sous forte charge (`batches`, `login_limit`).

## Autorité des écritures, historique, recherche, images et démos illustrées (8 décembre 2026)

- **Fait** : tables d'autorité, insertions et déplacements dans un conteneur gardé, colonnes de rôle, droits dérivés, règles lues en entier ; rôle donné par un membre lié à son donneur (`granted_by ... on delete cascade`) ou déclaré (`unscoped`) ; `lingot export` ; historique par ligne (`with history`) et sa rétention (`keep <n> days`, purge par tranches de 250) ; recherche plein texte (`matches`, index par paquets de 256 id, format de données 4) ; `lingot access` signale les vues lisibles par un identifiant deviné (`guessable`) ; images servies dans la page (`download ... as image`, E0513) ; retours de l'essai de la démo Fil (fichier trop gros ramené au formulaire, `expose` avec un fichier facultatif, import et export des fichiers) ; recherche géographique (`within`, `inside`, tri par `distance`, E0226) ; démos en ligne redéployées (image 5) avec avatars et photos.
- **Mesures** : 983 tests cargo ; suites Todo et Réservations passées à chaque livraison ; rejeu des 324 applications d'essai sans aucune application refusée devenue admise ; recherche plein texte sur un million de lignes : mot rare 0,17 ms, construction à `migrate` 81 s → 30 s, écriture 4 600 → 5 800 lignes/s ; purge d'un million de versions d'historique en une minute, 2 000 écritures/s concurrentes à p50 16 ms ; géographie sur un million de lieux : rayon de 5 km trié par distance en 0,06 ms (p99 0,11 ms), index construit en 1,5 s, écriture 76 000 lignes/s (190 000 sans index).
- **Écarts** : tests modifiés pour des changements délibérés de règle (rôle donné, format de données, nombre de ressources MCP, import des fichiers), chacun consigné et daté dans `docs/08-decisions.md`.
- **Questions ouvertes** : coût d'écriture de l'index plein texte (seule une structure par couches le réduirait vraiment) ; rétrogradation d'un rôle donné refusée même quand elle couvre encore les dons ; une image relue et hachée à chaque affichage ; pas de fichier par l'API ; distance sur sphère, sans polygones ; testeur adverse complet limité par les garde-fous de l'API, contrôles à la compilation et non-régression à la place.

## Rapports n° 38 à 41, connexion OIDC et supervision de production (8 décembre 2026)

- **Fait** : corrections des rapports n° 38 (ligne créatrice, déplacement du donneur, cache des images, `guessable`, import en une transaction) et n° 39 (colonne de conteneur sans `references`, rôle global d'un compte neuf, identifiants bornés à 2^53 − 1) ; au rapport n° 40, la dispense de la ligne fondatrice est refondée sur les épreuves des règles plutôt que sur les types des colonnes, ce qui ferme la classe de contournements vue trois rapports de suite ; `lingot restore` contrôle les compteurs ; connexion par un fournisseur d'identité (OIDC : code d'autorisation, PKCE, RS256 et ES256 sur `ring`, liaison par émetteur et `sub`, E0514) et corrections du rapport n° 41 (verrou par émetteur, bornes par /48) ; supervision de production intégrée au binaire (métriques par route déclarée, séries sur 1 h, 24 h et 30 jours, erreurs 5xx regroupées, requêtes lentes, journal JSON consultable, `X-Request-Id`, tableau de bord HTML sans script ouvert par ticket, `lingot monitor`, `lingot logs`, alertes facultatives par webhook) ; démos en ligne redéployées avec la supervision (image 7, tableau de bord fermé au public).
- **Mesures** : 1 155 tests cargo ; suites Todo et Réservations passées ; rejeu des 324 applications d'essai sans aucune application refusée devenue admise (rapports n° 38 à 40) ; import d'un million de tâches en une transaction 13,1 à 13,4 s, comme avant ; supervision ≈ 0,2 µs par requête mesurée morceau par morceau, soit environ 2 % du temps processeur sur la page la plus légère (entre 0 et 3,5 % sur une machine chargée).
- **Écarts** : un test du testeur changé au rapport n° 39 (inscription sans `references` désormais refusée, conséquence voulue) ; deux tests instables corrigés dans les tests (lots bornés à 20 ms d'horloge réelle) ; nombre de ressources MCP porté à 32 puis 33 ; chacun consigné et daté dans `docs/08-decisions.md`.
- **Questions ouvertes** : OIDC sans liaison d'un compte existant, sans action à la première connexion, sans déconnexion chez le fournisseur, flux en mémoire ; supervision sans export Prometheus, percentiles par route depuis le démarrage, coût à remesurer sur une machine au repos ; contre-essai de la supervision par le testeur en cours ; test d'arrêt `sigterm_during_a_batch_job_resumes_it_with_an_exact_total` instable sous charge.

## Traductions, réduction des images, rapports n° 42 à 44 (8 décembre 2026)

- **Fait** : corrections du rapport n° 42 (supervision : panique sur `since`, journal effaçable par des 404 ou des redémarrages, ticket consommé par un aperçu de lien, identifiant de requête lisible, part réservée aux événements du serveur) ; traductions (`[i18n]`, catalogues `messages/<langue>.toml` vérifiés à la compilation, `{{t ...}}`, pluriels, formats, choix de la langue, E0109, E0227, E0228, E0515, E0516) et corrections du rapport n° 43 (interpolation refusée dans les animations SVG, lien de langue, isolation bidi, `Vary`) ; réduction des images à l'envoi (`file as image(n)`, décodage dans un processus enfant borné, métadonnées et position GPS retirées) ; contre-essai des rapports n° 42 et 43 (rapport n° 44 : plafonds par sorte de ligne au journal et à la console, `X-Forwarded-Proto` cru seulement derrière un mandataire déclaré, échange du ticket limité au même site) ; démo Fil bilingue, photos de téléphone acceptées, démos redéployées (image 12).
- **Mesures** : 1 262 tests cargo ; suites Todo et Réservations passées à chaque livraison ; rejeu des 324 applications d'essai sans changement de verdict ; `{{t}}` à 0,1–0,2 µs par appel ; photo de 12 Mpx (6,4 Mo) réduite à 1600 px en 0,16 s et 36 Mio ; 2,2 à 2,7 photos/s sous 0,5 cœur et 192 Mio ; binaire +706 Ko ; journal de 128 Mio tenu 7 h 20 sous un flot de requêtes anonymes (5 min avant le rapport n° 44).
- **Écarts** : quatre dépendances ajoutées (`jpeg-decoder`, `png`, `image-webp`, `jpeg-encoder`) ; tests changés pour des changements délibérés de règle (échange du ticket en deux temps, plafonds du journal, ressources MCP 34), chacun consigné ; marqueurs de conflit laissés une fois dans `docs/02` par une fusion, retirés à la fusion suivante.
- **Questions ouvertes** : coût de la supervision à remesurer sur une machine au repos ; vignettes tirées d'une image rangée ; HEIC non lu (le navigateur convertit) ; langues à plus de deux formes de pluriel ; test `a_full_hash_queue_makes_a_visitor_wait` sensible à la charge.

## Exports CSV, rapport n° 45, composants d'interface (8 décembre 2026)

- **Fait** :
  - exports CSV (`download ... as csv`) ;
  - corrections du rapport n° 45 (réduction des images) ;
  - première tranche des composants d'interface, d'après ExhaustiveUI (accord du propriétaire pour reprendre ses thèmes et ses styles) : `[ui]`, attribut `ui` sur les éléments natifs, sous-ensemble fermé de Tailwind 4 produit en Rust, feuille hachée et compressée, budgets de poids et règles de référencement dans `lingot check` ;
  - la démo Fil est réécrite avec ces composants : messages d'erreur traduits à la place des codes bruts, un seul lien de langue.
- **Mesures** :
  - Fil : 5 Ko de CSS compressé, pas de JavaScript ajouté, LCP local 43 ms, Lighthouse accessibilité 93 → 100 et SEO 90 → 100 ;
  - binaire de 8,57 à 9,11 Mo.
- **Écarts** :
  - Lingot produit lui-même le CSS en Rust, au lieu d'exiger le CLI Tailwind (le propriétaire m'a laissé juge ; voir `docs/08-decisions.md`) ;
  - tout est opt-in par `[ui]`, pour ne pas casser les applications gelées.
- **Questions ouvertes** :
  - composants à JavaScript (liste filtrée, calendrier, dialogue), à charger seulement sur les pages qui les emploient ;
  - icônes ;
  - autres thèmes (Lara, Material, Nora) ;
  - compression du HTML ;
  - contre-test du testeur sur les composants : fait (rapport n° 46, 2 défauts hauts, 7 moyens, 12 bas). Corrigé, sauf 4 bas laissés avec leur raison (`docs/08-decisions.md`).

## Composants d'interface, deuxième tranche (9 décembre 2026)

- **Fait** :
  - icônes d'ExhaustiveUI (278, compressées dans le binaire, écrites dans la page à la vérification) ;
  - dialogue, tiroir, menu, onglets, accordéon, infobulle et notification en HTML natif, sans JavaScript ;
  - premier module JavaScript servi par Lingot, la liste filtrée, chargée seulement sur les pages qui l'emploient ; budget JavaScript par page dans `lingot check` ;
  - vitrine `examples/ui` ; Fil enrichi (menu de compte, confirmation de suppression, notification après publication).
- **Mesures** :
  - binaire : +165 Ko, dont 38 Ko d'icônes ;
  - Fil : CSS 6,4 Ko compressés, JavaScript inchangé (mise à jour en direct seule) ;
  - vitrine : CSS 7,2 Ko et JavaScript 2,5 Ko compressés ; Lighthouse accessibilité et SEO 100 ; LCP local 56 ms.
- **Écarts** :
  - exception de plus à « aucun JavaScript » (modules servis par Lingot, décision datée) ;
  - plafonds CSS par défaut relevés à 120 000 / 16 000 octets ;
  - trois recettes MCP de plus (39 ressources).
- **Questions ouvertes** :
  - Échap sur l'infobulle ;
  - annonce de la notification présente au chargement ;
  - source paginée côté serveur pour la liste filtrée ;
  - compression du HTML ;
  - contre-test du testeur : fait (rapport n° 47, 3 défauts hauts dans la liste filtrée, tous corrigés) ; pages HTML désormais compressées en gzip, jeton anti-falsification masqué contre BREACH ; 27 tests navigateur (`node scripts/browser/run.mjs`).

## Composants d'interface, troisième tranche (9 décembre 2026)

- **Fait** :
  - tri déclaré par la vue (`sort (...)`, un plan et un index par ordre, E0410) ;
  - tableau de données triable et paginé sans JavaScript, paginateur, fil d'Ariane, étapes, progression, squelette, état vide, menu latéral (E0522) ;
  - calendrier des champs date (deuxième module JavaScript) ;
  - vitrine : tableau des 249 pays et page de navigation ;
  - Fil : paginateurs.
- **Mesures** :
  - `/countries` : 3,4 Ko de HTML compressé, sans JavaScript ;
  - calendrier : 3,7 Ko compressés ;
  - Lighthouse accessibilité et SEO 100 ;
  - 52 tests navigateur.
- **Écarts** : plafonds CSS par défaut relevés à 140 000 / 19 000 octets (la feuille de tous les composants : 91 Ko, 12,3 Ko compressés) ; calendrier actif sauf sur écran tactile.
- **Questions ouvertes** :
  - pas de page précédente ni de total (curseurs vers l'avant seulement) ;
  - pas de lignes en cartes sur mobile ;
  - pas de sélection de lignes ;
  - contre-test du testeur : fait (rapport n° 48, 2 hauts, 6 moyens, 9 bas). Corrigé : curseurs signés par HMAC, calendrier placé selon la place et la direction, vérifications robustes aux blocs, avatar. Laissé : un dépassement `too_costly` de la lecture bornée, antérieur, qui révèle encore approximativement des lignes cachées entre deux lignes visibles (seul un index sur le filtre l'évite).

## Composants d'interface, quatrième tranche (9 décembre 2026)

- **Fait** :
  - thèmes Lara, Material et Nora importés d'ExhaustiveUI, `[ui] theme` vérifié (E0130) ; contraste AA tenu en clair et en sombre pour 22 palettes, par un test et des surcharges (Material, Nora) ;
  - thème au choix du visiteur sans script : `[ui] themes`, `/_lingot/theme/<nom>`, cookie `lingot_theme`, `{{request.theme}}`, une feuille par thème, liens vérifiés (E0517) ; vitrine : bouton de thème dans l'en-tête ;
  - accessibilité : Échap cache l'infobulle (module `tooltip`, 966 octets), la notification présente au chargement est annoncée (module `toast`, 1 346 octets), le bouton du calendrier est nommé par `data-calendar-label` (E0518), le calendrier ouvert rend la page `inert` ;
  - page précédente des paginations à curseur (`rel="prev"`) : lecture à rebours dans redb, curseur signé « avant », aller-retour sans doublon ni trou, lignes cachées jamais montrées, 400 `invalid_cursor` pour un curseur forgé ; refusée pour une vue de recherche ou de distance (E0522) ;
  - B7 (rapport n° 48) : message et correction exacts, le jugement à travers l'inclusion n'est pas fait.
- **Mesures** :
  - feuille de tous les composants (indigo) : Aura 91 061 o (12 355 gzip), Lara 89 888 (12 264), Material 90 254 (12 435), Nora 87 424 (11 949) ;
  - vitrine : Aura 61 022 (10 342), Lara 60 980 (10 339), Material 60 998 (10 455), Nora 58 622 (10 103) ; JavaScript au plus 15 134 (5 627) ;
  - 67 tests navigateur (5 nouveaux).
- **Écarts** : quatre tests existants changés délibérément (thème `lara` accepté, `data-calendar-label` exigé, module d'infobulle chargé, noms du bouton du calendrier), notés dans `docs/08-decisions.md`.
- **Questions ouvertes** :
  - un en-tête triable dans une inclusion (B7) ;
  - pas de numéros ni de total ; pas de page précédente en recherche ;
  - le thème choisi vit dans un cookie, pas dans l'adresse.

## Rapport n° 49 (9 décembre 2026)

- **Fait** :
  - H1 : le calendrier s'ouvre dans la couche supérieure (`popover="manual"`, ancrage CSS) ; dans un dialogue modal, un tiroir ou des onglets, il passe au-dessus, cliquable et entier, à 1 280, 360 et 320 px, en RTL et au clavier seul ; `inert` de la tranche 4 vérifié dans un dialogue ;
  - M2 : vitrine sans défilement horizontal à 320 px (bouton icône non rétrécissable, titre tronqué, étapes horizontales contenues) ; M3 : titre et flèches grégoriens en persan et en `-u-ca-…` ;
  - M4 et B6 : `cursor =>` ne reçoit que `cursor text = null`, `:cursor` et `:sort` ne servent pas de filtre (E0212), `limit` à toutes les vues d'un `or` ou à aucune (E0607) ;
  - M1 : curseur d'une vue qui lit la session signé sous une clé du lecteur ; l'oracle par ses propres lignes est jugé inhérent et documenté ; pas de chiffrement du curseur (B8), raison notée ;
  - M5 : inclusion refusée dans un composant jugé par sa structure (E0517), au lieu de déplier les inclusions ;
  - B1 à B5, B7 : `&nbsp;`, caractères sans largeur, texte caché et `aria-labelledby` vers un élément vide ne nomment rien ; rien de focalisable dans un en-tête triable ou une pagination ; squelette vide et sans attributs d'accessibilité ; dates littérales qui existent ; un champ par `<label>` ; jour actif visible après redimensionnement ; liens de tri qui gardent un `q` de plus de 2 048 octets.
- **Mesures** :
  - module du calendrier : 12 506 octets (4 876 en gzip, plafond 5 000) ;
  - `spec.md` MCP : 19 495 octets, inchangé ; fiches E0212, E0517, E0518 et recette `pagination` sous leur budget ;
  - 83 tests navigateur (16 nouveaux) ; `cargo test` : 1 469 tests, aucun échec.
- **Écarts** : aucun test existant modifié.
- **Questions ouvertes** :
  - déplier les inclusions statiques avant les règles de structure (analyseur à deux passes) ;
  - l'oracle du budget de lecture ne disparaît qu'avec un filtre d'accès servi par l'index ; `lingot access` pourrait le signaler.

## Site : page Composants, documentation des composants, `llms.txt` (9 décembre 2026)

- **Fait** :
  - entrée « Composants » dans le rail (icône, entre Docs et Démos), le pied de page et l'accueil ; page `/components/` (et `/fr/components/`) : 36 démonstrations rendues par le binaire, rangées en sept familles, avec leur gabarit, leurs options et leurs codes d'erreur, plus l'échantillon des quatre thèmes en clair et en sombre (huit cadres) ;
  - la feuille est celle de Lingot, relevée par `site/components-app/generate.py` (deux petites applications `[ui]` servies sur le port 8115), bornée par `@scope` aux cadres ; `site.css` passe dans `@layer site` pour que rien ne déborde dans un sens ni dans l'autre ;
  - page de documentation `/docs/interface/` : `[ui]`, tableau des composants et options, champs et messages, classes, superpositions, navigation, tableau et pagination, modules JavaScript et leur poids, icônes (les 278 noms), thèmes, codes d'erreur, limites ; la section de `docs-language` réduite à un paragraphe ; liens de `progress` mis à jour ;
  - `/llms.txt` produit par `build.py` à partir des pages ; rail du téléphone sur deux lignes (il débordait déjà à 375 px avec six entrées).
- **Mesures** :
  - `/fr/components/` : HTML 127 078 octets (20 676 en gzip -9, 16 830 en Brotli) ; feuille du catalogue 197 318 (19 909, 14 546) ; avec `site.css`, environ 44 Ko compressés en gzip, polices du site en plus (109 Ko, partagées) ; aucun JavaScript ;
  - `/docs/interface/` : 48 394 octets (13 314 en gzip) ;
  - Lighthouse (Chrome sans tête) : accessibilité, bonnes pratiques et SEO à 100 sur `/fr/components/` (bureau et mobile), `/components/` (mobile) et `/fr/docs/interface/` ;
  - 1 130 liens internes vérifiés dans `site/dist`, aucun mort.
- **Écarts** : aucun fichier de `crates/` touché ; les composants à module sont montrés dans leur état natif, la notification dans son cadre.
- **Questions ouvertes** :
  - la démo `https://ui.lingot.run` est liée mais pas encore en ligne ;
  - le site n'a pas de mode sombre : le sombre ne se voit que dans les cadres des thèmes ;
  - la feuille du catalogue pèse 197 Ko bruts, dont 86 Ko pour les huit variantes de l'échantillon : Lingot écrit les valeurs des jetons dans les règles, un thème n'est donc pas qu'un jeu de variables.

## Composants d'interface dans le MCP (9 décembre 2026)

- **Fait** :
  - catalogue des composants pour les agents, tiré du code : ressource `lingot://ui` (index), gabarit `lingot://ui/composants/{nom}` (34 fiches), ressource `lingot://ui/classes` (sous-ensemble Tailwind en familles), outils `ui_component` (une ou plusieurs fiches, alias d'autres bibliothèques) et `ui_class` (jugement exact de E0519) ;
  - fiches de `lingot_ui::guide` : règles et codes, obligatoire, exemple ; chaque exemple passe `lingot check`, chaque obligatoire retiré rend son code (test) ;
  - recette `ecran-crud` : formulaire et erreur, notification, tableau trié et paginé, état vide, dialogue de confirmation ; compilée par un test ;
  - défaut corrigé : une surcouche (`dialog`, `drawer`, `menu`, `popover`) dans `{{#each}}` est refusée (E0517) ; les corrections d'E0517 et E0501 qui la conseillaient sont réécrites ;
  - page `docs-agents` du site (fr, en) : ressources, outils, parcours conseillé, `AGENTS.md` et `CLAUDE.md` à poser dans une application.
- **Mesures** (réponses JSON-RPC réelles de `lingot mcp`, octets de la ligne, puis du texte) :
  - `lingot://ui` : 4 348 (4 095) ; `lingot://ui/classes` : 4 262 (3 995) ; fiche `dialog` : 1 196 (948) ; une fiche : 234 à 995 octets de texte, 21 341 pour les 34 ;
  - `ui_component` : 915 (765) pour `datatable`, 2 605 (2 379) pour trois fiches, 965 (413) pour un nom inconnu ; `ui_class` : 160 (11) quand tout passe, 2 082 (945) pour quatre classes refusées ; `tools/list` : 3 510 ;
  - recette `ecran-crud` : 1 998 octets ; `spec.md` inchangé (19 495).
- **Écarts** : `lingot new` et `lingot init` n'existent pas, non créés (le site donne l'`AGENTS.md` à poser à la main). Un test existant étendu (inventaire des ressources, 40 → 43, budget des deux nouvelles).
- **Questions ouvertes** :
  - la fiche d'erreur E0517 est presque pleine (958 octets) : la prochaine règle de structure demandera de la scinder ;
  - le texte de repli d'un `<progress>` ou d'un `<meter>` compte comme libellé (`<label><progress>40%</progress></label>` passe sans autre texte).

## Sites publics : langue dans le chemin, pages en cache, `public/`, sitemap (9 décembre 2026)

- **Fait** :
  - `[i18n] path = true` : la première langue à la racine, les autres sous `/<code>/`, `request.lang` tiré du chemin seul (ni cookie ni `Accept-Language`, aucune redirection selon le navigateur) ; 308 de `/en` vers `/en/` et de `/fr/x` vers `/x` ; liens internes vers une page préfixés au rendu, jamais `/static/`, `/api/`, `/_lingot/`, `/_action/`, un `download` ou `public/` ; lien de langue vers l'adresse équivalente ; `canonical` et `hreflang` (avec `x-default`) écrits avant `</head>` sur `[seo] origin` ; page sous un code de langue refusée (E0508) ;
  - `cache interval '<n> <unité>'` sur une page : `public, max-age`, `ETag` fort (corps brut et gzip distincts), 304, aucun cookie ; refusé à la compilation (nouveau code E0523) pour toute page qui peut dépendre du visiteur ; garde à la sortie de chaque requête : une réponse `public` qui pose un cookie repasse en `no-store` ;
  - dossier `public/` servi à la racine (à plat, plus `.well-known/`), liste d'extensions fermée, 1 Mio, 50 fichiers, conflit avec une page refusé (E0108) ;
  - `[seo] sitemap = true` : `/sitemap.xml` écrit à la vérification, pages `cache` sans paramètre de chemin, dans chaque langue avec `hreflang` ;
  - exemple `examples/site/` (fr et en, cinq pages en cache dont `/blog/{id}`, `robots.txt`, `llms.txt`, `favicon.svg`, sitemap) ;
  - recette MCP `site`, fiches E0108, E0508, E0515, E0523 ; section « Sites publics » de la spécification ; page `docs/language` du site (fr, en).
- **Non fait** : point 4, coloration des blocs de code (reporté, noté dans les décisions).
- **Mesures** :
  - `examples/site` : feuille 19 479 octets (4 093 en gzip), aucun JavaScript ;
  - `spec.md` MCP : 19 495 octets, inchangé ; recette `site` 1 834 octets ; fiche E0523 606 octets ;
  - tests ajoutés : `crates/lingot-check/tests/site.rs` (4), `crates/lingot-web/tests/site.rs` (3), test unitaire de la garde des cookies.
- **Écarts** : deux tests existants changés délibérément : un déclencheur E0523 ajouté à `errors.rs`, le compte des ressources MCP passé de 40 à 41 (`mcp.rs`). Sans `path = true`, les gabarits compilés et les réponses sont inchangés.
- **Questions ouvertes** :
  - la page de connexion reste sans préfixe de langue ;
  - un export statique des pages `cache` (pour un hébergement sans serveur) serait la suite naturelle ;
  - le test navigateur M5 (frappe dans une liste de 5 000 options, processeur ralenti quatre fois) a échoué une fois sur cette machine chargée (111 ms pour 50), puis passé seul (83 sur 83) ; ce code n'a pas été touché.

## Rapport n° 50 : boucle du MCP, fausses E0228, outils de composants bornés (9 décembre 2026)

- **Fait** :
  - majeur : un octet UTF-8 invalide arrêtait `lingot mcp` sans message (code 0) ; la boucle lit des octets, répond `-32700` (`id` null) et continue ; lignes de plus de 1 Mio jetées avec `-32700`, CRLF et dernière ligne sans `\n` acceptés, requête non objet et `id` objet refusés (`-32600`) ;
  - E0228 « used by no template » n'est plus émise quand un gabarit est refusé, et passe après toutes les autres erreurs (`lingot_check` en rend 20) ;
  - `ui_component` : noms en minuscules, séparés par tout blanc, dédoublonnés, 8 au plus, 4 Ko d'entrée au plus, tous les inconnus cités ; `ui_class` et `resources/read` : écho tronqué, entrée bornée ; types JSON faux nommés (`dark` booléen exigé) ;
  - `check` aligné sur les fiches : `ui="empty"` refusé dans le corps d'un `{{#each}}`, `<a ui="button">` sans `href` refusé (E0517) ; correction propre au menu dans une boucle ; `mailto:` interpolé refusé avec un message qui dit pourquoi ;
  - `ui_class` : `P-4` propose `p-4`, `md:p-4/2` n'est plus une « opacité » ; alias `spinner`, `loader`, `offcanvas`, `sheet`, `popup`, `confirm`, `navbar`, `pill` ; `dropdown` mène à `menu` et cite `select` ;
  - documentation : favicon et mode sombre dans `lingot://ui`, `static/ada.png` dans le contexte des exemples, date lisible (fiche `datatable`), ordre des `null` (fiche `sort`), `request.target`, `request.lang`, `request.theme` dans `spec.md` et la correction de E0505 ; spécification et pages `docs-agents`, `docs-interface` du site (fr, en).
- **Mesures** :
  - 35 Ko de `button ` : 3 590 111 octets avant, un refus de 309 octets après ; 500 `button` : une fiche ;
  - CRM du testeur avec `{{t}}` dans `<meta>` : 13 E0228 et 1 E0501 avant, l'E0501 seule après ;
  - `spec.md` : 19 495 → 19 487 octets ; `lingot://ui` : 4 095 → 4 310 octets de texte ; fiches touchées sous 1 000 (`sort` 814, `datatable` 765, `button` 687).
- **Écarts** : aucun à la spécification ; deux règles de gabarit ajoutées (E0517), toutes les applications du dépôt passent.
- **Laissé** : `<meta name="description">` traduisible et `<title>` par page (A2), et un `/favicon.ico` servi par défaut : au chantier du référencement en cours (langue dans le chemin, cache, fichiers à la racine) ; noms propres de thèmes et E0516 (A4), avatar texte lu deux fois (A11).
- **Questions ouvertes** : un appel `ui_component` qui mêle noms connus et inconnus reste un refus entier ; le rendre partiel demanderait un `isError` à moitié vrai.

## Rapport n° 51 : fuite par le cache, redirections ouvertes, `{{#head}}` (9 décembre 2026)

- **Fait** :
  - critique : E0523 voit `session.user_id` partout (un seul parcours, `View::reads_session`, pour `cache` et le partage des images), et une page `cache` est rendue pour un anonyme : aucune session, langue ni thème tirés des en-têtes, même si l'analyse était contournée ;
  - majeurs : chemin à `//` ou `\` → 404 avant tout ; un seul contrôle de toute adresse `Location` (`text::location_ok`), sauf la redirection vers le fournisseur OIDC ; lien de langue rebâti depuis la route reconnue et ses paramètres déclarés, racine de la langue sur une page d'erreur ; `then=/en` compris ;
  - `public/` et `static/` liens symboliques ou fichiers refusés (E0108) à la vérification comme au démarrage ;
  - mineurs : conflit `public/` et `download` (E0108), liens normalisés puis préfixés, `<link rel="prev|next|alternate">` préfixé, E0515 nomme l'ancre, `formmethod` borné (E0507), paramètres non déclarés ignorés par une page `cache` ;
  - restes du rapport n° 50 : `{{#head}}` (titre et description par page, la mise en page donne le défaut), `<meta name="description" content="{{t ...}}">` admis, `/favicon.ico` 204 par défaut ; `examples/site` les emploie.
- **Mesures** : `spec.md` 19 487 → 19 489 octets ; recette `site` 1 834 → 1 952 ; fiches touchées sous 1 000 octets servis (E0501, la plus longue, raccourcie à moins de 1 000 : « commentaire HTML », exemples de `command` resserrés).
- **Écarts** : aucun à la spécification, mise à jour (Sites publics, Formulaires, interdits des gabarits). Trois tests changés pour des règles changées, notés dans `08-decisions.md`.
- **Laissé** : `[data] path` relatif lu depuis le dossier courant (hors périmètre du rapport).
- **Questions ouvertes** : un bloc `{{#head}}` dans une inclusion est refusé ; un composant qui voudrait poser son titre devra passer par la page.

## Rapport n° 52 : blocs de code coloré, lingot.run en Lingot (9 décembre 2026)

- **Fait** :
  - `{{#code <langage>}} ... {{/code}}` : code littéral, coloré à la compilation (`lingot`, `html`, `sh`, `toml`, `json`, `css`, `text`), entièrement échappé, jamais lu comme gabarit ; E0120 pour un bloc mal formé ou mal placé, E0106 au-delà de 64 Kio ; style fourni aux applications `[ui]` qui en ont un ;
  - `page "/docs/"` : barre finale admise pour une page, `/docs` → 308 `/docs/` ;
  - `examples/lingot-run/` : les 26 pages de lingot.run (13 par langue, anglais à la racine, français sous `/fr/`), rail, table des matières, pied de page, catalogue des composants, `cache interval '1 hour'`, `public/`, sitemap, `{{#head}}`, blocs de code ; `tools/import.py`, `tools/compare.py`, `tools/weigh.py` ;
  - documentation : spécification (Sites publics, gabarits, chemins), `docs-language` du site (fr, en), `spec.md`, recette `site` et fiche E0120 du MCP.
- **Mesures** : `compare.py` : 26 pages et 11 fichiers, mêmes adresses, même texte, même code, mêmes liens, un écart (défaut du site statique) ; poids +0,3 % ; Lighthouse 97 à 100 contre 99 à 100 en performance, 100 ailleurs des deux côtés ; captures identiques au pixel près hors 404. Détail dans `08-decisions.md`.
- **Écarts** : deux extensions délibérées, notées : la barre finale et le bloc `{{#code}}`.
- **Questions ouvertes** (les manques trouvés, liste complète dans `08-decisions.md`) : contenu rédigé par langue sans 6 000 messages, page 404 de l'application, Open Graph traduisible, `public/` qui lit `[seo] origin`, compression gardée pour les pages `cache`.

## Rapport du testeur n° 52 et manques de lingot.run (9 décembre 2026)

- **Fait** :
  - lot A (rapport n° 52) : attribut répété refusé sur tout élément (E0501) ; `{{#head}}` dans `<head>` (mise en page) ou hors de tout élément (page), sans texte hors `<title>` (E0506) ; `canonical` et `hreflang` écrits à la main refusés quand la langue est dans le chemin (E0501) ; segment `.`, `..`, `%2E%2E` → 404 ; `/favicon.ico` : 204 sans `Content-Type`, 405 hors `GET`/`HEAD`, jamais servi par une page `/{slug}` ;
  - lot B : `templates/404.html` dans la mise en page et la langue du chemin, `X-Robots-Tag: noindex` sur toute page d'erreur ; `s-maxage` pour le cache partagé, `max-age=0, must-revalidate` pour le navigateur ; réponse des pages `cache` gardée (et compressée une fois) jusqu'à sa fin ou la prochaine écriture ; `public/` à sous-dossiers (trois niveaux, 50 fichiers) ; Open Graph et Twitter traduisibles, `request.url` ; un gabarit par langue (`page.fr.html`, `page.en.html`, même structure vérifiée) ; `request.section` ;
  - `examples/lingot-run` converti : un gabarit par langue pour chaque page et pour la 404, rail par section, polices sous `/fonts/` ;
  - documentation : spécification (sous-section datée, passages révisés barrés), décisions, `spec.md`, recette `site` et fiches du MCP, pages `docs-*` du site (fr, en).
- **Mesures** :
  - lingot.run : 6 325 clés de catalogue → 23 ; `compare.py` : une différence avant et après, la même (défaut du site statique) ;
  - `/docs/language/` (gzip, une requête à la fois) : 2,39 ms → 0,14 ms ; 2 137 → 14 264 req/s à 16 ; `/fr/progress/` : 3,85 ms → 0,15 ms.
- **Écarts** : deux tests changés pour des règles changées (attribut répété, `Cache-Control`), notés dans `08-decisions.md`.
- **Questions ouvertes** : pas de brotli (dépendance lourde, le CDN recompresse) ; pas de purge du CDN ; une section qui ne suit pas l'adresse demanderait une déclaration par page ; les erreurs 400 et 403 gardent la phrase de Lingot, en anglais.

**Question ouverte (9 décembre 2026, vérification de la fusion du rapport n° 52).** `rapport_49_b7_a_long_q_survives_the_sort_and_page_links` a échoué une fois dans la suite complète : un lien de tri ou de page recopiait le paramètre non déclaré `zz`. Le test a été relancé 40 fois seul, puis 48 fois en parallèle par lots de 12, sans aucun échec. La cause n'est pas trouvée, et l'enquête est confiée au prochain contre-test.

## Rapport du testeur n° 53 (9 décembre 2026)

- **Fait** :
  - Mo1 : la réserve des pages `cache` compte ses clés dans les 64 Mio, et ne garde pas une clé de plus de 2 Kio ;
  - m7 : seule une écriture qui touche une table vide la réserve ; gzip fait à la demande, niveau 6 pour une réponse non gardée ;
  - m1 : la même structure entre langues se lit dans l'analyse (adresses, `lingot-*`, valeurs d'attribut, conditions) ; blanc autour de `=` refusé ;
  - m2 : le `{{#head}}` d'une page porte son `<title>` (E0520), dans chaque version ;
  - m3 : formulaire d'action refusé dans `404.html` ; m4 : un `returns one` vide rend `404.html` (spécification alignée) ;
  - m5 : `public/static`, `public/api`, `public/<langue>` refusés ; m6 : metas d'adresse limitées à `{{request.url}}` ou `https://` ;
  - m8 : plus d'erreurs en cascade autour des versions par langue ; m9 : `request.section` vient de la route déclarée ;
  - défaut du test `rapport_49_b7` corrigé (le curseur base64url contenait « zz ») ;
  - documentation : spécification, décisions, fiches E0108, E0501, E0506, E0516, E0520, recettes `site` et `traductions`, pages `docs-language` du site (fr, en), lingot.run régénéré.
- **Changement cassant** : depuis le rapport n° 52 (B5), une description ou une balise de partage écrite en dur ne compile plus dans une application à plusieurs langues (le CRM du testeur 50). E0516 le dit maintenant à part et nomme la clé à créer (`meta.description`) et la balise réécrite. Nouveaux refus de ce lot, à connaître pour une application existante : `{{#head}}` de page sans `<title>` (avec `[ui]`), blanc autour de `=`, `og:url` ou `og:image` qui ne sont ni `{{request.url}}` ni `https://`, dossier `public/static`, `public/api` ou `public/<langue>`, formulaire d'action dans `404.html`, versions par langue dont les adresses externes ou les requêtes diffèrent.
- **Mesures** : 4 300 adresses de 64 Ko : 347 → 17 Mio de RSS ; rendu manqué d'une page `cache` en identité : 2,62 → 0,44 ms ; une action en échec ne fait plus rendre les pages gardées.
- **Écarts** : deux tests changés, notés dans `08-decisions.md` (défaut du test `rapport_49_b7`, règle E0520 dans `rapport_52.rs`).
- **Questions ouvertes** : `templates/` reste lu sans sous-dossiers ; un formulaire de la mise en page reste sans jeton sur la page 404 (non signalé par le testeur, non refusé) ; la page 404 lit encore `session.user_id` et `request.error` (sans fuite, vérifié par le testeur).

## Interface riche, tranche 1 : formulaires sans rechargement (9 décembre 2026)

- **Fait** :
  - `<form ui="form" lingot-action>` : envoi par le module `form` (`X-Lingot-Form`), réponse 200 ou statut du code d'échec avec `X-Lingot-Location`, relecture de la page coupée au formulaire, aux zones `lingot-live` et aux notifications ; `aria-busy`, boutons désactivés, pas de double envoi, message hors ligne, saisie gardée, focus au premier champ fautif ;
  - validation à la sortie d'un champ (`data-rules` tirées des types et des `check` de l'action, messages `ui="error"` de l'application rendus cachés) ;
  - `ui="form autosave"` : envoi après une pause et à la sortie d'un champ, états annoncés (`role="status"`), conflit 409 signalé sans écraser (E0517 si l'action n'a pas de code 409) ;
  - textes `data-form-offline`, `-saving`, `-saved`, `-conflict` vérifiés (E0518) ; liste filtrée et calendrier repris après remplacement (`lingot:swap`) ;
  - vitrine `examples/ui` : `/drafts` et `/drafts/{token}` ; `demo/fil` : publication sans rechargement ;
  - documentation : spécification, décisions, fiche `form` du catalogue MCP, `spec.md`, page `docs-interface` du site (fr, en).
- **Mesures** : `form.js` 10 809 octets, 3 932 compressés ; page la plus lourde de la vitrine 16 161 / 6 613 (budget 24 000 / 8 000).
- **Écarts** : un test changé, le nombre de ressources MCP (44 → 45, recette `formulaire-direct`).
- **Questions ouvertes** : une notification est perdue quand la page doit être rechargée (nombre de formulaires changé) ; la validation ne connaît que les règles d'un seul paramètre ; pas de mécanisme de version dans Lingot (motif écrit par l'application) ; un formulaire `autosave` ne mène pas ailleurs.
- **Test instable trouvé** (hors de ce lot, non corrigé) : `m1_a_cursor_serves_only_the_read_it_was_given_for` (`crates/lingot-web/tests/rapport_48.rs`) remplace le dernier caractère du curseur par `A` et attend un refus ; un curseur de 32 octets s'écrit en 43 caractères base64url dont le dernier ne peut être que `A`, `Q`, `g` ou `w` : le test échoue environ une fois sur quatre. Deux échecs dans la suite complète, trois passes seul.

## Configuration de production : TLS natif, mise à jour sans coupure (9 décembre 2026)

- **Fait** :
  - TLS natif facultatif : `[server] tls_cert`, `tls_key`, `http_redirect_port` (308 vers HTTPS), `hsts_max_age` (un an par défaut), `acme_webroot` (défi HTTP-01 de certbot) ; certificat rechargé au signal SIGHUP et quand ses fichiers changent, paire refusée sans coupure ; E0130 pour les clés qui ne vont pas ensemble ;
  - mise à jour sans coupure : SIGUSR2 lance `lingot serve <app> --takeover`, qui reçoit les ports par `SCM_RIGHTS` sur la socket Unix du serveur ; l'ancien finit ses requêtes et ferme la base, le nouveau l'ouvre ; source fautive : rien ne s'arrête ; schéma changé : l'ancien rouvre la base et reprend ; `sd_notify` (`READY=1`, `MAINPID`, `STOPPING=1`) pour `Type=notify` ;
  - défaut corrigé au passage : une connexion acceptée juste avant l'arrêt, requête pas encore lue, était fermée sans réponse ; elle est maintenant servie (même échéance d'une seconde) ;
  - `scripts/upgrade-under-load.py` (flot continu, mises à jour successives, contrôle des écritures) ; recette MCP `production` ; spécification, décisions, page `docs-commands` du site (fr, en) avec un `Caddyfile` et une unité systemd.
- **Mesures** : fenêtre d'attente des nouvelles connexions 32 à 39 ms (base vide), 37 à 56 ms (un million de lignes, 71 Mo), binaire optimisé ; 0 requête en échec sur 64 695, 0 écriture acquittée perdue, sur dix mises à jour sous charge ; binaire 10 136 096 → 10 545 192 octets (+4,0 %) ; aucune crate nouvelle.
- **Écarts** : un test changé, le nombre de ressources MCP (45 → 46, recette `production`).
- **Questions ouvertes** : pas d'ACME intégré (Caddy recommandé ; étude dans `08-decisions.md`) ; pas de HTTP/2 natif ; une requête envoyée sur une connexion gardée à l'instant même de sa fermeture peut échouer côté mandataire (limite de HTTP/1.1) ; la fenêtre tient surtout aux `fsync` de la fermeture et de l'ouverture (non décomposée) ; mise à jour sans coupure sous Linux seulement.

## Rapport n° 54 : formulaires sans rechargement (9 décembre 2026)

- **Fait** :
  - M1 : la réponse au POST du module porte elle-même le fragment, rendu dans la lecture que le fil d'écriture ouvre juste après la validation ; plus de relecture ni de cookie flash sur ce chemin ; le module n'adopte les champs cachés qu'après un succès ;
  - M2 : réessai seulement sur réseau coupé ou 502 à 504, de 2 à 64 s, six fois ; 401/403, 404, 413 et les autres refus arrêtent la sauvegarde avec leur texte (`data-form-expired`, `-gone`, `-too-large`, `-failed`), la saisie reste ;
  - M3 : le formulaire est reconnu à ses champs cachés (`cut_matching`), plus de rechargement ;
  - mineurs : pas de renvoi ordinaire (m1) ; `ui="form"` refusé dans une zone en direct par inclusion, `ui` comparé entre langues ; E0517 resserré ; saisie pendant l'envoi gardée ; « enregistré » exact ; pas de « requis » après un succès ; dialogue fermé et notification au-dessus ; 401 sans session ; message d'option double ; après un 409, version actuelle montrée et saisie à côté ; `\r\n` normalisé au serveur ; ports vérifiés par `run.mjs` ;
  - documentation : spécification, décisions, recette `formulaire-direct`, `spec.md`, fiches E0506, E0517, E0518 et `form`, pages `docs-interface` du site (fr, en).
- **Mesures** : `form.js` 10 809 → 13 491 octets, 3 924 → 4 808 compressés ; page la plus lourde de la vitrine 18 843 / 7 483 (budget 24 000 / 8 000) ; suite navigateur 102 / 102.
- **Écarts** : changement cassant (deux textes requis de plus, un avec `autosave`) ; trois tests changés délibérément (protocole, textes requis, F8).
- **Questions ouvertes** : l'heuristique de version ne prouve ni la même ligne ni le changement de la colonne ; deux formulaires de même action aux champs cachés identiques restent désignés par leur rang ; la notification est annoncée par deux régions `status`.

## Rapport n° 55 : production, après l'attaque du testeur (10 décembre 2026)

- **Fait** :
  - G1 : verrou de service (`flock` sur `.<fichier>.lock`) tenu par `serve` et `dev`, transmis au nouveau avec les ports ; `backup` et `export` passent par la socket (et attendent la fin d'une passation, 60 s au plus), `import`, `restore`, `migrate` et un second `serve` refusent ; le serveur attend une sauvegarde à chaud en cours avant de fermer la base ;
  - M1 : certificat et clé : fichier ordinaire, 1 Mio au plus, lus hors de la boucle d'acceptation, 10 s au plus ;
  - M2 : successeur muet 10 s après `closed` (`LINGOT_TAKEOVER_SECONDS`) : tué, la base rouverte, le service repris ;
  - M3 : protocole 2, jeton de 128 bits dans l'environnement de l'enfant et pid vérifié par `SO_PEERCRED` ; `--takeover` à la main refusé avec `kill -USR2 <pid>` ;
  - M4 : un téléversement en cours prolonge l'ancien (il continue d'accepter et de servir), `LINGOT_STOP_SECONDS` au plus ;
  - M5 : `form.js` ne laisse plus partir un texte restauré par le navigateur avec la version du nouveau rendu ; page restaurée du cache avant-arrière rechargée ;
  - mineurs : certificat expiré refusé au rechargement, avertissements au démarrage (dates, droits de la clé), SNI non couvert signalé, messages PEM et clé lisibles, `Host` strict, défi ACME (GET/HEAD, `nosniff`, dossiers vérifiés), 400 pour HTTP en clair sur le port TLS, `WWW-Authenticate` sur tout 401, champs cachés d'un refus tels qu'envoyés, `X-Lingot-Location` limité aux pages ;
  - documentation : spécification, décisions, recette `production`, pages `docs-commands` du site (fr, en).
- **Rejouages** (binaire `3c379ce`, puis corrigé) : `backup` en boucle pendant 40 mises à jour : panne à la deuxième, puis 40 sur 40 et 255 sauvegardes réussies ; `serve`, `import` et `export` pendant 8 mises à jour : panne à la première, puis 8 sur 8, 0 requête en échec, 0 écriture perdue ; faux successeur muet : coupure jusqu'à sa fin, puis reprise en 10,1 s ; voleur de ports avec un jeton deviné : `err denied` ; téléversement de 3 Mio à 1 Mio/s : coupé après 2 Mio, puis `303` ; clé sur `/dev/zero` et sur une FIFO : refus immédiat, service intact, mémoire stable (14 Mo) ; retour arrière (Chrome) : version d'un autre écrasée en silence, puis texte du serveur dans le champ et saisie gardée à côté.
- **Mesures** : nouvelles connexions en attente 28 à 35 ms sur 5 mises à jour, 43 373 requêtes, 0 échec, 0 écriture perdue (`scripts/upgrade-under-load.py`) ; avec un téléversement en cours, 33 ms au lieu de 1 040 ; `form.js` 13 879 octets, 4 828 compressés ; binaire 10 576 904 → 10 643 160 octets (+0,6 %) ; aucune crate nouvelle.
- **Écarts** : un test changé délibérément (le fichier de verrou admis à côté de la base) ; tests unitaires de `upgrade.rs` réécrits pour le protocole 2 ; un serveur d'avant ce rapport ne passe pas la main à un binaire d'après (arrêt et démarrage une fois).
- **Questions ouvertes** : un processus hostile du même compte peut encore lire le jeton dans `/proc/<pid>/environ` de l'enfant ; le nom du certificat n'est comparé à aucun domaine déclaré ; un téléversement plus long que `LINGOT_STOP_SECONDS` reste coupé.

## Rapport n° 56 : mise à jour sans coupure, verrou et retour arrière (10 décembre 2026)

- **Fait** :
  - M1 : un successeur admis qui ne finit pas (pas de `go`, ligne illisible, pas de verdict, échec) est tué et attendu avant que l'ancien ne rouvre la base ; un enfant qui ne se présente pas en 60 s est tué ;
  - M2 : verrou nommé d'après le chemin résolu de la base, base à liens durs refusée (`data_file_has_links`), verrou relu après la prise (périphérique, inode), contrôlé au démarrage, toutes les 10 s et à chaque SIGUSR2 (repris s'il a été supprimé ou remplacé, sinon mises à jour refusées) ;
  - M3 : `data-form-kept` et `data-form-conflict` exigés sur tout `ui="form"` dont l'action vérifie une version, `autosave` ou non (E0518), refusés sinon (E0517) ; même protection au retour arrière ;
  - mineurs : frappe précoce gardée (m1), sauvegarde interrompue et recommencée à la passation (m2), téléversement trop long coupé sans retarder les nouvelles connexions (m3), délais 1 à 600 s avec avertissement (m4), cases et listes restaurées signalées (m5), messages du verrou (m6), correction `exec` exacte (m7), sauvegarde abandonnée par son client arrêtée (m8), SIGTERM pendant le verdict (m9), paramètres typés de `X-Lingot-Location` (m10), pas d'`X-Request-Id` sur une réponse `public` (m11) ;
  - documentation : spécification, décisions, recettes `production` et `formulaire-direct`, fiche E0518, pages `docs-commands` et `docs-interface` du site (fr, en).
- **Rejouages** : faux successeur sans `go` : enfant vivant avec port et verrou, puis tué et service intact ; verrou supprimé et alias, 10 passations avec `import` en boucle : 0 sur 5 et 80 (59) importations dans la base servie, puis 10 sur 10 et 0 importation admise, 0 requête en échec ; sauvegarde de 143 Mo pendant 6 passations : 2 à 3 s d'attente, puis 118 à 131 ms ; retour arrière sans `autosave` (Chrome) : version d'un autre écrasée, puis gardée ; frappe avant le module : faux conflit, puis gardée.
- **Mesures** : `scripts/upgrade-under-load.py` 5 mises à jour, 38 623 requêtes, 0 échec, 0 écriture perdue, attente 31 à 46 ms ; navigateur 102 sur 102 ; acceptation Todo 95 sur 95, Réservations 312 sur 312 ; `cargo test` 1 637 réussis, 0 échec ; `form.js` 13 895 octets, 4 793 compressés ; binaire +0,5 % ; aucune crate nouvelle.
- **Écarts** : deux tests changés délibérément (`only_the_child_the_server_started_receives_the_ports`, formulaire de `rapport_54.rs`) ; changement cassant : un formulaire sans `autosave` vers une action à version doit porter les deux textes.
- **Questions ouvertes** : un successeur qui envoie `ready` puis se bloque garde le service ; des passations plus rapprochées que la durée d'une sauvegarde la repoussent ; entre deux contrôles (10 s), un verrou supprimé laisse une fenêtre.

## Interface riche, tranche 2 : tableau éditable et texte mis en forme (10 décembre 2026)

- **Fait** :
  - `ui="datatable editable"` : une cellule éditable = un `<form ui="form">` (clés cachées, un champ visible, un bouton), grille au clavier (module `datatable`, APG *Data Grid*), version recopiée dans la ligne après un succès, refus et conflit dans la cellule ; forme vérifiée (E0517), action, paramètres et textes par les contrôles de `ui="form"` ;
  - `{{markdown x}}` : Markdown restreint rendu par un analyseur écrit à la main (`lingot_ui::markdown`), douze balises, `href` sûr et `rel="nofollow ugc"`, temps linéaire ; placement et type vérifiés (E0120, E0501, E0505) ;
  - `ui="textarea markdown"` : barre d'outils accessible (module `markdown`, APG *Toolbar*), raccourcis, aperçu rendu par le serveur (`POST /_lingot/ui/markdown`) ; libellés `data-markdown-labels` (E0518), hors zone `lingot-live` (E0517) ;
  - alias (`markdown`, `editor`, `richtext`, `wysiwyg`, `datagrid`, `grid`, `spreadsheet`) ;
  - vitrine `examples/ui` : texte d'un brouillon en Markdown, rendu en direct ; plan du brouillon en tableau éditable (`/drafts/{token}/outline`) ;
  - MCP : fiches `datatable` et `textarea`, recettes `tableau-editable` et `markdown`, fiches E0505, E0517, E0518, renvoi dans `spec.md` (19 491 octets) ;
  - documentation : spécification, décisions, pages `docs-interface` du site (fr, en) ; captures dans `essais/interface-riche-2/` (quatre thèmes, clair et sombre, erreur, aperçu, sans JavaScript).
- **Trouvé en route** : `lingot check` s'arrêtait sur un `check` portant sur une variable `let` (indice hors des bornes dans `client_rules`) ; Lara n'a pas d'anneau `outline` (cellule active et outils sans focus visible) ; le bouton d'aperçu pressé perdait son fond au survol ; l'espacement d'un formulaire en colonne séparait la barre de son champ.
- **Mesures** : module `datatable` 6 277 octets (2 319 compressés), `markdown` 6 967 (2 938), `form` 13 909 (4 800) ; vitrine `/drafts/{token}` 26 228 / 10 413 (budget relevé dans `examples/ui`), `/drafts/{token}/outline` 21 152 ; `cargo test` 1 652 réussis, 0 échec ; navigateur 114 sur 114 ; acceptation Todo 95 sur 95, Réservations 312 sur 312 ; `lingot check` des huit applications sans erreur ; aucune crate nouvelle.
- **Écarts** : un test changé délibérément (inventaire MCP 46 → 48) ; filtre de la vitrine dans `run.mjs` étendu aux préfixes `E` et `R` ; exemple de la fiche `datatable` raccourci pour tenir sous 1 000 octets.
- **Non fait** : sélecteurs (choix multiple filtrable, ligne d'une autre table trouvée par recherche) ; catalogue `site/components` non régénéré (pas de démo des deux options).
- **Questions ouvertes** : une cellule s'enregistre seule (pas de ligne entière) ; ni ajout ni suppression de ligne dans la grille ; l'aperçu Markdown demande le réseau ; la fiche E0517 est à 999 octets, plus de place pour une règle.

## Interface riche, tranche 3 : sélecteurs ; catalogue du site (10 décembre 2026)

- **Fait** :
  - `ui="multiselect"` sur `<select multiple>` : étiquettes retirables au clavier, filtre qui annonce le nombre de résultats (APG *Combobox* à liste multisélectionnable), liste native sans script ;
  - plusieurs valeurs reçues par un paramètre `json` : le serveur réunit les valeurs d'un `<select multiple>` en `[3,8]` (identifiants canoniques, sinon `invalid_param`), lues par `json_each` et `json_id` sous E0409 ; aucune extension du langage ;
  - `ui="reference <vue>"` : recherche par une vue (`matches`, `id` puis `label`, `limit` ≤ 50) sur `GET /_lingot/ui/reference/<vue>?q=`, route ouverte pour les seules vues nommées par un champ, sous la règle de la vue et la session, en-tête `X-Lingot-Reference` exigé ; sans script, les options écrites par la page ;
  - vérifications : E0507 (paramètre `json`, formulaire à fichier, champ simple ailleurs), E0517 (forme, `size`, `multiple`, `data-reference`, zone `lingot-live`), E0518 (quatre textes de chaque composant), nouveau code E0524 (vue et paramètre d'une référence), chacun avec sa correction ;
  - module `picker` commun aux deux, feuille `picker.css` ; alias (`tags`, `chips`, `lookup`, `typeahead`...) et corrections qui mènent de `select tags` ou `select reference` au bon composant ;
  - MCP : fiches `multiselect` et `reference` (sous 1 000 octets), recette `selecteurs`, fiche E0524, E0507/E0517/E0518 mises à jour, contexte des exemples étendu ; `spec.md` 19 497 octets ;
  - vitrine `examples/ui` : page `/drafts/{token}/places` (un pays par recherche parmi 249, pays visités en étiquettes) ;
  - catalogue du site : démonstrations `datatable-editable`, `textarea-markdown`, `multiselect`, `reference` (fr, en) et leurs actions ; `generate.py` et `build.py` rejoués ;
  - documentation : spécification, décisions, pages `docs-interface` (fr, en) ; captures dans `essais/interface-riche-3/`.
- **Trouvé en route** : les étiquettes prenaient le fond translucide de l'option choisie (Material clair : contraste mesuré 1,2) ; elles prennent désormais les jetons opaques de `tag secondary`. Une capture faite sans JavaScript attendait `requestAnimationFrame` sans fin (le test attend désormais un délai fixe).
- **Mesures** : module `picker` 13 724 octets, 4 412 compressés ; `cargo test` 1 659 réussis, 0 échec (aucun test relancé seul) ; navigateur 122 sur 122 ; acceptation Todo 95 sur 95, Réservations 312 sur 312 ; `lingot check` des huit applications sans erreur ; aucune crate nouvelle.
- **Écarts** : inventaire MCP 48 → 49 (test changé délibérément) ; cas E0524 ajouté à `errors.rs` ; fiches E0517 et E0518 resserrées ; budget JavaScript de `site/components-app` relevé à 72 000 / 26 000 (application jamais servie en ligne).
- **Non fait** : les pages `site/pages/*/components.html` ne placent pas encore les quatre nouvelles démonstrations (hors du périmètre permis) ; le choix multiple ne cherche pas au serveur ; la référence ne choisit qu'une ligne et ne cherche pas sans script.
- **Questions ouvertes** : une vitrine sans comptes ne peut pas joindre une table dans une ingestion `public` (E0409) : elle garde des numéros (`json_int`) ; l'aide d'un champ ne peut pas lui être liée par `aria-describedby` (Lingot le pose pour le message d'erreur).

## Rapport n° 57 : tableau éditable et Markdown, après l'attaque du testeur (10 décembre 2026)

- **Fait** :
  - G1 : rendu Markdown en temps linéaire garanti. Adresse jugée en temps constant (tables par texte, sans copie), refus mémorisé par `]`, mémo des codes sans fermeture partagé avec la recherche d'emphase, budget de 64 opérations par caractère ; deux chemins quadratiques de plus trouvés en route (adresses qui se chevauchent ; un `\` qui coupe une suite d'accents graves, trouvé par le fuzz) ;
  - G2 : la réponse d'une cellule ne rend que le formulaire de la même ligne (tous les champs cachés envoyés égaux, sauf la version de l'action) ; sinon la page est rechargée ; le module vérifie aussi que la cellule rendue montre la valeur envoyée ;
  - M1 : une ligne envoie une cellule à la fois, la suivante part avec la version écrite ;
  - M2 : `{{markdown}}` refusé en enfant direct de `<table>`, `<tr>`, `<ul>`, `<select>`..., dans `<template>`, `<noscript>`, `<iframe>`, `<xmp>`..., et par une inclusion ou le `{{> content}}` d'une mise en page ;
  - mineurs : route de l'aperçu dans la supervision (m1), refus de l'aperçu annoncé (m2), libellés en `&nbsp;` ou interpolés refusés (m3, m4), messages de E0517 (m5, m6), invisibles refusés dans une adresse et forçages de direction retirés du texte (m7), `start` dans la spécification (m8), nom exigé pour une grille éditable (m9) ;
  - MCP : recettes `tableau-editable` (1 989 octets) et `markdown`, fiches E0120, E0518, `datatable` ; spécification, décisions, pages `docs-interface` (fr, en).
- **Reproductions rejouées, avant et après** (binaire de démonstration `fb80e4d`, puis corrigé) :
  - `q1.py` (aperçu, 64 Kio) : 1 567 → 2,6 ms ; `q6.py` (onze motifs, 16 et 64 Kio) : rapport jusqu'à 24 → 3,6 à 5,4 ; `q5.py` (cmark) : tous sous 8 ms ;
  - `q4.py` (stocké) : `GET /items/5` 1,42 s → moins de 5 ms ; seize lecteurs : `/login` médiane 1 550 → 5 ms ; `q2.py` (32 clients) : `/login` médiane 10 ms, pire 44 ms ;
  - `c1.py` (79 cas de compilation) : 13 écarts corrigés, les 18 restants identiques avant et après ;
  - `d2.py` : le formulaire rendu était celui de la ligne 2 → aucun ; `b2.mjs tri` : 777 n'est plus écrit sur une ligne que la cellule ne montrait pas ; `b2.mjs course` : `409` et « Conflict. » → `version=9`, `200`, aucune alerte.
- **Mesures** : modules `datatable` 6 980 octets (2 566 compressés), `markdown` 6 962 (2 936) ; fuzz profond (30 000 cas, quatre tirages) : pire 5,0 à 6,7 opérations par caractère pour une borne de 64. Vérifications : `cargo fmt --check` et `clippy --all-targets -D warnings` propres ; `cargo test` 1 665 réussis, 7 ignorés, un échec lié à la charge rejoué seul et réussi (`upgrade_56`, `ExecutableFileBusy` entre tests parallèles, `--test-threads=1` : 7/7) ; `lingot check` des huit applications sans erreur ; navigateur 116/116 (dont E8 et E9 nouveaux) ; acceptation Todo 95/95, Réservations 312/312.
- **Écarts** : tests changés délibérément : `fragment.rs` (« rien de commun → aucun formulaire », G2) ; grilles des trois tests `interface_riche_2.rs` nommées (m9). Les ports 8102 à 8105 étaient pris par d'autres sessions : suite navigateur lancée avec `--port 8100` au lieu de 8104, acceptation servie sur 8100 et 8101 depuis une copie des applications de référence (port seul changé) ; un premier passage complet de la suite navigateur s'est figé dans F14 (rejoué seul : réussi ; second passage complet : 116/116).
- **Non fait** : m10 (boutons « Save » de même nom sans JavaScript ; la recette montre `aria-label="Save {{i.name}}"`, une règle reste à peser).
- **Questions ouvertes** : une valeur en file dans une ligne qui quitte la page est perdue (jamais écrite ailleurs) ; l'aperçu hors d'un `ui="form"` n'a pas de texte pour un refus ; la fiche E0518 est à quelques octets de sa borne, `spec.md` à 9 octets de la sienne ; `markdown.js` à 38 octets de 7 000.

**Incident (10 décembre 2026) : lingot.run en erreur 502 pendant environ trois minutes.** L'outil `examples/lingot-run/tools/import.py` a échoué en plein import sur une démo du catalogue : une accolade dans l'attribut `data-rules` d'un formulaire rendu par Lingot. Il avait déjà effacé `templates/` et `messages/`. Le script de livraison ne s'arrêtait pas sur cet échec : l'application vide a été commitée (df28779) puis publiée dans l'image 36, et le service `site` ne démarrait plus. Retour à l'image 35 pour ce seul service, puis corrections :
- l'import écrit dans un dossier temporaire et ne remplace `app/` qu'une fois terminé ;
- une accolade dans une balise est écrite en référence (`&#123;`) ;
- les textes de module (`data-markdown-labels`, `data-form-*`…) laissés sur les démos rendues sont retirés des seules balises réelles, jamais des blocs de code.

La livraison enchaîne désormais l'import, `lingot check` et `compare.py`, et s'arrête au premier échec.

## Rapport n° 58 : sélecteurs, après l'attaque du testeur (10 décembre 2026)

- **Fait** :
  - G1 : l'action qui reçoit l'`id` d'un `ui="reference <vue>"` doit relire la vue pour lui (`check exists` sur les mêmes tables, jointures et conditions hors recherche, règle de la vue comprise), sinon E0524 avec le `check` exact ; vitrine (`set_home`) et catalogue (`pick_language`) corrigés ;
  - M1 : doublons d'un choix multiple retirés au serveur (ordre gardé), 1 000 valeurs distinctes au plus (`invalid_param` au-delà) ;
  - m1 : route `GET /_lingot/ui/reference/<vue>` dans la supervision ; m2 : la sortie du champ annule la recherche en attente ; m3 : liste blanche des parents d'un `{{markdown}}`, `plaintext`/`listing`/`frameset` refusés à toute profondeur ; m4 : libellé qui peut être `null` refusé (E0524) ; m5 : la recette dit de relever `max_js_bytes` sous `ui="form"` ; m6 : identifiants du choix multiple bornés à 2⁵³ − 1 ; m9 : 1 200 recherches par minute et par client, 600 par compte (`429 rate_limited`) ;
  - MCP : recette `selecteurs` (action vérifiée, 1 995 octets), fiche `reference` (984), fiche E0524 (585), contexte des exemples, `spec.md` (19 488) ; spécification, décisions, pages `docs-interface` (fr, en).
- **Reproductions rejouées, avant (binaire du testeur, `lingot-actuel`) et après** :
  - G1 : `chk2/` (action naïve) `lingot check` → `ok` avant, E0524 avec le `check` exact après ; `sel/` (action vérifiée) passe dans les deux cas ;
  - m4 : `chk4/` (libellé `nick` nullable) → `ok` avant, E0524 après ;
  - M1, m6 (`ms1.py`, copie de `sel/` servie sur 8100) : `[2,2,2]` écrivait trois lignes, une seule après ; `9007199254740992` et `18446744073709551615` acceptés avant, `invalid_param` après ; `9007199254740991` accepté ; le reste du tableau identique ;
  - m1, m9 (`ref2.py`) : avant, 1 364 recherches journalisées `GET /static/*`, 32 clients en rafale font 7 306 recherches et mettent `GET /login` à 24,1 ms en médiane ; après, journal sous `GET /_lingot/ui/reference/find_clients` (4 `GET /static/*` seulement, la feuille), `429` dès la 601e recherche du compte, 32 clients : `/login` à 5,1 ms en médiane (p99 17,4 ms) ;
  - m3 (`c1.py` sur `c2_cases.txt`) : 8 écarts → 0 (reste `<script type="text/plain">`, E0501, jugé conforme par le testeur) ; `c1_cases.txt` : sortie identique avant et après ;
  - m2 : S9 (nouveau) échoue sur le binaire du testeur (`[1,"true",false,true]` : une recherche partie, liste ouverte) et passe après.
- **Mesures** : module `picker` 13 829 octets, 4 434 compressés (bornes 14 000 / 4 700) ; `cargo fmt --check` et `clippy --all-targets -D warnings` propres ; `cargo test` 1 690 réussis, 0 échec, 7 ignorés (aucun test relancé seul) ; `lingot check` des huit applications et du catalogue sans erreur ; navigateur 125/125 (port 8104) ; acceptation Todo 95/95 (port 8100), Réservations 312/312 (port 8105 : 8101 à 8104 étaient pris par d'autres sessions).
- **Écarts** : tests changés délibérément : `pin_note` des deux `interface_riche_3.rs` reçoit le `check exists` (nouvelle règle G1) ; la structure `Routes` d'un test de `monitor` reçoit ses deux champs nouveaux. Le budget JavaScript par défaut n'est pas relevé (m5 : la recette le dit).
- **Non fait** : m7 et m8 (production), confiés au porteur du projet. La preuve de G1 est syntaxique : un prédicat de règle, ou une écriture bornée par le propriétaire, ne remplace pas le `check`.
- **Questions ouvertes** : `lingot access` signale encore `written freely` pour une colonne remplie par une référence vérifiée ; la recette `selecteurs` est à 5 octets de sa borne, la fiche `reference` à 16, `spec.md` à 12.

## Stockage d'objets (10 décembre 2026)

- **Fait** :
  - Magasin d'objets adressé par le contenu (SHA-256, dédupliqué) : local par défaut (`.<base>.objects/`), ou seau compatible S3 déclaré dans `[storage]` (clés par noms de secrets). La base ne garde que les références (`files/refs`, `objects`, `objects/by-account`). `DATA_FORMAT` 5.
  - Réception en flux sur le disque (`multipart::Splitter`, fichiers d'attente bornés) ; plafonds relevés à 4 Gio par fichier.
  - Service en flux, empreinte vérifiée (réponse coupée sur un objet altéré). `ETag` = empreinte, 304, `Range` 206/416, `If-Range`. Règle de la vue jugée à chaque requête. Le serveur relaie S3 : pas d'URL signée ni publique.
  - Quotas `max_bytes` et `max_account_bytes` (`quota_exceeded`, action défaite).
  - Ramasse-miettes horaire, sûr face aux envois en cours.
  - Commandes `lingot storage <app> [gc|verify --deep]`.
  - Sauvegarde qui embarque les objets locaux vérifiés ; `restore` les remet ; export et import par le magasin.
  - Migration des fichiers de la base par `lingot migrate`, puis compaction.
  - Client S3 et SigV4 écrits à la main (`ring`, `rustls` synchrone, déjà compilés).
  - MCP : recette `stockage` (1 384 octets) et fiche E0130. Spécification (`spec.md` 19 494 octets). Pages `docs-data`, `docs-commands` et `docs-agents` (fr, en).
- **Mesures** :
  - 200 Mio envoyés à 166 Mio/s, servis à 199 Mio/s ; mémoire résidente maximale de 31 Mio, celle du démarrage.
  - Avec S3 (MinIO local) : 105 Mio/s à l'envoi, 232 Mio/s au service.
  - Migration de 30 × 20 Mio : base de 1 040 191 488 → 53 248 octets en 6,85 s. Sauvegarde : 645 926 912 octets pour 629 Mio d'objets, en 4,2 s.
- **Vérifications** :
  - `cargo fmt --check` et `clippy --all-targets -D warnings` propres.
  - `cargo test` : 1 693 réussis, 7 ignorés, 0 échec. Un premier passage avait un échec lié à la charge, `sigterm_during_a_batch_job_resumes_it_with_an_exact_total`, rejoué seul et réussi.
  - `lingot check` des huit applications sans erreur.
  - Navigateur : 124 sur 124.
  - Acceptation : Todo 95 sur 95, Réservations 312 sur 312, servies sur 8104 et 8101 depuis des copies (8100 et 8105 étaient pris par d'autres sessions).
  - `upgrade-under-load.py` : 5 mises à jour, 45 017 requêtes, 0 échec, 0 écriture perdue.
  - Essai S3 contre MinIO (`cgr.dev/chainguard/minio`, les images `minio/minio` ne sont plus publiques) ; conteneur arrêté et retiré.
- **Écarts** : tests changés délibérément, listés dans `docs/08-decisions.md` (plafonds, lecture des contenus par le magasin, `ETag` de la pièce jointe, format 5, 50 ressources MCP).
- **Non fait** :
  - `Cache-Control: immutable` : l'adresse nomme la ligne, pas le contenu.
  - Envoi S3 en plusieurs parties.
  - Exemple nouveau dans `demo/fil` : ses images passent déjà par le magasin, sans changement de source.
- **Questions ouvertes** :
  - Mémoire de la migration : 1,1 Gio de pic, dû au cache et à la compaction redb.
  - Ramasse-miettes d'un seau de plusieurs millions d'objets.
  - Quota par compte après un transfert de propriété.

## Démos harmonisées (10 décembre 2026)

- **Fait** :
  - Copies de démonstration `demo/reservations/app` et `demo/notes/app` ; `demo/Dockerfile` les sert à la place des références gelées.
  - Fil, Atelier et Notes refaits sur les composants, dans une famille commune (Aura, titres en serif, un accent par démo, une page un panneau). Voir `docs/08-decisions.md`.
- **Mesures** (`lingot check`, feuille puis JavaScript de la page la plus lourde) :
  - Fil : 35 965 → 42 737 octets (6 476 → 7 676 compressés) ; JavaScript inchangé, 18 295 (6 908).
  - Atelier : `static/app.css` de 1 587 octets → feuille Lingot de 59 137 (9 984) ; JavaScript 12 651 (4 927) sur la page des créneaux.
  - Notes : `static/app.css` de 249 octets → 49 316 (8 824) ; JavaScript 20 871 (7 734) sur la page d'une note.
  - Vitrine, pour repère : 75 671 (12 246) ; JavaScript 26 223 (10 409).
  - Lighthouse mobile (connexion de Fil et de Notes, accueil de l'Atelier, fil connecté, page d'une note) : accessibilité, bonnes pratiques et référencement à 100. LCP local de 53 ms sur l'accueil de l'Atelier, CLS 0.
- **Vérifications** : `lingot check` des trois démos ; navigateur 125 sur 125 ; captures bureau (1 440 px), mobile (390 px) et sombre dans `essais/demos-design/`.
- **Écarts** : vue de page `slots_page` de la copie Réservations, qui écrit l'heure des créneaux.
- **Questions ouvertes** : étapes, place d'`aria-current` (voir les décisions) ; pas de sélecteur d'heure ni de vue d'agenda pour le planning.

## Inventaire d'ExhaustiveUI et composants, tranche 5 (10 décembre 2026)

- **Fait** :
  - Inventaire des 136 dossiers d'ExhaustiveUI (`docs/08-decisions.md`) : A 46, B 47, C 22, D 21 ; trois niveaux (HTML natif, module Lingot, bibliothèque embarquée) ; la carte confiée aux modules client déclarés.
  - Vingt composants en HTML natif : `divider`, `fieldset`, `panel`, `chip`, `inputgroup`, `iconfield`, `floatlabel`, `iftalabel`, `slider`, `selectbutton`, `togglebutton`, `listbox`, `timeline`, `buttongroup`, `overlaybadge`, `scrolltop`, `scrollpanel`, `toolbar`, `carousel`, `tree` ; `datatable stack` ; valeurs d'un champ d'heure vérifiées. Codes E0517 et E0518 seulement.
  - Fiches MCP (vingt, sous 1 000 octets chacune), page `/layout` de la vitrine, spécification, catalogue et documentation du site (fr, en), avancement.
  - Tests : `lingot-syntax/tests/ui_tranche5.rs` (18), `lingot-check/tests/ui_tranche5.rs` (2), navigateur L1 à L5 ; W1 couvre `/layout` à 320 px.
- **Mesures** :
  - Les vingt composants : +14 956 octets de feuille en Aura (+2 734 compressés), de +14 493 à +15 339 selon le thème.
  - Vitrine : 94 352 octets (15 068 compressés). Démos : Fil 42 905 (7 696), Notes 49 484 (8 846), Atelier 59 305 (10 007), +168 octets chacune (règle du champ d'heure).
  - Feuille de tous les composants : 111 035 octets (15 402 compressés) en Aura.
- **Vérifications** : captures bureau et mobile, clair et sombre, dans `essais/composants-t5/`, reprises une fois (débordement de 100 px à 390 px corrigé par `contain: inline-size`, cellules empilées alignées au début, pastille superposée lisible).
- **Écarts** : deux tests de budget changés délibérément (deux tiers → cinq sixièmes du plafond), voir les décisions ; `generate.py` lit `LINGOT_SITE_PORT`.
- **Questions ouvertes** :
  - Marge du budget de tous les composants presque épuisée : mesurer une page réelle, ou l'avertissement déclaré.
  - Carrousel à boutons, barre d'outils aux flèches, arbre chargé à la demande : modules Lingot.
## Modules client déclarés et carte Leaflet (10 décembre 2026)

**Fait.**
- Modules client : `client/<nom>.js` et l'hôte `lingot-module` (`lingot-data`, `lingot-actions`), compilés en `Op::Module` ; chargeur de Lingot (`crates/lingot-ui/data/js/client.js`) ; service sous `/_lingot/client/<nom>.<empreinte>.js` aux seules pages de l'hôte ; relecture par `X-Lingot-Data`, appel d'action par `X-Lingot-Module` ; rappel par `lingot-live` (événement `lingot:live`, émis par `live.js` et `form.js`).
- Carte : `ui="map"` sur Leaflet 1.9.4 embarqué, `[map]` (tuiles et attribution obligatoires), option `search` reliée à la recherche géographique, liste des lieux en repli.
- `[client]` (`hosts`, budget sans `[ui]`) ; politique de contenu élargie aux seuls hôtes déclarés, sur les seules pages concernées.
- `lingot check` : poids de chaque page qui charge un module ou une bibliothèque. `lingot access` : section `client`, entrées JSON `module` et `library`, routes marquées `module`.
- Codes E0540 à E0547, avec leurs fiches MCP ; recettes `modules-client` et `carte` ; fiche du composant `map`.
- Vitrine : page `/map` (44 villes, recherche par rectangle) et module `client/poll.js` (sondage, action, mise à jour en direct).

**Mesures.**
- Leaflet : 147 552 octets, 42 456 compressés. Module de la carte : 7 865 et 3 221. Chargeur des modules client : 2 247 et 1 079.
- Page `/map` de la vitrine : 163 510 octets de JavaScript, 49 503 compressés (direct, infobulle, Leaflet, carte, chargeur, sondage).
- Feuille de tous les composants et options, hors classes que posent les modules : Aura 12 648 octets compressés, Material 12 728, dont 86 à 95 pour la carte ; plafond par défaut relevé de 19 000 à 20 000. Les règles Leaflet (environ 2 400 octets compressés) n'entrent que dans la feuille d'une application qui a une carte.
- Spécification MCP : 19 491 octets (plafond 19 500).

**Écarts et limites.**
- Un module est un seul fichier, sans `import` : une bibliothèque tierce se colle dedans.
- Le contrôle du code d'un module est textuel (`import`, `eval`, `new Function`), strict jusque dans les commentaires.
- La carte : tuiles matricielles d'un seul hôte ; ni tracés ni regroupement.
- La vitrine nomme un hôte de tuiles d'exemple : le fond de carte reste vide tant qu'un fournisseur n'est pas choisi.

**Questions ouvertes.**
- Quel fournisseur de tuiles pour les démonstrations publiées ?
- Faut-il sortir les bibliothèques embarquées du budget par défaut, plutôt que de le faire relever par chaque application à carte ?
- `CLAUDE.md` porte encore l'ancienne règle sur le JavaScript.

## Rapport n° 59 : stockage d'objets, après l'attaque du testeur (10 décembre 2026)

- **G1, fait** : découpeur `multipart` en une boucle, parties bornées au découpage, rien d'écrit pour une partie vide, jeton CSRF jugé avant le premier fichier, `fsync` déplacé au rangement, fichiers d'attente d'un processus disparu retirés au démarrage (m5). Bibliothèque `multer` 3.1.0 pesée et écartée pour cette urgence (voir `docs/08-decisions.md`).
  - Mesures, avant → après : 3 000 parties, 39,2 s et 3 000 fichiers d'attente → 1 ms et 0 ; 5 000 parties, arrêt du serveur → `403 csrf` en 1 ms ; 6 000 parties sans jeton, arrêt → `400 bad_body`. Mémoire maximale : 32 Mio. 4 518 fichiers laissés par l'arrêt retirés au redémarrage.
  - Écart : un test changé délibérément (`uploads.rs`, 413 → 403 pour un jeton faux placé avant le fichier).
- **G2, fait** : borne de réception d'un fichier ramenée au plus petit quota ; objet neuf sans référence retiré à la fin de l'action (`objects::discard`) ; octets en attente bornés par envoyeur ; m3 (remplacement près du quota) ; m4 (`import_quota`).
  - Mesures, avant → après : compte au quota plein, 6 × 500 Mio : 3 169 845 444 octets écrits → pic de 4 084 652, 2 097 052 à la fin. Cinq `add_fail` : 9 objets → 2.
  - Question ouverte : un compte au quota plein fait encore recevoir son quota par envoi avant le refus ; le borner d'après la place restante casserait la déduplication et le remplacement.
- **G3, fait (disque local)** : téléchargement sans fil par client (tâche asynchrone, un morceau de 64 Kio à la fois), 32 téléchargements par adresse et par compte, 512 en tout (`503 busy`), délai d'inactivité d'écriture de 30 s sur toute connexion.
  - Mesures, avant → après, 520 lecteurs lents : 523 fils et 949 Mio → 32 admis, 49 Mio ; un envoi pendant ce temps : aucun en 60 s → 18 ms. Débit d'un téléchargement : 194 → 154 Mio/s.
- **M1 et m1, faits (disque local)** : vérification retenue avec la marque de l'objet (taille, dates, inode), effacée au premier défaut ; objet d'au plus 4 Mio vérifié avant son premier octet. Coût : 255 → 295 µs par plage.
- **M2 et m7, faits** : `storage verify` nomme table, ligne, colonne et fichier ; `restore` remplace un objet d'empreinte fausse ; `backup --skip-damaged` (code de sortie 2, `backup_partial`).
  - Écart : G3 et M1 sont dans le même commit, les deux réécrivent `serve.rs`.
- **Reportés à la refonte** : M1 côté S3, m2, m6, m8, m9. **Non fait** : export partiel.

## Point d'extension serveur : étude et prototype (10 décembre 2026)

- **Fait** :
  - Étude `docs/09-point-d-extension.md` : quatre formes comparées, d'abord sur les quatre points de la boussole ; trois cas d'usage ; plan en cinq tranches ; cinq questions.
  - Prototype de la forme recommandée, des fonctions typées en WebAssembly : crate `lingot-ext`, déclaration `extern function`, codes E0550 à E0553, appel `let v = f(args);` dans la transaction d'une action, bornes de carburant, de mémoire et de résultat, bloc des modules dans `lingot access`.
  - Exemple `examples/extension/` : tarification à règles et import d'un flux CSV ; source du module dans `guest/`, module construit dans `app/ext/`.
- **Mesures** (machine de développement, mode optimisé) :
  - Binaire `lingot` : 11 231 840 → 12 787 264 octets (+1,5 Mo).
  - Appel court : 9 à 12 µs, instance neuve à chaque appel. Action complète avec un appel, sans `fsync` : 58 µs, 17 000 par seconde.
  - Flux CSV de 500 lignes : 7,7 à 10 ms dans le module (0,3 ms en natif) ; action d'import durable, 43 ms.
  - Boucle de l'agent : tests natifs du code métier 0,25 s, module reconstruit en 0,6 s, `lingot check` de l'exemple en 10 à 30 ms.
  - `wasmtime` 47.0.4, pour comparaison : +10,3 Mo, 3 min 41 s de compilation à froid, flux en 0,6 à 0,9 ms, chargement du module en 55 à 120 ms.
- **Vérifications** : par HTTP sur le binaire optimisé, boucle sans fin et allocation sans fin rendent 400 `too_costly`, une panique rend 500 `extension_failed`, et aucune ligne n'est écrite.
- **Écarts** : ajout au langage (`extern function`), marqué prototype dans la spécification. Appel sur le fil d'écriture. Pas d'appel dans une vue, pas de fichier en entrée ni en sortie, `json` limité à 64 Kio. Le troisième cas d'usage (document généré) reste sur le papier.
- **Questions ouvertes** : les cinq questions de `docs/09-point-d-extension.md`. Les audits de `wasmi` et son emploi en production sont cités de mémoire et restent à vérifier. Le chemin d'un formulaire HTML n'a pas été éprouvé avec les deux codes d'erreur de l'appel.

## Point d'extension serveur : livraison (10 décembre 2026)

- **Fait** :
  - Prototype (`worktree-agent-a2419a76c4506d852`) fusionné dans `main` ; conflits résolus, aucune ligne de `main` perdue (contrôlé : la fusion n'en retire aucune).
  - Défaut du prototype corrigé : un appel d'extension dont les arguments ne dépendent que de l'entrée de l'action se fait avant la transaction, hors du fil d'écriture (`lingot_exec::ext::prepare`, drapeau `early` posé par `lingot check`, affiché par `lingot explain`). Les autres appels restent dans la transaction.
  - Carburant compté par action (100 millions avant la transaction, autant dedans), plus par appel.
  - Empreinte des modules : `ext/modules.lock` écrit par `lingot check` et l'outil `lingot_check`, contrôlé par `lingot serve` (E0554).
  - Tests des bornes : module d'essai `crates/lingot-ext/fixtures/bornes.wasm` (source à côté) ; boucle, mémoire, récursion, résultat trop gros, panique, lecture hors mémoire, division par zéro, `json` invalide, module absent, tronqué, altéré, signature fausse.
  - Documentation : recettes MCP `extensions` (1 989 octets) et `extensions-module` (1 971 octets), fiches E0550 à E0554, renvoi dans `spec.md` (19 496 octets) ; `docs/02`, `docs/09` ; site (Avancement, Le langage, Commandes, fr et en).
- **Mesures** (binaire optimisé, 8 cœurs, machine chargée par d'autres travaux ; quatre clients sur un module de 65 à 75 ms, quatre autres en écriture simple, 10 s) :
  - Écritures simples sans module lent : 484 à 550 par seconde, médiane 6,8 à 7,6 ms.
  - Avant (préparation désactivée, comportement du prototype) : 16 par seconde, médiane 260 ms, 99e centile 280 ms.
  - Après : 472 à 473 par seconde, médiane 7,7 à 7,8 ms, 99e centile 16 à 17,7 ms ; appels lents : 15,6 → 49,5 à 52,1 par seconde.
  - Témoin (argument lu dans une table, appel dans la transaction) : 15 par seconde, médiane 264 ms.
  - Budget de carburant épuisé par une boucle serrée : 75 à 80 ms par HTTP.
  - Binaire `lingot` optimisé : 13 368 176 octets.
- **Écarts** :
  - Ajout au langage : aucun depuis le prototype ; un code d'erreur de plus (E0554), levé par `lingot serve` et non par `lingot check`.
  - `lingot check` écrit désormais un fichier (`ext/modules.lock`) quand l'application a un module.
  - Le carburant par action est plus strict que le prototype (par appel) : décision à confirmer par le porteur du projet, voir `docs/08-decisions.md`.
  - Trois tests existants modifiés délibérément (détail dans `docs/08-decisions.md`).
  - Le module de l'exemple n'a pas été touché : un test du prototype fixe la liste de ses exports ; les fonctions d'essai vivent dans un module à part.
- **Questions ouvertes** :
  - Un appel nourri par une lecture retient encore le fil d'écriture (un budget par action). Faut-il aller plus loin (relecture optimiste), ou la borne suffit-elle ?
  - Bornes réglables par déclaration, kit de module (`lingot ext new`), fichiers en entrée et en sortie, appel dans une vue : tranches suivantes de `docs/09-point-d-extension.md`.
  - Non éprouvé : un agent neuf avec la seule documentation MCP ; une attaque du testeur ; `lingot dev` qui recharge sur `ext/` (pas de test de bout en bout) ; déterminisme entre architectures.

## Refonte du stockage et rapport n° 60 (10 décembre 2026)

**Fait, refonte.**
- Client S3 : la signature et l'analyse XML passent à `rusty-s3` 0.12.0 sur le transport hyper/rustls déjà présent. `object_store` 0.14.2 pesée et écartée (+ 5,0 Mo et + 150 s de construction contre + 0,7 Mo et + 10 s ; elle refuse de signer `content-length`).
- Téléchargement avec un seau : règle jugée, puis `302` vers une adresse signée (`[storage] signed_url_seconds`, 60 s par défaut), type et disposition dans la signature, origine du seau dans la politique de contenu.
- Envoi direct : module `upload` (2 481 octets), admission avant signature, `PUT` signé pour la taille exacte, confirmation par jeton à usage unique, copie sous un nom tiré par le serveur, taille et type relus sur la copie. Repli par le relais sans JavaScript.
- Points reportés du rapport n° 59 : M1 et G3 côté S3 disparus (le serveur ne sert plus ces octets), m2, m6, m8, m9 faits.

**Fait, rapport n° 60.** G1 (un objet part avec sa dernière référence), G2 (retraits concurrents, verrou inversé), M1 (part des places libres, lectures et vérifications bornées, tampon de connexion à 128 Kio), M2 (tampon d'émission borné pour un envoi en volume, délai doublé), m9 à m13.

**Mesures.**
- Binaire : 11 738 776 → 12 742 872 octets à la refonte, 12 748 192 avec le rapport n° 60 ; construction à froid 3 min 31 → 3 min 58.
- 500 Mio vers MinIO local, avant → après : processeur du serveur 2,37 s → 0,00 s à l'envoi, 2,45 s → 0,00 s à la lecture ; mémoire inchangée (15 Mio).
- Outils du testeur rejoués sur le binaire corrigé : voir le tableau de l'entrée « Rapport n° 60 » de `docs/08-decisions.md`.

**Écarts.**
- Deux essais existants changés délibérément, la règle ayant changé : `crates/lingot-cli/tests/rapport_59.rs` (sauvegarde partielle : code 2 au lieu de 0 pour `verify-backup` et `restore`) et `crates/lingot-web/tests/objects.rs` (`the_collector_removes_only_unreferenced_objects` : l'objet d'une ligne supprimée part avant le ramasse-miettes ; l'essai le remet comme un reste d'envoi abandonné).
- Pas d'envoi en plusieurs parties, alors que la décision de principe en parlait : un `PUT` par fichier, 4 Gio au plus.
- Le premier binaire reconstruit ne corrigeait pas G1 alors que l'essai Rust passait : le signal de retrait était posé à la construction de l'application, hors du moteur asynchrone dans `lingot serve`. Il est posé au démarrage du service. Trouvé en rejouant `g2churn.py`.

**Questions ouvertes.**
- M1 : la borne des téléchargements reste épuisable avec une cinquantaine d'adresses ; faut-il une borne par /24, ou dire que le disque local n'est pas fait pour un service public de fichiers ?
- M2 : le tampon d'émission borné limite le débit d'un gros téléchargement local sur une liaison longue. Sans `unsafe`, `rustix` ne donne pas la file d'émission.
- Envoi direct : parties multiples, fournisseurs hors S3, essai sur un vrai fournisseur avec une règle CORS restrictive.
- Messages de `lingot import` : forme `fichier:ligne: code`, pas `error[...]` et `fix:`.

## Rapport n° 60 : modules client, carte et composants, après l'attaque du testeur (10 décembre 2026)

Constats de stockage (G1, G2, M1, M2, m9 à m13) : traités à part, pas ici.

**Modules client et carte.**
- **M3, fait** : `Vary: X-Lingot-Data` sur la page et sur la réponse de données ; le chargeur relit sous `?_data=1` ; la réponse de données reste `no-store`.
- **M4 et m7, faits** : `client/*.js` est lu comme du JavaScript. E0547 ne refuse plus que l'`import` d'un autre fichier, avec ligne et colonne ; `eval`, `Function`, `import()` et un minuteur en chaîne deviennent des notes de `lingot check` et de `lingot access`. `export { f as default }` admis.
  - Mesure : onze bibliothèques réelles lues jusqu'au bout sans refus (d3 7.8.5 et 7.9, lodash, jQuery, moment, Vue, Chart.js ×2, DOMPurify, Quill, un analyseur UMD). Avant : `d3.min.js` refusé.
- **M5, fait** : `<meta name="viewport">` posé avant `</head>` par le vérificateur quand le gabarit ne l'écrit pas, avec ou sans `[ui]`. `examples/notes/` non modifié.
- **m1, fait** : `lingot.act` vers une action qu'aucun hôte ne nomme, ou intégrée : `403 not_declared` ; `lingot access` dit que la liste n'est pas un confinement.
- **m2, fait** : `form-action 'self'` (plus les cibles littérales externes des gabarits) et `base-uri 'none'` sur les pages à module.
- **m3, fait** : E0521 donne les deux plafonds à écrire en une fois.
- **m4, fait** : coordonnée littérale ou typée jugée à la vérification (E0546) ; valeur de la base hors bornes : message dans la console.
- **m5, fait** : tout refus rendu à un module est du JSON avec `code` ; le 401 après connexion par module disparaît avec m1.
- **m6, fait** : `returns one` sans ligne vaut `null`.
- **m8, fait** : message propre aux apostrophes en TOML ; colonnes envoyées listées par `lingot access` ; page suivante dans la recette.
- Poids : chargeur 2 264 octets (1 093 compressés), module de la carte 8 088 (3 325).

**Composants (commit `8da28c0`).** M6 à M9 faits et vérifiés (essais K1 et K2 dans Chrome, `rapport_60_ui`) ; m14 à m16, m19, m23 faits ; m17, m18, m20, m22 faits en partie (voir la décision) ; m21 fait, non vérifié sous Safari.

**Écarts.**
- Trois essais changés délibérément (`client_modules.rs` de `lingot-check` et de `lingot-web`, `ui_stylesheet.rs`) : voir `docs/08-decisions.md`.
- `lingot-actions` ne confine pas le code d'un module, et ne le peut pas : c'est dit, pas corrigé.
- Le lecteur de JavaScript est une heuristique (expression régulière ou division) : il ne refuse jamais sur une lecture incertaine.

## Banc n° 1 : frictions d'un agent neuf (10 décembre 2026)

Un agent neuf a écrit un réseau social avec la seule documentation MCP : 15 minutes, 16 points, 588 lignes de `.lingot`. Quinze frictions relevées dans son rapport (`essais/banc-1/`). Décision : `docs/08-decisions.md`, même titre.

**Fait et vérifié.**
- 1 : `unscoped (t)` couvre un annuaire à colonne de compte sous `json_each` (ni `auth_user`, ni `public`) ; recette `mentions`.
- 2 : erreurs identiques regroupées (texte, `--json`, MCP). Cas du banc : 20 erreurs, 9 865 octets pour une faute ; après, une faute répétée quatre fois tient en une cause, 618 octets.
- 3, 4, 5 : messages (`extract`, icône inconnue, `bool` comparé).
- 6 : `f is [not] null` sur un fichier ; onze points documentés ; chemin des données écrit au démarrage.
- 7 à 10 : zéro faux et comparaisons d'ordre dans `{{#if}}`, `{{date}}`, onglet courant posé par Lingot, `{{> post p=post}}`.
- 11 : `columns`. 14 : signalement d'une vue sans le prédicat des autres, section `authority` raccourcie. 15 : `{{links}}`.
- 13 : recette `fil`.

**Proposé, non fait** (chiffré dans la décision) : 12, bouton d'action sans rechargement dans une zone `lingot-live` ; 13, vue paginée sur jointure.

**Mesures.** Application du banc : 588 → 539 lignes de `.lingot`, gabarits 361 → 361, script de vérification du banc 59 sur 59. `spec.md` : 19 496 → 19 497 octets (plafond 19 500). Ressources MCP : 54 → 58.

**Écarts.**
- Cinq fichiers d'essais changés délibérément (règles levées : `unscoped` sous `json_each`, `is null` sur un fichier, `aria-current` des onglets, format de `lingot_check`) : liste dans la décision.
- « Zéro est faux » change une règle de gabarit publiée ; un seul gabarit du dépôt testait un entier, sans changement de rendu.
- Le signalement des vues sans prédicat est syntaxique : il ne lit pas un prédicat appelé dans un `exists` ou par une autre fonction.

**Questions ouvertes.** Lever le refus de `ui="form"` dans une zone en direct (une journée) ? Une vue lue par une autre vue, au-delà de `columns` ?

## Rapport n° 61 : seau, extensions, rapport d'accès (11 décembre 2026)

Un grave, quatre moyens, huit mineurs (`essais/rapport-testeur-61.md`). Chaque constat rejoué avant sur `4f3648c` et après sur le binaire optimisé, sauf m7 (test unitaire seul). Décision : `docs/08-decisions.md`, même titre.

**Fait et mesuré.**
- G1 : adresse d'envoi de 60 s au plus, envoi clos compté jusqu'à l'expiration puis objet retiré de nouveau, balayage du préfixe d'attente toutes les 5 minutes et à `storage gc`, `lingot storage` compte les objets d'attente. Avant : +26,6 Mo sous un quota de 1,5 Mo, 36 objets d'attente. Après : 2 envois admis puis 18 × `503 busy`, 0 octet ajouté par le rejeu, 0 objet d'attente après 25 s.
- M1 : règle jugée avant de préparer, débit par appelant en carburant (`[extensions] budgets_per_minute`, 30), partage des fils, file d'écriture bornée. Débit des autres sous attaque : 3 à 4 /s avant, 187 à 249 /s après ; écritures dans la transaction : 1 /s (médiane 25,2 s) avant, 149 /s (médiane 15,4 ms) après.
- M2 : copies facturées à 8 octets l'unité (`fill` 175 → 25 ms, `copy` 388 → 53 ms), tables bornées (4 Go en 1,47 s → 15 Mo en 4,6 ms), module hors bornes refusé par `check`.
- M3 : `?_data=1` sans en-tête : `400 data_header_missing`, `no-store`.
- M4 : `lingot access` nomme la lecture des lignes d'autres comptes, table et flux de colonnes. `unscoped` garde sa forme.
- m1 à m8 : lien symbolique nommé, plus de E0204 en cascade, signalement étendu (`array()`, autre colonne, `or`), fautes d'un partiel dédoublonnées (9 erreurs et 4 causes → 3 et 2), `[ui]` demandé dès la première erreur de composant (3 passages → 2), `{{links}}` à 200 liens, profondeur du `json` dite.

**Écarts et limites.** Une adresse signée ne se révoque pas : pendant sa minute, le seau peut porter deux fois ce que les formulaires de l'appelant admettent ; un `PUT` fini après l'expiration reste jusqu'au balayage (5 minutes). Les bornes de partage des extensions sont fixes. Une garde écrite en clair n'est pas comparée par l'heuristique de `lingot access`. Cinq tests modifiés délibérément, listés dans la décision.

**Question ouverte.** Faut-il que `lingot serve` pose lui-même la règle de cycle de vie sur `tmp/` du seau, ou la laisse-t-on à l'exploitant ? Aujourd'hui : recommandée dans la documentation.

## Documentation MCP : cœur, références, plafond par ressource (11 décembre 2026)

La documentation servie par `lingot mcp` était à ses plafonds et perdait du contenu à chaque lot. Elle est restructurée en trois étages : un cœur court avec un index, huit références par sujet, les recettes et les fiches. Décision : `docs/08-decisions.md`, « Documentation MCP : un cœur court… ».

**Fait.**
- `lingot://spec` devient le cœur (modèle, un exemple de chaque déclaration, index « quoi lire, quand ») ; huit références `lingot://ref/<sujet>` portent le détail : `donnees`, `vues`, `expressions`, `actions`, `acces`, `pages`, `gabarits`, `api`. Contenu déplacé, pas réécrit : les 393 fragments de code et les dix blocs de l'ancienne spécification se retrouvent tous.
- Plafond par ressource (`resources::cap`, table `CAPS`), budget du chemin de démarrage (`STARTUP_BUDGET`, 22 000 octets). Le message du test dit quoi faire quand un plafond serre : déplacer ou relever, jamais retirer.
- Revenus : trois précisions de la fiche E0130, le conseil « ne propose le formulaire qu'à qui a le droit ».
- Test nouveau `renvois.rs` : index complet, aucun renvoi vers une ressource absente.
- `docs/06-mcp.md`, pages `docs-agents` et Avancement du site (fr, en) ; la table des recettes du site, qui en annonçait 39 et en listait 44, en liste 54.

**Mesures** (octets, binaire optimisé). Cœur : 19 497 → 10 963. Chemin de démarrage : 26 760 → 19 281 (catalogue et cœur), 29 919 → 22 472 vu du client du banc. Cœur et références : 26 881 (19 497 avant). Total des ressources fixes : 147 421 → 154 805, 58 → 66 ressources. Rejeu des lectures du banc n° 1 : 103 085 avant ; 95 638 sans aucune référence, 111 556 avec les huit. Vérification sur le binaire par `essais/banc-1/mcp.py` : 66 ressources fixes et 163 fiches lues, 65 ressources citées par l'index toutes lisibles, 201 renvois relevés, aucun vers une ressource absente.

**Écarts.**
- Deux fichiers d'essais changés délibérément (`mcp.rs`, `ui.rs`) : le plafond est lu dans `resources::cap` ; valeurs changées : spécification 19 500 → 12 000, fiche E0130 1 000 → 1 400, nombre de ressources 58 → 66. Détail dans la décision.
- La consigne d'initialisation ne dit plus « puis `lingot://exemples/notes` » : l'exemple est recommandé par l'index avant une première application, plus imposé.

**Limites.** Pour une application qui touche les huit sujets, un agent lit environ 8 500 octets de plus qu'avant (8 %) : l'index, les descriptions et les en-têtes des références. Le rejeu est fait à la main sur la liste de lectures du banc ; aucun agent neuf n'a encore travaillé sur la nouvelle structure.

**Question ouverte.** Refaire le banc n° 1 sur cette structure pour mesurer ce qu'un agent lit vraiment, et si une règle laissée dans une référence lui coûte des `lingot check` ?

## Banc n° 2 : frictions d'un second agent neuf (11 décembre 2026)

Un second agent neuf a réécrit le réseau social du banc n° 1 avec la seule documentation MCP : 9 min 40 (15 min au banc n° 1), 94 ko lus (102), 7 `lingot check` dont 3 en échec (16 dont 8), 482 lignes de `.lingot` (588). Rapport : `essais/banc-2/rapport.md`. Décision : `docs/08-decisions.md`, même titre.

**Fait et vérifié.**
- 1 : `ui="form"` sans champ à saisir admis dans une zone `lingot-live` (bouton d'action sans rechargement, focus rendu, POST ordinaire sans script). C'était le point 12 du banc n° 1, resté « proposé ». Essais navigateur A1 à A5.
- 2 : `let n = insert ...;` sans `returning` compte les lignes écrites.
- 3 : `{{else if}}` ; attribut booléen conditionnel dans une balise (`{{#if c}}checked{{/if}}`) ; correction d'E0518 pour la case écrite deux fois.
- 4 : classe de l'application admise si une feuille `static/*.css` la déclare, voisine proposée sinon.
- 5 : `lingot check` note une vue sans le prédicat des autres (`notes` par MCP) ; le cœur dit de lancer `lingot_access` avant d'essayer ; la recette `fil` porte la règle et son exemple.
- 6 : format CSV par type ; `pending` dans `/_lingot/dev/status` ; `lingot import` attend un serveur qui s'arrête ; 303 et `X-Lingot-Error` d'un `check ... status 403` par formulaire ; outil `ui_icon`.
- 7 : `lingot try <app> <action> --as <email> nom=valeur`, mode `dev` seulement.
- 8 : index par type d'application dans le cœur.

**Constat écarté.** « La liste MCP rend 31 ressources » : elle en rend 68 ; la sortie de l'agent était tronquée par `rtk`.

**Mesures.**
- Copie de l'application du banc : `.lingot` 482 → 478, gabarits 292 → 282, JavaScript 62 → 39 (`client/likes.js` disparaît), CSS 5 → 6 ; `lingot check` passe, sans note.
- JavaScript d'une page à bouton d'action : 4 938 octets (2 245 compressés) avant, 15 910 (5 260) après : le module `form` de Lingot remplace le module de l'application.
- Scripts de Lingot servis sans lignes de commentaire : `/grid` de l'application d'essai, 7 948 → 6 979 octets compressés.
- Cœur MCP : 10 963 → 11 946 octets (plafond 12 000) ; chemin de démarrage : 20 264 octets (budget 22 000).
- Import après le signal d'arrêt : `data_file_in_use` avant ; après, l'import aboutit en moins de 100 ms sur l'application d'essai.
- Vérifications : `cargo test --no-fail-fast`, 1 918 essais réussis, 0 échec, 9 ignorés ; suite navigateur, 143 sur 143 ; `lingot check` passe sur les applications de `examples/` et de `demo/`, sans note ; site, 0 défaut.

**Écarts.**
- Trois essais changés délibérément (message d'E0517 pour un formulaire à saisie dans une zone ; déclencheur d'E0120, puisque `{{else if}}` existe ; `<input {{#if a}}checked{{/if}}>` sorti des formes refusées en E0501) : liste dans la décision.
- `ui="form"` dans une zone `lingot-live` n'est plus toujours refusé : la règle publiée change, pour le seul formulaire sans saisie.
- Dix plafonds de ressources MCP relevés dans `resources::CAPS`, chacun avec sa raison.

**Questions ouvertes.** `{{#if}}` dans une liste de classes ; visibilité transitive d'une réponse ; compteur de réponses filtré ; un outil MCP pour `lingot try` ; faire taire la note de `lingot check` pour une vue qui lit tout à dessein.

## Contre-essai n° 62 : route d'essai, bouton d'action, formulaires, note, feuilles (11 décembre 2026)

Le testeur n° 62 a attaqué les livraisons du banc n° 2 : un constat grave, quatre majeurs, treize mineurs. Rapport : `essais/rapport-testeur-62.md`. Décision : `docs/08-decisions.md`, « Contre-essai n° 62 ».

**Fait et vérifié.**
- G1 : la route `/_lingot/dev/try/` juge l'adresse de la connexion, jamais `X-Forwarded-For` ; `lingot dev` n'écoute que `127.0.0.1`, `--host=<IPv4>` l'ouvre ; un appelant non admis reçoit `404 no_route` avant toute lecture.
- M2 : `Host` de boucle locale exigé, requête relayée refusée ; consigne écrite de ne jamais placer `lingot dev` derrière un tunnel.
- M1 : une requête partie n'est jamais renvoyée ; la zone est relue, l'échec est dit sous le bouton (`data-form-failed`). Essais navigateur A6 à A8.
- M3 : champs d'un gabarit inclus et champs liés par `form="id"` jugés avec leur formulaire (E0503, E0504, E0517, E0518, secret).
- M4 et m9 : la note de `lingot check` voit les sous-requêtes, le prédicat appelé avec un littéral, le prédicat creux, l'égalité deux contre deux ; elle ne note plus une vue gardée par sa règle ; déclaration `unguarded (table)` dans la règle d'une vue.
- m1 à m13 : tous corrigés (liste dans la décision).
- Chemins de `lingot try` non joués par le testeur (lots, effet HTTP, extension, fichier, lecture des champs) : essais ajoutés, aucun défaut.

**Mesures** (outils du testeur rejoués sur `essais/bin/lingot-7d6fa87` puis sur le binaire `release` courant).
- `t2_xff.sh` : `X-Forwarded-For: 127.0.0.1` depuis le réseau, 200 et écriture avant ; connexion refusée après, 404 avec `--host=0.0.0.0`.
- `t1_try.sh` : `Host: evil.example`, 200 avant, 404 après. `t3_csrf.mjs` : état lu par rebinding, 200 avant, 404 après.
- `t4_zone.mjs`, `t4b_504.mjs` : réponse perdue, un clic compte 2 avant, 1 après ; 504, 2 avant, 1 après.
- `t5c_partiel.py`, `t5d_partiel_zone.py` : champ à saisir par partiel dans une zone admis avant, E0517 après ; sans textes, admis avant, E0518 après.
- `t10_note.py` : cinq oublis muets avant sont notés ; deux notes fausses disparaissent.
- `t6_css.py`, `t6b_css.py` : `:not(.ghost)`, `[href$=.ghost]`, `@supports not (.ghost)`, `.ghost {}` et la feuille non liée, admis avant, E0519 après ; feuille de 2 Mo, admise avant, E0521 après.
- `t8_gabarits.py` : chaîne de 50 `{{else if}}`, E0106 avant, admise après ; 500 et plus, E0106 avec le message de la chaîne.
- `t11_pending.py` : source remplacée par un fichier plus ancien, `pending` faux et source non relue avant ; `pending` vrai puis rechargement après.
- `t12_import.sh`, `t13_mcp.py`, `t1b_try.sh` : message du verrou, `ui_icon` vide, action `operator` (404 `not_found` avant, 403 `operator_rule` après).
- Module `form` : 13 682 → 14 625 octets ; page à bouton d'action de l'application du testeur, 16 814 → 17 757 octets (5 747 → 6 056 compressés).
- `lingot check` sur `examples/` et `demo/` : aucune note, aucune erreur.
- Vérifications : `cargo test --no-fail-fast`, 1 954 essais réussis, 0 échec, 9 ignorés ; suite navigateur, 146 sur 146 ; site, 27 pages, 0 défaut.

**Écarts.**
- `lingot dev` n'écoute plus que la boucle locale : règle publiée changée, voie de sortie `--host`.
- Une classe déclarée par une feuille que la page ne lie pas est refusée (admise au banc n° 2) ; le poids des feuilles de l'application entre dans le budget CSS.
- `form="id"` qui ne nomme aucun formulaire du gabarit est refusé (E0507).
- Deux essais changés délibérément (plafond brut d'un module 14 000 → 15 000 ; gabarit d'essai `form="f"`) : liste dans la décision.
- Neuf plafonds de ressources MCP relevés dans `resources::CAPS`, chacun avec sa raison.

**Non rejoué.** m3 (deux applications sur le même port : essai automatique seulement, le testeur l'avait lu sans le jouer) ; m4 et m7 (essais automatiques) ; m13 (l'outil du testeur est un portage JavaScript de l'ancienne garde : essais unitaires de la nouvelle). Un tunnel réel, Firefox et Safari : non essayés.

**Questions ouvertes.** Refuser un octet nul dans un `text` (admis par les trois chemins) ; rattacher `ui="error"` à un champ d'un gabarit inclus ; lire le corps d'un prédicat pour la note (prédicat toujours vrai) ; étendre la note aux lectures des actions.

## Point d'extension, tranche 2 : fichiers, bornes déclarées, kit, export par un module (11 décembre 2026)

**Fait.**
- A. Le type `file` passe la frontière d'un module, en argument (octets du fichier envoyé, relus du magasin d'objets avant la transaction) et en résultat (nom, saut de ligne, contenu). Un fichier produit se range dans une colonne `file` et se sert par `download` comme un fichier reçu ; il est rangé avant la transaction et retiré si l'action est refusée.
- D, forme bornée. `download "<chemin>" (...) from <vue>(...) through <fonction>;` : la réponse de la vue, en JSON, passe par une fonction `(doc json) returns file`, sous la règle de la vue, hors du fil d'écriture.
- B. `[extensions]` : `fuel`, `transaction_fuel`, `memory_bytes`, `text_bytes`, `json_bytes`, `file_bytes`, `caller_share_percent`, `caller_waiting`, chacun avec un plafond dur ; défauts inchangés ; tout est listé par `lingot access`.
- C. `kit/lingot-kit/` (sans dépendance), embarqué dans le binaire ; `lingot ext new <app> <nom>` et `lingot ext build <app> <nom>`.
- Exemple `examples/extension/app/` refait avec le kit : import d'un CSV envoyé, compte rendu rangé, export CSV.
- Documentation : `docs/02` (section « Fonctions d'extension » réécrite, quatre sous-sections), `docs/03`, recettes MCP `extensions`, `extensions-kit`, `extensions-fichiers`, `extensions-module`, fiches E0130, E0551, E0552, E0553, E0605, site fr et en.

**Mesures** (binaire optimisé, 8 cœurs, machine chargée).
- Écritures ordinaires, seules : 455, 590, 456 par seconde ; pendant quatre clients sur un module de 70 ms : 626, 632, 302. La validation durable est bimodale sur cette machine (6 à 7 ms ou 13 à 14 ms), avec ou sans appel lourd. Référence du 10 décembre : 473.
- Import d'un CSV de 10 000 lignes par le formulaire : 348 à 363 ms (module : 157 ms pour lire, 117 ms pour le compte rendu, 1,64 milliard d'unités). Export de 10 000 lignes : 240 ms.
- Module de l'exemple : 68 719 octets (six fonctions). Squelette : 27 718 octets.
- Rust écrit pour les trois fonctions d'origine : 158 lignes et 10 `unsafe` sans le kit, 124 lignes et aucun avec.
- Appel court : 8,4 µs, 10 781 unités. Binaire : 14 906 704 octets.

**Écarts.**
- `file` était refusé à la frontière (E0552) : il est admis. Trois essais changés délibérément, un compte de ressources MCP : liste dans la décision.
- Un appel qui rend un `file` est refusé dans la transaction (E0553) : option la plus stricte, voie de sortie `download ... through`.
- Une colonne `json` refuse plus de 65 536 octets venus d'un module (`too_costly`) : garde nouvelle, sans effet sur ce qui passait.
- Le résultat `file` d'un module dont le nom nettoyé est vide est refusé (`extension_failed`).
- Six plafonds de ressources MCP déclarés dans `resources::CAPS` ; le cœur est à 11 998 octets sur 12 000.

**Non fait.** L'appel dans l'expression d'une vue, une fois par ligne : chiffré (8,4 µs et 10 781 unités par ligne, à chaque lecture) et proposé dans la décision. Bornes par fonction.

**Questions ouvertes.** Faut-il l'appel par ligne dans une vue, et pour quelle application ; relire un fichier rangé dans une action (retraiter un fichier déjà envoyé) ; un flux pour `download ... through` au-delà de 256 Mio ; mettre à jour la copie du kit d'un module existant (`lingot ext new` refuse un dossier qui existe).

## Contre-essai n° 63 : fichier en cours de rangement, fil d'écriture, export par un module, kit (12 décembre 2026)

**Fait.** Les dix-neuf constats de `essais/rapport-testeur-63.md` : un grave, quatre moyens, douze mineurs corrigés, deux mineurs (m3, m9) traités par la documentation avec leur raison. Décision : `docs/08-decisions.md`, même titre.

- G1 : la garde d'un fichier en cours de rangement vit sur le fil qui l'écrit (`lingot-web/src/placing.rs`) ; un fichier compte dans les quotas dès qu'il est admis ; l'écriture d'une action qui tient des fichiers est détachée de la requête ; l'arrêt attend 5 s au plus ; `lingot storage` compte les objets attachés à aucune ligne et ne crée plus de base.
- M1 : un compte de carburant propre à la transaction, par appelant, que `fuel` ne relève pas.
- M2 : `download ... through` juge l'appelant avant de lire ; mémoire des exports bornée (`503 busy`).
- M3, M4 : `no_mangle` pour `wasm32` seulement ; `--target-dir target` imposé.
- Mineurs : borne nommée par `too_costly`, `json` trop large en `too_costly`, colonne `text` bornée à 1 Mio, notes de `lingot check` (bornes incohérentes, `unguarded` superflu, `left join`), nombres avec `_`, liens refusés par `lingot ext`, messages de `lingot try`, recettes recopiables, E0551 en forme du kit.

**Écarts à la spécification.** Aucun : `docs/02-langage-v0.md` reçoit la section « Après le contre-essai n° 63 ». Deux essais existants changent d'attente à dessein (`extension_failed` → `too_costly` pour un `json` trop large), listés dans la décision.

**Mesures** (binaire `release`, outils du testeur, avant → après).

- Requêtes coupées, 10 s, quota de 5 Mo : +1 910 objets et +3 824 Mo → +0. Envois coupés : 29 orphelins → 0.
- Écritures ordinaires pendant qu'un compte boucle dans la transaction : `fuel = 1e9`, 47/s → 210/s ; aux plafonds, 6/s → 187/s (sans attaque : 230 à 500/s selon l'exécution).
- 48 exports `through` de 18 Mo par un compte : 2 012 Mo → 186 Mo au plus haut.
- Journal du serveur sur `b3_depassements.py` : 0 ligne qui nomme une borne → 10.

**Trouvé en chemin.** Un SIGTERM pendant un rangement laissait des objets (fils bloquants abandonnés à l'arrêt) : l'essai des requêtes coupées échouait une fois sur deux avant l'attente à l'arrêt. Une garde lâchée par une requête partie pouvait retirer un objet qu'une transaction encore en file allait référencer : défaut antérieur au rapport, corrigé par l'écriture détachée.

**Questions ouvertes.**
- Le compte de transaction est fixé à 100 millions d'unités par budget. Faut-il une clé pour le relever sans relever aussi le compte total ? Aujourd'hui `budgets_per_minute` relève les deux.
- m3 : ranger le fichier d'un `through` pour répondre aux requêtes conditionnelles demanderait un cache invalidé par les écritures de la vue. Non proposé tant qu'aucune application ne le demande.

## Composants d'interface, tranche 6 : mot de passe, code, note, agenda, profil (12 décembre 2026)

**Fait.** Cinq composants (`password`, `inputotp`, `rating`, `scheduler`, `profile`), chacun avec options vérifiées, fiche MCP, exemple qui passe `lingot check`, démonstration dans la vitrine (`/settings`, `/booking`) et sur le site (fr et en). `ui="steps"` : l'étape courante est posée par Lingot quand les étapes sont des liens. Référence `donnees` : la borne d'1 Mio d'un `text`. Décision : `docs/08-decisions.md`, même titre.

- Analyse : `lingot-syntax/src/template.rs` (`TNode::Stars`, `TNode::Scheduler`, `TNode::Current { step }`), E0548.
- Compilation : `lingot-check/src/pages.rs` (`Op::Stars`, `Op::Scheduler`), jours, mois et heures par langue dans `i18n.rs`.
- Rendu : `lingot-web/src/render/scheduler.rs` (vues, liens de l'en-tête, couloirs, jours entiers, fuseau).
- Feuille et modules : `lingot-ui/data/tranche6.css`, `data/js/password.js`, `data/js/inputotp.js`.

**Écarts à la spécification.** Aucun retrait. Ajouts consignés dans `docs/02-langage-v0.md` : cinq lignes au tableau des composants, la section « Compte, note et agenda », E0548, la règle des étapes.

**Mesures.** CSS compressé par composant : `password` 606, `inputotp` 461, `rating` 659, `scheduler` 1 953 (exception déclarée, plafond 1 200), `profile` 271. JavaScript compressé : `password` 1 070, `inputotp` 857, les trois autres zéro. Feuille de la vitrine : 16 489 → 19 446 octets compressés (Material 19 643, budget 20 000).

**Essais.** `lingot-syntax/tests/ui_tranche6.rs` (9), `lingot-check/tests/ui_tranche6.rs` (6), `lingot-web/tests/ui_tranche6.rs` (5), onze essais dans Chrome (X1 à X11 : clavier, sans JavaScript, 360 px, quatre thèmes en clair et en sombre).

**Questions ouvertes.**

- La vitrine est à 357 octets du budget par défaut de sa feuille.
- La carte en action dans le catalogue du site demande que le générateur porte un module et une source de tuiles : non fait.
- Glisser-déposer et sélection de créneau dans l'agenda : à écrire en module client si une application le demande.

## Contre-essai n° 64 : agenda, étape courante, mot de passe, code, note, profil, vitrine (12 décembre 2026)

**Fait.** Les constats de `essais/rapport-testeur-64.md` : quatre moyens et vingt-deux mineurs corrigés, deux remarques documentaires, deux points hors lot (l'un corrigé, l'autre jugé conforme avec sa raison). Décision : `docs/08-decisions.md`, même titre.

- M1 : le minimum d'une demi-heure ne vaut que pour le dessin ; durée nulle et fin avant le début montrées comme un instant.
- M2 : trois couloirs et un lien « +N » vers le jour au-delà de quatre de front ; le jour dense en liste.
- M3 : une seule étape courante, par le chemin puis la requête ; doublons et étapes sans lien refusés à la compilation.
- M4 : en-tête de la vitrine, liens dans le tiroir jusqu'à 1 024 px, sans icône au-delà.
- Mineurs : dates extrêmes, vue pleine signalée, heure double, formes refusées par `lingot check` (agenda, mot de passe, code, profil, étapes), jauge par la longueur, code en toute écriture, code secret, étoiles vides à 3:1, note absente estompée, compteurs longs.
- Hors lot : un `timestamp` lit ce qu'envoie un champ `datetime-local`, dans le fuseau de l'application.

**Écarts à la spécification.** Aucun retrait. `docs/02-langage-v0.md` : section « Compte, note et agenda », règle des étapes, `timestamp` d'un formulaire. Cinq essais existants changent d'attente à dessein, listés dans la décision.

**Mesures.** CSS compressé de l'agenda sur une page qui a déjà un champ : 1 953 → 2 047 (seul : 2 098, plafond 2 100 inchangé). Modules compressés : `password` 1 070 → 1 285, `inputotp` 857 → 1 274. Feuilles : voir la décision (démos et site allégés de 80 à 150 octets compressés ; vitrine à 19,7 Ko en Material, budget déclaré à 26 000).

**Essais.** `lingot-web/tests/rapport_64.rs` (9), `lingot-syntax/tests/rapport_64.rs` (5), `lingot-check/tests/rapport_64.rs` (4), un essai dans `lingot-ui` (variantes de bouton), un dans `lingot-exec` (`datetime-local`), sept dans Chrome (X12 à X18).

**Questions ouvertes.**

- La jauge d'un mot de passe reste une heuristique de longueur et de variété : pas de dictionnaire. Faut-il un module déclaré (zxcvbn) pour qui le veut ?
- La grille de l'agenda garde l'heure qui n'existe pas au passage à l'heure d'été.
- La vitrine a son budget déclaré : la scinder en deux applications le rendrait inutile.

## Contre-essai n° 65 : étapes à venir, étoile vide, champ de date, agenda (12 décembre 2026)

**Fait.** Les constats de `essais/rapport-testeur-65.md` : quatre notables (N1 à N4) corrigés, treize mineurs traités (dix corrigés, trois en partie avec leur raison). Décision : `docs/08-decisions.md`, même titre.

- N1 : des étapes faites en liens et à venir en texte passent de nouveau `lingot check` ; refusé seulement ce qui ne marque aucune étape.
- N2 : étoile vide en contour, pleine en aplat ; note absente barrée, à pleine couleur.
- N3 : la forme `datetime-local` n'est lue que dans le formulaire d'une action et l'adresse d'une page ; une route d'API reste stricte.
- N4 : `value="{{e.at}}"` dans un champ `datetime-local`, `date` ou `time` écrit la forme que le champ lit, à l'heure de l'application.
- Mineurs : fin au recul d'heure, « +N » lisible, nommé et borné aux endroits denses, événement sans fin dans son jour, jauge (suites, remise à zéro), chiffres de toute écriture, adresses d'étapes équivalentes, mot de passe et code hors d'un formulaire d'action, profil, en-tête de la vitrine à 320 px, `aria-current="page"` dans sa navigation.

**Écarts à la spécification.** Aucun retrait. Une règle du n° 64 est desserrée (étapes toutes en liens). `docs/02-langage-v0.md` : `timestamp` d'un formulaire, valeur d'un champ de date, étapes, mot de passe, code, note, agenda, profil. Neuf essais ou plafonds changent à dessein, listés dans la décision.

**Mesures.** CSS compressé sur une page qui a déjà un champ : note 663 → 926, agenda 2 047 → 2 068 (seul : 2 098 → 2 116, plafond 2 100 → 2 150). Modules compressés : `password` 1 285 → 1 408, `inputotp` 1 274 → 1 391. Vitrine : 121 750 (19 521) → 123 337 (19 858), budget déclaré 26 000. Démos inchangées (aucune n'emploie ces composants).

**Essais.** `lingot-web/tests/rapport_65.rs` (6), `lingot-syntax/tests/rapport_65.rs` (5), `lingot-check/tests/rapport_65.rs` (3), six dans Chrome (X19 à X24), dont l'aller-retour d'un champ `datetime-local` sur une application à l'heure de Paris.

**Questions ouvertes.**

- La seconde des deux 02:30 du recul d'heure, préremplie puis renvoyée sans y toucher, revient une heure plus tôt : un champ `datetime-local` ne porte pas de décalage. Faut-il un champ caché de décalage posé par Lingot ?
- Une page dont l'étape n'a pas de lien (la dernière, « Done ») ne marque aucune étape : l'auteur y écrit `aria-current="step"` dans un gabarit à lui. Un marquage par rang demanderait une syntaxe nouvelle.
- Un `<nav>` ordinaire n'a pas de marquage automatique du lien courant : la vitrine l'écrit avec `{{#if request.path == ...}}`.

## Banc n° 3 : rôle global prouvé, une erreur par cause, code à usage unique, dates, onglets (12 décembre 2026)

**Fait.** Les frictions de `essais/banc-3/rapport.md`, dix points. Décision : `docs/08-decisions.md`, même titre.

- 1, rôle global prouvé : `policy a: can_manage(:id);` avec `... or is_admin()` compile sans `unscoped` quand personne ne peut se donner le rôle. Copie de l'application du banc : 10 `unscoped` → 2.
- 2, une erreur par cause : rôle non prouvé, rôle testé, dérogation de précaution (la ligne `policy` à écrire) ; dérogation rendue inutile par la preuve : une note.
- 3, compter un échec : déjà possible sans `check` ; recette `code`, citée par la fiche `inputotp`. Aucune construction.
- 4, `random_code(n)`. 5, `download ... from a() or b()`. 6, `date_trunc`.
- 7, `fix` d'E0404 (total par valeur d'une suite) et d'E0120 (`{{links x}}` sans préfixe).
- 8, onglets dans une rangée `flex` : feuille corrigée, essai dans Chrome.
- 9, recette `roles` (trois rôles, invitation d'un tiers par jeton).
- 10, étape courante sur une seule adresse : trois listes entières sont la forme voulue ; la fiche et l'erreur le disent.

**Écarts à la spécification.** Aucun retrait. Ajouts dans `docs/02-langage-v0.md`, « Banc n° 3 » : forme G d'E0305, `random_code`, `date_trunc`, `download ... or`. Essais changés à dessein : `lingot-check/tests/given.rs`, `lingot-check/tests/roles.rs`, `lingot-web/tests/roles.rs` (quatre erreurs de même cause → une), `lingot-mcp/tests/mcp.rs` (68 → 70 ressources), six plafonds de `CAPS`.

**Mesures.** `unscoped` sur la copie du banc : 10 → 2. Cœur MCP : 11 998 sur 12 000, inchangé ; démarrage 20 894 sur 22 000 ; recettes `roles` 3 459 et `code` 2 158 ; `ref/acces` 2 247 → 3 915. Largeur d'une barre d'onglets dans une rangée `flex` : 0 px → 267 px au moins.

**Essais.** `lingot-check/tests/banc_3.rs` (22), `lingot-web/tests/banc_3.rs` (4, de bout en bout avec de vrais comptes), `lingot-mcp/tests/banc_3.rs` (2, les recettes compilent), `lingot-syntax/tests/banc_3.rs` (2), un essai d'unité de `random_code`, un essai dans Chrome.

**Hors du lot, notés.**

- Composant de graphique rendu par le serveur (barres, courbe) : l'agent du banc a dessiné son tableau de bord à la main. À faire comme l'agenda : SVG produit depuis les lignes d'une vue, sans script.
- `lingot try` pour une page et pour un fichier (`download`) : aujourd'hui il essaie une vue ou une action.
- Poids par page dans la sortie de `lingot check` (il donne le maximum et sa page).

**Questions ouvertes.**

- Invitation par jeton : les deux `unscoped` qui restent sur la copie du banc. Proposition, non appliquée : une forme « capacité » où une ligne trouvée par `colonne = :token` est couverte si la colonne ne reçoit que `random_token()`, n'est lue par aucune vue ni réponse hors de l'action qui la crée, que cette action est elle-même couverte, et que le jeton est effacé par l'action qui le consomme. Quatre conditions de plus dans E0305 pour une dérogation par application ; à décider.
- `check ... keep` (un refus qui garde les écritures) : écarté, la forme à `:good` suffit. À revoir si un autre besoin que le compteur d'essais apparaît.
- Expression nommée locale à une vue : pas petite ; la répétition de `date_trunc('month', :d)` reste.
- Intervalle d'un mois : `date_trunc('month', x + 31)` contourne ; un `interval '1 month'` demanderait une arithmétique de calendrier dans les bornes d'index.
- `lingot access --json` : pas de clé pour le rôle global prouvé.
- `demo/reservations` et `reference/reservations` gardent des dérogations que la preuve rend inutiles (notes de `lingot check`). La référence est gelée ; la démo la suit.

## Contre-essai n° 66 : rôle global et pairs, code borné par compte, une erreur par cause (13 décembre 2026)

**Fait.** Les deux constats moyens et les six mineurs du rapport n° 66. Décision : `docs/08-decisions.md`, même date.

- M1 : `lingot check` nomme les rôles globaux prouvés (`global roles proven: ...`, `global_roles` en JSON et par l'outil MCP) et note l'action qui, sous le rôle seul, écrit la ligne d'un pair. `unscoped (table)` dit que c'est voulu. `lingot access --json` : entrée `global_role`. `ref/acces` et recette `roles` : une phrase.
- M2 : recette `code` réécrite : un code par compte, pas de nouveau code avant dix minutes, compteur gardé. Essai de bout en bout sur le texte de la recette.
- Mineurs : une E0305 au lieu de trois quand le rôle est écrit par un paramètre ; une écriture de rôle ne refuse que les épreuves qu'elle peut faire passer ; liste par action ; E0224 nomme le tirage ; l'invitation de la recette `roles` expire et ne se rend que pour un dossier sans client ; `timestamp` comparé à une `date` par `>=` et `<` ; note de `download ... or` à colonnes différentes.

**Écarts à la spécification.** Aucun retrait. Ajouts dans `docs/02-langage-v0.md`, « Contre-essai n° 66 ». Un changement dans les colonnes de confiance : une écriture sous `unscoped (M)` reste jugée par sa valeur quand la règle exige d'un bout à l'autre un rôle global prouvé. Essai changé à dessein : `lingot-check/tests/banc_3.rs` (forme de la liste), deux plafonds de `CAPS`.

**Mesures.** Liste d'un rôle non prouvé, trente actions : 3 846 octets → moins de 1 500 (essai). Erreurs pour un rôle écrit par un paramètre : 3 → 1. Recette `code` : 2 000 essais en dix secondes → cinq par compte et par dix minutes. Notes sur les applications du dépôt (`examples/*/app`, `demo/*/app`) : aucune ; `demo/reservations` reçoit la ligne `global roles proven` (`admin` : 5 actions ; `staff` ou `admin` : 2). Cœur MCP : 11 998 sur 12 000, inchangé.

**Essais.** `lingot-check/tests/rapport_66.rs` (16), `lingot-web/tests/rapport_66.rs` (2), `lingot-mcp/tests/banc_3.rs` (assertions ajoutées). La suite navigateur n'a pas tourné (pas de Chrome sur cette machine) ; rien de l'interface n'est touché.

**Questions ouvertes.**

- `check ... status 429` : la recette `code` répond 409 faute de mieux. Admettre 429 (et `Retry-After` ?) est une décision de langage.
- La note de pair se tait quand rien ne dit qui la colonne désigne (dossiers ouverts par le seul administrateur, pas de vue « mes dossiers »). Un critère plus large noterait `confirm_booking` de la démo ; à revoir si un banc montre le cas.
- L'action qui donne le rôle demande encore deux tours (`is_admin()`, puis `unscoped (profiles)`) : la correction de la première erreur pourrait donner la ligne finale.


## `text` relevable par `max_bytes` ; invitation par jeton prouvée (13 décembre 2026)

**Fait.** Deux décisions du porteur du projet. Détail : `docs/08-decisions.md`, deux entrées de même date.

- A. `body text max_bytes <n>` dans le schéma relève la limite d'une colonne `text` (défaut 1 Mio, plafond 16 Mio). Trois refus sous E0209. Le corps d'une requête suit la colonne qu'un paramètre remplit tel quel (64 Kio + 3 × la limite), compté dans la mémoire des envois ; E0130 si `[uploads] max_request_bytes` passe dessous. Les refus nomment la limite, la déclaration, le plafond et la voie `file`. `lingot access` liste les colonnes relevées. `lingot import` juge désormais la taille d'un `text`.
- B. Forme (T) d'E0305 (`crates/lingot-check/src/tokens.rs`) : une écriture désignée par `K = :token` est couverte sans `unscoped` quand huit conditions tiennent. E0305 nomme la condition qui manque, et propose la forme quand la ligne est trouvée par un jeton dans un `let`. `lingot access` : `token proven: ...`, entrée JSON `"kind": "token"`. Recette `roles` réécrite.

**Écarts à la spécification.** Deux ajouts au langage, dans `docs/02-langage-v0.md`, « Décisions du 13 décembre 2026 » : la contrainte de colonne `max_bytes`, et la forme (T). Un changement de règle : `lingot import` refuse un `text` au-dessus de la limite de sa colonne (il ne jugeait pas la taille). Essais modifiés à dessein : `lingot-mcp/tests/banc_3.rs` (la recette n'a plus qu'un `unscoped`), le plafond de la fiche E0305 dans `CAPS` (1 500 → 1 700) ; `max_bytes: None` ajouté à la fonction `col` des essais du magasin.

**Mesures.**

- A, 4 cœurs, `--release` : à 16 Mio, écriture 128 ms, lecture d'une ligne 41 ms (JSON) ou 26 ms (page), vingt titres sans la colonne 85 ms, modifier une autre colonne 167 ms, huit lectures simultanées 105 Mio de mémoire en plus. À 64 Mio : 715 ms, 265 ms, 640 ms pour modifier un titre, 565 Mio pour huit lecteurs. D'où le plafond à 16 Mio. redb n'est pas la limite (64 Mio écrits et relus).
- B : `unscoped` sur la copie du banc n° 3 : 10 tels qu'écrits, 2 une fois retirés ceux que le rôle prouvé couvre, 0 avec la forme (T). Recette `roles` : 2 → 1.
- MCP : cœur 11 998 sur 12 000, inchangé. `ref/acces` 4 405 → 5 734, `ref/donnees` 2 022 → 2 532, recette `roles` 4 080 → 4 086, fiche E0305 1 476 → 1 661.

**Essais.** `lingot-check/tests/capability.rs` (24 : acceptation, un refus par condition), `lingot-check/tests/text_limit.rs` (8), `lingot-store/tests/store.rs` (2 ajoutés), `lingot-cli/tests/decisions_13_decembre.rs` (2, de bout en bout sur le vrai binaire). La suite navigateur n'a pas tourné ; rien de l'interface n'est touché.

**Questions ouvertes.**

- Texte calculé : `trim(:body)` s'arrête à 64 Kio, même vers une colonne relevée. À lever si un banc le rencontre (borne de calcul par colonne cible).
- Le fichier de données grossit de trois fois la donnée après vingt écritures de 16 Mio (1 025 Mio). Non cherché : à mesurer avec un compactage.
- Mot de passe oublié par jeton : hors de la preuve (`auth_set_password` d'un compte lu). Une forme (T) pour `auth_user` demanderait de désigner le compte par le jeton dans l'appel même.
- Jeton en clair dans la base : un hachage demanderait une fonction dans le langage.
- `demo/reservations` et `reference/reservations` : inchangées.

## Rapport n° 67 : colonne de compte libre, note « pair », `max_bytes` dès 64 Kio, bornes nommées (13 décembre 2026)

**Fait.** Les treize points du rapport du testeur n° 67. Détail : `docs/08-decisions.md`, entrée de même titre.

- M2. Une colonne de compte où un `update` met un compte sous `unscoped` (sans rôle prouvé ni forme ordinaire) est **libre** : par elle, la forme (A) ne couvre plus l'écriture d'une colonne identifiante ni l'émission d'un jeton. L'attaque du rapport (`claim` puis `promote`) est refusée à la vérification, E0305.
- M1. La note « pair » se tait sur « le propriétaire, `or` un rôle au-dessus » ; sa ligne de silence compile telle quelle (une dérogation sur une écriture déjà couverte n'est qu'une déclaration, pour la confiance comme pour le jeton).
- m1 : la preuve du rôle nomme l'action qui fixe le mot de passe d'un autre. m2 : `max_bytes` de 65 537 à 16 Mio. m3 : `ExecError::Bound`, phrase dans `X-Lingot-Error` en mode `dev` ; import au plafond + 1 : `file`. m4 : le texte calculé dans la valeur écrite suit la limite de sa colonne. m5 : `max_bytes` en double, E0209. m6 : note sur un index qui porte une colonne relevée. m8 : note « pair » sur une table fille (un saut). m9 : jeton rejoué sous `unscoped`, la preuve tombe. m10 : révocation écrite dans la recette `roles`. m11 : `lingot ext build` nomme le mot réservé. m7 : cause mesurée, `lingot compact` ajoutée.

**Écarts à la spécification.** Ajouts à `docs/02-langage-v0.md` (section « Rapport n° 67 ») : la colonne libre, la commande `lingot compact`. Changements de règle : borne basse de `max_bytes` (1 048 577 → 65 537) ; un texte calculé dans un `values` ou un `set` suit la limite de la colonne (avant : 64 Kio partout) ; un `unscoped` sur une écriture déjà couverte ne retire plus la confiance. Essais modifiés à dessein : `lingot-check/tests/text_limit.rs` (trois essais), `lingot-exec/tests/text.rs` (un essai).

**Mesures.**

- Dégâts de M2 : première version (une colonne libre ne couvre rien) : `essais/banc-3/app` refusée, quatre actions d'accueil du client. Version retenue : `ok` sur les huit applications d'`examples/` et de `demo/` et sur la copie du banc n° 3 (huit notes, inchangé). Variantes du testeur (`essais/testeur-67/`) rejouées avec le binaire d'avant et le nouveau : quatorze changent de verdict ou de notes, toutes à dessein : `d2`, `d3`, `d3b` refusées (M2) ; `x4` refusée (m9) ; `n18`, `n3`, `n3b` une ou deux notes de moins (M1) ; `n19` acceptée (silence) ; `fn1`, `fn3` notées (m8) ; `m1` acceptée (m2) ; `m14` refusée (m5) ; `m16`, `m23` notées (m6).
- Place sur disque d'une valeur `text` (import de dix lignes, par ligne) : 5 Mio → 8,8 Mio ; 8 380 000 octets → 8,8 Mio ; 8 Mio pile → 17,6 Mio ; 12 000 000 octets → 17,6 Mio ; 16 Mio moins 4 Kio → 17,6 Mio ; 16 Mio pile → 35,2 Mio. redb alloue par puissances de deux. Une sauvegarde, compactée, pèse autant que le fichier : ce n'est pas de la place libre (le testeur : 3 936 Mio de sauvegarde pour 4 096 Mio de fichier, cent lignes).
- `lingot compact` après trois lignes de 16 Mio réécrites neuf fois : 512 Mio → 368 Mio, 0,27 s.
- Mémoire résidente après cette charge : 659 Mio, cache de redb au défaut (512 Mio, `LINGOT_CACHE_MB`).
- Ressources MCP : `lingot://spec` 11 998 octets (inchangé, plafond 12 000) ; `ref/acces` 5 976 (plafond 6 000, texte resserré) ; `ref/donnees` 2 832 ; `recettes/roles` 4 188 (plafond 4 200, texte resserré) ; `recettes/exploitation` 3 381 (plafond 3 400) ; fiche E0305 sous 1 700. Aucun plafond relevé.

**Questions ouvertes.**

- Le doublement à la puissance de deux coûte cher juste au plafond (`max_bytes 16777216` rempli : 35 Mio par ligne). Découper une valeur large en plusieurs clés le lèverait, au prix d'un changement du format de stockage. À décider avec le porteur du projet ; en attendant c'est écrit dans la spécification et la référence.
- `lingot compact` ne rend qu'une partie de la place (368 Mio restants pour trois lignes, soit 105 Mio à 35 Mio la ligne) : la compaction de redb ne déplace pas tout. Non mesuré : ce que rend un `backup` suivi d'un `restore` sur ce même fichier.
- La note « pair » ne suit qu'une référence. Une chaîne (pièce jointe d'une note d'un dossier) reste muette.
- m1 nomme toute action qui fixe le mot de passe d'un autre, même une réinitialisation par lien bien faite : prouver ce lien (un jeton prouvé qui couvre `auth_set_password`) retirerait la dernière dérogation de la recette.

## Appel d'une fonction d'extension par ligne, dans une vue (13 décembre 2026)

**Fait.** Décision du porteur du projet : l'appel d'une fonction d'extension par ligne s'ouvre dans une vue. Détail : `docs/08-decisions.md`, entrée de même titre.

- `select f(x.col, :p) as nom from ...` : une colonne entière de la projection d'une vue. Refusé ailleurs (E0553 : `where`, `order by`, `group by`, sous-requête, autre expression, règle, requête d'une action ; fonction à `file`), avec la sortie dans la correction (ranger la valeur par une action). `download ... through` sur une telle vue : E0605.
- Pureté : une règle, rien à déclarer. Un module n'importe rien et chaque appel a une instance neuve.
- Appels différés après le tri, `limit` et la page : 20 appels pour une page de 20 sur 100 000 lignes.
- Clé nouvelle `[extensions] view_fuel` (20 millions, de 100 000 à 1 milliard) : tous les appels d'une lecture. Forfait d'instance par appel (8 000 unités plus la mémoire déclarée / 256). Export CSV sous `fuel`. Débit : le compte par minute des actions. `too_costly`, `extension_failed`, `extension_rate_limited` (avec `Retry-After: 60`) : lecture entière refusée.
- `lingot check` annonce les appels d'une lecture au plus et note une lecture pleine qui ne tient pas dans la borne ; `lingot access` et `lingot explain` montrent l'appel.
- Tous les chemins : page, mise en page, zone `lingot-live`, API, sélecteur, export CSV.
- Exemple (`week_label`, vue `my_offers`), en-tête du kit, squelette de `lingot ext new`, recette MCP `extensions-vues`.

**Écarts à la spécification.** Ajout à `docs/02-langage-v0.md` : section « Appel par ligne dans une vue », clé `view_fuel`. Changement de règle : E0553 ne refuse plus l'appel dans la projection d'une vue. Trois essais modifiés à dessein, listés dans la décision.

**Mesures** (4 cœurs, `release`).

- Par ligne : 9,7 µs et 12 356 unités (fonction triviale) ; 14,8 µs et 33 409 (montant mis en forme) ; 190 µs et 826 530 (note d'un texte de 1 Kio).
- Page de 20 lignes par HTTP, deux appels par ligne : 0,046 ms → 0,714 ms (médiane). Export CSV de 1 000 lignes : 0,226 ms → 25,5 ms.
- 8 clients, page de 20 lignes : 24 924 pages/s sans appel, 3 064 avec ; 11 998 sans appel pendant que 4 clients exportent.
- Instance : neuve 5,7 µs l'appel ; réutilisée sans remise à zéro 0,84 µs (fuit d'une ligne à l'autre) ; remise à zéro de la mémoire : échec, la mémoire ne rétrécit pas.
- Ressources MCP : `lingot://spec` 11 990 octets (plafond 12 000) ; `recettes/extensions-vues` 2 211 (plafond déclaré 2 300) ; `recettes/extensions` 2 788 ; fiches E0553 1 103, E0605 1 019.

**Questions ouvertes.**

- Une instance réutilisable sans fuite diviserait le coût par ligne par dix pour une fonction courte. Elle demande une remise à l'état de départ que wasmi 2.0.5 n'offre pas (taille de la mémoire, globales non exportées). À revoir si l'interpréteur évolue, ou par une instance par lecture remise à zéro côté module (un export `lingot_reset`), ce qui confierait l'isolement au module : écarté ici.
- Le forfait d'instance est calé sur cette machine. Le compter par mesure de temps le rendrait dépendant de la charge ; le garder en unités le garde reproductible.
- Filtrer ou trier sur une valeur calculée passe par une colonne rangée. Si un banc montre que des agents butent dessus, une colonne « calculée à l'écriture » déclarée dans la table serait la suite.

## Rapport n° 68 : référence libre, part des lectures à appels, délai réel (14 décembre 2026)

**Fait.** Les constats du rapport n° 68. Détail : `docs/08-decisions.md`, entrée de même titre.

- M1 (sécurité) : une référence qu'un `update` écrit sous `unscoped`, sans que la ligne soit contrôlée, est libre et ne prouve plus rien (forme (B), règle, chaîne, forme (C), jeton, upsert). E0305 nomme l'action `unscoped` ; la correction compile. Les trois variantes relevées par le testeur sont fermées, et cinq autres.
- M2 : les lectures de vues à appels tiennent au plus `view_share_percent` des fils (50 %), attendent 1 s puis reçoivent `429 extension_busy` ; les comptes d'une même adresse partagent `address_budgets_per_minute` (120).
- M3 : le libellé d'un `ui="reference"` peut être l'appel d'une fonction.
- Mineurs m1 à m9 et m11 traités ; m10 noté en limite.

**Écarts à la spécification.** Section « Rapport n° 68 » ajoutée à `docs/02-langage-v0.md` ; deux clés `[extensions]`. Changements de règle : E0305 refuse davantage (référence libre) ; `Retry-After` n'est plus toujours 60 ; `lingot check` écrit une ligne de plus. Six essais modifiés à dessein, listés dans la décision. Le déplacement ouvert d'une ligne (`unscoped (T, D)`, rapport n° 37) n'est plus admis quand une autre action s'appuie sur la colonne déplacée.

**Mesures** (4 cœurs, `release`, 8 marteleurs à comptes neufs).

- Page sans appel de la victime, p50 / p99 : 0,21 / 0,51 ms au repos ; 25 à 37 / 58 à 68 ms avant ; 0,21 à 0,28 / 3,9 à 8,6 ms après.
- Action de la victime : 47 à 54 / 70 à 199 ms avant ; 3,0 à 6,6 / 13,6 à 30,9 ms après.
- Lectures à appels servies aux marteleurs en 13 s : 2 052 avant ; 905 après, puis refus du compte d'adresse.
- Ressources MCP : `lingot://spec` 11 990 octets ; `recettes/extensions-vues` 3 070 ; `ref/acces` 6 288.

**Questions ouvertes.**

- Une lecture lourde sans appel de module dégrade toujours les autres requêtes : faut-il une part des fils pour toute lecture au-delà d'un coût ?
- m10 : une borne sur la taille totale d'une réponse, ou une note de `lingot check` quand lignes × `text_bytes` dépasse un seuil ?
- Le compte par minute en fenêtre fixe laisse passer deux budgets autour de la bascule ; une fenêtre glissante coûterait un peu de mémoire par appelant.

## Graphiques rendus par le serveur : `ui="chart"` (14 décembre 2026)

**Fait.** Un composant `chart` : le serveur dessine en SVG, dans le HTML de la page, les lignes d'une vue. Détail : `docs/08-decisions.md`, entrée de même titre.

- Syntaxe : `<figure ui="chart bar" lang="en" aria-label="..." data-chart-labels="Month|Sales|Data|No sale yet">{{#each sales.rows as s}}<data data-x="{{s.month}}" data-y="{{s.amount}}" data-series="{{s.region}}"></data>{{/each}}</figure>`.
- Six types (`bar`, `line`, `area`, `pie`, `donut`, `sparkline`), options `horizontal`, `stacked`, `zero`, `small`, `large` ; borne de 500 points, relevée par `data-chart-max`.
- Vérification : E0549 (forme, types des colonnes, options, langue, borne), chaque faute avec une correction qui compile.
- Rendu : axes ronds, libellés masqués par palier de largeur (requêtes de conteneur) et garde géométrique, légende, valeurs négatives, état vide, dates en axe continu, `<title>` par marque, table des données repliée. Aucun JavaScript ; marche dans une zone `lingot-live`.
- Vitrine : page `/charts` (vingt graphiques, cas limites) ; catalogue du site : trois démonstrations ; fiche MCP `lingot://ui/composants/chart` ; spécification, section « Graphiques ».

**Écarts à la spécification.** Section « Graphiques » et ligne E0549 ajoutées à `docs/02-langage-v0.md` ; ligne `chart` au tableau des composants. Aucune dépendance ajoutée. Aucun budget relevé.

**Mesures** (4 cœurs, `release`).

- CSS ajouté à la feuille d'une application (brut / gzip) : `bar` 3 748 / 892 ; `line` 4 535 / 1 044 ; `area` 4 126 / 987 ; `pie`, `donut` 3 477 / 835 ; `sparkline` 2 125 / 567 ; tout 5 638 / 1 273. JavaScript : 0.
- Vitrine : feuille de 123 393 à 128 854 octets (19 872 à 20 873 compressés), budget déclaré 170 000 / 26 000 inchangé.
- Rendu d'une courbe à deux séries : 10 points 0,02 ms et 3 537 octets (859 compressés) ; 100 points 0,07 ms et 19 036 (3 095) ; 1 000 points 0,55 ms et 170 548 (26 082).
- Ressources MCP : `lingot://spec` 11 990 octets, inchangé ; `lingot://ui` sous son plafond relevé de 6 000 à 6 300.
- Vérifications : `cargo test --no-fail-fast` 2 255 réussis, 0 échec, 13 ignorés (base 2 236 : 19 essais nouveaux) ; `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` propres ; suite navigateur 177 réussis sur 178 (base 170 sur 171 ; H3 échoue déjà sur cette machine ; G1 à G7 nouveaux) ; `lingot check` `ok` sur les huit applications de `examples/` et `demo/` ; `check-site.py` 0 faute ; `check-decisions.py` 0.

**Captures relues** (vitrine, 320 et 1 280 px, clair et sombre). Corrigé après lecture : la ligne de base coupée par le filet des barres ; les tirets posés sur les aires ; des graduations d'heures ambiguës (« 6:00 PM » puis « 12:00 PM » sans jour) ; des points trop gros sur les courbes denses ; à 320 px, « Jan 2024 » et « Jan 2025 » qui se touchaient sur la courbe de mille points (garde géométrique ajoutée).

**Questions ouvertes.**

- Lecture au clavier marque par marque : la table des données en tient lieu ; un module d'amélioration progressive, chargé sur les seules pages à graphique, donnerait une infobulle au focus.
- Une vue paginée est coupée au maximum du graphique sans que la page le dise : faut-il un texte « données partielles », comme le huitième texte de l'agenda ?
- Nuage de points et jauge sont les deux types demandés le plus souvent après ceux-ci : à livrer si un banc les réclame.

## Rapport n° 69 : largeur propre d'un graphique, lignes sans valeur d'axe, valeur lue sur la ligne prouvée (14 décembre 2026)

**Fait.** Les constats du rapport n° 69. Détail : `docs/08-decisions.md`, entrée de même titre.

- A-M1 : un graphique a une largeur propre (20rem) là où son parent n'en donne pas ; le conteneur de requêtes est le corps du dessin. Vérifié au navigateur à 320, 768 et 1 280 px, essai G8, section « Side by side » de la vitrine.
- A-M2 : une ligne dont `data-x` ou `data-series` est `null` est gardée, nommée par un sixième texte (`—` sinon).
- Lot A, mineurs : vue paginée jugée comme un `limit`, `data-chart-max` de 1 à 1 000, coupe dite dans la table ; les plus petites séries regroupées, table exacte ; isolement du sens d'écriture ; sommes sur 128 bits ; libellés de bord, nombres longs, légende coupée ; `<0.1%` et `>99%` ; courbe coupée à la catégorie sans point ; six placements refusés (E0549, E0518) ; messages `{{else}}` et seconde boucle ; fiche alignée sur E0517 ; `lingot-live` garde `<details>` ouvert et focus (G9) ; partiel jamais inclus hors de la feuille.
- B-m1 : la valeur recopiée d'une ligne que la règle prouve est sûre (forme (R)) ; la recette `partage` porte l'approbation d'une demande par son `id`.
- B-m2, E0508 : les corrections proposées compilent telles quelles. B-m3 : la spécification et la recette disent que le port ne s'atteint que par le mandataire ; avertissement au journal du serveur.

**Écarts à la spécification.** Section « Graphiques » revue (place, largeur, données, nombre de points) ; « Tables d'autorité » gagne une valeur sûre ; `[server] proxies` gagne sa mise en garde. Changements de règle : E0549 refuse davantage (place, valeur hors de la ligne, vue paginée au-delà de la borne, `data-chart-max` au-delà de 1 000) ; E0305 admet la forme (R). Quatre essais modifiés à dessein et cinq plafonds MCP relevés, listés dans la décision.

**Mesures.**

- CSS d'un graphique (brut / gzip) : `bar` 4 115 / 985 ; `line` 4 902 / 1 141 ; `sparkline` 2 266 / 614 ; les six 6 158 / 1 396 (plafond 1 400). Vitrine : 129 479 / 21 004.
- Navigateur, avant → après : rangée `flex` 0 → 2 × 609 px à 1 280 px ; `inline-block` 0 → 320 ; cellule 12 → 320 ; aucun défilement latéral à 320 px.
- Batteries d'attaque du testeur : refus identiques à avant (n1 24, n2 6, n3 1 ; n° 68 : 22, 16, 7, 11) ; un cas légitime de plus admis (l1 13 → 14).
- Ressources MCP : `lingot://spec` 11 990 octets ; fiche `chart` 2 355 ; `recettes/partage` 3 075 ; `recettes/extensions-vues` 3 531 ; `ref/acces` 6 631.
- Vérifications finales : `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` propres ; `cargo test --no-fail-fast` 2 274 réussis, 0 échec, 13 ignorés (2 255 avant, 19 nouveaux) ; navigateur 179/180 (H3 seul, déjà en échec sur cette machine ; 177/178 avant, G8 et G9 ajoutés). Une première passe a rendu 178/180 : E3 (cellule éditable) a échoué une fois, puis a passé seul et à la seconde passe entière ; essai instable, non lié à ce lot. `lingot check` rend `ok` sur les huit applications.

**Questions ouvertes.**

- Le plafond CSS de `chart` (1 400 octets compressés) est atteint à 4 octets près : le prochain ajout demandera de le relever ou d'alléger.
- La forme (R) ne reconnaît qu'une lecture par clé primaire ; faut-il l'étendre à une clé unique composée ?
- La correction d'E0305 pour un `on conflict do update` propose encore `unscoped` : à resserrer comme celle de l'`update`.
- Un libellé de capitales larges peut encore passer sous sa valeur à 320 px (barres couchées) : mesurer le texte demanderait les métriques de la police au serveur.

## Banc n° 4 : débit déclaré, série par ligne, rôle sous rôle global, un curseur par liste, `unaccent` (14 décembre 2026)

**Fait.** Les blocages et frictions du banc n° 4. Détail : `docs/08-decisions.md`, entrée de même titre.

- Débit déclaré dans la règle : `limit <n> [failures] per interval '<durée>' [by account]`, par adresse cliente par défaut ; 429 `rate_limited` et `Retry-After`, `request.retry_after` dans la page d'un formulaire ; `lingot access` (texte, JSON) ; note de `lingot check` pour une action `public` sans limite ; E0307.
- Série agrégée par ligne : un `array(...)` admet `group by`, y compris sur `generate_series` avec jointure gauche.
- E0305 : un rôle écrit sous un rôle global prouvé est admis quand chaque épreuve de ce rôle admet le rôle global à côté ; sinon la correction commence par `unscoped (<table>)`. Une invitation trouvée par jeton puis recopiée rend une seule erreur, dont la correction montre la place tenue par la ligne de membre sans compte.
- Deux listes paginées dans une page : un paramètre `<liste>_cursor` par liste.
- `unaccent(t)` pour trier sans casse ni accents ; l'ordre d'un `text` nu ne change pas.
- Documentation : recette `debit`, « Inviter dans une équipe » dans `roles`, `ref/vues`, `recherche`, `images`, `exploitation`, fiches d'erreurs ; spécification, section « Banc n° 4 : ajouts » ; site (accès, langage, commandes, avancement), en français et en anglais.

**Écarts à la spécification.** Ajouts : `limit` dans `policy`, `request.retry_after`, `unaccent`, agrégat groupé dans un `array`, curseur nommé `<liste>_cursor`, E0307. Changements de règle : E0404 n'est plus rendu pour un `array` groupé ; E0305 admet le rôle écrit sous un rôle global prouvé ; E0212 refuse deux chargements sur le même curseur. Trois essais MCP modifiés à dessein (nombre de ressources, blocs de la recette `roles`, plafonds), listés dans la décision.

**Mesures.**

- Débit : 265 ns par appel compté (`cargo test -p lingot-web --release declared::tests::cost -- --ignored`, un fil, machine à 4 cœurs) ; une unité sans limite ne paie rien.
- Banc, copie de l'application : 11 → 9 tables, 16 → 15 pages, `unscoped` 4 → 2, source `.lingot` 712 → 683 lignes, gabarits 37 715 → 36 185 octets.
- `lingot://spec` : 11 993 octets (plafond 12 000).
- Suite entière : 2 300 réussis, 0 échec, 14 ignorés (avant : 2 274, 0, 13 ; 26 essais nouveaux, un essai de mesure ignoré). `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` propres ; `lingot check` rend `ok` sur les huit applications de `examples/` et `demo/`.

**Questions ouvertes.**

- Les compteurs de débit vivent en mémoire, par serveur. Un déploiement à plusieurs serveurs compte par serveur : faut-il un compte partagé, et à quel coût par appel ?
- Admettre l'invitation recopiée d'une autre table demande une analyse d'autorité transitive ; la forme prouvée (la place dans la table d'arrivée) suffit au banc.
- Une collation par langue pour `order by` : aujourd'hui une colonne de clé écrite par l'application.

## Rapport n° 70 : lecture d'un `array` liée à la ligne, débit qui ne ferme ni n'ouvre, `unaccent` décomposé (15 décembre 2026)

**Fait.** Les constats du rapport de test n° 70. Détail : `docs/08-decisions.md`, entrée de même titre.

- A-M4 (fuite) : dans un `array(...)`, chaque table est liée à la ligne extérieure par une égalité, suite comprise (E0404, la correction est la jointure à coller). Sous `public`, où rien n'est cloisonné, l'`array` mené par une suite reste admis. `lingot access` écrit `by value:` pour une table atteinte par une valeur ou par la valeur d'une suite.
- A-M1, A-M2 : le débit compte par périodes au-delà de 16 appels (mémoire indépendante de la limite) ; table pleine, une adresse nouvelle compte avec son préfixe, sans compte commun en IPv4. Notes de `lingot check` : limite comptée par périodes, `failures` sans objet, borne de suite en paramètre sur une vue `public`.
- A-M3 : sous `failures`, un appel en cours réserve une place et l'appel de plus attend au lieu d'être refusé ; l'échec s'inscrit à la fin.
- Mineurs A : /64 par défaut et 64 /64 suivis par /48 ; 401 non compté ; `lingot dev` vide les compteurs au rechargement ; limite mal placée (E0101 avec la ligne) ; corrections qui gardent la limite ; `unaccent` sur le texte décomposé, coupée à 65 536 octets ; E0212 nomme `<chargement>_cursor` ; l'invitation recopiée ne propose plus la voie qui ne compilait pas.
- Mineurs B : camembert et légende qui rétrécissent dans une rangée sans retour à la ligne, sparkline à largeur fixe dans une rangée `flex`, graphique refusé dans un élément de phrase, `<template>`, `<noscript>` ; l'annonce de coupe, code mort, est retirée.
- Documentation : recette `debit`, `ref/vues`, `ref/acces`, `ref/expressions`, fiches E0212, E0307, E0404, E0549, fiche `chart` ; spécification, section « Rapport n° 70 » ; site (accès, langage, interface, avancement), en français et en anglais.

**Écarts à la spécification.** Changements de règle : E0404 pour une table d'un `array` non liée à la ligne extérieure derrière une suite, hors règle `public` ; le /48 n'est plus une clé de débit dès le premier /64 ; le compte au-delà de 16 appels n'est plus exact à l'instant près. Trois essais unitaires modifiés à dessein, listés dans la décision.

**Mesures.**

- Attaque A-M1 rejouée sur le binaire release (70 000 adresses, puis 70 000 /24 distincts) : chaque victime reçoit 200 ; mémoire du serveur 22 et 27 Mio.
- A-M2 rejouée : une adresse jamais vue reçoit 200 après 1 200 000 appels de douze adresses à quota ; mémoire 16 Mio.
- Débit : 308 ns par appel compté (265 avant) ; 29 241 requêtes par seconde sur une vue à limite, 29 731 sans.
- `lingot://spec` : 11 993 octets (plafond 12 000).
- Suite entière : 2 318 réussis, 0 échec, 15 ignorés (avant : 2 300, 0, 14). `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` propres ; suite navigateur : 180 réussis sur 181 (H3 échoue déjà sur cette machine ; G10 nouveau) ; `lingot check` rend `ok` sur les huit applications de `examples/` et `demo/` et sur les copies de `essais/banc-3/app` et `essais/banc-4/app`.

**Questions ouvertes.**

- En IPv6, un compte commun demeure au-delà de 32 768 /32 suivis ; faut-il un niveau de plus ?
- Une action coûteuse plutôt que fréquente (`too_costly`) n'est pas bornée par un débit en appels : un débit en coût est-il utile ?
- `matches` garde son pliage d'avant : l'aligner sur `unaccent` change l'index de recherche des données existantes.

## Réservations : ce que la jumelle Symfony faisait mieux (15 décembre 2026)

**Fait.** Les cinq points de la comparaison où Symfony devançait Lingot, rejoués puis traités dans le framework, sans toucher à `jumeaux/reservations-lingot/`. Détail : `docs/08-decisions.md`, entrée de même titre.

- Recherche : un `contains` qui filtre une table parcourue reçoit un index de trigrammes déduit, tenu à l'écriture (textes récents, puis listes par tranche d'`id`). `lingot explain` écrit `Preselect by trigrams`, `lingot check` note le `contains` qu'aucun index ne sert, `lingot migrate` construit l'index d'un fichier existant.
- Import : `[auth] import_password_cost = "reduced"`, hachage refait au coût entier à la première connexion, listé par `lingot access`, note de `lingot import` au-delà de 5 s de hachage.
- Statistiques : index couvrant déduit pour un agrégat sur un intervalle, agrégats identiques calculés une fois, lecture « index seul » sans réencodage.
- Mémoire : une seule mémoire de travail Argon2 gardée, cache du stockage borné par la mémoire de la machine.
- `lingot serve|dev --port`, `{{money}}`.
- Documentation : spécification (`contains`, réglages, commandes, gabarits), architecture (index de trigrammes, plans, authentification, import), ressources MCP (`ref/expressions`, `ref/gabarits`, recettes `listes`, `gabarits`, `exploitation`), site (données, commandes, langage, avancement), en français et en anglais.

**Non fait, dit.** L'écriture à faible concurrence (point 4) n'a que son diagnostic et sa voie : un journal de reprise séquentiel devant redb. Le défaut calculé d'un paramètre n'est pas ouvert ; la voie est écrite.

**Écarts à la spécification.** Aucune règle retirée. Ajouts : l'index de trigrammes et l'index couvrant changent l'empreinte des index (une application qui cherche par `contains` ou agrège un intervalle demande `lingot migrate` une fois) ; un réglage, une option de commande, une construction de gabarit.

**Mesures** (4 cœurs, jeu grand, 15 s de chauffe, 30 s de tir, 1 / 16 / 64 connexions ; avant → après).

- Recherche sans résultat : 4,4 / 11,4 / 10,3 → 3 973 / 14 492 / 15 692 req/s (Symfony : 3 355).
- Recherche d'un terme fréquent : 326 / 942 / 1 346 → 497 / 1 285 / 1 270.
- Statistiques d'une année : 15,7 / 39,5 / 42 → 93,4 / 221 / 222 (Symfony : 304).
- Créations par l'API : 137 / 722 / 1 549 → 131 / 650 / 1 432 (Symfony : 347 / 1 290 / 1 269).
- Import : 162 s → 6,5 s au coût réduit (145 s au coût entier ; Symfony : 9,3 s).
- Mémoire : repos 127 → 51 Mo, maximum sous charge 218 → 144 Mo.
- **Seconde campagne complète** (image 65, livraison inchangée, 33 points × 3, `mesures/2026-12-15-reservations-lingot-e460cd6.json`) : recherche sans résultat 12 → 15 300 req/s et statistiques 40 → 222 req/s à 64 connexions, confirmées. Deux chiffres moins bons que ceux du lot : les créations reculent de 8 à 11 % (141 / 718 / 1 545 → 125 / 650 / 1 417), et la mémoire maximale ne passe que de 383 à 326 Mo, pas à 144. Machine occupée à 48 % avant les tirs ; trois points ont plus de 20 % d'écart (P1 à 1, P7 à 16, A3 à 16).
- Suite entière : 2 342 réussis, 0 échec, 15 ignorés. `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` propres ; `lingot check` rend `ok` sur les applications d'exemple, de démonstration, `poc/a` et la jumelle ; suite d'acceptation de Réservations : 312 sur 312.

**Questions ouvertes.**

- Le journal de reprise (point 4) : un lot à lui, avec des essais de coupure. Faut-il aussi un mode moins durable déclaré ?
- Les listes de trigrammes gardent les entrées des lignes supprimées jusqu'à `lingot migrate` : faut-il un nettoyage en ligne quand une tranche a trop de candidates fausses ?
- Statistiques : rattraper Symfony demande un agrégat tenu à l'écriture, hors périmètre aujourd'hui.
- Le cache du stockage ne rend pas ses pages quand la charge retombe.

## Fil : suite cachée et cahier précisé (15 décembre 2026)

- Suite `acceptance-fil/` (agent dédié, commit `17dd72d`) : 114 tests fonctionnels, 35 de sécurité, 14 de concurrence, 11 lents (reprise de l'e-mail, redémarrage), 9 de volume. Validée sur une application témoin jetable : 163 sur 163 deux fois par l'agent, une troisième fois par moi depuis le dépôt ; 47 des 48 fautes introduites sont attrapées (la 48ᵉ, un double envoi en direct dédoublonné par la page, ne se voit pas de l'extérieur).
- Cahier `docs/11-fil-cahier-des-charges.md` précisé avant de le remettre aux agents, sur les neuf points ambigus relevés : fins de ligne normalisées, format minimal de l'adresse, une tentative d'envoi par minute pendant 10 minutes, CSRF par jeton ou origine (`SameSite` seul ne suffit pas), temps de volume mesurés mais non éliminatoires, ordre des abonnements de la même seconde, 404 après suppression, réponse à un message disparu, `data-post-id` absent pour `follow`. La suite gardait déjà la lecture la plus tolérante sur chacun.

## Fil : comparaison avec Symfony publiée (15 décembre 2026)

- Livraisons écrites à l'aveugle : `jumeaux/fil-lingot/` (37 min hors pause de 42 min, 838 lignes) et `jumeaux/fil-symfony/` (39 min, 2 405 lignes ; son journal annonce à tort 1 h 38). Les deux passent 174 sur 174 (163 `all` + 11 `slow`) au premier passage, sans tour de correction.
- Campagnes (`mesures/2026-12-15-fil*.{json,md}`, grand jeu de 100 000 comptes) : Lingot lit 6 à 8,5 fois plus vite et seul tient 20 ms au p99 ; Symfony publie 16 fois plus vite, diffuse le message du compte aux 50 000 abonnés en 6 ms contre 23,5 s, importe 21 fois plus vite et prend 6 fois moins de disque. Page `/demos/fil/`.
- Écart au protocole, dit sur la page : la livraison Lingot était présente (lecture interdite) dans l'arbre de l'agent Symfony. Pour les démos suivantes, les deux arbres partent du même commit, avant toute fusion.
- Manques de Lingot relevés par l'agent, au travail à venir : fil paginé fusionné sur les comptes suivis (l'agent a écrit le fil à la publication, une ligne par abonné, faute de mieux) ; reprises d'appel sortant réglables (contournées par une file relancée toutes les 2 s) ; adresse d'un appel sortant lue dans l'environnement ; écritures lentes après un gros import tant qu'on ne compacte pas ; écriture à faible concurrence.

## Fil : jumelle Symfony en ligne (16 décembre 2026)

- `fil-symfony.lingot.run` sert `jumeaux/fil-symfony/` sans retouche (`jumeaux/demo/Dockerfile.fil-symfony`, même construction que celle de la livraison). Le démarrage recrée une base `fil` dans le PostgreSQL partagé et l'importe par la commande de la livraison.
- Jeu : celui de la démo Fil Lingot, ramené aux colonnes de l'annexe C par `demo/prepare-seeds.py` (`fil_symfony`) ; mêmes comptes de démonstration des deux côtés, sans images.
- Plafonds : 384 Mo et un demi-cœur, deux workers. Aucun service d'envoi en ligne : l'e-mail de bienvenue reste en file, l'inscription réussit. La sonde de santé de l'image interroge l'administration de Caddy, que la livraison coupe : `compose` la remplace par une requête sur `/login`.
- Vérifié en ligne : connexion du compte `star`, fil de 20 messages, publication (en local), conteneur « healthy », 128 Mo au repos.

## Notes : cahier et suite cachée (16 décembre 2026)

- Cahier `docs/12-notes-cahier-des-charges.md` : carnets partagés à trois rôles, versions avec refus d'une modification concurrente (409), recherche de sous-chaînes multi-mots, mots-clés, rappels, pièces jointes de 2 Mio, API, import de cinq fichiers ; grand jeu d'un million de notes, dont 200 000 dans un carnet à 5 000 membres.
- Suite `acceptance-notes/` (agent dédié) : 97 tests fonctionnels, 49 de sécurité, 9 de concurrence, 3 lents, 7 de volume. Témoin jetable : 155 sur 155 (`all`, rejoué par moi depuis le dépôt), 3 sur 3 (`slow`), 7 sur 7 (`volume`, grand jeu complet) ; 53 fautes injectées sur 53 attrapées.
- Cahier précisé sur les points relevés par l'agent avant remise aux agents : adresse enregistrée en minuscules, version future ou inconnue refusée comme une version dépassée, restaurations simultanées toutes admises, longueur du terme de recherche après retrait des blancs, place du bouton `keyword-remove`, curseur étranger (400 ou page sans fuite), `limit` vide mal formé. La suite garde la lecture la plus tolérante sur chacun.
- Deux défauts de la suite trouvés au premier passage des livraisons, parce qu'ils faisaient échouer les deux à l'identique ; corrigés le 16 décembre, rejoués sur le témoin et les deux livraisons (tous passent) :
  - S1-02 attendait le nom de fichier `"…"` tel quel ; le navigateur l'envoie encodé (`%22`, et `%0D`, `%0A`), comme le veut la norme HTML. Le test accepte désormais les deux.
  - S4-02 faisait rejouer par l'editor le bouton « retirer » de sa propre ligne : c'est quitter le carnet, permis par 3.3. Le test ne rejoue plus ce bouton sur la ligne du compte qui rejoue.
- Premier passage, défauts de la suite retirés : Lingot 128 sur 155 (`all`) et 2 sur 3 (`slow`) ; Symfony 153 sur 155 et 3 sur 3.

## Notes : livraisons à l'aveugle (16 décembre 2026)

- Les deux agents partent du même commit `29ddc9e`, avant toute fusion (écart du Fil corrigé). Lingot : `jumeaux/notes-lingot/`, 30 min, puis un tour de correction de 12 min. Symfony : `jumeaux/notes-symfony/`, 45 min, puis un tour de 2 min.
- Suite cachée, premier passage (défauts de la suite retirés) : Lingot 128 sur 155 et 2 sur 3 ; Symfony 153 sur 155 et 3 sur 3. Après le tour de correction (noms des tests seulement) : Lingot 130 sur 155 et 2 sur 3 ; Symfony 153 sur 155 et 2 sur 3. Symfony a deviné une autre cause que la vraie pour F4-02 (création par l'API sans `body` acceptée) et F5-02 (version inexistante répond 403) ; son L2-01 échoue depuis des volumes neufs (téléchargement en 500 après redémarrage), ce que le premier passage, fait sur ses volumes d'essai, ne montrait pas.
- Manques de Lingot relevés par l'agent, au travail à venir : `expose … as patch` et paramètres qui distinguent absent de `null` ; découpage d'un texte en mots (ou `contains_all`) utilisable dans `where` ; borne de taille par route sans `503 busy` sous écritures simultanées d'un même compte ; `limit=` vide lu comme absent ; nom de fichier tronqué avant l'action ; champ inconnu d'un formulaire refusé ; refus de règle d'accès en 404 (`policy … else not_found`). L'agent a contourné le texte Unicode par un module wasm (146 lignes de Rust).


## Notes : mesures comparées, page et jumelle en ligne (16 décembre 2026)

- Campagnes sur le grand jeu (`mesures/2026-12-16-notes.md`), l'une après l'autre, rien d'autre en cours. Lingot : toutes les lectures 4 à 9,7 fois le débit de Symfony à 64 connexions, recherche d'un membre du grand carnet 1 207 contre 214 req/s, démarrage 26 ms, disque 1,6 contre 2,8 Go. Symfony : import 82 contre 159 s, mémoire 245 contre 594 Mo au repos, créations et modifications (744 contre 526 req/s pour `PUT`).
- **Défaut grave de Lingot relevé** : la recherche d'un mot fréquent par un compte sans grand carnet balaie la table (2,8 s à une connexion) et, à 16 et 64 connexions, occupe le serveur entier : `/login` ne répond plus en 5 s. Trois points de la campagne Lingot sont invalides pour cette raison (R5@16, R5@64, R6@1). Au travail à venir, en tête : qu'une requête lente n'arrête pas les autres (borne de temps par requête, lectures hors du chemin des autres requêtes).
- La recherche à deux mots de l'API Lingot rend 0 ligne (le terme entier comme une seule sous-chaîne) : R3 et R6 sont mesurés mais pas comparés.
- `site/compare.py` : une campagne invalide se publie si chaque point invalide est déclaré dans `invalides` du `.json` de la démo ; ces points et ceux de `hors_comparaison` sont retirés des barres et nommés sous le tableau. Page `/demos/notes/` (fr, en), encart Démos, entrée d'Avancement, liens croisés depuis Fil.
- Jumelle Symfony en ligne sur `notes-symfony.lingot.run` (port 8809, 384 Mo, 0,5 cœur, pièces jointes en mémoire 64 Mo) : `jumeaux/demo/Dockerfile.notes-symfony` et `start-notes-symfony.sh` reprennent l'import de `run.sh` sans Docker dans Docker ; `pg_stat_statements` est retiré du schéma, faute de superutilisateur. Jeu `demo/seed/notes-symfony` converti du jeu de la démo par `prepare-seeds.py` (mêmes comptes Alice et Bob, mêmes carnets). Essai local : connexion, carnets, création d'une note, pièce jointe.

## Atlas : cahier de la cinquième comparaison (17 décembre 2026)

- La vitrine des composants quitte la page Démos (demande du porteur du projet : elle n'y a rien à faire) ; elle reste liée depuis le catalogue `/components/`. La page annonce quatre démos.
- La comparaison « interface » ne porte donc pas sur la vitrine, qui n'est pas une application, mais sur **Atlas** (`docs/13-atlas-cahier-des-charges.md`) : un atlas public de pays et de villes dont l'intérêt est l'interface (tableau trié, filtré et paginé sur un million de villes, onglets, menu, dialogue, tiroir, accordéon, infobulle, liste de suggestions, notification, graphique SVG, thème), selon les motifs APG, avec amélioration progressive, axe-core sans violation grave, moins de 100 Kio par page et une CSP sans script en ligne. Même protocole que Notes : suite cachée, puis deux agents à l'aveugle partis du même commit.

## Atlas : les deux livraisons à l'aveugle et leur tour de correction (18 décembre 2026)

- Suite cachée `acceptance-atlas/` : 144 tests `all` et 8 `volume` ; le témoin `essais/atlas-temoin/` les passe et attrape 81 fautes glissées sur 81. Dix ambiguïtés relevées par son auteur, tranchées dans le cahier (`7397a0a`).
- Les deux agents sont partis du même commit, mais c'était `ce4fd47` (dernier commit poussé) : les worktrees partent de `origin/main`. Aucun n'avait donc les dix précisions ; égalité gardée. À l'avenir, pousser avant de lancer les agents.
- Lingot : environ 50 min (session coupée une fois, pause retirée), 1er passage 134/144 et 5/8, après un tour (9 min) 135/144 et 6/8. Symfony : 33 min, 1er passage 143/144 et 8/8, après un tour (2 min) 144/144 et 8/8.
- Manques de Lingot qui restent : pas de saut à la page N quand un filtre `q` est posé (ni `OFFSET` ni fonctions de fenêtre), durée du cookie de session non réglable (30 jours, le cahier veut un an), type MIME d'un fichier produit par une extension, erreur JSON d'un `download`, règle d'accès conditionnelle qui exclut sans avertir le visiteur anonyme, pas de session anonyme, tri décroissant qui inverse aussi l'identifiant à égalité, export CSV natif en `;` en français.

## Atlas : mesures comparées, page et mise en ligne (18 décembre 2026)

- Campagne `mesures/2026-12-18-atlas*` (19 scénarios, grand jeu d'un million de villes). Lingot lit 1,8 à 7 fois plus vite (ville 13 491 contre 2 315 req/s, p99 17,9 contre 63 ms), envoie les propositions plus vite (1 353 contre 775), démarre en 29 ms. Symfony gagne sur la justesse (144/144 contre 135), le temps d'écriture (33 contre 48 min), la recherche fréquente (`q=sa` 1 978 contre 12 req/s ; suggestion 4 208 contre 6), l'export, l'import, le disque, la mémoire au repos, le poids transmis (CSS de Lingot non compressée).
- Points invalides de Lingot : l'export à 16 et 64 connexions, refusé (429) par la limite de fréquence des modules d'extension, déclarés dans `site/compare/atlas.json`.
- Page `/demos/atlas/`, section Atlas sur la page Démos (« Cinq applications »), liens depuis Fil et Notes. En ligne : `atlas.lingot.run` (livraison Lingot servie par l'image des démos, port 8810) et `atlas-symfony.lingot.run` (jumelle, port 8811, base `atlas` dans le `db` partagé), chargées d'un jeu de 50 000 villes (`atlas()` de `demo/prepare-seeds.py`).
- Nouveaux manques à ranger dans la v0.1 : limite de fréquence des extensions active par défaut, feuille de style servie sans compression.

## Todo mesurée ; requête lente et fichiers texte compressés (19 décembre 2026)

- **Todo (#13).** La Todo du POC est mesurée avec l'outil commun (`mesures/comparer/demos/todo/`, emballages qui servent une copie des livraisons gelées). Résultats dans `mesures/2026-12-18-todo.md`. Lingot devant partout en lecture (×3,4 à ×12,6 à 64 connexions), import 18 s contre 24 s, disque 273 Mo contre 1 011 Mo, démarrage 38 ms contre 1,2 s ; Symfony devant en création à 1 et 16 connexions. **Écart** : une autre session d'agent a chargé la machine pendant les deux campagnes (A2 à 16 connexions faussé côté Lingot) ; une campagne sur une machine au repos est à refaire avant de publier la page.
- **#1.** Reproduit sur Atlas : quatre recherches lentes en parallèle et la page d'accueil tombait de 14 200 à 178 req/s. Première version (28e288f, échéance au temps écoulé, voie de quatre places) défaite par le contre-essai n° 71 (3 graves, 4 moyens). Version retenue : budget de processeur `[server] max_exec_ms` partagé par la requête, action comprise ; voie de 64 fils de priorité basse, lectures seulement (`docs/08-decisions.md`). Après : 1,6 ms de médiane sur l'accueil avec 16 recherches lentes en parallèle ; reproductions G1, G2, M1, M2 du testeur rejouées et corrigées.
- **#26.** Fichiers texte de `static/` et `public/` servis en gzip.
- **Trouvé en chemin.** Le premier critère de la voie lente (temps écoulé) se contaminait sous charge : les pages rapides y entraient et attendaient derrière les lentes. Le temps de processeur du fil ne dépend pas de la charge.
- **Second contre-essai (n° 72).** Deux graves nouveaux (salve de requêtes abandonnées qui tenait la voie 31 s ; ouverture du direct sur les fils du serveur), corrigés : annulation, part par client, attente bornée, `[server] max_action_ms`. Rejoué : 31 s → 2,2 s une fois puis 1 ms.
- **Troisième contre-essai (n° 73).** Ouverture du direct passée dans la voie lente (annulée, basse priorité), part par client attendue au lieu de refusée, réservoir sans file d'attente. Rejoué : autres routes à 1 ms sous 512 ouvertures (1,4 s avant).
- **Todo mesurée à nouveau (#13).** Campagne refaite sur une machine au repos (`mesures/2026-12-19-todo.md`) : lectures ×2,2 à ×13 à 64 connexions, mémoire 53 Mo contre 400 au repos ; créations plus rapides côté Symfony à 1 et 16 connexions (354 contre 242, 1 300 contre 730), égales à 64. Page `/demos/todo/` liée depuis les démos.

## Journal d'écriture en tête (#28, 19 décembre 2026)

- Reproduit sur une copie de la base Todo : 252 créations par seconde à 1 connexion, p95 12 à 18 ms. Une trace par phase met tout le temps dans le `fsync` de la validation redb (2,4 ms en médiane, pics à 86 ms) ; le corps de la transaction prend 60 µs. Un ajout séquentiel suivi d'un `fsync` coûte 0,56 ms sur le même disque.
- Journal d'écriture en tête dans `lingot-store` (`wal.rs`) : redb sans `fsync`, journal séquentiel synchronisé avant la réponse, point de reprise toutes les 5 s au plus, rejeu à l'ouverture. Format de données 6.
- Créations (même base de départ) : 1 connexion 252 → 980 req/s (p95 12,2 → 1,0 ms), 16 connexions 1 277 → 7 000, 64 connexions 5 618 → 10 775 req/s.
- Fausse piste écartée : le fichier double (+408 Mio) après environ 200 000 créations, avec ou sans journal ; c'est la croissance par paliers de redb.
- Quatre essais existants ajustés pour la règle changée (arrêt brutal simulé qui copie aussi le journal, fichier `.wal` dans le dossier, identifiant de journal neuf à chaque ouverture, valeur du format), inscrits dans `docs/08`.

## Contre-essai du journal d'écriture (#28, 20 décembre 2026)

- Rapport n° 75 (`essais/rapport-testeur-75.md`) : aucune écriture confirmée perdue sur 334 arrêts brutaux et pannes injectées, près de deux millions d'écritures vérifiées ; créations 962 req/s à 1 connexion contre 277, lectures inchangées.
- B1 corrigé : sur un volume plein, un serveur arrêté brutalement ne redémarrait plus (réparation de redb). Sous 64 Mio libres, le journal s'efface et les validations redeviennent durables ; reprise sur tmpfs de 16 et 64 Mio : redémarrage normal, aucune perte.
- Incident du 19 décembre : 16 Mio réservés d'un coup ne tenaient pas dans le tmpfs du site (502 quelques minutes) ; journal à 1 Mio et croissance à la demande (0d5e65d).
- Mesure officielle Todo : créations 909 / 5 380 / 8 812 req/s contre 354 / 1 300 / 1 270 pour Symfony ; M1 désormais mesuré sur un jeu réimporté.
- Ouvert : l'agent testeur s'est arrêté sans écrire son rapport (rédigé à partir de ses relevés) ; outil de comparaison à faire évoluer (réimport avant M1).

## Index comptés (#29, 20 décembre 2026)

- Cause mesurée : le tableau de bord de la Todo lisait une entrée d'index par tâche (125 ns d'itération, 225 ns de filtres) ; 1,8 ms sur le jeu importé, 18,6 ms après 37 000 créations.
- Index compté déduit (`lingot-store/src/counts.rs`) : une entrée par valeur distincte des colonnes lues, qui pèse son nombre de lignes ; tenu à l'écriture, recompté à l'import et par `lingot migrate`. Clé de groupe retrouvée par les `id` des tables extérieures.
- Mesure officielle P1 : 977 / 2 883 / 2 868 req/s (586 / 1 515 / 1 507 avant ; Symfony 295 / 737 / 719), médiane 0,92 ms à 1 connexion. Après 37 000 créations : 1,02 ms au lieu de 18,6.
- Trois essais adaptés à la règle changée (`reference.rs`, `cover_aggregate.rs`, `budget.rs`), inscrits dans `docs/08`. Nouvel essai d'équivalence `counted_aggregate.rs`.
- Ouvert : sommes rangées dans la valeur de l'entrée ; `let n = select count(*)` des actions.
- Contre-essai (rapport n° 76) : aucun grave, 62 640 comparaisons sans écart. Corrigé : plafond de quatre index comptés par table avec note de `lingot check` (M1), partage seulement entre demandes identiques (M2), index faux qui ne bloque plus les écritures et `lingot storage <app> recount` (M3), message de migration quand seuls les index diffèrent (m1), `storage verify` qui recompte les index comptés (m2).

## La mémoire se rend après un pic (#2, 21 décembre 2026)

- Deux causes mesurées sur Notes réimporté : le cache de redb (512 Mio, rempli par une seule recherche) et l'allocateur de la glibc (miettes par fil, jamais rendues). Cache par défaut ramené à 32 Mio, allocateur mimalloc compilé sans engagement d'avance (`.cargo/config.toml`).
- Notes, même binaire, 32 contre 512 Mio : 113 contre 721 Mo au repos, 184 contre 1 073 Mo après la charge ; lectures égales, écritures jusqu'à ×2,3 ; R5 plus lent (5,7 s au lieu de 3,1 s).
- `malloc_trim` écarté : il demande `unsafe`, interdit dans tout le dépôt.
- Suite, même jour : les campagnes complètes ont montré que 32 Mio coupaient de moitié le débit de la Todo au million de tâches (page d'une liste, mélange après 1,5 million de créations : −83 %). Coude mesuré à 128 Mio pour les lectures, 256 pour le mélange. Retour au défaut proportionnel (1/8 de la mémoire, 64 à 512 Mio) ; mimalloc reste. Arbre final, campagnes complètes : Notes 1,21 Go au plus haut contre 2,4 Go le 16 décembre ; Todo 799 Mo contre 659, gardés après la charge (cache de 512 Mio rempli par le mélange) ; débits d'avant #2 ou meilleurs.
- Leçon : un réglage par défaut se juge sur la campagne complète des deux grandes démos, pas sur la page d'accueil et dix secondes de Notes.

## Flux du direct : entrée de compte orpheline (#30, 21 décembre 2026)

- Course trouvée dans `Account::drop` (`lingot-web/src/live.rs`) : le récepteur du flux était lâché après le verrou, deux derniers flux fermés ensemble laissaient l'entrée du compte. Corrigé sans toucher au test instable.
- Essai unitaire nouveau : l'ancien code échoue 1 fois sur 3, le nouveau jamais (8 sur 8) ; `live_access` 12 sur 12.

## Contre-essai de #2 : mimalloc confirmé en campagne complète (21 décembre 2026)

- Le testeur trouvait la glibc 15 à 30 % plus légère sur des essais courts. Campagnes complètes du binaire d'avant #2 : Notes 3 155 Mo au plus haut contre 1 212 avec mimalloc (la recherche plein texte fait gonfler la glibc) ; Todo 20 à 25 % plus légère en lecture, 820 contre 799 Mo au plus haut. mimalloc reste.
- Grandes images : une PNG de 36 Mo faisait échouer le réducteur (réserve de 32 Mio de mimalloc) ; réserve à 0, essai qui génère l'image.
- `LINGOT_CACHE_MB` validé au démarrage, défaut calé sur le groupe de contrôle ; pages de comparaison corrigées (part du cache, 273 Mo).
- Leçon : départager deux allocateurs sur la campagne complète, pas sur des scénarios choisis.

## Recherche fréquente : résultats de vues repris (#27, 21 décembre 2026)

- Cause mesurée sur Atlas : le compte des 187 642 villes qui contiennent « sa » relisait le million de lignes (213 ms), la suggestion triait 138 815 villes (200 ms). `contains` faisait trois ou quatre allocations par ligne : supprimées (153 ms).
- Résultats de vues repris tant qu'aucune validation n'a écrit un arbre lu : rang de validation dans le stockage, lecteur qui relève les arbres, drapeaux horloge/extension et appelant. Q2 4,4 → 1 554 req/s (Symfony 977), S1 2,9 → 3 925, R1 de Notes ×5,5 ; A/B sans recul sur les pages et écritures.
- Essais : `view_results.rs` (création, modification, suppression, autre table, horloge ; échoue si les rangs n'avancent plus), `result_flags.rs` (échoue si une règle ne marque plus l'appelant).
- Ouvert : le premier appel d'un terme fréquent reste à 153 ms (compte) et 200 ms (suggestion) ; issue de suite.
- Contre-essai (rapport n° 77) : aucun grave ; corrigés la clé hors de la place du cache (M1), le budget partagé d'une page non rejoué à la reprise (M2), les rangs avancés après le journal (m1). Deux essais de plus dans `view_results.rs`.
- Campagne Atlas officielle refaite pour Lingot seul (binaire d0ba487, 21 décembre) face à la campagne Symfony du 18 : toutes les lectures de 3,3 à 10 fois le débit de Symfony à 64 connexions, Q2 de 12 à 8 138 req/s, S1 de 6 à 20 550. Moins bien : mémoire sous charge 720 Mo (cache de stockage plein) contre 393 le 18 et 559 pour Symfony, p99 d'une proposition 92 ms contre 79, premier appel d'un terme 1,4 à 3,4 s (#32). E1 à 16 et 64 toujours refusé (#25). `site/compare.py` accepte `mesures_lingot` pour une campagne de Lingot refaite seule.
- Issue #25 : la file pleine d'un appelant d'extension répond `extension_queue_full` et nomme `caller_waiting` ; le refus de débit ne nomme plus que `budgets_per_minute`. Cause d'Atlas reproduite à 64 clients k6 (un seul appelant anonyme, file de 16) ; réglages relevés : 500/500 exports, 11/s.
- Issue #6 : `[auth] session_days` (1 à 400, 30 par défaut) règle la session et son cookie ; vérifié par `check`, listé par `access`, trois essais.
- Issue #9 : `sort (...)` départage par `id` croissant dans les deux sens ; index déduit `c~desc` ; migration des index pour les bases existantes ; essai `sort_ties.rs`.
- Contre-essai #25 (rapport n° 78) : aucun grave ni majeur ; corrigés le `Retry-After` d'un formulaire refusé par la file (m1), la ligne de `lingot dev` qui nomme le réglage (m2), la file décrite par `lingot access` (m3).
- Issue #8 : `as csv` écrit RFC 4180 (`,`, point) dans toutes les langues ; `as csv local` garde la forme de la langue (Excel). Démo Fil passée à `local`.
- Issue #10 : `check` note un `load … or …` dont toutes les vues ont une règle conditionnelle (aucun anonyme admis), avec la correction.
- Contre-essai #6/#9 (rapport n° 79) : 1 majeur (clé de l'ordre écrit départagée autrement que l'ordre par défaut) et 3 mineurs corrigés ; `session_days` borné à 400 jours (plafond des navigateurs) ; curseurs liés à l'empreinte des index.
- Essai fragile sous charge : `login_limit::a_full_hash_queue_makes_a_visitor_wait` a échoué une fois dans la suite complète et une fois sur trois relances chargées (9 refus sur 166, seuil 5 %), puis 5/5 machine au calme ; `upgrade_56` une fois « Text file busy ». Aucun lien avec le lot (connexion et mise à niveau non touchées). À suivre.
- Contre-essai #8/#10 (rapport n° 80) : 2 majeurs corrigés (correction de la note #10 qui ne compilait pas ; nombres signés plus neutralisés dans le CSV), 4 mineurs corrigés, 2 gardés et documentés.
- Contre-essai #7 (rapport n° 81) : M1 corrigé (code d'un `check` jamais renommé), m1 `internal`, m2 `why` retiré des refus, m4, m5 (jeu de caractères, TSV, NDJSON, vnd.ms-excel) ; m3, m6 gardés.
- Issue #5 : `session.visitor` (HMAC du cookie de navigateur), colonne `text default session.visitor` gardée (E0305), règle qui le lit jugée pour tout appelant, cookie posé dès la première page, cache des résultats et curseurs par navigateur, refus en page `cache` (E0523).
- Rapport n° 82 (contre-essai de #5) : 4 majeurs et 5 mineurs corrigés (cookie signé, API sans navigateur, fils bloquants, corrections d'E0305/E0205/E0212, note #10, `lingot access`, déconnexion). m3 documenté.
- Issue #4 : `page n numbered k` (paramètre implicite `page`, saut borné à 100 000 lignes, curseur indépendant du numéro, liens du `paginator` sans `page`, coût dans `lingot explain`).
- Rapport n° 83 (contre-essai de #4 et des corrections de #5) : 5 majeurs et 9 mineurs corrigés (cookie neuf à la connexion contre la fixation, Basic, `lingot access`, `page =>` réservé au paramètre de requête `page`, E0607, `:page` dans un `check`, erreurs de l'API, `lingot.read`, `explain`, MCP). Issue #35 : code `no_browser`.
- Issue #34 : la note d'un `or` fermé vaut aussi pour `download … or` et `expose view … or`.
- Issue #11 : `policy … else not_found` (refus en 404).
- Issue #11 : nom de fichier gardé jusqu'à 1 024 caractères ; l'export raccourcit à 255 octets.
- Issue #11 : champ de formulaire inconnu ignoré (l'API le refuse toujours).
- Issue #11 : `contains_all(texte, mots)` ; `limit` vide gardé comme absent (décision).
- Issue #11 : un corps relevé ne prend une place d'envoi qu'au-delà de 64 Kio.
- Issue #11 : `patch` et paramètres `= absent` (modification partielle) ; #11 complète.
- Issue #12 : origine d'effet lue dans l'environnement (`{origin:NOM}`), reprises constantes (`retry n every interval`).
- Rapport n° 84 : 4 majeurs et 14 mineurs corrigés (absent par formulaire, upsert, planification ; recherche sur texte joint ; notes et messages).
- Issue #12 : page fusionnée (« les messages de ceux que je suis » paginés par jointure, sans fil écrit à la publication). Grand jeu de Fil : publication à 64 connexions p50 53 → 16 ms, compte aux 50 000 abonnés sans aucun lot (3 à 10 s de diffusion avant), fil de 3 000 comptes suivis en ~6 ms.
- Issue #36 : l'essai `a_full_hash_queue_makes_a_visitor_wait` ne compte plus les refus de la file après l'attente d'une seconde (attendus sur une machine chargée) ; il garde le défaut visé, un refus immédiat d'un client dans ses places. 20/20.
- Issue #32 (moitié suggestion) : `starts_with` sous un tri servi par un autre index pose une présélection par préfixe ; `0 - x` se lit `x desc`. Suggestion `sa` d'Atlas, premier appel 417 → 1,9 ms, réponses identiques sur 48 préfixes. Le compte de `q=sa` reste à faire.
- Suite de #3 : un segment du chemin illisible (`/cities/0`) répond 404 sur une page ou un `download`, avec la page introuvable de l'application ; l'API garde 400.
- Suite de #3 : la borne de `numbered k` suit `[server] max_rows_read` (200 000 par défaut, jamais moins de 100 000).
- Notes par un agent neuf (#3) : 1re passe de la suite cachée 144/155 et slow 3/3 ; tour de correction (15 min) ; 2e passe 149/155 et slow 3/3 (Symfony 153/155 et 2/3). Défaut de la suite corrigé (F9-03/04/06 refusaient la redirection après un envoi refusé, que le cahier admet).
- Retours de l'agent : correctif E0305 avec `else not_found` qui ne compilait pas, texte calculé d'une action borné par la plus grande colonne `text` (1 Mio au moins), `limit=` vide à l'API en 400, `trim` documenté dans MCP. Issues #40 (404/403 dans une même règle) et #41.
- C2-01 : deux modifications simultanées rendaient le même numéro de version, parce que la vue d'un `returns` était lue après la validation d'un lot. Elle l'est maintenant dans la transaction de l'action (essai `returns_in_tx`).
- Issue #41 : `contains_all` présélectionné par trigrammes, et une liste bornée par une égalité reprend l'index d'une recherche globale sans en créer.
- Notes v01, même application avec le binaire corrigé f85808a : 151/155 et slow 3/3 (C2-01 et F10-03 passent). Agent Atlas neuf lancé avec ce binaire (#3).
- Issue #40 : `<garde> else not_found and <suite>` (404 au non-membre, 403 au membre sans le rôle). `word_count(text)` pour « au plus 5 mots » (F8-04 de Notes).
- Atlas par un agent neuf (#3), binaire f85808a : livré en 38 min. 1re passe de la suite cachée : 137/144 et grand jeu 6/8. Tour de correction de 4 min 30. 2e passe : 142/144 et 7/8 (v01 : 141/144 et 6/8 ; Symfony : 144/144 et 8/8). Restent :
  - F2-14 (`page=0` en 400) et F2-16 (`page=999999` en 400), traités côté Lingot ci-dessous ;
  - V1-03 (API avec `q` au-delà de la page 1 : pas d'`offset` dans `array(...)`).
- `{{number x}}` : les deux agents neufs d'Atlas avaient écrit leur propre groupement par milliers, avec une espace ordinaire (F1-05, F2-03, F3-01, K6-01 en 1re passe). Le correctif d'E0204 cite toutes les fonctions.
- Pagination : un numéro inférieur à 1 ou un tri inconnu suit le `else` du paramètre de la page (E0510 admet `sort text = null`). Au-delà de `numbered k`, la page est vide si la liste finit avant.
- #39 (partie `array`) : `array(select ... limit <expr> max n offset <expr>)`, pour un contrat d'API `{count, page, rows}` (V1-03 d'Atlas). `offset` exige un ordre servi par un index ; il reste refusé hors d'un `array`.
- #39 fermée : `login_page` exigée seulement avec des comptes (page `authenticated`, vue ou action de l'auteur refusée à l'anonyme) ou quand `lingot.toml` la nomme.
- `404.html` sans page de connexion : mise en page de la première page qui en a une. Cookie de visiteur documenté (`session_days`). Atlas v03, agent neuf sur 72f58cc : 1re passe 142/144 et 7/8.
- Fonction d'extension dans le `check` d'une vue (un appel par lecture). Issue #42 ouverte (écritures sous charge, relevé de Notes v0.2).
- #42 : index de trigrammes versé par tranche, insertion en un passage dans les listes encodées. Modifications réalistes sur la base de Notes (1 M notes) : 123 → 222 écr./s, arrêts 7,7 s → 0,4–0,7 s ; créations 2,5× plus rapides. Reste la validation avec `fsync` d'un versement (~18 Mo de listes).
- `replace`, `substring`, `split_part`, `strpos` (sémantique de PostgreSQL, en caractères).
- `[server] max_view_rows` : `limit` et `page ... max` relevables de 1 000 à 100 000 lignes, la correction d'E0402 écrit la clé (retours de Notes v0.2 et d'Atlas v0.3).
- Page fusionnée : la présélection par trigrammes annoncée par `explain` s'applique enfin. Mot absent dans un carnet de 200 000 notes (grand jeu de Notes) : ~900 ms → 0,3 ms.
- Filtre facultatif `(:p is null or x.col = :p)` servi par un index quand `:p` est donné (variante compilée de la vue, deux filtres au plus, tris compris). Retour d'Atlas v0.3.
- #38 : `download ... as json`, `max n` (coupe déclarée), `as csv plain` (sans BOM), `sort => :sort` dans un export.
- Note « reads `T` without `P` » : appartenance écrite par jointure, règle dont le prédicat garde la ligne lue et égalités de proche en proche reconnues ; la note restante donne l'égalité à écrire. Notes v0.2 : 7 notes → 1, v0.1 : 9 → 1 ; aucune autre application ne change.
- E0409 : une ingestion `json_each` peut joindre la ligne que la règle de l'action prouve (`n.id = :note_id` sous `can_edit_note(:note_id)`) ; Notes v0.1 (gelée) garde un `unscoped (notes)` devenu superflu, refusé par E0305.
- Ordre d'un `array` choisi par `?sort=` : une vue `returns one` à un seul `array(...)` prend `sort (...)` (retours d'Atlas v0.3 : plus de table de 4 M de positions).
- `load ... when (...) or ...` : une page choisit sa vue par ses paramètres (retours d'Atlas v0.3).
- Décimal en nombre JSON écrit à la lettre (#37) ; `|| ''` pour une chaîne.
- #31 : cache de stockage rendu après 5 min sans requête (Atlas 314 → 35 Mo) ; redb 5.0.1 copié dans vendor/redb avec deux méthodes.
  Note : `poc/demo/Dockerfile.lingot` (gelé) ne copie pas `vendor/` ; reconstruire l'image du POC depuis main demande d'y ajouter `COPY vendor vendor`.
- Test instable relevé le 29 décembre : `batches_guard::two_jobs_that_feed_each_other_end_with_the_rows_of_their_start` (ligne 350, 1 travail en file au lieu de 2), environ 1 fois sur 5 sous charge ; il échouait déjà avant #31. Défaut de l'essai : sous charge, `l2i` finit dans son action et n'inscrit pas de travail ; l'essai accepte maintenant un ou deux travaux, et les totaux vérifient toujours ce que `l2i` a copié.
- #17 : recette `deploiement` (conteneur) vérifiée sur examples/notes ; `/_lingot/health` répond 503 `storage_closed` ou `storage_broken`.
- #15 : essais déclarés en Lingot (`test "..." as begin as ...; do ...; see ...; get ...; end;`), vérifiés par `lingot check` (E1001) et joués par `lingot test <app> [<nom>] [--json]`, chacun sur une base neuve effacée ensuite. Le cœur de `dev_try` est partagé (`App::try_pairs`). Recette MCP `essais` (75 ressources), section de `docs/02`, « tests écrits en Lingot » retiré de la liste « Hors v0 » (décision du porteur du projet, 29 décembre). Hors essai pour l'instant : fichier envoyé, lots suivants d'un `in batches` (l'horloge se règle par `at`, ajouté le même jour).
- Notes v0.3 (agent neuf, binaire 34804e2) fusionnée : 151/155 puis 152/155 après un tour de correction, 3/3 sur la suite lente. Ce sont les mêmes trois échecs que v0.2 (corps sans `body` accepté, `PATCH {}` accepté, 403 au lieu de 404 sur une version absente) : la documentation MCP ne mène pas à ces formes, à reprendre dans les recettes `api` et `api-contrat`. La grande base de l'agent est mise de côté dans `essais/notes-v03-grand` pour mesurer #41.
  Recette `api` complétée le même jour par ces trois refus (clé exigée sans défaut, `check ... is not absent` contre `PATCH {}`, `else not_found`), plafond 2 550 octets.
- Corps d'une requête : un paramètre `text` passé par un `let` puis écrit dans une colonne `max_bytes` ouvre le corps (borne de 65 536 octets du `let`). Retour de Notes v0.3 (413 sur 20 000 « é » d'un formulaire). Essai : `text_limit.rs`.
- #16 : documentation MCP en anglais par `lingot mcp --lang en` : cœur, 8 références, 63 recettes, 113 fiches d'erreur, index et fiches de composants (aussi par `ui_component`), commentaires de l'exemple. Essai de fidélité `tests/english.rs`, qui compare blocs de code, plafonds et ponctuation. Défaut trouvé en lançant le binaire : `--lang` était retiré par le découpage des arguments, d'où l'essai de bout en bout `tests/mcp_lang.rs`.
- Notes v0.4 (agent neuf, binaire 7c291f4, #3) fusionnée. Livrée en 29 min avec environ 140 Ko de documentation MCP lue et 22 `lingot check`. Suite cachée : 151/155 en 1re passe, 153/155 après un tour de correction de 10 min (v0.3 : 152), 3/3 sur la suite lente. Restent F4-02 (longueurs, non reproduit par l'agent) et F5-02 (version ancienne).
  Manques relevés par l'agent et suites données :
  - corps élargi par un `let`, déjà corrigé par 21e21aa ;
  - `limit => 50` littéral : la correction d'E0212 écrit maintenant `limit int = 50` ;
  - `expose ... when` : #43 ;
  - retrait limité aux blancs ASCII et test « lettres Unicode » : faits par un module d'extension, à reconsidérer.
- Défaut d'essai daté du 30 décembre 2026 : `rapport_67.rs` attendait encore qu'un paramètre passé par un `let` n'ouvre pas le corps (65 536 octets pour `put_let`). 21e21aa a changé cette règle le 29 décembre, mais seul `text_limit.rs` avait été relancé. L'attente devient 65 536 + 3 × 65 536, la borne d'un `let` comptée en encodage en pourcent, comme pour une colonne.
- #43 : `expose view a when (...) or b` choisit la vue d'une route d'API par ses paramètres, avec le même code de vérification que `load ... when` (`whens_of`). Essai `expose_when.rs` : six chaînes de requête et les refus E0607. La fiche E0607 (plafond 1 200) et la recette `api` (2 650) disent maintenant `when`.
- `trim_ascii(t)` et `only_alnum(t, autres)` : les cinq agents de Notes avaient chacun écrit un module WebAssembly pour ces deux règles du cahier. Essai `trim_ascii_alnum.rs` : mots-clés en cinq écritures, six refus, espace insécable gardée en bord de texte.
- #31, re-mesure de la Todo au million de tâches (binaire 3e8b61e, `mesures/2026-12-29-todo-lingot.json`) : aucun recul de débit au-delà du bruit, et de +86 à +141 % à 64 connexions sur la page d'une liste, la liste filtrée et la lecture d'une liste par l'API. Mémoire : 126 Mo après 6 minutes de repos, contre 798 Mo gardés le 21 décembre. Le premier relevé était faux par ma faute : une requête de contrôle à `/_lingot/monitor` avait relancé le compte du repos. Le défaut est réel en production (sonde de santé, tableau de bord) : la supervision et les requêtes sans route ne comptent plus comme activité. L'outil de campagne gagne `--repos`.
- #31, Notes au million de notes (binaire a256fea, `mesures/2026-12-30-notes-lingot.json`, trois scénarios à 64 connexions) : 776 Mo au plus haut, **217 Mo après 6 minutes de repos** (1 088 Mo gardés le 21 décembre). Débit : page du grand carnet 7 723 req/s (7 341), recherche d'un mot fréquent par l'API 9 216 (1 969), modification 3 629 (3 668). #31 fermée.
- Réservations v0.1, agent neuf sur le binaire candidat a256fea (#3) : 310/312 au premier passage, suite lente 1/1. Deux manques signalés et corrigés : `chr(n)` (une chaîne littérale n'a pas d'échappement, aucun texte calculé ne pouvait contenir de saut de ligne ; ses e-mails tenaient sur une ligne) et les limites `signups_per_minute` et `login_attempts_per_minute`, relevables jusqu'à 100 000 au lieu d'un mur à 1 000. `errors.rs::signup_limit_is_checked` suit la nouvelle borne (changement de règle délibéré).
- Réservations v0.1 fusionnée (`jumeaux/reservations-lingot-v01/`) : **312/312 et 1/1** après un tour de correction de 2 min 30 (F10 : erreur de recherche affichée dans la page ; F11 : 404 pour une réservation inconnue côté personnel). Symfony : 311/312. 674 lignes de `.lingot`, 424 de gabarits, 2 `unscoped` (mot de passe oublié).
- Fil v0.1, agent neuf sur la candidate a256fea : 161/163 au premier passage, suite lente 11/11. Ses retours : `"{origin:MAIL}"` seul ajoutait une barre (son `run.sh` découpait `MAIL_URL`), corrigé ; `[effects] timeout_seconds` existait mais aucune ressource MCP ne le nommait, la recette `effets` le dit. La limite de 1 000 était déjà relevée (6d63c0c, après la candidate).
- `sitemap <vue>` (demande du site zockerfux, point 1 de 5) : les pages à paramètre au sitemap, d'après une vue publique lue à chaque demande. Nouveau code E0525. Essai `sitemap_view.rs`.
- `{{markdown x editorial}}` (site zockerfux, point 2 de 5) : liens suivis, images de même origine (figure, légende, `loading="lazy"`), tableaux simples pour le texte d'une rédaction. Le Markdown visiteur ne change pas.
- Le `canonical` dès `[seo] origin`, même pour une seule langue (site zockerfux, point 5 de 5) ; un `canonical` écrit à la main est refusé (E0501).
- `og:image` et `twitter:image` tirés d'un fichier du site, écrit en dur ou par valeur, rendus absolus sur `[seo] origin` (site zockerfux, point 4 de 5). Avec les points 2 et 3 (Markdown éditorial) et 5 (`canonical`), la demande SEO principale est livrée.
- Retour de zockerfux : le `canonical` d'une liste `numbered` garde `?page=N` au-delà de 1.
- `lingot serve --host=<adresse>` (#44) ; une option inconnue de `serve` est refusée.
- `x.next_page` et `x.prev_page` d'une liste `numbered` (#44) ; le champ piège d'un formulaire public dans la recette `debit`.
- `{{#jsonld}}` : les données structurées dans le gabarit, valeurs échappées pour une chaîne JSON dans un script (#44, dernier point).
- Fil v0.1 rejoué par un agent neuf sur la candidate a256fea : 163/163 et 11/11 lents à la suite cachée après un tour de correction (curseur des listes publiques indépendant de la session) ; fusionné dans `jumeaux/fil-lingot-v01/` (#3).
- Version du langage (#14) : `lingot = "0.1"` en tête de `lingot.toml` (0.1 sans la clé), `lingot version`, `lingot upgrade <app> [--dry-run]` ; règle des changements cassants à partir de la v0.2. Ménage : 65 Gio d'essais anciens et 102 binaires figés non cités supprimés ; Comparaisons Django, Next.js et Go ouvertes (#45).
- Todo v0.1 par un agent neuf sur la candidate a256fea : 95/95 et 4/4 en volume au premier passage, en 10 minutes et 548 lignes (Symfony 80/95) ; fusionné dans `jumeaux/todo-lingot-v01/` (#3). Restent Notes et Atlas sur la candidate.
- E0403 (tri d'une vue paginée non servi par un index) : la correction proposée donne la page fusionnée (joindre la table à paginer à celle qui borne le lecteur) et renvoie à la recette `fil`, au lieu de pousser vers `limit n` qui trie en mémoire (retour de l'agent Todo v0.1).
- Site : page et menu Références (zockerfux.de, premier site en production) ; les avertissements « pas en production » deviennent « le langage changera encore avant la v1 ».
- Notes v0.5 par un agent neuf sur la candidate a256fea : 152/155 et 3/3 au premier passage, **153/155 et 3/3** après un tour (Symfony 153/155 et 2/3) ; fusionné dans `jumeaux/notes-lingot-v05/` (#3). Restent F4-02 (une création par l'API sans `body` est acceptée, le défaut du paramètre la rend facultative) et F5-02 (restaurer une version inexistante répond 403 au lecteur avant de dire 404) : l'agent, qui n'a que le nom des essais, a corrigé autre chose. Reste Atlas.
- Documentation des formulaires (retour de Notes v0.5) : un champ inconnu est ignoré, un champ répété compte par sa dernière valeur, la `policy` juge la valeur reçue. Comportement inchangé.
- #42 re-mesurée sur `notes-lingot-v02` (binaire a256fea, 64 connexions, 1 M de notes) : p99 de 62 à 65 ms sur W2 (une note par client), mais 0,7 à 1,05 s et environ 210 à 220 modifications par seconde quand elles visent des notes éparses. La variété des textes n'y est pour rien ; reste à départager pages réécrites et versement de l'index. L'issue reste ouverte (v0.2).
- Atlas v0.4 par un agent neuf sur la candidate a256fea : **144/144 et 8/8 au premier passage**, en 25 minutes (Symfony 144/144 et 8/8) ; fusionné dans `jumeaux/atlas-lingot-v04/`. **Le critère de parité de la v0.1 est tenu (#3)** : sur une même candidate, un agent neuf atteint au moins le score de Symfony sur chacune des cinq démos (Réservations 312/312 + 1/1, Fil 163/163 + 11/11, Notes 153/155 + 3/3, Todo 95/95 + 4/4, Atlas 144/144 + 8/8). Retours d'Atlas à traiter en v0.2 : l'enveloppe `{count, page, rows}` n'emploie pas l'index de trigrammes ; mémoire des réponses de `a when … or b` non documentée ; première recherche d'un terme sur un million de villes jusqu'à 1,4 s ; module client absent des 404 ; choix clair ou sombre par le visiteur absent de `[ui]`.
- #42, cause trouvée et corrigée pour les débits réalistes : l'index de trigrammes a deux niveaux de listes. Modifications éparses sur un million de notes, p99 de 315 à 31 ms à 50 par seconde, disque écrit divisé par cinq. Format de données 7. Reste le point de reprise, qui domine à partir de 150 par seconde.
- #42, second volet : un fil écrit d'avance les pages que le point de reprise écrivait d'un coup. p99 des modifications éparses de 1,38 s à 174 et 430 ms à 400 par seconde ; 19 202 écritures confirmées relues après huit `kill -9`, aucune perdue. Les arrêts à saturation restent.
- #46 : un `or` de vues reprend ses résultats quelle que soit la vue qui répond ; places d'export réglables (`max_exports`, `max_exports_per_client`).
- #46, suite : index de trigrammes dans les sous-requêtes d'une vue d'une ligne ; petite liste lue entière quand le texte est fréquent ailleurs ; `themes = "aura-light aura-dark"` ; modules sur les pages d'erreur. Rôles APG et import sans `id` : refusés par décision.
- #45, Todo en Django : un agent neuf livre en 20 min, 95/95 et 4/4 au premier passage, une fois corrigé un défaut de la suite (adresses accentuées). Le même défaut avait coûté 14 essais à Symfony au POC : pages corrigées. Première campagne de mesures écartée : la machine était occupée par d'autres travaux (100 % au lancement de Django) ; à refaire au calme.
- Notes en Django, agent neuf à l'aveugle (#45) : environ 30 min de travail effectif, 204 641 tokens, 33 appels d'outils ; 2 519 lignes écrites, 14 paquets Python. Suite cachée : 154 sur 155 et 3 sur 3 au premier passage ; l'échec F5-02 est un défaut de l'essai (décision du 1er janvier 2027), donc 155 sur 155 sans tour de correction. Outil de mesure : paquets Python comptés dans `site-packages`, types Python, Go et TypeScript. Fusionnée dans `jumeaux/notes-django/`.
- Six campagnes Todo et Notes (Lingot, Django, Symfony) au calme, valides, aucun tir perturbé : `mesures/2027-01-01-*.json`. Page `/demos/stacks/` (#45). Lingot est derrière sur l'import de Notes (179 s, Django 30), le disque (2,7 Go, Django 0,9), le p99 des créations (155 ms, Symfony 73) et la mémoire sous charge (883 Mo, Django 670). Outil : connexion fermée réemployée après les sessions, corrigé. Observé, non expliqué : `free(): corrupted unsorted chunks` dans le journal de Notes Django, sans doute à l'arrêt.
- Todo en Next.js, agent neuf à l'aveugle (#45) : 23 min, 185 864 tokens, 36 appels d'outils ; 1 958 lignes écrites, 40 paquets npm (532 Mo installés). Suite cachée : 95 sur 95 et 4 sur 4 sans tour de correction, une fois corrigé un défaut des suites (`action:identifiant` pris pour un jeton secret ; les essais de droits n'éprouvaient rien sur cette forme). Fusionnée dans `jumeaux/todo-nextjs/`. L'agent a choisi le Pages Router sans script client, mesuré 2,3 fois plus rapide que l'App Router.
- #47 : `lingot import` de Notes de 143 à 56 s (trigrammes sur quatre fils, écriture en série, compactage léger, références en mémoire) ; `contains` et `contains_all` indexés sur des colonnes jointes (`a || ' ' || b`), ce qui retire la copie en minuscules : base de 2,78 à 2,16 Go.
