# Journal — Atlas en Lingot (v03, agent A)

- Début : 2026-12-26 19:28 CET.

## Lecture
- Cahier `docs/13-atlas-cahier-des-charges.md` : 17 243 o.
- MCP `resources/list` + `tools/list` (~25 Kio de listes).
- Ressources MCP lues (octets) : spec 12 061 ; exemples/notes 14 453 ; ref/vues 5 827 ; ref/pages 1 728 ; recettes/verifications 1 857 ; recettes/tableau 1 967 ; recettes/pagination 2 515 ; recettes/listes 2 457 ; ref/gabarits 3 144 ; recettes/interface-riche 1 973 ; ref/expressions 3 427 ; recettes/visiteur 1 565 ; ref/actions 3 355 ; recettes/formulaires 2 151 ; ui 6 101 ; recettes/interface 2 291 ; recettes/modules-client 1 997 ; recettes/gabarits 2 432 ; recettes/collections 1 877 ; ref/api 1 401 ; recettes/api-contrat 2 093 ; recettes/exports 1 994 ; recettes/site 1 963 ; ref/donnees 2 949 ; recettes/decimaux 1 993 ; recettes/exploitation 4 109 ; recettes/production 1 900 ; recettes/json 1 967 ; ref/acces 7 267 ; recettes/fonctions 1 975.
- Outil ui_component (tabs menu tooltip toast dialog drawer accordion chart) : 7 687.
- Ressources lues ensuite : recettes/extensions-fichiers 3 407 ; recettes/extensions-kit 3 225 ; recettes/collections, site, agregats, recherche (lus : collections 1 877, site 1 963) ; recettes/gabarit-commun 1 991.

## Vérifications `lingot check` (au fil de l'eau)
1. 19:33 prototype schéma + vues : ok.
2. vue `numbered 40000` avec `max 1000` : E0402 (borne k × taille) ; le fix (k ≤ 4000 ou `max 100`) a compilé tel quel avec `max 100`.
3. ok après correction.
4. essai d'une règle `:country is not null` pour choisir une vue par `load a() or b()` : E0304 (la règle doit dépendre de `session.user_id`) — impasse attendue, abandonnée.
5. essai `array(...)` dans une vue `returns one` agrégée sans corrélation : E0404 ; fix compris (corréler à une ligne) → ligne `totals` + colonne `world`.
6. essai `case when ... then array(...)` pour un tri dynamique de l'API : E0404 (array seulement en colonne) — impasse.
7. essai `download ... sort => :sort` : E0605 (un export ne passe pas `sort`) — contourné par un module d'extension qui trie.
8. vues complètes : ok.
9. pages : E0506 ×8 (gabarits pas encore écrits, attendu).
10. E0540 (module inconnu) ×4, E0544 (hôte de module dans `{{#each}}`), E0509 (fichiers statiques) : fix suivis ; un seul hôte `lingot-module="atlas"` dans le gabarit commun.
11. E0506 `404.html` jamais affiché sans page de connexion à gabarit : `[auth] login_page = "/about"` (fix suivi tel quel).
12. ok (note : actions `public` sans limite de débit — voulu, le cahier interdit de limiter).
13. sonde d'une clé inconnue `[server] visitor_days` : E0130 liste les clés → `[auth] session_days = 400` (cookie du visiteur 400 jours, vérifié : Max-Age=34560000).
14. API : E0205 (`int` comparé à `id`) : colonne `totals.world int`.
15–16. ok ; `explain suggest` : `starts_with(lower(c.name))` ne présélectionnait pas → colonne `name_lc` (préfixe indexé, « Preselect by prefix »).
17. `[extensions] transaction_fuel` hors bornes : E0130, fix suivi (clé retirée, inutile hors action).
18. ok.

## Décisions
- Chiffres dérivés précalculés à l'import (tools/prep.py, Python 3 standard) : rang dans le pays, part urbaine, nombre de villes et somme urbaine du pays, plus grande ville, total, nom en minuscules, drapeau « parmi les 10 000 premières d'un tri ». Les villes ne changent jamais : un comptage de 200 000 lignes par page vue serait du gaspillage.
- Page des villes : deux vues (`all_cities` avec garde `:country is null` évaluée une fois, `country_cities` par index (country, tri)) chargées toutes deux ; une seule lit des lignes. Lingot n'utilise pas d'index pour un filtre facultatif `(:p is null or c.country = :p)` (plan : Filter).
- Nombre exact : précalculé sans `q` (totals, countries.city_count), compté avec `q` (index de trigrammes).
- Paramètres invalides de la page HTML : `else 'invalid'` sur sort/size/page et une vue `cities_meta` (drapeau `ok`), qui rendent `form-error` sans ligne (statut 200).
- Composants : écrits à la main dans un seul module `client/atlas.js` (motifs APG exigés : tablist, menu button, combobox, dialog modal) ; les composants `ui="..."` de Lingot ne suivent pas ces motifs (onglets en `<details>`, menu en popover) et leur feuille ne suit pas `data-theme`.
- Thème : table `prefs` par navigateur (`session.visitor`), lue par le gabarit commun (`coalesce(max(p.theme), 'system')`).
- Exports : `download ... through` + module Rust `atlasx` (tri, 10 000 lignes, CSV sans BOM, fins de ligne `\n`) ; `as csv` aurait écrit BOM + CRLF, ignoré le tri et dépassé 10 000 lignes.
- API `/api/cities` : vue `returns one` (count, page, array limit/offset) ; **le tri n'y est pas appliqué** (impossible : une vue `returns one` ne peut pas trier son `array` selon un paramètre ; une route n'a qu'une vue).
19. positions précalculées (8 vues `w_*`/`k_*`) : ok ; `explain` : intervalle d'index, 202 lignes au plus.
20. page branchée sur les positions : ok. 21. exports bornés par positions : ok. 22. coordonnées en français : ok.
23. budgets d'extension (`budgets_per_minute` etc.) hors bornes : E0130 ×3, fix lu (bornes 100 000 / 1 024) et appliqué : ok (24).
25. module `atlasx` reconstruit (lecture directe du JSON) : ok.

Total : 25 `lingot check` (plus ~15 `lingot explain`/`access`), 11 en échec dont 5 essais volontaires d'impasses ou de clés (E0304, E0404 ×2, E0605, E0130 sonde) et 1 attendu (gabarits non écrits). Les corrections proposées ont compilé telles quelles sauf E0540 (j'ai préféré un seul hôte de module) et E0205 (correction de principe, colonne à ajouter).

## Blocages et temps perdu
- Tri dynamique de l'API et des exports (~10 min d'essais) : impossible en Lingot (voir LIVRAISON) ; exports par module Rust (~10 min), API sans tri.
- Choix de vue selon le pays (~5 min) : gardes `Filter (once)`.
- Cookie de visiteur à 30 jours (~2 min) : `[auth] session_days`.
- Aucun autre blocage ; le harnais navigateur (client CDP en Node, axe-core pris dans le cache npm local) : ~10 min.

## Vérifications faites
- Jeu petit (3 000 villes, noms accentués, à virgule, à balisage, égalités de population) et grand (1 000 000, 200 000 dans un pays).
- 150 pages `/cities` tirées au hasard (q, pays, tri, taille, page, au-delà de la dernière) comparées à une référence Python : 0 écart. 60 exports CSV+JSON (filtres, 4 tris) et 60 appels `/api/cities` (tri par défaut) : 0 écart.
- Chrome sans tête (CDP) avec JavaScript : 68 contrôles (infobulle focus/survol/Échap, combobox, onglets flèches/Début/Fin/bouclage, proposition, notification, dialogue Tab/Maj+Tab/Échap/retour du focus, retrait, refus, menu d'export Entrée/Espace/flèches/Échap, accordéon, tiroir à 375 px, pas de défilement horizontal, thème) : tous passent.
- Sans JavaScript : 22 contrôles (liens d'export, Aller à, onglets par liens, proposition, page de confirmation, annulation, thème qui revient à l'adresse d'origine, navigation visible à 375 px) : tous passent.
- axe-core (WCAG 2.0/2.1 A et AA) sur 11 pages × thèmes clair, sombre, système sombre, et à 375 px : aucune violation.
- CSRF : sans jeton 403 `csrf`, jeton faux 403, origine étrangère 403 `origin`. Autre navigateur : page de confirmation 404, retrait forgé 404, rien supprimé. CSP `default-src 'self'` sans `unsafe-inline`. Balisage saisi affiché tel quel.
- Octets : séparateur de milliers U+202F, virgule décimale, `data-*` bruts, instants `AAAA-MM-JJTHH:MM:SSZ`.
- `run.sh import` puis `run.sh start` depuis une copie propre (`git archive`) : ok.

## Non vérifié
- La suite cachée elle-même ; axe-core sur les composants ouverts (dialogue, menu, liste de suggestions) ; un vrai lecteur d'écran ; Firefox et WebKit ; la charge avec un outil plus rapide que le client Node.

## Bilan
- Lignes écrites : `.lingot` 7 fichiers / 428 lignes ; gabarits 17 / 428 ; CSS 89 ; JavaScript 209 ; `lingot.toml` 27 ; shell 25 ; Python 150 (prep.py, gen.py) ; Rust 244 (module d'export, kit généré non compté) ; SVG 1.
- `unscoped` : 0 (aucune écriture hors du navigateur auteur ; le thème et les propositions sont rattachés à `session.visitor`).
- Fin : 2026-12-26 20:02 CET.

## Tour de correction (2026-12-26, 20:12 → 20:23, 11 min)
Essais en échec : A5-01 (375 px), F10-02 et V1-03 (API).
- A5-01 : cause trouvée en rejouant à 375 px avec un nom de pays long (absent de mes jeux synthétiques) : le `<select>` du filtre de pays prend la largeur de son option la plus longue (709 px). Correction CSS : `.field { min-width: 0; max-width: 100% }`, `select { max-width: 100% }`. Revérifié : aucune page ne déborde, avec et sans JavaScript.
- F10-02, V1-03 : l'API ignorait `sort`. Nouvelle table `orderings (k, pos, city_id)` remplie à l'import (4 tris × 1 000 000), table `sorts` (4 lignes) ; la vue `returns one` part de la ligne `sorts` où `k = coalesce(:sort, '-population')` et son `array` lit `orderings` par l'index (k, pos), jointure vers `cities`, filtres de pays et de nom, `limit/offset`. 2 `lingot check` (ok), `explain` conforme. Vérifié contre la référence : 144 appels (3 noms × 3 pays × 5 tris × première, milieu, dernière, au-delà) sur le petit jeu, 0 écart  ; grand jeu : 180 appels, 0 écart.
- Reste : lecture à froid de l'API lente sur le grand jeu (0,5 à 2,7 s ; rapide ensuite), import du grand jeu passé de ~75 s à ~2 min 20.
