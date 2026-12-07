# Lingot v0

Ce qui n'est pas décrit ici est refusé par `lingot check`, avec un code et un `fix`. Exemple entier : `lingot://exemples/notes`.

## Projet

```
app/lingot.toml configuration
app/*.lingot déclarations, ordre et découpage libres
app/templates/*.html gabarits
app/static/* styles, images, polices
```

```toml
name = "notes"
[server]
port = 8080
timezone = "Europe/Paris" # facultatif, IANA : heure locale ; défaut UTC
proxies = 1 # facultatif : mandataires devant Lingot
[auth]
login_page = "/login" # une page déclarée
password_min_length = 8
[data]
path = "data/notes.redb"
[api.errors] # facultatif : renomme des codes d'erreur du serveur dans le JSON
invalid_param = "invalid"
```

## Lexique et types

Mots-clés et identifiants en minuscules (`[a-z_][a-z0-9_]*`), préfixe `auth_` réservé. Mots réservés, interdits comme nom de table, colonne, alias ou `load`, admis pour un paramètre (`from date`, `:from`, `from => :from`) : `select from where join left on and or not is null in exists between as order group by limit true false insert update delete into values set session`. Commentaires `--`. Chaînes entre apostrophes (`''` pour une apostrophe). Paramètres `:nom`. Utilisateur courant : `session.user_id` (`null` si anonyme). Chaque déclaration finit par `;`.

Types : `id`, `int`, `bool`, `text`, `date` (`AAAA-MM-JJ`), `timestamp` (UTC, rendu `2027-03-02T09:00:00Z`), `decimal(2)` (exact, `lingot://recettes/decimaux`), énumérations. `null` possible sauf `not null`.

## Déclarations

```sql
enum role ('owner', 'editor', 'reader');

table notes (
  id id primary key, -- en premier, attribuée par Lingot
  notebook_id id not null references notebooks(id) on delete cascade, -- ou set null ; restrict : suppression refusée, foreign_key_violation
  title text not null,
  pinned bool not null default false,
  remind_on date,
  created_at timestamp not null default now(), -- ou today(), session.user_id, un littéral
  unique (notebook_id, title)
);
```

Index déduits. Table intégrée en lecture seule : `auth_user (id, email, created_at)`, adresses en minuscules.

```sql
predicate can_read(notebook_id id) as
  exists (select 1 from members m
    where m.notebook_id = :notebook_id and m.user_id = session.user_id);
```

Prédicat : condition nommée, appelée `can_read(n.notebook_id)` ; pas de récursion. Expression nommée, de tout type : `function euros(c int) as (:c / 100) || ',' || lpad(:c % 100, 2, '0') || ' €';`, appelée `euros(sum(b.price))` (`14,92 €`).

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

- Toute vue porte `returns one` (un objet), `page n` (curseur ; le tri finit par une colonne unique, en pratique `id`) ou `limit n` (n ≤ 1000). `page 20 max 100` : l'appelant choisit la taille par `?limit=` (1 à 100 ; page : `limit int = null`, `limit => :limit`).
- Avant le `select`, sans `;` : `check <cond> else '<code>' [status 404]`, jugé après la règle, répond le code au lieu d'une liste vide (paramètres, `exists`, prédicats ; `null` échoue). `lingot://recettes/verifications`.
- Chaque colonne s'écrit avec son alias de table (`n.title`). Une expression exige `as nom`.
- `from` : une table avec alias (ou une suite, plus bas), puis `join` / `left join` sur une égalité entre colonnes ou avec un paramètre (`on s.id = :service_id`) ; le `on` d'un `left join` porte ensuite des inégalités.
- `where` : `and or not = <> < <= > >= between`, `is [not] null`, `in ('a', 'b')`, `[not] exists (select 1 ...)` (imbricables), prédicats.
- Filtre optionnel, seule forme admise : `(:p is null or <condition avec :p>)`.
- Agrégats : `count(*)`, `count(c)`, `sum`, `min`, `max`, chacun avec `filter (where ...)` facultatif ; `group by` sur des colonnes ou des expressions sans agrégat (`group by date(n.created_at)`, projetée à l'identique) ; sans lui, une seule ligne, admise avec `returns one`. Sans ligne, `count` vaut 0 et `sum`, `min`, `max` valent `null` : écris `coalesce(sum(n.x), 0) as total`. Ils se combinent : `sum(n.x) / count(*)`.
- `order by` : colonnes, expressions ou alias d'une colonne projetée (`order by total desc, lower(n.title)`), `asc` / `desc`, `nulls first` / `nulls last`. Sur une expression, le tri se fait en mémoire : `limit`, jamais `page`.
- Fonctions : `now()` (à la seconde), `today()`, `lower(t)`, `upper(t)`, `trim(t)`, `length(t)`, `coalesce(a, b)`, `only(t, 'ABC123')` (tout caractère de `t` est dans la liste), `starts_with(t, p)` (préfixe ; borné par l'index avec une égalité ou `scan` ; `:q` vide = `null`).
- Recherche : `contains(t, motif)`, vrai si `motif` est une sous-chaîne de `t`, octet pour octet (`%`, `_` littéraux ; `null` : `null`). Sans casse : `contains(lower(n.title), lower(:q))`. Filtre après lecture, jamais une borne d'index.
- Suite : `from generate_series(0, 35) g` (ou `(a, b, pas)`), première source, alias obligatoire ; `g.value` est un `int`, bornes incluses. Plus de 1 000 valeurs ou pas ≤ 0 : `overflow`. `limit`, pas `page`. Jointures, `exists` et `array` s'y lient par `g.value` : `lingot://recettes/creneaux`.
- Parcours déclaré : une vue sans égalité sur sa première table finit, après `limit n` / `page n`, par `scan (<table>)` : `... where s.active = true order by s.name, s.id limit 200 scan (services);`. `lingot://recettes/listes`.
- `case when <cond> then a [when ...] [else b] end`, partout : mêmes types, `null` sans `else`, paresseux (`case when :d <> 0 then :n / :d else 0 end`).
- Calcul entre `int` : `+ - * / %` (`set qty = qty + 1`, `sum(l.qty * l.price)`) ; `/` tronque : arrondi `(p * :pct + 50) / 100`. `date ± int` (jours), `date - date`. `null` donne `null` ; erreurs `overflow`, `division_by_zero`. `n.due >= today() - 7` borne l'index ; un calcul sur une colonne de la table filtre.
- Durée : `interval '90 minutes'` (`second minute hour day` ; `:n * interval '1 minute'`), jamais colonne, paramètre ni résultat. `timestamp ± interval` ; `timestamp - timestamp` se compare à une durée ; `date ± interval` : l'instant à cette heure locale (`:d + interval '9 hours'` ; le jour : `n.at >= :d + interval '0 seconds' and n.at < :d + interval '1 day'`).
- `extract(c from x)`, un `int` : `year month day hour minute second dow` (0 = dimanche) `epoch`, en heure locale ; `epoch` d'une durée : ses secondes. `date(ts)` : jour local.
- Texte : `a || b` (sous `+ -`) : un côté `text`, l'autre aussi `int`, `date`, `timestamp` ou énumération (forme JSON), ni `bool` ni `id`. `lpad(x, n, 'c')` (`n` ≤ 100) complète à gauche.
- Fichier (`lingot://recettes/fichiers`) : type `file`, colonne ou paramètre d'action (`<input type="file">`), lu par `file_name(f)`, `file_size(f)`, `file_type(f)` (`'pdf'`, `'png'`…), servi par `download "/f/{id}" (id id) from vue(id => :id);`.
- `array(select ... where <égalité avec la ligne> order by ... limit n) as nom` (n ≤ 100), dans la projection d'une vue : une liste d'objets (`[{"v": 1}]`) ; une seule expression sans alias rend des valeurs (`["a", "b"]`, gabarit `{{#each x.slots as s}}{{s}}{{/each}}`). Sans égalité si elle part d'une suite, aux bornes sans colonne : `array(select ... from generate_series(0, 35) g where ... order by g.value limit 36)`.
- Objet imbriqué : `s.id as service.id, s.name as service.name` rend `"service": {"id": 3, "name": "Coupe"}` ; un niveau, vue ou `array` ; gabarit `{{b.service.name}}`, tri `order by service.name`. `lingot://recettes/api-contrat`.
- `(select <agrégat> from ... where x.parent_id = p.id) as nom` : un total par ligne, seul dans sa colonne de vue (oui/non : `exists (select 1 ...) as liked`). Une valeur faite d'agrégats (calcul, `coalesce`, `case`), une égalité avec la ligne, ni `group by`, ni `order by`, ni `limit` ; `filter` et d'autres conditions admis. Voir `lingot://recettes/agregats`.
- Refusés : `distinct`, `union`, `with`, `having`, `like` (`contains`, `starts_with`), fenêtrage, `case x when`, autres sous-requêtes, `order by 1`.

Performance : chaque table est atteinte par une égalité sur un paramètre, sur `session.user_id` ou sur une colonne de jointure (E0401), sauf la première table d'une vue qui porte `scan (...)` ; une égalité avec un littéral seul ne suffit pas. Une inégalité ne borne que la colonne qui suit, dans la table filtrée (sur une table jointe : filtre, vue à `limit`). Une table jointe fixée à une ligne par son `id` ou un `unique` (`join profiles a on a.user_id = p.author_id where a.handle = :handle`) est lue d'abord : `p` se trie et se pagine comme sous `p.author_id = ...`. Le tri d'une vue `page` suit les colonnes de la table filtrée ; sur une table jointe ou une expression : `limit`, qui borne le résultat, pas la lecture. Lire plus de 200 000 lignes (`[server] max_rows_read`) arrête la vue ou l'action : 400 `too_costly`.

```sql
action create_note(notebook_id id, title text, remind_on date = null) as
begin
  check length(:title) between 1 and 120 else 'title_length';
  let note_id = insert into notes (notebook_id, title, remind_on)
    values (:notebook_id, :title, :remind_on) returning id;
  return :note_id as id;
end;
```

Une action est une transaction, tout ou rien : `check <cond> else '<code>' [status 409];` · `insert into t (cols) values (...)` ou `insert into t (cols) select ...` (`order by`, `limit` admis), avec `on conflict do nothing` facultatif · `let nom = insert ... returning col;` ou `let nom = select <expr> from ... where ...;` ou `let nom = <expr>;` sans requête (lu ensuite par `:nom`) · `update t set c = expr, ... where <cond>;` · `delete from t where <cond>;` · `return <expr> as nom, ...;` en dernier. Après `check :x is not null else '...';`, `:x` n'est plus `null` possible. Le `where` est obligatoire et borné comme une vue. `let ... = select` lit, écritures de l'action comprises, un agrégat seul (`let n = select count(*) from files f where f.item_id = :id;`) ou une expression d'une ligne désignée par `x.id = ...` ou une contrainte `unique` entière (`null` sans ligne) ; ni `as`, ni `group by`, `order by`, `limit`. Codes produits par Lingot : `invalid_param`, `unique_violation`, `foreign_key_violation`, `overflow`, `division_by_zero`, `file_too_large`, `file_empty`.

Actions intégrées : `auth_signup(email, password)` (`email_invalid`, `email_taken`, `password_too_short`), `auth_login(email, password)` (`invalid_credentials`), toutes deux aussi `rate_limited`, `auth_logout()`, `auth_create_token(label)` rend `token`, `auth_revoke_tokens(label)` (`lingot://recettes/api`). Dans une action : `lingot://recettes/comptes`, `lingot://recettes/mot-de-passe`.

```sql
policy notebook_notes: can_read(:notebook_id);
policy my_notebooks: authenticated;
```

`policy <vue ou action>: public | authenticated | operator | <condition>;` **Chaque vue et chaque action a exactement une règle.** Une condition lit les paramètres, `session.user_id`, des prédicats, `exists (...)` ; elle doit dépendre de `session.user_id`.

Écritures (E0305). Hors `operator`, `public` compris, le `where` de chaque `update` et `delete` porte, reliée par `and`, l'une de ces égalités sur la ligne écrite :

- `<colonne de compte> = session.user_id` (colonne `references auth_user(id)` ou `default session.user_id`) ;
- un `exists` relié à la ligne par une clé étrangère de même cible, et qui porte cette égalité : `and can_read(notebook_id)` ;
- `<id ou clé étrangère> = :p`, si la règle contrôle `:p` : un `exists` de la règle compare `:p` à une colonne de même cible et porte l'égalité de session (`policy a: can_read(:notebook_id);` couvre `where notebook_id = :notebook_id`). Dans une règle à `or`, chaque branche doit contrôler `:p` ;
- `id = :x` d'un `let x = insert ... returning id` dans cette table.

Une écriture qui ne dépend pas de l'utilisateur se déclare : `policy a: is_admin() unscoped (stock);` (ou `authenticated unscoped (...)`). Ne comptent pas : `is not null`, `<>`, `or` dans le `where`, une valeur lue par `let ... = select`, un `id` sans `references`.

```sql
page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notebook = notebook_detail(notebook_id => :notebook_id)
  load notes = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html" layout "base.html";

page "/settings" () authenticated render "settings.html" layout "base.html";
```

- `{nom}` dans le chemin : paramètre sans défaut. Les autres viennent de la chaîne de requête ; vide vaut `null`, mal formé donne 400, ou, avec `day date = null else 'bad_day'`, le défaut et ce code dans `request.error` (page rendue).
- `load nom = vue(param => valeur, ...)` : arguments nommés, optionnels omis (`cursor`, `limit` compris) ; valeur = `:param` de la page, littéral ou `session.user_id`. Un `load` ne lit pas un autre `load`. `load b = toutes(...) or miennes(...)` : voir `or` plus bas.
- L'accès découle des vues chargées : anonyme renvoyé à `login_page`, règle refusée 403, `returns one` vide 404 (garde : filtre-la par `session.user_id`). Une page sans `load` est publique, sauf `authenticated`.
- Le gabarit `layout` place le contenu par `{{> content}}`. Ce qu'il lit lui-même (utilisateur courant) se charge une fois pour ses pages : `layout "base.html" load me = who();` (vue `public`), `lingot://recettes/gabarit-commun`. Réservés : `/_action/`, `/_lingot/`, `/api/`, `/static/`.

```sql
expose view notebook_notes as get "/api/notebooks/{notebook_id}/notes";
expose action create_note as post "/api/notebooks/{notebook_id}/notes" status 201;
```

API JSON sous `/api/` (vue en `get`, action en `post`, `put` ou `delete`), authentifiée par `Authorization: Bearer <jeton>` (une vue `public` exposée répond sans jeton). `post`, `put` : corps JSON avec `Content-Type: application/json` ; un corps vide vaut `{}`. Sans jeton : 401. Paramètres : chemin, puis chaîne de requête (`get` avec `cursor`, `limit` ; `delete`) ou corps JSON. Réponses : `{"rows": [...], "next_cursor": ...}` (`null` sans `page`), un objet pour `returns one` ou le `return` d'une action. Erreurs `{"error": {"code": "..."}}` : 400 (ou le `status` du `check` : 403, 404, 409, 422), 401, 403, 404.

Réponse d'une action par une vue : `expose action create_note as post "..." status 201 returns note_detail(note_id => id);`. Après validation, le corps est l'objet de cette vue `returns one`, lue sous sa propre règle ; `id` (sans `:`) est une valeur du `return` ou un paramètre de l'action. Si la vue refuse ou ne trouve rien, son erreur répond, l'action reste faite. Détail, et codes que `[api.errors]` renomme (jamais ceux d'un `check`) : `lingot://recettes/api-contrat`.

Liste sans curseur (vue à `limit`) : `expose view v as get "..." rows only;` rend `{"rows": [...]}`.

Plusieurs vues, une route : `expose view all_bookings or my_bookings as get "/api/bookings";` (et `load`). La première vue dont la règle admet l'appelant répond, sinon le dernier refus ; deux à quatre vues, mêmes colonnes, même forme, mêmes paramètres pour `expose` (E0607).

Opérateur (`lingot://recettes/operateur`) : `policy x: operator;` réserve une vue ou une action à un en-tête secret (`[operator]`), parcours complet sans `scan` ; horloge réglable, `schedule <action> every interval '60 seconds';`. Appel HTTP sortant (`effect`) : `lingot://recettes/effets`. Milliers de lignes écrites (`in batches`) : `lingot://recettes/lots`.

## Gabarits

`{{chemin}}` (toujours échappé), `{{#if cond}}...{{else}}...{{/if}}`, `{{#each liste as x}}...{{else}}...{{/each}}`, `{{> nom}}` (inclut `templates/_nom.html`).

- Chemins : noms des `load`, `params.<nom>`, `session.user_id`, `request.path`, `request.error`, `request.result.<nom>` (dernière action réussie, lu une fois).
- Vue `returns one` : `{{note.title}}`. Toute autre vue : `{{#each notes.rows as n}}`, et pour `page`, `{{notes.next_cursor}}` (vide à la fin). Un `array` : `{{#each n.keywords as k}}`.
- Conditions : un chemin (faux si `null`, `false`, vide), `==` et `!=` entre chemins ou littéraux, `and`, `or`, `not`. Ni `<`, ni `>`, ni `{{else if}}`.
- Direct : `<ul lingot-live>` se relit seul quand une action écrit (`lingot://recettes/direct`).
- Interdits : `<script>` et les attributs `on*` ; toute interpolation `{{...}}` dans `<style>`, `style=`, un commentaire, `<meta>` ou `<base>` (permises en littéral : `<meta charset="utf-8">`).
- Un attribut d'URL (`href`, `src`...) commence par `/`, `?` ou `#` : `href="/notes/{{n.id}}"`. `{{#if}}` et `{{#each}}` entourent des balises entières, jamais l'intérieur d'une balise.

```html
<form lingot-action="create_note" lingot-then="/notebooks/{{notebook.id}}">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  <input name="title">
  <button>Ajouter</button>
</form>
```

Chaque champ `name` est un paramètre de l'action ; chaque paramètre sans défaut a le sien. Lingot ajoute la méthode, la cible et le jeton CSRF. Succès : redirection vers `lingot-then` (défaut : la page courante). Échec : retour à la page, `request.error` porte le code seul (`invalid_param`, sans le nom du champ).

## Outils

`lingot_check` après chaque modification : corrige d'après `fix`, ou lis `lingot://erreurs/<code>`. `lingot_explain` montre le plan d'une vue, `lingot_access` ce que chaque règle laisse lire et écrire, `lingot_dev` sert et recharge. Servir, importer : `lingot://recettes/exploitation`, schéma : `lingot://recettes/migrations`.

## Précisions

- Une comparaison se projette : `b.user_id = session.user_id as mine` rend `true`, `false`, ou `null` pour un anonyme.
- Un défaut de paramètre est un littéral (`= null`, `= 0`, `= 'x'`), jamais une expression (`today()`). « Aujourd'hui par défaut » : `day date = null`, puis `coalesce(:day, today())`.
- Écriture refusée par sa règle : 403, ligne existante ou non. Par l'API : code `forbidden`. Par un formulaire : page 403 nue, sans `request.error` ; ne propose le formulaire qu'à qui a le droit.
- `x is [not] null` filtre après la lecture de l'index.
- Tri d'une énumération : ordre de déclaration. Tri d'une vue groupée : expressions du `group by` ou alias d'un agrégat projeté.
- Un paramètre (vue, action, page, chemin) peut être une énumération ; hors liste : 400. Un paramètre peut porter le nom de son type (`category category`).
- Une écriture qui ne touche aucune ligne réussit ; `let n = update ...;` (ou `delete`) les compte : `check :n = 1 else 'not_found';`.
- Un champ envoyé vide prend le défaut du paramètre. `<form method="get" action="/chemin">` est libre (filtres) ; un `post` exige `lingot-action`.
- `lingot-then` est calculé à l'affichage. Ouvrir la ligne créée : `return '/items/' || :id as redirect;` : un `redirect` rendu (`text` non `null`, chemin local, sinon `invalid_redirect`) remplace `lingot-then`, et lui seul joint un `id` par `||`. Par l'API : clé ordinaire.
- Style : `static/` (à plat ; `css`, images, `woff2` ; 2 Mio par fichier) est servi sous `/static/<nom>` : `<link rel="stylesheet" href="/static/app.css">`. Nom écrit en entier, fichier existant. `style=` et `<style>` sont neutralisés.
