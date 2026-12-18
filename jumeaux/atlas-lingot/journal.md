# Journal : Atlas en Lingot (agent A)

Début : 2026-12-17 12:03:27.

## Lectures de la documentation MCP

(taille en octets du texte rendu)

| Ressource ou outil | Octets |
|---|---|
| lingot://spec | 11 993 |
| lingot://exemples/notes | 14 452 |
| lingot://ref/vues | 5 663 |
| lingot://ref/pages | 1 424 |
| lingot://ref/expressions | 2 854 |
| lingot://recettes/tableau | 1 966 |
| lingot://recettes/listes | 2 153 |
| lingot://recettes/pagination | 1 943 |
| lingot://ref/api | 1 337 |
| lingot://ref/gabarits | 3 127 |
| lingot://recettes/verifications | 1 856 |
| lingot://ref/actions | 2 747 |
| lingot://ref/acces | 7 064 |
| lingot://ref/donnees | 2 832 |
| lingot://recettes/comptes | 1 788 |
| lingot://recettes/auth | 1 973 |
| lingot://ui | 6 100 |
| lingot://recettes/interface-riche | 1 972 |
| ui_component tabs menu dialog drawer accordion tooltip toast chart | 7 686 |
| lingot://recettes/exploitation | 4 035 |
| lingot://recettes/exports | 1 930 |
| lingot://recettes/modules-client | 1 996 |
| lingot://recettes/gabarits | 2 212 |
| lingot://recettes/fonctions | 1 933 |
| lingot://recettes/api-contrat | 1 997 |
| lingot://recettes/decimaux | 1 992 |
| lingot://recettes/extensions-vues | 3 531 |
| lingot://recettes/collections | 1 437 |
| lingot://recettes/site | 1 962 |
| ui_component paginator sort | 1 719 |
| lingot://recettes/interface | 2 290 |
| lingot://recettes/formulaires | 2 150 |
| lingot://recettes/mot-de-passe | 1 973 |
| lingot://recettes/traductions | 1 949 |
| lingot://recettes/extensions-fichiers | 3 312 |
| lingot://recettes/extensions-kit | 3 224 |
| lingot://recettes/extensions | 2 867 |
| **Total (37 lectures)** | **123 439** |

## Fil des événements

- 12:05-12:18 lecture du cahier et de la doc ; prototypes jetables hors du dépôt (`t1`, `t2`) pour trancher les points durs.
- `lingot check` prototype 1 : E0110 `offset` n'existe pas (fix : pagination par curseur). Pas de saut à la page N par curseur : **blocage de conception**, ~15 min. Contournement : positions de chaque tri (global et par pays) précalculées à l'import dans une table `ord (list_id, pos, city_id)` ; une page N se lit par `pos between (N-1)*size+1 and N*size` (plan : 203 lignes lues au plus, < 1 ms sur 1 M de villes).
- check : E0101 `references` sans `on delete` (fix appliqué tel quel, compile). E0205 `int` contre `id` (fix appliqué tel quel, compile).
- Tri natif `sort (...)` de Lingot : `?sort=-name` inverse aussi l'identifiant à égalité (vérifié par l'API) alors que le cahier veut l'identifiant croissant : écarté au profit des positions précalculées.
- Une vue choisie selon un paramètre : `load x = a(...) or b(...)` avec des règles qui lisent les paramètres (`:q is null and (session.user_id is null or session.user_id is not null)`) ; check accepte (E0508 : il faut une `login_page`, fix appliqué en changeant `login_page`).
- Propositions attachées au navigateur : Lingot n'a pas de session anonyme lisible. `auth_signup` exige l'adresse et le mot de passe en paramètres (E0217, fix compris : impossible de les tirer au hasard côté serveur). Contournement : compte anonyme créé à la première écriture, adresse unique fournie par le formulaire (aléatoire en JavaScript, compteur sans JavaScript), mot de passe constant. Vérifié : sans formulaire `auth_login` dans l'application, `/_action/auth_login` répond 404 `no_route` : personne ne peut se connecter à ce compte.
- Cookie de session de Lingot : `HttpOnly; SameSite=Lax; Max-Age=2592000` (30 jours), aucune clé de configuration pour l'allonger (E0130 liste les clés) : écart au cahier (un an).
- 12:22 : **coupure** de la session (arrêt du processus parent, pas de mon fait). Reprise le 2026-12-18 à 09:56:26. La pause (12:22 → 09:56) est retirée de la durée de développement. Le dernier fichier en cours (`client/atlas.js`) n'avait pas été écrit : réécrit à la reprise.
- Après la reprise, premier `run.sh import` + `serve` : `/cities` répond 303 vers `/`. Cause : une règle écrite comme condition implique `authenticated` (E0101 le dit : « a boolean expression (which already implies authenticated) ») ; l'aiguillage `load ... or ...` par paramètre ne marche donc que pour un visiteur connecté. **Blocage** (~10 min) ; check l'avait acceptée sans note. Contournement : une vue par cas, toutes chargées, gardées par des conditions sur les seuls paramètres (vérifier qu'elles ne lisent rien quand elles ne s'appliquent pas).
- Exports : `download ... as csv` exige, l'application étant en `[i18n] fr`, des messages d'en-tête et écrit le CSV avec `;` et virgule décimale (Excel) : contraire à l'annexe B. Choix : module d'extension Rust (`lingot ext new/build`, kit fourni) par `download ... through` pour le CSV (virgule, sans BOM, `\n`) et le JSON. Revers : Lingot type le fichier produit d'après son contenu et sert ces deux exports en `application/octet-stream`, pas `text/csv` ni `application/json` (aucun réglage) : écart connu.
- check : E0403 (`order by` d'une vue `page` doit finir par une colonne unique), fix appliqué tel quel, compile. E0607 et E0212 (curseurs de deux listes paginées d'une page) : fixes appliqués tels quels, compilent.
- Vérifié sur le grand jeu : les conditions qui ne lisent que des paramètres sont jugées une fois avant la lecture (`Filter (once)` dans `lingot explain`) : une vue gardée qui ne s'applique pas ne lit rien.
- check (reprise) : E0607 `limit`/forme `page ... max` différente entre vues d'un `or` (fixes appliqués tels quels). E0404 : un `(select count(*) ...)` ne se combine pas dans un `case` ; contourné par un seul sous-agrégat `case when ... then max(pos) else count(*) end`. E0605 (en-têtes CSV en i18n) : voie abandonnée, voir exports.
- Suggestions : `order by c.population desc` parcourait l'index de population en filtrant le préfixe (préfixe rare : 1 M de lignes). Tri écrit `0 - c.population` : lecture par l'index du préfixe puis tri en mémoire (rapide pour un préfixe rare, ~70-250 ms pour un préfixe très courant du jeu synthétique).
- Vérifications : oracle Python (144 combinaisons filtre × tri × taille × page sur le petit jeu, API et page : 0 écart ; suggestions ; navigation par curseur avec q ; pays, villes, rang, part, graphique, ordre des listes, échappement), Chrome headless piloté par CDP (47 contrôles avec JavaScript, 14 sans), curl (CSRF : jeton absent 403 `csrf`, origine étrangère 403 `origin` ; retrait par un autre navigateur : 403 `policy`, anonyme renvoyé à `/`, rien n'est retiré).
- Mesures (grand jeu, 1 M de villes, machine 4 cœurs partagée avec le client de charge en Node, 64 connexions, 4 s) : `/cities` ~1 800 req/s p99 76 ms ; page 20 000 triée ~2 300 req/s p99 41 ms ; pays FR page 7 000 tri -name ~2 300 req/s p99 41 ms ; `q=lyon` ~1 800 req/s ; `q=sant` (sous-chaîne fréquente : compte exact par balayage) 26 req/s ; ville ~3 600 req/s p99 28 ms ; pays ~3 600 req/s ; suggestion `ly` ~5 500 req/s p99 21 ms, `ka` (préfixe très fréquent) 52 req/s. Proposition : 2 ms (première, avec création du compte et hachage : 32 ms). Import du grand jeu : 67 s (préparation Python 25 s + `lingot import` 42 s, 9 M de lignes). Démarrage à froid : ~1 s. Mémoire après charge : 244 Mio RSS. Base : 823 Mio.

## Fin

Fin : 2026-12-18 10:25 (temps de développement : 12:03-12:22 puis 09:56-10:25, soit environ 50 min hors pause).

Fichiers écrits par moi (hors kit généré par `lingot ext new`) : 7 `.lingot` (435 lignes), 16 gabarits HTML (351), 1 CSS (109), 1 JavaScript (165), `lingot.toml` + `messages/fr.toml` (28), 2 Python (145 : préparation de l'import, jeu d'essai), 1 shell (26), 1 Rust (95).

`unscoped` : 2, `unscoped (seq)` sur `propose_first` et `theme_first` : le compteur qui rend unique l'adresse du compte anonyme (repli sans JavaScript) n'appartient à aucun compte.

## Tour de correction

Début : 2026-12-18 11:33:52. Tests en échec reçus : F2-18, F2-19, F3-08, F4-02, F4-03, F4-04, F4-06, F4-07, F6-10, F10-02, V1-03, V1-04, V1-05.


Lectures MCP du tour : `recettes/fichiers` (1 988 o), `ref/gabarits` (3 127, relue), `recettes/extensions-vues` (3 531, relue), `ref/expressions` (2 854, relue), `ref/pages` (1 424, relue), `recettes/extensions-fichiers` (3 312, relue), `recettes/exports` (1 930, relue). Total 18 166 o.

Vérifications du tour :
- E0130 `fuel` hors bornes (sonde à 10^12) : la correction proposée donne le plafond, 10^10 ; appliquée telle quelle, compile.
- Note de `check` : `file_bytes` au-dessus de `memory_bytes` ; `memory_bytes = 134217728`, `file_bytes = 33554432` : compile.
- E0404 : rang d'une correspondance par sous-requête comparée (pour `q` + page dans l'API). Correction proposée (`exists`, colonne seule) inapplicable à un rang : abandon.
- E0401 puis E0406 : compte de l'API par l'index de trigrammes (sous-requête sur `cities`), `scan` refusé dans une sous-requête : abandon.
- E0205 puis E0510/E0508 : `/cities/{id}` en 404 par un défaut `null` du paramètre de chemin, refusé (« a malformed path segment names no page (400) ») : abandon pour une colonne `sid` texte.
- E0101 `unique` en colonne : correction proposée (`unique (sid)` au niveau table) appliquée telle quelle, compile.

Corrections :
- Exports sur le grand jeu : 400 `too_costly`, carburant du module (10^9) épuisé à 10 000 lignes par le parcours en arbre du kit. Module réécrit (lecteur à plat des objets de `rows`, échappements `\uXXXX` et paires de substitution compris, 3 tests), `fuel` au plafond. 10 000 lignes : 0,3 s ; avec `q=an` : 2,2 s. Recoupé avec l'API page à page (défaut, `population`, `name`+`FR`) : identique.
- `page` et `size` acceptés (texte, ignorés) par les deux exports.
- `/cities/abc` et `/cities/1.5` en 404 : colonne `cities.sid` (texte, unique), lecture par `sid` ; ré-import petit et grand (48 s).
- Revérifié : oracle petit jeu (144 combinaisons, 0 écart, curseurs `q` sur les 4 tris), CDP 47/47 avec JavaScript et 14/14 sans.
- V1-03/V1-04 sondés sur le grand jeu (API et page, 4 tris, première, milieu, dernière, au-delà, avec et sans pays) : justes, environ 1 ms. Cause de l'échec non trouvée.
- Impossible : voir LIVRAISON.md (cookie d'un an, types des exports, erreur JSON d'un `download`, `q` avec numéro de page).
Fin : 2026-12-18 11:41:23
