# Lingot v0

Lingot compile une source déclarative en une application web complète (base, serveur, pages HTML, API JSON). Tout ce qui n'est pas décrit ici est refusé par `lingot check` avec un code d'erreur et un champ `fix`. Lis `lingot://exemples/notes` : c'est une application entière.

## Projet

```
app/lingot.toml        configuration
app/*.lingot           déclarations, ordre et découpage libres
app/templates/*.html   gabarits
```

```toml
name = "notes"
[server]
port = 8080
timezone = "Europe/Paris"   # facultatif, fuseau de today() ; UTC par défaut
[auth]
login_page = "/login"      # une page déclarée ; un anonyme y est renvoyé
password_min_length = 8
[data]
path = "data/notes.redb"   # relatif au répertoire courant
```

## Lexique et types

Mots-clés et identifiants en minuscules (`[a-z_][a-z0-9_]*`), préfixe `auth_` réservé. Mots réservés, interdits comme nom (table, colonne, alias, paramètre, `load`) : `select from where join left on and or not is null in exists between as order group by limit true false insert update delete into values set session`. Commentaires `--`. Chaînes entre apostrophes (`''` pour une apostrophe). Paramètres `:nom`. Utilisateur courant : `session.user_id` (`null` si anonyme). Chaque déclaration finit par `;`.

Types : `id`, `int`, `bool`, `text`, `date` (`AAAA-MM-JJ`), `timestamp` (RFC 3339), et les énumérations. Pas de flottants. Tout est `null` possible sauf `not null`.

## Déclarations

```sql
enum role ('owner', 'editor', 'reader');

table notes (
  id          id primary key,           -- toujours la première colonne, attribuée par Lingot
  notebook_id id not null references notebooks(id) on delete cascade,  -- ou restrict
  title       text not null,
  pinned      bool not null default false,
  remind_on   date,
  created_at  timestamp not null default now(),   -- ou today(), session.user_id, un littéral
  unique (notebook_id, title)
);
```

Aucun index à déclarer : ils sont déduits. Table intégrée en lecture seule : `auth_user (id, email, created_at)`, adresses en minuscules.

```sql
predicate can_read(notebook_id id) as
  exists (select 1 from members m
          where m.notebook_id = :notebook_id and m.user_id = session.user_id);
```

Un prédicat est une condition nommée, appelée par `can_read(:notebook_id)` ou `can_read(n.notebook_id)`. Pas de récursion.

```sql
view notebook_notes(notebook_id id, pinned bool = null) as
  select n.id, n.title, lower(n.title) as sort_key
  from notes n
  where n.notebook_id = :notebook_id
    and (:pinned is null or n.pinned = :pinned)
  order by n.created_at desc, n.id
  page 20;

view note_detail(note_id id) returns one as
  select n.id, n.title from notes n where n.id = :note_id;
```

- Forme : `view nom(param type [= défaut], ...) [returns one] as <select> [page n];`
- Toute vue porte `returns one` (un objet, 404 si aucune ligne), `page n` (curseur ; le tri finit par une colonne unique, en pratique `id`) ou `limit n` (n ≤ 1000).
- Chaque colonne s'écrit avec son alias de table (`n.title`). Une expression exige `as nom`.
- `from` : une table avec alias, puis `join` / `left join` sur des égalités de colonnes.
- `where` : `and or not = <> < <= > >= between`, `is [not] null`, `in ('a', 'b')`, `[not] exists (select 1 ...)`, prédicats.
- Filtre optionnel, seule forme admise : `(:p is null or <condition avec :p>)`.
- Agrégats : `count(*)`, `count(c)`, `sum`, `min`, `max`, chacun avec `filter (where ...)` facultatif ; `group by` sur des colonnes. Sans ligne, `count` vaut 0 et `sum`, `min`, `max` valent `null` : écris `coalesce(sum(n.x), 0) as total`.
- `order by` : colonnes, `asc` / `desc` (y compris sur la dernière), `nulls first` / `nulls last`.
- Fonctions : `now()`, `today()`, `lower(t)`, `length(t)`, `coalesce(a, b)`. Pas d'arithmétique.
- `array(select ... where <égalité avec la ligne> order by ... limit n) as nom` (n ≤ 100) : lignes imbriquées, dans la projection d'une vue.
- `(select <agrégat> from ... where x.parent_id = p.id) as nom` : un total par ligne, dans la projection d'une vue, y compris `page` et `returns one`. Un seul agrégat (`count`, `sum`, `min`, `max`, ou `coalesce` d'un agrégat), une égalité avec la ligne, ni `group by`, ni `order by`, ni `limit`.
- Refusés : `distinct`, `union`, `with`, `having`, `like`, fenêtrage, autres sous-requêtes.

Performance, vérifiée à la compilation : chaque table est atteinte par une égalité sur un paramètre, sur `session.user_id` ou sur une colonne de jointure ; une inégalité n'est admise que sur la colonne qui suit. Jamais de parcours complet. Le tri d'une vue `page` suit les colonnes de la table filtrée ; elle peut joindre d'autres tables, mais un tri sur une table jointe demande `limit`.

```sql
action create_note(notebook_id id, title text, remind_on date = null) as
begin
  check length(:title) between 1 and 120 else 'title_length';
  let note_id = insert into notes (notebook_id, title, remind_on)
                values (:notebook_id, :title, :remind_on) returning id;
  return :note_id as id;
end;
```

Une action est une transaction : tout ou rien. Instructions : `check <cond> else '<code>';` · `insert into t (cols) values (...)` ou `insert into t (cols) select ...`, avec `on conflict do nothing` facultatif · `let nom = insert ... returning col;` (lu ensuite par `:nom`) · `update t set c = expr, ... where <cond>;` · `delete from t where <cond>;` · `return <expr> as nom, ...;` en dernier. Le `where` est obligatoire et borné comme une vue. Une action ne lit pas de valeur autrement que par `check exists`, `insert ... select` ou `let`. Codes produits par Lingot : `invalid_param`, `unique_violation`, `foreign_key_violation`.

Actions intégrées : `auth_signup(email, password)` (codes `email_invalid`, `email_taken`, `password_too_short`), `auth_login(email, password)` (`invalid_credentials`), `auth_logout()`, `auth_create_token(label)` qui rend `token`, lisible une seule fois.

```sql
policy notebook_notes: can_read(:notebook_id);
policy my_notebooks:   authenticated;
```

`policy <vue ou action>: public | authenticated | <condition>;` **Chaque vue et chaque action a exactement une règle**, sinon rien ne compile. Une condition lit les paramètres, `session.user_id`, des prédicats, `exists (...)` ; elle doit dépendre de `session.user_id`. Dans une action, chaque `update` et `delete` porte sur une ligne désignée par `session.user_id`, par un paramètre que la règle lit, ou par un `let`.

```sql
page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notebook = notebook_detail(notebook_id => :notebook_id)
  load notes    = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html" layout "base.html";

page "/settings" () authenticated render "settings.html" layout "base.html";
```

- `{nom}` dans le chemin : paramètre sans défaut. Les autres viennent de la chaîne de requête ; vide vaut `null`, mal formé donne 400.
- `load nom = vue(param => valeur, ...)` : arguments nommés ; valeur = `:param` de la page, littéral ou `session.user_id`. Un `load` ne lit pas un autre `load`.
- L'accès découle des vues chargées : anonyme renvoyé à `login_page`, règle refusée 403, `returns one` vide 404. Une page sans `load` est publique, sauf `authenticated`.
- Le gabarit `layout` place le contenu par `{{> content}}`. Chemins réservés : `/_action/`, `/_lingot/`, `/api/`.

```sql
expose view notebook_notes as get  "/api/notebooks/{notebook_id}/notes";
expose action create_note  as post "/api/notebooks/{notebook_id}/notes" status 201;
```

API JSON sous `/api/`, authentifiée par `Authorization: Bearer <jeton>` (une vue `public` exposée répond sans jeton). Un `post` exige `Content-Type: application/json` et un corps, `{}` s'il n'y a aucun paramètre. Paramètres : chemin, puis chaîne de requête (`get`, plus `cursor`) ou corps JSON (`post`). Réponses : `{"rows": [...], "next_cursor": ...}`, un objet pour `returns one`, l'objet de `return` pour une action. Erreurs `{"error": {"code": "..."}}` : 400, 401, 403, 404.

## Gabarits

HTML avec quatre constructions : `{{chemin}}` (toujours échappé), `{{#if cond}}...{{else}}...{{/if}}`, `{{#each liste as x}}...{{else}}...{{/each}}`, `{{> nom}}` (inclut `templates/_nom.html`).

- Chemins : noms des `load`, `params.<nom>`, `session.user_id`, `request.path`, `request.error` (code de la dernière action échouée), `request.result.<nom>` (résultat de la dernière action réussie, lu une fois).
- Vue `returns one` : `{{note.title}}`. Toute autre vue : `{{#each notes.rows as n}}`, et pour `page`, `{{notes.next_cursor}}` (vide à la fin). Un `array` : `{{#each n.keywords as k}}`.
- Conditions : un chemin (faux si `null`, `false`, vide), `==`, `!=`, `and`, `or`, `not`, littéraux. Pas de `{{else if}}`.
- Interdits : `<script>` et les attributs `on*` ; toute interpolation `{{...}}` dans `<style>`, `style=`, un commentaire, `<meta>` ou `<base>` (ces balises restent permises en littéral : `<meta charset="utf-8">`). Aucun JavaScript.
- Un attribut d'URL (`href`, `src`...) commence par un littéral `/`, `?` ou `#` : `href="/notes/{{n.id}}"`. `{{#if}}` et `{{#each}}` entourent des balises entières, jamais l'intérieur d'une balise.

```html
<form lingot-action="create_note" lingot-then="/notebooks/{{notebook.id}}">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  <input name="title">
  <button>Ajouter</button>
</form>
```

Chaque champ `name` est un paramètre de l'action, chaque paramètre sans défaut a un champ. Lingot ajoute la méthode, la cible et le jeton CSRF. Case à cocher absente : `false`. Succès : redirection vers `lingot-then` (défaut : la page courante). Échec : retour à la page, `request.error` porte le code.

## Outils

`lingot_check` après chaque modification : corrige d'après `fix`, puis lis `lingot://erreurs/<code>` si besoin. `lingot_explain` montre le plan d'une vue, `lingot_access` les règles et les tables touchées, `lingot_dev` sert l'application et la recharge à chaque changement.

## Production

`lingot serve <app>` sert en production. `lingot import <app> --dir <d>` charge un `<table>.csv` par table (en-tête = colonnes, `id` conservés ; `auth_user.csv` : `id,email,password` en clair, haché). Pour vider : supprime le fichier de données.

## Essayer par HTTP

`lingot dev` sert l'application ; `GET /_lingot/dev/status` rend `{"stale": true, "reloads": 3, "errors": "..."}` si la source est fautive ; `reloads` augmente à chaque rechargement appliqué, attends qu'il change après une modification (l'ancienne version répond alors). Un formulaire est un `POST /_action/<action>` : charge d'abord la page, garde ses cookies, et renvoie ses champs cachés (`_csrf`, `_back`, `_then`) avec les tiens. Toute erreur porte l'en-tête `X-Lingot-Error` et dit quoi corriger ; l'API nomme le paramètre fautif : `{"error": {"code": "invalid_param", "param": "...", "expected": "..."}}`.

## Précisions

- Une comparaison se projette : `b.user_id = session.user_id as mine` rend `true`, `false`, ou `null` pour un anonyme.
- Les alias de table sont locaux à chaque requête et sous-requête : le même alias se réutilise ailleurs.
- L'inégalité bornée par l'index porte sur la table filtrée ; une inégalité sur une table jointe est admise comme filtre dans une vue à `limit`.
- Un défaut de paramètre est un littéral (`= null`, `= 0`, `= 'x'`), jamais `today()` ni une expression. Pour « aujourd'hui par défaut » : `day date = null`, puis `coalesce(:day, today())` dans le `values`.
- `now()` et les `timestamp` sont en UTC. `today()` suit `[server] timezone = "Europe/Paris"` de `lingot.toml` (nom IANA ; UTC si la clé est absente).
- Écriture refusée par une règle : 403, que la ligne visée existe ou non (la réponse ne révèle pas son existence). Par l'API : `{"error": {"code": "forbidden"}}`. Par un formulaire : une page 403 nue, sans retour à la page ni `request.error` ; ne propose le formulaire qu'à qui a le droit. Lecture d'une ligne absente ou d'autrui par `returns one` : 404.
- Agrégat sans `group by` : une seule ligne, toujours présente ; admis avec `returns one` (`select coalesce(sum(m.qty), 0) as stock from moves m where m.item_id = :item_id`).
- Total par ligne (stock, nombre d'éléments) : `(select coalesce(sum(m.qty), 0) from moves m where m.item_id = i.id) as stock` dans la projection. `filter` et d'autres conditions y sont admis : `(select count(*) filter (where l.returned_on is null) from loans l where l.item_id = i.id) as open_loans`. Voir `lingot://recettes/agregats`.
- `x is null` et `x is not null` sont des filtres appliqués après la lecture de l'index, pas des égalités d'index.
- `request.error` ne porte que le code (`invalid_param`), pas le nom du champ fautif.
- Tri d'une énumération : ordre de déclaration des valeurs. Tri d'une vue groupée : seulement par des colonnes du `group by`.
- `check` et `values` acceptent les mêmes expressions qu'un `where` : `and`, `or`, `not`, comparaisons, `exists`, fonctions.
- Case à cocher : `<input type="checkbox" name="x">` envoie `on`, lu comme `true` ; absente, `false`.
- JSON d'une vue à `limit` : `{"rows": [...], "next_cursor": null}`.
- Un paramètre de vue, d'action, de page ou de chemin peut être une énumération ; une valeur hors liste rend 400. Un paramètre peut porter le nom de son type (`category category`).
- Dans un `load`, les arguments optionnels s'omettent, `cursor` compris.
- Un `update` ou un `delete` qui ne touche aucune ligne réussit en silence. Pour signaler l'absence : `check exists (select 1 from t x where x.id = :id and x.owner = session.user_id) else 'not_found';` avant l'écriture.
- `exists` teste la présence d'une ligne, jamais un nombre : pas de `count` dans un `check`, pas d'arithmétique. Une limite de capacité s'exprime par une contrainte `unique`.
- `on delete restrict` : supprimer une ligne encore référencée échoue avec le code `foreign_key_violation`.
- Formulaire : un champ envoyé vide prend le défaut du paramètre. `<form method="get" action="/chemin">` est libre (filtres) ; un `post` exige `lingot-action`.
- `lingot-then` est calculé à l'affichage du formulaire : `request.result` n'y est pas lisible. Pour ouvrir la ligne créée, redirige vers une page fixe qui affiche `<a href="/items/{{request.result.id}}">`.
- Gabarit : `{{#if a == b}}` compare deux chemins ou un chemin et un littéral ; pas de `<`, `>`.
- Garde de page : une vue `returns one` filtrée par `session.user_id` rend 404 à qui n'a pas la ligne.
- Style : le v0 ne sert aucun fichier statique (ni CSS, ni image) et l'en-tête `Content-Security-Policy: default-src 'self'` neutralise l'attribut `style`. Les pages sont du HTML sans style.
- `data.path` de `lingot.toml` est relatif au répertoire du processus ; `lingot_dev` rend le chemin absolu dans `data`.
