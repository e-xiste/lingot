# Référence : actions

Complète `lingot://spec` (une action d'exemple, la liste des instructions). Ce qu'une action a le droit d'écrire : `ref/acces`.

## Instructions

- Après `check :x is not null else '...';`, `:x` n'est plus `null`.
- `insert into t (cols) select ...` : `order by`, `limit` admis. Après l'`insert` : `on conflict do nothing` ou `on conflict (k) do update set c = excluded.c` (recette `upsert`).
- `let nom = insert ... returning col;`, `let nom = select <expr> from ... where ...;`, `let nom = <expr>;` (lu ensuite par `:nom`).
- Aléa : `let token = random_token();` (43 caractères, recette `mot-de-passe`), `let code = random_code(6);` (4 à 12 chiffres, recette `code`) ; rien d'autre autour.
- `let ... = select` lit, écritures de l'action comprises, un agrégat seul (`let n = select count(*) from ...;`) ou une expression d'une ligne désignée par `x.id = ...` ou une contrainte `unique` entière (`null` sans ligne) ; ni `as`, ni `group by`, `order by`, `limit`.
- Un `check` refusé défait tout. Compter un échec (essais d'un code) : écrire sans refuser, recette `code`.
- Écriture sans ligne touchée : réussie ; `let n = update ...;` (ou `delete`) les compte : `check :n = 1 else 'not_found';`.
- `let n = insert ...;` sans `returning` compte les lignes écrites : 0 après `on conflict do nothing` quand la ligne existait, 1 après `do update` (0 si son `where` est faux), le nombre de lignes d'un `insert ... select`. Compteur exact, sans relire : `let n = insert into likes (...) values (...) on conflict do nothing; update posts set likes = likes + :n where id = :post_id;`. Pas avec `in batches`.
- Ouvrir la ligne créée : `return '/items/' || :id as redirect;` : un `redirect` rendu (`text` non `null`, chemin local, sinon `invalid_redirect`) remplace `lingot-then`, et lui seul joint un `id` par `||`. Par l'API : clé ordinaire.

Codes de Lingot : `invalid_param`, `unique_violation`, `foreign_key_violation`, `overflow`, `division_by_zero`, `file_too_large`, `file_empty`, `quota_exceeded`.

## Actions intégrées

`auth_signup(email, password)` (`email_invalid`, `email_taken`, `password_too_short`), `auth_login(email, password)` (`invalid_credentials`), et `rate_limited`, `auth_logout()`, `auth_create_token(label)` rend `token`, `auth_revoke_tokens(label)` (recette `api`). Dans une action : recettes `comptes`, `mot-de-passe` ; OIDC : recette `oidc`.

## Au-delà

Opérateur (recette `operateur`) : `policy x: operator;` (en-tête `[operator]`), horloge réglable, `schedule <action> every interval '60 seconds';`. Appel HTTP (`effect`) : recette `effets` ; `json_each` : recettes `flux`, `mentions` ; `in batches` : recette `lots` ; Rust (`extern function`) : recette `extensions`.
- Modification partielle : `action edit(id id, title text = absent, remind_on date = absent)`, puis `update notes set title = :title, remind_on = :remind_on where id = :id;`, exposée `as patch "/api/notes/{id}"`. Clé omise (ou champ de formulaire non envoyé) : colonne gardée ; `null` envoyé : effacée (refusé pour une colonne `not null`). `:title is [not] absent` le teste ; ailleurs, un paramètre absent vaut `null`. Champ texte vidé : `''`. Aussi absent : non passé par une planification ou un `then`/`else`. Même règle pour `on conflict … do update set`. Seulement sur une action (E0215).
