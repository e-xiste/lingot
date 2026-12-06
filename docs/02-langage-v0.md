# Langage Lingot v0

Cette spécification est le contrat du compilateur. Tout ce qui n'y figure pas est refusé avec une erreur. L'application `reference/todo/` l'illustre en entier.

## 1. Projet

```
app/
  lingot.toml          configuration
  *.lingot             déclarations (ordre et découpage libres)
  templates/*.html     gabarits de pages
```

`login_page` désigne une page déclarée par `page`.

Tous les fichiers `.lingot` sont lus comme une seule source. Le découpage conseillé est `schema.lingot`, `policies.lingot`, `views.lingot`, `actions.lingot`, `pages.lingot`.

`lingot.toml` :

```toml
name = "todo"

[server]
port = 8080

[auth]
login_page = "/login"     # où renvoyer un visiteur anonyme
password_min_length = 8

[data]
path = "data/todo.redb"
```

### Clés ajoutées après le POC (6 décembre 2026)

- `[server] proxies = n` (0 à 4, 0 par défaut) : nombre de mandataires de confiance devant Lingot. L'adresse du client est alors la n-ième entrée de `X-Forwarded-For` en partant de la fin, celle qu'a écrite le mandataire le plus éloigné ; les entrées plus à gauche viennent du client et ne sont pas crues. Sans entrée lisible, l'adresse de la connexion.
- `[auth] login_attempts_per_minute = n` (1 à 1000, 10 par défaut) : échecs de connexion admis par minute, par adresse e-mail et par client. Seuls les échecs comptent ; la limite atteinte, `auth_login` rend `rate_limited` jusqu'à la minute suivante.

## 2. Lexique

- Mots-clés insensibles à la casse ; la forme canonique est en minuscules.
- Identifiants : `[a-z_][a-z0-9_]*`. Le préfixe `auth_` est réservé.
- Commentaires : `--` jusqu'à la fin de ligne.
- Chaînes : apostrophes simples, `''` pour une apostrophe.
- Paramètres : `:nom`.
- Session : `session.user_id` (type `id`, `null` pour un visiteur anonyme).
- Chaque déclaration se termine par `;`.

## 3. Types

| Type | Valeurs | Forme texte (URL, formulaire, JSON) |
|---|---|---|
| `id` | entier non signé 64 bits | décimal |
| `int` | entier signé 64 bits | décimal |
| `bool` | vrai, faux | `true`, `false` |
| `text` | UTF-8 | tel quel |
| `date` | jour civil | `AAAA-MM-JJ` |
| `timestamp` | instant UTC | RFC 3339 |
| énumération | une des valeurs déclarées | la valeur |

Il n'y a pas de nombres flottants. Toute valeur peut être `null` sauf contrainte `not null`.

## 4. Déclarations

Il existe huit déclarations : `enum`, `table`, `predicate`, `view`, `action`, `policy`, `page`, `expose`.

### 4.1 `enum`

```sql
enum priority ('low', 'normal', 'high');
```

L'ordre des valeurs est celui de la déclaration.

### 4.2 `table`

```sql
table tasks (
  id         id primary key,
  list_id    id not null references lists(id) on delete cascade,
  title      text not null,
  done       bool not null default false,
  due        date,
  priority   priority not null default 'normal',
  created_at timestamp not null default now(),
  unique (list_id, title)
);
```

Règles :

- La première colonne est toujours `id id primary key`. Sa valeur est attribuée par Lingot.
- `references t(id)` exige `on delete cascade` ou `on delete restrict`.
- `default` accepte un littéral, `now()`, `today()` ou `session.user_id`.
- `unique (a, b, ...)` est la seule contrainte de table.
- Les index ne se déclarent pas : le compilateur les déduit des vues, des actions et des contraintes.

Table intégrée, en lecture seule : `auth_user (id id, email text, created_at timestamp)`. Les adresses y sont en minuscules et uniques. Le hachage du mot de passe n'est pas accessible.

### 4.3 `predicate`

Une expression booléenne nommée, réutilisable dans les règles, les vues et les actions.

```sql
predicate can_read_list(list_id id) as
  exists (select 1 from members m
          where m.list_id = :list_id and m.user_id = session.user_id);
```

Appel : `can_read_list(:list_id)` ou `can_read_list(t.list_id)`. Les prédicats ne sont pas récursifs.

### 4.4 `view`

```sql
view list_tasks(list_id id, done bool = null, tag_id id = null) as
  select t.id, t.title, t.done, t.due, t.priority
  from tasks t
  where t.list_id = :list_id
    and (:done is null or t.done = :done)
  order by t.due nulls last, t.id
  page 50;
```

Forme : `view nom(param type [= défaut], ...) [returns one] as <select> [page n];`

- Un paramètre sans défaut est obligatoire.
- `returns one` : la vue rend un objet. Zéro ligne donne « introuvable » (404).
- `page n` : pagination par curseur. La vue reçoit un paramètre implicite `cursor` et rend `rows` et `next_cursor` (`null` à la fin). Le `order by` doit se terminer par une colonne unique.
- Toute vue sans `returns one` porte soit `page n`, soit `limit n` avec n ≤ 1000.

Sous-ensemble de `select` accepté :

| Élément | Formes acceptées |
|---|---|
| Projection | colonnes, expressions (arithmétique comprise) avec `as alias` obligatoire, `array(select ...) as nom`, `(select <agrégat> ...) as nom` |
| `from` | une table avec alias, puis `join` et `left join` sur des égalités de colonnes |
| `where` | `and`, `or`, `not`, `=`, `<>`, `<`, `<=`, `>`, `>=`, `between`, `+`, `-`, `*`, `/`, `%`, `||`, `is null`, `is not null`, `in (littéraux)`, `exists (...)`, `not exists (...)`, appels de prédicats |
| Filtre optionnel | `(:p is null or <condition utilisant :p>)`, seule forme admise |
| Agrégats | `count(*)`, `count(col)`, `sum(col)`, `min(col)`, `max(col)`, chacun avec `filter (where ...)` facultatif ; l'argument peut être un calcul : `sum(l.qty * l.price)` |
| `group by` | colonnes |
| `order by` | colonnes, `asc` ou `desc`, `nulls first` ou `nulls last` |
| Fonctions | `now()`, `today()`, `date(timestamp)`, `extract(champ from x)`, `lower(text)`, `upper(text)`, `trim(text)`, `lpad(x, n, 'c')`, `length(text)` (un nombre de caractères), `coalesce(a, b)` |

`today()` est le jour courant dans le fuseau `[server] timezone` de `lingot.toml` (nom IANA comme `"Europe/Paris"`, lu dans `/usr/share/zoneinfo` ; UTC par défaut, ajout du 5 décembre 2026). `now()` et les `timestamp` restent en UTC ; `extract`, `date(...)` et `date ± interval` lisent le même fuseau que `today()` (voir « seconde tranche » plus bas).


`array(select ...)` rend une liste d'objets pour chaque ligne. La sous-requête est corrélée par égalité, porte son propre `order by` et un `limit` ≤ 100.

`(select <agrégat> from ... where ...) as nom` rend un total pour chaque ligne (ajout du 5 décembre 2026). Elle projette un seul agrégat (`count`, `sum`, `min`, `max`, ou `coalesce` d'un agrégat), est corrélée par égalité, et ne porte ni `group by`, ni `order by`, ni `limit`. Elle n'existe que dans la projection d'une vue ; on ne trie ni ne filtre sur sa valeur. Une infraction est une E0404.

Règles de performance, vérifiées à la compilation :

- Chaque accès à une table est borné par au moins une égalité sur un paramètre, sur `session.user_id` ou sur une colonne de jointure. Un parcours complet de table est une erreur.
- Une inégalité est admise sur la colonne qui suit les égalités.
- Le tri d'une vue paginée est servi par un index. Un tri en mémoire n'est admis que pour une vue à `limit`.

#### Arithmétique (ajout du 6 décembre 2026, après le POC)

Jusqu'ici toute arithmétique était refusée par E0110. Première tranche :

- Opérateurs binaires `+`, `-`, `*`. `*` lie plus fort que `+` et `-` ; à priorité égale, l'évaluation va de gauche à droite ; les parenthèses regroupent. Le moins unaire s'applique à un `int` (`-t.qty`, `-(a + b)`). La division `/` et le modulo `%` sont venus avec la seconde tranche, ci-dessous.
- Types admis, tout autre mélange étant une E0205 :

| Opération | Résultat |
|---|---|
| `int + int`, `int - int`, `int * int` | `int` |
| `date + int`, `date - int`, `int + date` | `date`, décalée d'autant de jours |
| `date - date` | `int`, un nombre de jours |

  Aucune arithmétique sur `text`, `bool`, `id` ni sur une énumération ; celle des `timestamp` passe par les durées de la seconde tranche. Les types ne se convertissent pas, sauf vers le texte à côté d'un `||` (troisième tranche, plus bas). Un littéral texte à côté d'une date se lit comme une date (`:d - '2026-01-01'`). Le littéral `null` comme opérande est refusé (E0205) : le résultat serait toujours `null`.
- `null` se propage : un opérande `null` donne `null`. Le résultat d'un calcul peut donc être `null` dès qu'un opérande peut l'être, et ne va alors pas dans une colonne `not null` sans `coalesce`.
- Débordement : les `int` sont des entiers signés de 64 bits, calculés avec vérification ; une date reste entre `0000-01-01` et `9999-12-31`, un instant aussi. Hors de ces bornes, l'exécution s'arrête avec le code `overflow`, sans enroulement ni valeur approchée. Dans une action, c'est un échec comme celui d'un `check` : rien n'est écrit. Dans une vue, la requête échoue : 400, `{"error": {"code": "overflow"}}` par l'API, page d'erreur 400 portant `X-Lingot-Error: overflow` pour une page.
- Où : partout où une expression est admise. Projection d'une vue (avec `as nom`), `where`, bornes d'un `between`, `check`, `values`, `set` d'un `update`, `return`, argument et `filter` d'un agrégat (`sum(l.qty * l.price)`), corps d'un `predicate`, condition d'une `policy`. Le `set` d'un `update` lit la ligne qu'il modifie : `update stock set qty = qty + 1 where ...`. Un défaut de colonne ou de paramètre, un élément de `in (...)`, un argument de `load`, `group by` et `order by` n'acceptent toujours pas de calcul.
- Index : un calcul qui ne lit aucune colonne de la table filtrée (paramètres, littéraux, `today()`, colonnes d'une table déjà jointe) est une valeur fixe pour la requête et borne l'index comme le ferait un paramètre : `where t.user_id = session.user_id and t.due >= today() - 7` parcourt l'index `(user_id, due)` à partir de la borne. Un calcul qui lit une colonne de la table (`t.due + 7 >= today()`) est un filtre appliqué après la lecture de l'index, jamais une borne. Une égalité avec un calcul sans paramètre ni colonne (`t.day = today() - 1`) ne suffit pas plus qu'un littéral à borner une table (E0401).
- Règles d'accès : un paramètre pris dans un calcul ne compte pas comme « paramètre que la règle lit » pour E0305 (`where id = :id` est couvert, `where qty = :n + 1` ne l'est pas).
- Plafond : mille opérateurs (logiques et arithmétiques confondus) par déclaration, au-delà E0106.

#### Arithmétique, seconde tranche (ajout du 6 décembre 2026)

Division, durées et lecture du calendrier. Tout ce que dit la première tranche (où un calcul est admis, `null`, débordement, index, règles d'accès, plafond) vaut ici.

**Division et modulo entiers.** `int / int` et `int % int` rendent un `int`. Même priorité que `*`, de gauche à droite : `a / b * c` est `(a / b) * c`. Comme PostgreSQL, `/` tronque vers zéro (`-7 / 2` vaut `-3`) et `%` prend le signe du dividende (`-7 % 2` vaut `-1`). Aucun autre type n'admet `/` ni `%` (E0205). Diviseur nul : l'exécution s'arrête avec le code `division_by_zero`, par la même voie que `overflow` (400, rien n'est écrit, code ajouté à ceux de l'action). `-9223372036854775808 / -1` est un `overflow` ; son reste vaut 0. Un arrondi s'écrit `(prix * pourcent + 50) / 100`.

**Durées.** `interval` est un type d'expression : ni colonne, ni paramètre (E0208), ni valeur projetée par une vue, rendue par une action ou stockée (E0205, dont le `fix` propose `extract(epoch from ...)`). Une durée naît d'un littéral ou d'une différence d'instants, et finit dans un instant, une comparaison ou un nombre de secondes.

- Littéral : `interval '<n> <unité>'`, `n` entier non signé, une espace, une unité parmi `second`, `minute`, `hour`, `day` ou leurs pluriels. Toute autre forme (`'1 month'`, `'1 hour 30 minutes'`, `'1.5 hours'`, un signe) est une E0110. Une durée calculée se multiplie : `:n * interval '1 minute'`. Un jour vaut 24 heures.
- Opérations, tout autre mélange étant une E0205 :

| Opération | Résultat |
|---|---|
| `int * interval`, `interval * int` | `interval` |
| `interval + interval`, `interval - interval` | `interval` |
| `timestamp + interval`, `interval + timestamp`, `timestamp - interval` | `timestamp` |
| `timestamp - timestamp` | `interval` |
| `date + interval`, `date - interval` | `timestamp` |

- `date ± interval` est le passage d'une date à un instant : minuit de ce jour dans le fuseau de l'application, décalé de la durée. `:day + interval '0 seconds'` est le début du jour. Si minuit n'existe pas ce jour-là (avance d'heure à minuit), c'est l'instant du changement ; s'il existe deux fois, le premier. Attention aux jours de changement d'heure : `:day + interval '1 day'` est minuit plus 24 heures, pas le minuit suivant ; le début du lendemain s'écrit `:day + 1 + interval '0 seconds'`.
- Deux durées se comparent (`=`, `<>`, `<`, `<=`, `>`, `>=`, `between`) : `now() - t.created_at >= interval '2 hours'`. Une durée ne se compare à rien d'autre.
- Pas de moins unaire, pas de division d'une durée, pas d'`interval + date` (écrire `date + interval`).
- Une durée se compte en microsecondes, comme un instant, sur 64 bits signés ; au-delà, `overflow`.

**`extract(<champ> from <expr>)`** rend un `int`.

| Argument | Champs |
|---|---|
| `timestamp` | `year`, `month`, `day`, `hour`, `minute`, `second`, `dow` (0 = dimanche), `epoch` |
| `date` | `year`, `month`, `day`, `dow` |
| `interval` | `epoch` |

Les champs calendaires d'un instant se lisent dans le fuseau de l'application ; `epoch` n'en dépend pas (secondes entières depuis 1970 UTC, arrondies vers le bas comme `second`). L'`epoch` d'une durée est son nombre de secondes entières, tronqué vers zéro. Tout autre champ ou type est une E0205 dont le `fix` liste les champs admis.

**`date(<timestamp>)`** rend la `date` de l'instant dans le fuseau de l'application.

**Index.** Comme en première tranche, une expression qui ne lit aucune colonne de la table filtrée borne l'index : `where b.staff_id = :staff and b.start >= :day + interval '0 seconds' and b.start < :day + 1 + interval '0 seconds'` parcourt l'index `(staff_id, start)` entre les deux bornes ; `where b.staff_id = :staff and b.status = 'pending' and b.created_at <= now() - interval '2 hours'` parcourt `(staff_id, status, created_at)`. Une expression qui lit une colonne de la table (`b.start + b.duration_min * interval '1 minute' > :start`, `extract(hour from b.start) = 9`, `date(b.start) = :day`) reste un filtre après lecture. La règle de base ne change pas : il faut toujours une égalité sur un paramètre, la session ou une colonne de jointure ; `b.status = 'pending'` seul ne borne pas une table (E0401).

#### Texte (troisième tranche, ajout du 6 décembre 2026)

Jusqu'ici `||` était refusé par E0110 et il n'existait que `lower` et `length`. Tout ce que dit la première tranche sur les endroits où une expression est admise, sur `null`, sur les index, sur les règles d'accès et sur le plafond d'opérateurs vaut ici.

**Concaténation.** `a || b` rend un `text`. Elle lie moins fort que `+` et `-`, plus fort que les comparaisons, et s'évalue de gauche à droite, comme dans PostgreSQL : `a + 1 || b = c || d` se lit `((a + 1) || b) = (c || d)`.

- Au moins un des deux opérandes est un `text` (un littéral compte). L'autre peut être un `int`, une `date`, un `timestamp` ou une énumération : il est converti. `c.cents || c.uses` est donc une E0205, `'' || c.cents || c.uses` est admis.

| Opérande | Forme texte |
|---|---|
| `int` | décimale, avec `-` si négatif : `-1492` |
| `date` | `AAAA-MM-JJ` : `2027-03-02` |
| `timestamp` | celle de l'API JSON, RFC 3339 en UTC : `2027-03-02T09:00:00Z`, ou `2027-03-02T09:00:00.250000Z` (six décimales) quand l'instant a une fraction de seconde. Le fuseau de l'application n'y change rien |
| énumération | sa valeur : `repair` |

- `bool`, `id` et `interval` sont refusés (E0205 ; le `fix` dit quoi écrire à la place). Le littéral `null` comme opérande aussi, comme en arithmétique : le résultat serait toujours `null`.
- `null` se propage : `x || y` est `null` dès que `x` ou `y` l'est. Pour l'éviter : `coalesce(x, '')`.

**Fonctions.**

| Fonction | Résultat |
|---|---|
| `upper(text)` | le texte en majuscules (Unicode : `ß` devient `SS`) |
| `trim(text)` | le texte sans les espaces blancs de début et de fin (espaces blancs Unicode : espace, tabulation, saut de ligne, espace insécable...). PostgreSQL ne retire que l'espace ordinaire |
| `lpad(x, n, 'c')` | `x` complété à gauche par le caractère `c` jusqu'à `n` caractères. `x` est un `text` ou un `int` (converti comme pour `\|\|`), `n` un littéral entier de 1 à 100, `'c'` un littéral d'un seul caractère |
| `length(text)` | inchangé : un nombre de caractères (points de code Unicode), pas d'octets |

`lpad` ne tronque jamais : un texte déjà plus long que `n` est rendu tel quel (`lpad('abc', 1, '.')` vaut `abc`). C'est un écart assumé avec PostgreSQL, qui couperait à `a` : un nombre mal dimensionné reste lisible au lieu d'être faux. Le signe d'un `int` négatif est un caractère comme un autre : `lpad(-5, 4, '0')` vaut `00-5`.

Un montant en centimes s'affiche ainsi (pour un montant positif ou nul) :

```sql
select (o.cents / 100) || ',' || lpad(o.cents % 100, 2, '0') || ' €' as amount  -- 1492 donne « 14,92 € »
```

**Taille.** Un texte produit par `||`, `upper`, `trim` ou `lpad` fait au plus 65 536 octets (UTF-8). Au-delà, l'exécution s'arrête avec le code `overflow`, par la même voie que le débordement d'un calcul : 400, rien n'est écrit, code ajouté à ceux de l'action.

**Où.** Partout où une expression est admise : projection d'une vue (avec `as nom`), `where`, `check`, `values`, `set`, `return`, `let ... = select`, prédicats et règles.

**Index.** Une expression de texte qui ne lit aucune colonne de la table filtrée est une constante de la requête et borne l'index comme un paramètre : `where c.code = upper(trim(:code))` lit une seule ligne par l'index `unique (code)`. Si elle lit une colonne de la table (`upper(c.code) = :code`), c'est un filtre après lecture, qui ne borne rien à lui seul (E0401).

**Règles d'accès.** Un paramètre pris dans `||`, `upper`, `trim` ou `lpad` ne compte pas comme « paramètre que la règle lit » pour E0305 : `where code = :code` est couvert, `where code = upper(:code)` ne l'est pas, puisque la règle a contrôlé une autre valeur.

### 4.5 `action`

```sql
action create_task(list_id id, title text, due date = null,
                   priority priority = 'normal') as
begin
  check length(:title) between 1 and 200 else 'title_length';
  let task_id = insert into tasks (list_id, title, due, priority)
                values (:list_id, :title, :due, :priority) returning id;
  return :task_id as id;
end;
```

Le corps est une transaction : tout réussit, ou rien n'est écrit. Instructions admises, dans l'ordre d'écriture :

| Instruction | Forme |
|---|---|
| `check` | `check <expression booléenne> else '<code>';` Échec : l'action s'arrête avec ce code |
| `insert` | `insert into t (cols) values (...)` ou `insert into t (cols) select ...`, avec `on conflict do nothing` facultatif |
| `let` | `let nom = insert ... returning col;` ou `let nom = select <expr> from ... where ...;` (ajout du 6 décembre 2026, ci-dessous). La valeur se lit ensuite par `:nom` |
| `update` | `update t set col = expr, ... where <condition>;` Le `where` est obligatoire |
| `delete` | `delete from t where <condition>;` Le `where` est obligatoire |
| `return` | `return <expr> as nom, ...;` Dernière instruction, facultative |

Les règles de performance des vues s'appliquent aux `where` et aux `select` des actions.

#### Lire une valeur : `let nom = select ...` (troisième tranche, ajout du 6 décembre 2026)

Jusqu'ici une action ne lisait rien d'autre qu'une présence (`check exists`) et ne pouvait ni comparer un nombre de lignes, ni copier la valeur d'une ligne. Une action lit maintenant une valeur de trois façons : `check exists (...)`, `insert ... select`, et `let`.

```sql
let n = select count(*) from files f where f.booking_id = :booking_id;
check :n < 3 else 'too_many';
let price = select s.price_cents from services s where s.id = :service_id;
check :price is not null else 'unknown_service';
```

Forme : `let nom = select <expr> from <table alias> [join ...] where <condition>;`

- Une seule expression projetée, sans `as` (E0216).
- Soit un agrégat : `count(*)`, `count(c)`, `sum`, `min`, `max`, chacun avec `filter (where ...)` facultatif, ou `coalesce(<agrégat>, <valeur>)`. Il rend toujours une valeur : sans ligne, `count` vaut 0, les autres `null`. Un agrégat pris dans un calcul (`count(*) + 1`) est une E0214 : on lit l'agrégat, puis on calcule avec `:nom`.
- Soit une expression sans agrégat. Le `where` désigne alors une ligne au plus : égalité sur la clé primaire de la table, ou sur toutes les colonnes d'une contrainte `unique` ; une table jointe est tenue à la même règle. Sinon c'est une E0216, dont le `fix` propose l'égalité sur `id` ou un agrégat. Sans ligne, la valeur est `null`.
- Bornée comme une vue : mêmes règles d'index, jamais de parcours complet (E0401). Ni `group by`, ni `order by`, ni `limit` (E0216), ni `page` (E0110), ni `array(...)`, ni sous-requête d'agrégat (E0404).
- `:nom` a le type de l'expression. Il peut être `null`, sauf pour `count` et pour `coalesce(<agrégat>, <valeur non nulle>)` ; une valeur lue dans une ligne est toujours tenue pour possiblement nulle, puisque la ligne peut manquer. Une durée ne se lit pas (E0205).
- La lecture se fait dans la transaction de l'action, comme celle d'un `check exists` : elle voit les écritures des instructions précédentes. Un compte lu après un `insert` de la même action le compte.
- Le nom est neuf : ni paramètre, ni autre `let` (E0207). Il n'est lisible qu'après son instruction.
- Règles d'accès : une valeur lue par `let ... = select` ne désigne **jamais** la ligne d'un `update` ou d'un `delete` pour E0305, même si le `select` qui l'a lue était filtré par `session.user_id`. Seul `let ... = insert ... returning` désigne une ligne, celle que l'action vient de créer. Pour écrire une ligne trouvée par une lecture, le `where` de l'écriture porte lui-même `session.user_id` ou un paramètre que la règle lit.

Un agrégat reste refusé dans une condition (`check count(*) < 3`, E0214) et dans un `exists` : on le lit par `let`, puis le `check` porte sur `:nom`.

Codes d'erreur produits par Lingot lui-même : `invalid_param` (valeur mal formée), `unique_violation`, `foreign_key_violation`, `overflow` (débordement d'un calcul) et `division_by_zero` (ajouts du 6 décembre 2026).

Actions intégrées :

| Action | Paramètres | Résultat | Codes d'erreur |
|---|---|---|---|
| `auth_signup` | `email text, password text` | ouvre la session | `email_invalid`, `email_taken`, `password_too_short` |
| `auth_login` | `email text, password text` | ouvre la session | `invalid_credentials` |
| `auth_logout` | aucun | ferme la session | aucun |
| `auth_create_token` | `label text` | `token` (montré une seule fois) | aucun |

### 4.6 `policy`

```sql
policy list_tasks: can_read_list(:list_id);
policy my_lists: authenticated;
```

Forme : `policy <vue ou action>: public | authenticated | <expression booléenne>;`

- L'expression lit les paramètres, `session.user_id`, les prédicats et `exists (...)`.
- Une expression implique `authenticated`.
- La règle est évaluée avant l'exécution, dans la même transaction pour une action.
- **Toute vue et toute action a exactement une règle.** Son absence est une erreur de compilation.

### 4.7 `page`

```sql
page "/lists/{list_id}" (list_id id, done bool = null, tag_id id = null, cursor text = null)
  load list  = list_detail(list_id => :list_id)
  load tasks = list_tasks(list_id => :list_id, done => :done, tag_id => :tag_id, cursor => :cursor)
  render "list.html" layout "base.html";
```

- Les segments `{nom}` du chemin sont des paramètres déclarés ; les autres viennent de la chaîne de requête. Une valeur vide vaut `null`. Une valeur mal formée donne 400.
- `load nom = vue(param => expr, ...)` : les arguments sont toujours nommés. Un argument est un paramètre de la page (`:nom`), un littéral ou `session.user_id`. Un `load` ne lit pas le résultat d'un autre `load` : si une page a besoin d'une valeur dérivée, la vue la calcule par jointure.
- Les chemins qui commencent par `/_action/`, `/_lingot/` ou `/api/` sont réservés. Un segment `{nom}` correspond à un paramètre sans défaut.
- `layout` est facultatif. Le gabarit de mise en page place le contenu avec `{{> content}}`.
- L'accès à la page découle des vues chargées : visiteur anonyme renvoyé vers `login_page`, règle refusée donnant 403, vue `returns one` vide donnant 404.
- Une page sans `load` est publique. Pour la réserver aux utilisateurs connectés, écrire `authenticated` avant `render` :

```sql
page "/settings" ()
  authenticated
  render "settings.html" layout "base.html";
```

Forme complète : `page "<chemin>" (<params>) [authenticated] [load ...]* render "<gabarit>" [layout "<gabarit>"];`

### 4.8 `expose`

```sql
expose view list_tasks as get "/api/lists/{list_id}/tasks";
expose action create_task as post "/api/lists/{list_id}/tasks" status 201;
```

- Le chemin commence par `/api/`.
- Paramètres : segments du chemin, puis chaîne de requête (`get`) ou corps JSON (`post`).
- Authentification : `Authorization: Bearer <jeton>`. Les cookies sont ignorés sur `/api/`.
- Réponses : vue paginée ou à `limit` `{"rows": [...], "next_cursor": ...}` ; vue `returns one` un objet ; action l'objet de `return`, ou `{}`.
- Erreurs : `{"error": {"code": "..."}}` avec 400 (paramètre ou `check`), 401 (jeton absent ou invalide), 403 (règle refusée), 404 (introuvable).

## 5. Gabarits

Les gabarits sont du HTML avec un sous-ensemble de la syntaxe Handlebars.

| Construction | Effet |
|---|---|
| `{{ chemin }}` | Sortie échappée selon le contexte (texte, attribut, URL) |
| `{{#each liste as nom}} ... {{else}} ... {{/each}}` | Boucle ; `else` si la liste est vide |
| `{{#if expr}} ... {{else}} ... {{/if}}` | Condition |
| `{{> nom}}` | Inclusion de `templates/_nom.html`, dans la portée courante |

Un `load` d'une vue `returns one` est un objet : `{{task.title}}`. Un `load` de toute autre vue, paginée ou à `limit`, porte ses lignes dans `rows` : `{{#each tasks.rows as t}}`. Une vue paginée porte aussi `next_cursor`, vide à la dernière page.

Chemins disponibles : les noms des `load`, `params.<nom>`, `session.user_id`, `request.path`, `request.error` (code de la dernière action échouée) et `request.result.<nom>` (résultat de la dernière action réussie, lisible une fois).

Expressions de `#if` : un chemin (faux si `null`, `false`, chaîne vide ou liste vide), `==`, `!=`, `and`, `or`, `not`, et les littéraux.

Il n'existe aucune sortie non échappée.

Règles de sécurité, vérifiées à la compilation :

- `<script>` et les attributs `on*` sont refusés. Aucune interpolation dans `<style>`, dans un attribut `style` ou `srcdoc`, dans un commentaire HTML, ni dans `<meta>` ou `<base>`.
- La valeur d'un attribut d'URL (`href`, `src`, `action` et les autres attributs qui portent une URL) commence par un littéral `/`, `?` ou `#`. Chaque valeur interpolée y est encodée en pourcent. Une URL sans interpolation peut aussi commencer par `https://`, `http://`, `mailto:` ou `tel:`.
- Les blocs `{{#if}}` et `{{#each}}` s'écrivent autour des balises, pas à l'intérieur d'une balise.

### Formulaires

```html
<form lingot-action="create_task" lingot-then="/lists/{{list.id}}">
  <input type="hidden" name="list_id" value="{{list.id}}">
  <input name="title">
  <button>Ajouter</button>
</form>
```

- Le compilateur vérifie que chaque champ `name` est un paramètre de l'action et que chaque paramètre obligatoire a un champ.
- Il ajoute la méthode, la cible et le jeton CSRF.
- Une case à cocher absente vaut `false`. Un champ vide vaut `null` pour un paramètre à défaut `null`.
- Succès : redirection 303 vers `lingot-then` (par défaut, la page courante). `lingot-then` est calculé à l'affichage du formulaire : `request.result` n'y est pas lisible (E0507).
- Échec : redirection 303 vers la page d'origine ; `request.error` porte le code.

### Protocole HTTP des formulaires et des erreurs

Ce que le serveur fait, utile pour tester une application sans navigateur :

- Un formulaire `lingot-action="nom"` devient `POST /_action/nom` (`application/x-www-form-urlencoded`) avec trois champs cachés : `_csrf`, `_back` (la page d'origine) et `_then` (la valeur de `lingot-then`).
- Le jeton `_csrf` est lié au cookie de session, ou, pour un visiteur anonyme, au cookie `lingot_anon` posé par la page. Pour poster à la main : charger la page, garder ses cookies, reprendre ses champs cachés.
- Une case à cocher sans `value` envoie `on`, lu comme `true`.
- Succès : 303 vers `_then`. Échec d'un `check` ou paramètre invalide : 303 vers `_back`, le code dans `request.error`.
- Toute réponse d'erreur porte l'en-tête `X-Lingot-Error` (le code du `check`, ou `csrf`, `origin`, `policy`, `invalid_param`, `not_found`...). Une page d'erreur porte la raison dans `data-lingot-reason` et une phrase qui dit quoi corriger.
- API : `{"error": {"code": "invalid_param", "param": "<nom>", "expected": "<forme attendue>"}}`. Autres codes : `invalid_json`, `invalid_cursor`, `unauthenticated`, `forbidden`, `not_found`, `method_not_allowed` (405, avec `Allow`), `body_too_large` (413, corps limité à 64 Kio), `unsupported_media_type` (415). Un paramètre répété ou inconnu est refusé.
- Une vue `returns one` dont la règle dépend de la ligne répond 403, pas 404, pour une ligne absente : la règle est évaluée d'abord et ne révèle pas l'existence d'une ligne.
- `GET /_lingot/health` répond `ok`. `HEAD` suit `GET`.
- `lingot serve` écrit une ligne par requête : horodatage, méthode, chemin, statut, durées, et `error="..."` le cas échéant.
- `lingot dev` : si la source est fautive, la version précédente reste servie ; chaque réponse porte alors `X-Lingot-Dev: stale` et `GET /_lingot/dev/status` rend `{"stale": true, "reloads": 3, "errors": "..."}` (`reloads` compte les rechargements appliqués). Un changement de tables sur une base non vide, ou une contrainte `unique` que les lignes existantes violent, est refusé de la même façon.

### Fichiers statiques (ajout du 6 décembre 2026, après le POC)

Le dossier `static/`, à côté de `templates/`, est servi sous `/static/<nom>`, sans session.

- Dossier à plat. Nom en minuscules, chiffres, `.`, `_`, `-`. Extensions servies : `css`, `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `svg`, `ico`, `woff2`, `txt`. Ni HTML ni JavaScript. 2 Mio au plus par fichier, 200 fichiers au plus. Tout écart est l'erreur E0108.
- Dans un gabarit, une URL `/static/<nom>` s'écrit en entier, sans interpolation, et le fichier doit exister : sinon E0509. Une chaîne de requête ou une ancre après le nom est admise.
- Le préfixe `/static/` est réservé : une page ne peut pas s'y déclarer (E0508).
- Réponse : type de contenu déduit de l'extension, `ETag` (empreinte du contenu), `Cache-Control: no-cache` (le navigateur revalide, 304 si inchangé), `X-Content-Type-Options: nosniff` et une politique de contenu fermée, pour qu'un SVG ouvert seul n'exécute rien.
- Les fichiers sont chargés en mémoire à la vérification ; `lingot dev` les recharge comme le reste de la source.
- L'attribut `style` et la balise `<style>` restent neutralisés par `Content-Security-Policy: default-src 'self'` : le style passe par une feuille de `static/`.

## L'opérateur (6 décembre 2026)

L'opérateur est celui qui exploite l'application : il vide une boîte d'envoi, lance un travail de fond, règle l'horloge d'un banc d'essai. Il n'est pas un utilisateur : il n'a ni compte ni session. Il se présente avec un secret que seul le déploiement connaît.

### Configuration

```toml
[operator]
token_env = "TEST_TOKEN"   # nom d'une variable d'environnement : [A-Z][A-Z0-9_]*
header = "X-Test-Token"    # en-tête HTTP, commence par X-, comparé sans casse
```

Les deux clés ou aucune (E0130). `lingot.toml` porte le **nom** de la variable, jamais le secret. La variable est lue une fois, au démarrage du serveur.

### La règle `operator`

```sql
policy outbox_all: operator;
```

- Sans section `[operator]`, la règle ne compile pas (E0306).
- Une requête passe si et seulement si la variable d'environnement était définie et non vide au démarrage, et que l'en-tête, présent une seule fois, lui est égal. La comparaison se fait en temps constant.
- Sinon la réponse est **404, exactement celle d'une route inconnue** : même corps, mêmes en-têtes. Une mauvaise méthode sur un chemin qui n'a que des routes `operator` répond 404 aussi ; `Allow` ne cite les méthodes de l'opérateur qu'à l'opérateur.
- Ni session, ni jeton d'API, ni jeton CSRF. `session.user_id` vaut `null`.
- Une unité `operator` ne s'atteint que par `expose` et par `schedule` : un `load` de page ou un formulaire `lingot-action` qui la vise est une erreur (E0306). Aucune route `/_action/<nom>` n'existe pour elle.
- Sa route `expose` prend n'importe quel chemin hors des préfixes `/_action/`, `/_lingot/` et `/static/` (E0601). Elle ne prend pas le chemin d'une page, quelle que soit la méthode (E0602). Les autres `expose` restent sous `/api/`.

### Ce qu'une unité `operator` a le droit de faire

Dans une vue ou une action `operator`, et là seulement :

- la règle « chaque table est atteinte par une égalité » (E0401) ne s'applique pas ;
- le `where` d'un `select`, d'un `update` et d'un `delete` est facultatif ;
- E0305 ne s'applique pas (il n'y a pas d'utilisateur).

Le planificateur choisit toujours le meilleur index et en déduit un s'il le faut : `where status = 'pending' and created_at <= now() - interval '2 hours'` donne l'index `(status, created_at)`. Sans condition utilisable, la table est lue dans l'ordre de sa clé primaire. `lingot explain` écrit `Policy operator` et marque l'accès `(full scan, operator only)` ; `lingot access` ajoute une ligne `scans:`.

Une vue `operator` garde l'obligation `returns one`, `page` ou `limit`. Rien ne change pour les autres unités : les mêmes sources restent refusées avec `authenticated` ou `public`.

### Nombre de lignes touchées

```sql
let n = update bookings set status = 'cancelled' where id = :id and owner = session.user_id;
let m = delete from outbox;
```

Dans toute action, `let nom = update ...;` et `let nom = delete ...;` donnent un `int` jamais nul : le nombre de lignes de la table visée que l'instruction a touchées (les suppressions en cascade ne comptent pas). Ce nombre ne désigne pas une ligne au sens de E0305.

### `put` et `delete`

```sql
expose action rename as put "/api/items/{id}";
expose action remove as delete "/api/items/{id}";
```

Toute action s'expose en `post`, `put` ou `delete`. `put` lit un corps JSON, comme `post`. `delete` ne demande ni corps ni `Content-Type` : ses paramètres viennent du chemin et de la chaîne de requête.

### L'horloge

Deux actions intégrées existent dès que `[operator]` est configuré. Leur règle est `operator` ; leur écrire une `policy` est une erreur (E0303), les exposer sans la section aussi (E0306).

| Action | Exposée en | Effet |
|---|---|---|
| `clock_set(now timestamp = null)` | `put` ou `post` | fige l'horloge à `now` ; la rend réelle si `now` est `null` ou absent |
| `clock_read()` | `get` (la seule action dans ce cas) | lit l'horloge |

Les deux répondent `{"now": "2027-03-01T08:00:00Z", "fixed": true}`.

Une horloge figée n'avance pas. Elle vaut pour `now()`, `today()`, les défauts de colonne `default now()` et `default today()`, et tout calcul de la source ; `auth_user.created_at`, qui se lit depuis la source, la suit aussi. Elle peut reculer. Elle ne vaut **pas** pour les sessions, les jetons, la limite de connexion, les journaux ni les `ETag` : ils gardent l'heure réelle.

L'état est en mémoire : l'horloge est réelle à chaque démarrage. Toute lecture d'heure de la source passe par un seul point (`lingot-web/src/clock.rs`), une lecture atomique sans verrou.

### `schedule`

```sql
schedule run_jobs every interval '60 seconds';
```

- `schedule` est la neuvième déclaration du langage. L'intervalle va d'une seconde à un jour.
- L'action est déclarée par l'application (pas intégrée), sa règle est `operator`, elle n'a aucun paramètre obligatoire, et elle n'est planifiée qu'une fois. Sinon : E0604.
- `lingot serve` et `lingot dev` exécutent l'action à son intervalle, la première fois un intervalle après le démarrage, par le même fil d'écriture que les requêtes (un seul écrivain). Les paramètres prennent leur défaut.
- Un échec est écrit sur la sortie d'erreur avec son code (`lingot: schedule `run_jobs` failed: <code>`) et n'arrête rien.
- Si une exécution dure plus que l'intervalle, l'échéance suivante est sautée : les exécutions ne s'empilent pas.
- **Tant que l'horloge est figée, aucune exécution automatique.** Elles reprennent quand elle redevient réelle. L'action exposée reste appelable à la main.
- En `dev`, un rechargement remplace les planifications par celles de la nouvelle source. À l'arrêt du serveur, plus aucune exécution ne part.

## 6. Commandes

| Commande | Effet |
|---|---|
| `lingot check <app> [--json]` | Vérifie toute la source |
| `lingot explain <app> <vue> [--json]` | Plan, index utilisés, lignes lues au pire |
| `lingot access <app> [--json]` | Pour chaque vue et action : sa règle et les tables qu'elle lit ou écrit |
| `lingot dev <app>` | Sert l'application et recharge à chaque changement |
| `lingot serve <app>` | Sert l'application en mode production |
| `lingot import <app> --dir <dossier>` | Charge un fichier CSV par table |

## 7. Erreurs

Chaque erreur a cette forme en JSON :

```json
{
  "code": "E0301",
  "file": "views.lingot",
  "line": 12,
  "column": 6,
  "message": "view `list_tasks` has no policy",
  "fix": "add `policy list_tasks: <rule>;` (use `authenticated` or a predicate)"
}
```

| Plage | Famille | Exemples |
|---|---|---|
| E01xx | Syntaxe | E0101 jeton inattendu ; E0102 `create table` écrit au lieu de `table` ; E0110 construction SQL hors du sous-ensemble |
| E02xx | Noms et types | table, colonne, paramètre ou prédicat inconnu ; types incompatibles ; alias manquant |
| E03xx | Accès | E0301 vue ou action sans règle ; E0302 règle en double |
| E04xx | Performance | E0401 parcours complet ; E0402 vue sans `page` ni `limit` ; E0403 tri paginé non servi par un index |
| E05xx | Pages | E0501 interpolation interdite ; E0502 URL non littérale ; E0503 champ inconnu ; E0504 paramètre obligatoire sans champ ; chemin de gabarit inconnu |
| E06xx | Exposition | chemin hors de `/api/` ; routes en conflit |

Le champ `fix` est obligatoire. Pour E0110, il nomme la construction admise la plus proche.

Liste complète des codes :

| Code | Sens |
|---|---|
| E0101 | Jeton inattendu |
| E0102 | `create ...` écrit au lieu de la déclaration Lingot |
| E0103 | Identifiant avec majuscule |
| E0104 | Préfixe réservé `auth_` |
| E0105 | Erreur lexicale (caractère inconnu, chaîne non fermée, commentaire `/* */`) |
| E0106 | Imbrication ou condition trop grande |
| E0107 | Fichier source illisible |
| E0110 | Construction SQL hors du sous-ensemble |
| E0120 | Syntaxe de gabarit |
| E0130 | `lingot.toml` invalide |
| E0201 | Table ou alias inconnu |
| E0202 | Colonne inconnue |
| E0203 | Paramètre inconnu |
| E0204 | Fonction ou prédicat inconnu, ou mauvais nombre d'arguments |
| E0205 | Types incompatibles |
| E0206 | Expression sélectionnée sans alias |
| E0207 | Nom en double |
| E0208 | Type inconnu |
| E0209 | Définition de table invalide |
| E0210 | Colonne non qualifiée |
| E0211 | Vue ou action inconnue |
| E0212 | Argument de `load` invalide |
| E0213 | Prédicat récursif |
| E0214 | Agrégat ou groupement invalide |
| E0215 | Valeur par défaut invalide |
| E0216 | Instruction d'écriture invalide |
| E0301 | Vue ou action sans règle |
| E0302 | Règle en double |
| E0303 | Règle pour une cible inconnue ou intégrée |
| E0304 | Règle qui ne dépend pas de l'utilisateur |
| E0305 | Écriture non couverte par la règle |
| E0306 | Règle `operator` mal employée |
| E0401 | Parcours complet |
| E0402 | Vue sans `page` ni `limit`, ou borne invalide |
| E0403 | Tri paginé non servi par un index |
| E0404 | `array(select ...)` ou `(select <agrégat> ...)` invalide |
| E0405 | `returns one` sur une vue qui peut rendre plusieurs lignes |
| E0501 | Interpolation ou balise interdite |
| E0502 | URL non admise |
| E0503 | Champ de formulaire inconnu |
| E0504 | Paramètre obligatoire sans champ |
| E0505 | Chemin de gabarit inconnu ou mal typé |
| E0506 | Gabarit introuvable |
| E0507 | Formulaire invalide |
| E0508 | Page ou route de page invalide |
| E0601 | Chemin d'API hors de `/api/` ou mal formé |
| E0602 | Routes en conflit |
| E0603 | Exposition invalide |
| E0604 | Planification (`schedule`) invalide |

Règles d'accès vérifiées en plus de la présence d'une règle :

- E0304 : une règle écrite comme expression dépend de `session.user_id`, directement, par un prédicat ou par `exists (...)`. `policy v: :a = :a;` est refusée.
- E0305 : dans une action qui n'est pas `public`, chaque `update` et chaque `delete` est borné par `session.user_id`, par un paramètre que la règle lit, ou par une ligne que l'action vient de créer (`let ... = insert ... returning`). Une valeur lue par `let ... = select` ne borne rien.

## 8. Hors v0

Ces éléments sont refusés par E0110 ou n'existent pas : durées en mois ou en années, `interval` comme type de colonne ou de paramètre, `union`, `with`, fonctions de fenêtrage, `having`, `distinct`, sous-requêtes autres que `exists`, `array` et l'agrégat par ligne, jointures non équi, nombres flottants, JSON en colonne, fichiers, tâches planifiées autres que `schedule` (section « L'opérateur »), effets externes, JavaScript côté navigateur, tests écrits en Lingot, TLS intégré, sous-ensemble TypeScript pour les actions.
