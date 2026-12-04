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
