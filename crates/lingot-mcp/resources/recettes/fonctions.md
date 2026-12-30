# Recette : fonctions intégrées, ce qu'elles rendent, noms réservés

Rend un `bool`, donc s'écrit seul dans un `check`, un `where`, ou projeté (`... as ok`) ; jamais comparé à un texte (E0205) :

- `only(t, 'abc')` : `t` n'a que ces caractères ; `only_alnum(t, '-_')` : lettres et chiffres Unicode, et ces caractères ; `contains(t, m)` ; `starts_with(t, p)` ; `matches(col, :q)` ; `within(...)`, `inside(...)` (recette `geo`) ; `json_bool(j, '/p')` ;
- tout prédicat, toute comparaison, `exists (...)`, `x is [not] null` (un `file` aussi : « y a-t-il un fichier ? »).

```sql
check only(lower(:handle), 'abcdefghijklmnopqrstuvwxyz0123456789_') else 'handle_chars';
select p.avatar is not null as has_avatar, can_see(p.user_id) as visible,
       p.user_id = session.user_id as mine ...
insert into follows (followee, accepted) values (:user_id, :priv = false);
```

Autres :

- `int` : `length(t)`, `word_count(t)`, `strpos(t, s)` (1 = début, 0 = absent), `extract(champ from x)`, `count(*)`, `file_size(f)`, `json_int(j, '/p')` ;
- `text` : `lower`, `upper`, `trim`, `trim_ascii` (blancs ASCII seuls : l'espace insécable reste ; `\r\n` reçu vaut déjà `\n`), `chr(10)` (saut de ligne : `'a' || chr(10) || 'b'` ; une chaîne littérale tient sur une ligne), `lpad(x, n, 'c')`, `replace(t, a, b)`, `substring(t, début, n)`, `split_part(t, sep, n)` (n < 0 : depuis la fin), `a || b`, `file_name(f)`, `file_type(f)`, `json_text(j, '/p')`, `random_token()` (seul dans un `let`) ;
- `timestamp` : `now()` ; `date` : `today()`, `date(ts)` ;
- `decimal` : `round(d, s)`, `json_decimal(j, '/p', 2)` ; `json` : `json_get` ; `id` : `json_id` ;
- le type de l'argument : `coalesce(a, b)`, `sum`, `min`, `max`, `case`.

Noms pris, refusés pour une `function`, un `predicate`, une `extern function`, une liste `columns` (E0207) : `round matches within inside json_text json_int json_decimal json_bool json_get json_id contains contains_all starts_with only only_alnum file_name file_size file_type now today date extract lower upper trim trim_ascii chr lpad length word_count replace substring split_part strpos coalesce count sum min max random_token secret decimal`. Préfixe ton nom : `app_extract`.

Mots réservés, refusés comme nom de table, colonne, alias (E0101) : liste de `lingot://spec`, section Lexique.

Fichier facultatif : `action a(avatar file as image(1200) = null)`. CSV d'import : `true`, `false` pour un `bool`.
