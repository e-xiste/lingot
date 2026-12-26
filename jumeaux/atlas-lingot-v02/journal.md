# Journal : Atlas en Lingot (agent A, v02)

Début : 2026-12-26 17:28 (horloge de la machine).

## Lecture de la documentation (MCP)

| Ressource | Octets |
|---|---|
| initialize + resources/list + tools/list | 19 823 |
| lingot://spec | 12 037 |
| lingot://exemples/notes | 14 452 |
| lingot://ui | 6 100 |
| lingot://ref/pages | 1 727 |
| lingot://ref/gabarits | 3 127 |
| lingot://recettes/interface-riche | 1 972 |
| lingot://recettes/interface | 2 290 |
| ui_component tabs menu tooltip toast | 2 796 |
| lingot://recettes/modules-client | 1 996 |
| ui_component chart | 2 410 |
| lingot://recettes/visiteur | 1 564 |
| lingot://ref/vues | 5 762 |
| lingot://recettes/pagination | 2 345 |
| lingot://recettes/tableau | 1 966 |
| lingot://recettes/listes | 2 456 |
| lingot://recettes/verifications | 1 856 |
| lingot://ref/expressions | 3 307 |
| lingot://ref/api | 1 400 |
| lingot://recettes/api-contrat | 2 092 |
| lingot://ref/donnees | 2 948 |
| lingot://recettes/decimaux | 1 992 |
| lingot://recettes/agregats | 2 272 |
| lingot://recettes/exploitation | 4 108 |
| lingot://recettes/exports | 1 993 |
| lingot://recettes/json | 1 966 |
| lingot://recettes/site | 1 962 |
| lingot://recettes/gabarits | 2 212 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/upsert | (voir fin) |
| lingot://ref/actions | (voir fin) |
| lingot://recettes/gabarit-commun | (voir fin) |
| lingot://recettes/extensions-fichiers | (voir fin) |
| lingot://recettes/extensions-kit | (voir fin) |

## Décisions de conception

- **Rangs précalculés.** Les villes ne changent jamais (une proposition ne touche pas la ville). `prep.py` calcule à l'import, pour chaque tri (4) et chaque liste (tous les pays, chaque pays), le rang de chaque ville : table `ord` (8 M lignes pour 1 M de villes), `buckets` (1 000 listes avec leur effectif). Une page N est une plage `r in ((N-1)·size, N·size]` sur l'index `(b, r)` : 2 × size lignes lues, quelle que soit la page (page 40 000 comprise), compte exact lu dans `buckets.n`.
- **Filtre q.** `contains(lower(name), lower(trim(q)))`, index de trigrammes de Lingot ; tri et page N par `sort (...)` et `numbered` de Lingot (pas de rang possible pour un filtre libre).
- **Erreurs de filtre sans 400.** Paramètres de page typés avec `else 'invalid'` (entier mal écrit), et une vue `cities_flags` qui projette `ok` : le gabarit affiche `form-error` et aucune ligne. Chaque vue de lignes est gardée par les mêmes conditions (`Filter (once)` dans le plan : rien n'est lu).
- **Thème.** Table `prefs` par `session.visitor` (cookie du navigateur posé par Lingot), lue par le gabarit commun (`layout ... load`), `data-theme` rendu par le serveur.
- **Composants.** Les composants `ui="..."` de Lingot ne collent pas au contrat ARIA demandé (onglets en `<details>`, menu en popover sans `role="menu"`, infobulle dans le nom du bouton) : HTML écrit à la main avec les rôles APG, et un module client `client/atlas.js` (onglets, menu, dialogues, tiroir, combobox, infobulle, notification, thème). CSS à moi (`static/app.css`), thèmes par `[data-theme]`.
- **API /api/cities.** Deux vues sur une route (`expose view api_rank or api_q`) : la règle de `api_rank` lit `session.visitor` (nul sur `/api/`) pour être jugée chez l'anonyme et ne retenir que l'appel sans `q`.
- **Exports.** `download ... through` un module d'extension Rust (`ext-src/atlas`) : CSV sans BOM au format de l'annexe C, JSON `{"rows": [...]}`, coupés à 10 000 lignes.

## lingot check

