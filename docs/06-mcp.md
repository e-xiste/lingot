# Serveur MCP de Lingot

Le serveur MCP est la seule source de connaissance de l'agent A du POC : un modèle qui n'a jamais vu Lingot doit pouvoir écrire une application complète avec lui. Sa qualité se mesure au taux de réussite de cet agent, pas à son exhaustivité.

## Principes

- **Court au départ, complet à la demande.** Ce qu'un agent lit forcément avant d'écrire sa première ligne, le chemin de démarrage (la liste des ressources et le cœur `lingot://spec`), tient en moins de 22 000 octets. Le détail de chaque sujet est dans une référence ou une recette, lue quand l'agent y arrive. Voir « Structure et plafonds » (11 décembre 2026 ; avant : une spécification unique de 6 500 tokens au plus).
- **Par l'exemple.** Une application complète vaut mieux qu'une grammaire.
- **Jamais la solution.** Aucune ressource ne contient de Todo, de tâche, de liste de tâches ni d'extrait de `reference/todo/`.
- **Les erreurs enseignent.** Le compilateur corrige l'agent plus sûrement que la documentation. Chaque erreur renvoie à sa fiche.
- **Tout se trace.** Le serveur enregistre ce que l'agent lit et les erreurs qu'il rencontre.

## Transport

Serveur local sur l'entrée et la sortie standard, lancé par `lingot mcp` (documentation en français) ou `lingot mcp --lang en` (en anglais : mêmes URI, mêmes plafonds, exemples de code identiques hors commentaires ; vérifié par `crates/lingot-mcp/tests/english.rs`). Vérifie sur crates.io le SDK Rust officiel du Model Context Protocol et sa version courante avant de choisir ; consigne le choix.

## Ressources

| URI | Contenu | Taille cible |
|---|---|---|
| `lingot://spec` | Le cœur : projet, lexique et types, une déclaration de chaque sorte avec ses règles de base, gabarits, formulaire, outils, puis l'index qui dit quelle ressource lire pour chaque sujet et quand | moins de 12 000 octets |
| `lingot://ref/{sujet}` | Références par sujet, qui complètent le cœur sans le répéter : `donnees`, `vues`, `expressions`, `actions`, `acces`, `pages`, `gabarits`, `api` | moins de 6 000 octets chacune (`vues` : 8 000) |
| `lingot://exemples/notes` | L'application d'exemple, tous fichiers concaténés avec leur chemin | moins de 15 000 octets |
| `lingot://recettes/pagination` | Vue paginée, lien « page suivante », filtres conservés | moins de 2 000 octets chacune, par défaut |
| `lingot://recettes/partage` | Table de membres, prédicats de lecture et d'écriture, règles | |
| `lingot://recettes/agregats` | Compteurs par groupe avec `count(...) filter` et `left join` | |
| `lingot://recettes/collections` | `array(select ...)` pour des lignes imbriquées | |
| `lingot://recettes/formulaires` | Action, formulaire, erreur affichée, résultat lu une fois | |
| `lingot://recettes/api` | `expose`, jeton, formes de réponses et d'erreurs | |
| `lingot://recettes/auth` | Pages d'inscription et de connexion avec les actions intégrées | |
| `lingot://recettes/ecran-crud` | Écran de gestion de bout en bout : formulaire et erreur, notification, tableau trié et paginé, état vide, dialogue de confirmation | moins de 2 000 octets, compile (test) |
| `lingot://erreurs/{code}` | Cause, exemple fautif, exemple corrigé | moins de 1 000 octets chacune, par défaut (E0130 : 1 400) |
| `lingot://ui` | Catalogue des composants d'interface : clés de `[ui]` et défauts, thèmes, palettes, une ligne par composant (éléments, options, module), règles communes, contexte des exemples | moins de 6 000 octets (environ 4 000) |
| `lingot://ui/classes` | Les 2 466 utilitaires Tailwind admis en familles et plages (`{p,px}-{S,px}`), variantes | moins de 6 000 octets (environ 4 000) |
| `lingot://ui/composants/{nom}` | Fiche d'un composant : élément, options, attributs posés par Lingot, module JavaScript et poids, obligatoire, règles et codes, exemple | moins de 1 000 octets chacune |

### Catalogue des composants (9 décembre 2026)

Tiré du code, il ne peut pas diverger : composants, éléments, `type`, options, attributs posés, argument (`lingot_ui::components`), modules et poids (`lingot_ui::scripts`), clés et défauts de `[ui]` (`lingot_check::ir::UiConfig`), thèmes et palettes (`lingot_ui::theme`), familles Tailwind (`lingot_ui::utilities::families`, qu'un test redéplie en exactement les 2 466 noms). Les règles, l'obligatoire et l'exemple de chaque fiche sont dans `lingot_ui::guide`, à côté des composants ; les tests de `crates/lingot-mcp/tests/ui.rs` vérifient que chaque composant a sa fiche, que chaque exemple passe `lingot check` dans le contexte décrit par l'index, et que retirer chaque élément obligatoire rend le code annoncé. Les fiches sont aussi un gabarit d'URI : un agent qui ne lit pas les gabarits passe par l'outil `ui_component`.

`lingot://spec` et les références sont dérivées de `docs/02-langage-v0.md`, réécrites pour un agent : sans justification ni historique, avec un exemple par construction. Leurs exemples sont pris dans le domaine du carnet de notes, pas dans celui des tâches comme ceux de `docs/02-langage-v0.md`.

### Structure et plafonds (11 décembre 2026)

Trois étages, du plus lu au moins lu :

1. **Le cœur**, `lingot://spec`, que tout agent lit. Il porte le modèle, la syntaxe minimale (un exemple de chaque déclaration et les règles sans lesquelles un premier jet ne compile pas) et l'index. Il ne grandit que d'une entrée d'index par ressource nouvelle.
2. **Les références**, `lingot://ref/<sujet>` : tout ce que le langage admet sur un sujet et que le cœur ne dit pas. Une référence commence par « Complète `lingot://spec` » et ne répète pas le cœur.
3. **Les recettes**, `lingot://recettes/<besoin>` : un besoin d'application, de bout en bout, avec du code. Les fiches (`lingot://erreurs/<code>`, `lingot://ui/composants/<nom>`) se lisent sur une erreur ou pour un composant.

Où écrire une précision nouvelle : dans la recette si elle répond à un besoin, sinon dans la référence du sujet ; dans le cœur seulement si un premier jet échoue sans elle.

**Plafonds.** Chaque ressource a le sien, rendu par `resources::cap(uri)` (`crates/lingot-mcp/src/resources.rs`) : la valeur de sa famille (référence 6 000 octets, recette 2 000, fiche 1 000) ou celle que la table `CAPS` déclare pour elle, avec sa raison. Un plafond est une valeur par défaut : une ressource qui a besoin de place la prend par une ligne dans `CAPS`. **On ne retire pas une précision pour tenir un plafond**, et un sujet ne paie plus pour un autre. Le seul budget commun est celui du chemin de démarrage : `resources::startup_bytes()` (URI et description de chaque ressource et gabarit listé, plus les ressources de `STARTUP`, aujourd'hui le cœur seul) reste sous `STARTUP_BUDGET` (22 000 octets). Quand il serre, le détail quitte le cœur pour une référence.

**Renvois.** Trois formes : l'URI entière, la forme courte entre accents graves (`ref/vues`, `recettes/api`) et « recette `api` ». `crates/lingot-mcp/tests/renvois.rs` vérifie que l'index du cœur cite chaque ressource fixe, que chaque ressource citée se lit, et qu'aucun renvoi d'aucune ressource (fiches comprises) ne pointe sur une ressource absente.

**Mesures** (octets, binaire optimisé, client `essais/banc-1/mcp.py`) : cœur 19 497 → 10 963 ; chemin de démarrage 26 760 → 19 281 (mesure du test), 29 919 → 22 472 vu du client (sa liste porte aussi les outils) ; tout le langage (cœur et références) 19 497 → 26 881 ; total des ressources fixes 147 421 → 154 805. Le prix de l'index et des en-têtes est de 7 400 octets pour qui lit tout.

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
| `ui_icon` | `name` : un nom d'icône ou plusieurs séparés par des espaces | `{"ok": true}` ou `{"ok": false, "unknown": [{"icon", "fix"}]}`, le jugement de `lingot check` (E0517), avec le nom voisin (11 décembre 2026, banc n° 2) |
| `ui_class` | `class` : une classe ou tout un attribut ; `dark` (vrai par défaut, `[ui] dark = "auto"`) | `{"ok": true}` ou `{"ok": false, "refused": [{"class", "message", "fix"}]}`, le jugement exact de `lingot check` (E0519) |

Les outils appellent les mêmes fonctions que la ligne de commande. `lingot_check` répond en moins de 100 ms sur une application de la taille de la Todo : mesure-le.

`lingot_check` limite sa sortie aux 20 premières causes et indique le total des erreurs (`total`) et des causes (`causes`). Deux erreurs sont la même cause quand elles ont le même code, le même message et la même correction : elles ne diffèrent que par leur position (banc n° 1, 10 décembre 2026).

Recettes ajoutées après le banc n° 1 (10 décembre 2026) : `gabarits` (partiel à argument, `{{date}}`, `{{links}}`, comparaisons d'ordre, onglet courant), `fonctions` (fonctions intégrées, type rendu, noms réservés), `mentions` (notifier les comptes nommés dans un tableau JSON), `fil` (fil d'actualité écrit à la publication, `columns`).

Après le banc n° 2 (11 décembre 2026) : `lingot_check` rend `notes` (une ligne par vue qui lit une table sans le prédicat que les autres lui appliquent) ; `lingot_dev` décrit `pending` dans `/_lingot/dev/status` ; le cœur gagne un index par type d'application, dit de lancer `lingot_access` avant d'essayer et nomme `lingot try` ; les recettes `fil` (même prédicat pour tout ce qui dérive des messages), `exploitation` (format CSV par type, `lingot try`), `direct` (bouton d'action dans une zone) et `formulaire-direct` ont leur plafond relevé dans `resources::CAPS`, comme les fiches E0216, E0501, E0517, E0518 et celle du composant `form`. Chemin de démarrage : 20 264 octets pour un budget de 22 000.

Après le contre-essai n° 62 (11 décembre 2026) : les `notes` de `lingot_check` portent aussi une feuille de `static/` qui redéfinit une classe de Lingot, et sa description nomme la déclaration `unguarded (table)` ; `lingot_dev` dit n'écouter que `127.0.0.1` ; `ui_icon` et `ui_class` refusent une entrée vide au lieu de rendre `{"ok": true}`. Recettes revues : `exploitation` (bornes de `lingot try` : boucle locale, jamais derrière un tunnel, `operator_rule`), `fil` (`unguarded`, ce que la note voit), `interface` (feuille liée, règle non vide, poids compté), `direct` (réponse perdue, `data-form-failed`), `formulaires` (champs d'un gabarit inclus, `form=`), `upsert` (`let n = insert ... do update`) ; référence `acces` (`unguarded`), `actions` (compte après `do update`) ; fiches E0106, E0305, E0506, E0507, E0519, E0521. Plafonds relevés dans `resources::CAPS`, chacun avec sa raison : `exploitation` 3 400, `fil` 2 700, `interface` 2 400, `formulaires` 2 200, `upsert` 2 100, fiches E0305, E0506, E0507 et E0519 à 1 200. Le cœur ne change pas (11 946 octets).

Après le contre-essai n° 63 (12 décembre 2026) : les `notes` de `lingot_check` portent aussi des bornes `[extensions]` qui se contredisent et un `unguarded (table)` déclaré sans besoin ; la correction de E0551 donne la forme du kit avant la convention nue ; les recettes `extensions-kit` et `extensions-fichiers` se recopient ensemble (le module écrit les fonctions que l'application déclare, l'import garde les titres : un essai les recopie, construit le module et joue l'import) ; `extensions` dit les deux comptes du débit et où lire la borne d'un `too_costly` ; `stockage` dit qu'un fichier en cours de rangement compte dans les quotas. Plafonds relevés dans `CAPS` : `extensions` 2 900, `extensions-kit` 3 300, `extensions-fichiers` 3 400, `stockage` 2 200.

## Journal d'usage

Chaque lecture de ressource et chaque appel d'outil ajoute une ligne à `.lingot/mcp-log.jsonl` : horodatage, ressource ou outil, et pour `lingot_check` les codes d'erreur rendus.

Ce journal sert après chaque exécution du POC à repérer les erreurs fréquentes et les ressources jamais lues, puis à corriger la documentation.

## Critères de sortie

1. Toutes les ressources et tous les outils répondent.
2. Le chemin de démarrage fait moins de 22 000 octets, `lingot://spec` moins de 12 000, et le cœur nomme chaque construction utilisée par `reference/todo/`. L'index du cœur cite chaque ressource, et aucun renvoi ne pointe sur une ressource absente.
3. Chaque code d'erreur du compilateur a sa fiche.
4. Aucune ressource ne contient les mots `todo`, `task` ou `tâche`. Un test le vérifie.
5. Épreuve à blanc : un agent neuf, avec le seul serveur MCP et un cahier des charges d'une troisième application simple (par exemple un carnet d'adresses partagé), produit une application qui passe `lingot check`. Consigne le nombre d'itérations et les erreurs rencontrées.
