# Atlas en Lingot : livraison (agent A, v01)

## Prérequis

- Le binaire Lingot (`lingot-2c574bc`), donné par la variable `LINGOT` (défaut : `lingot` du `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seulement) pour préparer l'import.
- Rien d'autre à installer : l'extension d'export (`app/ext/export.wasm`) est livrée compilée.
  Pour la reconstruire : `rustup target add wasm32-unknown-unknown`, puis `$LINGOT ext build app export` et `$LINGOT check app`.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot-2c574bc
./run.sh import /chemin/du/jeu      # vide app/data, prépare puis importe countries.csv et cities.csv
PORT=8080 ./run.sh start            # sert au premier plan (production), arrêt par SIGTERM/SIGINT
```

`import` doit se lancer serveur arrêté (il supprime `app/data/atlas.redb`). Les données restent dans `app/data/` (hors git).

Mesures relevées sur cette machine (4 cœurs), grand jeu fabriqué d'après l'annexe C
(249 pays, 1 000 000 de villes dont 200 000 dans un pays) :

| Mesure | Valeur |
|---|---|
| `run.sh import` (préparation Python + `lingot import`) | 64 s (25 s + 39 s), 1,1 Go de mémoire pour Python |
| Fichier de données | 0,9 Go |
| Démarrage à froid jusqu'à la première réponse | ≈ 130 ms |
| Mémoire du serveur après charge | ≈ 42 Mio (cache du stockage : 1/8 de la RAM au plus) |
| Villes, 4 tris, page 1 (64 connexions, client sur la même machine) | 6 150 req/s, p99 25 ms |
| Villes, pages lointaines au hasard (monde, 4 tris) | 5 250 req/s, p99 28 ms |
| Villes d'un pays de 200 000 villes, pages au hasard | 5 800 req/s, p99 26 ms |
| Page d'une ville / d'un pays | 7 300 / 7 500 req/s, p99 22 / 18 ms |
| Suggestions | 9 000 req/s, p99 16 ms |
| Proposition (POST, 64 écrivains) | serveur p95 19,5 ms, p99 31,7 ms |
| Villes filtrées par nom (`q`), première lecture | 1 ms (motif rare) à 0,4 s (motif très courant : compte exact par balayage), puis 1 ms (lecture reprise de mémoire) |

## Choix

- **Pages lointaines sans balayage** : `prepare.py` calcule la position de chaque ville dans chacun des quatre tris,
  dans le monde et dans son pays (table `ord`, 8 M lignes, `k = '<portée>:<tri>'`). La page N est une plage d'index
  de taille exacte (`lingot explain city_list` : 303 lignes lues au plus), quelle que soit sa profondeur.
- **Filtre par nom** : quatre vues à curseur (une par tri) sur l'index trigrammes de Lingot ; une seule répond,
  les autres sont écartées par un filtre « jugé une fois ». Le compte exact vient d'une vue d'agrégat.
- **Chiffres des pays** (nombre de villes, somme et maximum des populations) et **rang** de chaque ville dans son
  pays : calculés à l'import (aucun balayage à la lecture).
- **Suggestions** : plage d'index sur `name_lower` triée en mémoire ; pour les préfixes partagés par plus de 1 000
  villes, les dix premières sont précalculées (`hot_prefixes`) et choisies par la règle d'accès (`or`).
- **Interface** : HTML et CSS écrits à la main (7 Ko de CSS), un module client `atlas.js` (9,7 Ko, 3,4 Ko gzip) qui
  ajoute les comportements APG (onglets, bouton de menu, dialogue et tiroir modaux avec focus bouclé, infobulle,
  combobox, notification, thème). Sans JavaScript tout marche par liens et formulaires. Les composants `ui=` de Lingot
  n'ont pas servi : ils ne posent pas les rôles et testids exigés (onglets en `<details>`, graphique généré sans
  `data-city-id` par barre, infobulle qui nomme au lieu de décrire).
- **Thème** : préférence rangée par navigateur (`session.visitor`), lue par le gabarit commun : `data-theme` est
  dans le HTML rendu, sans éclair. Le formulaire porte le jeton CSRF de Lingot (non exigé, sans gêne).
- **Propositions** : attachées au navigateur par `session.visitor` (cookie `lingot_anon`, HttpOnly, 400 jours par
  `[auth] session_days = 400`). Retrait : règle `exists (... k.visitor = session.visitor)` ; la page de confirmation
  d'un autre navigateur répond 404.
- **Exports** : extension Rust `export.wasm` (`download ... through`) qui écrit le CSV et le JSON et borne à
  10 000 lignes ; Lingot n'a pas d'export JSON intégré et son `as csv` ne borne pas.
- **CSRF** : jeton de Lingot sur tout formulaire `lingot-action`, vérification de l'origine ; CSP de Lingot
  (`default-src 'self'`, aucun script en ligne).
- `unscoped` : 0.

## Écarts connus au cahier

- **Filtre `q` + page tapée à la main** : avec un filtre de nom, la pagination suit un curseur porté dans l'URL
  (`page=N&qna_cursor=…`) ; les liens précédent/suivant, le rechargement et le partage de l'adresse rendent la même
  vue, mais `?q=…&page=N` (N > 1) sans curseur rend zéro ligne. Cause : une vue `numbered` refuse `page` > k (400)
  même écartée par son filtre, et un `or` impose le même `numbered` à toutes ses vues ; or les pages sans filtre vont
  jusqu'à 40 000.
- **API `/api/cities` avec `q`** : compte exact, mais seule la page 1 a des lignes (au-delà : `rows` vide) ; lente
  sur le grand jeu (≈ 3 s, lecture de toute la portée). Sans `q` : exacte et rapide.
- **Erreurs de l'API** pour un entier mal écrit (`page=abc`) : `{"error": {"code": "invalid", "param": "page",
  "expected": "int"}}` (clés en plus, posées par Lingot).
- **Propositions d'une ville** : les 1 000 plus récentes (borne d'une vue `limit`).
- **Export avec `q` sur le grand jeu** : Lingot lit toutes les lignes correspondantes avant que l'extension n'en garde
  10 000 (jusqu'à 2 s pour un motif courant).

Corrigé au tour de correction (26 déc.) : séparateur des milliers U+202F (`fr()`), espace insécable avant
« Md / M / k » ; infobulle réduite à la valeur exacte ; `/cities/abc`, `/cities/0` → 404 (colonne `sid` texte unique,
réimport nécessaire) ; garde-fou `html,body{overflow-x:clip}` et infobulle alignée à droite pour 375 px.
Toujours ouvert : `q` + page tapée (page et API), voir plus haut.

8. Une vue `numbered` rend 400 pour `page` hors de 1..k même quand sa règle l'écarte, et `page` doit venir du
   paramètre `page` de la page (E0212) : on ne peut pas réserver la numérotation au seul cas filtré.

## Manques de Lingot rencontrés

1. Pagination par numéro bornée à `numbered k` (k × taille ≤ 100 000) et incompatible, dans une même page, avec des
   vues non numérotées (E0607) : il a fallu précalculer les positions.
2. `array(...)` à borne littérale et sous-total exigeant une égalité avec la ligne : une réponse
   `{"count", "page", "rows"}` paginée et filtrée ne s'écrit pas en une vue.
3. Pas de type flottant : `lat`/`lon` rangés en `json` pour sortir des nombres dans l'API.
4. Pas d'export JSON intégré ; `as csv` sans borne de lignes (et avec BOM) : extension wasm nécessaire.
5. Routeur : un `download ... through` déclaré après la page `/cities/{id}` était servi par cette page (400) ;
   déclaré avant, il passe (un `download ... as csv` n'avait pas ce défaut).
6. `login_page` obligatoire même sans comptes (E0508).
7. Pas de condition sur un littéral seul pour borner une table (`o.k = '*:-population'` : E0401, `scan` exigé).

## Non vérifié

- La suite de tests cachée elle-même ; les mesures du banc (charge mesurée ici avec un client Node sur la même
  machine, qui consomme lui-même un cœur).
- Navigateurs autres que Chrome.
