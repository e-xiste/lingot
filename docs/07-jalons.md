# Jalons

Dix jalons, dans cet ordre. Chacun se termine par son critère de sortie, un tag `jalon-N` et une entrée au journal de bord. Les tests s'écrivent avant le framework, et le framework avant sa documentation.

| N° | Jalon | Contenu | Critère de sortie |
|---|---|---|---|
| 0 | Socle | Dépôt, espace de travail Cargo, crates vides, scripts `fmt`, `clippy`, `test`. Versions des dépendances vérifiées et consignées. `docs/journal-de-bord.md` créé | `cargo test` passe sur l'espace de travail vide ; `docs/08-decisions.md` liste chaque dépendance retenue |
| 1 | Suite d'acceptation | Générateur de données, tests F1 à F10 et S1 à S8, scénarios de charge, selon `docs/05-tests-et-mesures.md` | Le générateur produit deux fois le même jeu ; la suite s'exécute contre une cible absente et rend un rapport JSON bien formé ; tag `suite-gelee` |
| 2 | Syntaxe | Analyse des `.lingot` et des gabarits, AST avec positions, erreurs E01xx | `reference/todo/` s'analyse sans erreur ; un test par construction du langage ; un test par erreur E01xx avec sa correction |
| 3 | Vérification | Noms, types, règles d'accès, formulaires, déduction des index, plans, erreurs E02xx à E06xx, `lingot check` et `lingot access` | `lingot check reference/todo` rend zéro erreur ; pour chaque code d'erreur, une source fautive minimale le déclenche ; `lingot check` prend moins de 100 ms sur la référence |
| 4 | Stockage | Encodage des lignes et des clés, tables, index, contraintes, cascade, journal, `lingot import` | Tests de propriété sur l'ordre des clés encodées ; le petit jeu s'importe et se relit à l'identique ; un arrêt brutal pendant une écriture ne laisse aucun index incohérent |
| 5 | Vues | Interprétation des plans, pagination par curseur, agrégats, `array`, `lingot explain` | Chaque vue de la référence rend le résultat attendu sur le petit jeu, comparé à un calcul naïf en mémoire ; aucune vue ne parcourt une table entière |
| 6 | Actions | Transactions, `check`, `let`, `insert ... select`, `on conflict`, règles évaluées dans la transaction, actions `auth_*` | Chaque action de la référence a un test de réussite, un test par code d'erreur et un test de refus d'accès ; une action en échec n'écrit rien |
| 7 | Web | Serveur hyper, routeur, sessions, CSRF, rendu des gabarits, formulaires, passerelle JSON, en-têtes, `lingot dev` et `lingot serve` | `lingot serve reference/todo` passe 100 % de la suite fonctionnelle et de la suite de sécurité sur une base vide |
| 8 | Volume et mesures | Import du jeu complet, scénarios de charge, relevés | Le jeu complet s'importe ; tous les relevés de `docs/05-tests-et-mesures.md` sont consignés ; aucun scénario ne dépasse 0,1 % d'erreurs |
| 9 | Documentation MCP | Application d'exemple, ressources, outils, journal d'usage, épreuve à blanc | Les cinq critères de `docs/06-mcp.md` |

## Précisions

**Jalon 1.** Tu écris la suite sans application pour la valider. Au jalon 7, quand un test échoue, cherche d'abord le défaut dans le framework. Si le test contredit le cahier des charges, corrige le test et consigne-le. Si le cahier des charges est ambigu, tranche, corrige les deux et consigne-le.

**Jalon 3.** C'est le cœur du projet. Le temps passé sur la qualité des messages d'erreur et de leur correction proposée n'est pas perdu : c'est ce que l'agent du POC lira le plus.

**Jalon 5.** Le calcul naïf de comparaison charge les tables en mémoire et applique la requête sans index. Il ne sert qu'aux tests.

**Jalon 8.** Aucun seuil de performance n'est fixé pour le v0 seul : les seuils du POC comparent deux livraisons. Si une vue de la référence dépasse 50 ms au 99e centile à une connexion, cherche pourquoi et consigne la cause avant d'optimiser.

## Après le jalon 9

Arrête-toi et rends compte dans le journal de bord : état de chaque critère, mesures, écarts à la spécification, défauts connus, et ce que tu changerais dans le langage après l'avoir implémenté. Ne commence pas les vues maintenues ni la génération de Rust.
