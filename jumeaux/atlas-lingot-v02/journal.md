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
| lingot://recettes/upsert | 2 032 |
| lingot://ref/actions | 3 354 |
| lingot://recettes/gabarit-commun | 1 990 |
| lingot://recettes/extensions-fichiers | 3 406 |
| lingot://recettes/extensions-kit | 3 224 |

## Décisions de conception

- **Rangs précalculés.** Les villes ne changent jamais (une proposition ne touche pas la ville). `prep.py` calcule à l'import, pour chaque tri (4) et chaque liste (tous les pays, chaque pays), le rang de chaque ville : table `ord` (8 M lignes pour 1 M de villes), `buckets` (1 000 listes avec leur effectif). Une page N est une plage `r in ((N-1)·size, N·size]` sur l'index `(b, r)` : 2 × size lignes lues, quelle que soit la page (page 40 000 comprise), compte exact lu dans `buckets.n`.
- **Filtre q.** `contains(lower(name), lower(trim(q)))`, index de trigrammes de Lingot ; tri et page N par `sort (...)` et `numbered` de Lingot (pas de rang possible pour un filtre libre).
- **Erreurs de filtre sans 400.** Paramètres de page typés avec `else 'invalid'` (entier mal écrit), et une vue `cities_flags` qui projette `ok` : le gabarit affiche `form-error` et aucune ligne. Chaque vue de lignes est gardée par les mêmes conditions (`Filter (once)` dans le plan : rien n'est lu).
- **Thème.** Table `prefs` par `session.visitor` (cookie du navigateur posé par Lingot), lue par le gabarit commun (`layout ... load`), `data-theme` rendu par le serveur.
- **Composants.** Les composants `ui="..."` de Lingot ne collent pas au contrat ARIA demandé (onglets en `<details>`, menu en popover sans `role="menu"`, infobulle dans le nom du bouton) : HTML écrit à la main avec les rôles APG, et un module client `client/atlas.js` (onglets, menu, dialogues, tiroir, combobox, infobulle, notification, thème). CSS à moi (`static/app.css`), thèmes par `[data-theme]`.
- **API /api/cities.** Deux vues sur une route (`expose view api_rank or api_q`) : la règle de `api_rank` lit `session.visitor` (nul sur `/api/`) pour être jugée chez l'anonyme et ne retenir que l'appel sans `q`.
- **Exports.** `download ... through` un module d'extension Rust (`ext-src/atlas`) : CSV sans BOM au format de l'annexe C, JSON `{"rows": [...]}`, coupés à 10 000 lignes.

## lingot check


Prototypes (dossier de brouillon, hors livraison) puis `app/`. « fix tel quel » : la correction proposée a-t-elle compilé sans retouche.

| # | Où | Résultat | Codes | fix tel quel ? |
|---|---|---|---|---|
| 1 | proto | échec | E0207 (`sort` réservé avec `sort (...)`), E0508 (login_page absente), E0205 (page nullable vers paramètre requis) | oui pour les trois |
| 2 | proto | ok | | |
| 3 | proto | échec | E0505 (champ absent du gabarit) | oui |
| 4 | proto | ok (×3, essais de vues) | | |
| 5 | proto | échec | E0401 (array sans égalité) | non : changement de conception (colonne d'égalité) |
| 6 | proto2 | ok | | |
| 7 | app | ok (vues de base) | | |
| 8 | app | échec | E0404 (sous-requête dans un `case`) | non : deux vues sur une route |
| 9 | app | ok ×3 (API, liste, actions, module) | | |
| 10 | app | échec | E0506 (gabarits pas encore écrits), E0212 (`sort` doit venir d'un paramètre `text` ; `page` numérotée d'un `page int = 1`) | oui |
| 11 | app | échec | E0205 (`sort_key` comparé à `text`) | oui (type changé) |
| 12 | app | échec | E0506 seuls | — |
| 13 | app | échec | E0506, E0120 (inclusion avec une valeur au lieu d'une ligne) | oui |
| 14 | app | ok | | |
| 15 | proto | échec ×5 | E0607 (vues d'un `or` : même forme, même `sort`, même `page`, même `limit`), E0403, E0401, E0203 (`:limit`, `:sort` illisibles dans une règle) | oui, mais chaque fix rendait l'idée impossible : abandonnée |
| 16 | app | échec ×3 | E0212 (curseur nommé `<liste>_cursor` ; même paramètre passé à `cursor` et à un autre) | oui |
| 17 | app | ok (×6 ensuite : CSS, JS, limites d'extension, lname, API par taille) | | |

## Blocages

- **Le filtre q et la page N (≈ 13 min à l’horloge, 17:44 → 17:57).** Première version : vues `numbered` + `sort (...)` de Lingot pour le mode q. Elles sont chargées par la page même sans q, et leurs paramètres implicites (`page`, `sort`, `limit`) sont validés avant toute garde : `/cities?page=0`, `?sort=zz`, `?size=200` rendaient une page 400 sans `form-error`. Essais : `load a = v1(...) or v2(...)` avec une règle qui lit `:page` (refusé : E0607 exige la même forme, le même `sort`, la même page numérotée et la même `limit` dans chaque vue de l'`or`), nom de paramètre autre que `page` (E0212). Contournement : douze vues à curseur (4 tris × 3 tailles, `tools/gen_q.py`), chacune gardée ; la page N d'un filtre q se suit par les liens (curseur), pas par l'adresse tapée (page > 1 sans curseur : zéro ligne).
- **Un serveur resté en vie (≈ 3 min).** `kill` du `timeout` n'arrêtait pas `lingot serve` : mes essais tapaient l'ancien binaire. Corrigé en tuant l'enfant de `timeout` par son PID.
- **Export trop coûteux (≈ 2 min).** `[extensions] fuel` par défaut épuisé à 3 000 lignes : relevé.

## Vérifications faites

- `curl` : chaque règle de 3.2 (q de 1 et de 51 caractères, q blanc, pays `fr`, tri inconnu, tailles 30 et 200, pages 0, -1, `2.0`, `2e1`, ` 3`, vide, au-delà de la dernière), en mode sans q et avec q ; API (codes 400 `invalid`, 404 `not_found`, formes de réponse), exports CSV et JSON (en-têtes, pièce jointe, 10 000 lignes), CSP, cookie `HttpOnly` de 400 jours, CSRF (sans jeton : 403 ; `Origin` étranger : 403), retrait depuis un autre navigateur (page de confirmation 403, POST 403, rien de supprimé).
- Ordres de tri comparés à une référence Python sur le grand jeu (4 tris, pages 1, 777, 40 000 ; FR page 4 000 ; filtre q suivi par les liens suivant et précédent sur 4 pages, pour les 4 tris).
- Chrome headless piloté par CDP (`node`, script de brouillon) : axe-core 4.14 (WCAG 2.1 A/AA) en clair et en sombre sur toutes les pages et dans les états ouverts (dialogue, menu, combobox, notification, form-error, 404) : aucune violation `serious` ou `critical` ; 375 px avec et sans JavaScript : pas de défilement horizontal ; clavier des onglets, du menu, du dialogue, du tiroir, de l'infobulle, de la combobox, de l'accordéon ; parcours proposition, notification, retrait (dialogue et page de confirmation), thème, avec et sans JavaScript ; poids de chaque page cache vide : 6 à 16 Kio transférés.
- `run.sh import` puis `run.sh start` depuis un clone propre : 200.

## Non vérifié

- La suite cachée ; un lecteur d'écran réel ; Firefox et Safari.

Fin : 2026-12-26 18:06 (horloge de la machine).

## Bilan

- Fichiers écrits par moi : 8 `.lingot` (532 lignes, dont 133 générées par `tools/gen_q.py`), 17 gabarits HTML (336 lignes, dont 36 générées), 1 CSS (104), 1 JavaScript (199), 1 `lingot.toml` (21), 1 Rust (240, module d'export, avec 3 tests), 2 Python (`prep.py` 93, `tools/gen_q.py` 41), 1 shell (`run.sh` 28), `LIVRAISON.md`, `journal.md`, `.gitignore`. Le kit `ext-src/atlas/kit/` et `Cargo.toml` sont écrits par `lingot ext new`.
- `unscoped` : 0 (aucune écriture sur la ligne d'un autre : les propositions et la préférence de thème sont rattachées à `session.visitor`).
- `lingot check` sur `app/` : 22 lancements, 9 en échec ; sur les prototypes : 12, 8 en échec.

## Tour de correction (18:11 → 18:14 selon `date` ; cette horloge paraît très lente au regard du travail fait)

Échecs annoncés : K6-01, F1-05, F2-03, F2-18, F2-19, F3-01, F6-14, V1-03, V1-04 (noms seuls).

Causes trouvées et corrections :
- **Séparateur de milliers** (F1-05, F2-03, F3-01, K6-01 probablement) : `fr()` écrivait une espace ordinaire, pas U+202F (je croyais l'avoir tapée ; jamais vérifié à l'octet). Corrigé : U+202F entre les milliers, U+00A0 avant les unités (`habitants`, `km²`, `%`, `M`). L'infobulle ne porte plus que la valeur exacte.
- **404** (F6-14) : la page de retrait d'une proposition inexistante répondait 403. La règle laisse passer une proposition absente (la vue vide répond 404) ; l'action `withdraw` vérifie `let n = delete ... and visitor = session.visitor` puis `check :n = 1 else 'not_found' status 404` ; ville inconnue dans `propose` : `not_found` 404 (par formulaire Lingot répond toujours 303).
- **Page N du filtre q tapée dans l'adresse** (F2-18, F2-19, V1-04 supposés) : les vues à curseur ne servaient la page N que par les liens. Retour aux vues `numbered` (12, sans `sort` ni `limit` implicites) : toute page N d'un filtre q est servie par l'adresse. Prix : `page=0` et `page=-1` rendent la page 400 de Lingot sans `form-error` (essai d'un message par le module client : une page d'erreur ne charge pas le module).
- V1-03 (API par tri) : sur le grand jeu importé par la suite (laissé dans `data/`), première, milieu, dernière page et au-delà sont cohérentes pour les 4 tris, sans filtre et pour le pays de 200 000 villes. Si l'essai passe par `q`, il échoue encore : l'API avec `q` ne sert que la page 1 (limite des `array` de Lingot).

`lingot check` pendant ce tour : 8, dont 1 en échec (E0305 sur `withdraw` ; correction appliquée : `and visitor = session.visitor` dans le `delete`, pas le `unscoped` aussi proposé).

Reste : `page < 1` sans `form-error` ; API avec `q` au-delà de la page 1 ; cause exacte de F2-18, F2-19, V1-03 non confirmée (noms seuls).
