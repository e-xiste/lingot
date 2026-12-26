# Journal : Atlas en Lingot (agent A, v01)

- Début : 2026-12-25 10:55:04

## Documentation lue (octets)

- docs/13-atlas-cahier-des-charges.md : 17 243
- lingot://spec : 12 037
- lingot://exemples/notes : 14 452
- resources/list + tools/list : ~25 000 (liste)
- ref/vues 5 763, ref/pages 1 646, ref/gabarits 3 128, ref/api 1 338
- recettes/pagination 2 301, tableau 1 967, verifications 1 857, listes 2 457, exports 1 994, visiteur 1 565
- recettes/exploitation 4 109, ref/expressions 3 072, ref/donnees 2 949
- ui 6 101, recettes/interface-riche 1 973, recettes/interface 2 291
- recettes/modules-client 1 997, gabarits 2 213, formulaires 2 151, ref/actions 3 355, api-contrat 2 009, decimaux 1 992
- recettes/site 1 963, fonctions 1 947, json 1 966, extensions-fichiers 3 406, traductions (grep) 
- ui_component tabs menu dialog drawer accordion tooltip toast chart : 7 686

## Déroulé

### 10:55 – 11:10 : lecture
- Cahier lu en entier, puis spec, exemple, références vues/pages/gabarits/API, recettes utiles (liste ci-dessus).
- Le banc d'essai a un dossier de brouillon partagé : je travaille dans un sous-dossier à moi (a01/) et n'ouvre rien d'autre.

### Prototype et blocages de conception (≈ 40 min)
- `lingot check` n°1 : E0207 (`page` réservé dans une vue `numbered`) ; correction proposée appliquée telle quelle : compile.
- n°2 : E0402 (`numbered 4000` avec `max 100` : k × taille ≤ 100 000) ; correction telle quelle : compile.
- n°3 : E0203 (`:limit` non lisible dans le `where`) ; contourné par un paramètre `size` explicite.
- n°4 : E0508 (`login_page` obligatoire même sans comptes) + E0212 + E0205 : corrigés (login_page = "/").
- **Blocage 1 (≈ 25 min)** : une vue `numbered` refuse `page` > k (400) même quand son filtre est faux, et un `or` exige le même `numbered` partout (E0607 : « `page` is not passed alike »). Impossible de servir dans une même page des pages lointaines (40 000 pages sans filtre) et des pages numérotées avec filtre de nom.
  Contournement : table `ord` (position de chaque ville dans chacun des 4 tris, monde et pays, 8 M lignes calculées à l'import) ; page N = plage d'index exacte, lointaine comprise ; avec `q`, 4 vues à curseur (une par tri, filtre « jugé une fois ») et `page` + `<vue>_cursor` dans l'URL. Écart : `?q=…&page=N` tapé à la main sans curseur rend zéro ligne.
- **Blocage 2 (≈ 15 min)** : l'API `/api/cities` veut `{"count","page","rows"}` : vue `returns one` + `array(...)`, mais la borne d'un `array` est littérale et un sous-total exige une égalité avec la ligne. Contournement : table `scopes` (une ligne par portée), `array` sur `ord` ; avec `q`, une vue par taille (25/50/100) choisie par la règle d'accès, page 1 seulement (écart documenté).
- E0401 sur une égalité avec un littéral (`o.k = '*:-population'`) : `scan (ord)` ajouté, `explain` confirme la plage d'index.
- E0607 « same form » entre vue `page` et vue `limit` : compris, abandonné.

### 11:15 – 11:45 : application complète
- `lingot check` : E0101 (`by` réservé comme alias) : renommé ; E0509, E0540 (fichiers manquants) : créés ; E0204 (`coalesce` à 2 arguments) : réécrit. Puis vert.
- Choix : HTML et CSS à moi plutôt que les composants `ui=` : les testids et motifs APG exigés (onglets `role=tablist`, barres de graphique `chart-bar` avec `data-city-id`, infobulle `role=tooltip` + `aria-describedby`) ne se posent pas sur les composants Lingot (onglets en `<details>`, graphique généré, infobulle qui nomme au lieu de décrire). Un seul module client `atlas.js` (9,7 Ko, 3,4 Ko gzip) dans le gabarit commun.
- Thème : table `prefs` par `session.visitor`, `data-theme` posé par le gabarit commun (`layout ... load`).
- Nombres français : `function fr(n)` (espace fine U+202F) et `abbr(n)` ; part urbaine et coordonnées en texte calculé (virgule décimale).
- Export JSON : Lingot n'a que `as csv` ; extension Rust `export.wasm` (`download ... through rows_json type "application/json"`).
- **Blocage 3 (≈ 10 min)** : `/cities/export.json` (download `through`) était servi par la page `/cities/{id}` (400) ; `/cities/export.csv` non. L'ordre de déclaration compte : download déclaré avant la page, il passe.
- Cookie du visiteur (`lingot_anon`, HttpOnly) : 30 jours par défaut ; trouvé par recherche dans toute la doc (≈ 200 Ko parcourus par grep, pas lus) : `[auth] session_days = 400` le porte à 400 jours. Une première vérification semblait dire non : le serveur n'avait pas redémarré (mon script d'arrêt attendait trop peu, ≈ 10 min perdues sur la gestion des PID et un tube bloqué par le serveur en arrière-plan).
- Vérifs navigateur (Playwright + Chrome) : axe 0 violation sérieuse/critique sur 9 pages × 2 thèmes ; 375 px sans défilement ; 9 à 18 Ko transférés par page ; 64 contrôles fonctionnels JS et sans JS verts.

### 11:45 – 12:00 : grand jeu
- Import grand jeu : 1 M villes, 8 M positions : 86 s puis 64 s (prepare.py 25 s + lingot import 39 s).
- `/api/cities?q=` : `too_costly` (lecture de toute la portée via `ord`) : `max_rows_read` relevé à 12 M ; 3 s sur le grand jeu (non mesuré par le banc).
- Suggestions : préfixes très partagés (> 1 000 villes) précalculés (`hot_prefixes`, 10 380 lignes), choisis par la règle (`or`) ; p99 15,8 ms à 64 connexions (client sur la même machine).

### 12:00 – 13:05 : bornes, exports, finitions
- Exports réécrits dans l'extension (`rows_csv`, `rows_json`) pour borner à 10 000 lignes : `too_costly` (`[extensions] fuel`) au premier essai, `fuel` relevé (le message disait quoi relever).
- Onglet « Propositions » montré après un refus (sinon `form-error` restait dans un panneau masqué).
- Titres de page par `{{#head}}`.
- Contrôles finaux (petit jeu) : script HTTP de 70 règles (3.2, refus, API, exports) : 3 écarts connus (clés `param`/`expected` en plus dans l'erreur d'API, `/cities/abc` en 400) ; 64 contrôles navigateur JS et sans JS : tous verts ; axe : 0 violation sérieuse ou critique sur 10 pages × 4 combinaisons (système clair/sombre × choix forcé) ; 375 px : aucun défilement ; poids : 9 à 18 Ko transférés par page.
- CSRF vérifié : sans jeton, jeton faux, origine étrangère : 403. Retrait depuis un autre navigateur (page de confirmation : 404 ; formulaire forgé : refusé, rien retiré).
- `run.sh import` puis `run.sh start` depuis un clone propre de la branche : OK.

## Bilan

- Fin : 2026-12-26 13:03 (≈ 2 h 10 depuis 10:55).
- `lingot check` : ≈ 37 exécutions, 15 en échec (E0207, E0402, E0203, E0508, E0212, E0205, E0607 ×3, E0120, E0505, E0401, E0204, E0403/E0506, E0101/E0509/E0540). Corrections proposées appliquées telles quelles et compilées : E0207, E0402, E0212, E0205, E0401, E0204, E0403, E0101, E0509, E0540 ; les autres signalaient une impasse de conception (E0607, E0203) ou un choix (E0508 : `login_page = "/"`).
- Documentation lue : ≈ 128 Ko (liste en tête) + ≈ 200 Ko parcourus par grep pour deux recherches ciblées.
- Lignes écrites (fichiers suivis, hors code généré du kit d'extension) :
  - `.lingot` : 6 fichiers, 435 lignes ; `lingot.toml` : 21
  - gabarits HTML : 12 fichiers, 397 lignes
  - CSS : 1 fichier, 90 lignes ; SVG : 1
  - JavaScript : 1 fichier, 179 lignes
  - Rust (extension d'export) : 1 fichier, 215 lignes
  - Python (`prepare.py`) : 142 lignes ; shell (`run.sh`) : 26 lignes
  - Markdown : LIVRAISON 97, journal ≈ 60
- `unscoped` : 0 (les écritures passent par `session.visitor` ; `propose` et `set_theme` sont `public`).

## Tour de correction

- Début 13:15:50 ; une commande est restée bloquée de 13:31 à ≈ 15:25 (arrêtée par le coordinateur) ; reprise et fin
  vers 15:35. Travail effectif ≈ 30 min.
- F1-05 / F2-03 : `fr()` séparait les milliers par une espace ordinaire → U+202F ; U+00A0 avant « Md / M / k ».
- K6-01 : l'infobulle portait « … habitants » → valeur exacte seule. Survol, focus, Échap vérifiés (Playwright).
- F3-08 : `/cities/abc` et `/cities/0` rendaient 400 (paramètre `id`) → paramètre texte, colonne `cities.sid` unique
  (plan : une ligne par index) ; 404 vérifié. F3-01 : balisage relu, seul le format du nombre était en cause.
- A5-01 : aucun débordement mesuré à 375 px (14 pages, JS actif et coupé) ; ajout d'un garde-fou
  `html,body{overflow-x:clip}` (vérifié dans Chrome : plus aucun défilement horizontal possible) et infobulle
  ancrée à droite.
- F2-16 / F2-18 / F2-19, V1-03, V1-04 : un oracle Python sur le grand jeu (288 requêtes API, autant HTML) montre que
  toutes les pages sans `q` sont exactes (tous tris, pays, première, milieu, dernière, au-delà) ; seules échouent les
  pages > 1 avec `q` tapées sans curseur (page) et avec `q` par l'API. Essai `numbered 1000` sur les vues `q` : refusé
  à l'usage, car toute page > 1000 (et `page=0`) rend 400 même sans filtre, et le repli `or` exige le même
  `numbered` (E0607). Gardé : curseurs. **Non corrigé.**
- Vérifs : `lingot check` 0 erreur ; func.mjs 64/64 ; 375 px 0 débordement.
