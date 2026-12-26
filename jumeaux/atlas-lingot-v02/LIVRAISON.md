# Atlas en Lingot : livraison (agent A, v02)

## Prérequis

- Le binaire Lingot, donné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`). Testé avec `lingot-f85808a`.
- `python3` (3.8 ou plus, bibliothèque standard seule) pour préparer les CSV à l'import.
- Rien d'autre à l'exécution : le module d'export `app/ext/atlas.wasm` est livré construit. Pour le reconstruire : Rust stable, cible `wasm32-unknown-unknown`, puis `$LINGOT ext build app atlas`.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot
./run.sh import /chemin/des/csv     # vide data/, prépare les CSV (prep.py), lingot import, compact
PORT=8080 ./run.sh start            # lingot serve app --port $PORT, au premier plan, mode production
```

Les données vivent dans `data/atlas.redb` (hors git). Grand jeu (249 pays, 1 000 000 de villes) : import en 65 s sur la machine de test (préparation Python 18 s, `lingot import` 44 s), base de 820 Mio.

## Choix

- **Rangs précalculés à l'import.** Une ville ne change jamais (une proposition ne la modifie pas). `prep.py` range chaque ville dans 8 listes : 4 tris (`-population`, `population`, `name`, `-name`, égalités par id croissant) × (tous les pays, son pays). Table `ord (b, r, city_id)` indexée par `(b, r)`, table `buckets` avec l'effectif exact de chaque liste. La page N d'une liste sans filtre de nom est une plage d'index : coût constant, page 40 000 comprise, et le nombre de résultats est lu, pas compté.
- **Filtre de nom (`q`).** `contains(lower(name), lower(trim(q)))`, index de trigrammes de Lingot. Le compte exact se fait par la même recherche ; Lingot garde en mémoire une lecture coûteuse tant qu'aucune écriture ne touche la table.
- **Suggestions.** Colonne `lname` (minuscules simples, calculée à l'import) : `starts_with` y est présélectionné par l'index.
- **Paramètres refusés sans page 400.** Les entiers mal écrits (`2.0`, `2e1`, ` 3`) passent par `else 'invalid'` ; les autres règles (taille, page < 1, tri, pays, longueur de q) par une vue de drapeaux. Le gabarit affiche `form-error` et aucune ligne ; chaque vue de lignes est gardée par les mêmes conditions et ne lit rien.
- **Composants.** HTML écrit à la main avec les rôles APG (onglets, menu, dialogue, combobox, infobulle, statut) et un seul module client (`app/client/atlas.js`, 10,6 Ko, 3,6 Ko compressé) ; feuille de style à moi (`app/static/app.css`, 7,6 Ko). Les composants `ui="..."` de Lingot suivent d'autres motifs : onglets en `<details>`, menu en popover sans `role="menu"`, infobulle dans le nom du bouton.
- **Thème.** Table `prefs` par navigateur (`session.visitor`, cookie `HttpOnly` de Lingot, 400 jours), lue par le gabarit commun : `data-theme` est dans le HTML du serveur. Avec JavaScript, le choix s'applique tout de suite et s'enregistre par `lingot.act` ; sans, par le formulaire, qui revient à la page.
- **Propositions.** Attachées à `session.visitor` ; le retrait est refusé (403) à tout autre navigateur, page de confirmation comprise. Jeton CSRF posé par Lingot sur chaque formulaire qui écrit ; la CSP de Lingot interdit le script en ligne.
- **Exports.** `download ... through` un module Rust (`app/ext-src/atlas`) : CSV sans BOM au format de l'annexe C, JSON `{"rows": [...]}`, coupés à 10 000 lignes, en pièce jointe.
- **API `/api/cities`.** Plusieurs vues sur une route ; la règle de chacune lit `session.visitor` (nul sous `/api/`) et les paramètres, ce qui choisit la vue : rangs sans `q`, une vue par taille avec `q`.

## Écarts connus au cahier

- **Filtre `q`, page N tapée dans l'adresse.** Dans le mode `q`, la page suivante et la précédente se suivent par les liens (curseur de Lingot) ; une adresse `?q=…&page=3` tapée sans curseur montre zéro ligne (le nombre de résultats reste exact). Sans `q`, toute page N est servie directement.
- **Lien « page précédente » en mode `q`** : exact pour la page 2 et pour la page juste quittée ; plus loin en arrière, il mène à la page N−1 sans curseur (zéro ligne).
- **API `/api/cities` avec `q`** : `count` exact, `rows` de la page 1 seulement (page > 1 : `rows` vide).
- **Export avec `q`** : coupé à 10 000 lignes par le module, mais toutes les villes trouvées sont lues avant ; un `q` très fréquent sur le grand jeu est lent (1 à 2 s).
- **Propositions d'une ville** : les 1 000 plus récentes sur la page (borne d'une vue `limit` de Lingot).
- Erreurs JSON : `{"error": {"code": "invalid"}}` ; pour un paramètre mal typé, Lingot ajoute `param` et `expected` dans l'objet `error`.

## Manques de Lingot rencontrés

- Pas de pagination par numéro de page sur un résultat filtré sans valider les paramètres implicites (`page`, `sort`, `limit`) avant toute garde : une vue paginée chargée par la page rend toute la page 400 même quand elle ne sert pas. D'où les 12 vues à curseur.
- Pas d'`offset` ni de `limit` variable dans un `array(...)` : la réponse `{"count", "page", "rows"}` filtrée par `q` ne sait servir que la page 1.
- Pas de type flottant : `lat`/`lon` rangés en `json` pour sortir des nombres JSON, et leur forme française (`45,7578`) calculée à l'import.
- Pas de formatage de nombre dans les gabarits : fonctions `fr()` et `abbr()` écrites dans la source.
- `download ... as csv` ajoute un BOM et des fins CRLF, et ne sait pas couper à N lignes : d'où le module d'extension.
- Le cookie de navigateur (`lingot_anon`) suit `[auth] session_days` (30 jours par défaut) : relevé à 400 pour tenir « au moins un an ».

## Ce que je n'ai pas vérifié

- La suite de tests cachée elle-même ; axe-core a été passé (règles WCAG 2.1 A et AA) sur les pages principales en clair et en sombre, à 1280 et 375 px.
- La concurrence d'écriture au-delà de quelques envois simultanés.

## Mesures relevées (machine de test, 4 cœurs, client de charge Node sur la même machine)

Grand jeu généré (1 000 000 de villes dont 203 137 en FR), 64 connexions, 5 s par adresse :

| Adresse | req/s | p50 | p99 |
|---|---|---|---|
| `/cities` | 6 324 | 9,9 ms | 20,8 ms |
| `/cities?sort=name` | 6 093 | 10,3 ms | 20,8 ms |
| `/cities?sort=population&page=30000` | 5 960 | 10,5 ms | 22,1 ms |
| `/cities?country=FR&sort=-name&page=5000` | 5 961 | 10,4 ms | 22,4 ms |
| `/cities?q=ba` (158 022 résultats) | 5 544 | 10,0 ms | 24,5 ms |
| `/cities?q=lyon&sort=name` | 6 083 | 9,5 ms | 22,9 ms |
| `/cities/{id}` | 7 628 | 8,6 ms | 17,8 ms |
| `/countries/FR` | 9 006 | 6,2 ms | 16,3 ms |
| `/api/cities/suggest?q=pa` | 9 365 | 6,0 ms | 15,2 ms |
| envoi d'une proposition (POST, 303) | 6 488 | 8,0 ms | 24,5 ms |

Le client Node, sur les mêmes cœurs, plafonne vers 6 000 à 9 000 req/s : ces percentiles mesurent surtout la file d'attente. Requête seule : 1 à 2 ms par page ; premier `q` fréquent non encore lu, 0,2 à 0,35 s (compte exact sur 1 M de lignes), puis repris de mémoire. Démarrage à froid jusqu'au premier 200 : 66 ms ; mémoire résidente au démarrage : 22 Mio.
