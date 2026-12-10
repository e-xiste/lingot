# Serveur MCP de Lingot

Le serveur MCP est la seule source de connaissance de l'agent A du POC : un modèle qui n'a jamais vu Lingot doit pouvoir écrire une application complète avec lui. Sa qualité se mesure au taux de réussite de cet agent, pas à son exhaustivité.

## Principes

- **Court.** La spécification tient en moins de 6 500 tokens (5 000 jusqu'au 6 décembre 2026, voir `docs/08-decisions.md`). Mesure-la.
- **Par l'exemple.** Une application complète vaut mieux qu'une grammaire.
- **Jamais la solution.** Aucune ressource ne contient de Todo, de tâche, de liste de tâches ni d'extrait de `reference/todo/`.
- **Les erreurs enseignent.** Le compilateur corrige l'agent plus sûrement que la documentation. Chaque erreur renvoie à sa fiche.
- **Tout se trace.** Le serveur enregistre ce que l'agent lit et les erreurs qu'il rencontre.

## Transport

Serveur local sur l'entrée et la sortie standard, lancé par `lingot mcp`. Vérifie sur crates.io le SDK Rust officiel du Model Context Protocol et sa version courante avant de choisir ; consigne le choix.

## Ressources

| URI | Contenu | Taille cible |
|---|---|---|
| `lingot://spec` | Le langage complet : projet, types, huit déclarations, gabarits, formulaires, commandes | moins de 6 500 tokens |
| `lingot://exemples/notes` | L'application d'exemple, tous fichiers concaténés avec leur chemin | moins de 4 000 tokens |
| `lingot://recettes/pagination` | Vue paginée, lien « page suivante », filtres conservés | moins de 500 tokens chacune |
| `lingot://recettes/partage` | Table de membres, prédicats de lecture et d'écriture, règles | |
| `lingot://recettes/agregats` | Compteurs par groupe avec `count(...) filter` et `left join` | |
| `lingot://recettes/collections` | `array(select ...)` pour des lignes imbriquées | |
| `lingot://recettes/formulaires` | Action, formulaire, erreur affichée, résultat lu une fois | |
| `lingot://recettes/api` | `expose`, jeton, formes de réponses et d'erreurs | |
| `lingot://recettes/auth` | Pages d'inscription et de connexion avec les actions intégrées | |
| `lingot://recettes/ecran-crud` | Écran de gestion de bout en bout : formulaire et erreur, notification, tableau trié et paginé, état vide, dialogue de confirmation | moins de 2 000 octets, compile (test) |
| `lingot://erreurs/{code}` | Cause, exemple fautif, exemple corrigé | moins de 200 tokens chacune |
| `lingot://ui` | Catalogue des composants d'interface : clés de `[ui]` et défauts, thèmes, palettes, une ligne par composant (éléments, options, module), règles communes, contexte des exemples | moins de 6 000 octets (environ 4 000) |
| `lingot://ui/classes` | Les 2 466 utilitaires Tailwind admis en familles et plages (`{p,px}-{S,px}`), variantes | moins de 6 000 octets (environ 4 000) |
| `lingot://ui/composants/{nom}` | Fiche d'un composant : élément, options, attributs posés par Lingot, module JavaScript et poids, obligatoire, règles et codes, exemple | moins de 1 000 octets chacune |

### Catalogue des composants (9 décembre 2026)

Tiré du code, il ne peut pas diverger : composants, éléments, `type`, options, attributs posés, argument (`lingot_ui::components`), modules et poids (`lingot_ui::scripts`), clés et défauts de `[ui]` (`lingot_check::ir::UiConfig`), thèmes et palettes (`lingot_ui::theme`), familles Tailwind (`lingot_ui::utilities::families`, qu'un test redéplie en exactement les 2 466 noms). Les règles, l'obligatoire et l'exemple de chaque fiche sont dans `lingot_ui::guide`, à côté des composants ; les tests de `crates/lingot-mcp/tests/ui.rs` vérifient que chaque composant a sa fiche, que chaque exemple passe `lingot check` dans le contexte décrit par l'index, et que retirer chaque élément obligatoire rend le code annoncé. Les fiches sont aussi un gabarit d'URI : un agent qui ne lit pas les gabarits passe par l'outil `ui_component`.

`lingot://spec` est dérivée de `docs/02-langage-v0.md`, réécrite pour un agent : sans justification ni historique, avec un exemple par construction. Ses exemples sont pris dans le domaine du carnet de notes, pas dans celui des tâches comme ceux de `docs/02-langage-v0.md`.

### Application d'exemple : carnet de notes partagé

`examples/notes/` couvre toutes les constructions du langage dans un autre domaine :

- des carnets (`notebooks`) appartenant à des membres, avec rôles ;
- des notes dans un carnet, avec un titre, un corps, un état épinglé et une date de rappel ;
- des mots-clés par carnet, rattachés aux notes ;
- une page d'accueil avec des compteurs par carnet ;
- une page de carnet paginée, avec filtres ;
- une page de rappels à venir, tous carnets confondus ;
- une API de lecture et de création.

Elle passe `lingot check` et tourne avec `lingot dev`. Elle reste volontairement proche de la Todo par sa structure et différente par son vocabulaire : l'agent doit transposer, pas recopier.

## Outils

| Outil | Entrée | Sortie |
|---|---|---|
| `lingot_check` | `path` | `{"ok": bool, "total": n, "causes": c, "errors": [...]}` : une entrée par cause, au format de la spécification, section Erreurs, avec `"also": [{"file", "line", "column"}]` pour les autres positions de la même faute et `"more": n` au-delà de 50 |
| `lingot_explain` | `path`, `view` | `{"plan": [...], "indexes": [...], "rows_read_bound": n ou null}` |
| `lingot_access` | `path` | `{"entries": [...]}` : pour chaque vue et action, `{"name", "kind", "policy", "reads": [...], "writes": [...]}`, plus `scope` (vues), `routes`, `form` (actions) et `api` ; puis les éléments de `kind` `predicate`, `route` et `setting` (même tableau que `lingot access --json`) |
| `lingot_dev` | `path`, `command` : `start`, `stop` ou `status` | `{"running": bool, "url": "...", "last_error": ...}` |
| `ui_component` | `name` : un composant ou plusieurs séparés par des espaces | La fiche de chacun, en texte (celle de `lingot://ui/composants/{nom}`) ; un alias d'une autre bibliothèque (`modal`) mène au composant ; un nom inconnu : erreur avec le nom voisin |
| `ui_class` | `class` : une classe ou tout un attribut ; `dark` (vrai par défaut, `[ui] dark = "auto"`) | `{"ok": true}` ou `{"ok": false, "refused": [{"class", "message", "fix"}]}`, le jugement exact de `lingot check` (E0519) |

Les outils appellent les mêmes fonctions que la ligne de commande. `lingot_check` répond en moins de 100 ms sur une application de la taille de la Todo : mesure-le.

`lingot_check` limite sa sortie aux 20 premières causes et indique le total des erreurs (`total`) et des causes (`causes`). Deux erreurs sont la même cause quand elles ont le même code, le même message et la même correction : elles ne diffèrent que par leur position (banc n° 1, 10 décembre 2026).

Recettes ajoutées après le banc n° 1 (10 décembre 2026) : `gabarits` (partiel à argument, `{{date}}`, `{{links}}`, comparaisons d'ordre, onglet courant), `fonctions` (fonctions intégrées, type rendu, noms réservés), `mentions` (notifier les comptes nommés dans un tableau JSON), `fil` (fil d'actualité écrit à la publication, `columns`).

## Journal d'usage

Chaque lecture de ressource et chaque appel d'outil ajoute une ligne à `.lingot/mcp-log.jsonl` : horodatage, ressource ou outil, et pour `lingot_check` les codes d'erreur rendus.

Ce journal sert après chaque exécution du POC à repérer les erreurs fréquentes et les ressources jamais lues, puis à corriger la documentation.

## Critères de sortie

1. Toutes les ressources et tous les outils répondent.
2. `lingot://spec` fait moins de 6 500 tokens et couvre chaque construction utilisée par `reference/todo/`.
3. Chaque code d'erreur du compilateur a sa fiche.
4. Aucune ressource ne contient les mots `todo`, `task` ou `tâche`. Un test le vérifie.
5. Épreuve à blanc : un agent neuf, avec le seul serveur MCP et un cahier des charges d'une troisième application simple (par exemple un carnet d'adresses partagé), produit une application qui passe `lingot check`. Consigne le nombre d'itérations et les erreurs rencontrées.
