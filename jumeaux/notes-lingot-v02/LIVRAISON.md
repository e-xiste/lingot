# Notes en Lingot : livraison (agent A, v02)

## Prérequis

- Le binaire `lingot` (essayé : `lingot-e836777`), donné par la variable `LINGOT` (défaut : `lingot` du `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seule) pour convertir les CSV de l'annexe C.
- Rien d'autre à l'exécution. Le module d'extension `app/ext/textes.wasm` est livré construit ; le reconstruire demande Rust et la cible `wasm32-unknown-unknown` (`lingot ext build app textes`, puis `lingot check app`).

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import /dossier/des/csv   # vide data/ puis charge l'annexe C
LINGOT=/chemin/lingot PORT=8080 ./run.sh start          # production, au premier plan
```

- `import` supprime `data/` (base redb, fichiers joints, sessions, jetons), convertit les cinq CSV en un CSV par table (`outils/convertir.py`), puis lance `lingot import app --dir`.
- `start` lance `lingot serve app --port $PORT` (mode production : pas de rechargement, caches actifs). Arrêt : SIGTERM ou SIGINT.
- Données : `data/notes.redb`, hors de git.

## Mots de passe importés

`[auth] import_password_cost = "reduced"` : les mots de passe de `users.csv` sont hachés à l'import à un coût réduit (40 fois plus rapide, 7,8 s pour 50 000 comptes) et rehachés au coût normal à la première connexion réussie de chaque compte. Une inscription hache au coût normal de Lingot.

## Choix

- Toute la logique d'accès passe par `members` (owner compris) ; règles `is_member(...) else not_found and <rôle>` : 404 pour un non-membre, 403 pour un membre sans le droit, sur les pages comme sur l'API. Aucun bouton ni champ n'est rendu pour un rôle qui n'y a pas droit.
- Codes d'erreur de l'annexe B : les `check` rendent `invalid`, `not_found` (404), `conflict` (409) ; les codes propres à Lingot sont renommés par `[api.errors]` (`invalid_param`, `invalid_cursor`, `invalid_json` → `invalid`, `unauthenticated` → `unauthorized`...).
- Compteurs tenus par les actions, dans leur transaction : `notebooks.note_count`, `notebook_keywords.note_count` (notes par mot-clé et par carnet). Rien n'est recompté à la lecture : la page du carnet de 200 000 notes lit 20 notes et ses mots-clés.
- Filtre par mot-clé servi par l'index de `note_keywords` (qui recopie carnet, épingle et date de sa note) ; filtre par épingle et ordre « épinglées, date, id » servis par l'index de `notes`.
- Versions dans `note_versions` ; contrôle de version en tête de l'action, dans la transaction : sur N modifications simultanées de la même version, une seule réussit (vérifié à 16).
- Recherche par sous-chaîne (`contains_all` sur une colonne `search` = titre et texte en minuscules), triée par date. Deux plans, choisis par la règle de la vue : un compte membre d'un carnet de 10 000 notes ou plus parcourt la table entière dans l'ordre des dates avec présélection par trigrammes (un mot rare répond en 1 à 2 ms) ; les autres parcourent leurs carnets un à un.
- Fonctions d'extension (module `textes`, Rust compilé en wasm, 4 fonctions) pour ce que les expressions de Lingot n'écrivent pas : « toute lettre Unicode » d'un mot-clé, liste JSON de mots-clés de l'API (minuscules, doublons fusionnés, 10 au plus), nom de fichier sans chemin, « 1 à 5 mots de 2 caractères au moins » du terme de recherche de la page.
- Interface : composants `ui=` de Lingot (thème aura, couleur indigo, sombre automatique), aucun JavaScript ; tout fonctionne sans JavaScript. Les champs n'ont ni `type="email"`, ni `type="date"`, ni `maxlength`, ni `required` : la validation du navigateur bloquerait l'envoi et donc le `form-error` attendu.
- Sécurité (fournie par Lingot) : jeton CSRF sur chaque formulaire, en-tête CSP `default-src 'self'; frame-ancestors 'none'`, cookies `HttpOnly`, sortie échappée, mots de passe hachés, aucune requête construite à l'exécution. Pas de limite de débit ajoutée : `login_attempts_per_minute` et `signups_per_minute` sont au plafond (1 000), les budgets d'extension aussi.

## Mesures (machine de l'essai, 4 cœurs, 15 Gio ; client Python sur la même machine)

Grand jeu généré d'après l'annexe C (`outils/generer.py`) : 50 000 comptes, 100 000 carnets, 300 000 membres dont 5 000 dans le carnet 1, 1 000 000 de notes dont 200 000 dans le carnet 1 (texte de 450 caractères en moyenne), 1 500 000 mots-clés.

| Mesure | Valeur |
|---|---|
| Import du grand jeu (`run.sh import`) | 3 min 18 s (conversion Python 41 s, `lingot import` 157 s), 3,7 Gio de mémoire au plus, base de 2,7 Gio |
| Démarrage à froid sur le grand jeu | 73 ms jusqu'à la première réponse ; 23 Mio de mémoire au démarrage |
| Page du carnet de 200 000 notes, 64 connexions | 8 600 req/s, p99 11,7 ms |
| Page d'une note (notes tirées au hasard), 64 connexions | 13 200 req/s, p99 6,5 ms |
| Liste de mes carnets, 64 connexions | 14 400 req/s, p99 5,2 ms |
| Recherche (4 000 termes variés, un tiers introuvables), membre du gros carnet, 64 connexions | 2 700 req/s, p99 44,6 ms |
| Modifier une note (PUT, carnet de 200 000 notes), 64 connexions | 1 430 écritures/s, p50 12 ms, p90 19 ms, p99 1,2 s (voir manques) |
| Mémoire du serveur après ces charges | 390 Mio |
| Poids : page du carnet 21 Ko (2,5 Ko gzip), page d'une note 9 Ko, feuille de style 27,5 Ko (5 Ko gzip), aucun JavaScript | |

Les débits sont bornés par le client de charge (Python, un cœur) : ils sont des minima.

## Écarts connus au cahier

- API `GET /api/search` : un mot d'un caractère est refusé s'il est ASCII ou lettre latine accentuée et séparé par des espaces (fonction `short_word`) ; un tel mot non latin, ou séparé par une tabulation ou un saut de ligne, passe encore (la page `/search` refuse tous les cas, par la fonction d'extension) : une vue de Lingot ne découpe pas un texte et n'appelle pas d'extension dans un `check`.
- Formulaires : le carnet d'une note créée s'appelle `nb` et la version portée par la modification `base_version` (action `edit_note`), pour qu'un champ `notebook_id` ou `version` ajouté au formulaire soit ignoré (Lingot garde la dernière valeur d'un champ répété). L'API garde `update_note` et le corps `version`.
- Route ajoutée hors annexe B : `GET /api/notes/{id}/versions/{version}` (une version, 404 si inexistante).
- Liste de mots-clés de l'API : un mot entouré de blancs est refusé ; le champ `keyword-input` du formulaire retire les blancs de début et de fin.
- Liste des membres (page et API) et filtres de mots-clés d'un carnet : 1 000 lignes au plus (borne des vues `limit` de Lingot). Le carnet de 5 000 membres n'en montre que 1 000 ; `next_cursor` reste `null` comme l'exige l'annexe B.
- Liste « mes carnets » : 1 000 carnets au plus par compte (même borne).
- Une lettre Unicode d'un mot-clé est jugée par `char::is_alphanumeric` de Rust (lettres et chiffres de toute écriture) ; « minuscules » par la minuscule simple, caractère par caractère.
- `trim` de Lingot retire aussi les blancs Unicode (espace insécable) en plus des espaces, tabulations et sauts de ligne du cahier.
- Page des membres du carnet de 1 000 lignes visibles : 2,1 Mo (trois formulaires par ligne pour l'owner, chacun avec son jeton CSRF).

## Manques de Lingot rencontrés

- Écritures sous forte concurrence : des arrêts périodiques (environ toutes les 3 s) de 0,5 à 1,7 s font le p99 des modifications (mesuré aussi sans l'index de trigrammes : p99 0,9 s). Rien ne se règle depuis l'application.
- La présélection par trigrammes annoncée par `lingot explain` dans la jointure fusionnée (membres → notes) ne sert pas en pratique : 360 ms pour un mot absent dans un carnet de 200 000 notes, contre 1 ms avec la même condition en vue `scan`. Contourné par la vue `search_dense`.
- Ni découpage de texte, ni sous-chaîne, ni remplacement dans les expressions : trois règles du cahier (nom de fichier sans chemin, lettre Unicode, mots de 2 caractères) passent par un module wasm.
- `limit`/`page` plafonnés à 1 000 lignes : une liste « non paginée » plus longue est impossible.
- `json_each` ne peut joindre une table liée au compte que par une colonne de compte (E0409) : il a fallu relire la note par `let` et dénormaliser `notebook_id` sans `references` dans `note_keywords`.
- Les notes de `lingot check` « reads `notes` without `is_member` » sur 7 vues sont des faux positifs : ces vues sont bornées par `members` (jointure sur `session.user_id`) ou par leur règle.

## Tour de correction (suite cachée : 150/155)

Corrigés : F8-04, F6-05, S4-05 ; F5-02 corrigé par hypothèse (route d'une version) ; F4-02 non expliqué (seul écart connu : `trim` de Lingot retire aussi les blancs Unicode). Détail dans `journal.md`.

## Vérifié

- `outils/verifier.py` : 174 contrôles HTTP sur le petit jeu (comptes, carnets, membres et rôles, écritures forgées, CSRF, notes, conflit, versions, restauration, épingles, mots-clés, filtres, rappels, recherche, pièces jointes et leurs limites, API complète avec codes d'erreur et pagination, cookies, concurrence) : 174/174, y compris depuis une copie propre du dépôt (`run.sh import` puis `run.sh start`).
- `outils/navigateur.py` : Chrome headless piloté au clavier et à la souris, avec et sans JavaScript (connexion, création, mot-clé, modification, erreur de formulaire, déconnexion) : 8/8 dans les deux cas.
- Grand jeu : import, démarrage, mesures ci-dessus.

## Non vérifié

- Le grand jeu officiel (le mien est généré) ; le comportement avec plus de 1 000 mots-clés distincts dans un carnet.
- Le port 8080 par défaut (essais sur 8100 à 8102).
- Le comportement des navigateurs autres que Chrome.
