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

## Fil des événements

- 12:05-12:18 lecture du cahier et de la doc ; prototypes jetables hors du dépôt (`t1`, `t2`) pour trancher les points durs.
- `lingot check` prototype 1 : E0110 `offset` n'existe pas (fix : pagination par curseur). Pas de saut à la page N par curseur : **blocage de conception**, ~15 min. Contournement : positions de chaque tri (global et par pays) précalculées à l'import dans une table `ord (list_id, pos, city_id)` ; une page N se lit par `pos between (N-1)*size+1 and N*size` (plan : 203 lignes lues au plus, < 1 ms sur 1 M de villes).
- check : E0101 `references` sans `on delete` (fix appliqué tel quel, compile). E0205 `int` contre `id` (fix appliqué tel quel, compile).
- Tri natif `sort (...)` de Lingot : `?sort=-name` inverse aussi l'identifiant à égalité (vérifié par l'API) alors que le cahier veut l'identifiant croissant : écarté au profit des positions précalculées.
- Une vue choisie selon un paramètre : `load x = a(...) or b(...)` avec des règles qui lisent les paramètres (`:q is null and (session.user_id is null or session.user_id is not null)`) ; check accepte (E0508 : il faut une `login_page`, fix appliqué en changeant `login_page`).
- Propositions attachées au navigateur : Lingot n'a pas de session anonyme lisible. `auth_signup` exige l'adresse et le mot de passe en paramètres (E0217, fix compris : impossible de les tirer au hasard côté serveur). Contournement : compte anonyme créé à la première écriture, adresse unique fournie par le formulaire (aléatoire en JavaScript, compteur sans JavaScript), mot de passe constant. Vérifié : sans formulaire `auth_login` dans l'application, `/_action/auth_login` répond 404 `no_route` : personne ne peut se connecter à ce compte.
- Cookie de session de Lingot : `HttpOnly; SameSite=Lax; Max-Age=2592000` (30 jours), aucune clé de configuration pour l'allonger (E0130 liste les clés) : écart au cahier (un an).
- 12:22 : **coupure** de la session (arrêt du processus parent, pas de mon fait). Reprise le 2026-12-18 à 09:56:26. La pause (12:22 → 09:56) est retirée de la durée de développement. Le dernier fichier en cours (`client/atlas.js`) n'avait pas été écrit : réécrit à la reprise.
- 10:10 premier `run.sh import` + `serve` : `/cities` répond 303 vers `/`. Cause : une règle écrite comme condition implique `authenticated` (E0101 le dit : « a boolean expression (which already implies authenticated) ») ; l'aiguillage `load ... or ...` par paramètre ne marche donc que pour un visiteur connecté. **Blocage** (~10 min) ; check l'avait acceptée sans note. Contournement : une vue par cas, toutes chargées, gardées par des conditions sur les seuls paramètres (vérifier qu'elles ne lisent rien quand elles ne s'appliquent pas).
- 10:40 exports : `download ... as csv` exige, l'application étant en `[i18n] fr`, des messages d'en-tête et écrit le CSV avec `;` et virgule décimale (Excel) : contraire à l'annexe B. Choix : module d'extension Rust (`lingot ext new/build`, kit fourni) par `download ... through` pour le CSV (virgule, sans BOM, `\n`) et le JSON. Revers : Lingot type le fichier produit d'après son contenu et sert ces deux exports en `application/octet-stream`, pas `text/csv` ni `application/json` (aucun réglage) : écart connu.
- 10:30 check : E0403 (`order by` d'une vue `page` doit finir par une colonne unique), fix appliqué tel quel, compile. E0607 et E0212 (curseurs de deux listes paginées d'une page) : fixes appliqués tels quels, compilent.
- Vérifié sur le grand jeu : les conditions qui ne lisent que des paramètres sont jugées une fois avant la lecture (`Filter (once)` dans `lingot explain`) : une vue gardée qui ne s'applique pas ne lit rien.
