# Atlas en Lingot (v03) : livraison

## Prérequis

- Le binaire `lingot` (testé : `lingot-72f58cc`), donné par la variable `LINGOT` (chemin **absolu**) ou présent dans le `PATH`.
- `python3` (3.8 ou plus, bibliothèque standard seule) : préparation des CSV à l'import.
- `sh`, `mktemp`. Rien d'autre à l'exécution : le module d'extension `app/ext/atlasx.wasm` est livré construit.
- Pour reconstruire ce module seulement : Rust stable et la cible `wasm32-unknown-unknown`, puis `lingot ext build app atlasx`.

## Commandes

```sh
LINGOT=/chemin/absolu/lingot ./run.sh import /chemin/du/jeu   # vide la base, prépare et charge countries.csv, cities.csv
LINGOT=/chemin/absolu/lingot PORT=8080 ./run.sh start          # serveur de production au premier plan
```

Les données vont dans `data/` (hors de git). Grand jeu (1 000 000 de villes) : environ 2 min 20 d'import sur cette machine (préparation Python, puis `lingot import` ~67 s pour les villes et les 4 000 000 de positions de l'API).

## Organisation

- `app/schema.lingot` : pays, villes, propositions, préférences de thème, totaux.
- `app/views.lingot`, `app/positions.lingot`, `app/api.lingot`, `app/exports.lingot`, `app/actions.lingot`, `app/pages.lingot`.
- `app/templates/` : gabarit commun, pages, partiels d'onglets et de lignes.
- `app/client/atlas.js` : un seul module (11,6 Ko, 3,9 Ko gzip) qui améliore tous les composants.
- `app/static/app.css` : feuille de l'application (7,2 Ko), thèmes clair et sombre.
- `app/ext-src/atlasx/` : module Rust des exports (tri, 10 000 lignes, CSV et JSON).
- `tools/prep.py` : précalculs d'import ; `tools/gen.py` : fabrique un jeu d'essai (`gen.py <dossier> <villes> [villes du grand pays]`).

## Choix

- **Précalculs d'import** (les villes ne changent jamais) : rang dans le pays, part urbaine, nombre de villes et somme urbaine du pays, plus grande ville (graphique), total, nom en minuscules (préfixe des suggestions), coordonnées écrites en français, et la **position de chaque ville dans les quatre tris**, au monde et dans son pays. Sans filtre de nom, la page N se lit par un intervalle d'index de positions : page 39 999 en ~1 ms à froid, au lieu de sauter 1 000 000 de lignes (1,3 s).
- **Filtre de nom** : `contains(lower(name), lower(q))` sur l'index de trigrammes de Lingot ; pagination par numéro (`numbered`), tri déclaré `sort (name, population)`. Le nombre exact est précalculé sans `q` et compté avec `q`.
- **Une vue par cas** (monde ou pays, tri) : Lingot n'indexe pas un filtre facultatif `(:country is null or c.country = :country)` ; chaque vue porte des gardes sur les paramètres, évaluées une fois (`Filter (once)`), et une seule lit des lignes. Les lectures sont gardées en mémoire par Lingot tant que la table n'est pas écrite (une proposition n'invalide pas les villes).
- **Paramètres refusés** sur `/cities` : la page répond 200 avec `form-error` et aucune ligne. API et exports : 400 `{"error": {"code": "invalid"}}` (`[api.errors] invalid_param = "invalid"`).
- **Composants** écrits à la main dans `client/atlas.js` selon les motifs APG du cahier (tabs, menu button, dialog modal avec piège du focus, combobox, tooltip, status). Sans JavaScript : liens `?tab=`, liste de liens d'export, page de confirmation, navigation visible, formulaire « Aller à » vers `/cities?q=`, notification fixe. Les composants `ui="..."` de Lingot n'ont pas servi : onglets en `<details>`, menu en popover sans `role="menuitem"`, feuille qui ne suit pas `data-theme`.
- **Propositions** : colonne `visitor default session.visitor` (cookie `lingot_anon`, `HttpOnly`, 400 jours par `[auth] session_days = 400`). Retrait : règle `exists (... r.visitor = session.visitor) else not_found` ; page de confirmation 404 pour un autre navigateur. CSRF : jeton et contrôle de l'origine posés par Lingot.
- **Thème** : préférence par navigateur dans `prefs`, lue par le gabarit commun ; `<html data-theme>` rendu par le serveur ; formulaire sans JavaScript qui revient à la page d'origine (adresse complète).
- **Exports** : `download ... through` vers le module `atlasx` (le tri n'est pas transmis à une vue d'export par Lingot) ; sans filtre, la vue ne lit que les villes parmi les 10 000 premières d'un des quatre tris (positions précalculées). CSV UTF-8 sans BOM, fins de ligne `\n`, guillemets doublés.
- Aucune limite de débit (cahier, 4) ; budgets d'extension relevés au maximum.

## Mesures relevées (cette machine, 4 cœurs, client Node sur la même machine)

- Grand jeu, 64 connexions, mélange page des villes (chaque tri, avec ou sans pays, avec nom), pages lointaines, ville, pays, suggestions : ~2 300 req/s ; p50 ~27 ms, p99 ~90–110 ms pour la page des villes, ~41 ms ville et pays, ~25 ms suggestions. Le client Node plafonne lui-même vers 6 700 req/s sur un fichier statique : ces chiffres mesurent surtout le partage des 4 cœurs.
- À froid (une requête) : page des villes sans filtre de nom, toute page : ~1 ms ; avec un nom fréquent (bigramme présent dans 30 % des noms) : 200–450 ms (comptage exact), puis ~1 ms (lecture gardée).
- Proposition : ~1 ms. Démarrage à froid (grand jeu) : première page servie en ~35 ms. Mémoire : ~390 Mo sous charge (cache du stockage de Lingot, 1/8 de la mémoire, plafonné à 512 Mo ; `LINGOT_CACHE_MB` le réduit).
- Poids des pages (cache vide, tout compris) : 6 à 15 Kio.

## Écarts connus au cahier

- Liste des pays du filtre : bornée à la largeur de l'écran (`select { max-width: 100% }`), sinon un nom long de pays élargissait la page des villes au-delà de 375 px (corrigé au tour de correction).

- `GET /api/cities` (tour de correction) : trié selon `sort` grâce à une table `orderings` (position de chaque ville dans chacun des quatre tris, 4 000 000 de lignes) ; la ligne de `sorts` choisie par le paramètre désigne l'ordre que l'`array` suit par l'index (k, pos). Coût : import du grand jeu ~2 min 20 (au lieu de ~75 s) ; lecture à froid 0,5 à 2,7 s (comptage exact sur 1 000 000 de villes, saut par `offset`, filtre de pays ou de nom appliqué ville par ville), ~1 ms ensuite (lecture gardée).
- Export avec un filtre de nom très fréquent (> ~250 000 villes) : peut dépasser le carburant du module (`too_costly`).
- Minuscules : celles de Lingot (`lower`) et de Python pour le préfixe des suggestions (conversion complète, pas « simple » ; diffère pour de rares caractères comme `İ`).
- Le bouton `toast-close` sans JavaScript recharge la page sans la notification (un formulaire GET) ; avec JavaScript il masque la zone.

## Manques de Lingot rencontrés

- Choisir une vue selon un paramètre : `load a() or b()` ne choisit que par règle d'accès ; une règle ne peut pas dépendre d'un paramètre seul (E0304). Contournement : charger toutes les vues avec des gardes `Filter (once)`.
- Filtre facultatif sur une égalité (`:p is null or c.col = :p`) jamais servi par un index.
- Tri dynamique hors d'une vue `page ... sort (...)` : ni dans un `array` (API paginée `count/page/rows` : contourné par une table d'ordres corrélée à une ligne choisie par le paramètre), ni dans un `download` (E0605).
- `download ... as csv` : BOM et CRLF imposés, pas de borne de lignes (10 000) : il a fallu un module Rust.
- Nom des paramètres implicites imposé (`limit`, pas `size`) pour une vue paginée exposée.
- Page d'erreur 404 : exige une `login_page` à gabarit même sans comptes (contourné par `login_page = "/about"`).
- Durée du cookie de visiteur non documentée : elle suit `[auth] session_days` (trouvée en sondant les clés de `lingot.toml`).
- Pas de type flottant : coordonnées en `json` (nombre rendu tel quel par l'API) plus une copie texte pour l'affichage français.
