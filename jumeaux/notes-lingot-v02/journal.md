# Journal : Notes en Lingot (agent A, v02)

Début : 2026-12-26 20:34:52 (UTC du serveur).

## Lecture

- `docs/12-notes-cahier-des-charges.md` : 23 494 octets, lu en entier.

Ressources MCP lues (taille en octets du texte rendu) :

| Ressource | Octets |
|---|---|
| lingot://spec | 12 060 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/donnees | 2 948 |
| lingot://ref/vues | 5 826 |
| lingot://ref/expressions | 3 426 |
| lingot://ref/actions | 3 354 |
| lingot://ref/acces | 7 266 |
| lingot://ref/pages | 1 727 |
| lingot://ref/gabarits | 3 143 |
| lingot://ref/api | 1 400 |
| lingot://recettes/api | 2 091 |
| lingot://recettes/api-contrat | 2 092 |
| lingot://recettes/historique | 1 990 |
| lingot://recettes/recherche | 2 027 |
| lingot://recettes/fichiers | 1 988 |
| lingot://recettes/listes | 2 456 |
| lingot://recettes/partage | 3 075 |
| lingot://recettes/pagination | 2 514 |
| lingot://recettes/exploitation | 4 108 |
| lingot://recettes/auth | 2 091 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/verifications | 1 856 |
| lingot://recettes/fonctions | 1 974 |
| lingot://ui | 6 100 |
| lingot://recettes/interface | 2 290 |
| lingot://recettes/fil | 1 938 |
| lingot://recettes/flux | 1 876 |
| lingot://recettes/collections | 3 083 |
| lingot://recettes/extensions | 3 224 |
| lingot://recettes/extensions-kit | 2 948 |
| lingot://recettes/extensions-vues | 4 035 |
| lingot://recettes/upsert | 2 150 |
| lingot://recettes/production | 1 899 |

Outils MCP employés : aucun en dehors de `resources/read` (le binaire en ligne de commande a servi pour `check`, `explain`, `access`, `ext new`, `ext build`, `import`, `serve`).

## Fil des travaux

- 20:35 – 20:55 : lecture du cahier, du cœur, de l'exemple (une application « carnets partagés » très proche), des références et des recettes utiles.
- 20:55 : conception (voir « Décisions »), module d'extension `textes` (Rust → wasm), schéma, vues, `lingot explain` sur chaque liste.
- 21:15 : actions, pages, API, gabarits ; `lingot check` vert au 16e passage.
- 21:35 : `run.sh`, `outils/convertir.py` (annexe C → un CSV par table), `outils/generer.py` (jeu d'essai), `outils/client.py` + `outils/verifier.py` (174 contrôles HTTP de bout en bout).
- 21:45 : premier passage de la vérification : 1 échec réel (texte de 20 000 « é » refusé en 413, voir blocages), corrigé ; puis 174/174.

## Décisions de conception

- Accès : une table `members` (owner compris), prédicats `is_member`, `can_edit`, `owns`, `can_read_note`, `can_edit_note`. Règles `is_member(...) else not_found and can_edit(...)` : 404 au non-membre, 403 au membre sans le rôle (annexe B).
- Codes d'erreur : chaque `check` rend directement le code de l'annexe B (`invalid`, `not_found` 404, `conflict` 409) ; les codes du serveur sont renommés par `[api.errors]` (`invalid_param`→`invalid`, `unauthenticated`→`unauthorized`...). Les formulaires affichent un message selon le code (`form-error` dans le gabarit commun).
- Compteurs exacts sans balayage : `notebooks.note_count` tenu par création/suppression de note ; `notebook_keywords(notebook_id, word, note_count)` tenu par chaque action qui touche les mots-clés (upsert `on conflict do update set note_count = note_count ± 1`, en `insert ... select` pour plusieurs mots d'un coup). Le carnet de 200 000 notes ne se recompte jamais.
- Filtre par mot-clé : `note_keywords` porte une copie de `notebook_id`, `pinned` et `updated_at` de sa note, d'où l'index (carnet, mot, épingle, date, note) ; la page charge `keyword_notes or notebook_notes`, la première vue n'admettant l'appelant que si `:keyword is not null`. Un mot-clé rare ou inconnu ne lit que ses lignes.
- Ordre des membres « owner d'abord puis adresse » : colonne `rank` (0/1) et copie de l'adresse dans `members`, d'où un index.
- Versions : table `note_versions` explicite (l'import doit y écrire la version 1 ; `with history` ne s'importe pas). Après l'`update` conditionnel (`title <> ... or body <> ...`), un `insert ... select ... where not exists (version courante)` écrit la version : rien si rien n'a changé. Contrôle de concurrence : `check exists (... n.version = :version) else 'conflict' status 409` en tête d'action, dans la transaction (écritures sérialisées).
- Recherche : colonne `search = lower(title || ' ' || body)` et `contains_all(n.search, lower(trim(:q)))` ; jointure fusionnée membres → notes (recette `fil`), triée par date. Une vue sans route `search_index` (`scan`) fait exister l'index de trigrammes, que la recherche par carnet emploie ensuite pour un mot rare (« Preselect by trigrams » dans `lingot explain`).
- Rappels : même jointure fusionnée, bornée par `remind_on >= '0001-01-01'` pour que l'index saute les notes sans rappel.
- Module d'extension `textes` (Rust, 4 fonctions) pour ce que les expressions de Lingot n'écrivent pas : lettre Unicode d'un mot-clé, liste JSON de mots-clés (minuscules, doublons fusionnés, 10 au plus), nom de fichier sans chemin, mots de 2 caractères au moins d'un terme de recherche (page `/search`).
- Champs de formulaire sans `type="email"`, `type="date"`, `maxlength` ni `required` : la validation du navigateur empêcherait la requête et donc l'affichage de `form-error`.
- Mots de passe importés : `[auth] import_password_cost = "reduced"` (40 fois plus rapide ; refait au coût entier à la première connexion).
