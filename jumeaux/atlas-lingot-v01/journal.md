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
- **Manque non contournable** : le cookie du visiteur (`lingot_anon`, HttpOnly) vit 30 jours (Max-Age=2592000) ; le cahier exige au moins un an ; `[auth] session_days` ne le change pas ; un compte fabriqué par navigateur est impossible (adresse et mot de passe doivent venir du formulaire).
- Vérifs navigateur (Playwright + Chrome) : axe 0 violation sérieuse/critique sur 9 pages × 2 thèmes ; 375 px sans défilement ; 9 à 18 Ko transférés par page ; 64 contrôles fonctionnels JS et sans JS verts.

### 11:45 – 12:00 : grand jeu
- Import grand jeu : 1 M villes, 8 M positions : 86 s puis 64 s (prepare.py 25 s + lingot import 39 s).
- `/api/cities?q=` : `too_costly` (lecture de toute la portée via `ord`) : `max_rows_read` relevé à 12 M ; 3 s sur le grand jeu (non mesuré par le banc).
- Suggestions : préfixes très partagés (> 1 000 villes) précalculés (`hot_prefixes`, 10 380 lignes), choisis par la règle (`or`) ; p99 15,8 ms à 64 connexions (client sur la même machine).
