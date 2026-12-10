# Lingot : consignes pour l'agent de développement

Tu développes **Lingot v0**, le premier jet d'un framework web fullstack dont la source est écrite par des IA et compilée vers un seul binaire Rust. Ce fichier dit quoi lire, dans quel ordre travailler et quelles règles tenir.

## La boussole

Toute décision se confronte à l'objectif du porteur du projet, mot pour mot :

> Fournir aux agents IA un framework qui leur est dédié, épuré des facilitateurs construits pour les humains au détriment de la rapidité et du coût de développement et des performances de l'application. Néanmoins, on doit pouvoir construire n'importe quelle application web avec Lingot.

Avant de trancher (une règle, une syntaxe, un refus, une dépendance, un budget, un composant), réponds à quatre questions :

1. **Rapidité de développement.** L'agent qui écrit une application va-t-il plus vite : moins à lire, moins à écrire, erreur trouvée plus tôt ?
2. **Coût de développement.** Moins de tokens, moins d'allers-retours, moins de travail refait ?
3. **Performance de l'application.** Plus rapide et plus légère pour ses utilisateurs ?
4. **Capacité.** Peut-on toujours construire n'importe quelle application ? Un agent reste-t-il bloqué quelque part ?

Si la décision retire un confort fait pour un humain, elle va dans le bon sens. Si elle retire une capacité, ou si elle sert la pureté plus que ces quatre points, elle ne se prend pas seul : expose le coût et la voie de sortie au porteur du projet.

Chaque entrée nouvelle de `docs/08-decisions.md` porte un paragraphe **« Face à l'objectif. »** qui répond à ces questions en quelques lignes, y compris quand la réponse est défavorable. `python3 scripts/check-decisions.py` le vérifie, et le commit est refusé sans lui.

## Ta mission

Livrer un binaire `lingot` capable de vérifier et de servir l'application de référence `reference/todo/`, jusqu'à ce qu'elle passe la suite d'acceptation décrite dans `docs/05-tests-et-mesures.md`. Ensuite, livrer le serveur MCP qui documente Lingot pour un autre agent.

Ce travail prépare un POC : deux agents Claude Opus 5.5 recevront le même cahier des charges (`docs/04-todo-cahier-des-charges.md`). L'un écrira l'application en Lingot avec ta documentation MCP pour seule source, l'autre sur une pile classique. On comparera temps de développement, qualité et performance.

## Ordre de lecture

1. `docs/01-vision.md` : la thèse et les principes. Dix minutes, mais ils tranchent les cas ambigus.
2. `docs/02-langage-v0.md` : la spécification du langage. C'est le contrat principal.
3. `reference/todo/` : la Todo écrite en Lingot. C'est la spécification par l'exemple et ta cible.
4. `docs/03-architecture-v0.md` : les crates, le stockage, l'exécution, le serveur.
5. `docs/04-todo-cahier-des-charges.md` et `docs/05-tests-et-mesures.md` : ce que l'application doit faire et comment elle est jugée.
6. `docs/07-jalons.md` : l'ordre de construction et les critères de sortie.
7. `docs/06-mcp.md` : à lire au jalon 9.
8. `docs/08-decisions.md` : les décisions prises et le journal que tu dois tenir.

## Ordre de travail

Suis les jalons de `docs/07-jalons.md` dans l'ordre. Ne commence pas un jalon tant que le critère de sortie du précédent n'est pas atteint. La suite d'acceptation s'écrit au jalon 1, avant le framework, puis elle est gelée.

## Règles

**Périmètre**

- N'implémente que ce que `docs/02-langage-v0.md` décrit. La liste « Hors v0 » de ce document est une interdiction, pas une suggestion.
- N'étends pas le langage. Si la Todo de référence ne peut pas s'écrire avec la spécification, c'est un défaut de la spécification : note-le dans `docs/08-decisions.md`, propose la correction la plus petite, applique-la aux deux (spécification et référence), et continue.
- Quand la spécification est ambiguë, choisis l'option la plus stricte, note-la dans `docs/08-decisions.md`, et continue. Ne t'arrête pas pour demander.

**Critère (10 décembre 2026)**

- Une règle qui retire un coût de confort humain se garde. Une règle qui retire une capacité se discute avec le porteur du projet : un agent ne doit jamais être bloqué. Les budgets de poids sont des valeurs par défaut, relevables par déclaration, pas des murs. Aucun composant n'est « hors modèle » : il a un coût et une voie d'accès.

**Technique**

- Rust stable, édition courante. Pas de `unsafe` sans justification écrite dans le code.
- Le stockage est redb. Le serveur HTTP est hyper. Pas de SQLite, pas de moteur SQL tiers, pas d'ORM, pas de framework web (axum, actix) : le routeur et l'analyseur du langage sont écrits à la main.
- Avant d'ajouter une dépendance, vérifie sa version courante sur crates.io. Ne te fie pas à ta mémoire pour les versions ni pour les API. Inscris chaque dépendance et sa raison dans `docs/08-decisions.md`.
- Dépendances (règle revue le 10 décembre 2026) : le cœur de la thèse s'écrit à la main (langage, vérification, plans, routeur). Pour un protocole ou un format courant (S3, Markdown, PDF, cartes…), prends une bibliothèque éprouvée plutôt que de la réécrire (principe 10 de la vision).
- JavaScript (règle revue le 10 décembre 2026) : le script en ligne reste refusé dans un gabarit. Une application peut livrer des modules client **déclarés** dans sa source, servis par Lingot, listés avec leur poids dans le rapport d'accès. Lingot peut embarquer des bibliothèques client éprouvées, chargées seulement sur les pages qui les emploient.

**Qualité**

- Chaque crate a ses tests unitaires. `cargo fmt --check`, `cargo clippy -- -D warnings` et `cargo test` passent avant chaque commit de fin de jalon.
- Ne modifie jamais un test pour le faire passer. La suite d'acceptation gelée ne se corrige que pour un défaut du test lui-même, avec une entrée datée dans `docs/08-decisions.md` qui explique le défaut.
- Chaque erreur du compilateur a un code stable, une position, un message et une correction proposée (voir la spécification, section Erreurs). Une erreur sans correction proposée est un travail non fini.
- Les messages du compilateur sont en anglais. La documentation est en français.

**Sécurité**

- Refus par défaut : une vue ou une action sans règle d'accès ne compile pas.
- Tu n'écris jamais de construction qui permette à la source Lingot de sortir du HTML non échappé, de construire du SQL à l'exécution ou de lire le hachage d'un mot de passe.
- Les secrets de test (mots de passe du jeu de données) ne sortent pas du dossier de données.

**Suivi**

- Un commit par étape cohérente, un tag `jalon-N` à chaque fin de jalon.
- À chaque fin de jalon, ajoute une entrée à `docs/journal-de-bord.md` : ce qui est fait, les écarts à la spécification, les mesures relevées, les questions ouvertes.
- Si tu es bloqué plus de deux tentatives sur le même problème, écris ce que tu as essayé dans le journal de bord, choisis le contournement le plus simple, et avance.

## Ce qui n'est pas ton travail

- L'application de l'agent B (pile classique) et les exécutions du POC.
- Les vues maintenues à l'écriture (DBSP), les flux temps réel, la génération de Rust optimisé, les effets externes, les partitions. Ils viennent après le POC.

## Définition de « terminé »

1. `lingot check reference/todo` ne rend aucune erreur.
2. `lingot serve reference/todo` passe 100 % de la suite d'acceptation et de la suite de sécurité.
3. Le jeu de données d'un million de tâches s'importe, et les mesures de `docs/05-tests-et-mesures.md` sont relevées et consignées.
4. Le serveur MCP expose les ressources et outils de `docs/06-mcp.md`, et l'application d'exemple `examples/notes/` passe `lingot check`.
5. `reference/todo/` n'apparaît dans aucune ressource MCP.
