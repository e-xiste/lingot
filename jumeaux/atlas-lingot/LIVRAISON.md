# Atlas en Lingot : livraison

## Prérequis

- Le binaire Lingot (variable `LINGOT`, défaut : `lingot` dans le `PATH`).
- Python 3 (bibliothèque standard seule) pour préparer l'import.
- Rien d'autre à l'exécution : le module d'export `app/ext/exports.wasm` est livré compilé. Le reconstruire (facultatif) : Rust stable avec la cible `wasm32-unknown-unknown`, puis `lingot ext build app exports && lingot check app`.

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import <dossier>   # vide data/, prépare et charge countries.csv et cities.csv
LINGOT=/chemin/lingot PORT=8080 ./run.sh start    # serveur de production au premier plan
```

Les données vont dans `data/atlas.redb` (hors git). `tools/gen.py <dossier> <n> [n_gros_pays]` fabrique un jeu d'essai.

## Choix

- **Pages numérotées sans OFFSET.** Lingot n'a pas d'`offset` (E0110) ni de fonction de fenêtre. L'import (`tools/prep.py`) précalcule, pour chaque tri (`name`, `-name`, `population`, `-population`, identifiant croissant à égalité) et chaque portée (tous les pays, chaque pays), la position de chaque ville (`ord`) et la taille de la liste (`lists`). Une page N, même lointaine, se lit par intervalle de positions : ~200 lignes lues au plus, < 1 ms. Le rang dans le pays, la part urbaine, les compteurs du pays et la plus grande ville (échelle du graphique) sont aussi calculés à l'import.
- **Filtre `q`** (sous-chaîne, sans casse) : une vue `page` par tri, gardée par des conditions sur les seuls paramètres (Lingot ne lit rien quand elles sont fausses), index de trigrammes ; le compte exact par une vue d'agrégat. La pagination avec `q` passe par le curseur signé de Lingot, porté par les liens « page suivante / précédente ».
- **Propositions rattachées au navigateur** : Lingot n'expose pas de session anonyme. Au premier envoi (proposition ou thème), l'action crée un compte anonyme (`auth_signup`) et ouvre sa session (cookie `HttpOnly`) ; l'adresse est tirée au hasard par le module JavaScript, ou prise d'un compteur sans JavaScript ; le mot de passe est constant mais aucune page n'offre `auth_login` (la route n'existe pas : 404), donc personne ne peut se connecter à ce compte. Retrait : règle `exists (... owner = session.user_id)`, `delete ... and owner = session.user_id`.
- **Thème** : retenu dans la table `visitors` du compte anonyme et posé par le serveur sur `<html data-theme>` (aucun éclair) ; sans JavaScript, formulaire et bouton `theme-submit`, retour à la page d'origine.
- **Composants** : balisage écrit à la main selon l'APG (onglets en liens `?tab=`, bouton de menu, dialogue modal, tiroir, combobox, infobulle, notification `role="status"`, accordéon en `details/summary`, graphique SVG rendu par le serveur + tableau). Un seul module client déclaré (`client/atlas.js`, 9,6 Ko, 3,5 Ko gzip) ajoute le clavier et l'ARIA dynamique ; tout marche sans lui. Les composants `ui="..."` de Lingot n'ont pas été pris : ils ne posent pas les `data-testid` sur les éléments qu'ils génèrent ni les rôles `tablist`/`menu` exigés.
- **Nombres** en français par `{{t}}` (`[i18n] languages = "fr"`) : espace fine insécable, virgule décimale.
- **Exports** : module d'extension Rust (`download ... through`), CSV à virgules sans BOM, JSON `{"rows": [...]}`, 10 000 lignes au plus.
- Sécurité : jeton CSRF et contrôle d'origine de Lingot, CSP `default-src 'self'` (aucun script en ligne), sortie échappée, aucun SQL écrit à la main.

## Écarts connus au cahier

1. **Cookie de session : 30 jours** (`Max-Age=2592000`), fixé par Lingot, sans réglage ; le cahier demande au moins un an.
2. **Exports servis en `application/octet-stream`** (Lingot type le fichier produit par un module d'après son contenu), pas `text/csv` / `application/json`. `Content-Disposition: attachment` est bien posé. (`download ... as csv` aurait donné un CSV à `;` et virgule décimale à cause de `[i18n] fr`.)
3. **`q` et page lointaine** : la page HTML pagine avec `q` par les liens (curseur) ; une adresse `/cities?q=...&page=N` tapée directement (N > 1, sans curseur) montre zéro ligne. L'API `/api/cities?q=...` rend un `count` exact mais seulement les premières lignes (jusqu'à 100, page 1) : sans OFFSET ni curseur dans le contrat, pas de saut.
4. *(Corrigé au tour de correction : `/cities/abc` répond 404, par une colonne `sid` texte unique.)*
5. `size` hors 1..100 avec `q` vide : la page de `form-error` est rendue ; `size=0` ou `size=1000` sur la page HTML passent par le paramètre implicite `limit` des vues paginées et peuvent répondre 400 au lieu de la page avec `form-error`.
6. Un retrait forgé par un navigateur sans compte est renvoyé (303) vers `/` (page de connexion configurée) au lieu d'un 403 ; un navigateur qui a un compte reçoit 403. Rien n'est jamais retiré.
7. Sans JavaScript, deux premiers envois simultanés depuis deux navigateurs neufs peuvent tirer la même adresse du compteur : le second reçoit `form-error` (« renvoyez le formulaire »). Limite d'inscriptions de Lingot : 1 000 par minute et par client (plafond de la configuration).
8. Performance : le compte exact d'un `q` fréquent (sous-chaîne présente dans des dizaines de milliers de noms, ou de 2 caractères) balaie la table (~150-400 ms sur 1 M de villes) ; idem l'API `q` (balayage des positions). Une suggestion sur un préfixe très fréquent trie en mémoire toutes les villes du préfixe.

## Non vérifié

- axe-core n'était pas disponible hors ligne : accessibilité vérifiée à la main (rôles, noms, contrastes des deux thèmes calculés sur les couleurs choisies, focus visible), pas par l'outil.
- Firefox/WebKit : seul Chrome headless (CDP) a été utilisé.
- Mesures de charge faites avec un petit client Node sur la même machine (4 cœurs partagés) : indicatives.

## Manques de Lingot rencontrés

- Pas d'`OFFSET` ni de fenêtrage : pagination numérotée et rang impossibles sans précalcul.
- Une règle conditionnelle implique `authenticated` : l'aiguillage `load ... or ...` par paramètre ne sert pas les visiteurs anonymes (check l'accepte sans note).
- Pas de session anonyme lisible ni de cookie applicatif ; durée de session non réglable.
- `sort (...)` natif : le sens décroissant inverse aussi l'identifiant de départage.
- `as csv` impose `;` et virgule décimale en français ; le fichier d'un module n'a pas de type déclarable.
- `limit n` d'un `array` est littéral ; un partiel ne reçoit qu'une ligne, pas une valeur.

## Tour de correction : ce qui reste impossible avec Lingot, et pourquoi

Corrigé : exports sur le grand jeu (carburant du module épuisé à 10 000 lignes : module réécrit sans arbre JSON, `fuel` au plafond 10^10), paramètres `page` et `size` acceptés et sans effet sur les exports, `/cities/abc` en 404.

Reste impossible :

- **F6-10, cookie d'un an.** Le seul cookie est la session de Lingot (`lingot_session`, HttpOnly, 30 jours). Aucune clé de configuration ne règle sa durée (E0130 liste les clés de `[auth]`) et une application ne pose aucun cookie à elle.
- **F4-02/F4-03, `text/csv` et `application/json`.** Un `download ... through` sert le fichier rendu par un module avec un type lu au contenu (`application/octet-stream` pour du texte), sans déclaration possible. `download ... as csv` aurait le bon type mais écrit `;` et la virgule décimale en `[i18n] fr` : contraire à l'annexe B.
- **F4-07, erreur JSON des exports.** Un `download` répond comme une page (recette `exports` : « réponses d'une page ») : 400 avec en-tête `X-Lingot-Error: invalid` mais un corps HTML. Seul `expose` rend `{"error": {"code": ...}}`, et `expose` ne sert pas de fichier.
- **F2-18/F2-19/F10-02, `q` avec un numéro de page.** Sans `OFFSET`, sans fonction de fenêtre, et sans sous-requête comparable (E0404 : « cannot be compared ... or used in a condition »), le rang d'une ville parmi les correspondances d'un `q` arbitraire ne se calcule pas ; les positions précalculées ne valent que sans `q`. La page HTML pagine `q` par curseur signé (liens `page-next`/`page-prev`, rechargeables), mais `/cities?q=...&page=N` tapé à la main et `/api/cities?q=...&page=N` (N > 1) rendent zéro ligne. Une fonction d'extension ne peut pas trancher non plus : ses arguments excluent les sous-requêtes.
- **Lenteur de l'API avec `q`** sur 1 M de villes (~3 s) : une sous-requête ne peut pas déclarer `scan` (E0406), le compte passe donc par les 1 M positions de la liste et non par l'index de trigrammes.
- **V1-03/V1-04** : sur mon grand jeu (1 M), tous les tris, première page, page du milieu, dernière page et au-delà, par l'API et par la page, rendent les bonnes lignes en 1 ms environ (vérifié contre l'ordre attendu). Je n'ai pas trouvé la cause de l'échec ; si ces tests passent par `q` avec un numéro de page, c'est la limite ci-dessus.
