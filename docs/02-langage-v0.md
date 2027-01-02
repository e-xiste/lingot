# Langage Lingot v0

Cette spécification est le contrat du compilateur. Tout ce qui n'y figure pas est refusé avec une erreur. L'application `reference/todo/` l'illustre en entier.

## 1. Projet

```
app/
  lingot.toml          configuration
  *.lingot             déclarations (ordre et découpage libres)
  templates/*.html     gabarits de pages
```

`login_page` désigne une page déclarée par `page`. Depuis le 26 décembre 2026 (#39), cette page n'est exigée (E0508) que si l'application a des comptes ou si `lingot.toml` nomme `login_page`. Elle a des comptes si une page est `authenticated`, ou si une vue ou une action écrite par l'auteur refuse l'anonyme. Sans comptes, aucun visiteur n'est renvoyé vers elle.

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

### Version du langage (issue #14, 31 décembre 2026)

`lingot = "0.1"`, en tête de `lingot.toml` (hors de toute section), déclare la version du langage dans laquelle l'application est écrite. Sans la clé, l'application est en **0.1** : tout ce qui a été écrit avant cette règle l'est en 0.1, et rien ne change pour elle.

- Un binaire lit une plage de versions : `lingot version` l'imprime (`language 0.1 (reads 0.1 to 0.1)`).
- **E0130** pour une valeur qui n'est pas `"majeure.mineure"` (guillemets, deux entiers sans zéro de tête : ni `0.1.0`, ni `v0.1`), pour une version plus récente que le binaire (correction : un binaire qui la lit) et pour une version qu'il ne lit plus (correction : `lingot upgrade`).
- **`lingot upgrade <app> [--dry-run]`** réécrit l'application de sa version jusqu'à celle du binaire, étape par étape, puis la vérifie. Chaque changement est imprimé (`0.1→0.2: fichier: quoi`) ; le reste des fichiers est gardé à l'octet. Une réécriture qui demande un jugement n'est pas faite : `lingot check` désigne ensuite l'endroit, avec sa correction. La chaîne d'étapes est vérifiée avant toute écriture : une étape manquante n'écrit rien. `--dry-run` imprime et n'écrit rien. Sortie 0 si l'application se vérifie ensuite, 1 sinon, 2 pour un refus (version illisible, plus récente que le binaire, sans étape). Sur une application en 0.1, la commande ne fait qu'écrire `lingot = "0.1"`.
- **Règle des changements cassants** (à partir de la release v0.2 ; jusque-là, un changement cassant reste une entrée datée de cette spécification) : un changement qui ferait refuser ou servir autrement une application qui se vérifiait ouvre une nouvelle version du langage, avec son étape de `lingot upgrade` et une ligne par changement dans cette section. Exception : une faille de sécurité se corrige dans toutes les versions, avec une entrée datée dans `docs/08-decisions.md`.
- Limite : 0.1 est la seule version. Aucune étape n'existe encore ; le moteur est vérifié par ses essais sur une chaîne fictive.

### Clés ajoutées après le POC (6 décembre 2026)

- `[server] proxies = n` (0 à 4, 0 par défaut) : nombre de mandataires de confiance devant Lingot. L'adresse du client est alors la n-ième entrée de `X-Forwarded-For` en partant de la fin, celle qu'a écrite le mandataire le plus éloigné ; les entrées plus à gauche viennent du client et ne sont pas crues. Sans entrée lisible, l'adresse de la connexion. Le port de l'application ne doit alors s'atteindre que par le mandataire (écoute locale, pare-feu) : atteint directement, il croit un `X-Forwarded-For` forgé, et chaque compte tenu par adresse (connexion, appels d'extension) se contourne en changeant l'en-tête (rapport n° 69, B-m3). Lingot ne peut pas le vérifier ; il écrit une fois au journal la première requête arrivée d'une adresse non locale sans cet en-tête.
- `[server] max_rows_read = n` (1 000 à 100 000 000, 200 000 par défaut) : lignes qu'une vue ou une action peut lire (section « Budget de lecture »).
- `[server] max_view_rows = n` (1 000 à 100 000, 1 000 par défaut, 28 décembre 2026) : le plus grand `limit n` ou `page n max m` qu'une vue peut déclarer (E0402 au-delà, avec la clé à écrire). Chaque lecture d'une telle vue peut envoyer autant de lignes ; pour un fichier, `download ... as csv` lit par paquets.
- `[server] max_exec_ms = n` (100 à 600 000, 10 000 par défaut) : millisecondes de processeur qu'une requête HTTP peut dépenser dans ses vues, ses règles et son action (section « Budget de lecture »).
- `[server] max_action_ms = n` (10 à 600 000, 1 000 par défaut) : millisecondes de processeur qu'une action peut prendre dans le fil d'écriture, que toutes les écritures attendent (section « Budget de lecture »).
- `[auth] session_days = n` (1 à 400, 30 par défaut ; issue #6 ; 400 jours : le plus que Chrome et Firefox gardent un cookie) : durée d'une session et du `Max-Age` de son cookie, comptée depuis la connexion. Abaissée, elle ferme les sessions plus anciennes à leur prochaine lecture. Listée par `lingot access` quand elle s'écarte du défaut.
- `[auth] signups_per_minute = n` (1 à 100 000 depuis le 30 décembre 2026, 1 000 auparavant ; 300 par défaut) : tentatives d'inscription admises par client sur les soixante dernières secondes, réussies ou non (une adresse prise compte). Au-delà : `rate_limited`.
- `[auth] import_password_cost = "reduced"` (15 décembre 2026 ; `"full"` par défaut) : `lingot import` hache chaque mot de passe de `auth_user.csv` à coût réduit (Argon2id, 1 Mio, une passe : 0,6 ms de processeur au lieu de 30). Le hachage porte ses paramètres ; la première connexion réussie du compte le remplace par un hachage au coût entier (19 Mio, deux passes), dans la transaction qui ouvre la session, sans fermer les autres sessions. Une connexion à un tel compte hache aussi au coût entier quand elle échoue : sa réponse prend le temps de toute autre. Ce que cela coûte : qui vole le fichier de données essaie les mots de passe des comptes jamais connectés depuis l'import environ 40 fois plus vite. `lingot access` liste le réglage. Sans lui, `lingot import` écrit une note quand le hachage a pris plus de 5 s, avec la ligne à écrire. Une inscription ou un changement de mot de passe hachent toujours au coût entier.
- Variable d'environnement `LINGOT_CACHE_MB=n` : plafond, en Mio, du cache du stockage. Par défaut un huitième de la mémoire de la machine (ou de la limite de son groupe de contrôle, si elle est plus petite), entre 64 et 512. Une valeur qui n'est pas un nombre entier de 0 à cette mémoire est refusée au démarrage, avec la correction (contre-essai du 21 décembre 2026 : elle prenait le défaut en silence). Le cache se remplit à mesure des lectures et des écritures jusqu'à ce plafond : c'est la part de la mémoire du serveur qui monte avec la charge, et une petite base n'en coûte que sa taille. Après 5 minutes sans requête de l'application, le serveur le rend s'il dépasse 32 Mio (29 décembre 2026, #31 ; les routes `/_lingot/` et les requêtes sans route ne comptent pas depuis le 30 décembre ; ligne `storage_cache_released` au journal) ; les pages se relisent ensuite du fichier, que le système garde le plus souvent en mémoire. L'abaisser rend une grande base plus lente (21 décembre 2026 : à 32, la Todo au million de tâches perdait la moitié de son débit sur la page d'une liste).
- `[auth] login_attempts_per_minute = n` (1 à 100 000 depuis le 30 décembre 2026, 1 000 auparavant ; 10 par défaut) : échecs de connexion admis par minute, par adresse e-mail et par client. Seuls les échecs comptent, sur les soixante dernières secondes ; la limite atteinte, `auth_login` rend `rate_limited` jusqu'à ce que le plus ancien de ces échecs sorte de la fenêtre.

## 2. Lexique

- Mots-clés insensibles à la casse ; la forme canonique est en minuscules.
- Identifiants : `[a-z_][a-z0-9_]*`. Le préfixe `auth_` est réservé.
- Commentaires : `--` jusqu'à la fin de ligne.
- Chaînes : apostrophes simples, `''` pour une apostrophe.
- Paramètres : `:nom`.
- Session : `session.user_id` (type `id`, `null` pour un visiteur anonyme) et `session.visitor` (type `text`, le navigateur, avec ou sans compte ; voir « Visiteur sans compte », issue #5).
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
- `default` accepte un littéral, `now()`, `today()`, `session.user_id` ou, sur une colonne `text`, `session.visitor` (issue #5).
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

Forme : `view nom(param type [= défaut], ...) [returns one] as [check ...] <select> [page n [max m] [numbered k]];`

- Un paramètre sans défaut est obligatoire.
- `returns one` : la vue rend un objet. Zéro ligne donne « introuvable » (404).
- `page n` : pagination par curseur. La vue reçoit un paramètre implicite `cursor` et rend `rows` et `next_cursor` (`null` à la fin). Le `order by` doit se terminer par une colonne unique. Depuis le 6 décembre 2026, `page n max m` ajoute le paramètre implicite `limit` (section « Forme des réponses de l'API »).
- Depuis le 6 décembre 2026, une vue peut juger ses paramètres avant son `select` par `check <cond> else '<code>' [status n]` (même section) : elle ne fait plus que filtrer.
- Toute vue sans `returns one` porte soit `page n`, soit `limit n` avec n ≤ 1000 (ou la borne de `[server] max_view_rows`).

Sous-ensemble de `select` accepté :

| Élément | Formes acceptées |
|---|---|
| Projection | colonnes, expressions (arithmétique comprise) avec `as alias` obligatoire, `array(select ...) as nom`, `(select <agrégat> ...) as nom` ; alias pointé `as objet.clé` pour un objet imbriqué (section « Forme des réponses de l'API ») |
| `from` | une table avec alias, ou une suite `generate_series(a, b[, pas]) g` (section « Requêtes », 6 décembre 2026), puis `join` et `left join` sur des égalités de colonnes |
| `where` | `and`, `or`, `not`, `=`, `<>`, `<`, `<=`, `>`, `>=`, `between`, `+`, `-`, `*`, `/`, `%`, `||`, `is null`, `is not null`, `in (littéraux)`, `exists (...)`, `not exists (...)`, appels de prédicats |
| Filtre optionnel | `(:p is null or <condition utilisant :p>)`, seule forme admise ; sur une égalité de la première table, servi par un index quand `:p` est donné (section « Filtre facultatif servi par un index ») |
| Agrégats | `count(*)`, `count(col)`, `sum(col)`, `min(col)`, `max(col)`, chacun avec `filter (where ...)` facultatif ; l'argument peut être un calcul : `sum(l.qty * l.price)` |
| `group by` | colonnes ou expressions sans agrégat ni sous-requête (section « Requêtes ») |
| `order by` | colonnes, expressions sans sous-requête ou alias d'une colonne projetée ; `asc` ou `desc`, `nulls first` ou `nulls last` (section « Requêtes ») |
| Fonctions | `now()`, `today()`, `date(timestamp)`, `extract(champ from x)`, `lower(text)`, `upper(text)`, `trim(text)`, `lpad(x, n, 'c')`, `length(text)` (un nombre de caractères), `word_count(text)` (un nombre de mots), `contains(text, motif)`, `contains_all(text, mots)`, `coalesce(a, b)` |
| Fin de vue | `page n` ou `limit n`, puis `scan (<table>)` facultatif (section « Requêtes ») |

`today()` est le jour courant dans le fuseau `[server] timezone` de `lingot.toml` (nom IANA comme `"Europe/Paris"`, lu dans `/usr/share/zoneinfo` ; UTC par défaut, ajout du 5 décembre 2026). `now()` et les `timestamp` restent en UTC ; `extract`, `date(...)` et `date ± interval` lisent le même fuseau que `today()` (voir « seconde tranche » plus bas).


`array(select ...)` rend une liste d'objets pour chaque ligne (une liste de valeurs nues si elle projette une seule expression sans alias : « Suites du premier jet de Réservations »). La sous-requête est corrélée par égalité, porte son propre `order by` et un `limit` ≤ 100. Depuis le 26 décembre 2026 (#39), la taille peut se calculer et la liste se décaler : `limit <expr> max n offset <expr>`. Les deux expressions se jugent sur la ligne extérieure : paramètres de la vue et colonnes de la ligne, jamais la sous-requête. Ce sont des `int` (E0404). La taille va de 1 à n, le décalage est positif ou nul, sinon `invalid_param` (400). `offset` exige un `order by` qu'un index sert (E0404 pour un tri en mémoire) : les lignes sautées sont lues sans être projetées et comptent au budget de lecture. Un `array` groupé garde un `limit` littéral, sans `offset`. Hors d'un `array(...)`, `offset` reste refusé (E0110). Depuis le 6 décembre 2026, elle peut aussi partir d'une suite `generate_series`, sans égalité avec la ligne (section « Forme des réponses de l'API »).

`(select <agrégat> from ... where ...) as nom` rend un total pour chaque ligne (ajout du 5 décembre 2026). Elle projette une seule valeur faite d'agrégats (`count`, `sum`, `min`, `max`, seuls ou pris dans un calcul, un `coalesce` ou un `case` : « Suites du premier jet de Réservations »), est corrélée par égalité, et ne porte ni `group by`, ni `order by`, ni `limit`. Elle n'existe que dans la projection d'une vue ; on ne trie ni ne filtre sur sa valeur. Une infraction est une E0404.

Règles de performance, vérifiées à la compilation :

- Chaque accès à une table est borné par au moins une égalité sur un paramètre, sur `session.user_id` ou sur une colonne de jointure. Un parcours complet de table est une erreur (E0401), sauf dans une unité `operator` et pour la première table d'une vue qui le déclare par `scan (...)` (section « Requêtes »).
- Une inégalité est admise sur la colonne qui suit les égalités.
- Le tri d'une vue paginée est servi par un index. Un tri en mémoire (table jointe, expression) n'est admis que pour une vue à `limit` ; `limit` borne alors le résultat, pas la lecture.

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
- Où : partout où une expression est admise. Projection d'une vue (avec `as nom`), `where`, bornes d'un `between`, `check`, `values`, `set` d'un `update`, `return`, argument et `filter` d'un agrégat (`sum(l.qty * l.price)`), corps d'un `predicate`, condition d'une `policy`. Le `set` d'un `update` lit la ligne qu'il modifie : `update stock set qty = qty + 1 where ...`. Un défaut de colonne ou de paramètre, un élément de `in (...)` et un argument de `load` n'acceptent toujours pas de calcul ; `group by` et `order by` en acceptent depuis la section « Requêtes » (6 décembre 2026).
- Index : un calcul qui ne lit aucune colonne de la table filtrée (paramètres, littéraux, `today()`, colonnes d'une table déjà jointe) est une valeur fixe pour la requête et borne l'index comme le ferait un paramètre : `where t.user_id = session.user_id and t.due >= today() - 7` parcourt l'index `(user_id, due)` à partir de la borne. Un calcul qui lit une colonne de la table (`t.due + 7 >= today()`) est un filtre appliqué après la lecture de l'index, jamais une borne. Une égalité avec un calcul sans paramètre ni colonne (`t.day = today() - 1`) ne suffit pas plus qu'un littéral à borner une table (E0401).
- Règles d'accès : un paramètre pris dans un calcul ne désigne jamais une ligne pour E0305 (`where qty = :n + 1` n'est pas couvert ; depuis le 6 décembre 2026, `where qty = :n` non plus, voir « Contrôle des écritures »).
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

- `date ± interval` est le passage d'une date à un instant, à l'horloge murale (règle du 6 décembre 2026, qui remplace « minuit plus la durée ») : l'heure locale obtenue en décalant minuit de la durée, puis l'instant qui porte cette heure dans le fuseau de l'application. `:day + interval '9 hours'` est 9 h ce jour-là, même un jour de 23 ou de 25 heures ; `:day + interval '1 day'` est le minuit suivant ; `:day + interval '0 seconds'` est le début du jour. Si l'heure n'existe pas (avance d'heure), elle est décalée d'autant (02:30 devient 03:30) ; si elle existe deux fois, c'est la première. `timestamp ± interval` reste un décalage exact : `interval '1 day'` y vaut 24 heures.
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
| `trim_ascii(text)` | le texte sans les blancs ASCII de début et de fin (espace, tabulation, saut de ligne, retour chariot, saut de page) ; une espace insécable reste (30 décembre 2026) |
| `chr(n)` | le caractère de point de code `n`, un littéral entier non nul : `chr(10)` saut de ligne, `chr(9)` tabulation. Seule voie pour un saut de ligne dans un texte calculé (corps d'e-mail en texte brut) : une chaîne littérale tient sur une ligne et n'a pas d'échappement (30 décembre 2026) |
| `lpad(x, n, 'c')` | `x` complété à gauche par le caractère `c` jusqu'à `n` caractères. `x` est un `text` ou un `int` (converti comme pour `\|\|`), `n` un littéral entier de 1 à 100, `'c'` un littéral d'un seul caractère |
| `length(text)` | inchangé : un nombre de caractères (points de code Unicode), pas d'octets |
| `replace(text, a, b)` | chaque `a` remplacé par `b` ; `a` vide ne change rien (27 décembre 2026, comme les trois suivantes) |
| `substring(text, début, n)` | `n` caractères au plus depuis le caractère `début` (le premier est 1) ; `n` omis : jusqu'à la fin. La fenêtre est coupée aux bornes du texte, comme dans PostgreSQL (`substring('abc', 0, 2)` vaut `a`) ; un `n` négatif rend `''` au lieu d'une erreur |
| `split_part(text, sep, n)` | le `n`-ième morceau entre les `sep` (le premier est 1 ; négatif : depuis la fin, `split_part(:email, '@', -1)`) ; hors bornes ou `n = 0` : `''` |
| `strpos(text, s)` | la position du premier `s` en caractères (1 pour le début), 0 s'il n'y est pas |
| `word_count(text)` | le nombre de mots, découpés aux blancs comme ceux de `contains_all` (espace, tabulation, saut de ligne, blancs Unicode) ; `null` donne `null`. « De 1 à 5 mots » : `check word_count(:q) between 1 and 5 else 'invalid'` (26 décembre 2026) |

`lpad` ne tronque jamais : un texte déjà plus long que `n` est rendu tel quel (`lpad('abc', 1, '.')` vaut `abc`). C'est un écart assumé avec PostgreSQL, qui couperait à `a` : un nombre mal dimensionné reste lisible au lieu d'être faux. Le signe d'un `int` négatif est un caractère comme un autre : `lpad(-5, 4, '0')` vaut `00-5`.

Un montant en centimes s'affiche ainsi (pour un montant positif ou nul) :

```sql
select (o.cents / 100) || ',' || lpad(o.cents % 100, 2, '0') || ' €' as amount  -- 1492 donne « 14,92 € »
```

**Taille.** Dans une vue, un texte produit par `||`, `upper`, `trim` ou `lpad` fait au plus 65 536 octets (UTF-8). Dans une action, il suit la plus grande limite de colonne `text` de l'application (1 Mio par défaut, `max_bytes` la relève), jamais moins (26 décembre 2026). Au-delà, l'exécution s'arrête avec le code `overflow`, par la même voie que le débordement d'un calcul : 400, rien n'est écrit, code ajouté à ceux de l'action.

**Où.** Partout où une expression est admise : projection d'une vue (avec `as nom`), `where`, `check`, `values`, `set`, `return`, `let ... = select`, prédicats et règles.

**Index.** Une expression de texte qui ne lit aucune colonne de la table filtrée est une constante de la requête et borne l'index comme un paramètre : `where c.code = upper(trim(:code))` lit une seule ligne par l'index `unique (code)`. Si elle lit une colonne de la table (`upper(c.code) = :code`), c'est un filtre après lecture, qui ne borne rien à lui seul (E0401).

**Règles d'accès.** Un paramètre pris dans `||`, `upper`, `trim` ou `lpad` ne désigne jamais une ligne pour E0305 : `where code = upper(:code)` n'est pas couvert. Depuis le 6 décembre 2026, `where code = :code` ne l'est pas non plus : un texte n'a pas de domaine (voir « Contrôle des écritures »).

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
| `check` | `check <expression booléenne> else '<code>' [status <n>];` Échec : l'action s'arrête avec ce code (`status` : section « Comptes et suites d'une action ») |
| `insert` | `insert into t (cols) values (...)` ou `insert into t (cols) select ...`, avec `on conflict do nothing` ou `on conflict (k) do update set ...` facultatif (section « Mettre à jour sur conflit », 7 décembre 2026) |
| `let` | `let nom = insert ... returning col;` ou `let nom = select <expr> from ... where ...;` (ajout du 6 décembre 2026, ci-dessous), ou `let nom = <expr>;`, `let nom = random_token();`, `let nom = auth_signup(...)`, `let nom = auth_login(...)` (section « Comptes et suites d'une action »). La valeur se lit ensuite par `:nom` |
| `auth_set_password` | `auth_set_password(<compte>, :password);` (même section) |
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
- Règles d'accès : une valeur lue par `let ... = select` ne désigne **jamais** la ligne d'un `update` ou d'un `delete` pour E0305, même si le `select` qui l'a lue était filtré par `session.user_id`. Seul `let ... = insert ... returning` désigne une ligne, celle que l'action vient de créer. Pour écrire une ligne trouvée par une lecture, le `where` de l'écriture porte lui-même `session.user_id` ou un paramètre que la règle contrôle (voir « Contrôle des écritures »).

Un agrégat reste refusé dans une condition (`check count(*) < 3`, E0214) et dans un `exists` : on le lit par `let`, puis le `check` porte sur `:nom`.

Codes d'erreur produits par Lingot lui-même : `invalid_param` (valeur mal formée), `unique_violation`, `foreign_key_violation`, `overflow` (débordement d'un calcul) et `division_by_zero` (ajouts du 6 décembre 2026). `no_browser` (issue #35, 23 décembre 2026) : l'action remplit une colonne `not null default session.visitor` sans navigateur, sur `/api/` ou depuis `schedule` ; une action exposée dans ce cas est notée par `lingot check`.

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

Forme : `policy <vue ou action>: public | authenticated | <expression booléenne> [unscoped (t1, t2, ...)];` (`unscoped` : voir « Contrôle des écritures »).

- L'expression lit les paramètres, `session.user_id`, `session.visitor`, les prédicats et `exists (...)`.
- Une expression implique `authenticated`, sauf si elle lit `session.visitor` : elle se juge alors pour tout appelant, et un refus est un 403, jamais un renvoi à la connexion (issue #5). Un visiteur sans compte n'est donc admis par aucune : quand toutes les vues d'un `load … or …` ont une règle écrite comme condition, `lingot check` le note (issue #10), avec la correction : finir l'`or` par **une** vue `public`, qui montre ce qu'un visiteur sans compte peut voir ; ou, pour aiguiller tout visiteur sur un paramètre, remplacer l'`or` par une seule vue `public` dont le `where` porte chaque choix (`where (:sort = 'name' and ...) or (...)`), ou par une page par vue. Deux vues `public` ne se suivent pas dans un `or` (E0607). Pas de note quand la page exige déjà un compte (`authenticated`, ou un autre chargement non facultatif dont aucune vue n'est `public`). `download … or` et `expose view … or` reçoivent la même note, avec une route par vue au lieu d'une page par vue (issue #34). Sur `/api/`, `session.visitor` est nul : une règle qui le lit n'y admet personne sans compte (401).
- La règle est évaluée avant l'exécution, dans la même transaction pour une action.
- **Toute vue et toute action a exactement une règle.** Son absence est une erreur de compilation.

### 4.7 `page`

```sql
page "/lists/{list_id}" (list_id id, done bool = null, tag_id id = null, cursor text = null)
  load list  = list_detail(list_id => :list_id)
  load tasks = list_tasks(list_id => :list_id, done => :done, tag_id => :tag_id, cursor => :cursor)
  render "list.html" layout "base.html";
```

- Les segments `{nom}` du chemin sont des paramètres déclarés ; les autres viennent de la chaîne de requête. Une valeur vide vaut `null`. Une valeur mal formée donne 400, sauf pour un paramètre qui porte `else '<code>'` (« Suites du premier jet de Réservations »). Un segment du chemin qui ne se lit pas (`/cities/0`, `/cities/abc` pour `{id}`) donne 404 : l'adresse ne désigne rien ; la page introuvable de l'application est rendue, et `X-Lingot-Error` garde `invalid_param` (26 décembre 2026, suite de #3). L'API garde 400.
- `load nom = vue(param => expr, ...)` : les arguments sont toujours nommés. Un argument est un paramètre de la page (`:nom`), un littéral ou `session.user_id`. Un `load` ne lit pas le résultat d'un autre `load` : si une page a besoin d'une valeur dérivée, la vue la calcule par jointure.
- Les chemins qui commencent par `/_action/`, `/_lingot/` ou `/api/` sont réservés. Un segment `{nom}` correspond à un paramètre sans défaut. Un chemin de page peut finir par `/` (`page "/docs/"`, 9 décembre 2026) : section « Sites publics ».
- `layout` est facultatif. Le gabarit de mise en page place le contenu avec `{{> content}}`.
- L'accès à la page découle des vues chargées : visiteur anonyme renvoyé vers `login_page`, règle refusée donnant 403, vue `returns one` vide donnant 404.
- Une page sans `load` est publique. Pour la réserver aux utilisateurs connectés, écrire `authenticated` avant `render` :

```sql
page "/settings" ()
  authenticated
  render "settings.html" layout "base.html";
```

Forme complète : `page "<chemin>" (<params>) [authenticated] [load ...]* [cache interval '<n> <unité>'] render "<gabarit>" [layout "<gabarit>"];`

### 4.8 `expose`

```sql
expose view list_tasks as get "/api/lists/{list_id}/tasks";
expose action create_task as post "/api/lists/{list_id}/tasks" status 201;
```

- Le chemin commence par `/api/`.
- Paramètres : segments du chemin, puis chaîne de requête (`get`) ou corps JSON (`post`).
- Authentification : `Authorization: Bearer <jeton>`. Les cookies sont ignorés sur `/api/`.
- Réponses : vue paginée ou à `limit` `{"rows": [...], "next_cursor": ...}` ; vue `returns one` un objet ; action l'objet de `return`, ou `{}`, ou l'objet d'une vue nommée par `returns <vue>(...)` (section « Forme des réponses de l'API »). Une ligne est un objet plat, sauf les colonnes à alias pointé, rendues en objets imbriqués (section « Forme des réponses de l'API »).
- Erreurs : `{"error": {"code": "..."}}` avec 400 (paramètre ou `check`, d'une action ou d'une vue ; ou le `status` de ce `check`), 401 (jeton absent ou invalide), 403 (règle refusée), 404 (introuvable). Les codes que le serveur produit lui-même se renomment par `[api.errors]` dans `lingot.toml` (même section).

## 5. Gabarits

Les gabarits sont du HTML avec un sous-ensemble de la syntaxe Handlebars.

| Construction | Effet |
|---|---|
| `{{ chemin }}` | Sortie échappée selon le contexte (texte, attribut, URL) |
| `{{#each liste as nom}} ... {{else}} ... {{/each}}` | Boucle ; `else` si la liste est vide |
| `{{#if expr}} ... {{else}} ... {{/if}}` | Condition |
| `{{> nom}}` | Inclusion de `templates/_nom.html`, dans la portée courante |
| `{{#code lingot}} ... {{/code}}` | Bloc de code coloré à la compilation (section « Sites publics », 9 décembre 2026) |

Un `load` d'une vue `returns one` est un objet : `{{task.title}}`. Un `load` de toute autre vue, paginée ou à `limit`, porte ses lignes dans `rows` : `{{#each tasks.rows as t}}`. Une vue paginée porte aussi `next_cursor`, vide à la dernière page. Une colonne à alias pointé se lit par son chemin entier : `{{b.service.name}}` (section « Forme des réponses de l'API »).

Chemins disponibles : les noms des `load`, `params.<nom>`, `session.user_id`, `request.path`, `request.target` (le chemin suivi de la chaîne de requête, ajouté le 8 décembre 2026 après le rapport n° 43), `request.section` et `request.url` (9 décembre 2026, section « Sites publics »), `request.lang` (langue de la requête, section « Traductions »), `request.error` (code de la dernière action échouée), `request.error_field` et `request.input.<champ>` (champ en cause et valeurs saisies de cet échec, section « Erreurs de formulaire et pages d'erreur ») et `request.result.<nom>` (résultat de la dernière action réussie, lisible une fois).

Expressions de `#if` : un chemin (faux si `null`, `false`, chaîne vide ou liste vide), `==`, `!=`, `and`, `or`, `not`, et les littéraux.

Il n'existe aucune sortie non échappée.

Règles de sécurité, vérifiées à la compilation :

- `<script>` et les attributs `on*` sont refusés (le JavaScript d'une application passe par un module client déclaré, section « Modules client et carte »). Aucune interpolation dans `<style>`, dans un attribut `style` ou `srcdoc`, dans un commentaire HTML, ni dans `<meta>` (sauf le `content` de `<meta name="description">`, rapport n° 51), `<base>` ou un élément d'animation SVG (`<set>`, `<animate>`, `<animateMotion>`, `<animateTransform>`, `<animateColor>`, `<discard>`), qui peut réécrire le lien de son parent. Un `attributeName` d'animation est littéral et ne vise ni un attribut d'URL (`href`, `xlink:href`...), ni `on*`, `style`, `srcdoc` ou `target` (E0501, après le rapport n° 43). Aucune interpolation non plus dans les attributs de présentation qui acceptent `url(...)` : `fill`, `stroke`, `filter`, `mask`, `clip-path`, `cursor`, `marker-start`, `marker-mid`, `marker-end` (E0501, après le rapport n° 44) : une donnée y choisirait la ressource chargée. Valeur littérale (`fill="url(#ombre)"`), ou `{{#if}}` entre deux littéraux.
- La valeur d'un attribut d'URL (`href`, `src`, `action` et les autres attributs qui portent une URL, sur tout élément, SVG et MathML compris : `<svg><a href>`, `<use href>`, `<image href>`, `<feImage href>`, `xlink:href`) commence par un littéral `/`, `?` ou `#`. Chaque valeur interpolée y est encodée en pourcent. Une URL sans interpolation peut aussi commencer par `https://`, `http://`, `mailto:` ou `tel:`. Un lien `mailto:` ou `tel:` interpolé est refusé à dessein (**E0502**, `` `mailto:` link in attribute `href` contains an interpolation ``) : une valeur de la base (`a@b.c?bcc=...`) y ajouterait des destinataires ou un message ; l'adresse s'affiche en texte (rapport n° 50, A5).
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
- Il ajoute la méthode, la cible et le jeton CSRF. Un bouton n'en change pas la méthode : `formmethod` est refusé dans un formulaire `lingot-action`, et partout ailleurs sauf `formmethod="get"` (E0507, rapport n° 51) ; un envoi qui écrit passe par une action.
- Une case à cocher absente vaut `false`. Un champ vide vaut `null` pour un paramètre à défaut `null`.
- Succès : redirection 303 vers `lingot-then` (par défaut, la page courante). `lingot-then` est calculé à l'affichage du formulaire : `request.result` n'y est pas lisible (E0507). Une action qui rend une valeur nommée `redirect` décide elle-même de la suite, par exemple pour ouvrir la ligne qu'elle vient de créer (section « Comptes et suites d'une action »).
- Échec : redirection 303 vers la page d'origine ; `request.error` porte le code, `request.error_field` le paramètre en cause quand il est connu, `request.input.<champ>` les valeurs saisies (ni mot de passe ni fichier).

### Protocole HTTP des formulaires et des erreurs

Ce que le serveur fait, utile pour tester une application sans navigateur :

- Un formulaire `lingot-action="nom"` devient `POST /_action/nom` (`application/x-www-form-urlencoded`) avec trois champs cachés : `_csrf`, `_back` (la page d'origine) et `_then` (la valeur de `lingot-then`).
- **`timestamp` d'un formulaire (12 décembre 2026, rapport n° 64).** Un paramètre `timestamp` reçu d'un formulaire ou d'une adresse (action ou page) s'écrit en RFC 3339 (`2027-03-02T09:00:00Z`, avec ou sans décalage), ou sous la forme qu'envoie `<input type="datetime-local">` : `2027-03-02T10:00`, avec ou sans secondes. Cette forme n'a pas de fuseau : elle est lue dans celui de l'application (`[server] timezone`), comme l'agenda écrit ses heures. Une heure locale qui existe deux fois (recul d'heure) est lue comme la première ; une heure qui n'existe pas (avance d'heure) est décalée d'autant, 02:30 devient 03:30. L'API JSON ne change pas : RFC 3339 seulement.
  Rapport n° 65. Cette forme n'est lue que là où un formulaire HTML l'envoie : le corps du formulaire d'une action, l'adresse d'une page. Une route d'API est stricte dans son chemin et sa requête comme dans son corps JSON : `GET /api/after?t=2027-03-02T10:00` répond 400 (`invalid_param`, `timestamp (RFC 3339), required`). Un client d'API ne connaît pas le fuseau du serveur, et tout ce que l'API lui rend est en UTC.
- **Valeur d'un champ de date ou d'heure (12 décembre 2026, rapport n° 65).** Dans `value="{{x}}"` d'un `<input type="datetime-local">`, un `timestamp` s'écrit `2027-03-02T10:00`, à l'heure de l'application (`[server] timezone`) ; dans un `type="date"`, `2027-03-02` ; dans un `type="time"`, `10:00`. C'est le type du champ qui décide : l'auteur écrit `{{e.at}}`, comme ailleurs. Les secondes ne s'écrivent que si elles ne sont pas nulles (`10:00:30`), les millièmes de même (`10:00:30.250`, les microsecondes au-delà sont perdues). Toute autre valeur s'écrit telle quelle : une `date` est déjà `2027-03-02`, un texte reste ce qu'il est. La règle ne vaut que pour une valeur seule (`value="{{x}}"`), dans ces trois champs ; ailleurs un `timestamp` garde son écriture RFC 3339 en UTC. Aller-retour : la valeur écrite, renvoyée par le formulaire, redonne le même instant, sauf pendant l'heure qui existe deux fois au recul d'heure, où le champ ne peut pas dire laquelle : la seconde est relue comme la première, une heure plus tôt.
- Le jeton `_csrf` est lié au cookie de session, ou, pour un visiteur anonyme, au cookie `lingot_anon` posé par la page. Il est masqué par un aléa neuf à chaque réponse (une page compressée ne le livre pas, BREACH) : deux pages donnent deux jetons, tous deux admis. Pour poster à la main : charger la page, garder ses cookies, reprendre ses champs cachés.
- Une page de plus de 1 Kio part en gzip au client qui l'accepte (`Accept-Encoding`, RFC 9110), avec `Vary: Accept-Encoding`.
- Une case à cocher sans `value` envoie `on`, lu comme `true`.
- Succès : 303 vers `_then`. Échec d'un `check` ou paramètre invalide : 303 vers `_back`, le code dans `request.error`. Code, champ et valeurs saisies voyagent dans le cookie signé `lingot_flash` (lié au navigateur, échéance signée de 60 secondes, lu une seule fois), jamais dans l'URL.
- Toute réponse d'erreur porte l'en-tête `X-Lingot-Error` (le code du `check`, ou `csrf`, `origin`, `policy`, `invalid_param`, `not_found`...). Une page d'erreur porte la raison dans `data-lingot-reason` et une phrase qui dit quoi corriger.
- API : `{"error": {"code": "invalid_param", "param": "<nom>", "expected": "<forme attendue>"}}`. Autres codes : `invalid_json`, `invalid_cursor`, `unauthenticated`, `forbidden`, `not_found`, `method_not_allowed` (405, avec `Allow`), `body_too_large` (413, corps limité à 64 Kio), `unsupported_media_type` (415). Un paramètre répété ou inconnu est refusé.
- Une vue `returns one` dont la règle dépend de la ligne répond 403, pas 404, pour une ligne absente : la règle est évaluée d'abord et ne révèle pas l'existence d'une ligne.
- **`else not_found`** (issue #11). Écrit juste après une condition (`policy note: exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else not_found;`), il fait répondre un refus comme une ligne absente : 404 et `not_found` au lieu de 403 et `forbidden`, sur une page, un formulaire, l'API et un `download`. Une ligne d'autrui et une ligne inexistante ne se distinguent plus. Un visiteur sans compte reste renvoyé à la connexion (401 sur l'API). `else not_found` suit une condition seulement, avant `limit`, `unscoped` et `unguarded` (E0101 sinon). `lingot access` l'écrit dans la règle.
- **`<garde> else not_found and <suite>`** (issue #40, 26 décembre 2026). La règle est `<garde> and <suite>`. Un refus répond 404 si la garde est fausse, 403 si seule la suite l'est : `policy rename: is_member(:id) else not_found and can_edit(:id);` cache le carnet à qui n'en est pas membre, et refuse au lecteur ce que son rôle ne permet pas. Le contrôle des écritures (E0305) juge la règle entière, comme sans la garde. La garde n'est évaluée qu'après un refus.
- `GET /_lingot/health` répond `ok`, ou 503 avec la raison quand le stockage ne sert plus : `storage_closed` (base fermée) ou `storage_broken` (journal et fichier refusent d'écrire) ; 29 décembre 2026, #17. Il ne fait aucune requête et n'attend jamais une écriture en cours. `HEAD` suit `GET`.
- `lingot serve` écrit une ligne par requête : horodatage, méthode, chemin, statut, durées, et `error="..."` le cas échéant.
- `lingot dev` : si la source est fautive, la version précédente reste servie ; chaque réponse porte alors `X-Lingot-Dev: stale` et `GET /_lingot/dev/status` rend `{"stale": true, "pending": false, "reloads": 3, "errors": "..."}` (`reloads` compte les rechargements appliqués ; `pending`, depuis le 11 décembre 2026, est vrai tant qu'une modification sur le disque n'a pas été relue : voir « Banc n° 2 »). Un changement de tables sur une base non vide, ou une contrainte `unique` que les lignes existantes violent, est refusé de la même façon.

### Fichiers statiques (ajout du 6 décembre 2026, après le POC)

Le dossier `static/`, à côté de `templates/`, est servi sous `/static/<nom>`, sans session.

- Dossier à plat. Nom en minuscules, chiffres, `.`, `_`, `-`. Extensions servies : `css`, `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `svg`, `ico`, `woff2`, `txt`. Ni HTML ni JavaScript. 2 Mio au plus par fichier, 200 fichiers au plus. Tout écart est l'erreur E0108.
- Dans un gabarit, une URL `/static/<nom>` s'écrit en entier, sans interpolation, et le fichier doit exister : sinon E0509. Une chaîne de requête ou une ancre après le nom est admise.
- Le préfixe `/static/` est réservé : une page ne peut pas s'y déclarer (E0508).
- Réponse : type de contenu déduit de l'extension, `ETag` (empreinte du contenu), `Cache-Control: no-cache` (le navigateur revalide, 304 si inchangé), `X-Content-Type-Options: nosniff` et une politique de contenu fermée, pour qu'un SVG ouvert seul n'exécute rien.
- Les fichiers sont chargés en mémoire à la vérification ; `lingot dev` les recharge comme le reste de la source.
- L'attribut `style` et la balise `<style>` restent neutralisés par `Content-Security-Policy: default-src 'self'` : le style passe par une feuille de `static/`. Une application `[ui]` reçoit aussi la feuille de Lingot (section « Composants d'interface »).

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

(`let nom = insert ...;` sans `returning`, depuis le 11 décembre 2026 : voir « Banc n° 2 ».) Dans toute action, `let nom = update ...;` et `let nom = delete ...;` donnent un `int` jamais nul : le nombre de lignes de la table visée que l'instruction a touchées (les suppressions en cascade ne comptent pas). Ce nombre ne désigne pas une ligne au sens de E0305.

### `put` et `delete`

```sql
expose action rename as put "/api/items/{id}";
expose action remove as delete "/api/items/{id}";
```

Toute action s'expose en `post`, `put`, `patch` ou `delete`. `put` et `patch` lisent un corps JSON, comme `post` ; un corps vide vaut `{}` (« Suites du premier jet de Réservations »). `delete` ne demande ni corps ni `Content-Type` : ses paramètres viennent du chemin et de la chaîne de requête.

### Modification partielle : `= absent` (issue #11, 24 décembre 2026)

```sql
action edit_note(id id, title text = absent, remind_on date = absent) as begin
  check :title is not absent or :remind_on is not absent else 'nothing_to_change';
  update notes set title = :title, remind_on = :remind_on where id = :id;
end;
expose action edit_note as patch "/api/notes/{id}";
```

- **Déclaration.** `nom type = absent`, sur un paramètre d'**action** seulement (E0215 ailleurs). Le paramètre peut manquer ; il vaut alors `null` partout où il est lu.
- **Le test.** `:nom is absent` / `:nom is not absent` dit si l'appelant l'a nommé (E0203 pour un paramètre qui n'est pas déclaré `= absent`). Un `null` envoyé le nomme : `{"remind_on": null}` n'est pas absent.
- **La mise à jour.** Dans `update … set c = :nom`, un paramètre absent laisse la colonne telle quelle ; envoyé, il l'écrit, `null` compris. Pour une colonne `not null`, omettre le champ la garde, et `null` envoyé est refusé (`invalid_param`). Ailleurs (`insert`, calcul, `where`), le paramètre absent vaut `null`.
- **Qui le dit absent.** L'API (clé absente du corps JSON, ou de la chaîne de requête d'un `delete`), un formulaire (champ non envoyé, ou champ fichier laissé vide), `lingot try` (champ non nommé), une planification (aucun paramètre) et la suite `then` ou `else` d'un effet (paramètre que l'appel ne nomme pas ; rapport n° 84, m14). Une case à cocher décochée n'est pas envoyée : elle est absente, pas `false` ; pour une case, déclarer `bool = false`.
- **Champ vide, `null` envoyé** (rapport n° 84, M4). Un champ texte vidé d'un formulaire vaut `''`, comme l'API. Pour un paramètre qu'un `set` écrit dans une colonne `not null`, `null` envoyé (ou un champ non texte vidé) est refusé avant l'exécution : `invalid_param` avec le nom du champ (`"param"` sur l'API, `request.error_field` dans un formulaire).
- **Upsert.** `on conflict (...) do update set c = :p` suit la même règle que `update … set` (rapport n° 84, M2).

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

### Visiteur sans compte : `session.visitor` (issue #5, 23 décembre 2026)

Un panier, des propositions ou des favoris s'attachent à un navigateur avant toute inscription. Atlas fabriquait pour cela un compte anonyme (adresse inventée, mot de passe constant).

- **La valeur.** `session.visitor` est un `text` opaque de 22 caractères : 128 bits de HMAC, sous la clé du serveur, du cookie de navigateur `lingot_anon` (`HttpOnly`, `SameSite=Lax`, de la durée de `[auth] session_days`). Il ne révèle pas ce cookie : une page peut l'afficher sans livrer la session du navigateur. Il vaut pour un visiteur avec ou sans compte. Ailleurs que sur `/api/`, un en-tête `Authorization` (proxy en authentification Basic) n'y change rien.
- **Seul le serveur émet le cookie (rapport n° 82, M3).** Le cookie est fait de 128 bits d'aléa suivis de leur HMAC. Un cookie que le serveur n'a pas signé ne vaut rien, et la page en pose un neuf. La signature empêche de forger un cookie, pas de réemployer un cookie réel. Un cookie volé reste valable tant que son porteur ne se connecte ni ne se déconnecte : il ne porte pas de date. Un cookie posé d'avance chez la victime (fixation) ne vaut que jusqu'à sa connexion, qui en change (rapport n° 83, M1).
- **Connexion et déconnexion (rapports n° 82 et 83).** La connexion et la déconnexion posent chacune un cookie neuf, donc un `session.visitor` neuf, comme elles changent de session. L'action qui connecte (`auth_login` ou `auth_signup` appelés dans une action, voir « Comptes et suites d'une action ») lit encore l'ancien `session.visitor`. C'est là qu'elle rattache au compte les lignes du navigateur : `insert into kept (owner, title) select :uid, p.title from proposals p where p.visitor = session.visitor;` (recette `visiteur`). À la déconnexion, la personne suivante au même poste ne voit rien de ce qui était attaché au navigateur. Une session et le navigateur qui l'a ouverte durent autant l'une que l'autre.
- **Le cookie.** Quand la source lit `session.visitor`, toute page (sauf `cache`) pose le cookie au navigateur qui n'en a pas. Ses vues le lisent dès cette première réponse. `null` sans navigateur : tout appel sur `/api/` (les cookies y sont ignorés, que l'appel porte un jeton, l'en-tête de l'opérateur ou rien), `schedule`, page `cache` (rapport n° 82, M1). La valeur suit aussi le travail fait hors du fil de la requête : export `through`, export CSV paquet par paquet, préparation d'une extension (rapport n° 82, M2).
- **Deux premières pages en même temps.** Deux onglets ouverts sans cookie tirent deux navigateurs ; le dernier posé l'emporte, et le formulaire de l'autre onglet répond 403 `csrf` une fois. Recharger la page suffit. La course existait déjà pour le jeton CSRF.
- **La colonne.** `visitor text [not null] default session.visitor` porte le navigateur qui a écrit la ligne. Elle ne reçoit que `session.visitor`, par son défaut ou écrit tel quel (E0305 sinon, pour `insert`, `update` et `on conflict`). C'est ce qui rend sûre une règle `x.visitor = session.visitor`, comme `default session.user_id` pour un compte. Une règle sur une autre colonne de texte comparée à `session.visitor` ne lie rien (E0305). Écrit tel quel dans une colonne `not null`, `session.visitor` est refusé (E0205), puisqu'il peut être nul. Par le défaut, une écriture sans navigateur échoue sur la contrainte.
- **Les règles.** Une règle qui lit `session.visitor` se juge pour tout appelant (voir « Règles d'accès »). Elle refuse pourtant un navigateur neuf, qui n'a encore aucune ligne : la note de l'issue #10 compte donc un `or` de telles règles comme fermé (rapport n° 82, m6).
- **Les lectures.** Une vue qui lit `session.visitor` dépend de l'appelant. Ses curseurs sont signés pour ce navigateur, son résultat gardé l'est pour lui seul, et une page `cache` ne la charge pas (E0523).
- **Hors v0.** Pas de `session.visitor` dans un gabarit ni comme argument d'un `load` : la vue le lit elle-même.

## Comptes et suites d'une action (6 décembre 2026)

Cinquième tranche après le POC. Elle répond à trois besoins du second cahier des charges : créer un profil avec le compte, choisir la page qui suit une connexion, changer un mot de passe oublié. Rien de ce qui existait ne change : les quatre actions intégrées `auth_*` restent utilisables telles quelles.

### `case`

```sql
case when <condition> then <expr> [when <condition> then <expr>]... [else <expr>] end
```

- Seule la forme « recherchée » existe. `case x when 1 then ...` est refusée (E0110), et la correction montre la forme admise.
- Admise partout où une expression l'est : projection, `where`, `set`, `values`, `check`, `return`, `let`, argument d'un agrégat.
- Chaque condition est un booléen. Toutes les branches ont le même type (E0205) ; un littéral prend le type des autres branches (`then 'staff'` face à une colonne d'énumération). Sans `else`, la valeur est `null` quand aucune condition n'est vraie : le résultat peut donc être nul, et il est refusé pour une colonne `not null`. Un `case` dont toutes les branches sont `null` n'a pas de type (E0205).
- L'évaluation est paresseuse et dans l'ordre : les conditions sont évaluées une à une, seule la branche retenue l'est, et rien après elle. `case when :d <> 0 then :n / :d else 0 end` ne divise jamais par zéro. Une condition `null` est fausse.
- Plans : un `case` est un calcul comme un autre. S'il ne lit aucune colonne de la table, c'est une constante de requête qui peut borner un index (`where id = case when :a = :b then :a else :b end`) ; sinon il filtre. Seul, sans paramètre, il ne borne rien (E0401).
- Règles d'accès : un `case` ne désigne jamais la ligne d'une écriture (E0305), même s'il rend `session.user_id`, et une règle qui ne lit la session que dans un `case` est refusée (E0304).

### `let nom = <expr>;`

Dans une action, nomme une valeur calculée. L'expression ne lit aucune table (E0216) : paramètres, littéraux, `session.user_id`, fonctions, calculs, `case`, et les variables `let` déjà posées. Elle a un type (`let x = null;` est refusé) qui n'est pas une durée. Pour lire la base : `let nom = select ...`.

Une valeur calculée ne désigne jamais une ligne pour E0305, même recopiée d'un paramètre que la règle contrôle (`let same = :id;`).

### `random_token()`

`let token = random_token();` rend un `text` de 43 caractères parmi `A-Z a-z 0-9 - _` : 32 octets tirés du générateur du système (celui des jetons de session et d'API), en base64 d'URL sans remplissage. C'est sa seule forme : dans une vue, une condition, un `values`, un défaut de colonne ou à l'intérieur d'une autre expression, l'appel est refusé (E0217). Un tirage par exécution de l'instruction ; deux `let` donnent deux jetons.

Lingot n'a pas de fonction de hachage pour la source : un jeton rangé dans une table y est en clair. Donne-lui une expiration courte et supprime-le à l'usage.

### Appels `auth_*` dans une action

```sql
action register(email text, password text, name text) as
begin
  check length(trim(:name)) between 1 and 80 else 'name_length';
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id, name) values (:uid, trim(:name));
  return '/welcome' as redirect;
end;
policy register: public;

action sign_in(email text, password text) as
begin
  let uid = auth_login(:email, :password);
  let role = select p.role from profiles p where p.user_id = :uid;
  return case when :role = 'staff' then '/staff' else '/account' end as redirect;
end;
policy sign_in: public;

action reset_password(token text, password text) as
begin
  let uid = select r.user_id from password_resets r where r.token = :token and r.expires_at > now();
  check :uid is not null else 'invalid_token' status 404;
  delete from password_resets where user_id = :uid;
  auth_set_password(:uid, :password);
  return '/login' as redirect;
end;
policy reset_password: public;
```

| Appel | Effet |
|---|---|
| `let uid = auth_signup(:email, :password);` | Crée le compte dans la transaction de l'action et rend son `id`. Mêmes contrôles et mêmes codes que l'action intégrée : `email_invalid`, `email_taken`, `password_too_short`. L'échec arrête toute l'action |
| `let uid = auth_login(:email, :password);` | Vérifie le mot de passe et rend l'`id` du compte. Mêmes règles que l'action intégrée : limite de tentatives (commune aux deux voies), `invalid_credentials`, `rate_limited`, même coût de hachage pour une adresse inconnue |
| `auth_set_password(<compte>, :password);` | Remplace le mot de passe du compte (`password_too_short`). Ferme **toutes** les sessions du compte, y compris celle qui fait la demande ; ses jetons d'API restent valables. Compte `null` ou inexistant : l'action échoue avec `not_found` |

Règles communes :

- **Formes fixes** (E0217). L'adresse et le mot de passe sont des paramètres `text` de l'action, passés tels quels : ni `trim(:email)`, ni littéral, ni variable `let`. Le serveur doit pouvoir contrôler et hacher avant d'entrer dans le fil d'écriture ; un hachage ne s'y calcule jamais. L'adresse est normalisée par Lingot (espaces, minuscules), comme pour l'action intégrée. Le compte d'`auth_set_password` est une expression de type `id` qui ne lit pas de table (`session.user_id`, un paramètre, une variable `let`).
- **Un seul** `auth_signup` ou `auth_login` par action, et un seul `auth_set_password`. Ces appels ne sont pas des fonctions : ils ne s'écrivent ni dans une expression, ni dans une vue, ni dans une règle.
- **Session.** Après un `auth_signup` ou un `auth_login`, la session s'ouvre dans la réponse si l'action entière réussit ; un `check` qui échoue ensuite n'écrit ni compte ni session. **Pendant l'action, `session.user_id` garde sa valeur d'avant l'appel** (`null` pour un visiteur) : les instructions suivantes utilisent `:uid`. `auth_set_password` n'ouvre pas de session.
- **Échecs avant la transaction.** `rate_limited`, `invalid_credentials`, `email_invalid`, `password_too_short` et, le plus souvent, `email_taken` sont rendus avant que l'action ne commence : ses `check` ne sont alors pas évalués. Pour `auth_set_password`, la longueur est contrôlée avant, l'existence du compte dans la transaction.
- **Le mot de passe ne sort pas** (E0218). Un paramètre nommé `password`, ou passé comme mot de passe à l'un de ces appels, ne se lit que là. Seule exception : `check length(:password) >= 12 else 'code';` (la longueur, seule, dans un `check`). Il n'est jamais journalisé (le journal des actions porte `password=\*`), ni rendu par `return`, ni écrit, ni comparé, ni recopié par `let`, ni lu par la règle.
- **E0305.** Le `:uid` d'`auth_signup` est une ligne que l'action vient de créer : il désigne la ligne d'un `update` ou d'un `delete`, comme `let x = insert ... returning id`. Celui d'`auth_login` ne désigne rien : le compte existait avant l'action. Dans une action qui n'est pas `operator`, le compte d'`auth_set_password` est `session.user_id`, un paramètre que la règle contrôle pour `auth_user`, ou le compte créé ; sinon un utilisateur changerait le mot de passe d'un autre. Une action `public` qui trouve le compte par un jeton l'écrit sous `unscoped (auth_user)` (voir « Contrôle des écritures »).
- **Ni `schedule`, ni `expose` pour une session.** Une action qui appelle `auth_*` ne se planifie pas (E0604). Une action qui appelle `auth_signup` ou `auth_login` ne s'expose pas (E0603) : une session vit dans un cookie, l'API s'authentifie par jeton. `auth_set_password` s'expose.
- `auth_logout()` et `auth_create_token(...)` ne sont pas des instructions : ils restent des actions intégrées, appelées par un formulaire.
- `lingot access` signale ces actions : une ligne `auth:` dans le texte, un champ `"auth": ["auth_signup"]` dans le JSON (absent sans appel).

### Redirection décidée par l'action

```sql
action open_item(n int) as
begin
  let id = insert into items (owner, n) values (session.user_id, :n) returning id;
  return :id as id, '/items/' || :id as redirect;
end;
```

- Une valeur rendue sous le nom `redirect` est de type `text` (E0205). Quand elle n'est pas `null`, le formulaire qui réussit redirige (303) vers elle au lieu de `lingot-then`. `null` : comportement habituel.
- Dans cette valeur, et là seulement, `||` accepte un `id` : ailleurs, joindre un identifiant à un texte reste refusé.
- Contrôle à l'exécution, **avant la validation de la transaction** : la valeur commence par `/`, ne commence ni par `//` ni par `/\`, tient en 2000 octets, et ne contient que des caractères ASCII imprimables sans espace ni barre oblique inverse (donc ni retour chariot, ni saut de ligne, ni caractère de contrôle ; un caractère non ASCII s'écrit en `%XX`). Sinon l'action échoue avec le code `invalid_redirect` et rien n'est écrit.
- Par l'API JSON, `redirect` est une clé ordinaire de la réponse : aucune redirection. Le contrôle s'applique quand même (400 `invalid_redirect`).
- `request.result.redirect` se lit comme toute valeur rendue.

### Statut d'un code d'erreur

```sql
check :n < 100 else 'too_many' status 409;
```

- `status` vaut 400 (le défaut), 403, 404, 409 ou 422 ; toute autre valeur est refusée (E0101).
- Par l'API, la réponse d'erreur `{"error": {"code": "too_many"}}` porte ce statut. Par un formulaire, rien ne change : retour à la page, `request.error`.
- Un code n'a qu'un statut dans une action : deux `check` du même code avec deux statuts (ou l'un avec, l'autre sans) sont refusés (E0216). Le statut appartient au code : si Lingot produit lui-même ce code dans cette action (`not_found` d'`auth_set_password`, par exemple), la réponse porte aussi ce statut.

## Contrôle des écritures (6 décembre 2026)

**Resserrement du même jour (rapport n° 7 du testeur).** Trois points de la règle ci-dessous sont plus stricts que leur première rédaction, et prévalent sur elle : dans une règle à `or`, *chaque* branche doit contrôler le paramètre (une branche de rôle, `... or is_admin()`, ne couvre rien : l'action porte `unscoped`) ; un compte ne se désigne que par l'identité (`session.user_id`, ou `:p = session.user_id` dans la règle), jamais par une table qui relie deux utilisateurs ; une colonne `id` sans `references` ne relie rien et ne vaut pas colonne de compte, sauf si son défaut est `session.user_id`. La règle de référence est l'en-tête de `crates/lingot-check/src/writes.rs`.

Promesse : une action ne modifie (`update`, `delete`, `auth_set_password`) que des lignes que sa règle d'accès contrôle ; sinon `lingot check` rend E0305. Cette section remplace toutes les formulations antérieures de E0305 (rapports n° 5 et n° 6 du testeur : l'ancienne règle cherchait une égalité avec une valeur contrôlée sans exiger qu'elle porte sur la ligne écrite ni que le paramètre désigne la même table). Le contrôle vit dans un seul module, `crates/lingot-check/src/writes.rs`.

### Vocabulaire

- **Domaine** d'une colonne : la table `T` pour la colonne `id` de `T` ; la table référencée pour une colonne `references T'(id)` ; aucun sinon. Un texte, un nombre, un `id` sans `references` n'ont pas de domaine.
- **Égalités de premier niveau** d'une requête : l'accès par clé (`id = x`), les égalités du préfixe d'index, et chaque terme `colonne = x` (dans un sens ou l'autre) de la conjonction de ses conditions. On ne traverse que `and` : jamais `or`, `not`, `case`, `coalesce` ni un calcul. La condition `on` d'un `left join` n'en donne aucune : elle ne retire pas de ligne.
- Une égalité `colonne = session.user_id` ne compte que si la colonne n'a pas de domaine ou a le domaine `auth_user` : `item_id = session.user_id` compare deux numéros sans rapport.
- **Colonnes identifiantes compatibles** : deux colonnes de type `id` dont les domaines, s'ils sont connus tous les deux, sont les mêmes.
- Deux tables d'une même sous-requête sont **reliées** si une chaîne d'égalités de premier niveau entre colonnes identifiantes compatibles mène de l'une à l'autre.
- Une table d'une requête est **liée à l'utilisateur** si elle porte une égalité de premier niveau avec `session.user_id`, ou si un `exists` non nié de premier niveau porte, à son propre premier niveau, une égalité entre une de ses colonnes et une colonne identifiante compatible de cette table (corrélation), la table corrélée de l'`exists` étant reliée à une table elle-même liée à l'utilisateur. Un `exists` imbriqué et corrélé dit la même chose que la jointure qu'il remplace ; un `exists` imbriqué sans corrélation ne lie rien.

### Écriture couverte

Un `update` ou un `delete` sur la table `T` est couvert si l'une des conditions suivantes tient, sur une égalité de premier niveau de son `where` dont la colonne est celle de la ligne écrite :

- **(A)** `colonne = session.user_id`.
- **(C)** `colonne = :p`, la colonne ayant un domaine `D`, et la règle **contrôle `:p` pour `D`**.
- **(D)** `colonne = :x`, où `:x` vient d'un `let x = insert into D ... returning id` de la même action (ou d'`auth_signup`, `D` est alors `auth_user`), et le domaine de la colonne est `D`.

ou bien :

- **(B)** un terme de premier niveau du `where` est un `exists` non nié qui lie la ligne écrite à l'utilisateur, au sens du vocabulaire : corrélation sur une colonne identifiante de la ligne écrite, et égalité avec `session.user_id` sur une table reliée. (Précisé le 7 décembre 2026 : la colonne de corrélation du côté de l'`exists`, les colonnes des égalités qui relient et la colonne de compte doivent être **de confiance** ; voir « Tables d'autorité ».)

### La règle contrôle `:p` pour le domaine `D`

(Précisé le 7 décembre 2026, voir « Tables d'autorité » : dans le bras `exists`, l'égalité `colonne = :p`, chaque égalité qui relie deux tables et l'égalité `colonne de compte = session.user_id` ne comptent que sur des colonnes de confiance, et la liaison suit un sens.)

Selon la forme de la règle (les prédicats sont développés à la compilation : la règle n'en contient plus, seulement leur corps) :

- `a and b` : un terme au moins contrôle `:p` pour `D`.
- `a or b` : une branche au moins contrôle `:p` pour `D`, et chaque autre branche le contrôle aussi ou est un **contrôle de rôle** : un `exists` non nié (ou une conjonction qui en contient un) dont la requête porte à son premier niveau une égalité `colonne = session.user_id`, autre que `auth_user.id = session.user_id`, vraie pour tout utilisateur connecté. `is_owner(:id) or is_admin()` contrôle `:id` ; `is_owner(:id) or session.user_id is not null` non.
- `exists (...)` non nié : sa requête porte à son premier niveau une égalité `colonne = :p` dont la colonne a le domaine `D`, sur une table reliée à une table liée à l'utilisateur.
- `:p = session.user_id` (dans un sens ou l'autre) : contrôle `:p` pour `auth_user`.
- Toute autre forme : non.

### `auth_set_password`, `public`, `operator`

- `auth_set_password(compte, ...)` est couvert si `compte` est `session.user_id`, un `:p` que la règle contrôle pour `auth_user`, ou le compte créé par `auth_signup` dans l'action.
- `public` n'est plus dispensé : une action `public` suit la même règle. Sans utilisateur ni condition, elle ne satisfait en pratique que (D).
- Seul `operator` reste dispensé : il n'y a pas d'utilisateur.

### Dérogation `unscoped`

```sql
policy buy: authenticated unscoped (items);
policy reset_password: public unscoped (password_resets, auth_user);
```

`policy <action>: <règle> unscoped (t1, t2, ...);` : les `update` et `delete` de l'action sur les tables nommées ne sont pas soumis à E0305. C'est la voie pour une ligne qui n'appartient à personne : le stock d'un vendeur que l'acheteur décrémente, un compteur partagé, un jeton de réinitialisation consommé par une action `public`, l'administrateur dont le droit ne tient qu'à son rôle.

- `unscoped` vient après la règle, que celle-ci soit `public`, `authenticated` ou une condition. Ce n'est pas un mot réservé : une expression complète n'est jamais suivie d'un mot.
- Pour un `auth_set_password` non couvert, la dérogation se nomme `unscoped (auth_user)`.
- Depuis le rapport n° 37 (7 décembre 2026), `unscoped (D)` déclare aussi qu'un `insert` peut déposer une ligne, et un `update` en déplacer une, dans toute ligne de `D` gardée par une lecture : voir « Ligne déposée dans un conteneur gardé ».
- Depuis le rapport n° 33 (7 décembre 2026), elle déclare aussi une table partagée, sans colonne de compte, lue par une ingestion `json_each` (E0409) : voir « Aucune table d'appartenance ».
- Pas de dérogation de précaution. Sont refusés par E0305, avec le `fix` « remove it from `unscoped` » : une table que l'action n'écrit pas par `update` ou `delete`, une table dont toutes les écritures sont déjà couvertes, une table nommée deux fois. Sont refusés aussi `unscoped` sur une vue et sur une règle `operator`.
- `lingot access` affiche la dérogation : ligne `unscoped: ...` en texte, champ `"unscoped"` en JSON (absent sans dérogation). Le texte de la règle rendu partout (`policy_text`) la contient.

### Messages

Le `fix` d'E0305 nomme la table et la colonne et propose, selon le cas : `and <colonne> = session.user_id` si la table écrite a une colonne qui porte un compte (`references auth_user(id)` ou `default session.user_id`) ; la règle `exists (select 1 from <table> x where x.<colonne> = :<param> and x.<propriétaire> = session.user_id)` quand le `where` compare `id` ou une clé étrangère à un paramètre, ou une table de membres s'il n'y a pas de colonne propriétaire ; et `unscoped (<table>)` pour une ligne sans propriétaire, en rappelant que `lingot access` l'affiche. Quand la règle contrôle le paramètre pour un autre domaine que celui de l'écriture (la règle teste `items.id = :id`, l'action écrit `orders.id = :id`), le message le dit en nommant les deux tables. De même quand `:x` est la clé d'une ligne créée dans une autre table.

### Limites connues

- (Levée le 7 décembre 2026 par les tables d'autorité, pour les règles et (B) : une colonne que l'utilisateur remplit librement ne relie plus rien.) Rien ne distingue une table de membres d'une table que l'utilisateur remplit lui-même : `insert` n'est pas contrôlé. `exists (select 1 from tags t where t.order_id = orders.id and t.owner = session.user_id)` est admis même si chacun peut insérer dans `tags`. E0305 attrape l'écriture dont la ligne n'est liée à personne, pas l'application qui laisse chacun s'inscrire où il veut.
- De même, une corrélation par une clé étrangère commune (`o.item_id = orders.item_id and o.buyer = session.user_id`) a la forme d'une table de membres et reste admise.
- Un paramètre contrôlé pour le domaine `D` couvre toute ligne dont une colonne de domaine `D` lui est égale : `can_edit(:list_id)` couvre `delete from tasks where list_id = :list_id`. C'est voulu (le droit sur le conteneur vaut pour le contenu).
- La valeur écrite n'est pas contrôlée : donner sa ligne à un autre (`set owner = :other`) ou la déplacer dans un autre conteneur est admis. (Pour un `insert`, resserré après le rapport n° 37 : une valeur non sûre déposée dans un conteneur gardé est refusée ; le même jour, de même pour le `set` d'un `update` ou d'un `do update` qui déplace la ligne ; voir « Ligne déposée dans un conteneur gardé ».)

## Fichiers téléversés (6 décembre 2026)

Un utilisateur joint un fichier à une ligne par un formulaire ; qui a le droit de lire la ligne le télécharge, ou, pour une image déclarée `as image`, la voit dans la page (section « Image affichée dans la page », 8 décembre 2026). Un paramètre déclaré `as image(n)` reçoit une image réduite, redressée et sans métadonnées (section « Image réduite à l'envoi », 8 décembre 2026). Rien d'autre : aucun autre traitement du contenu, ni fichier dans l'API JSON. L'opérateur en charge aussi par `lingot import` (section « Import et export des fichiers », 8 décembre 2026).

```sql
table attachments (
  id id primary key,
  booking_id id not null references bookings(id) on delete cascade,
  doc file not null,
  created_at timestamp not null default now()
);

action attach(booking_id id, doc file) as
begin
  check file_type(:doc) in ('pdf', 'png', 'jpeg') else 'file_type';
  check length(file_name(:doc)) between 1 and 100 else 'file_name';
  let n = select count(*) from attachments a where a.booking_id = :booking_id;
  check :n < 3 else 'too_many';
  insert into attachments (booking_id, doc) values (:booking_id, :doc);
end;
policy attach: owns_booking(:booking_id);

view booking_attachments(booking_id id) as
  select a.id, file_name(a.doc) as name, file_size(a.doc) as bytes, file_type(a.doc) as kind
  from attachments a where a.booking_id = :booking_id order by a.id limit 10;
policy booking_attachments: can_see_booking(:booking_id);

view attachment_file(id id) returns one as
  select a.doc from attachments a where a.id = :id;
policy attachment_file: exists (select 1 from attachments a where a.id = :id and can_see_booking(a.booking_id));

download "/attachments/{id}" (id id) from attachment_file(id => :id);
```

```html
<form lingot-action="attach">
  <input type="hidden" name="booking_id" value="{{booking.id}}">
  <input type="file" name="doc">
  <button>Joindre</button>
</form>
```

### Le type `file`

`file` est un type de colonne et de paramètre d'action. Une valeur porte un contenu, le nom d'origine et la taille.

Un `file` n'est pas une valeur comme les autres. Sont refusés (E0219, sauf mention) : un défaut de colonne, `unique`, `primary key` (E0209), `references` (E0205), une comparaison, `is null`, un tri, `group by`, un agrégat, `||`, `coalesce`, `case`, un argument de prédicat ; un paramètre `file` sur une vue, une page, un prédicat ou un `download`. Aucun index ne porte sur une colonne `file`. Une action a au plus 4 paramètres `file`.

### `file_name`, `file_size`, `file_type`

| Fonction | Type | Valeur |
|---|---|---|
| `file_name(f)` | `text` | Le dernier segment du nom d'origine (après le dernier `/` ou `\`), sans caractère de contrôle ni marque de sens d'écriture, gardé jusqu'à 1 024 caractères (255 avant le 24 décembre 2026, issue #11). L'action reçoit le nom entier et décide : `check length(file_name(:f)) <= 255 else 'name_too_long';`. `lingot export` raccourcit un nom de plus de 255 octets, la limite d'un disque, en gardant l'extension. C'est un texte d'affichage, jamais un chemin ; il peut être vide. |
| `file_size(f)` | `int` | La taille du contenu, en octets. |
| `file_type(f)` | `text` | Le type reconnu au **début du contenu**, jamais au nom ni au type annoncé par le navigateur : `'pdf'` (`%PDF-`), `'png'` (`89 50 4E 47 0D 0A 1A 0A`), `'jpeg'` (`FF D8 FF`), `'gif'` (`GIF87a`, `GIF89a`), `'webp'` (`RIFF....WEBP`) ; sinon `null`. |

L'argument est une colonne `file` ou un paramètre `file`, rien d'autre. Un fichier `null` donne `null` : `file_size(:doc) is null` dit qu'un paramètre facultatif n'a pas été envoyé. Ces trois fonctions sont la seule lecture d'un fichier dans un `check`, un `let`, un `return`, un `where` ou une projection. Elles ne lisent pas le contenu : le nom, la taille et le type reconnu sont rangés dans la ligne.

### Écrire un fichier

Une colonne `file` ne reçoit qu'un paramètre `file` de l'action, ou le résultat `file` d'une fonction d'extension (`let f = f(args);`, 11 décembre 2026, section « Fonctions d'extension »), écrit tel quel : `insert into t (..., doc) values (..., :doc)` ou `update t set doc = :doc where ...`, et `set doc = null` sur une colonne facultative. Sont refusés (E0219) : `insert ... select` vers une colonne `file`, `set doc = doc`, toute expression. Un contenu appartient à une seule ligne.

Une action ne rend jamais un fichier : ni `return :doc`, ni `let d = :doc`, ni `let d = select a.doc ...`, ni `returning doc` (E0219).

### Lire un fichier : la vue de téléchargement

Une colonne `file` ne se projette que **seule**, dans une vue `returns one` : `select a.doc from ... where ...`. Toute autre projection est refusée (E0219) : avec une autre colonne, sous une expression, dans un `array`, dans une vue `limit` ou `page`. Une telle vue ne sert qu'à `download` : une page ne la charge pas (E0219), `expose` ne l'expose pas (E0603).

### `download`

```sql
download "<chemin>" (<paramètres>) from <vue>(<arguments nommés>);
```

Une route `GET` (et `HEAD`). Le chemin et les paramètres suivent les règles d'une page : `{nom}` déclaré une fois, sans défaut ; les autres paramètres viennent de la chaîne de requête ; le chemin est hors de `/api/`, `/static/`, `/_action/`, `/_lingot/` et ne recouvre ni une page ni un autre `download` (E0602). Les arguments suivent les règles d'un `load`. La vue rend un fichier, et sa règle n'est pas `operator` (E0306). Toute autre faute : E0605.

L'accès est celui de la règle de la vue, avec les réponses d'une page : anonyme renvoyé à `login_page`, règle refusée 403, aucune ligne ou fichier `null` 404, paramètre mal formé 400 (404 pour un segment du chemin).

Forme d'une erreur (issue #7, 21 décembre 2026) : une requête dont l'en-tête `Accept` est présent et ne nomme pas `text/html` (`fetch`, `curl`, un client d'API ; sans `Accept`, la page d'erreur) reçoit la forme des erreurs de l'API, `{"error": {"code": "...", "why": "..."}}`, avec les noms de `[api.errors]`. `invalid_param` y garde `param` et `expected` ; un refus de règle s'y appelle `forbidden`, une panne `internal`. Le code d'un `check` de la vue est celui de l'auteur : `[api.errors]` ne le renomme pas, comme par l'API. `forbidden`, `not_found` et `internal` ne portent pas de `why` : l'API ne nomme pas les vues (rapport n° 81). Un navigateur qui suit un lien garde la page d'erreur. Le statut, `Retry-After` et `X-Lingot-Error` sont les mêmes dans les deux formes, et la réponse porte `Vary: Accept`. Le renvoi d'un anonyme à `login_page` ne change pas.

Réponse 200 : les octets exacts, et ces en-têtes.

| En-tête | Valeur |
|---|---|
| `Content-Type` | D'après `file_type` : `application/pdf`, `image/png`, `image/jpeg`, `image/gif`, `image/webp` ; sinon `application/octet-stream`. Jamais `text/html`, jamais le type annoncé à l'envoi. |
| `Content-Disposition` | `attachment; filename="<nom ASCII>"; filename*=UTF-8''<nom encodé en pourcent>`. Le nom ASCII ne garde que lettres, chiffres, `.`, `-`, `_` (le reste devient `_`, 100 caractères au plus, préfixé de `file` s'il est vide ou commence par un point). |
| `X-Content-Type-Options` | `nosniff` |
| `Content-Security-Policy` | `default-src 'none'; sandbox` |
| `Cache-Control` | `private, no-store` |
| `Content-Length` | La taille. |

Un fichier n'est jamais servi comme du HTML. Seule une route `download ... as image` le sert dans la page (`inline`), pour les seules images (section suivante).

### Image affichée dans la page (8 décembre 2026)

Un avatar, la photo d'un message : une image envoyée s'affiche par `<img src>` quand sa route se termine par `as image`.

```sql
download "<chemin>" (<paramètres>) from <vue>(<arguments nommés>) as image;
```

```sql
view photo_file(id id) returns one as select p.pic from photos p where p.id = :id;
policy photo_file: exists (select 1 from photos p where p.id = :id and p.owner = session.user_id);
download "/photos/{id}" (id id) from photo_file(id => :id) as image;
```

```html
{{#each photos.rows as p}}<img src="/photos/{{p.id}}" alt="{{p.name}}">{{/each}}
```

`as image` est l'une des deux options de `download`, avec `as csv` (section « Exports de documents ») ; ni `image` ni `csv` ne sont des mots réservés. Tout le reste suit `download` : chemin, paramètres, vue, règle, réponses d'accès (anonyme renvoyé à `login_page`, règle refusée 403, aucune ligne ou fichier `null` 404, paramètre mal formé 400), `HEAD`.

**Types servis.** Seulement `png`, `jpeg`, `gif` et `webp`, reconnus au début du contenu (`file_type`). Tout autre fichier, `pdf`, SVG, HTML ou type inconnu, répond **404** (`X-Lingot-Error: not_an_image`) : pour cette route, il n'y a pas d'image. Le type n'est jamais lu au nom ni au type annoncé à l'envoi. L'action qui écrit la colonne devrait le vérifier (`check file_type(:pic) in ('png', 'jpeg', 'gif', 'webp') else 'not_an_image';`) ; la route ne compte pas dessus.

Réponse 200 : les octets exacts, et ces en-têtes.

| En-tête | Valeur |
|---|---|
| `Content-Type` | `image/png`, `image/jpeg`, `image/gif` ou `image/webp`. |
| `Content-Disposition` | `inline`, avec le nom comme pour un téléchargement (`inline; filename="..."; filename*=UTF-8''...`). |
| `X-Content-Type-Options` | `nosniff` |
| `Content-Security-Policy` | `default-src 'none'; sandbox` : ouverte seule, l'image n'exécute rien. |
| `Cross-Origin-Resource-Policy` | `same-origin` : un autre site ne l'affiche pas. |
| `ETag` | `"i<référence>-<empreinte>"` : la référence du contenu dans le fichier de données et une empreinte FNV-1a 64 bits du contenu. |
| `Cache-Control` | `private, no-cache` ; `public, no-cache` pour une image partagée (ci-dessous). |
| `Content-Length` | La taille. |

**Revalidation.** Un contenu ne change jamais sous sa référence : remplacer la colonne (`update ... set pic = :pic`) range un nouveau contenu sous une nouvelle référence, donc un nouvel `ETag`. `If-None-Match` qui nomme l'`ETag` courant (comparaison faible, `*` compris) donne **304** sans corps, avec `ETag` et `Cache-Control`. La règle de la vue est jugée **avant** : un appelant refusé reçoit 403 ou le renvoi à la connexion, jamais 304. `no-cache` fait revalider à chaque affichage : un droit retiré ou une image remplacée prennent effet à la requête suivante.

**Cache partagé.** `public` seulement si la règle de la vue est `public` et que ni sa requête, ni ses `check`, ni les arguments de la route ne lisent `session.user_id` : le même chemin rend alors la même image à tout appelant. Sinon `private` : un mandataire ou un CDN ne garde jamais une image privée, ni une image qu'une vue `public` choisit d'après l'appelant (`where p.owner = session.user_id`). Les réponses d'erreur gardent `no-store`.

**Gabarits.** La page écrit le chemin à la main, comme tout lien : `<img src="/photos/{{p.id}}">` (valeurs encodées en pourcent). Un `<img src>` dont le chemin désigne à coup sûr un `download` sans `as image` est refusé (**E0513**) : le navigateur n'afficherait rien. Le jugement compare les segments avant `?` et `#` : un segment littéral doit être égal au segment de la route, un segment interpolé tient lieu d'un `{param}` ; un segment interpolé face à un segment littéral de la route ne conclut pas (pas d'erreur). Seul `src` d'un `<img>` est jugé (ni `srcset`, ni `<source>`, ni `<input type="image">`).

**Hors périmètre.** Ni largeur ou hauteur lues dans l'image, ni vignette tirée d'une image rangée : la taille d'affichage s'écrit dans le gabarit (`width`) ou la feuille de style ; la réduction se déclare à l'envoi (section suivante). Ni SVG téléversé, ni requête partielle (`Range`).

### Image réduite à l'envoi (8 décembre 2026)

Une photo de téléphone pèse de 3 à 12 Mo, mesure 4000 × 3000 px et porte dans ses métadonnées EXIF la position GPS où elle a été prise. Un paramètre `file` d'action déclaré `as image(n)` reçoit l'image **réduite** : Lingot la décode, la réduit pour tenir dans un carré de `n` × `n` px, la redresse et la réencode, avant que l'action ne s'exécute.

```sql
action publish(body text, photo file as image(1600) = null) as
begin
  insert into posts (body, photo) values (:body, :photo);
end;

action set_avatar(avatar file as image(256)) as
begin
  update profiles set avatar = :avatar where user_id = session.user_id;
end;
```

- **Forme.** `as image(n)` suit le type `file` d'un paramètre d'action, avant le défaut ; `n` est un entier de 16 à 4096. Autre type, autre mot que `image`, nombre absent ou hors bornes : E0101, correction `photo file as image(1600) = null`. `image` n'est pas réservé. Rien ne change pour la colonne, `file_name`, `file_size`, `file_type`, `download` ni `as image` d'une route : ils voient l'image réduite.
- **Formats lus.** JPEG (séquentiel ou progressif, gris ou couleur), PNG (y compris palette, gris, 16 bits) et WebP (avec ou sans perte), reconnus au contenu. Un iPhone envoie du JPEG : le navigateur convertit le HEIC quand le champ n'accepte que `image/jpeg,image/png,image/webp`. Refusés avec `not_an_image` : tout autre type (GIF, HEIC, AVIF, SVG, PDF...), une image animée (PNG ou WebP), un JPEG sans perte, arithmétique ou CMJN, un fichier tronqué ou mal formé, un JPEG de plus de 64 passes, un JPEG dont la donnée ne couvre pas l'image annoncée (moins de 2 bits par bloc d'une passe séquentielle, de 1 bit dans la passe DC d'un JPEG progressif : un en-tête qui ment).
- **Réduction.** Proportions gardées, plus grand côté ramené à `n` ; une image qui tient déjà n'est jamais agrandie, mais elle est réencodée. Moyenne des surfaces couvertes ; la transparence ne teinte pas les pixels voisins. Un JPEG est décodé directement au 1/2, 1/4 ou 1/8 quand cela suffit.
- **Orientation.** L'étiquette EXIF d'orientation (1 à 8) est appliquée aux pixels : l'image rangée est droite pour tout lecteur.
- **Métadonnées retirées.** Rien d'EXIF (position GPS, appareil, date), de XMP, de commentaire ni de vignette n'est recopié. Seul le profil de couleur ICC de l'image reçue (64 Kio au plus) passe dans un JPEG produit, pour que les couleurs d'un écran Display P3 restent justes : validé, puis **reconstruit** avec ses seules balises de couleur (primaires, blanc, adaptation, courbes de tonalité), une description fixe et un en-tête sans fabricant, modèle ni date (rapport n° 45). Un profil illisible, ou qui n'est pas de type matrice et courbes, est retiré : l'image est lue comme sRGB.
- **Résultat.** Un JPEG de qualité 85 (4:2:0, tables de Huffman optimisées) ; une PNG si un pixel au moins n'est pas opaque. Le nom d'origine prend l'extension du format produit (`IMG_0042.HEIC` devient `IMG_0042.jpg`). L'image produite doit tenir dans `[uploads] max_file_bytes`, sinon `file_too_large`.
- **Bornes.** L'image reçue fait au plus `[uploads] max_image_input_bytes` (16 Mio par défaut, de 1 octet à 64 Mio) : c'est la borne de ce champ dans la borne du formulaire, au lieu de `max_file_bytes` ; au-delà, `file_too_large` comme pour tout fichier. Avant tout décodage, Lingot lit les dimensions dans l'en-tête et refuse (`file_too_large`) une image de plus de 50 millions de pixels ou dont la réduction demanderait plus de 64 Mio à une de ses étapes (décodage, réduction, redressement, encodage ; le profil ICC compressé d'une PNG n'est pas décompressé au-delà de 64 Kio) : une PNG de quelques octets qui annonce 50 000 × 50 000 px n'alloue rien. Le fichier produit est borné pendant l'encodage : au-delà de `max_file_bytes`, `file_too_large` sans qu'il soit écrit en entier.
- **Hors du serveur.** La règle de l'action est jugée d'abord : un compte qu'elle écarte reçoit 403 sans que rien soit décodé. Puis chaque image est réduite par un processus à part (le même binaire relancé par `/proc/self/exe`, `lingot __reduce-image`, sans variable d'environnement), qui se borne lui-même avant de lire l'image (espace d'adresses, 11 s de processeur, aucun fichier ouvert ni écrit, aucun nouveau privilège) ; une réduction par cœur, quatre au plus, et pas plus que la moitié de la mémoire du groupe de contrôle n'en tient ; une image attend sa place au plus 20 s (au-delà, 503 `busy`, `Retry-After: 5`). Un processus qui dépasse 10 s est tué ; un décodeur qui s'arrête sur une entrée hostile n'emporte que ce processus : `not_an_image`.
- **API.** Rien ne change : l'API ne reçoit pas de fichier (`expose` d'une action dont chaque `file` est `= null`).
- **Hors périmètre.** Ni GIF animé, ni vidéo, ni plusieurs tailles d'une même image (deux paramètres, ou deux actions, si l'application en veut), ni recadrage, ni sortie WebP ou AVIF. `lingot import` range les fichiers tels quels (jeu de démonstration de l'opérateur).

### Le formulaire

Un fichier n'arrive que par un formulaire `lingot-action`. Une action à paramètre `file` ne se planifie pas (E0604).

**`expose` (8 décembre 2026).** Une action dont **chaque** paramètre `file` est facultatif (`photo file = null`) s'expose : une seule action sert la page, qui envoie la photo, et l'API JSON, qui ne l'envoie jamais. Par l'API, le paramètre vaut `null` ; un champ JSON (ou de chaîne de requête) qui porte son nom est refusé, `null` compris : 400 `invalid_param`, `"param"` le nomme, `"expected"` dit `no value: a file is sent by a form...`. Un paramètre `file` obligatoire empêche `expose` (E0603, correction : `= null`). L'API n'accepte pas de corps `multipart` (415).

```sql
action publish(body text, reply_to id = null, photo file = null) as
begin
  check file_size(:photo) is null or file_type(:photo) in ('png', 'jpeg', 'gif', 'webp') else 'not_an_image';
  insert into posts (author_id, reply_to, body, photo) values (session.user_id, :reply_to, :body, :photo);
end;
policy publish: authenticated unscoped (posts);
expose action publish as post "/api/posts" status 201;
```

Lingot écrit `enctype="multipart/form-data"` sur le formulaire ; l'écrire à la main, ou `formenctype` sur un bouton, est refusé (E0507).

Le champ d'un paramètre `file` est un `<input type="file" name="...">`, un seul, avec un `type` littéral et sans `multiple` ; un champ `type="file"` ne nomme qu'un paramètre `file` (E0507). Un paramètre `file` obligatoire sans champ : E0504.

**Champ inconnu** (issue #11, 24 décembre 2026). Un champ ou une partie qui n'est pas un paramètre de l'action est ignoré, texte ou fichier : il ne se lie à rien, et le fichier qu'il porte n'est pas rangé. `lingot check` refuse déjà un champ de gabarit inconnu (E0503) ; à l'exécution, un champ en trop vient d'une requête faite à la main. L'API, au contrat strict, le refuse toujours (`invalid_param`). Un champ répété d'un formulaire sans fichier compte par sa dernière valeur (précisé le 31 décembre 2026, retour de Notes v0.5) : un champ caché ne vaut pas preuve, la `policy` juge la valeur reçue. La borne du nombre de parties d'un corps `multipart` reste : une par paramètre, plus quatre (`_csrf`, `_back`, `_then`, `_form`), et deux parties du même nom sont refusées (`bad_body`).

Le corps est analysé strictement (RFC 7578). La frontière est obligatoire, de 1 à 70 caractères. Chaque partie est `Content-Disposition: form-data` avec `name`, plus `filename` pour le fichier et lui seul ; elle peut porter un `Content-Type`, qui n'est pas lu. Réponse 400 (`bad_body`) : frontière absente ou invalide, corps tronqué ou mal formé, en-têtes de partie de plus de 1024 octets ou inconnus, deux parties du même nom, fichier là où un texte est attendu ou l'inverse. Un formulaire à fichier posté dans un autre encodage, ou l'inverse : 415. Le jeton CSRF et les champs cachés (`_csrf`, `_back`, `_then`, `_form`) se lisent dans le même corps ; le jeton reste exigé (403).

Un champ fichier laissé vide (ni nom, ni octet) vaut `null` : le paramètre prend son défaut, ou l'action échoue avec `invalid_param` s'il est obligatoire.

### Limites

```toml
[uploads]
max_file_bytes = 2097152      # facultatif ; 2 Mio par défaut, de 1 à 4 294 967 296
max_request_bytes = 33554432  # facultatif ; 32 Mio par défaut, de 1 048 576 à 4 296 015 872
max_image_input_bytes = 16777216  # facultatif ; 16 Mio par défaut, de 1 à 67 108 864
```

- **Borne du formulaire** : `nombre de champs fichier × max_file_bytes + 65 536` octets (`max_image_input_bytes` pour un champ `as image(n)`) : Lingot ne reçoit jamais plus que cette borne d'un corps, ni plus que `max_request_bytes`. Depuis le 10 décembre 2026, le contenu d'un champ fichier est reçu en flux sur le disque, jamais en mémoire (section « Stockage ») ; plafonds relevés de 32 Mio à 4 Gio par fichier, de 256 Mio à 4 Gio + 1 Mio par requête. Rapport n° 59 (G1) : le corps a au plus une partie par paramètre de l'action, plus les quatre champs de Lingot ; au-delà, ou pour un second fichier du même champ, `400 bad_body` sans lire la suite. Un jeton CSRF faux placé avant le fichier, comme l'écrit le formulaire d'une page, est refusé (`403 csrf`) avant d'écrire un octet. Un champ fichier vide n'écrit rien. Au démarrage, le serveur retire les fichiers d'attente laissés par un arrêt brutal. Les autres formulaires gardent leur borne de 64 Kio (413 au-delà).
- **Borne dure (8 décembre 2026, rapport n° 45).** `max_request_bytes` n'est jamais relevé. Une action à paramètre `as image(n)` dont la borne du formulaire dépasse `max_request_bytes` ne compile pas : **E0130** sur la ligne de la clé fautive, correction `in [uploads], write max_request_bytes = N (M MiB), or lower max_image_input_bytes`. Une action sans image dont la borne la dépasse reçoit 413 à `max_request_bytes`.
- **Envois en cours (8 décembre 2026, rapport n° 45).** Deux envois à fichier à la fois par compte (par adresse sans session, et quatre par bloc /48 d'une IPv6) : le troisième reçoit 503 `busy` (`Retry-After: 5`) dès l'en-tête. Un envoi réserve en mémoire ce qu'il a reçu, au plus le quart du budget de tous ; budget plein plus de 5 s : 503. Un corps de formulaire à fichier doit garder 16 Kio/s en moyenne après 10 s (408 sinon).
- Un fichier de plus de `max_file_bytes` : retour au formulaire, comme toute erreur d'action. `request.error` vaut `file_too_large`, `request.error_field` nomme le paramètre, les champs texte reçus sont réécrits (`request.input.<nom>`), rien n'est exécuté ni écrit. La règle de l'action est jugée d'abord (403 pour un compte qu'elle écarte).
- **Corps plus long que la borne du formulaire (8 décembre 2026).** Une photo de téléphone (3 à 12 Mo) dépasse la borne de 2 Mio. Lingot garde le début du corps, jusqu'à la borne du formulaire, et le juge : les parties entières sont bien formées, l'une est le jeton CSRF juste de ce navigateur (`_csrf`, que Lingot écrit en tête de chaque formulaire), et la partie coupée est un champ fichier de l'action. Alors seulement il lit et **jette** le reste, jusqu'à `max_request_bytes`, puis répond `file_too_large` comme ci-dessus ; les champs placés après le fichier sont perdus. Sans jeton juste, avant le fichier, rien n'est lu au-delà de la borne du formulaire.
- **413** (`body_too_large`, réponse nue) : longueur annoncée au-delà de `max_request_bytes`, sans lire le corps ; lecture qui dépasse `max_request_bytes` ; corps plus long que la borne du formulaire dont le début ne remplit pas ces conditions (jeton absent, faux ou placé après le fichier, champ texte trop long), dès cette borne. Lingot ne lit jamais un corps sans borne. Les délais d'un corps (20 s sans octet, 30 s plus 64 Kio/s) valent aussi pour la part jetée.
- Un fichier nommé de zéro octet : `file_empty`.

Ces codes s'ajoutent aux codes produits par Lingot, pour les actions qui ont un paramètre `file`, avec `quota_exceeded` (section « Stockage ») ; `not_an_image` aussi, pour une action qui a un paramètre `as image(n)`.

### Stockage (magasin d'objets, 10 décembre 2026)

Le contenu d'un fichier est rangé dans un **magasin d'objets**, sous son empreinte SHA-256 ; le fichier de données ne garde que la référence. La ligne porte une référence, le nom, la taille et le type reconnu : une liste ne charge aucun contenu, et `file_type` répond sans le lire. Deux fichiers de même contenu ne sont rangés qu'une fois.

```toml
[storage]
max_bytes = 10737418240        # facultatif ; octets distincts de l'application
max_account_bytes = 104857600  # facultatif ; octets des fichiers d'un compte
backend = "s3"                 # facultatif ; "local" par défaut
endpoint = "https://s3.fr-par.scw.cloud"
region = "fr-par"
bucket = "my-app-files"
prefix = "prod/"               # facultatif
access_key = "S3_ACCESS"       # noms de secrets : LINGOT_SECRET_S3_ACCESS
secret_key = "S3_SECRET"
signed_url_seconds = 60        # facultatif ; durée d'une adresse signée, 10 à 604800
```

- **Local** (par défaut) : le dossier `.<fichier de données>.objects/` à côté du fichier de données, un objet par fichier `ab/<empreinte>`. Le chemin ne dérive que de l'empreinte : aucun nom reçu n'y entre.
- **S3** (Scaleway Object Storage, Cloudflare R2, MinIO) : un seau **privé**. `backend = "s3"` exige `endpoint` (`https://`, sans chemin ; `http://` seulement vers `localhost`), `region`, `bucket`, `access_key` et `secret_key`. Les deux clés sont des **noms de secrets**, lus au démarrage dans `LINGOT_SECRET_<NOM>` ; une clé S3 sans `backend = "s3"`, un nom qui n'est pas un nom de secret, ou une valeur qui a la forme d'une clé d'accès elle-même (`AKIA…`, `SCW…`, 32 ou 40 chiffres hexadécimaux ; la correction dit de la révoquer) : **E0130**. ~~Le serveur relaie chaque lecture : aucune adresse du seau, signée ou non, n'est donnée au navigateur.~~ Depuis la refonte du 10 décembre 2026, **les octets ne passent plus par le serveur** (voir « Seau : adresses signées » ci-dessous). Il n'y a toujours pas d'URL publique.
- **Seau : adresses signées (refonte du 10 décembre 2026).** Rien à écrire dans la source : les mêmes `download`, les mêmes formulaires.
  - *Lecture.* Une route `download` juge la règle de sa vue, puis répond `302` vers une adresse du seau signée pour `signed_url_seconds` au plus (60 par défaut). La signature fixe ce que le seau répondra : le type reconnu au contenu, `attachment` et le nom nettoyé (ou `inline` pour une route `as image`), et la règle de cache (`private, no-store` pour un document ; `private, max-age=<moitié de la durée>` pour une image, dont l'adresse reste la même pendant ce temps). La redirection elle-même est `private, no-store` et `Referrer-Policy: no-referrer`. `HEAD`, `304` et `416` se répondent sans le seau. Qui tient une adresse signée lit ce seul objet jusqu'à son expiration, même si son accès est retiré entre-temps : c'est le prix, borné par `signed_url_seconds`.
  - *Politique de contenu.* L'origine du seau entre dans `img-src` et `media-src` de toute page (une image servie par une route `download ... as image` est une redirection vers lui), et dans `connect-src` des seules pages qui portent un formulaire à fichier. `lingot access` le dit.
  - *Envoi.* Une page qui porte un formulaire à fichier reçoit le module `/_lingot/upload.<empreinte>.js` (2,5 Ko, compté dans `[ui] max_js_bytes` sous le nom `lingot-upload`). À l'envoi, il demande l'admission (`POST /_action/<action>` avec `X-Lingot-Upload: 1`, les champs du formulaire sans le fichier, sa taille et son nom) ; le serveur juge l'origine, la session, le jeton CSRF, la règle de l'action, `max_file_bytes` et les quotas **avant** de signer, puis rend un jeton et une adresse d'envoi signée pour cette taille exacte, vers un nom d'attente qu'il a tiré. Le fichier part au seau avec une barre `<progress>` ; le formulaire est ensuite posté avec le jeton à la place du fichier. Le serveur copie alors l'objet sous un nom qu'aucune adresse signée n'a nommé, relit sa taille et ses premiers octets **sur la copie** (le type vient de là, jamais du navigateur), l'attache à la ligne dans la transaction de l'action, et retire l'objet d'attente. Un jeton ne sert qu'une fois, pour le compte, l'action et le champ qui l'ont demandé ; un fichier trop gros ou hors quota ne reçoit pas d'adresse et le formulaire rend `file_too_large` ou `quota_exceeded` au champ.
  - *Repli.* Sans JavaScript, si l'admission est refusée, ou si le seau refuse l'envoi (règles CORS absentes), le formulaire part comme avant et le serveur relaie. Un paramètre `as image(n)` passe toujours par le serveur, qui décode l'image.
  - *Seau.* Privé, avec une règle CORS qui admet `PUT` et l'en-tête `Content-Type` depuis l'origine de l'application (sans elle, tout marche par le repli). Un objet envoyé directement n'est pas dédoublonné et son nom n'est pas son empreinte : `storage verify --deep` contrôle sa présence et sa taille. Un seau qui ne répond pas : `503 storage` pour l'envoi relayé, la cause nommée au journal (`S3 PUT failed on bucket ... at ...`). 4 Gio au plus par fichier.
- **Écriture.** Le fichier reçu est rangé avant l'action, puis l'action le référence dans sa transaction : une action qui échoue ne laisse aucune référence. Une référence disparaît avec sa ligne, dans la même transaction (`delete`, `on delete cascade`, `update` qui remplace la colonne ou la met à `null`).
- **Retrait immédiat (rapport n° 60, G1 et G2).** Un objet qui perd sa dernière référence (`delete`, `update` qui remplace le fichier, cascade) est retiré du magasin dès que la transaction est validée durablement ; l'objet d'une action refusée, à la sortie de la requête, même quand vingt comptes envoient ensemble. Un compte sous son quota ne remplit donc pas le disque en envoyant puis en supprimant. Pendant une sauvegarde qui recopie les objets, le retrait est remis à la fin de celle-ci.
- **Ramasse-miettes.** Toutes les heures, le serveur retire les objets qu'aucune référence ne nomme depuis plus d'une heure (envoi abandonné, arrêt brutal, envoi direct jamais confirmé après 24 h), sans jamais retirer l'objet d'un envoi en cours. `lingot storage <app>` dit l'usage ; `lingot storage <app> gc` ramasse et `lingot storage <app> verify [--deep]` contrôle chaque objet (présence et taille ; empreinte avec `--deep`), serveur arrêté.
- **Quotas.** `max_bytes` borne les octets distincts de l'application, et `max_account_bytes` ceux des fichiers rangés par un compte. Dépassé : l'action est défaite, `request.error` vaut `quota_exceeded`. Un fichier importé ou migré n'est au compte de personne. Rapport n° 59 (G2) : un fichier plus grand qu'un quota n'est pas écrit au-delà (même code) ; l'objet d'une action refusée, ou qui n'a rien écrit, est retiré aussitôt ; les octets en attente d'un compte, tous envois confondus, ne dépassent pas un formulaire (`503 busy`) ; remplacer un fichier rend d'abord la place de l'ancien ; `lingot import` refuse ce qui dépasse `max_bytes` (`import_quota`).
- **Service.** `download` lit l'objet en flux. `ETag` est l'empreinte (`"<64 hex>"`) : 304 sur `If-None-Match`. Une plage `Range: bytes=` donne 206 (`Content-Range`), une plage hors du fichier 416 ; plusieurs plages ou un `If-Range` qui ne désigne plus ce contenu : le fichier entier. L'empreinte est vérifiée à la lecture. Rapport n° 60 (m11, m13) : un objet manquant, ou altéré, reçoit `500 storage` sans corps avant le premier en-tête (plus de 200 au corps vide) ; rien d'un objet altéré d'au plus 64 Mio ne part (4 avant), ni d'une plage ; au-delà, la première lecture entière est coupée avant sa fin et les suivantes refusées sans relire. Au plus 32 téléchargements en cours par adresse et par compte, et jamais plus d'un huitième des places encore libres sur 512 (M1 : seize adresses ne prennent plus tout) : `503 busy`. Un client qui ne lit rien pendant 30 s est coupé (60 s une fois 128 Kio de la réponse partis) ; un lecteur lent mais régulier ne l'est pas (M2 : le tampon d'émission d'une réponse de plus de 128 Kio est borné, le délai ne touche plus qu'un débit sous 2 Kio/s environ). Avec un seau, rien de ce paragraphe ne s'applique : le seau sert. Pas de `Cache-Control: immutable` : l'adresse nomme la ligne, pas le contenu, et la règle de la vue est jugée à chaque requête. Un document reste `private, no-store` ; une image, `no-cache`.
- **Sauvegarde.** `lingot backup` embarque les objets d'un magasin local dans le fichier de sauvegarde ; `verify-backup` vérifie leurs empreintes, et `restore` les remet dans le magasin (un objet présent dont l'empreinte est fausse est remplacé). Un objet abîmé arrête la sauvegarde ; `--skip-damaged` l'écrit sans lui, le nomme avec sa ligne et sort en 2. Une telle sauvegarde est dite partielle par `verify-backup` (code 2, plus « intact »), et `restore` nomme les lignes dont le fichier manque et sort en 2 (rapport n° 60, m10). Un seau S3 n'est pas recopié : sa sauvegarde est celle du seau (gestion des versions, réplication). L'export écrit les fichiers depuis le magasin ; l'import les y range.
- **Migration.** Une base d'avant le magasin garde ses contenus dans l'arbre `files`, toujours lisibles. `lingot migrate <app>` les déplace dans le magasin (une ligne du plan : `move N file(s) from the data file to the object store`), par paquets durables, puis compacte le fichier de données.

Ajouter, retirer ou changer de type une colonne `file` change la forme des tables : comme tout changement de forme, il est refusé au démarrage sur un fichier de données qui a des lignes.

Le journal des actions garde la taille et le nom d'un fichier reçu (`file:<taille>:<nom>`), jamais son contenu.

### Import et export des fichiers (8 décembre 2026)

Un jeu de démonstration porte ses images : la colonne `file` d'un `<table>.csv` donne un **chemin relatif au dossier importé, sous `files/`**.

```text
seed/
  profiles.csv          id,user_id,handle,name,avatar
                        1,1,star,La Star,files/avatars/star.png
                        2,2,user2,Second,
  files/avatars/star.png
```

- Champ vide : `null`. Sinon le chemin commence par `files/`, ses segments sont séparés par `/`, sans segment vide, `.` ni `..`, sans `\`, jamais absolu (`import_file_path`). Chaque segment est lu sans suivre de lien symbolique : un dossier, puis un fichier ordinaire, jamais un lien, même vers l'intérieur du dossier (`import_file_link`) ; le fichier doit exister (`import_file_missing`).
- Le contenu fait de 1 octet (`import_file_empty`) à `[uploads] max_file_bytes` (`import_file_too_large`) ; il est lu sans dépasser cette taille.
- Comme à l'envoi : le type est reconnu au contenu (`file_type`), jamais au nom ; le nom d'origine (`file_name`) est le dernier segment, nettoyé de même. Un même chemin peut servir à plusieurs lignes : chacune reçoit son contenu.
- Une colonne `file not null` s'importe si le CSV la porte ; absente du CSV, la table est refusée (`import_file_column`). L'historique (`history(t).csv`) ne porte jamais de colonne `file` : il ne garde pas de contenu (`import_file_column`).
- Chaque erreur nomme le fichier CSV, la ligne, la colonne et le chemin, avec son code, puis la correction. Les contenus s'écrivent dans la transaction de leur table, avec ses lignes.

`lingot export` écrit la même forme : chaque fichier sous `files/<référence>/<nom d'origine>` (dossiers `0700`, fichiers `0600`), et le CSV porte ce chemin. Le manifeste ajoute la ligne `lingot-files,<nombre de fichiers>,<prochaine référence>`. Avec cette ligne, `lingot import` exige la forme `files/<référence>/<nom>`, reprend la référence (et donc l'`ETag` d'une image, `"i<référence>-<empreinte>"`), refuse une référence déjà prise (`import_file_ref`), contrôle le nombre de fichiers (`import_file_count`) et reprend le compteur. Un nom d'origine de plus de 255 octets est raccourci (issue #11) : son début, coupé sur un caractère entier, puis sa dernière extension si elle tient en 16 caractères (`.tar.gz` devient `.gz`, une extension plus longue est perdue). Un nom qui ne peut pas être un nom de fichier (vide, `.`, `..`) est écrit `file`. La commande compte les deux ; ce sont les seuls écarts d'un aller-retour.

### Hors périmètre

- Aucun fichier dans l'API JSON, ni en entrée ni en sortie.
- Le contrôle des écritures (E0305) ne change pas : un `file` ne désigne aucune ligne.

## Requêtes : suites, parcours déclaré, recherche (6 décembre 2026)

Septième tranche après le POC. Elle sert cinq besoins d'une application de réservation : un catalogue public de toutes les prestations actives, la liste de toutes les réservations pour le personnel (paginée, avec recherche), les créneaux libres d'une journée, le chiffre d'affaires par jour, un tri par montant calculé. Le contrôle des écritures (E0305) ne change pas.

### Tri et groupement par expression

`group by` prend toute expression sans agrégat ni sous-requête (un prédicat qui lit une table en est une) : `group by date(b.start)`. Une clé qui ne lit aucune colonne (`group by 1`, `group by :p`) est refusée : il n'y a pas de position. Une expression projetée hors agrégat doit être, une fois compilée, identique à une expression du `group by`, ou calculée à partir d'elles (`lower(n.title)` avec `group by n.title` reste admis). `select b.start ... group by date(b.start)` est une E0214.

`order by` prend toute expression sans sous-requête, ou l'alias d'une colonne projetée : `order by b.price * b.duration_min desc`, `order by total desc`. Un alias ne désigne que l'alias écrit par `as`, jamais le nom d'une colonne nue. Sont refusés (E0403) : une clé qui ne lit aucune colonne (`order by 1`, `order by :p`, `order by now()`), un agrégat écrit dans le tri (`order by count(*)` : projette-le et trie par son alias), une sous-requête, l'alias d'un `array(...)` ou d'un agrégat par ligne.

- Vue non groupée : si toutes les clés sont des colonnes de la première table (directement ou par alias), l'index sert le tri comme avant. Sinon le tri se fait en mémoire, sur toutes les lignes que la vue lit ; la vue porte alors `limit` (ou `returns one`), jamais `page`. `limit` borne le résultat, pas la lecture : rien ne change à ce que la vue lit.
- Vue `page` : le tri reste limité à ce qu'un index sert, des colonnes de la première table, et finit par son `id` écrit avec son alias de table (`x.id`). Une expression y est une E0403. Exception : la page fusionnée, ci-dessous.
- Vue groupée : chaque clé est une expression du `group by` (ou un calcul sur elles), ou l'alias d'un agrégat projeté. Autre chose est une E0214.
- `insert ... select` : un tri en mémoire sur une expression exige `limit` (E0403). `let ... = select` refuse toujours `order by`.

### Page fusionnée (issue #12, 25 décembre 2026)

« Les messages de ceux que je suis » se pagine par jointure, sans fil écrit à la publication :

```sql
view feed() as
  select p.id, p.body, p.created_at, a.handle
  from follows f
  join posts p on p.author_id = f.followee_id
  join profiles a on a.user_id = p.author_id
  where f.follower_id = session.user_id
  order by p.created_at desc, p.id desc
  page 20;
```

- Forme : une seule table de la vue rend plusieurs lignes avant la table triée (ici `follows`, bornée par sa propre égalité) ; la table triée est atteinte par une égalité avec une colonne de celle-là, qui ne couvre pas un index `unique` ; le tri est fait de colonnes de la table triée et finit par son `id` ; les tables jointes après elle rendent une ligne au plus. Ni `left join`, ni recherche, ni `sort (...)`.
- Plan : l'index déduit `(author_id, created_at desc, id desc)` ; chaque ligne de `follows` ouvre un intervalle de cet index, lu par petits morceaux, et les intervalles sont fusionnés dans l'ordre de la vue. Une page lit une entrée d'index par compte suivi, puis ses lignes : 300 comptes suivis, 6 000 messages, une page de 20 lit environ 330 lignes. Le budget `max_rows_read` s'applique comme ailleurs.
- Curseur : la position dans le tri (la clé sans son préfixe d'égalités), commune à tous les intervalles. Page précédente et page numérotée comme pour toute vue `page`. Une ligne atteinte par deux lignes de la première table (deux abonnements au même compte sans `unique`) n'est rendue qu'une fois.
- Coût à l'écriture : aucun. Publier écrit une ligne ; suivre ou ne plus suivre un compte écrit une ligne d'abonnement, effet immédiat sur la page. Le fil écrit à la publication (recette `fil`) reste possible ; il ne vaut que pour un fil que la lecture ne sait pas recomposer (classement calculé à la publication).

### `generate_series`

```sql
view free_slots(staff_id id, day date, minutes int) as
  select :day + interval '9 hours' + g.value * interval '15 minutes' as start
  from generate_series(0, 35) g
  where :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute' <= :day + interval '18 hours'
    and not exists (select 1 from bookings b
      where b.staff_id = :staff_id
        and b.start < :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute'
        and b.start > :day + interval '9 hours' + g.value * interval '15 minutes' - interval '4 hours'
        and b.start + b.duration_min * interval '1 minute' > :day + interval '9 hours' + g.value * interval '15 minutes')
  order by g.value limit 36;
```

- Forme : `generate_series(a, b)` ou `generate_series(a, b, pas)`, première source d'un `from`, avec alias obligatoire (sans `as`). Une colonne, `g.value`, de type `int`, jamais nulle. Bornes incluses ; `a > b` : aucune ligne ; pas par défaut : 1. `generate_series` n'est pas un nom de table (E0209).
- `a`, `b`, `pas` : des `int` constants pour la requête (littéraux, paramètres, calculs sur eux), jamais nuls (un paramètre à défaut `null` s'écrit `coalesce(:n, 0)`), sans colonne ni sous-requête. Un pas littéral nul ou négatif, ou des bornes littérales qui donnent plus de 1 000 valeurs, sont refusés à la compilation (E0407).
- À l'exécution : plus de 1 000 valeurs, ou un pas nul ou négatif, font échouer la requête avec le code `overflow` (400), même quand la suite serait vide. Le calcul du nombre de valeurs ne déborde pas, quelles que soient les bornes.
- Où : en tête d'une vue (`limit n`, ou `returns one` avec un agrégat ; jamais `page`), de la sous-requête d'un `array(...)` (section « Forme des réponses de l'API »), d'un `insert ... select`, d'un `let n = select <agrégat> ...`. Jamais dans une autre sous-requête (`exists`, agrégat par ligne), donc ni dans une règle, ni dans un prédicat, ni dans un `check` ; jamais cible d'une écriture.
- Ensuite : les tables se joignent par `join` / `left join` et restent atteintes par une égalité, qui peut porter sur `g.value` (`join shifts s on s.weekday = g.value`). `exists (...)` et `array(...)` se lient à `g.value` comme à une colonne de la ligne externe : une égalité atteint la table de la sous-requête, et une valeur calculée à partir de `g.value` et de paramètres borne son index. Dans l'exemple, `b.staff_id = :staff_id` est le préfixe de l'index `(staff_id, start)`, et les deux inégalités sur `b.start` en sont les bornes ; la condition sur la fin, qui lit une colonne de la table, reste un filtre.
- Tri : `order by g.value` (croissant, seul) suit l'ordre de la suite ; tout autre tri se fait en mémoire.
- Une condition du `where` qui ne lit que la suite est évaluée pour chaque valeur, avant toute table.

### Parcours déclaré : `scan (...)`

L'invariant demeure : chaque table est atteinte par une égalité sur un paramètre, sur `session.user_id` ou sur une colonne de jointure (E0401). Un catalogue ou une liste d'administration n'ont pas cette égalité sur leur première table. Ils le déclarent, à la fin de la vue, après `page n` ou `limit n` :

```sql
view catalogue() as
  select s.id, s.name, s.price from services s where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;

view all_bookings(q text = null) as
  select b.id, b.client, s.name as service, b.start
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q)) or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 20 scan (bookings);
policy all_bookings: is_staff();
```

- Effet : la table nommée, qui est la première du `from`, peut être lue sans égalité bornante. Le planificateur choisit comme pour une unité `operator` : un index déduit qui sert les égalités à des littéraux puis le tri (ici `(active, name, id)` et `(start desc, id)`), sinon un index qui sert le tri, sinon l'ordre de la clé primaire. Une vue `page` reste paginée par curseur sur cet index : elle lit au plus une page, plus ce que ses filtres écartent.
- Seule la première table se nomme. Une table jointe et une sous-requête restent atteintes par une égalité (E0401 sinon). Une vue qui part d'une suite n'a rien à nommer.
- Pas de `scan` de précaution (E0406) : une table déjà bornée par une égalité, absente de la vue, jointe, ou nommée deux fois ; une vue `returns one` sans agrégat ; une unité `operator`, déjà dispensée. Hors d'une vue, `scan (...)` est refusé par le même code : action (`update`, `delete`, `insert ... select`, `let`), règle, prédicat, sous-requête.
- La même vue sans `scan` reste une E0401. Son `fix` propose d'abord l'égalité manquante, puis `scan (<table>)` « si la vue doit vraiment lire toute la table (catalogue, liste d'administration) » ; il ne le propose ni pour une sous-requête, ni pour une action, ni pour une vue `returns one` sans agrégat.
- `lingot explain` écrit `(declared scan)` sur l'accès, là où une unité `operator` porte `(full scan, operator only)`, et `"declared_scan": true` en JSON (`"full_scan"` reste réservé à l'opérateur). `lingot access` liste ces parcours sous `scans: ... (declared by `scan (...)`)`, et sous la clé `declared_scans` en JSON (`scans` reste réservée à l'opérateur).

### `contains`

`contains(texte, motif)` rend un `bool` : vrai si `motif` est une sous-chaîne de `texte`. La comparaison est exacte, octet pour octet : aucun caractère n'est spécial (`%`, `_`, `*`, `\` sont littéraux), les accents et la casse comptent. Un motif vide est toujours présent ; un opérande `null` donne `null`. Les deux arguments sont des `text` ; un `null` littéral est refusé (E0205). Le nom est réservé : aucun prédicat ne s'appelle `contains`.

**`contains_all(texte, mots)`** (issue #11, 24 décembre 2026) rend vrai si chaque mot de `mots` est une sous-chaîne de `texte`, avec les mêmes règles que `contains`. Les mots se découpent aux blancs (espace, tabulation, saut de ligne, blancs Unicode). Sans aucun mot, le résultat est vrai, comme un motif vide pour `contains` ; un opérande `null` donne `null`. Plus de 16 mots : `too_costly` (un littéral de plus de 16 mots est refusé à la compilation, E0110). Pour chercher dans deux colonnes, joindre leurs textes par une espace, qui ne peut être dans aucun mot : `contains_all(lower(n.title || ' ' || n.body), lower(:q))`. Le texte où `contains`, `contains_all` et `starts_with` cherchent n'est que lu : il échappe à la borne de 65 536 octets des textes calculés, jusqu'à 64 Mio (rapport n° 84, M3). L'index de trigrammes le sert (2 janvier 2027, voir ci-dessous). Ce n'est pas `matches`, qui cherche des mots entiers ou leur début.

Pour ignorer la casse : `contains(lower(c.name), lower(:q))`. `lower` et `upper` suivent Unicode (`'É'` devient `'é'`) et ne retirent pas les accents : `'e'` ne trouve pas `'é'`.

`contains` est admis partout où une condition l'est (`where`, projection, `check`, `case`, `filter`, règle, prédicat). Il ne borne aucune table : seul, il laisse la vue sans égalité (E0401), et elle déclare son parcours par `scan (...)`. `like` reste refusé (E0110).

**Index de trigrammes (15 décembre 2026).** Une vue qui parcourt une table (`scan (...)` déclaré, ou unité `operator`) et la filtre par `contains` lisait toute la table pour un motif rare ou absent : 5,7 s pour 200 000 lignes dans l'application Réservations. Lingot tient maintenant, pour chaque colonne cherchée, un index de trigrammes qu'il déduit de la vue, comme ses autres index. Rien n'est à déclarer. La forme servie :

```
where (:q is null or contains(lower(b.client_key), lower(:q)) or contains(lower(s.name), lower(:q)))
```

- La condition est au premier niveau du `where` (sous des `and` seulement). C'est un `contains`, ou un `or` dont chaque terme est un `contains` ou ne lit aucune ligne (`:q is null`).
- Le texte cherché est une colonne, nue ou sous `lower` ou `unaccent`, de la table parcourue ou d'une table qui lui est jointe par une clé (`join services s on s.id = b.service_id`, ou une colonne `unique`). Le motif ne lit aucune ligne (paramètre, littéral, calcul sur eux).
- La table parcourue n'est bornée par aucune égalité, ou seulement par des égalités sur des colonnes `enum` ou `bool` (`b.status = :status`).

À l'exécution, l'index donne les lignes qui peuvent contenir le motif. Peu nombreuses (au plus la moitié de `sqrt(lignes de la table × taille de la page)`, entre 32 et 4 096 ; 4 096 pour un agrégat ou un tri en mémoire), elles sont lues par leur `id`, dans l'ordre de l'index du plan, et tous les filtres de la vue leur sont appliqués : les lignes rendues, leur ordre et les curseurs sont exactement ceux du parcours. Plus nombreuses (motif fréquent), motif vide, ou terme libre vrai (`:q` absent) : le parcours se fait comme avant, et s'arrête à sa page. Un texte de plus de 1 024 octets n'est pas découpé : sa ligne est toujours candidate.

**Plusieurs colonnes jointes (2 janvier 2027, issue #47).** Sur la table parcourue, `contains` et `contains_all` sont servis aussi quand leur texte joint des colonnes `text` de cette table par exactement une espace : `contains_all(lower(n.title || ' ' || n.body), lower(:q))`. Chaque partie est une colonne, nue, sous `lower`, `unaccent` ou `coalesce(colonne, '')` ; le tout est sous `lower` et `unaccent` ou non. L'index (`i/<table>/tri(title,body)`) range le texte joint : la table n'en garde aucune copie. Une écriture de l'une ou l'autre colonne le met à jour. Un autre séparateur, une valeur calculée ou une table jointe ne sont pas servis : la note de `lingot check` le dit.

`lingot explain` écrit `Preselect by trigrams using i/<table>/tri(<colonne>)` sous l'accès. Quand une vue parcourt une table sous un `contains` que l'index ne peut pas servir (texte calculé, `contains` sous un `not`, motif qui lit une ligne), `lingot check` reste `ok` et écrit une note : la vue, la cause, et la condition à écrire. L'index se tient à l'écriture : une clé par ligne écrite, versée par paquets de 1 024 dans les listes. Ajouter une telle vue à une application déjà remplie change le schéma : `lingot serve` refuse et montre le plan (`rebuild indexes of <table>`), `lingot migrate` construit l'index (4 s pour 300 000 lignes).

**Dans une liste, et plusieurs mots (issue #41, 26 décembre 2026).** Deux extensions de la même présélection.
- `contains_all(x.col, mots)` est servi comme `contains` sur la table parcourue : les candidats de chaque mot sont intersectés. Un mot trop fréquent ne borne rien (la ligne le vérifie) ; si aucun mot ne borne, le parcours se fait comme avant. `contains_all` sur une table jointe n'est pas présélectionné.
- Une table bornée par une égalité qui garde plusieurs lignes (`n.notebook_id = :id`) est présélectionnée elle aussi, mais seulement si l'index de trigrammes de la colonne existe déjà, demandé par une vue qui parcourt la table. Lingot n'en crée pas pour elle : un `contains` dans une liste ne coûte rien de plus à l'écriture. Avec une vue de recherche globale, une recherche rare dans un carnet de 200 000 notes ne lit plus le carnet entier ; sans elle, rien ne change. Aucune note de `lingot check` dans ce cas.
- Sous-requêtes (31 décembre 2026, #46) : dans une vue qui rend une ligne au plus, `(select count(*) ...)` et `array(select ...)` filtrés par `contains` reprennent le même index, sous la même condition (une vue qui parcourt la table cherche déjà la colonne). Pas dans une liste : la présélection se referait à chaque ligne. Et partout, si l'intervalle de l'égalité a moins de lignes que l'index n'en trouve dans toute la table, il est lu comme écrit.
- Page fusionnée (`Merge` dans `lingot explain`, « les notes de mes carnets ») : la table menée est présélectionnée de même (28 décembre 2026 ; avant, le plan l'annonçait et l'exécution parcourait chaque intervalle). Les candidats sont lus une fois, puis chaque intervalle en prend sa part dans l'ordre de la vue : curseurs et pages à rebours inchangés.

Ce n'est pas `matches` : `contains` cherche une suite de caractères n'importe où, `matches` des mots entiers ou leur début, classés par pertinence (section « Recherche plein texte »).

## Forme des réponses de l'API (6 décembre 2026)

Huitième tranche après le POC. Elle donne à l'API la forme qu'un contrat écrit d'avance attend, sans rien changer aux réponses des vues et des actions existantes. Six constructions : des objets imbriqués par alias pointé ; une suite dans `array(...)` pour rendre une liste calculée dans un objet ; une taille de page choisie par l'appelant (`page n max m`) ; des conditions d'entrée sur une vue (`check`) ; la réponse d'une action exposée par une vue (`returns`) ; le renommage des codes d'erreur du serveur (`[api.errors]`). Le contrôle des écritures (E0305) ne change pas.

### Objets imbriqués : alias pointé

```sql
view staff_bookings(staff_id id) as
  select b.id, s.id as service.id, s.name as service.name, u.id as client.id
  from bookings b join services s on s.id = b.service_id left join auth_user u on u.id = b.client_id
  where b.staff_id = :staff_id
  order by b.start, b.id page 20;
```

Chaque ligne se rend `{"id": 41, "service": {"id": 3, "name": "Révision"}, "client": {"id": 17}}`.

- Forme : `<expr> as objet.clé`. Un seul niveau : `as a.b.c` est une E0220. `objet` et `clé` sont des identifiants ordinaires (un mot réservé est une E0101).
- Rendu JSON : l'objet apparaît à la place de sa première clé ; ses clés suivent l'ordre du `select`. Les colonnes d'un même objet n'ont pas à se suivre. Les autres colonnes ne bougent pas, et une vue sans alias pointé rend exactement ce qu'elle rendait.
- `left join` sans ligne : l'objet reste un objet, ses valeurs sont `null` une à une (`"client": {"id": null}`), jamais `null` en bloc. Pour savoir si la ligne jointe existe, lis son `id`.
- Noms : un nom désigne une colonne ou un objet, jamais les deux (`select s.name as service, s.id as service.id` est une E0207, dans un ordre comme dans l'autre) ; deux fois la même clé dans un objet est une E0207 ; la même clé dans deux objets est permise. Un objet ne porte pas le nom d'un alias de table visible dans la requête (`s.name as s.name` est une E0220) : `objet.clé` ne désigne ainsi qu'une chose. Un objet peut s'appeler `rows` ou `next_cursor` : il est dans une ligne.
- Où : dans la projection d'une vue, quelle que soit sa forme (`returns one`, `page`, `limit`, vue groupée), et dans celle d'un `array(select ...)`. Refusé (E0220) dans `insert ... select`, dans une sous-requête d'agrégat par ligne, dans `exists (...)` (donc dans une règle et un prédicat) et dans le `return` d'une action, qui rend des valeurs plates ; un `let ... = select` refuse déjà tout `as` (E0216).
- Tri : `order by service.name` cite l'alias pointé comme tout alias, avec les mêmes règles (index si la colonne est celle de la première table, sinon tri en mémoire et `limit`). Une clé ne se cite pas sans son objet.
- Gabarits : la valeur se lit par son chemin entier, `{{b.service.name}}` dans une boucle, `{{booking.service.name}}` pour une vue `returns one`. `{{b.service}}` seul est une E0505 (un objet ne s'affiche pas, ne se teste pas et ne se parcourt pas) ; un chemin inconnu (`{{b.service.price}}`, `{{b.name}}`) aussi, et son `fix` liste les chemins entiers.
- Exécution : la ligne reste plate, une valeur par colonne du `select`. La forme de sortie est fixée à la compilation (`Field.object` : le nom de l'objet et, sur sa première clé, les rangs de toutes) ; le rendu JSON la suit et un chemin de gabarit se résout en un rang de la ligne. Rien n'est ajouté au chemin d'une requête.

### Suite dans `array(...)`

```sql
view service_slots(service_id id, staff_id id, day date) returns one as
  select array(select :day + interval '9 hours' + g.value * interval '15 minutes' as starts_at
               from generate_series(0, 35) g
               where :day + interval '9 hours' + g.value * interval '15 minutes' + s.duration_min * interval '1 minute'
                       <= :day + interval '18 hours'
                 and not exists (select 1 from bookings b where b.staff_id = :staff_id and ...)
               order by g.value limit 36) as slots
  from services s where s.id = :service_id and s.active = true;
```

La réponse est `{"slots": [{"starts_at": "2027-03-02T09:00:00Z"}, {"starts_at": "2027-03-02T09:15:00Z"}]}`, et 404 (`not_found`) si la prestation manque : c'est la ligne externe qui décide de l'existence, la suite ne fait que remplir la liste.

- Forme rendue : une liste d'objets dès qu'une colonne porte un alias ou qu'il y en a plusieurs (`[{"starts_at": "..."}]`). Une seule expression sans alias rend, depuis les « Suites du premier jet de Réservations », une liste de valeurs (`["..."]`).
- La sous-requête d'un `array(...)` peut partir d'une suite, et elle seule : une suite reste refusée (E0407) dans `exists (...)`, dans une sous-requête d'agrégat par ligne, dans une règle, un prédicat et un `check`.
- Les règles d'`array(...)` tiennent : `order by` obligatoire, `limit` entre 1 et 100, pas d'agrégat (E0404). L'égalité avec la ligne externe n'est pas exigée quand la sous-requête part d'une suite : la suite la borne d'elle-même (1 000 valeurs au plus).
- Les règles de la suite tiennent : première source, alias obligatoire, bornes et pas constants pour la requête, jamais nuls. Les bornes lisent les paramètres, pas la ligne externe (`generate_series(0, s.n)` est une E0407) : une valeur de la ligne se compare à `g.value` dans le `where`.
- Le `where` lit la ligne externe, les paramètres, `g.value` et des `exists (...)`. Une table jointe à la suite reste atteinte par une égalité (E0401 sinon).
- À l'exécution, la suite est produite une fois par ligne externe. Plus de 1 000 valeurs ou un pas nul ou négatif : `overflow` (400), seulement si la ligne externe existe.
- Gabarits : `{{#each page.slots as s}}{{s.starts_at}}{{/each}}`, comme tout `array`.

### Taille de page choisie par l'appelant : `page n max m`

```sql
view staff_bookings(staff_id id) as
  select b.id, b.start from bookings b
  where b.staff_id = :staff_id
  order by b.start, b.id page 50 max 100;

page "/staff/{staff_id}" (staff_id id, cursor text = null, limit int = null)
  load bookings = staff_bookings(staff_id => :staff_id, cursor => :cursor, limit => :limit)
  render "staff.html";
```

- Forme : `page n max m`, avec n ≤ m ≤ 1000, ou la borne de `[server] max_view_rows` (E0402 sinon). `max` ne suit que `page n` ; après `limit n`, c'est une E0101. Sans `max`, rien ne change : la taille est fixe.
- La vue reçoit un paramètre implicite `limit`, comme elle reçoit `cursor`. Absent : n ; vide : n sur une page (le lien d'un `paginator` le laisse vide), 400 `invalid_param` à l'API (règle du 26 décembre 2026). Sinon un entier de 1 à m, écrit en chiffres seuls.
- API : `?limit=20`. Hors bornes ou mal formé : 400 `{"error": {"code": "invalid_param", "param": "limit", "expected": "an integer from 1 to 100"}}`. Donné deux fois : paramètre inconnu, comme `cursor`. Sur une vue sans `max`, `limit` est un paramètre inconnu (400 `invalid_param`), comme avant.
- Page : elle déclare `limit int = null` et le passe par `limit => :limit` ; `null` vaut n. La source est un paramètre `int` de la page, jamais un littéral (E0212). Hors bornes : la page 400 d'un paramètre mal formé (`invalid_param`). Passer `limit` à une vue sans `max` est une E0212. Un `load` peut omettre `limit`.
- Le curseur est une position dans le tri, indépendante de la taille : il reste valable quand `limit` change d'une page à l'autre.
- **Curseur signé (9 décembre 2026, rapport n° 48).** Le serveur scelle chaque `next_cursor` : `base64url(clé ‖ étiquette)`, l'étiquette étant les 16 premiers octets d'un HMAC-SHA256 (clé tirée du secret du serveur, gardé dans les données) de la vue déclarée, de la clé de tri (vide pour l'ordre écrit), des arguments de la vue et de la position. Un curseur forgé, tronqué, ou repris pour une autre vue, un autre tri ou d'autres arguments (filtres, `session.user_id` passé en argument) rend 400 `invalid_cursor`, après la règle d'accès et avant toute lecture : la position d'un curseur est toujours la dernière ligne montrée à qui l'a reçu. `limit` n'est pas couvert. Le curseur grandit de 22 caractères (43 pour une clé de 16 octets) ; le sceller ou l'ouvrir coûte environ 1,5 µs. Un curseur survit au redémarrage du serveur, pas à la perte de son secret.
- Lexique : `limit` reste un mot réservé, admis comme nom de paramètre comme les autres mots réservés (« Suites du premier jet de Réservations »). Une vue `page n max m` ne peut pas le déclarer elle-même (E0207) : elle le reçoit implicitement.
- `lingot explain` écrit `Limit 50 per page, at most 100 (`limit`), cursor on the index key` et borne les lignes lues par la plus grande page. Sans `max`, la ligne est inchangée.
- Coût : aucun pour une vue sans `max` (la taille reste lue dans le plan).

### Sauter à la page N : `page n numbered k` (issue #4, 23 décembre 2026)

Une liste filtrée se lit par curseur, donc page après page. Atlas devait servir `/cities?q=…&page=N` tapé à la main. Sans `OFFSET`, l'agent précalculait des positions à l'import, et elles ne valaient que sans filtre.

```sql
view cities(q text = null) as
  select c.id, c.name from cities c
  where :q is null or c.name contains :q
  order by c.id page 20 numbered 50 scan (cities);

page "/cities" (q text = null, page int = 1, cursor text = null)
  load cities = cities(q => :q, page => :page, cursor => :cursor)
  render "cities.html";
```

- **Forme.** `numbered k` suit `page n [max m]`, avant `sort (...)` et `scan (...)`. Ailleurs, c'est une E0101 avec sa place. k vaut au moins 1, et k × la plus grande taille de page (m, sinon n) vaut au plus `[server] max_rows_read` (200 000 par défaut), jamais moins de 100 000 (E0402, avec la borne de k pour cette taille). C'est un budget : le relever relève la borne (26 décembre 2026, suite de #3).
- **Le paramètre.** La vue reçoit le paramètre implicite `page int = 1`, rangé après ses paramètres déclarés. Elle ne le déclare pas, et ne le lit que dans un `check` (`check :page <= 20 else 'too_far'`), jamais dans sa requête (E0207) : le curseur est scellé sans le numéro. API : `?page=N`. Page : un paramètre de requête nommé `page`, de type `int`, avec un défaut non nul (`page int = 1`), passé par `page => :page` (E0212 sinon : ni littéral, ni segment de chemin, ni autre nom, que le composant ne saurait retirer de ses liens). Un `download` ne prend pas de numéro (E0212). Dans un `load … or`, chaque vue a le même `numbered k` et reçoit `page`, ou aucune (E0607).
- **La lecture.** La page N saute les (N − 1) × taille lignes qui passent les conditions, puis rend la page. Ces lignes sont lues sans être projetées. Au-delà des lignes, la page est vide. N < 1, ou N > 1 avec un curseur, donne 400 `invalid_param`, avec `"param": "page"` et l'attendu sur l'API. N > k rend une page vide (200, sans curseur) si la liste finit avant la page k + 1, ce qu'une lecture d'une ligne après les k pages établit (le coût de la page k) ; sinon 400 `invalid_param` (26 décembre 2026). Dans une page, un paramètre `page int = 1 else 'bad_page'` prend son défaut pour N < 1, et la page est rendue avec `request.error` ; de même `sort text = null else 'bad_sort'` pour un tri inconnu (seul `text` admis avec `else`, E0510) (26 décembre 2026). `lingot.read` retire `page` quand il envoie un curseur.
- **Curseurs.** La page N rend `next_cursor` et, en page, `prev_cursor`. Le curseur ne dépend pas du numéro, si bien que « suivant » se suit sans répéter `page`. Les liens du composant `paginator` retirent `page`, et « première » s'affiche dès que N > 1.
- **Coût.** `lingot explain` l'écrit d'avance : `Page number 1 to 50 (`page`): page N passes over the (N − 1) × 20 matching rows before it, at most 980 matching rows; under a filter, the rows read to find them also count against the read budget`. Sous un filtre rare, une page admise peut donc dépasser `max_rows_read` et répondre `too_costly`. Une vue sans `numbered` ne change pas.
- **Numéros voisins** (30 décembre 2026, #44, retour du site zockerfux). `x.next_page` et `x.prev_page` sont des `int` : le numéro suivant, nul sans page suivante (pas de `next_cursor`, ou k atteint), et le numéro précédent, nul en page 1. Ils servent à un lien écrit à la main, à adresse stable et indexable : `{{#if x.next_page}}<a rel="next" href="/neu/?page={{x.next_page}}">…</a>{{/if}}`. Le lien du `paginator` suit par curseur, et un curseur n'a pas sa place dans le `canonical`. Sur une liste qui n'est pas `numbered`, **E0505**, dont la correction donne la vue à écrire.
- **Hors v0.** Ni total de lignes ni nombre de pages : une vue `returns one` de `count(*)` les donne, au prix d'une lecture de toutes les lignes qui passent le filtre.

### Tri choisi par l'appelant : `sort (...)` (9 décembre 2026)

```sql
view countries_list(q text = null) as
  select c.id, c.name, c.code, c.region from countries c
  where (:q is null or contains(lower(c.name), lower(:q)))
  order by c.name, c.id
  page 10 max 50 sort (name, code, region)
  scan (countries);

page "/countries" (q text = null, sort text = null, cursor text = null, limit int = null)
  load countries = countries_list(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render "countries.html";
```

- Forme : `sort (c1, c2...)` après `page n [max m]` ou `limit n`, avant `scan (...)` ; ensuite ni `page`, ni `limit`, ni un second `sort` (E0101). Chaque nom est une colonne de la projection (son alias). Clés admises : `c` (croissant) et `-c` (décroissant). La vue reçoit un paramètre implicite `sort`, comme `cursor` et `limit` ; elle ne peut pas le déclarer (E0207).
- **Aucune requête faite de la donnée.** Chaque clé est compilée à la vérification en un plan à elle ; la requête choisit un plan par son nom, jamais une colonne ni un ordre. Une clé inconnue, vide de sens (`--name`, `name desc`, `id`) : 400 `invalid_param` (`"expected": "one of name, -name, code, ..."`), la page 400 d'un paramètre mal formé. Vide ou absente : l'ordre écrit de la vue.
- Vue `page n` : chaque clé est une colonne de la première table, autre que `id` ; le plan trie par `c` dans le sens demandé, puis par `id` croissant dans les deux sens (issue #9, 21 décembre 2026 : avant, `-c` inversait aussi l'identifiant). Exception : la clé que sert l'ordre écrit de la vue (sa première colonne, dans son sens) suit cet ordre tel quel, départage compris. L'ordre par défaut et cette clé rendent donc les mêmes lignes, sans index de plus. Un curseur est signé pour les index du programme servi : après une migration qui change un index, un curseur d'avant rend 400 `invalid_cursor`. Il est servi par un index déduit (deux index par colonne, un par sens : un coût d'écriture, d'où 8 colonnes au plus). Le curseur porte la position dans ce tri, et ne vaut que pour lui (400 `invalid_cursor` sinon). Vue `limit n` : toute colonne de la projection (hors sous-requête), puis l'ordre écrit ; le tri se fait en mémoire, borné par le budget de lecture.
- **Refusés (E0410).** `sort` sur une vue `returns one` qui ne projette pas exactement un `array(...)`, une vue de recherche ou géographique ; une colonne absente de la projection (voisine proposée), une sous-requête, deux fois la même colonne, plus de 8 colonnes ; dans une vue `page n`, une colonne d'une autre table ou `id`.
- Page : elle déclare `sort text = null` et le passe par `sort => :sort` (E0212 sinon : `sort =>` ne reçoit que ce paramètre-là, nommé `sort`, de type `text`, `null` par défaut) ; un `load` peut l'omettre. De même, `cursor =>` ne reçoit que le paramètre de page `cursor text = null`, et ni `:sort` ni `:cursor` ne va aussi à un autre paramètre de la vue (E0212, rapport n° 49). Dans un `load a(...) or b(...)`, `sort`, `cursor` et `limit` sont passés à toutes les vues ou à aucune (E0607, rapports n° 48 et 49). Le curseur d'une vue dont la règle ou la requête lit la session est signé sous une clé propre au lecteur : rejoué par un autre, il rend 400 `invalid_cursor`. API : `?sort=-code`, une fois. `download ... as csv` refuse `sort` (E0605) ; les vues d'un `or` déclarent les mêmes clés (E0607).
- **L'ordre d'un `array`** (29 décembre 2026, retours d'Atlas v0.3). Une vue `returns one` qui projette un seul `array(select ...)` prend `sort (...)` après son `where` : les clés nomment des colonnes projetées par l'`array`, prises dans sa première table, autres que `id`. Chaque clé, dans chaque sens, compile une variante de la vue dont l'`array` trie par cette colonne puis par `id` croissant ; la clé que l'ordre écrit sert déjà garde cet ordre. Avec `offset`, chaque variante est servie par un index (déduit). C'est le contrat d'API `{"count", "page", "rows"}` trié par `?sort=` : `expose view api_cities as get "/api/cities";` passe `?sort=-population` comme pour une vue `page n`. Avant, l'agent d'Atlas tenait une table des positions de chaque ville dans chaque tri (4 000 000 de lignes).
- `lingot explain` écrit un plan par clé (`Sort `-code` (parameter `sort=-code`)`) et borne les lignes lues par le plus coûteux.
- Ajouter ou retirer une colonne de `sort (...)` ajoute ou retire ses index déduits : `lingot serve` s'arrête alors sur « rebuild indexes » jusqu'à `lingot migrate`.

### Conditions d'entrée d'une vue : `check`

Une vue ne savait que filtrer : un paramètre hors domaine rendait une liste vide ou un 404. Elle peut maintenant répondre par un code, comme une action.

```sql
view free_slots(staff_id id, day date) as
  check :day between today() and today() + 60 else 'day_out_of_range'
  check exists (select 1 from staff s where s.id = :staff_id) else 'unknown_staff' status 404
  select b.id, b.start from bookings b
  where b.staff_id = :staff_id and b.day = :day
  order by b.start, b.id limit 50;
```

- Forme : zéro à huit `check <cond> else '<code>' [status n]` entre `as` et `select`, **sans** `;` entre eux (un `;` est une E0101 ; plus de huit, une E0221). Même grammaire et mêmes statuts que dans une action : 400 par défaut, ou `status` 403, 404, 409, 422.
- Code : minuscules, chiffres et `_`, non vide, comme dans une action (E0221 sinon). Un code n'a qu'un statut par vue (E0221), comme un code d'action n'en a qu'un par action (E0216).
- Condition : un `bool` qui lit les paramètres, `session.user_id`, `now()`, `today()`, des prédicats et des `exists (...)` bornés comme partout (E0401). Ni colonne de la vue (E0201), ni agrégat (E0214), ni `generate_series` (E0407). Dans une vue `operator`, un `exists` suit les règles de cette unité.
- Exécution : la règle d'accès d'abord (un appelant refusé reçoit 401 ou 403, jamais le code d'un `check`), puis les `check` dans l'ordre de la source, puis le curseur et la requête. Une condition qui ne vaut pas `true` échoue, `null` compris : pour un paramètre optionnel, écrire `:n is null or :n > 0`. Un calcul fautif dans la condition garde son code (`overflow`, `division_by_zero`).
- API : `{"error": {"code": "<code>"}}` avec le statut du `check`.
- Page (`load`) et `download` : la page d'erreur du statut, le code dans `data-lingot-reason` et dans l'en-tête `X-Lingot-Error`, comme un paramètre mal formé pour 400. Pas de nouveau gabarit.
- Toute vue (`returns one`, `page`, `limit`) ; un prédicat n'a pas de `check` (E0101).
- `lingot explain` écrit une ligne par condition, après la règle : `Check <condition> else '<code>' status <n>`, puis le plan de ses `exists`.
- Coût : une vue sans `check` parcourt une liste vide.

### Réponse d'une action exposée par une vue : `returns`

Une action rend des valeurs plates (`return :id as id`). Pour répondre par la ressource créée, telle que `GET` la rend, l'`expose` nomme une vue.

```sql
expose action create_booking as post "/api/bookings" status 201 returns booking(id => id);
```

- Forme : `expose action <nom> as <méthode> "<chemin>" [status n] returns <vue>(<param> => <nom>, ...);`. `status` précède `returns` (E0101 sinon).
- Vue : déclarée (E0211), `returns one`, sans colonne `file` (E0606).
- Arguments : toujours nommés. La valeur est un **nom nu**, celui d'une valeur du `return` de l'action ou d'un paramètre de l'action. Ni `:param`, ni littéral, ni `session.user_id` (E0101). Un nom qui désigne à la fois une valeur rendue et un paramètre est ambigu (E0606) : renomme la valeur rendue. Un nom inconnu, un paramètre de vue inconnu, un paramètre sans défaut de la vue laissé sans argument : E0606. Le même argument deux fois : E0207. Un paramètre optionnel de la vue omis prend son défaut.
- Types : ceux d'un `load` (E0205). Un paramètre de l'action qui peut être `null` ne va pas à un paramètre obligatoire de la vue. Un paramètre `file` ou un mot de passe (paramètre passé à `auth_*`) ne se passe jamais (E0606).
- Seulement sur `expose action`, pour une action déclarée : `expose view ... returns` et une action intégrée (`clock_set`, `clock_read`) sont refusés (E0606).
- `operator` : une action `operator` ne répond que par une vue `operator`, lue comme l'opérateur ; une action qui ne l'est pas ne nomme pas une vue `operator` (E0306 dans les deux sens).
- Exécution : l'action s'exécute comme sans `returns`. Puis la vue est lue **dans la transaction de l'action, juste après elle**, avec l'identité de l'appelant (le même jeton) : sa règle, ses `check`, puis sa requête. La réponse montre donc exactement l'état que l'action laisse, même sous concurrence (règle du 26 décembre 2026 ; avant, une nouvelle lecture après la validation pouvait montrer l'écriture d'un autre appelant, et deux modifications simultanées rendaient le même numéro de version). L'action est validée ensuite, que la vue réponde ou non. La réponse porte le statut de l'`expose` (200, ou `status n`) et l'objet de la vue, octet pour octet celui de `GET` sur cette vue, alias pointés et `array` compris.
- **Si la vue ne répond pas, l'action a quand même eu lieu.** La réponse porte alors l'erreur de la vue : 401 `unauthenticated` ou 403 `forbidden` (règle), le code et le statut d'un `check`, 404 `not_found` (aucune ligne, ou une valeur rendue `null` pour un paramètre obligatoire de la vue). Un client qui reçoit une telle erreur ne doit pas rejouer l'appel sans vérifier. Pour l'éviter, donne à la vue une règle que l'appelant de l'action satisfait toujours, et un filtre que la ligne écrite satisfait.
- Si l'action échoue (paramètre, règle, `check`, contrainte), sa propre erreur répond ; la vue n'est pas lue et rien n'est écrit.
- Un formulaire `lingot-action` ignore `returns` : il suit `lingot-then` ou `redirect`.
- Coût : sans `returns`, la réponse d'une action exposée ne change pas d'un octet et son chemin d'exécution non plus. Avec, les paramètres de l'action sont copiés une fois et une lecture s'ajoute.

### Codes d'erreur du contrat : `[api.errors]`

Un contrat d'API fixe parfois d'autres noms que ceux de Lingot (`unauthorized` pour `unauthenticated`). `lingot.toml` les renomme :

```toml
[api.errors]
invalid_param = "invalid"
invalid_cursor = "invalid"
unauthenticated = "unauthorized"
```

- Forme : la section `[api.errors]`, une ligne `code_du_serveur = "nouveau_nom"` par code. C'est la seule forme : l'analyseur de `lingot.toml` ne lit pas de table en ligne (`[api]` suivi de `errors = { ... }` est une E0130).
- Clés : les codes que le serveur produit lui-même dans les réponses JSON des routes `expose`, et eux seuls : `bad_path`, `bad_query`, `body_too_large`, `division_by_zero`, `forbidden`, `foreign_key_violation`, `internal`, `invalid_cursor`, `invalid_json`, `invalid_param`, `invalid_redirect`, `method_not_allowed`, `no_browser`, `not_found`, `overflow`, `password_too_short`, `timeout`, `too_costly`, `unauthenticated`, `unique_violation`, `unsupported_media_type`. Toute autre clé est une E0130 dont le `fix` donne cette liste ; une clé écrite deux fois aussi.
- Valeur : `[a-z][a-z0-9_]{0,39}`, entre guillemets (E0130 sinon). Deux codes peuvent prendre le même nom.
- Portée : le champ `code` du corps JSON des routes `expose` (sous `/api/`, et les routes d'une unité `operator` où qu'elles soient), plus les réponses JSON 404 et 405 d'un chemin sous `/api/` sans route. Le statut ne change pas ; les champs `param` et `expected` restent.
- L'en-tête `X-Lingot-Error` et le journal gardent le **code d'origine** : ils servent à l'exploitation, pas au contrat.
- Le code d'un `check` (action ou vue) ne se renomme jamais, même s'il porte le nom d'un code du serveur : l'auteur l'écrit dans la source. Conséquence : dans une action ou une vue dont un `check` porte un tel nom (`not_found`), ce code sort tel quel, que le `check` ou Lingot l'ait produit (le code appartient à l'unité, comme son statut).
- Non concernés : les pages HTML et leurs pages d'erreur, `request.error` des formulaires, `/_lingot/`.
- Coût : sans la section, un test de longueur sur le chemin d'erreur ; avec, une recherche sur vingt entrées au plus, sur le chemin d'erreur seulement.

## 6. Commandes

| Commande | Effet |
|---|---|
| `lingot check <app> [--json]` | Vérifie toute la source |
| `lingot explain <app> <vue> [--json]` | Plan, index utilisés, lignes lues au pire |
| `lingot access <app> [--json]` | Rapport de relecture : pour chaque vue et action, sa règle, les tables qu'elle lit ou écrit, ses parcours (`operator` ou déclarés par `scan`), ses dérogations, ce qui lie ses lignes à l'appelant et ses routes ; puis les prédicats, toutes les routes et les réglages de sécurité changés (voir ci-dessous) |
| `lingot dev <app> [--host=<adresse>] [--port <n>]` | Sert l'application et recharge à chaque changement ; écoute `127.0.0.1` seulement, sauf `--host=<IPv4>` (rapport n° 62) ; `--port` comme `serve` |
| `lingot serve <app> [--takeover] [--port <n>]` | Sert l'application en mode production ; `--takeover` : prend la main sans coupure (section « Production : TLS natif, mise à jour sans coupure ») ; `--port 8081` (ou `--port=8081`, 15 décembre 2026) écoute sur ce port à la place de `[server] port`, pour ce lancement et celui qui prend sa suite, sans copier l'application |
| `lingot import <app> --dir <dossier>` | Charge un fichier CSV par table, et les fichiers téléversés que nomment ses colonnes `file` (sous `files/`) ; dit combien de mots de passe il a hachés, à quel coût et en combien de temps (`[auth] import_password_cost`) |
| `lingot export <app> <dossier>` | Écrit les lignes de la base dans le format de `import`, sans aucun secret (voir « Export des données ») |
| `lingot backup <app> <fichier>`, `lingot restore <app> <fichier>`, `lingot verify-backup <fichier>` | Sauvegarde à chaud, restauration, contrôle (voir « Sauvegarde et restauration ») |
| `lingot monitor <app> [--json]`, `lingot logs <app> [--follow] [filtres]` | Mesures du serveur en marche et adresse du tableau de bord ; journal consultable (voir « Supervision de production ») |

### `lingot access` : le rapport de relecture

Le rapport suffit à relire la sécurité d'une application sans ouvrir toute la source. Il a quatre parties, dans cet ordre.

**1. Une entrée par vue et par action.** Aux lignes `policy`, `reads`, `writes`, `scans`, `auth`, `unscoped` et `or` s'ajoutent :

- `scope` (vues) : ce qui, dans la requête, lie les lignes rendues à l'appelant. Quatre cas, du plus sûr au moins sûr :

| Texte | `kind` en JSON | Sens |
|---|---|---|
| `scope: notes.owner = session.user_id (and their rows in: attachments)` | `user` | Chaque table dont la vue rend des données (requête, `array(select ...)`, sous-requête scalaire) est bornée par sa colonne de compte (clé étrangère vers `auth_user`, ou `auth_user.id`) comparée à `session.user_id`, ou est l'enfant direct d'une table bornée (sa clé étrangère désigne la ligne bornée) **et ne porte pas elle-même de colonne de compte**, ou lui est liée par deux colonnes de compte égales. L'enfant est nommé avec sa colonne : `tickets (by reviewer)` |
| `scope: ...; by reference from those rows, not bounded: services` | `references` | De plus, des lignes sont lues par la référence d'une ligne bornée (son parent). Elles ne sont pas bornées : celui qui écrit la ligne choisit ce parent. La colonne suivie est nommée. Si la table lue porte une colonne de compte, le genre est `partial` (`has its own owner`) |
| `scope: PARTIAL: ...; NOT bounded by user: items` | `partial` | Une table dont la vue rend des données n'est ni bornée ni référencée : jointure sans clé, deux références au même parent, autres enfants d'un parent, auto-jointure, `array` ou sous-requête libre |
| `scope: not scoped by user in every case: <conditions>` | `conditional` | `session.user_id` figure dans les conditions sans borner aucune table : branche d'un `or`, rôle, `exists`, colonne qui ne porte pas un compte |
| `scope: not scoped by user (all rows the rule admits)` | `none` | La requête ne dépend pas de l'appelant : seule la règle décide |

Le constat ne classe `user` que le cas sûr et décrit le reste ; il préfère un `partial` de trop à un `user` à tort.

Trois limites à connaître pour lire cette ligne (formulées par l'agent testeur après 107 vues rejouées par HTTP, rapport n° 17) :

1. `user` dit « liée à l'appelant par la colonne nommée », pas « appartient à l'appelant ». Lire la colonne : `reviewer_id` rend les lignes des autres dont l'appelant est relecteur, et une table peut avoir plusieurs colonnes de compte.
2. `user` parle des lignes rendues, pas de ce que les conditions lisent ni de qui écrit les lignes. Un `exists` sur une table libre laisse deviner (ligne `filters`). Si une action laisse quiconque rattacher un enfant à ma ligne ou m'inscrire dans une colonne de compte, la vue le montrera : c'est la règle de cette action qu'il faut relire.
3. Tout autre mot n'est pas un verdict. `partial`, `references`, `conditional` et `none` veulent dire « non prouvé par la forme de la requête » : l'appartenance par une table de membres, la table de référence jointe par un paramètre et la clé unique non primaire y tombent alors qu'elles sont saines.
 Lignes qui suivent : `chosen: bookings.id = :id (the rule does not read :id)` quand un paramètre choisit la ligne par une clé, avec ce que la règle n'en lit pas ; `filters: an `exists` reads items` quand une condition lit une table (la présence d'une ligne se devine). En JSON : `scope.children`, `references`, `free`, `filters`, `chosen`, `unruled` ; `guessable` à côté de `scope`. Le rapport texte commence par `review first` : unités `public`, vues ouvertes à tout compte et non bornées, vues lues par un identifiant deviné (`guessable`), bornes partielles ou conditionnelles, paramètre que la règle ne lit pas, écritures `unscoped`, `scan` déclarés, réglages écartés.

  Le rapport n'affirme `user` ou `exists` que si la forme de la requête compilée le prouve ; dans le doute il dit `conditional`. Une vue `where b.id = :id` sous la règle `can_see_booking(:id)` est `none` : c'est la règle qui cloisonne, et son prédicat est déplié plus bas.

- `guessable` (vues sous `authenticated`, 8 décembre 2026) : un **paramètre identifiant** ouvre à tout compte connecté les lignes d'un conteneur qui n'est pas le sien, pourvu qu'il en devine l'identifiant. Un paramètre `:p` est identifiant quand il est comparé par égalité (terme de premier niveau du `where` ou d'un `join ... on`, accès par index, recherche bornée par `matches` comprise) à la colonne `id` d'une table ou à une colonne `references`, dans une requête dont la vue rend des données (requête, `array(select ...)`, sous-requête scalaire). La règle `authenticated` ne lit aucun paramètre : rien ne le contrôle. N'est pas signalé : une ligne bornée par `session.user_id` (égalité sur sa colonne de compte, ou enfant direct d'une ligne bornée, au sens de `scope`) ; une vue sous `public`, `operator` ou une règle qui lit `:p` (une règle qui ne le lit pas est déjà sous `unruled`) ; une clé `unique` de texte (`a.handle = :handle`) ; un historique (E0224 exige déjà que la règle contrôle `h.row_id = :p`). Un `exists` du `where` qui teste l'appartenance ne compte pas : c'est la règle qui doit le porter.

  Texte : `guessable: notes.notebook_id = :notebook_id: any signed-in user reads the rows of any `notebooks` whose id they guess`, puis `fix:`. La correction propose une règle qui contrôle `:p` pour la table désignée (la table de la colonne pour `id`, la table référencée sinon) : par sa colonne de compte (`exists (select 1 from notebooks x where x.id = :notebook_id and x.owner = session.user_id)`), par sa table de membres (une table qui porte une colonne vers elle et une colonne de compte, avec un `unique` sur ces deux colonnes : `exists (select 1 from members m where m.notebook_id = :notebook_id and m.user_id = session.user_id)`), par `:p = session.user_id` pour `auth_user` ; ou un prédicat de l'application qui le fait (`can_read(:notebook_id)`). Elle propose aussi `public` quand le contenu est public par lien. Une table sans colonne de compte ni table de membres (un catalogue) est signalée avec un conseil propre : « si c'est un catalogue que tout compte peut lire, c'est voulu ». Appliquée telle quelle, la règle proposée compile et la vue n'est plus signalée.

  JSON : champ `guessable` de l'entrée de la vue, absent sans signalement ; une liste d'objets `{"param": "notebook_id", "column": "notes.notebook_id", "designates": "notebooks", "fix": "..."}`. Ces quatre clés sont stables. Sous `review first` : `views any signed-in user reads by a guessed id (see `guessable`)`.

  Ce n'est pas une erreur de `lingot check` (voir `docs/08-decisions.md`, « Lecture par un identifiant deviné ») : le partage voulu à tout compte connecté (un catalogue, un contenu commun par lien) s'écrit ainsi et n'a pas d'autre forme. C'est un point de relecture : chaque `guessable` est corrigé ou voulu.

- `routes` : par où l'unité s'atteint (`page /bookings`, `api get /api/bookings`, `download get /attachments/{id}`, `response of post /api/bookings`, `form post /_action/cancel`, `schedule every 1 minute`), ou `none`. Une action n'a de route de formulaire que si un gabarit la poste : une action intégrée (`auth_signup`, `auth_login`, `auth_logout`, `auth_create_token`) que rien ne poste figure avec `routes: none`. Le routeur et le rapport partagent ce calcul.

**2. `predicates`** : chaque prédicat, ses paramètres et son corps sur une ligne.

**3. `routes`** : une ligne par porte, « méthode, chemin, origine, cible [règle] ». Origines : `page` (`public` ou `authenticated`, puis chaque `load` et la règle de sa vue), `download`, `image` (`download ... as image`), `csv` (`download ... as csv`, 8 décembre 2026), `form`, `expose` (les vues d'un `or` dans l'ordre, la vue d'un `returns`), `schedule` (sans méthode, la période pour chemin), `static`, `health`.

**4. `settings`** : les réglages de `lingot.toml` qui touchent la sécurité et s'écartent du défaut, avec ce défaut : `[server] max_rows_read`, `[server] max_exec_ms`, `[server] max_action_ms`, `[server] max_export_rows`, `max_exports`, `max_exports_per_client` (section « Exports de documents »), `[server] proxies`, `[auth] login_attempts_per_minute`, `[auth] signups_per_minute`, `[auth] password_min_length`, `[uploads] max_file_bytes`, `[uploads] max_request_bytes`, `[uploads] max_image_input_bytes`, `[operator]` (en-tête et nom de la variable d'environnement, jamais sa valeur).

`--json` rend un tableau. Les entrées de vues et d'actions viennent d'abord, avec leurs clés d'avant (`name`, `kind`, `policy`, `reads`, `writes`, et selon le cas `scans`, `declared_scans`, `auth`, `unscoped`, `or`) et, en plus, `scope` (`{"kind", "by": [...], "where": [...]}`, vues), `routes`, `form` (actions) et `api`. Suivent des éléments d'autres `kind` : `predicate` (`name`, `params`, `body`), `route` (`name`, `via`, `method`, `path`, `policy`, `targets` : `[{"kind", "name", "policy", "role"}]`, `role` valant `load <nom>`, `alternative` ou `response`, absent pour la cible même) et `setting` (`name`, `value`, `default`). Qui ne veut que les vues et les actions filtre sur `kind`.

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
| E04xx | Performance | E0401 parcours complet ; E0402 vue sans `page` ni `limit` ; E0403 tri invalide ou tri paginé non servi par un index ; E0406 `scan (...)` mal placé ou inutile ; E0407 `generate_series` invalide |
| E05xx | Pages | E0501 interpolation interdite ; E0502 URL non littérale ; E0503 champ inconnu ; E0504 paramètre obligatoire sans champ ; chemin de gabarit inconnu |
| E06xx | Exposition | chemin hors de `/api/` ; routes en conflit |
| E10xx | Essais | E1001 déclaration `test` invalide |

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
| E0108 | Fichier statique refusé |
| E0109 | Catalogue de messages invalide (`messages/<code>.toml`) |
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
| E0217 | Appel `auth_*`, `random_token()` ou `random_code(n)` mal placé ou mal formé |
| E0218 | Mot de passe lu hors d'un appel `auth_*` |
| E0219 | Usage invalide d'un `file` |
| E0220 | Alias pointé (`as objet.clé`) invalide |
| E0221 | `check` de vue invalide |
| E0222 | `on delete set null` sur une colonne `not null` |
| E0223 | Usage invalide d'un `json` |
| E0224 | Historique invalide (`with history`, `history(t)`) |
| E0225 | Recherche plein texte invalide (`matches`) |
| E0226 | Recherche géographique invalide (`within`, `inside`) |
| E0227 | Appel de message invalide (`{{t ...}}`) |
| E0228 | Catalogues incohérents ou message inutilisé |
| E0301 | Vue ou action sans règle |
| E0302 | Règle en double |
| E0303 | Règle pour une cible inconnue ou intégrée |
| E0304 | Règle qui ne dépend pas de l'utilisateur |
| E0305 | Écriture non couverte par la règle |
| E0306 | Règle `operator` mal employée |
| E0307 | `limit` d'une règle invalide |
| E0401 | Parcours complet |
| E0402 | Vue sans `page` ni `limit`, ou borne invalide |
| E0403 | Tri invalide, ou tri paginé non servi par un index |
| E0404 | `array(select ...)` ou `(select <agrégat> ...)` invalide |
| E0405 | `returns one` sur une vue qui peut rendre plusieurs lignes |
| E0406 | `scan (...)` mal placé ou inutile |
| E0407 | `generate_series` invalide |
| E0408 | `json_each` invalide |
| E0409 | Table lue par une ingestion `json_each` sans lien avec l'utilisateur |
| E0410 | `sort (...)` invalide : colonne inconnue, en double, d'une autre table ou `id` dans une vue `page n`, plus de 8, vue `returns one` sans un seul `array(...)` |
| E0501 | Interpolation ou balise interdite |
| E0502 | URL non admise |
| E0503 | Champ de formulaire inconnu |
| E0504 | Paramètre obligatoire sans champ |
| E0505 | Chemin de gabarit inconnu ou mal typé |
| E0506 | Gabarit introuvable |
| E0507 | Formulaire invalide |
| E0508 | Page ou route de page invalide |
| E0509 | Fichier statique inconnu ou interpolé |
| E0510 | `else` d'un paramètre invalide |
| E0511 | Déclaration `layout` invalide |
| E0512 | Zone `lingot-live` invalide |
| E0513 | `<img src>` vers un `download` servi en pièce jointe |
| E0515 | Lien de langue invalide ou `<html>` sans `lang="{{request.lang}}"` |
| E0516 | Texte écrit dans un gabarit d'une application à plusieurs langues |
| E0517 | Attribut `ui` invalide : sans `[ui]`, interpolé, composant, option ou élément refusé |
| E0518 | Champ `ui` sans libellé, ou message `ui="error"` mal placé |
| E0519 | Classe hors du sous-ensemble Tailwind 4, interpolée ou `ui-*` écrite (application `[ui]`) |
| E0520 | Page sans `<html lang>`, `<title>` ou `<h1>`, ou `<img>` sans `alt`, `width`, `height` (application `[ui]`) |
| E0521 | Feuille de style ou JavaScript d'une page au-delà de son budget |
| E0522 | Tableau triable ou pagination sans lien avec un chargement de la page : chargement inconnu, colonne que la vue ne trie pas, `sort` ou `cursor` non passés, vue sans `page n` |
| E0523 | `cache` d'une page refusé : page qui dépend du visiteur (session, message d'action, formulaire, zone en direct, langue ou thème tirés d'un cookie), ou durée hors d'une seconde à un jour |
| E0524 | Champ `ui="reference <vue>"` mal relié : vue inconnue, qui ne prend pas un seul `text` lu par `matches`, ne sélectionne pas `id` puis `label` (jamais `null`, rapport n° 58), n'a pas `limit` (50 au plus) ou est `operator` ; paramètre de l'action qui n'est pas un `id` ; action qui ne relit pas la vue pour l'`id` reçu (rapport n° 58) |
| E0525 | `sitemap <vue>` d'une page refusé : sans `[seo] sitemap = true`, page sans paramètre de chemin ou `authenticated`, vue inconnue, à paramètres, non `public` ou qui lit `session.user_id`, colonne d'un paramètre absente ou d'un autre type, `lastmod` ni `date` ni `timestamp` |
| E0540 | `lingot-module="<nom>"` sans fichier `client/<nom>.js` |
| E0541 | Fichier de `client/` refusé : nom qui n'est pas celui d'un module, autre chose qu'un fichier `.js`, pas d'`export default`, plus de 1 Mio, module qu'aucun gabarit ne nomme |
| E0542 | `lingot-data` ne nomme pas un chargement de la page |
| E0543 | `lingot-actions` nomme une action inconnue, intégrée, `operator` ou qui reçoit un fichier |
| E0544 | Hôte de module mal écrit : élément refusé, dans un bloc, nom interpolé, `lingot-data` ou `lingot-actions` sans `lingot-module`, attribut que Lingot pose |
| E0545 | `ui="map"` sans section `[map]` |
| E0546 | Carte mal formée : aucun lieu, coordonnée seule ou hors d'un lien, lieu hors d'une carte, `data-map-view` illisible, carte dans une carte ou dans une zone `lingot-live`, `search` sur une page sans `south`, `west`, `north`, `east` |
| E0547 | Module client qui importe un autre fichier (`import ... from`, `export ... from`) |
| E0548 | Agenda (`ui="scheduler"`) mal formé : autre chose que la boucle de ses événements et leur lien, `data-start` absent ou qui n'est ni un `timestamp` ni une `date`, `data-end` ou `data-category` d'un autre type, jour ou vue qui n'est pas un paramètre de la page du bon type, langue absente ou inconnue |
| E0549 | Graphique (`ui="chart"`) mal formé : autre chose que la boucle de ses points (`<data data-x data-y>` vides), `data-y` qui n'est pas un `int` ou un `decimal`, `data-x` ou `data-series` d'un type qui ne se dessine pas, valeur qui n'est pas une colonne de la ligne de la boucle, `data-series` sur `pie`, `donut`, `sparkline`, `lang` absent sans `[i18n]`, `data-chart-max` hors de 1 à 1 000, vue dont le `limit` (ou le `max` d'une vue paginée) dépasse le nombre de points admis, graphique placé là où un navigateur ne le dessine pas (`<textarea>`, `<select>`, directement dans `<tr>` ou `<ul>`, `<figure>` dans `<p>`, un titre ou `<button>`), `<data data-y>` hors d'un graphique, attribut `data-chart-*` inconnu ou hors d'un graphique. Une option sans objet pour le type (`horizontal` hors `bar`, `stacked` hors `bar` et `area`, `zero` hors `line` et `sparkline`) est une faute d'option : **E0517** |
| E0550 | Module d'extension absent, invalide ou non isolé (section « Fonctions d'extension ») |
| E0551 | Fonction d'extension non exportée avec les types déclarés |
| E0552 | Déclaration `extern function` invalide |
| E0553 | Appel d'une fonction d'extension mal placé ou mal typé |
| E0554 | Module d'extension changé depuis `lingot check` : son empreinte n'est pas celle de `ext/modules.lock` (`lingot serve` seulement) |
| E0601 | Chemin d'API hors de `/api/` ou mal formé |
| E0602 | Routes en conflit |
| E0603 | Exposition invalide |
| E0604 | Planification (`schedule`) invalide |
| E0605 | `download` invalide |
| E0606 | `returns` invalide sur un `expose` |
| E0607 | `or` entre vues invalide |
| E0608 | `rows only` sans liste simple |
| E0701 | Déclaration `migrate` invalide |
| E0801 | Déclaration `effect` invalide |
| E0802 | `perform` invalide |
| E0803 | `secret(...)` hors d'un en-tête d'effet |
| E0901 | `in batches` mal placé |
| E0902 | Instruction qui ne peut pas s'exécuter `in batches` |
| E0903 | `update ... in batches` déplace les lignes qu'il parcourt |
| E0904 | `insert ... in batches` sans `on conflict do nothing` |
| E1001 | Déclaration `test` invalide (section « Essais déclarés : `lingot test` ») |

Règles d'accès vérifiées en plus de la présence d'une règle :

- E0304 : une règle écrite comme expression dépend de `session.user_id`, directement, par un prédicat ou par `exists (...)`. `policy v: :a = :a;` est refusée.
- E0409 : dans une action qui n'est pas `operator`, chaque table lue par une ingestion `json_each` est à l'utilisateur par elle-même (section « Une ingestion ne touche que les lignes de l'utilisateur », 7 décembre 2026, après le rapport n° 32).
- E0305 : dans une action qui n'est pas `operator`, chaque `update`, chaque `delete`, chaque mise à jour sur conflit (`on conflict (k) do update`) et chaque `auth_set_password` vise une ligne que la règle contrôle, ou une table nommée par `unscoped (...)`. La règle complète est la section « Contrôle des écritures (6 décembre 2026) ». Une valeur lue par `let ... = select`, calculée par `let nom = <expr>` ou rendue par `auth_login` ne désigne rien. Une dérogation `unscoped` inutile, ou posée sur une vue ou une unité `operator`, est refusée par le même code.

## 8. Hors v0

Ces éléments sont refusés par E0110 ou n'existent pas : durées en mois ou en années, `interval` comme type de colonne ou de paramètre, `union`, `with`, fonctions de fenêtrage, `having`, `distinct`, sous-requêtes autres que `exists`, `array` et l'agrégat par ligne, jointures non équi, nombres flottants, fichiers hors de la section « Fichiers téléversés », tâches planifiées autres que `schedule` (section « L'opérateur »), JavaScript côté navigateur, TLS intégré, sous-ensemble TypeScript pour les actions.

## Budget de lecture (6 décembre 2026)

Les règles de compilation (chaque table atteinte par une égalité, `scan` déclaré) disent *comment* une requête lit, pas *combien*. Une jointure sur une colonne peu sélective, un parcours déclaré suivi d'un filtre rare, un agrégat sur une grande plage restent des lectures longues. À l'exécution, chaque vue et chaque action a donc un budget : au-delà de `max_rows_read` lignes lues (200 000 par défaut, de 1 000 à 100 000 000, section `[server]` de `lingot.toml`), elle s'arrête avec le code `too_costly` (400) ; une action est annulée. Les unités `operator` n'ont pas de budget. Un tri en mémoire borné par `limit` ne garde que les `limit` meilleures lignes vues. Le budget est observable : une vue paginée dont le filtre d'accès n'est pas servi par l'index du tri lit les lignes cachées jusqu'à la ligne visible suivante, et un appelant qui écrit dans la table (lignes à lui, de valeur de tri choisie) apprend, par `too_costly` ou par le contenu des pages, combien de lignes cachées séparent deux valeurs (rapport n° 49). Pour une table dont les lignes ne sont pas toutes visibles de tous, servez le filtre d'accès par l'index (une égalité sur `session.user_id` ou sur la colonne qui partage) plutôt qu'un `or` parcouru.

**Temps (issue #1, 19 décembre 2026).** Une application relève `max_rows_read` pour ses grandes tables ; le nombre de lignes ne borne alors plus la durée. Une requête HTTP a donc aussi un budget de calcul : `max_exec_ms` millisecondes de **processeur** (10 000 par défaut, de 100 à 600 000), partagées par ses vues, ses règles, son action (dans le fil d'écriture), l'ouverture de son flux direct et ses lectures `through`. Du temps de processeur, pas du temps écoulé : une machine chargée, ou un attaquant qui la charge, n'use pas le budget des autres requêtes. Le compte part de la première ligne lue et se contrôle toutes les 1 024 lignes ; épuisé, la vue ou l'action s'arrête au contrôle suivant, avec le même code `too_costly` (400) ; une action est annulée, rien n'est écrit. Une action a de plus son propre plafond dans le fil d'écriture, `max_action_ms` (1 000 par défaut) : toutes les écritures de l'application l'attendent. Un client qui part annule sa lecture, qui s'arrête au contrôle suivant. Exceptions : les unités `operator`, l'import, les lots et les travaux n'ont pas de budget ; un export CSV en flux (`download ... as csv`) tourne hors du serveur, borné par `max_export_rows` ; un appel d'extension est borné par son carburant (`view_fuel`, `fuel`), le budget n'est relu qu'entre deux lignes.

**Requêtes lentes.** Une requête qui a pris plus de 10 ms de processeur fait passer sa route, pendant cinq minutes, par une voie à part, si c'est une lecture (page, téléchargement, route `expose` d'une vue, recherche d'un champ `ui="reference"`) : ses requêtes sont servies par des fils dédiés, de priorité basse (`nice` 10), 64 à la fois, 16 au plus par client (une adresse IPv4, un /64 IPv6) ; une requête attend sa part et sa place au plus 2 s sans occuper le serveur, puis reçoit 503 `busy` (`Retry-After: 1`). Le système sert d'abord les fils du serveur : les autres routes gardent leur latence, et les requêtes rapides d'une route marquée ne font pas la queue derrière les lentes. Sur Atlas, seize recherches de plusieurs secondes en parallèle laissent la page d'accueil à 1,6 ms de médiane (1,5 s avant) et `/cities?page=2` sous 15 ms. Une action n'y passe pas (elle s'exécute dans le fil d'écriture), ni le corps d'un envoi ; l'ouverture d'un flux direct, qui juge sa page, se compte à la route de cette page et passe par la voie quand cette route est marquée (mêmes parts, même annulation). La voie a 64 places et 16 par client : quatre clients peuvent la remplir, les autres attendent 2 s puis reçoivent 503 ; les routes non marquées ne sont pas touchées. Une lecture arrêtée parce que le client est parti est notée `cancelled` au journal. Le fil d'écriture reste unique et sans part par client : N actions longues d'un même client font attendre les écritures jusqu'à N × `max_action_ms` (issue #28). Limite : des requêtes lentes simultanées sur une route pas encore marquée passent toutes dans les fils du serveur. Rien à déclarer.

**Résultats repris (issue #27, 21 décembre 2026).** Une lecture de vue (page ou route `expose`) qui a pris au moins 1 ms et n'a lu ni `now()`, ni `today()`, ni une extension garde son résultat. Le même appel (vue, tri, paramètres, curseur, taille) le reprend tant qu'aucune écriture validée n'a touché une table ou un index qu'elle a lus : jamais un résultat que la base ne donnerait plus. Une vue qui a lu l'appelant (`session.user_id`, une règle autre que `public`) garde un résultat par appelant. Dans `a(...) or b(...)`, avec ou sans `when`, chaque vue garde le sien (31 décembre 2026, #46) ; les règles sont jugées dans l'ordre à chaque appel, un droit retiré vaut dès la requête suivante. Place : un seizième du cache de stockage, de 4 à 64 Mio ; le moins récemment servi sort d'abord. Rien à déclarer, rien à écrire : ni table de comptes, ni cache.

Depuis le 20 décembre 2026 (issue #29), un agrégat sur la dernière table d'une vue (ou d'un agrégat par ligne de sa projection) qui ne lit que des colonnes de largeur fixe (entiers, dates, booléens, énumérations, instants, décimaux, identifiants autres que `id`) lit un **index compté** déduit : une entrée par valeur distincte de ces colonnes, qui pèse son nombre de lignes. `count(t.id) filter (where t.done = false)` par liste ne lit plus une entrée par tâche, mais une par couple (état, échéance) distinct. Le budget compte alors des entrées. `lingot explain` écrit `CountedRange`. Une table tient au plus quatre index comptés, les plus étroits d'abord ; au-delà, `lingot check` le note et l'agrégat lit ses lignes. Deux vues ne partagent un index compté que si elles lisent les mêmes colonnes. `lingot storage <app> verify` recompte ces index, `lingot storage <app> recount` les reconstruit. Une colonne `text` lue, ou `id` lu hors de l'argument d'un `count`, garde le parcours ligne à ligne. Ajouter une telle vue change les index : `lingot migrate`.

## Suites du premier jet de Réservations (6 décembre 2026)

Une application de réservation écrite par un agent avec la seule documentation a buté sur huit manques. Ils sont comblés ici ; rien d'autre ne change, et les applications existantes répondent octet pour octet comme avant.

### Corps vide d'une action exposée

Un `post`, un `put` ou un `delete` dont le corps est vide (zéro octet) est lu comme `{}`, avec ou sans `Content-Type`. Un corps non vide reste du JSON annoncé par `Content-Type: application/json` (415 `unsupported_media_type` sinon) et valide (400 `invalid_json`). Un paramètre obligatoire absent reste un 400 `invalid_param`.

### L'authentification avant la validation

Sur toute route `expose` dont la règle n'est pas `public` (aucune des vues d'un `or`), un appel sans jeton répond 401 `unauthenticated` avant toute validation : chemin, chaîne de requête, `Content-Type`, corps, paramètre inconnu, absent ou mal formé. Un appelant non authentifié n'apprend rien de la forme attendue. La règle elle-même reste jugée après la validation des paramètres, qu'elle lit. Pages et `download` : un visiteur anonyme, sur une page `authenticated` ou dont un `load` n'a aucune vue `public`, est renvoyé à `login_page` là où il aurait reçu un 400.

### Liste de valeurs nues

`array(select <une expression, sans alias> from ...)` rend une liste de valeurs : `["2027-03-02T09:00:00Z", "2027-03-02T09:15:00Z"]`. Avec un alias, même sur une seule colonne, ou avec plusieurs colonnes, le rendu reste une liste d'objets. Gabarit : `{{#each x.slots as s}}{{s}}{{/each}}`. `{{s}}` seul n'est admis que pour une liste de valeurs, `{{s.champ}}` que pour une liste d'objets (E0505). Une colonne nue sans alias (`array(select k.word from ...)`) suit la même règle : c'est une liste de valeurs ; pour des objets, écris `k.word as word`.

### Mots réservés comme noms de paramètres

Un paramètre de vue, d'action, de page, de prédicat ou de `download` peut porter un mot réservé : `(from date = null, to date = null)`, lu par `:from`, passé par `from => :from`. Deux noms restent refusés (E0207) : `cursor` sur une vue `page`, et `limit` sur une vue `page n max m`, qui les reçoivent implicitement. Tables, colonnes, alias, noms de `load` et valeurs d'un `return` gardent leur règle (E0101).

### `else '<code>'` d'un paramètre de page

`page "/slots" (service_id id, day date = null else 'bad_day') ...` : si `day` est mal formé dans la chaîne de requête, il prend sa valeur par défaut, la page est rendue (200) et `request.error` vaut `bad_day`. Le message d'un formulaire (échec d'une action) l'emporte ; de deux paramètres fautifs, le premier déclaré donne son code. Le gabarit le lit comme un échec de formulaire : `{{#if request.error}}...{{/if}}`, `{{#if request.error == 'bad_day'}}`.

- Seulement sur un paramètre de page, avec un défaut, lu dans la chaîne de requête (pas un segment du chemin), d'un autre type que `text` (jamais mal formé) ; le code a la forme de ceux de `check`. Sinon E0510.
- Vaut aussi pour `limit` hors bornes sur une vue `page n max m` : taille par défaut et code.
- Sans `else`, le 400 d'un paramètre mal formé ne change pas.

### Table jointe atteinte par un paramètre

`join services s on s.id = :service_id` est une égalité qui atteint la table jointe (`PointGet` par le paramètre), y compris quand la première table porte `scan (...)` : celle-ci mène, la table jointe est lue une fois par ligne. Dans une vue `page`, la première table garde la tête et le tri. E0401 nomme toujours la table que rien ne borne, pas celle qui attendait une autre table.

### Une route, plusieurs vues : `or`

```sql
expose view all_bookings or my_bookings as get "/api/bookings";
page "/bookings" (status status = null)
  load b = all_bookings(status => :status) or my_bookings(status => :status)
  render "bookings.html";
```

Les vues sont essayées dans l'ordre. La première dont la **règle** admet l'appelant répond : ses `check`, ses erreurs et son résultat sont définitifs. Si toutes refusent, le refus de la dernière répond (401, 403). Chaque branche garde son plan : un parcours déclaré pour le personnel, un index pour le client. Contraintes (E0607) :

- deux à quatre vues, chacune une fois ; jamais une vue `operator` ; une vue `public`, qui admet tout le monde, vient en dernier ; pas de `or` après une action ;
- mêmes colonnes projetées : noms, types, objets imbriqués, ordre ;
- même forme : `returns one`, `page n [max m]` ou `limit n` identiques ;
- `expose` : mêmes paramètres (noms, types, défauts, ordre). `load` : chaque appel a ses propres arguments.

**Choisir par un paramètre : `when (...)`** (29 décembre 2026, retours d'Atlas v0.3). Dans une page, chaque vue d'un `load ... or ...` sauf la dernière peut porter une condition sur les paramètres de la page :

```sql
page "/cities" (country text = null, size text = null)
  load cities = country_cities(country => :country) when (:country is not null)
             or big_cities() when (:size in ('big', 'huge'))
             or all_cities()
  render "cities.html";
```

- Une vue dont la condition n'est pas vraie est sautée ; parmi les autres, la première dont la règle admet l'appelant répond, comme sans `when`. Logique à trois valeurs : `:p = 'x'` avec `:p` nul n'est pas vrai, `not` non plus.
- Formes admises : `:p is [not] null`, `:p = <littéral>`, `:p <> <littéral>`, `:p in (<littéraux>)`, `and`, `or`, `not`, parenthèses ; le littéral a le type du paramètre. Les parenthèses de `when (...)` sont exigées : le `or` qui suit est celui du `load`.
- Une vue `public` qui a un `when` peut précéder d'autres vues : elle ne répond qu'à sa condition.
- Un paramètre que le `when` exige non nul au premier niveau (`is not null`, `=`, `in`, sous des `and`) se passe à un paramètre requis de la vue sans E0205.
- Refusés (E0607) : `when` sans `or`, sur la dernière vue (elle répond quand aucune condition ne tient), un paramètre que la page ne déclare pas, un littéral d'un autre type, toute autre forme (`length(:q) > 1`).
- Sur `expose` aussi (30 décembre 2026, #43, retour de Notes v0.4) : `expose view a when (:keyword is not null) or b as get "/api/notes";`. La condition lit les paramètres de la route, communs à ses vues ; mêmes formes et mêmes refus. Une action exposée n'a pas de `when` (E0607).
- Pas de `when` sur `download` : une route par vue, ou une vue dont le `where` porte chaque choix.

Avant, une règle ne pouvant dépendre d'un paramètre seul (E0304), l'agent d'Atlas chargeait toutes les vues, chacune gardée par un filtre sur le paramètre.

Les lectures des règles essayées et de la vue retenue partagent un seul budget. `lingot access` montre le lien (`or: get /api/bookings: all_bookings or my_bookings`, clé JSON `or`) ; `lingot explain` l'écrit en tête du plan de chaque vue (`Or ...`).

### Expression d'agrégats dans une sous-requête scalaire

`(select coalesce((100 * sum(b.duration_min) + 270) / 540, 0) from bookings b where b.staff_id = p.user_id) as occupancy` : la valeur projetée est un agrégat ou une expression d'agrégats (calcul, `coalesce`, `case`, plusieurs agrégats). Une colonne hors agrégat est une E0214. Le reste ne change pas : une seule valeur, une égalité avec la ligne, ni `group by`, ni `order by`, ni `limit`.

### Petits correctifs

- Après `check :x is not null else '...';` dans une action (cette forme exacte, seule ou reliée par `and`), `:x` n'est plus « peut-être nul » pour les instructions suivantes. Ni `or`, ni `not (:x is null)`.
- `let nom = <case ou littéral>` dont toutes les valeurs sont des littéraux d'une même énumération s'écrit dans une colonne de cette énumération et s'y compare. La variable reste un `text` ailleurs.
- Une valeur fautive dans `values (...)` (E0205) n'ajoute plus une E0216 « gives no value for column ».
- `clock_read`, et la réponse de `clock_set` quand l'horloge redevient réelle, rendent l'instant à la seconde entière. `now()` garde ses microsecondes.
- Rappels de bornes : `login_attempts_per_minute` de 1 à 100 000 ; `max_rows_read` de 1 000 à 100 000 000, 200 000 par défaut ; `max_exec_ms` de 100 à 600 000, 10 000 par défaut ; `max_action_ms` de 10 à 600 000, 1 000 par défaut.

### Précisions demandées par ce premier jet

- Un `exists` peut contenir un `exists` ou un `not exists` ; chacun reste borné par une égalité.
- Le `on` d'un `left join` porte, après son égalité, des inégalités et d'autres conditions sur la table jointe (`on b.staff_id = p.user_id and b.start >= :day + interval '0 seconds'`) : elles gardent les lignes sans correspondance, ce qu'un `where` ne ferait pas.
- Les agrégats se combinent par le calcul dans une projection : `(2 * sum(b.total) + count(*)) / (2 * count(*))`.
- Un `timestamp` est rendu `2027-03-02T09:00:00Z` (UTC, `Z`), avec six décimales seulement s'il porte une fraction de seconde ; dans une URL de gabarit, il est encodé (`%3A`).

## Liste sans curseur (6 décembre 2026)

`expose view v as get "/chemin" rows only;` : la réponse est `{"rows": [...]}`, sans `next_cursor`. Seulement pour une vue à `limit` (chacune des vues d'un `or`). Sur une vue `page`, une vue `returns one` ou une action : E0608. Sans `rows only`, rien ne change : une vue à `limit` rend toujours `"next_cursor": null`.

## Suites du second jet de Réservations (6 décembre 2026)

Quatre ajouts, demandés par l'agent qui a réécrit Réservations avec la seule documentation (`docs/08-decisions.md`).

### `function` : une expression nommée

```sql
function euros(c int) as (:c / 100) || ',' || lpad(:c % 100, 2, '0') || ' €';
```

Comme un prédicat, mais de n'importe quel type : le corps ne lit que ses paramètres, il est recopié à chaque appel, sans récursion (E0213). Son type est celui du corps. Un argument peut être un agrégat (`euros(sum(b.price))`). Une fonction et un prédicat partagent leurs noms (E0207). Une fonction n'est une condition que si son corps est un booléen ; `predicate` garde son contrôle (E0205).

### `only(t, caractères)`

Vrai si chaque caractère de `t` figure dans la liste ; `null` si l'un des deux est `null` (un paramètre envoyé vide vaut `null`) ; un texte vide donne vrai ; la comparaison se fait par point de code Unicode. « 3 à 20 caractères parmi `A-Z` et `0-9` » : `length(:code) between 3 and 20 and only(:code, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789')`. Pas d'expression régulière.

`only_alnum(t, autres)` (30 décembre 2026) : vrai si chaque caractère de `t` est une lettre ou un chiffre Unicode (propriétés `Alphabetic` et `Numeric`), ou figure dans `autres`. « Lettres de toute langue, chiffres, `-` et `_` » : `only_alnum(:word, '-_')`. Mêmes règles que `only` pour `null` et le texte vide. Une lettre écrite en forme décomposée (`e` suivi de l'accent combinant U+0301) est refusée : l'accent seul n'est pas une lettre. Les navigateurs envoient la forme composée.

### `layout ... load`

```sql
layout "base.html" load me = who();
```

Ce que le gabarit commun charge pour chaque page qui le nomme. Règles (E0511) : une déclaration par fichier ; la vue est `public`, parce que le gabarit sert tout visiteur ; les arguments sont des littéraux ou `session.user_id`, jamais un paramètre de page ; pas de `or`. Une vue `returns one` sans ligne laisse ses champs à `null` au lieu de répondre 404. Le nom du chargement ne peut pas être repris par un `load` d'une page de ce gabarit (E0207). Ce chargement ne change pas l'accès de la page.

### `now()` à la seconde

`now()` et le défaut `default now()` rendent l'instant tronqué à la seconde, pour qu'un instant écrit se relise tel qu'il est rendu (`2027-03-02T09:00:00Z`). Le type `timestamp` garde les microsecondes : un instant reçu en paramètre ou importé peut porter une fraction.

## Mise à jour en direct : `lingot-live` (6 décembre 2026)

```html
<ul lingot-live>{{#each bookings.rows as b}}<li>{{b.start}}</li>{{/each}}</ul>
```

Un élément qui porte l'attribut nu `lingot-live` est une zone tenue à jour sans rechargement.

- **Serveur.** `GET /_lingot/live` est un flux d'événements (`text/event-stream`) qui émet `data: 1` après chaque validation d'écriture, une fois par seconde au plus, et une ligne de maintien toutes les 25 secondes. Il ne porte aucune donnée et n'exige pas de session. 10 000 flux ouverts au plus, 503 au-delà. `GET /_lingot/live.<empreinte>.js` (et `/_lingot/live.js`) sert le script, identique pour toutes les applications. Ces routes n'existent que si un gabarit de l'application porte `lingot-live`.
- **Page.** Une page rendue qui contient une zone reçoit `<script src="/_lingot/live.<empreinte>.js" defer></script>`, avant `</body>` s'il existe, sinon à la fin. Les autres pages ne reçoivent rien. Le script est immuable, gzip, avec `ETag` ; `/_lingot/live.js` reste servi, revalidé (`no-cache`).
- **Navigateur.** À chaque événement, et à chaque reconnexion du flux, le script relit l'adresse courante (en-tête `X-Lingot-Live: 1`, qui empêche de consommer le message d'une action), puis remplace le contenu de chaque zone, appariée par son rang, si ce contenu a changé. Une zone où un champ a le focus attend. Une relecture par seconde au plus.
- **Accès.** La relecture est une requête ordinaire de la page : mêmes règles, mêmes `load`. Si la page ne répond plus 200 (session expirée, règle refusée), les zones restent en l'état.

Précisions après le rapport n° 19 : le signal ne part que si une action a écrit une ligne (pas pour une connexion, un jeton, une action refusée ou sans effet) ; 64 flux par adresse de client ; `lingot-live` avec une valeur, dans un `{{#if}}`, un `{{#each}}` ou une autre zone est refusé (E0512) ; si la relecture est redirigée, refusée, ou rend un autre nombre de zones, le script recharge la page ; une zone en cours de saisie attend la sortie du champ ; un onglet caché attend d'être affiché.

Limites connues : le signal est global (toute écriture réveille toutes les pages en direct, quelle que soit la table) ; le flux public laisse observer le rythme des écritures du site, à la seconde ; le nombre de zones ne doit pas dépendre des données ; pas de mise à jour hors d'une zone (titre de la page, autre onglet d'un formulaire).

## Migrations de schéma (7 décembre 2026)

La source est la vérité : il n'y a pas de fichier de migration. Lingot enregistre dans la base le modèle de ses tables (`schema:model`) et le compare à la source.

```lingot
migrate drop table drafts;
migrate drop column notes.body;
migrate rename table lists to notebooks;
migrate rename column notes.title to name;
```

- Passe sans déclaration : table nouvelle ; colonne nouvelle, remplie par son défaut (littéral, `now()`, `today()`) ou `null` ; valeur ajoutée en fin d'énumération ; `not null` ou `references` retiré ; index changés.
- Exige une déclaration `migrate` : table ou colonne supprimée ou renommée. `drop` nomme ce que la source n'a plus, `rename` va d'un nom qu'elle n'a plus vers un nom qu'elle déclare ; une déclaration mal formée ou contradictoire est E0701. Une déclaration déjà appliquée est ignorée et peut rester.
- Vérifié sur les lignes, refusé avec un exemple d'identifiant : `not null` ajouté, `references` ajouté, `unique` ajouté.
- Refusé : changement de type ; valeur d'énumération retirée, renommée ou déplacée ; colonne nouvelle `not null` sans défaut utilisable sur une table remplie ; toute déclaration sur `auth_user`.
- `lingot migrate <app> [--dry-run]` applique le plan en une transaction, ou le déroule sans rien garder. `lingot serve` ne migre jamais et refuse en affichant le plan ; `lingot dev` l'applique seul.

Limites : la migration se fait serveur arrêté ; pas d'expression de remplissage ; une base écrite avant cette version doit être servie une fois avec son ancienne source pour que le modèle soit enregistré.

## Effets externes (7 décembre 2026)

```lingot
effect send_mail(to text, subject text) as
  post "https://api.mail.example/v1/messages"
  header "Authorization" = 'Bearer ' || secret('MAIL_KEY')
  json (to => :to, subject => :subject)
  retry 5
  then mail_done(to => :to, status => response.status)
  else mail_failed(to => :to, status => response.status);
```

- Clauses dans cet ordre, chacune au plus une fois sauf `header` : `query (...)`, `header "Nom" = <texte>`, `json (...)`, `retry n` (1 à 20, défaut 5), `then`, `else`. Méthodes : `get`, `post`, `put`, `patch`, `delete` ; pas de corps pour `get` et `delete`. `retry n every interval '30 seconds'` (issue #12) remplace la suite des attentes par une attente constante, de 1 seconde à 2 heures (E0110 hors de ces bornes).
- L'URL est un littéral : `https://`, ou `http://` vers la boucle locale ; `{param}` dans le chemin, encodé. Exception (issue #12, 24 décembre 2026) : `"{origin:NOM}/chemin"` lit l'origine dans `LINGOT_ORIGIN_<NOM>` au démarrage. Elle vaut `https://hôte[:port][/préfixe]`, ou `http://` vers la boucle locale, sans paramètre, requête ni fragment, et une barre finale est retirée. Le chemin reste littéral. `"{origin:NOM}"` sans chemin appelle l'origine telle quelle, sans `/` ajouté : `LINGOT_ORIGIN_MAIL=http://127.0.0.1:8099/mail` appelle `/mail` (30 décembre 2026, Fil v0.1 découpait l'URL dans son `run.sh`) ; `"{origin:NOM}/"` garde sa barre. Absente ou refusée, `lingot serve` ne démarre pas et `lingot dev` prévient ; l'appel échoue alors (`origin … is not set`). L'hôte vient de l'exploitant, jamais d'une donnée. Une valeur de `query` ou de `json` est un paramètre ou un littéral.
- `secret('NOM')` n'existe que dans un `header` d'effet (E0803 ailleurs) ; valeur lue dans `LINGOT_SECRET_NOM`.
- `perform effet(p => expr, ...);` dans une action inscrit le travail dans sa transaction ; 100 au plus par exécution (`too_many_effects`).
- Livraison : après validation, 8 appels de front (`[effects] concurrency`), 10 secondes par appel (`[effects] timeout_seconds`). 2xx : `then`. 4xx sauf 408 et 429, 3xx : `else` sans reprise. Sinon reprise après 10 s, 1 min, 5 min, 30 min, puis 2 h (ou l'attente de `every`), jusqu'à `retry` tentatives, puis `else`. Au moins une fois ; en-tête `Idempotency-Key`.
- `then` et `else` nomment une action `operator` (mêmes contraintes qu'une action planifiée) ; arguments : paramètres de l'effet, littéraux, `response.status`, `response.body` (65 536 octets au plus). La clôture du travail et l'action sont une seule transaction.
- `GET /_lingot/jobs` (opérateur) : compteurs et cent derniers travaux, sans leurs paramètres.
- Si l'action `then` échoue (un `check`, `too_costly`, une contrainte, `not_json` posé par `check :doc is not null`), la transaction est annulée et le travail passe `failed`, avec une ligne de journal `action <nom> failed: <code>` : `else` n'est pas appelé et rien n'est repris. L'échec est celui de l'action, pas de l'appel (ajout du 7 décembre 2026, rapport n° 30).

## Trois ajouts tirés du réseau social d'essai (7 décembre 2026)

### Table jointe fixée à une ligne par une clé unique

La table qui mène une requête (tri servi par l'index, `page`, curseur) est la première qui peut rendre plusieurs lignes. Les tables lues avant elle rendent chacune une ligne au plus (`id`, ou égalités sur toutes les colonnes d'un `unique`, avec des paramètres, des littéraux ou `session.user_id`) et sont lues une fois ; leur valeur de jointure vaut une égalité connue sur la table menante.

```lingot
view user_posts(handle text) as
  select p.id, p.body, p.created_at
  from posts p join profiles a on a.user_id = p.author_id
  where a.handle = :handle
  order by p.created_at desc, p.id
  page 20;
```

Ligne unique absente : liste vide. Restent refusés : colonne non unique ou partie d'une contrainte (E0403), jointure à gauche en tête. E0403 nomme la table réellement parcourue.

### `on delete set null`

`references t(id) on delete set null` : à la suppression de la ligne référencée, la colonne des lignes enfants passe à `null`, index compris ; rien ne se propage au-delà. La colonne doit accepter `null` (E0222). Changer de comportement (`cascade`, `set null`, refus) ne réécrit aucune ligne.

### `starts_with(t, p)`

Vrai si `t` commence par `p`, octet pour octet ; `null` si l'un est `null` ; vrai pour tout texte non nul si `p` est vide. Dans un `where`, sur une colonne, c'est un intervalle sur cette colonne : même plan et mêmes index qu'une paire d'inégalités, et comme elles il ne borne pas la table à lui seul.

Un paramètre texte envoyé vide vaut `null` : `starts_with(x.w, :q)` ne rend alors aucune ligne. Pour « champ vide = toute la liste » : `starts_with(x.w, coalesce(:q, ''))`.

**Filtre facultatif servi par un index (28 décembre 2026).** Un terme `(:p is null or x.col = :p)` au premier niveau du `where` (sous des `and`), où `x` est la première table de la vue, est servi par un index quand `:p` est donné. Lingot compile pour lui une variante de la vue où le terme devient `x.col = :p` : la table est alors atteinte par cette égalité, et l'index déduit (`col`, puis les colonnes de l'ordre) sert la page, son curseur et la page précédente. `:p` absent ou nul, la vue suit son plan écrit (parcours déclaré par `scan (...)`, ou intervalle d'une autre égalité). Les lignes rendues, leur ordre et les curseurs sont les mêmes dans les deux cas ; seule la lecture change.

- Deux termes au plus par vue (les deux premiers de la source). Le premier paramètre donné choisit sa variante ; l'autre terme filtre l'intervalle lu. Aucune combinaison : chaque variante coûte un index tenu à chaque écriture de la table.
- Une vue à `sort (...)` a ses variantes pour chaque tri : un index par terme, par colonne et par sens.
- Une variante qui ne lit pas mieux que le plan écrit (même nombre d'égalités sur l'index), ou qui ne compile pas, n'existe pas ; aucune erreur.
- Ni vue `returns one`, ni vue groupée, ni vue menée par une suite.
- `lingot explain` écrit le plan de chaque variante sous la vue (`When `:country` is not null (optional filter served by an index)`) et liste ses index. Ajouter un tel terme à une application déjà remplie change le schéma : `lingot migrate` construit les index.

**Préfixe dans l'ordre d'un autre index (issue #32, 26 décembre 2026).** Quand la vue est triée par d'autres colonnes de la table parcourue (`where starts_with(c.name_lower, :q) order by c.population desc, c.id limit 10 scan (cities)`), le plan suit l'index du tri et s'arrête à la page ; le `starts_with` y pose une présélection par l'index de sa colonne, déduit lui aussi. Peu de lignes commencent par le préfixe (au plus la borne des trigrammes, `sqrt(lignes × page) / 2` entre 32 et 4 096) : elles sont lues par leur `id` et rangées dans l'ordre du tri. Beaucoup : l'index du tri est lu, filtré, jusqu'à la page. Un préfixe rare ne lit donc jamais toute la table, un préfixe fréquent jamais toutes ses lignes. `lingot explain` écrit `Preselect by prefix`. Une clé `0 - x.n` sur une colonne `int` se lit `x.n desc` (les nuls gardent leur place) : l'index de la colonne sert le tri.

### Bornes d'une suppression

Une suppression entraîne au plus 100 000 lignes dépendantes (supprimées par `cascade` ou détachées par `set null`) ; au-delà : 400 `too_costly`, rien n'est écrit. Les cycles (ligne parente d'elle-même, tables qui se référencent) et les longues chaînes se suppriment normalement. `lingot access` ajoute à une action qui supprime la ligne `on delete: likes (cascade), docs (set null) (rows of any account)` : ces lignes ne sont bornées par aucun compte.

Un curseur de page peut atteindre 64 Kio (il porte la clé de tri de la dernière ligne).

## Écritures par lots : `in batches` (7 décembre 2026)

`in batches` termine un `insert ... select`, un `update` ou un `delete` d'une action (après `on conflict do nothing`).

```lingot
insert into feed (owner_id, post_id)
  select f.follower_id, :post_id from follows f
  where f.followee_id = session.user_id
  on conflict do nothing
  in batches;
```

- Le premier lot (1 000 lignes de la table menante ou 20 ms au plus) s'écrit dans la transaction de l'action ; une ligne refusée y fait échouer l'action. S'il reste des lignes, un travail est inscrit dans cette même transaction, avec le curseur déjà avancé.
- Le travail se poursuit après la validation, par lots de mêmes bornes, chacun dans une transaction du fil d'écriture où ne passent que des lots ; les écritures ordinaires passent entre deux. Le curseur est écrit avec le lot : après un arrêt, le travail reprend, chaque ligne traitée une fois. Un lot sur seize est rendu durable ; après une panne, quinze lots au plus sont refaits.
- Le travail garde par nom les paramètres et les `let` que l'instruction lit, `session.user_id` et l'heure de l'action. Chaque lot lit la base à son heure. La règle d'accès est jugée à l'action, puis **rejugée avant chaque lot** (depuis le rapport n° 35 : voir « Après le rapport n° 35 »).
- Plusieurs instructions `in batches` d'une exécution : dans l'ordre ; dès que l'une laisse un travail, les suivantes s'inscrivent entières. Entre exécutions : à tour de rôle, un lot chacune, plusieurs petits lots dans une même transaction.
- La requête se compile comme une vue `page` (E0902 : `limit`, agrégat, `group by`, `generate_series`, tri en mémoire, jointure multipliant les lignes, table écrite lue par l'`insert`). E0901 : mal placé (`insert ... values`, `let n =`, vue). E0903 : `update` d'une colonne de l'index suivi, après le préfixe d'égalités. E0904 : `insert` vers une table à `unique` sans `on conflict do nothing`.
- Une ligne refusée dans un lot clôt le travail en `failed`, et les suivants de la même exécution ; les lots validés restent. `max_rows_read` vaut par lot.
- 10 000 travaux en attente au plus : l'action échoue avec `batches_backlog`.
- Un travail dont l'instruction a changé (empreinte de l'action, du rang, de la forme compilée, des tables) est clos `failed: no longer declared`. Une nouvelle version de Lingot peut aussi clore des travaux en attente.
- `GET /_lingot/jobs` : section `batches`. `lingot explain <app> <action>` et `lingot access` marquent l'instruction. Travaux clos purgés après 7 jours.

## Arrêt du serveur (7 décembre 2026)

`lingot serve` et `lingot dev` s'arrêtent sur SIGTERM ou SIGINT : plus de nouvelle connexion, les requêtes en cours finissent (10 s au plus, variable `LINGOT_STOP_SECONDS`), la base est fermée, `lingot: stopped`, code 0. Un second signal sort aussitôt (code 1). Après un arrêt brutal, le démarrage vérifie le fichier de données et l'annonce.

**Journal d'écriture (19 décembre 2026).** Une écriture confirmée (réponse rendue) dure : elle est dans `<base>.wal`, à côté du fichier de données, synchronisé sur le disque avant la réponse ; la base la reçoit sans attendre le disque, et un point de reprise l'y rend durable de temps en temps (toutes les 5 s au plus sous écriture, et à l'arrêt). Après un arrêt brutal, le démarrage rejoue le journal et le dit (`lingot: replayed N acknowledged write(s) from the write-ahead log`). Le journal fait partie des données : une copie à froid du dossier emporte les deux fichiers ; `lingot backup`, `export` et `restore` sur une base fermée le rejouent d'abord. Il pèse 1 Mio à sa création et grandit par doublement jusqu'à 16 Mio sous écriture soutenue ; s'il ne peut être créé (volume plein), la base démarre sans lui, chaque écriture synchronisée une à une, et un avertissement le dit. Sous 64 Mio libres à côté de la base, le journal s'efface et chaque écriture redevient durable une à une, environ quatre fois plus lente, pour que la base reste propre et redémarre même sur un volume plein ; un avertissement annonce chaque passage. Un échec d'écriture du disque pendant un point de reprise ferme les écritures jusqu'au redémarrage. Limite : pendant le `fsync` du journal (0,5 à 2 ms sur un disque au repos, jusqu'à 25 ms relevés sur un disque encombré), une lecture d'un autre client peut voir une écriture qu'un arrêt brutal à cet instant effacerait ; son auteur, lui, n'a pas encore reçu de réponse.

### Bornes des écritures par lots (7 décembre 2026, après le rapport n° 23)

- Une instruction `in batches` ne traite que les lignes de sa table menante qui existaient quand elle a commencé : à l'action pour la première qui laisse un travail, à la fin de la précédente pour les suivantes de la même exécution. Les lignes nées ensuite sont lues, comptées dans le budget du lot, et écartées.
- Un travail qui a parcouru plus de deux fois le nombre d'identifiants jamais attribués à sa table menante, plus 1 000, est clos `failed: walked more rows than the table ever held` (deux `update` qui se renvoient les mêmes lignes).
- 100 travaux en attente au plus par compte (`session.user_id` de l'exécution), 10 000 en tout : `batches_backlog`. Les exécutions sans compte (planifiées, opérateur, suites d'effet) ne connaissent que le plafond global.
- Tour de rôle : par compte, puis par exécution dans le compte ; les exécutions sans compte forment un groupe.
- Un `update ... in batches` suit un index qui ne porte, après les colonnes que son `where` fixe ou borne, aucune colonne qu'il modifie ; Lingot en déduit un au besoin. E0903 seulement si le `where` borne une colonne modifiée. Un index né sur une table touchée clôt les travaux en attente.
- Opérateur : `DELETE /_lingot/jobs/batches/{id}` clôt le travail et les suivants de son exécution (`failed: cancelled by the operator`, lots faits gardés), `DELETE /_lingot/jobs/batches?user={id}` (ou `none`) ceux d'un compte ; réponse `{"cancelled": N}`. `GET /_lingot/jobs?state=pending|done|failed&user={id}|none` ; chaque travail porte `user`, la section `batches` porte `accounts`.
- `lingot migrate` (et `--dry-run`) annonce les travaux en attente qu'il clora ; `serve` et `dev` l'écrivent au démarrage et au rechargement.

## Production : TLS natif, mise à jour sans coupure (9 décembre 2026)

Le cas recommandé reste un mandataire TLS devant Lingot (Caddy, un CDN), déclaré par `[server] proxies` : il obtient et renouvelle les certificats. Lingot sait aussi servir HTTPS lui-même, et passer la main à un nouveau binaire ou à une nouvelle source sans perdre de requête.

**TLS natif.** Clés de `[server]` :

| Clé | Défaut | Rôle |
|---|---|---|
| `tls_cert`, `tls_key` | absentes | Chaîne de certificats PEM (celui du site d'abord) et clé privée PEM (PKCS#8, PKCS#1 ou SEC1), chemins entre guillemets relatifs au dossier du processus. Les deux ou aucune. `port` est alors servi en HTTPS (TLS 1.2 et 1.3, HTTP/1.1, rustls). |
| `http_redirect_port` | absent | Port HTTP en clair : toute requête reçoit 308 vers `https://<hôte de Host><:port si ≠ 443><cible>`. Un `Host` mal formé : 400. Différent de `port`. |
| `hsts_max_age` | 31 536 000 | `Strict-Transport-Security: max-age=<n>` sur chaque réponse HTTPS ; 0 à 63 072 000 ; 0 : pas d'en-tête. Ni `includeSubDomains` ni `preload`. |
| `acme_webroot` | absent | Demande `http_redirect_port`. Le port de redirection sert `<dossier>/.well-known/acme-challenge/<jeton>` (jeton base64url, 256 caractères au plus, fichier ordinaire de 4 Kio au plus, jamais un lien) ; tout autre chemin de ce préfixe : 404. Le `--webroot` de certbot. |

Hors des clés TLS, `http_redirect_port`, `hsts_max_age` et `acme_webroot` sont refusées (E0130), comme une clé seule de la paire, `http_redirect_port = port` et `acme_webroot` sans `http_redirect_port`. Les fichiers ne sont lus qu'au démarrage du serveur (`lingot check` ne les ouvre pas) : illisibles, ou clé qui ne va pas avec le certificat, `error[tls]` et le démarrage échoue. Le certificat se recharge sans redémarrer : au signal SIGHUP, et quand la date ou la taille d'un des fichiers change (relevées toutes les 10 s) ; une paire refusée laisse l'ancienne servie, et la console le dit. Chaque fichier doit être un fichier ordinaire de 1 Mio au plus (une FIFO, un périphérique : refus), lu hors de la boucle d'acceptation, en 10 s au plus (rapport n° 55). Au rechargement, un certificat expiré ou pas encore valide est refusé ; au démarrage, la console avertit d'un certificat expiré, pas encore valide ou qui expire dans moins de 14 jours, et d'une clé lisible par d'autres comptes. Une connexion dont le nom demandé (SNI) n'est pas dans le certificat est servie, et la console le dit une fois. Une requête HTTP en clair sur le port TLS reçoit `400` en clair. Les connexions suivantes reçoivent le nouveau certificat. Poignée de main bornée à 10 s. Une requête reçue en TLS porte `X-Forwarded-Proto: https`, posé par Lingot (la valeur du client est remplacée) : cookies `Secure`, et l'échange du ticket de la supervision est admis comme derrière un mandataire déclaré. `lingot access` montre un `hsts_max_age` autre que le défaut. Pas d'ACME intégré, pas de HTTP/2.

**Mise à jour sans coupure** (Linux). `lingot serve <app> --takeover` prend la main sur le `lingot serve` en marche de la même base ; le serveur la lance lui-même au signal SIGUSR2, avec le binaire au chemin par lequel il a été lancé (un binaire remplacé à ce chemin est le nouveau) et les mêmes arguments. Déroulé :

1. Le nouveau processus vérifie la source, le certificat et les secrets, sans rien ouvrir. Un échec : il sort (code 1), le serveur continue sans interruption et l'écrit (`the new process ended ...; this server goes on`).
2. Il se connecte à la socket Unix de la base (celle de `lingot backup`, `0600`), envoie `lingot-takeover 2 <jeton>` ; le jeton (128 bits, tiré à chaque signal) lui a été donné par le serveur dans l'environnement (`LINGOT_TAKEOVER_TOKEN`). Le serveur vérifie le jeton et que le demandeur est l'enfant qu'il vient de lancer (`SO_PEERCRED` : même pid), puis lui passe son verrou de service et ses ports d'écoute (`SCM_RIGHTS`) : `ok <pid> <n>`. Sinon `err denied` (un `--takeover` lancé à la main reçoit ce refus et la commande `kill -USR2 <pid>`), ou `err version` (un binaire d'avant le rapport n° 55 : arrêter, puis démarrer). Le nouveau vérifie `port` et `http_redirect_port` (changés : refus, il faut redémarrer ; une redirection ajoutée est ouverte par le nouveau) et répond `go`.
3. Une requête encore en train de recevoir son corps (un téléversement) : le serveur continue d'accepter et de servir jusqu'à sa fin, `LINGOT_STOP_SECONDS` (10 s) au plus. Puis il cesse d'accepter sans fermer ses ports : les connexions qui arrivent attendent dans la file du noyau (4 096). Il finit ses requêtes comme à l'arrêt (`LINGOT_STOP_SECONDS`) ; une connexion acceptée dont la requête n'a pas encore commencé est attendue jusqu'à 1 s et servie. Une sauvegarde à chaud en cours finit avant la fermeture. Les flux `lingot-live` se ferment (le script se reconnecte et relit la page). Il ferme la base, écrit la supervision, et envoie `closed <instant>`.
4. Le nouveau ouvre la base. Échec (schéma différent : `lingot migrate` d'abord ; base illisible) : il ferme ce qu'il a ouvert, puis la connexion ; le serveur rouvre la base avec son programme et reprend sur les mêmes ports (`could not take over; serving again`). Silencieux 10 s après `closed` (`LINGOT_TAKEOVER_SECONDS`, de 1 à 600) : le serveur le tue (SIGKILL), rouvre la base et reprend. Sinon il prévient systemd (`MAINPID=<pid>`, `READY=1`), envoie `ready`, accepte, et écrit `took over from process N; new connections waited <ms> ms` ; l'ancien sort avec le code 0 (`handed over to process M`).

Une seule passation à la fois (`err busy`) ; `lingot dev` répond `err unsupported` et ignore SIGUSR2. **Verrou de service** : `lingot serve` et `lingot dev` tiennent un verrou (`flock`) sur `.<fichier>.lock`, à côté de la base, pendant toute leur vie ; la passation le transmet avec les ports, il n'est jamais libre entre l'ancien et le nouveau. `lingot backup` et `lingot export` le testent d'abord : tenu, ils passent par la socket du serveur, et attendent jusqu'à 60 s pendant une passation (`upgrade in progress`) ; `lingot import`, `restore`, `migrate` et un second `serve` refusent (`error[data_file_in_use]`). Limite : le jeton et le pid protègent des autres processus, pas d'un processus du même compte qui lit `/proc/<pid>/environ` de l'enfant ou s'attache à lui (`ptrace`) ; isoler le compte du service. Le journal de la supervision note `handed_over`, `took_over`, `takeover_failed`. Une connexion gardée ouverte et au repos est fermée : le client renvoie sa requête sur une nouvelle connexion (HTTP/1.1). Sous systemd : `Type=notify` (le serveur envoie `READY=1` quand il écoute, `STOPPING=1` au signal d'arrêt) et `NotifyAccess=all`. Le schéma ne change jamais par cette voie : arrêter, `lingot migrate`, démarrer.

**Précisions du rapport n° 56** (10 décembre 2026) :

- **Successeur refusé.** Un successeur qui a reçu le verrou et les ports et ne finit pas (pas de `go`, ligne illisible, pas de verdict dans `LINGOT_TAKEOVER_SECONDS`, échec) est tué (SIGKILL) et attendu avant que le serveur ne rouvre la base : il ne garde ni verrou ni port. Un enfant lancé qui ne s'est pas présenté dans les 60 s est tué aussi. Un SIGTERM ou SIGINT pendant l'attente du verdict arrête le serveur aussitôt, successeur tué.
- **Enveloppe.** Le demandeur doit être l'enfant lancé (même pid). Un script au chemin de lancement qui lance `lingot` sans `exec` est refusé (`err wrapper`) ; la correction : finir le script par `exec /chemin/vers/lingot "$@"`.
- **Verrou lié à la base.** Le nom du verrou et de la socket vient du chemin résolu de la base : un lien symbolique vers la base désigne le même verrou ; un lien dont la cible manque : `error[data_file_is_link]`. Une base qui a plusieurs noms (liens durs) est refusée par toute commande qui prend le verrou (`error[data_file_has_links]`, correction : `find -samefile`). Le fichier de verrou n'est jamais un lien ni autre chose qu'un fichier ordinaire (`error[data_lock]`, qui nomme le fichier) ; le verrou pris est relu (périphérique, inode) pour être celui du chemin. Le serveur le contrôle au démarrage, toutes les 10 s et à chaque SIGUSR2 : un fichier supprimé ou remplacé est repris s'il est libre (avertissement, `lock_file_replaced` au journal) ; sinon `error[lock_file_replaced]` et les mises à jour sont refusées jusqu'à ce que ce soit réglé. Ne jamais supprimer le verrou d'un serveur en marche.
- **Sauvegarde et passation.** Une sauvegarde à chaud en cours est interrompue à la passation (le fichier partiel est retiré, 2 s au plus) et `lingot backup` la recommence sur le nouveau processus ; il attend aussi, jusqu'à 60 s, une sauvegarde déjà en cours. Une sauvegarde dont le client est parti (processus arrêté, tué) s'arrête et ne bloque pas les suivantes.
- **Téléversement trop long.** À l'échéance de `LINGOT_STOP_SECONDS`, une connexion encore en train de recevoir un corps est coupée sans le délai d'1 s des autres ; la ligne d'arrêt la compte.
- **Délais.** `LINGOT_STOP_SECONDS` et `LINGOT_TAKEOVER_SECONDS` : un entier de 1 à 600 ; une autre valeur donne un avertissement et le défaut (10 s).

## Direct ciblé par table (7 décembre 2026)

Remplace « le signal est global » de la section `lingot-live`.

- Le flux s'ouvre pour une page : `GET /_lingot/live?page=<chemin>`. Après chaque validation, le serveur émet `data: 1` sur un flux si la transaction a écrit au moins une ligne d'une table que la page lit.
- Écrit : lignes insérées, modifiées ou supprimées, cascade et `set null` compris, quelle que soit l'origine (action, action intégrée, lot, suite d'effet, action planifiée). Ne comptent pas : une écriture défaite, un `on conflict do nothing` qui ignore, un `update` ou `delete` sans ligne, une session ouverte ou fermée, un jeton, un mot de passe changé.
- Lu par une page : les tables des vues de ses `load` (ceux du `layout` et toutes les vues d'un `or` compris), avec leurs sous-requêtes, leurs `check` et leur règle d'accès ; plus `auth_user` si le rendu dépend de l'appelant. C'est le calcul de `lingot access`.
- Un changement d'horloge et un rechargement en `dev` préviennent tous les flux. Un flux sans `page`, ou dont le chemin n'est pas une page, reçoit toute écriture.
- Rythme inchangé : un événement par seconde au plus par flux, le dernier jamais perdu.
- Une page peut manquer un signal dans ces cas connus : écriture entre le rendu et l'ouverture du flux ; connexion ou déconnexion dans un autre onglet ; temps qui passe (`now()`, session expirée).

### Précisions après le contre-essai n° 23 (7 décembre 2026)

- Un travail d'effet garde le compte de l'action qui a fait `perform`. Les travaux par lots que son `then` ou son `else` inscrit sont rattachés à ce compte (plafond de 100, tour de rôle, champ `user`, clôture par compte). L'action `then`/`else` s'exécute comme avant : droits de l'opérateur, `session.user_id` à `null`. Si le plafond la fait échouer, le travail d'effet est `failed`, rien n'est repris.
- File pleine : à 10 000 travaux par lots en attente, sont refusés les comptes qui ont déjà un travail en attente et les exécutions sans compte ; une exécution d'un compte sans travail en attente en inscrit encore 4 au plus ; à 20 000, tout est refusé.
- `?user=` ou `?state=` répété sur `/_lingot/jobs` : 400 `invalid_param`.
- Arrêt : une connexion dont la requête n'est pas arrivée en entier 1 s après le signal est coupée ; seule une requête reçue en entier a droit à `LINGOT_STOP_SECONDS`. Code 0 dès que la base est fermée, même si des connexions ont été coupées (la ligne d'arrêt les compte). Code 1 : second signal, délai total dépassé, fermeture ratée.
- `lingot migrate` interrompu avant sa validation : `lingot: interrupted, nothing was written`, code 143 ou 130.

### Direct : précisions après le rapport n° 24 (7 décembre 2026)

Remplacent, dans les deux sections précédentes : « n'exige pas de session », « plus `auth_user` si le rendu dépend de l'appelant », « un flux sans `page` reçoit toute écriture », et « un mot de passe changé, une session fermée » parmi ce qui ne compte pas.

- Une page lit les tables des vues de ses `load`, avec leurs sous-requêtes, leurs `check` et leur règle ; `auth_user` seulement si l'une d'elles la lit. L'inscription d'un tiers ne prévient plus les pages de compte.
- `GET /_lingot/live?page=<chemin>` résout le chemin comme le routeur. Si la page renvoie un anonyme à la connexion, le flux exige une session valide : sinon 401, sans flux. Seule la session est jugée, pas la règle complète de chaque vue.
- En `serve`, un chemin qui n'est pas une page, ou `page` absent : 404. Il n'existe plus de flux « toute écriture ». En `dev`, un tel flux s'ouvre, ne reçoit que rechargements et changements d'horloge, et s'abonne à sa page si un rechargement la fait naître.
- `page` de plus de 2 048 octets : 400.
- Après `auth_set_password` ou `auth_logout`, les flux du compte, et eux seuls, sont prévenus ; le flux d'une page à session dont la session vient d'être fermée se termine. La relecture est redirigée, le script recharge la page.
- Script `lingot-live 3` : sur un refus à l'ouverture du flux, il relit la page une fois (rechargement si elle est redirigée ou refusée), puis retente le flux toutes les 10 s.
- Les jetons d'API restent valables après un changement de mot de passe, et rien ne permet d'en révoquer un : manque connu.

### Jetons révocables, flux jugé comme la page (7 décembre 2026)

**Révocation.** Action intégrée `auth_revoke_tokens(label text = null)`, règle `authenticated`, rend `revoked` (int) : supprime les jetons d'API du compte courant dont le libellé est `label`, tous si `label` est `null` (champ de formulaire vide ou absent). C'est la seule action `auth_*` intégrée qu'une route expose (`expose action auth_revoke_tokens as delete "/api/tokens";`) ; par JSON, `"label": ""` ne vise que les jetons de libellé vide. Un jeton qui se révoque lui-même : la requête aboutit, la suivante reçoit 401. Dans une action : `auth_revoke_tokens(<compte>, <libellé>);`, instruction à deux arguments sans lecture de table, sous les mêmes contrôles qu'`auth_set_password` (E0305 ; `unscoped (auth_user)` pour un autre compte ; `not_found` si le compte est absent). Une action qui révoque ne se planifie pas (E0604, E0801). Les sessions ne sont pas touchées ; pour fermer sessions et jetons, les deux appels dans la même action. Stockage : index par compte, créé à l'ouverture d'une base existante et rempli à la première écriture de jeton. Pas de liste des jetons : manque connu (il faudrait une table système `auth_token` en lecture seule).

**Session.** Une session dure trente jours à compter de la connexion (`[auth] session_days`), à l'heure réelle ; l'horloge de la source n'y change rien. Un flux ouvert survit à l'expiration de sa session jusqu'à sa fermeture ; les sessions expirées ne sont pas purgées. Manques connus.

**Flux.** Remplace « seule la session est jugée » : à l'ouverture de `GET /_lingot/live?page=<chemin et chaîne de requête>`, le serveur juge ce que le rendu de la page jugerait pour cet appelant, en faisant ses lectures sans construire le HTML. 401 là où la page renverrait à la connexion ; sinon la réponse d'erreur de la page (403, 404, 400, 500) ; un refus ne prend pas de place. La borne de 2 048 octets couvre chemin et requête. Script `lingot-live 4` : il envoie `location.pathname + location.search`. En `dev`, après un rechargement, un flux déjà ouvert n'est rejugé que sur sa session.

**E0512 à travers les inclusions.** Un gabarit qui porte une zone ne s'inclut (`{{> nom}}`, ou `{{> content}}` d'un gabarit commun) que hors de tout `{{#if}}`, `{{#each}}` et de toute zone, à toute profondeur.

Précisions après le rapport n° 25 (7 décembre 2026) :

- Une route `delete` ne lit que la chaîne de requête (`DELETE /api/tokens?label=ci`). Un corps y est refusé, 415 `unsupported_media_type`, au lieu d'être ignoré : la phrase ci-dessus sur `"label": ""` vaut pour une route `post` ou `put`.
- La marque de l'index des jetons vit dans l'index lui-même. Un binaire d'avant l'index, en ouvrant la base, vide cet arbre qu'il ne connaît pas ; au retour, l'index est refait à la première écriture de jeton, jetons de l'ancien binaire compris.
- À l'ouverture d'un flux, la place est prise avant les lectures du jugement : un flux refusé par un plafond (503) ne coûte aucune lecture.

### Type `decimal(s)` (7 décembre 2026)

- **Type.** `decimal(s)`, `s` de 1 à 9 : nombre exact à `s` chiffres après la virgule, sur 64 bits, jamais un flottant. Il se trie, s'indexe, se borne et pagine comme un `int`. À l'exécution c'est un entier mis à l'échelle ; seul le type porte l'échelle.
- **Littéraux.** `12.50`, `-0.5` ; `3.`, `.5`, `1e3` refusés. Un littéral prend l'échelle attendue s'il a au plus autant de décimales (`default 0`, `default 9.99`, `price + 1`) ; seul, il a l'échelle de son écriture.
- **Entrées** (chemin, requête, formulaire, JSON, CSV) : chiffres, puis au besoin un point et 1 à `s` chiffres, signe `-` admis ; ni exposant, ni espace, ni virgule, ni `+`, ni séparateur. Plus de `s` décimales ou hors des 64 bits : `invalid_param`, jamais d'arrondi. JSON : chaîne `"12.50"` ou nombre `12.5`, lu sur son texte, jamais par un flottant.
- **Sorties.** Toujours `s` décimales (`12.50`, `0.05`, `-3.00`) ; en JSON un nombre écrit à la lettre (`"price":12.50`), réponses d'API comme corps d'effets (une chaîne avant le 29 décembre 2026, #37) ; une chaîne voulue s'écrit `a.price || '' as price` ; dans un gabarit le même texte. Aucun filtre de mise en forme locale.
- **Calcul.** `+`, `-`, comparaisons, `between`, `in` : même échelle, un `int` est promu (partout où un `decimal(s)` est attendu : `coalesce`, `case`, arguments). `decimal * int` garde l'échelle ; `decimal * decimal` additionne les échelles, 9 au plus (E0205). `round(x, n)`, `n` littéral de 0 à 9 : exact vers plus de décimales, au plus proche et moitié loin de zéro vers moins ; `round(x, 0)` est un `int`. Division : seulement `round(a / b, n)` (décimaux ou `int`, produit intermédiaire sur 128 bits) ; `/` nu et `%` refusés. `sum`, `min`, `max` gardent l'échelle. Débordement : `overflow` ; division par zéro : `division_by_zero`.
- **Écriture.** Une colonne `decimal(s)` reçoit un décimal de même échelle ou un `int` ; autre échelle : `round`.
- **Migration.** Ajouter une colonne décimale est admis ; changer d'échelle ou passer d'`int` à `decimal` est refusé.
- **Codes.** Aucun nouveau : E0205 (échelles, division nue, produit trop fin, littéral, affectation ; le `fix` nomme `round`), E0204, E0208 (`float`, `numeric`, `money`, `decimal` sans échelle), E0101, E0105, E0110, E0207 (`decimal` et `round` réservés), E0215, E0505.

### Compteurs des travaux par lots recomptés à l'ouverture (7 décembre 2026)

À chaque ouverture de la base, les compteurs de travaux par lots en attente (total et par compte) sont recomptés depuis la file. Un binaire d'avant les lots vide leurs arbres sans toucher aux compteurs : sans ce recompte, des places restaient prises par des travaux disparus.

Une route `delete` refuse un corps annoncé (415) ; un client qui joint toujours `{}` à ses `DELETE` est refusé, y compris sur une route à paramètre de chemin. Des octets envoyés sans longueur annoncée ne sont pas un corps.

### Format de données, retour arrière, purge des sessions (7 décembre 2026)

- Toute base porte dans `meta` son format de données (`data:format`, entier ; format actuel : 6, depuis le journal d'écriture du 19 décembre 2026). Un binaire n'ouvre pas une base d'un format plus grand que le sien : `serve`, `dev`, `migrate` (même `--dry-run`) et `import` refusent avant toute écriture, code de sortie 1, avec un message qui donne les deux formats et dit « nothing was written ». Une base sans format compte pour 0 et reçoit le format courant à sa première ouverture qui écrit. Le format ne descend jamais. Tout ajout d'arbre système ou changement de forme stockée l'augmente.
- Un arbre système (nom qui ne commence ni par `t/`, ni par `u/`, ni par `i/`) présent dans le schéma enregistré et inconnu du binaire fait refuser l'ouverture. Seuls les arbres de table ou d'index que la source a retirés sont vidés par une migration.
- Les binaires publiés avant cette règle ne lisent pas le format. Pour qu'ils ne vident rien, le modèle enregistré s'écrit `lingot-model 2` : ils ne le relisent pas et ne vident donc aucun arbre qu'ils ne connaissent pas. Cette protection ne vaut qu'au premier saut : un binaire publié réécrit le modèle en forme 1, et un second binaire plus ancien, qui ne connaît pas les lots, vide alors leurs travaux en attente (limite connue, rapport n° 27). Les compteurs de lots sont recomptés à chaque ouverture.
- Sessions expirées : retirées par un balayage par tranches qui reprend où le précédent s'est arrêté (curseur `auth:sessions:sweep` dans `meta`) : 4 sessions examinées à chaque ouverture de session, 10 000 à chaque purge périodique (toutes les 10 minutes). Seule une session plus vieille que trente jours est retirée.

Précisions sur `decimal(s)` après le rapport n° 26 (7 décembre 2026) :

- `sum` est exact : seul le total final est contrôlé ; il rend `overflow` s'il ne tient pas sur 64 bits, quel que soit l'ordre de lecture des lignes (vaut aussi pour `int`).
- Une comparaison ne déborde jamais : un `int` trop grand pour l'échelle est plus grand (ou plus petit) que tout décimal, y compris dans `between`, `in` et les bornes d'index. Seuls `+`, `-`, `*` et `round` hors comparaison rendent `overflow`.
- Un paramètre de page `int` passé à un argument `decimal(s)` d'un `load` est promu ; s'il ne tient pas à cette échelle, la page répond `overflow`.
- `decimal` et `round` ne nomment ni une fonction ni un prédicat (E0207).
- Échelles différentes : le `fix` de E0205 propose une écriture qui garde la valeur (`1.50 + 1.25`, ou `round(x, n)` vers la plus grande échelle) ; il ne propose une valeur arrondie que quand l'échelle reçue l'impose, en le disant.
- Gabarit : un entier comparé à un décimal doit tenir sur 64 bits à son échelle (E0505).
- Un nombre JSON suit la RFC 8259 (ni zéro en tête, ni point sans chiffre) : sinon `invalid_json`, pour `int` comme pour `decimal`. La forme chaîne suit la règle des entrées texte.
- `||` convertit un `decimal(s)` en texte avec ses `s` décimales (`12.50`) ; `lpad` le refuse.

Précisions après le rapport n° 27 (7 décembre 2026) :

- L'index des jetons par compte se juge à ses comptes : il est tenu pour juste quand il porte sa marque et a autant d'entrées que l'arbre des jetons (plus la marque), deux nombres que redb garde sans parcours. Sinon il est vidé et refait à la première écriture de jeton. Aucune marque extérieure (modèle, `meta`) n'intervient : un binaire plus ancien qui crée un jeton sans entrée change toujours les comptes.
- Un refus d'ouverture dit « no data was changed » : redb peut réécrire l'en-tête du fichier, aucune donnée n'est touchée.
- Ne revenez pas à un binaire plus ancien : depuis le format 1 il refuse la base, et les binaires publiés avant lui peuvent encore perdre des travaux par lots en attente s'ils se succèdent.

### Limite de connexion en fenêtre glissante (7 décembre 2026)

`[auth] login_attempts_per_minute` (10 par défaut) compte les échecs par adresse e-mail et par client sur les soixante dernières secondes, et non plus par minute d'horloge : la connexion est refusée (`rate_limited`) tant que le `n`-ième échec le plus récent date de moins d'une minute. Une connexion réussie ne remet rien à zéro.

Précisions après le rapport n° 28 (7 décembre 2026) :

- Une tentative de connexion prend d'abord une place dans la file des hachages de mots de passe (8 places par cœur de hachage, 64 au moins) ; file pleine : `rate_limited` tout de suite, sans hachage. Puis, sous un seul verrou, si les échecs de la fenêtre et les tentatives en cours atteignent la limite pour le couple (adresse, client) : `rate_limited` ; sinon la tentative est réservée comme un échec, puis le mot de passe est haché. Une réussite rend sa propre réservation et rien d'autre ; un échec, ou une requête abandonnée en route, la garde.
- La file vaut aussi pour l'inscription et le changement de mot de passe, qui peuvent donc rendre `rate_limited`.
- La clé du limiteur est l'empreinte SHA-256 de l'adresse normalisée et le client. Une adresse de plus de 254 octets reçoit `invalid_credentials` sans hachage.
- Le client est l'adresse IPv4, ou le préfixe /64 en IPv6 (`::ffff:a.b.c.d` compte comme IPv4). `X-Forwarded-For` lit `ip`, `ip:port`, `[v6]` et `[v6]:port` ; une entrée illisible donne l'adresse du mandataire.

Précisions après le contre-essai du rapport n° 28 (7 décembre 2026) :

- Une demande de hachage (connexion, inscription, changement de mot de passe) prend d'abord une des places de son client (IPv4, ou /64 en IPv6) : au plus 10 à la fois, en attente ou en cours ; au-delà, `rate_limited` tout de suite. Elle prend ensuite une place dans la file globale ; file pleine, elle attend au plus une seconde, dans l'ordre d'arrivée, puis `rate_limited`. L'attente ne tient ni verrou ni place de hachage ; une requête abandonnée rend sa place de client.
- L'inscription compte avant tout contrôle dans `[auth] signups_per_minute` (300 par défaut). Une tentative refusée pour la limite n'est pas comptée ; une tentative comptée n'est jamais rendue.

Précisions après le second contre-essai du rapport n° 28 (7 décembre 2026) :

- En IPv6, une demande de hachage prend une place de son client (le /64) et une place de son /48, les deux ou aucune : un même /48 tient au plus 20 places à la fois, tous ses /64 ensemble ; au-delà, `rate_limited` tout de suite. L'IPv4 (y compris `::ffff:a.b.c.d`) n'a pas de /48.
- `[auth] signups_per_minute` compte aussi par /48 en IPv6, avec la même limite ; une inscription doit passer les deux bornes, et une tentative refusée par l'une n'est comptée dans aucune.
- Une inscription n'est comptée qu'une fois sa place dans la file obtenue : un refus faute de place ou parce que la file reste pleine ne compte pas. Ensuite elle compte avant tout contrôle (une adresse prise compte).
- Les échecs de connexion restent comptés par couple (adresse, client), le client étant le /64.
- Limite connue : une quarantaine de clients distincts gardant chacun dix hachages en vol font attendre un visiteur plus d'une seconde, qui reçoit alors `rate_limited`. Une attaque répartie sur beaucoup d'adresses se bloque en amont (mandataire, pare-feu).

## Type `json` (7 décembre 2026)

- `json` : type de colonne et de paramètre (vue, action, page). Un document JSON valide (RFC 8259, toute racine), rangé compact dans l'ordre des clés reçu, nombres gardés tels qu'écrits ; clé en double refusée à toute profondeur ; 65 536 octets compacts et 33 niveaux d'imbrication au plus, valeur du fond comprise (32 conteneurs autour d'un scalaire, ou 33 conteneurs dont le dernier est vide). Une colonne `json` peut être nulle.
- Entrées : par l'API JSON, la valeur telle quelle (une chaîne JSON reste une chaîne) ; par formulaire, chaîne de requête ou import, le texte est analysé ; invalide, en double ou trop long : `invalid_param` (un corps de plus de 64 Kio reçoit d'abord 413 `body_too_large`). Un littéral affecté à un `json` est vérifié à la compilation.
- Le document `null` (le littéral JSON `null` à la racine) est la valeur nulle de SQL, par tous les canaux : `{"j": null}` par l'API, `null` par chaîne de requête, formulaire, chemin ou import, un corps `null` pour `response.json`. Un paramètre requis le refuse (`invalid_param`), un facultatif prend son défaut. Le littéral `'null'` affecté à un `json` est une E0205 : écrire `null`. Un `null` à l'intérieur d'un document reste (`[null]`, `{"a": null}`) (« Après le rapport n° 29 »). Seule exception : `e.value` d'un élément `null` de `json_each` est le document `null` (section suivante) ; rangé dans une colonne, il se relit comme la valeur nulle par l'API et `json_get(c, '')`, mais `c is null` est faux. Non changé (rapport n° 31, B3).
- Sorties : JSON brut dans une réponse d'API ; texte compact échappé dans un gabarit.
- Lectures par un pointeur JSON littéral (RFC 6901) : `json_text(j, p)` (`text`), `json_int(j, p)` (`int`, entier sans `.` ni exposant dans i64), `json_decimal(j, p, s)` (`decimal(s)`, au plus `s` décimales, sans exposant ni arrondi), `json_bool(j, p)` (`bool`), `json_get(j, p)` (`json`). Absent, `null` ou d'un autre type : `null`. Noms réservés (E0207).
- Refus (E0223, usage invalide d'un `json`) : comparaison, `in`, tri, `group by`, `min`/`max`, `||`, arithmétique, `lpad` ; index, `unique`, clé étrangère ; en-tête, segment de chemin ou valeur de `query` d'un effet (le corps `json (...)` le reçoit, inséré tel quel) ; un `json` dans un `where` ou une condition de jointure hors des fonctions `json_*` (même `is null`) ; chemin non littéral ou invalide. `coalesce`, `case` et `count` sont permis.
- Coût : une lecture `json_*` ne réanalyse pas le document ; elle saute, sans allocation, ce qui précède la cible dans la forme rangée (une clé échappée se compare en décodant à la volée), et ne décode que la cible. Une lecture dont le document ne dépend d'aucune ligne (paramètre, variable, littéral, `coalesce` ou `case` sur eux) est calculée une fois par exécution, même dans la projection d'un `json_each` ; si seules les conditions d'un `case` lisent une ligne, une fois par branche. Budget d'octets : voir la sous-section suivante.
- Effets : `response.json` est le corps analysé, ou `null` s'il n'est pas du JSON valide en UTF-8, a des clés en double ou dépasse 65 536 octets (là où `response.body` est tronqué) ; il ne va qu'à un paramètre `x json = null`.
- Ajouter une colonne `json` est une migration ordinaire ; changer un type vers ou depuis `json` est refusé.
- Format des données : 2. Un binaire au format 1 refuse d'ouvrir une base écrite par celui-ci, sans rien écrire.

### Budget d'octets JSON (7 décembre 2026, après le rapport n° 31)

Le calcul unique ne couvre pas une lecture sur une ligne relue : une jointure, un `exists` ou une sous-requête corrélés relisent la même ligne, et chaque passage parcourt jusqu'à 64 Kio. 200 000 passages (le budget de lignes) tenaient un fil 47 à 55 s.

- Chaque exécution compte les octets JSON qu'elle parcourt : une lecture `json_*` compte le texte jusqu'à la fin de sa cible (le document entier si la cible est absente) ; `json_each` compte son document. Une lecture calculée une fois compte une fois.
- Au-delà de 64 Mio (67 108 864 octets), la vue ou l'action s'arrête avec 400 `too_costly`, comme pour `max_rows_read` ; une action est annulée, rien n'est écrit. Le budget vaut pour la somme des exécutions d'une requête (règle et instructions d'une action, vues d'une page, règles d'un `or` de vues), d'une suite d'effet, d'un lot de travail. Les unités `operator` n'en ont pas, sauf la suite `then`/`else` d'un effet (depuis le rapport n° 33 : son document vient d'un tiers).
- Valeur fixe, non réglable : une page de 1 000 lignes (le plafond d'une vue) qui lit chacune un document de taille maximale jusqu'au bout. Débit mesuré du parcours, en release : 450 à 1 100 Mo/s selon la forme du document (2,5 à 3,7 Go/s pour une longue chaîne) ; une requête coupée l'est en 0,1 s environ.

## Ingérer un flux : `json_each` (7 décembre 2026)

- `from json_each(j, '/p') e` (alias sans `as`) n'est admis qu'en première source du `select` d'un `insert ... select` d'action ; ailleurs (vue, `let`, `exists`, `array`, règle, `check`) : E0408. `j` est un `json` constant pour l'instruction (paramètre, variable ou calcul sur eux, jamais une colonne : E0408), lu une fois ; le pointeur suit la règle de `json_text` (E0223), `''` désigne le document entier.
- Colonnes : `e.value` (`json`, jamais nul ; un élément `null` donne le document `null`) et `e.index` (`int`, depuis 0) ; toute autre : E0202. `j` nul ou pointeur qui ne désigne pas un tableau : aucune ligne.
- Plus de 10 000 éléments : 400 `too_costly` avant toute lecture, rien n'est écrit ; chaque élément compte dans `max_rows_read`. La borne vaut par source.
- `where` sur `e`, `exists (...)`, `order by e.index` (ordre de la source, sans tri) ; jointure seulement par égalité sur `id` (lu de l'élément par `json_id`, voir la section suivante) ou sur toutes les colonnes d'un `unique` (sinon E0408) ; `in batches` refusé (E0902) ; `on conflict do nothing`, ou `on conflict (k) do update` (section « Mettre à jour sur conflit »).
- `explain` : `JsonEach over :doc at '/offers', at most 10000 rows` ; `lingot access` : `ingests: json_each over :doc at '/offers', at most 10000 rows, into offers` (clé `ingests`). `json_each` n'est pas un nom de table (E0209).

### `json_id` : désigner une ligne existante depuis un flux (7 décembre 2026, après le rapport n° 30)

Avant cet ajout, aucun élément d'un flux ne pouvait désigner une ligne existante : `json_int` rend un `int`, et `x.id = json_int(...)` est une E0205. La correction proposée d'E0408 elle-même ne compilait pas.

```lingot
action attach(doc json) as
begin
  insert into items (list_id, title, pos)
    select x.id, coalesce(json_text(e.value, '/title'), ''), e.index
    from json_each(:doc, '/items') e
    join lists x on x.id = json_id(e.value, '/list_id')
    where x.owner = session.user_id;
end;
policy attach: authenticated;
```

- `json_id(j, '/p')` rend un `id` : un entier JSON strictement positif, sans signe, point ni exposant, dans la plage des identifiants (64 bits non signés). Absent, `null`, d'un autre type (`"12"` compris), nul, négatif, décimal (`12.0`, `1e1`) ou hors plage : `null`. Même pointeur littéral et mêmes erreurs que les autres lectures `json_*` (E0223, E0204).
- **Une seule place** : `x.id = json_id(e.value, '/p')` (ou `json_id(...) = x.id`), terme de premier niveau de la condition `on` de la table jointe `x`, sous `json_each`, `e` étant l'alias du `json_each`. Partout ailleurs (valeur insérée, `where`, autre colonne que la clé de `x`, clé d'une autre table, autre document que `e.value`, sous `or`, vue, `let`, `check`, `values`, effet) : E0223, dont la correction montre la jointure. On écrit ensuite `x.id`, la clé de la ligne trouvée, jamais la valeur lue. Raison : E0305 ne contrôle pas un `insert` ; écrire directement une clé lue dans un flux rattacherait des lignes au parent d'un autre utilisateur.
- **Ligne de l'utilisateur (E0409)** (remplacé après le rapport n° 32, voir la section suivante : plus de chaîne de jointures, toute table lue est concernée) : hors action `operator`, l'étape `x` est liée à l'utilisateur au sens de « Contrôle des écritures » : une égalité de premier niveau `x.<compte> = session.user_id`, un `exists` corrélé non nié qui la relie à une étape liée à l'utilisateur, ou une chaîne d'égalités de premier niveau entre colonnes identifiantes de même domaine vers une table jointe qui l'est (la jointure qui remplace l'`exists`). Le calcul est celui d'E0305 (`writes.rs`), sans second code. Un élément qui nomme la ligne d'un autre, une ligne absente ou un `id` invalide ne donne aucune ligne : la jointure le filtre, sans erreur. `or` ne lie pas. Une action `public` n'a pas d'utilisateur : E0409. La dérogation `unscoped (...)` ne vise que les écritures et ne couvre pas une ligne désignée.
- E0409 est un code nouveau plutôt qu'E0305 : la ligne désignée n'est pas écrite, et `unscoped` ne s'y applique pas.
- `lingot access` : `ingests: json_each over :doc at '/items', at most 10000 rows, into items, each element naming a row of lists by json_id`.
- `lingot explain` d'une action dont chaque requête est un `insert ... select` mené par `json_each`, aux tables jointes une ligne au plus et sans `exists`, affiche la borne : `rows read at most: 20000` (10 000 éléments, plus une ligne par table jointe et par élément). Sinon, comme avant, `data dependent`.
- La correction proposée d'E0408 montre `join t x on x.id = json_id(e.value, '/t_id') where x.<compte> = session.user_id` quand la table a une colonne de compte, et compile telle quelle.

### Une ingestion ne touche que les lignes de l'utilisateur (7 décembre 2026, après le rapport n° 32)

Promesse : hors `operator`, une ingestion `json_each` ne rattache rien à une ligne d'autrui **par une table qu'elle lit** et ne lit rien d'une ligne d'autrui (précisé après le rapport n° 33 : une valeur qui ne vient d'aucune table lue, un paramètre ou une variable, n'est pas contrôlée, comme dans tout `insert` ; voir « Limites connues » d'E0305). Le rapport n° 32 l'a mise en défaut par cinq voies (jointure par `unique`, copie du nom d'une ligne d'autrui, lien par une clé que l'utilisateur a lui-même écrite, lectrice d'une table de membres, clé d'une table écrite dans la référence d'une autre). Cette section remplace la règle « Ligne de l'utilisateur (E0409) » ci-dessus.

- **Toute table (E0409).** Dans un `insert ... select` mené par `json_each`, d'une action qui n'est pas `operator`, chaque table jointe (par `json_id`, par les colonnes d'un `unique`, par une autre table, à gauche ou non) et chaque table lue par une sous-requête (`exists`, `array`, valeur) est **à l'utilisateur par elle-même** :
  - elle porte, au premier niveau du `where` ou du `on` d'une jointure interne, une égalité entre sa colonne de compte (`references auth_user(id)`, ou `id` de défaut `session.user_id`) et `session.user_id` ;
  - ou le `where` porte un `exists` non nié **corrélé sur sa propre clé** (`m.list_id = x.id`, `m.list_id` référençant la table de `x`) dont la table corrélée porte elle-même `colonne = session.user_id` : une table d'appartenance. **Supprimé après le rapport n° 33** (voir « Aucune table d'appartenance ») : un `exists` ne lie plus rien. **Rétabli le même jour, par les tables d'autorité seulement** (voir « Tables d'autorité ») : la corrélation sur la clé de la table, depuis une table dont les colonnes sont de confiance.
- **Pas de chaîne de jointures.** `mine.parent = x.id`, `mine.parent = x.parent`, une corrélation par une autre colonne que la clé (`o.id = k.folder_id`) ne lient rien : la colonne suivie est une valeur que l'utilisateur écrit lui-même (`insert` n'est pas contrôlé, voir « Limites connues » d'E0305). La jointure d'une table de membres (`join members m on m.list_id = x.id and m.user_id = session.user_id`) ne remplace pas l'`exists` : `x` n'est pas liée par elle-même.
- **La ligne que la règle prouve** (28 décembre 2026, retours de Notes v0.2 ; remplace « Plus stricte qu'E0305 »). Une table désignée au premier niveau par sa clé, ou par une référence de confiance, égalée à un paramètre que la règle de l'action contrôle pour ce domaine (forme (C) d'E0305) est à l'utilisateur : `join notes n on n.id = :note_id` sous `policy tag: can_edit_note(:note_id);`. Le flux ne choisit pas cette ligne, la règle l'a prouvée ; le rapport n° 32 (B3) jugeait le cas sans risque. Un compte reste exclu : `where x.owner = :me` sous `policy a: :me = session.user_id` ne lie pas, `x.owner = session.user_id` s'écrit directement. Le calcul vit dans `crates/lingot-check/src/ingest.rs` ; E0305 garde le sien (`writes.rs`), sauf le cas (E) de la mise à jour sur conflit, qui reprend celui-ci sans la ligne prouvée par la règle.
- **`public`** : toute table lue par une ingestion est une E0409 (aucun utilisateur). `unscoped (...)` ne couvre rien.
- **L'appartenance ne dit rien du droit d'écrire.** Une table de membres à rôle laisse une lectrice ingérer chez un autre si l'`exists` ne filtre pas le rôle : `and m.role in ('editor')`. (Sans objet depuis le rapport n° 33 : l'`exists` ne lie plus ; un filtre de rôle s'écrit sous `unscoped (t)`, et l'auteur en répond.)
- **Message.** E0409 nomme la table, la voie (`by json_id`, `by slug`, `joins`, `in a subquery`) et l'alias fautif. La correction cite les vraies colonnes de l'application, sans emplacement à remplir : `and x.owner = session.user_id` (ou `where ...` s'il n'y a pas de `where`), ou l'`exists` sur la table d'appartenance du schéma (une table qui a une colonne vers la table et une vers `auth_user`) avec `and m.role in (...)` quand elle a une colonne d'énumération ; sans l'une ni l'autre, ajouter une colonne de compte ou lire le flux sous `operator`. (Depuis le rapport n° 33, jamais d'`exists` : la colonne de compte, sinon `operator` ou `unscoped (t)`.)
- **Clé d'une autre table (E0205).** Écrire dans une colonne `references D` une valeur dont la ligne est connue et d'une autre table `D'` est une E0205 : `x.id` d'une ligne de `lists` dans `notes.book_id references books`, `:f` d'un `let f = insert into folders ... returning id`, `session.user_id` (domaine `auth_user`), une variable `let v = select t.c ...`, aussi sous `coalesce` ou `case`. Vaut pour tout `insert` (`values` ou `select`) et tout `update ... set`. Les clés sont numérotées par table : la liste 1 et le carnet 1 ont le même numéro.
- **Nullabilité d'un `left join` sous `json_each`** : la table jointe à gauche devient nullable, et elle seule (auparavant la précédente, décalée par l'alias du `json_each`). Une valeur refusée ne donne plus en plus une E0216 « gives no value ».
- **`lingot access`** : `each element naming a row of lists by json_id, folders by slug` ; une table lue deux fois est suivie de son alias (`folders (x) by json_id, folders (mine) by json_id`). **`lingot explain`** nomme les alias d'une table lue deux fois (`PointGet folders mine ...`, `Filter mine.parent = x.id`).
- **E0223** (`json_id` hors de sa place) : la correction montre une ingestion avec les vraies tables (la table de l'`insert` en cours et sa clé étrangère) et compile telle quelle quand les autres colonnes obligatoires sont simples.
- Une ingestion liée par un `exists` d'appartenance n'a plus de borne `rows read at most` dans `lingot explain` (`data dependent`).

## Mettre à jour sur conflit : `on conflict (k) do update` (7 décembre 2026)

Jusqu'ici un `insert` ne pouvait qu'ignorer une ligne déjà présente (`on conflict do nothing`) : une ingestion ne pouvait pas rafraîchir un prix, et une action devait écrire un `insert` puis un `update`.

```lingot
table offers (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  ref text not null,
  price decimal(2),
  seen int not null default 0,
  unique (owner, ref)
);

action sync(doc json = null) as
begin
  insert into offers (ref, price)
  select coalesce(json_text(e.value, '/ref'), ''), json_decimal(e.value, '/price', 2)
  from json_each(:doc, '/items') e
  where json_text(e.value, '/ref') is not null
  on conflict (owner, ref) do update
    set price = coalesce(excluded.price, offers.price), seen = offers.seen + 1;
end;
policy sync: authenticated;
```

Forme : `insert ... on conflict (c1, c2, ...) do update set c = <expr>, ... [where <condition>]`, après `values (...)` ou le `select`, avant `returning` et `;`.

- **Cible** : exactement l'ensemble des colonnes d'une contrainte `unique` de la table, dans un ordre quelconque, chacune une fois. Sinon E0216, dont la correction liste les contraintes `unique` de la table (ou dit qu'elle n'en a pas). `(id)` est refusé (E0216) : `id` est attribué par Lingot, une ligne nouvelle n'entre jamais en conflit sur lui. `on conflict do update` sans cible reste E0110 ; une cible avec `do nothing` aussi (`on conflict do nothing` ignore la ligne quelle que soit la contrainte).
- **Conflit** : la ligne proposée (valeurs écrites et défauts appliqués) a la même clé qu'une ligne présente dans cette contrainte. Une clé dont une colonne est nulle n'entre jamais en conflit (la ligne n'est pas dans l'index `unique`) : la ligne est insérée. Un conflit sur une **autre** contrainte `unique`, à l'insertion comme à la mise à jour, reste `unique_violation`.
- **`set`** : des colonnes de la table, chacune une fois (E0207) ; ni `id`, ni une colonne de la cible (E0216 : la ligne garde sa clé), ni une colonne `file` (E0219 : un fichier se remplace par un `update`). Valeurs : `excluded.c` (la ligne proposée, défauts compris ; `excluded.id` n'existe pas : E0216, avant tout contrôle de type ou de domaine), `<table>.c` (la ligne présente, désignée par le nom de la table), paramètres, variables `let`, constantes, `session.user_id`, et tout calcul sur eux (`coalesce`, `case`, arithmétique). Une colonne s'écrit toujours qualifiée. Aucune sous-requête (`exists`, `array`, agrégat par ligne : E0216 ; `(select ...)` : E0404, comme dans toute action) : une autre ligne se lit d'abord par `let`. Une clé garde son domaine (E0205, « Clé d'une autre table ») : `excluded.c` et `<table>.c` ont celui de leur colonne.
- **`where`** facultatif, mêmes valeurs : faux ou nul, la ligne présente reste telle quelle et rien n'est écrit.
- **Une même instruction ne touche pas deux fois la même ligne** : deux éléments d'un `json_each` (ou deux lignes d'un `select`) de même clé, ou une ligne créée puis retrouvée par l'instruction, donnent `unique_violation`, et toute l'action est défaite. Option la plus stricte (celle de PostgreSQL) plutôt que « le dernier gagne » : un flux qui répète une clé est un flux douteux, et l'ordre du `select` n'est pas toujours celui que l'auteur croit.
- **Exécution** : une lecture de l'index `unique` par ligne proposée, comptée dans `max_rows_read`. La ligne proposée est contrôlée comme une insertion (`not null`, clés étrangères), la mise à jour comme un `update` (index, autres `unique`, clés étrangères modifiées). Tout se fait dans la transaction de l'action : un échec plus loin défait la mise à jour. Les pages en direct et les vues voient la table écrite, comme pour un `update` ; un `where` faux n'écrit rien et ne prévient personne.
- Refusés : `let x = insert ... on conflict ... do update ... returning ...` (E0216 : l'instruction ne crée pas toujours une ligne) ; `in batches` (E0902).

**Contrôle des écritures (E0305).** La mise à jour écrit une ligne existante ; elle suit la promesse de « Contrôle des écritures ». Elle est jugée comme `update T set ... where k1 = v1 and k2 = v2 ...`, où `vi` est la valeur insérée dans la colonne `ki` de la clé. Hors `operator`, elle est couverte si une colonne de la clé reçoit :

- **(A)** `session.user_id` (écrit, ou par `default session.user_id`), la colonne portant un compte ;
- **(C)** un paramètre `:p` que la règle contrôle pour le domaine de la colonne ;
- **(D)** `:x` d'un `let x = insert into D ... returning id` de l'action, la colonne ayant le domaine `D` ;
- **(E)** sous `insert ... select`, la colonne `x.c` d'une table jointe `x` du `select` : soit `x.c` désigne la même ligne que la colonne de la clé (même domaine, en pratique `x.id` sous une clé étrangère vers la table de `x`) et `x` est à l'utilisateur par elle-même (même calcul qu'E0409 depuis le rapport n° 32 : `x.c` est `x.id`, et `x` porte `x.<compte> = session.user_id` ; une chaîne de jointures ne couvre plus rien, un `exists` d'appartenance non plus depuis le rapport n° 33, sauf sur une table d'autorité depuis la section « Tables d'autorité ») ; soit `x.c` est un compte que le `select` égale à `session.user_id` au premier niveau.

Une constante, un calcul, une valeur lue de l'élément d'un flux (`json_text(e.value, ...)`) ou par `let ... = select` ne couvrent rien : sans cette règle, un utilisateur écraserait la ligne d'un autre en insérant une ligne de même clé. La correction proposée d'E0305 propose de mettre le compte dans la clé (`unique (owner, ref)`, en y insérant `session.user_id`) ou la dérogation `unscoped (<table>)` pour une ligne partagée (un catalogue que tous alimentent). `unscoped` suit sa règle habituelle : refusé s'il ne couvre aucune écriture non couverte. La règle vit dans `writes.rs` (`upsert_covered`), avec celle des `update`.

- `lingot access` : ligne `upserts: offers on conflict (owner, ref) do update set price, seen (a row with the same key is updated instead of inserted)`, clé `"upserts"` en JSON (absente sinon). `lingot explain` : ligne `Upsert ...` sous l'`insert` ; la borne `rows read at most` d'une ingestion compte une lecture de plus par élément.
- Aucun code nouveau : E0110, E0202, E0207, E0216, E0219, E0305, E0902.

## Sauvegarde et restauration (7 décembre 2026)

Trois commandes, et une clé de configuration.

| Commande | Effet |
|---|---|
| `lingot backup <app> <fichier>` | Écrit dans `<fichier>` (qui ne doit pas exister) une copie cohérente de la base : un instantané, serveur arrêté ou en marche |
| `lingot restore <app> <fichier>` | Serveur arrêté seulement : remplace la base par la sauvegarde, et garde l'ancienne sous `<base>.before-restore-<instant>` |
| `lingot verify-backup <fichier>` | Contrôle l'intégrité de la sauvegarde ; donne son format de données et les lignes de chaque table |

Serveur en marche, `lingot backup` ne peut pas ouvrir la base : il la demande au serveur par la socket Unix que celui-ci ouvre à côté de la base, `<dossier de path>/.<fichier de path>.sock` (mode `0600`, retirée à l'arrêt propre, remplacée au démarrage si elle reste d'un arrêt brutal). Ce sont les droits du système de fichiers qui authentifient : seul le compte du serveur s'y connecte. Aucun secret, aucun port, aucune route HTTP (la route `POST /_lingot/backup` n'existe plus). Le serveur écrit la sauvegarde dans `backup_dir`, sous un nom imprévisible qu'il choisit (`<name>-<instant UTC>-<16 chiffres hexadécimaux>.redb`), et rend ce nom ; la commande vérifie que c'est un nom de sauvegarde, un fichier ordinaire (pas un lien) dont le dossier canonique est `backup_dir`, puis le déplace sous `<fichier>`. Sinon elle refuse sans rien déplacer (`backup_failed`). Base tenue sans socket (serveur qui vérifie encore sa base après une coupure, `migrate`, `import`, `restore` en cours) : `server_unreachable`. Pas de socket Unix sur le système : `backup_unsupported`. Le dossier de `<fichier>` doit exister (`backup_folder_missing`, vérifié avant toute copie).

Droits : une sauvegarde porte les hachages des mots de passe et la clé du serveur. Chaque sauvegarde et chaque fichier temporaire naissent en `0600`, `backup_dir` est créé en `0700`, une base neuve ou restaurée est en `0600`, l'ancienne base gardée par `restore` aussi. Une base existante lisible par d'autres comptes reste telle, et le serveur le signale au démarrage (`chmod 600`) ; de même un `backup_dir` où le groupe ou les autres peuvent écrire (`chmod 700`, après le rapport n° 35). Les fichiers temporaires `.<nom>.redb.backup-<pid>-<n>` d'une copie interrompue sont retirés de `backup_dir` au démarrage du serveur et par `lingot backup` (processus disparu, ou fichier inchangé depuis une heure).

```toml
[data]
path = "data/app.redb"
backup_dir = "data/backups"   # défaut : `backups` dans le dossier de `path`
```

`backup_dir` : chemin de dossier entre guillemets, non vide, relatif au dossier du processus comme `path` ; ni `/`, ni le dossier du fichier de données, ni ce fichier (E0130).

La sauvegarde porte le format de données et l'empreinte du schéma de la base copiée. `lingot restore` refuse, sans rien changer : un fichier abîmé ou qui n'est pas une base Lingot (`backup_unreadable`), un format plus grand que celui du binaire (`backup_format`), un schéma (tables ou index) autre que celui de la source (`backup_schema` : restaurer avec la source de la sauvegarde, puis `lingot migrate` vers la nouvelle), puis un contenu qui n'est pas celui qu'écrit Lingot (`backup_unreadable` : un arbre attendu absent ou d'un autre type, un arbre multimap, un arbre inconnu, un arbre de table non vide hors du schéma, une ligne illisible, une clé qui n'est pas un identifiant, un identifiant hors de [1, 2^53 - 1], un compteur d'identifiants qui ne dépasse pas chaque ligne de sa table ou qui passe 2^53 (rapport n° 40 : le premier `insert` écraserait une ligne, ou la table n'en accepterait plus), un `not null` nul, une valeur hors de son énumération), une base tenue par un serveur (`data_file_in_use`, de même pour `verify-backup` sur une base tenue). Un format plus petit est admis : le serveur le relève à l'ouverture, comme pour toute base.

`restore` tient le verrou de la base pendant toute l'opération, y compris quand elle n'existe pas : il crée alors une base vide (`0600`) et la tient jusqu'au renommage final. Un serveur qui démarre pendant ce temps échoue (`data_file_in_use`) au lieu de servir une base que le renommage effacerait. Si `path` est un lien symbolique, la restauration se fait à travers le lien : le fichier désigné est remplacé, sur son volume, et l'ancienne base gardée à côté de lui ; un lien pendant est refusé (`data_file_is_link`). La restauration ramène les sessions et jetons de l'instant de la sauvegarde : après une compromission, changer les secrets et révoquer les sessions.

### Export des données (7 décembre 2026)

`lingot export <app> <dossier>` écrit les lignes de la base dans le format que lit `lingot import` : un fichier `<table>.csv` par table, en-tête compris, colonnes dans l'ordre de la source, `id` compris, lignes dans l'ordre des `id`. Valeurs sous leur forme texte (section 3) : `decimal(s)` avec ses `s` décimales, `timestamp` en UTC avec six décimales s'il a une fraction de seconde, énumération par sa valeur, `json` sous sa forme compacte. Un champ vide est `null` ; le texte vide s'écrit `""` ; un champ qui porte une virgule, un guillemet ou une fin de ligne est entre guillemets, `""` pour un guillemet.

Le dossier porte aussi `lingot-export.csv` (en-tête `table,rows,next_id`) : par table, le nombre de lignes et le prochain identifiant. Ce manifeste fait lire le dossier par `lingot import` de façon exacte : un champ vide reste `null` (le défaut ne vaut que pour une colonne absente du fichier), `""` est le texte vide, le compteur d'identifiants reprend sa valeur (les `id` des lignes supprimées avant l'export ne reviennent pas), et une table dont le nombre de lignes n'est pas celui du manifeste, un fichier listé absent ou un fichier non listé sont refusés. Sans manifeste, `lingot import` lit comme avant. Un export importé dans une base vide de la même source redonne les mêmes lignes, valeurs, `id` et compteurs. Depuis le rapport n° 39 (8 décembre 2026), un identifiant vaut au plus 2^53 - 1 (9007199254740991, le plus grand entier qu'un client JavaScript lit exactement dans un nombre JSON) : `lingot import` refuse une valeur d'une colonne `id` au-delà (`invalid value`) et un `next_id` du manifeste au-delà de 2^53 ; une table dont le compteur atteint la borne refuse l'insertion suivante par une erreur. Depuis le rapport n° 40, `lingot import` refuse aussi l'identifiant `0` (colonnes `id` et références, `auth_user` compris : les travaux par lots et les effets lisent `0` comme « sans compte ») ; un paramètre `id` hors de [1, 2^53 - 1] est refusé à l'analyse (400 `invalid_param`), et une écriture qui en met un dans une colonne `id` échoue (`invalid_param`) : l'export d'une application reste importable. Par défense, un `insert` dont le compteur désigne une ligne existante échoue au lieu de l'écraser.

Jamais dans un export : les hachages des mots de passe, les sessions, les jetons d'API, la clé du serveur, le journal, les travaux en attente. `auth_user.csv` porte `id,email,created_at` : les comptes importés n'ont pas de mot de passe et doivent en poser un (par le parcours de l'application, `auth_set_password`). Les fichiers téléversés sont écrits sous `files/` (8 décembre 2026, voir « Import et export des fichiers ») ; le dossier d'export contient donc les images et documents envoyés par les utilisateurs. Ce qu'une application range elle-même dans ses tables (un jeton de réinitialisation, par exemple) est exporté comme toute valeur.

Le dossier ne doit pas exister ou être vide (`export_folder_not_empty`, `export_not_a_folder`), et son parent exister (`export_folder_missing`). L'export s'écrit dans un dossier temporaire voisin (`0700`), fichiers en `0600` synchronisés, puis prend le nom demandé d'un seul renommage : une erreur ne laisse aucun fichier. Il lit un seul instantané : serveur arrêté, la base elle-même ; serveur en marche, une sauvegarde à chaud prise par la socket (voir plus haut) dans `backup_dir`, retirée à la fin. Les écritures du serveur ne sont pas bloquées. La base doit avoir le schéma de la source (`export_schema` : exporter avec la source de la base, ou `lingot migrate`) et un format que le binaire connaît (`export_format`). Autres codes : `data_file_missing`, `export_unreadable`, et ceux de la sauvegarde à chaud.

## Erreurs de formulaire et pages d'erreur (7 décembre 2026)

Deux défauts relevés par le POC du 5 décembre : un gabarit ne savait pas quel champ avait fait échouer un formulaire, ni réafficher ce qui avait été tapé ; une page refusée sortait de la mise en page de l'application.

### Champ en cause et valeurs saisies

```html
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}
<form lingot-action="rename_notebook">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  {{#if request.error_field == 'name'}}<input name="name" value="{{request.input.name}}">{{else}}<input name="name" value="{{notebook.name}}">{{/if}}
  <button>Renommer</button>
</form>
```

Après l'échec d'une action postée par un formulaire, la page de retour (`_back`) lit, une fois, comme `request.error` :

- `request.error_field` (`text`, `null` si inconnu) : le nom du paramètre en cause. Il est connu pour `invalid_param` (paramètre mal formé ou fichier requis absent), `file_empty` et `file_too_large` ; pour un `check ... else 'code'` qui ne lit qu'un paramètre (`length(:name) ...`) ; pour `unique_violation` quand, dans chaque contrainte `unique` que l'action peut violer, une seule colonne hors références (`id` et clés étrangères) reçoit un paramètre (`unique (owner, title)` désigne `title`) ; pour `email_invalid`, `email_taken` (l'adresse) et `password_too_short` (le mot de passe) des appels `auth_*`. Un code que deux instructions attribuent à deux champs différents, un `check` qui lit deux paramètres ou une variable `let`, une contrainte dont deux colonnes reçoivent un paramètre : pas de champ. Calculé à la compilation (`Action::fields`).
- `request.input.<champ>` (`text`) : la valeur envoyée dans ce champ, telle que tapée. Jamais un mot de passe (paramètre `password`, passé comme mot de passe à un appel `auth_*`, ou reçu par un champ `<input type="password">` d'un gabarit, quel que soit son nom ; un `type` lu comme le lit le navigateur ; depuis le rapport n° 35, un `type` en double ou non littéral sur un `<input>` est refusé, E0507), jamais un fichier. Un tel paramètre n'entre pas non plus dans le cookie du message.

Vérifié à la compilation (E0505, aucun code nouveau) : `request.input.<champ>` et `request.error_field == '<champ>'` nomment un champ d'un formulaire `lingot-action` de la page (gabarit, mise en page et inclusions comprises) ; `request.input.<mot de passe ou fichier>` est refusé. `{{request.error_field}}` seul, ou comparé à un chemin, n'est pas contrôlé.

Transport : dans le cookie signé du message (`lingot_flash`, lié à la session ou au cookie anonyme, `HttpOnly`), jamais dans l'URL. La charge signée porte l'instant d'émission : le message est refusé 60 secondes après. Il est à usage unique : la page qui le lit le consomme, et le même cookie renvoyé n'affiche plus rien (le serveur retient les messages lus jusqu'à leur échéance, par navigateur depuis le rapport n° 35 ; un redémarrage les oublie, l'échéance reste). Le cookie reste sous 4 Kio : au-delà de 2 800 octets de message (code, champ et valeurs, comptés tels quels : un texte accentué coûte ses octets UTF-8, sans échappement), une valeur qui ne tient plus n'est pas réécrite (jamais coupée). Le code et le champ sont toujours là. Toute valeur est échappée à la sortie, comme toute interpolation. Si deux formulaires de la page ont un champ de même nom, les deux reçoivent la valeur.

### Pages d'erreur dans la mise en page

Une page d'erreur 4xx est rendue dans le gabarit `layout` de l'application, au même statut et avec les mêmes en-têtes (`X-Lingot-Error`, `Allow`) :

- une page refusée (règle d'une vue : 403 ; `returns one` vide : 404 ; paramètre mal formé : 400 ; `check` d'une vue) : dans le `layout` de cette page ;
- un formulaire refusé par la règle de son action (403) : dans le `layout` de la page d'où il vient (`_back`) ;
- une route inconnue (404, y compris une route `operator` sans le secret, toujours identique à une route inconnue) : dans le `layout` de la page `login_page`, que tout visiteur peut voir.

Le contenu est le titre et la phrase de la page nue (`<h1 data-lingot-status="403" data-lingot-reason="policy">403 Forbidden</h1><p>...</p>`) à la place de `{{> content}}`. Le gabarit est compilé une seconde fois, avec ses seuls `load` (déclaration `layout`, vues `public`, lues pour l'appelant) : rien de la page refusée n'y entre. Un `layout` qui lit un `load` ou un `params` de la page ne peut pas servir ainsi : ses pages d'erreur restent nues, sans erreur de compilation. `request.error`, `request.result` et `request.input` y sont vides, le message éventuel n'est pas consommé. Les modules que la mise en page emploie (composants et `client/`) y sont chargés comme sur une page (31 décembre 2026, #46), sauf le direct.

Restent nues, parce qu'elles ne viennent pas d'une page de l'application ou qu'y rendre la mise en page coûterait une lecture de plus à un client fautif : les 500 (la base vient d'échouer), les refus du protocole (`csrf`, `origin`, 405, 413, 415, corps mal formé), les téléchargements (`download`), les fichiers `static/` absents, et tout ce qui est sous `/api/` (JSON). ~~Pas de gabarit d'erreur propre à l'application.~~ Révisé le 9 décembre 2026 (réécriture de lingot.run) : un site public veut une page 404 à lui, dans sa langue. `templates/404.html`, facultatif, remplace la phrase de Lingot pour une route inconnue (section « Sites publics », « Page introuvable »).

### Aucune table d'appartenance ; suites d'effet ; budget d'un `or` (7 décembre 2026, après le rapport n° 33)

Le testeur a rattaché des lignes à la liste d'un autre compte et **écrasé** ses lignes par `on conflict ... do update`, en passant par le bras `exists` de la règle « à l'utilisateur par elle-même » : la chaîne `parent` du rapport n° 32 déplacée dans un `exists`, une table d'épingles que tout compte remplit (proposée par la correction d'E0409 elle-même), la table écrite. Lingot ne peut pas savoir quelle table d'appartenance porte une autorité : `insert` n'est pas contrôlé, une table que l'utilisateur remplit lui-même suffisait à « lier ».

- **Règle (E0409 et cas (E) de la mise à jour sur conflit).** (Assouplie le même jour par « Tables d'autorité » : un `exists` corrélé sur la clé, depuis une table d'autorité, lie de nouveau.) Une table lue par une ingestion `json_each`, ou la table `x` dont `x.id` couvre la clé d'un upsert, n'est liée que si elle porte elle-même, au premier niveau (`where` ou `on` d'une jointure interne), `colonne de compte = session.user_id` (pour `auth_user` : `u.id = session.user_id`). Aucun `exists` ne lie, quelle que soit la table corrélée. Un `exists` reste permis comme filtre.
- **Ressource partagée** (une table sans colonne de compte : un tableau dont les membres sont dans une autre table, un catalogue) : deux voies seulement. Le flux est de confiance : action `operator`. Ou l'action déclare la table : `policy a: authenticated unscoped (boards);`. Comme pour E0305, `lingot access` liste l'action en tête, sous `review first` (``actions with `unscoped` writes``), et la ligne `unscoped: boards`. L'auteur répond alors lui-même du contrôle (un filtre de rôle dans un `exists`, par exemple) : Lingot ne vérifie rien sur cette table.
- `unscoped (t)` pour E0409 ne vaut que pour une table **sans** colonne de compte (sinon E0409 demande de la comparer), jamais dans une action `public` (pas d'utilisateur : E0409). Refusé s'il est inutile (E0305 « remove it from `unscoped` »), comme toute dérogation. Pour une mise à jour sur conflit, la table écrite se déclare à part : `unscoped (boards, cards)`.
- **Corrections proposées.** Celles d'E0409, d'E0223 (`json_id` hors de sa place) et d'E0305 pour un upsert ne proposent **jamais** d'`exists` sur une table d'appartenance : la colonne de compte si la table en a une ; sinon `operator` ou `unscoped (t)`, avec l'avertissement que l'auteur répond alors du contrôle. La correction d'E0409 pour `auth_user` est `u.id = session.user_id` (avant : un `exists` absurde sur une table quelconque). Celle pour une table de membres à rôle ne liste plus de rôles.
- **Clé d'une autre table dans un upsert (E0205).** La règle « Clé d'une autre table » vaut aussi pour le `set` de `do update` : `set book_id = excluded.list_id`, `set book_id = e2.list_id`, `set list_id = session.user_id`, `set list_id = e2.id` sont des E0205. Le domaine d'une variable survit à un agrégat et à un calcul : `let v = select max(l.id) ...`, `min`, `coalesce(x.id, ...)`, `case`, et `select coalesce(max(y.id), :b)` dans un `insert ... select`.
- **Suite d'effet (budget d'octets JSON).** La suite `then` (ou `else`) d'un effet s'exécute pour l'opérateur, sans utilisateur, mais son document vient d'un tiers : le budget d'octets JSON (64 Mio) s'applique à elle même quand l'action est `operator`. L'exemption de l'opérateur ne vaut que pour les requêtes portant le jeton opérateur, dont l'appelant est l'auteur. Au-delà : le travail finit `failed` (`action ... failed: too_costly`), rien n'est écrit. Le budget de lignes, lui, reste celui de l'opérateur (aucun) : une ingestion `operator` corrélée sur beaucoup de lignes reste à éviter (recette `flux`).
- **`or` de vues.** Quand un paramètre est mal formé ou inconnu, les règles des vues d'un `or` se jugent avec **un seul** budget pour la requête (avant : un budget neuf par vue, jusqu'à quatre). Budget épuisé : 400 `too_costly`, comme sur la voie ordinaire.
- **`excluded.id`** donne E0216 avant tout contrôle de type ou de domaine (`set seen = excluded.id` donnait E0205). Une sous-requête `(select ...)` dans `set` donne E0404, comme partout dans une action ; `exists` et `array` donnent E0216.
- **Limite connue : toute colonne de compte de la clé couvre.** `msgs (sender, recipient, unique (recipient, ref))` : `insert ... values (...) on conflict (recipient, ref) do update set body = excluded.body, sender = session.user_id` est couvert par `recipient` (A) ; le destinataire réécrit le message et s'en attribue l'envoi. C'est la règle de tout `update` (`where recipient = session.user_id`) et la limite « la valeur écrite n'est pas contrôlée » ; la recette `upsert` le dit.
- **Limite connue : une ingestion ne contrôle que les tables qu'elle lit.** (Levée après le rapport n° 37 quand l'application garde la table écrite : voir « Ligne déposée dans un conteneur gardé ».) `insert into items (list_id, ...) select :list_id, ... from json_each(...)` sous `authenticated` compile : c'est la limite « `insert` n'est pas contrôlé », multipliée par le nombre d'éléments. Pour rattacher à un conteneur, joindre sa table et la lier : `join lists x on x.id = :list_id where x.owner = session.user_id`.


### Tables d'autorité (7 décembre 2026, question ouverte du rapport n° 33)

**Défaut.** `policy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id)` « contrôlait » `:list_id` pour `lists` (cas (C)), alors que chacun écrit `parent` librement : l'attaquant crée une liste à lui dont `parent` désigne la liste d'un autre, puis met à jour, supprime ou écrase (`on conflict ... do update`) chez l'autre. Une table d'appartenance ne prouve rien si n'importe qui peut y écrire la référence. Cette section remplace, pour la règle d'accès, (B), E0409 et le cas (E) de l'upsert, les formulations antérieures (annotées).

**Colonne identifiante** : une colonne autre que `id` qui porte `references T(id)` (domaine `T`), ou une colonne de compte `id ... default session.user_id` (domaine `auth_user`). La clé `id` est toujours de confiance : Lingot l'attribue.

**Colonne de confiance.** `M.c`, de domaine `D`, est de confiance si **chaque** écriture de `M.c` dans l'application (toute action : `insert ... values`, `insert ... select` y compris sous `json_each`, `update ... set`, `set` d'un `do update` ; un `insert` écrit toutes les colonnes, défauts compris) met une valeur **sûre pour `D`** :

- `null` ;
- `:x` d'un `let x = insert into D ... returning id` de la même action (`auth_signup` pour `auth_user`) ;
- un `:p` que la règle de l'action contrôle pour `D` (au sens de « La règle contrôle `:p` », avec les colonnes de confiance) ;
- `session.user_id`, si `D` est `auth_user` ;
- `x.id`, ou une colonne de confiance `x.c`, d'une ligne `x` que l'instruction atteint : liée à l'utilisateur, ou désignée par `x.id = :p` (ou une clé étrangère `= :p`), `:p` contrôlé ; dans un `update` ou un `do update`, une colonne de confiance de la ligne écrite ; `excluded.c` suit la valeur proposée (précisé après le rapport n° 36 : la colonne doit désigner une ligne de `D`, et une colonne `id` sans `references` n'est jamais sûre ; voir « Après le rapport n° 36 ») ;
- (rapport n° 69, 14 décembre 2026) `x.c`, colonne identifiante de domaine `D` d'une ligne `x` que l'instruction lit par sa clé (`where x.id = :p`), quand **la règle de l'action prouve cette ligne et cette colonne** : un `exists` non nié de la règle lit la même table par la même clé (`y.id = :p`, même paramètre) et relie `y.c` à l'utilisateur, par une jointure du même `exists` (`join members m on m.board_id = y.board_id ... and m.user_id = session.user_id`) ou par un `exists` imbriqué (`and owns(y.board_id)`), sur des colonnes de confiance. Dans chaque branche d'un `or` (ou un rôle global prouvé) ; il suffit d'un terme d'un `and`. La colonne `x.c` elle-même n'a pas à être de confiance : la règle vient de l'éprouver pour cette ligne. Jamais pour `auth_user`. C'est l'approbation d'une demande par son `id` : `insert into members (board_id, user_id) select r.board_id, r.user_id from requests r where r.id = :req` sous `policy approve: exists (select 1 from requests r where r.id = :req and owns(r.board_id));` ;
- `coalesce` ou `case` dont chaque valeur est sûre.

Une action `operator` appelée par le jeton de l'opérateur écrit ce qu'elle veut (l'opérateur en répond), et `lingot import` ne passe par aucune action : ni l'une ni l'autre n'écarte une colonne. (Resserré après le rapport n° 35 : une action `operator` lancée par le code, suite d'effet ou `schedule`, n'est pas l'opérateur ; voir « Après le rapport n° 35 ».) **Colonne de compte** (`D = auth_user`) : une autre valeur (`:other`) est admise si l'écriture est *ancrée* par une référence contrôlée de la même ligne : dans un `insert` (ou la clé d'un `do update`), une autre colonne identifiante, de domaine autre qu'`auth_user`, reçoit une valeur sûre non nulle (le propriétaire du carnet ajoute un membre : `insert into members (notebook_id, user_id) values (:nb, :who)`, `:nb` contrôlé) ; dans un `update`, la ligne écrite est désignée par `colonne = :p` sur une colonne de domaine autre qu'`auth_user`, `:p` contrôlé ou créé, ou liée par un `exists` (B). `update members set user_id = :who where user_id = session.user_id` (un membre cède sa place) écarte `members.user_id`. (Resserré après le rapport n° 36 : l'ancrage ne vaut plus que pour un `insert` ; un `update` ou un `do update` n'y écrit que `session.user_id` ou `null`.)

**`unscoped`.** Dans une action qui porte `unscoped (M)`, les colonnes identifiantes de `M` qu'un `update` ou un `do update` écrit ne sont jamais sûres : l'auteur a renoncé au contrôle des lignes écrites. Un `insert` de cette action est jugé comme tout `insert` (la dérogation ne vise que les lignes existantes).

**Point fixe.** « Sûre » dépend des colonnes de confiance. Lingot calcule le **plus grand** point fixe : toutes les colonnes de confiance au départ, puis il retire à chaque tour celles qu'une écriture non sûre écarte, jusqu'à stabilité. Le plus petit point fixe (partir de rien) est plus strict, mais il refuse l'application de référence figée : `share_list` y ajoute un membre sous `owns_list(:list_id)`, qui lit `members` elle-même. Le plus grand reste juste, par récurrence sur l'histoire de la base : toute écriture passe par une action contrôlée au moment où elle a lieu (un seul fil écrivain, la règle lue dans la même transaction ; pour un travail par lots, rejugée dans la transaction de chaque lot), par une action lancée par le code dont chaque valeur écrite dans une colonne identifiante vient elle-même d'une écriture contrôlée, ou par l'opérateur (son jeton, `lingot import`) ; la première ligne de `members` d'une liste vient de l'action qui la crée (`returning id`), chaque suivante d'un membre qui l'était déjà. Une table qui ne se justifie que par elle-même, sans première ligne possible, ne donne rien à personne. Le coût : une colonne qu'aucune action n'écrit est de confiance (l'opérateur seul la remplit).

**Emploi.**

- **Règle d'accès** (bras `exists`) : on part des tables liées à l'utilisateur (`colonne de compte = session.user_id`, la colonne étant de confiance), puis on suit les égalités entre colonnes de même domaine : de `u`, atteinte, à `v` par `u.a = v.b` si `u.a` est de confiance (c'est ce que la ligne de l'utilisateur affirme désigner ; `v` dont la clé étrangère désigne `u` est un contenu de `u`, la clé `id` étant toujours de confiance). L'égalité `colonne = :p` compte sur une table atteinte et une colonne de confiance. `mine.parent = :list_id` ne contrôle plus rien si une action écrit `parent` librement.
- **(B)** : la corrélation compte si la colonne du côté de l'`exists` est de confiance et sa table atteinte. (A) (`colonne = session.user_id` sur la ligne écrite elle-même) reste admise sans condition : elle n'affirme rien d'une autre ligne.
- **E0409 et cas (E) de l'upsert** : une table lue par une ingestion (ou `x` dont `x.id` couvre la clé d'un upsert) est liée par sa colonne de compte, comme avant, **ou** par un `exists` non nié de premier niveau corrélé sur sa clé (`m.list_id = x.id`), la table corrélée étant atteinte par des colonnes de confiance. Une corrélation sur une autre colonne que la clé, une chaîne de jointures, une jointure de la table de membres ne lient toujours pas.
- `auth_set_password`, `auth_revoke_tokens` : inchangés (le compte ne se désigne que par l'identité).

**Messages.** Quand une règle échoue parce qu'une colonne n'est pas de confiance, l'erreur (E0305 ou E0409) le dit et nomme l'écriture fautive : `the row is tied to the user only through `lists.parent`, which any user may write freely, so it proves nothing: action `new_list` (actions.lingot:3) writes `:parent` into `lists.parent`, a value its policy `authenticated` does not control for `lists``. La correction commence par contrôler cette écriture (`in action `new_list`, check the value written into `lists.parent`: for example `policy new_list: exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id);``), puis donne les voies habituelles.

**`lingot access`.** Une section `authority` liste les colonnes identifiantes : `trusted: lists.owner, members.list_id, ...`, puis une ligne `not trusted: <table>.<colonne>: <écriture qui l'écarte>` par colonne écartée. Sous `review first`, la ligne `columns a policy cannot rely on, written freely (see `authority`)` les nomme. En JSON, une entrée par colonne : `{"name":"lists.parent","kind":"authority","trusted":false,"why":"..."}`.

**Limites connues.**

- (Levée le 7 décembre 2026 : voir « Colonnes de rôle ».) Seules les colonnes identifiantes sont suivies. Une colonne d'énumération lue par la règle (`m.role in ('owner', 'write')`) n'est pas contrôlée : un membre qui réécrit son propre rôle (`update members set role = :r where user_id = session.user_id`) passe. C'est la limite « la valeur écrite n'est pas contrôlée » d'E0305.
- (Levée le 7 décembre 2026 : voir « Droits dérivés ».) Une autorité dérivée survit au retrait de celle dont elle vient : une entrée créée dans une liste dont on était membre reste à soi après le retrait, et une règle qui s'appuie sur la table des entrées en tire encore un droit. Une règle s'appuie sur la table qui porte l'autorité (les membres), pas sur un contenu.
- Le calcul est fait sur toute l'application : ajouter une action qui écrit librement une colonne peut faire refuser une règle d'une autre action. L'erreur nomme alors l'action ajoutée.
- `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes) : leurs tables de membres ne sont écrites que par la création du conteneur (`returning id`) et par un membre ou un propriétaire, et les colonnes qu'elles écartent (`demo/fil` : `posts.reply_to`, `likes.post_id`, `feed.post_id`... ; `reference/reservations` : `bookings.service_id`, `bookings.code_id`...) ne servent à aucune règle.

### Après le rapport n° 35 (7 décembre 2026)

Contre-essai des tables d'autorité et de la sauvegarde. Ce qui suit prévaut sur les formulations antérieures (annotées).

**Action `operator` lancée par le code (H1).** La neutralité de l'opérateur, pour les tables d'autorité, ne vaut que pour une requête qui porte le jeton de l'opérateur et pour `lingot import`. Une action `operator` que le code lance (suite `then` ou `else` d'un effet, action planifiée par `schedule`) n'est pas l'opérateur : ses valeurs viennent des utilisateurs. Chacune de ses écritures dans une colonne identifiante doit mettre une valeur sûre, et ces règles s'appliquent :

- Elle n'a pas d'utilisateur : aucune ligne n'y est « atteinte ». Une colonne lue n'y est sûre que si c'est la clé `id` ou une colonne de confiance (`insert into members ... select r.list_id ... from requests r` : sûre seulement si `requests.list_id` est de confiance). (Remplacé après le rapport n° 36 : une ligne y est atteinte seulement depuis une racine sûre ; `r` choisie librement ne l'est jamais.)
- Un paramètre d'une suite d'effet n'est sûr pour `D` que si l'argument de la suite est `null`, ou un paramètre de l'effet que **chaque** `perform` de cet effet remplit, dans l'action qui l'inscrit, d'une valeur sûre pour `D` dans cette action (un paramètre que sa règle contrôle, une clé créée, `session.user_id` pour un compte). La valeur est suivie à travers les suites qui lancent à leur tour un effet (huit étapes au plus, au-delà : non sûre). Un littéral, `response.status`, `response.body`, `response.json`, un défaut : non sûrs. Une action `operator` appelée par le seul jeton, qui fait `perform`, passe des valeurs neutres.
- Un paramètre d'une action planifiée n'est jamais sûr (il prend son défaut).
- Une action `operator` à la fois appelable par le jeton et lancée par le code suit la règle stricte.
- L'erreur (E0305 ou E0409 de la règle qui s'appuie sur la colonne) nomme l'écriture et le chemin d'invocation : `action `joined` (zz.lingot:13) writes `:list_id` into `members.list_id`: action `joined` runs as the `then` of effect `notify_join`, without the operator token, so it vouches for nothing: `:list_id` is `list_id` of the effect, and action `request_join` performs `notify_join` with `list_id => :list_id`, a value its policy `authenticated` does not control for `lists``. Pour une action planifiée : `runs on its `schedule`, without the operator token`. La correction vise l'action qui fait `perform` (contrôler la valeur passée) ou l'action planifiée (ne recopier qu'une colonne de confiance ; après le rapport n° 36 : n'écrire que `null` ou une clé qu'elle crée, et, dans une chaîne de suites, l'action qui a fait le premier `perform`).

**Messages : toutes les écritures, la cause première (M3).** Quand une règle échoue parce qu'une colonne n'est pas de confiance, l'erreur nomme, pour cette colonne et pour les autres colonnes identifiantes écartées de la même table, chaque écriture qui l'écarte (les trois premières, puis leur nombre), et remonte aux **causes premières** : les écritures non sûres même quand toutes les colonnes sont de confiance (premier tour du point fixe). Une écriture qui n'est non sûre que parce qu'une autre colonne a été écartée (le propriétaire qui invite `:who`, ancré par `members.list_id` devenu non sûr) est nommée comme conséquence, jamais comme cause : `that is unsafe only because another column is not trusted, and the cause is: action `join_signup` (zz.lingot:3) writes `:l` into `members.list_id`, a value its policy `public` does not control for `lists``. La correction ne vise que les causes premières (et une action lancée par le code qui recopie une colonne écartée), jamais l'écriture légitime écartée par contrecoup : appliquée telle quelle, elle compile et l'invitation par le propriétaire continue de marcher. `lingot access` (`not trusted: ...`) donne le même texte.

**`in batches` : règle rejugée à chaque lot (M1).** Le travail garde aussi les paramètres que lit la règle d'accès de l'action. Avant chaque lot, dans la transaction du lot, la règle est rejugée pour le compte d'origine, à l'heure du lot. Si elle ne tient plus (membre retiré, liste supprimée, compte supprimé), le travail est clos `failed`, raison `forbidden`, sans écrire ce lot ; les suivants de la même exécution aussi ; les lots déjà validés restent. Un membre retiré pendant son travail n'écrit plus une ligne et ne copie plus rien de ce qui est écrit après son retrait. Le propriétaire de la ligne arrête donc le travail d'un autre en lui retirant le droit. Une exécution `operator` (jeton, planification, suite d'effet) n'a pas d'utilisateur : rien à rejuger. Une empreinte d'instruction change (les valeurs gardées en font partie) : les travaux en attente d'une version précédente sont clos `failed: no longer declared` à la mise à jour. L'utilisateur qui a lancé un travail n'a pas de route pour l'arrêter lui-même (seul l'opérateur : `DELETE /_lingot/jobs/batches/{id}`).

**Usage unique du message, par navigateur (M2).** Le serveur retient, jusqu'à leur échéance, les messages lus **par navigateur** (empreinte HMAC du cookie de session ou du cookie anonyme), au plus 4 par navigateur, dans deux réserves de 100 000 navigateurs, l'une pour les sessions, l'autre pour les visiteurs anonymes. Pleine, une réserve oublie d'abord les navigateurs dont les messages sont échus (dernier passage il y a plus de 61 s), puis celui qui a lu le moins récemment. Un message n'est jamais refusé parce que la table est pleine, et un flot anonyme n'évince aucune session : l'erreur de formulaire et le jeton d'API d'une session s'affichent une fois, quoi que fasse un client anonyme. Limites : un flot de cookies anonymes distincts peut évincer l'entrée d'un autre visiteur anonyme, dont le message reste affiché mais pourrait se relire une fois avant l'échéance (le rejeu exige son cookie `HttpOnly`) ; un navigateur qui lit plus de 4 messages en 60 s perd l'usage unique des plus anciens ; plus de 100 000 sessions qui lisent un message en une minute évinceraient de même des sessions (corrigé après le rapport n° 36 : la limite de connexion ne compte que les échecs, et une session sert trente jours ; un compte a au plus 50 sessions) ; un redémarrage oublie tout, l'échéance reste.

**Champ mot de passe (B3).** La valeur de l'attribut `type` d'un `<input>` est lue comme la lit le navigateur : nom d'attribut et valeur sans casse, espaces de bord ignorés, références HTML décodées (`&#112;`, `&#x70;`, `;` final facultatif ; `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`). Une référence que Lingot ne reconnaît pas fait compter le champ comme `password`. Un `<input>` porte au plus un `type`, écrit en littéral : un second `type` (le navigateur garde le premier) ou un `type` qui contient `{{...}}` est refusé (E0507, « keep a single `type` attribute » ; « write the type as a literal », deux `<input>` dans `{{#if}}` et `{{else}}` pour deux sortes de champ).

**Sauvegarde (B4, B5).** Pendant la copie, le serveur envoie une ligne `wait` toutes les dix secondes ; `lingot backup` abandonne après 30 secondes sans un octet, dans un sens ou dans l'autre (après le rapport n° 36 : sans une ligne entière) (`server_timeout`, rien n'est déplacé), au lieu d'attendre sans fin une socket muette ou un serveur bloqué. Un `backup_dir` existant où le groupe ou les autres comptes peuvent écrire (`0777`, `0775`, `1777`...) est signalé au démarrage du serveur, comme une base lisible par d'autres (`chmod 700 <dossier>`), et n'est pas changé.

**Limites mesurées, précisées (B1, B2).** Elles restent ; voici exactement ce qu'elles permettent.

- **Rôle.** (Levée le même jour : voir « Colonnes de rôle ».) Seules les colonnes identifiantes sont suivies ; une colonne d'énumération lue par une règle (`m.role = 'owner'`, `m.role in ('editor', 'owner')`) ne l'est pas. Si l'application contient une action qui laisse un membre réécrire le rôle de sa propre ligne (`update members set role = :role where list_id = :list_id and user_id = session.user_id`, sous `is_member(:list_id)`), une lectrice se donne `owner` : toute règle qui lit le rôle la croit. Mesuré : elle écrit, retire le propriétaire de sa propre liste (`unshare` sous `owns`), qui ne lit plus rien, puis supprime la liste. `lingot check` et `lingot access` ne signalent rien. De même, une invitation sous une règle de rôle ne borne pas le rôle donné, sauf `check` (un éditeur qui invite sous `is_editor` peut inviter un `owner`). Sans action qui écrit le rôle hors de l'invitation par le propriétaire, ce qui est le cas des applications de référence, la limite ne s'ouvre pas. À l'auteur : n'écrire le rôle que dans une action dont la règle porte sur une autre ligne que celle écrite (le propriétaire), et borner les valeurs par `check`.
- **Autorité dérivée.** (Levée le même jour : voir « Droits dérivés ».) « De confiance » dit que chaque valeur était contrôlée **quand elle a été écrite**, pas qu'elle l'est encore. Une table de contenu écrite sous une règle de membre (`pins (owner default session.user_id, list_id references lists)`, `pin` sous `is_member(:list_id)`) a une colonne `pins.list_id` de confiance ; une règle qui s'appuie sur elle (`exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)`) donne encore la lecture et l'écriture après le retrait du membre, tant que l'épingle existe. Mesuré : l'ancienne membre lit les entrées et en réécrit une. Rien ne retire l'épingle quand l'appartenance disparaît, et Lingot ne distingue pas une table de contenu d'une table d'autorité. À l'auteur : une règle s'appuie sur la table qui porte l'autorité (les membres), jamais sur un contenu créé grâce à elle.

Tranche proposée pour les traiter : `docs/08`, « Après le rapport n° 35 » ; la limite « Rôle » est levée par « Colonnes de rôle » (même jour), « Autorité dérivée » par « Droits dérivés » (même jour).

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, mêmes colonnes de confiance) : aucune n'a de suite d'effet qui écrive une colonne identifiante, et la seule action planifiée (`reference/reservations`, `run_jobs`) n'écrit que des colonnes qu'aucune règle n'emploie.

### Après le rapport n° 36 (7 décembre 2026)

Contre-essai des corrections du rapport n° 35. Ce qui suit prévaut sur les formulations antérieures (annotées). Principe : **une valeur n'est sûre pour le domaine `D` que si elle est atteinte depuis une racine sûre par des colonnes de confiance de domaine `D`.**

**Domaine d'une valeur lue (HA).** Une colonne lue n'est sûre pour `D` que si elle désigne une ligne de `D` : `x.id` d'une ligne `x` de la table `D`, ou une colonne de confiance `references D(id)` (pour `auth_user`, aussi une colonne de compte `default session.user_id`). Une colonne `id` sans `references` n'a pas de domaine : Lingot ne suit pas ses écritures, elle n'est donc jamais sûre, ni de confiance. Avant, `insert into members (list_id, ...) select b.target ... from bookmarks b where b.owner = session.user_id` passait, `bookmarks.target` étant écrite librement : Mallory devenait `owner` de la liste de Bob (le défaut existait depuis l'introduction des tables d'autorité). L'erreur le dit : `` `bookmarks.target` has no `references`, so it designates no row of `lists` ``, et propose de déclarer `target id references lists(id) on delete cascade`, puis de contrôler la valeur qu'on y écrit.

**Ligne atteinte : une seule notion (H1 contourné).** Une ligne `x` de la requête d'une écriture est atteinte si :

- une égalité de premier niveau `x.id = :p` ou `x.fk = :p` la désigne, `:p` sûr pour ce domaine (autre qu'`auth_user`) : un paramètre que la règle contrôle, la clé d'une ligne créée par l'action, ou, dans une action lancée par le code, un paramètre de suite suivi jusqu'à des `perform` qui le contrôlent ;
- ou, avec un utilisateur, une colonne de compte de confiance de `x` est égale à `session.user_id` ;
- ou, de proche en proche, une égalité `u.a = x.b` entre colonnes de même domaine la relie à une ligne `u` atteinte, `u.a` étant de confiance (ou la clé).

Une action lancée par le code (suite `then`/`else`, `schedule`, lot d'une telle action) n'a pas d'utilisateur : ses seules racines sont ses clés créées et ses paramètres de suite sûrs. Une ligne choisie librement n'y est pas atteinte, quelle que soit la confiance de ses colonnes : `from requests r join lists l on l.id = r.list_id` (`r` n'est désignée par rien, et `r.list_id` est écrite librement), `where m.id = :list_id` (une valeur sûre pour `lists` ne désigne pas une ligne de `members`), `join lists l on l.id = json_id(e.value, '/list_id')` sous `json_each(:resp, ...)` (une réponse de partenaire n'est jamais une racine sûre), `join auth_user u on u.id = :uid`. Une action planifiée ne recopie donc plus une colonne d'une ligne qu'elle choisit : sans racine, elle n'écrit dans une colonne identifiante que `null` ou une clé qu'elle crée. Le propriétaire ajoute un membre par sa propre action, ou par une suite dont la valeur est suivie jusqu'à son `perform` (`select x.id, :uid from lists x where x.id = :list_id`, `:list_id` contrôlé au `perform`). La correction proposée ne pousse plus vers une recopie : « without a user, only `null`, the `id` of a row it creates, or a trusted column of a row designated by that `id`, is safe there ». Les actions ordinaires suivent la même définition, inchangée pour elles (leur racine est `session.user_id` et les paramètres que la règle contrôle).

**Réattribuer une ligne (MA).** Un `update` ou un `do update` qui écrit la colonne de compte d'une table avec autre chose que `session.user_id` (ou un `:p` que la règle égale à `session.user_id`, le compte créé par `auth_signup`, `null`) écarte cette colonne : réattribuer une ligne existante n'est jamais une preuve, même désignée par une référence contrôlée. `update members set user_id = :who where list_id = :list_id and role = 'owner'` sous `is_member(:list_id)` (une lectrice donnait la ligne du propriétaire à un complice) écarte `members.user_id`, et toute règle qui s'y appuie est refusée. `set c = excluded.c`, `c` dans la clé du conflit, ne change rien et n'est pas jugé. Un `insert` reste jugé par l'ancrage (le propriétaire ajoute un membre). `operator` appelée par le jeton et `lingot import` n'écartent rien. `lingot access` liste l'écriture sous `not trusted` (« an `update` that gives a row to another account proves nothing »).

**Chaîne de suites : la cause première (MB).** Quand la valeur traverse des suites qui la passent telle quelle, l'erreur remonte jusqu'à l'action qui a fait le premier `perform` avec la valeur libre et la nomme : `` `:list_id` is `list_id` of the effect, passed on by action `a1`, and action `start` performs `e1` with `list_id => :list_id`, a value its policy `authenticated` does not control for `lists` ``. La correction vise `start` ; appliquée telle quelle, elle compile (jamais une règle sur une suite `operator`, qui donnerait E0801). Au-delà de huit effets, l'erreur le dit : `` which comes through more than 8 effects that launch one another: Lingot follows a value through 8 at most ``, et propose de raccourcir la chaîne.

**Suivi des suites linéaire (BB).** Le suivi d'un paramètre de suite est mémoïsé par action, paramètre, domaine et profondeur, à chaque tour du point fixe, et les `perform` sont indexés par effet : huit effets en chaîne, dix `perform` par action se vérifient en quelques millisecondes (79 s avant).

**Sessions par compte (BA).** Un compte a au plus **50** sessions ouvertes (`MAX_SESSIONS_PER_USER`) : à la cinquante et unième connexion, la plus ancienne est fermée. La limite de connexion ne compte que les échecs, et une session sert trente jours : sans cette borne, un seul compte ouvrait plus de 100 000 sessions en dix minutes et évinçait, dans la réserve des messages lus, l'entrée d'une autre session. Il faut désormais 2 000 comptes pour remplir cette réserve. Les sessions ouvertes avant cette version ne sont pas comptées (elles expirent dans les trente jours).

**Dossier de données (BC).** Un dossier du fichier de données où le groupe ou les autres comptes peuvent écrire (`0777`, `0775`, `1777`...) est signalé au démarrage de `serve` et `dev` (`chmod 700 <dossier>`), comme `backup_dir`, et n'est pas changé : un autre compte pourrait y mettre son propre fichier à la place de la base, de la socket de sauvegarde ou du dossier de sauvegarde. Le mode affiché garde le bit collant (`1777`).

**Délai de `lingot backup` (BD).** Chaque ligne du protocole doit arriver **entière** en 30 secondes (avant : 30 secondes sans un octet, qu'une socket qui envoie un octet toutes les 20 s tenait sans fin). Limite : une socket du même compte qui envoie `wait` toutes les dix secondes tient la commande sans fin, comme une longue sauvegarde légitime.

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, mêmes colonnes de confiance, même rapport `lingot access`).

### Ligne déposée dans un conteneur gardé (7 décembre 2026, après le rapport n° 37)

**Défaut.** E0305 ne jugeait pas les `insert`. `action add_any(l id, t text) as begin insert into entries (list_id, title) values (:l, :t); end;` sous `authenticated` compilait dès qu'aucune règle ne s'appuyait sur `entries.list_id` : Mallory déposait des lignes dans la liste privée de Bob, que la vue `entries_of` (règle `is_member(:list_id)`) montrait à chaque membre ; elle ne pouvait plus les retirer, en déposait 10 000 par requête sous `json_each` (la vue `limit 100` n'affichait plus les entrées de Bob) et réservait une clé `unique (list_id, ref)` chez lui. Cette section prévaut sur « La valeur écrite n'est pas contrôlée » et « `insert` n'est pas contrôlé » (« Limites connues » d'E0305), et sur « une ingestion ne contrôle que les tables qu'elle lit », pour le cas qu'elle décrit.

**Règle (E0305).** Dans une action qui n'est pas neutre (tout sauf `operator` appelée par le seul jeton ; les actions lancées par le code sont comprises), un `insert` (`values`, `select`, `json_each`, partie insertion d'un `on conflict ... do update`) qui met dans une colonne identifiante `M.c`, de domaine `D`, une valeur **non sûre** pour `D` (au sens de « Tables d'autorité » et « Après le rapport n° 36 » : ancrage d'un compte compris) est refusé si l'application **garde `M` par `c`**, et si `D` est autre qu'`auth_user` ou si `c` est une colonne de compte `default session.user_id`.

**`M` gardée par `c`.** Une lecture faite derrière une règle atteint une ligne de `M` **par `c`**, depuis une racine sûre de sa règle. Lectures : une vue (une page et une mise en page ne lisent que par des vues), chaque `exists` d'une règle d'accès de vue ou d'action (prédicats développés), chaque `let ... = select` et `insert ... select` d'une action ; pas les lignes visées par un `update` ou un `delete`. Une règle `public` ou `operator` ne garde rien. Dans la requête et ses sous-requêtes (`exists` non niés de premier niveau, `array`, valeur), une égalité de premier niveau :

- `M.c = :p`, `:p` contrôlé pour `D` par la règle de la lecture ;
- `M.c = session.user_id`, `c` étant une colonne de compte `default session.user_id` ;
- `M.c = u.k`, `u.k` de confiance et désignant une ligne de `D` (`u.id`, ou `references D(id)`), `u` atteinte depuis une racine (un paramètre contrôlé, une colonne de compte égale à `session.user_id`) **sans passer par la ligne de `M`**, de proche en proche par des colonnes de confiance ;

et la ligne de `M` n'est atteinte **que par `c`** : une ligne déjà à l'utilisateur par une autre racine (`mine.owner = session.user_id and mine.parent = x.id`) n'est pas rangée par `c`. Une ligne de membre (`m.user_id = session.user_id`) relève donc des tables d'autorité, pas de cette règle.

Depuis le 8 décembre 2026, une lecture est aussi lue **à toute profondeur** : chaque `exists` (nié ou non) et chaque sous-requête de ses conditions, sous `or`, `case`, `not`, et dans les requêtes imbriquées (`select x.id from lists x where x.id = :l and (x.name = 'a' or exists (select 1 from flags f where f.list_id = x.id))` garde `flags` par `list_id`) ; les colonnes gardées des deux lectures, de premier niveau et profonde, se réunissent.

Le contrôle d'un paramètre par la règle de la lecture se juge comme si toutes les colonnes étaient de confiance (l'intention de l'auteur : une table de membres écrite librement ne fait pas disparaître la garde qu'elle devait porter). Une chaîne d'égalités, elle, ne passe que par des colonnes de confiance : un conteneur atteint par une colonne que chacun écrit librement est choisi librement (`array(select ... from bookings x where x.service_id = s.id)`, `s` atteint par `b.service_id` d'une réservation à soi, ne garde pas `bookings.service_id`).

**Seule issue sans contrôler la valeur : `unscoped (D)`** sur l'action (`policy ask: authenticated unscoped (lists);`, `unscoped (auth_user)` pour une colonne de compte) : « tout compte peut déposer dans toute ligne de `D` » (une demande d'adhésion, une boîte de dépôt). `lingot access` la liste sous `review first`. Refusée si elle ne couvre rien (« remove it from `unscoped` »), comme toute dérogation ; une action `operator` lancée par le code n'en a pas.

**Message.** L'erreur nomme l'écriture et la lecture qui garde : `` action `add_any` (app.lingot:3) writes `:l` into `entries.list_id`, a value its policy `authenticated` does not control for `lists`, and view `entries_of` keeps the rows of `entries` of a row of `lists` behind its policy `is_member(:list_id)` (by `entries.list_id`): the row would land in a row of `lists` of another user ``. La correction contrôle la valeur comme le fait la lecture, en ajoutant sa règle (paramètre renommé) à celle de l'action : `` policy add_any: is_member(:l); `` ; sinon par la colonne de propriétaire de `D` (`exists (select 1 from lists x where x.id = :l and x.owner = session.user_id)`) ; sinon la correction de l'écriture elle-même (déclarer `references`, écrire `session.user_id`...). Puis `unscoped (D)`. Appliquée telle quelle, elle compile. Une écriture qui n'est non sûre que parce qu'une autre colonne est écartée par un dépôt lui-même refusé n'est pas nommée (seule la cause l'est) ; sinon l'erreur nomme la cause et la correction ne vise qu'elle.

**Ce qui reste admis.** L'invitation par le propriétaire (`:who` ancré par `:list_id` contrôlé). Une colonne qu'aucune lecture ne garde : un catalogue (`bookings.service_id`), un message public (`posts.reply_to`, `likes.post_id`), une vue `public` ou `authenticated` qui ne contrôle pas le paramètre. Une colonne de compte sans défaut `session.user_id` (`notifications.user_id`, `msgs.recipient`) : l'adressage voulu ; le flot qu'on y envoie relève d'une limite de débit.

**Le prix.** Une demande d'adhésion (`insert into requests (list_id) values (:l)` sous `authenticated`, lue par le propriétaire sous `owns(:list_id)`) est refusée : l'auteur déclare `unscoped (lists)`.

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, même rapport `lingot access`) : leurs `insert` non sûrs désignent un catalogue (`services`, `codes`), un message public (`posts`), un compte sans défaut `session.user_id`, ou une ligne qu'aucune lecture ne range derrière une règle (`outbox`, lue par `operator`).

**Ligne déplacée (7 décembre 2026, même jour).** La règle ne visait que l'`insert` : `update entries set list_id = :other where id = :id and author = session.user_id` déplaçait une ligne de l'utilisateur dans la liste privée d'un autre, que la vue `entries_of` montrait à ses membres. Elle vaut désormais aussi pour le `set` d'un `update` et pour le `set` d'un `do update` : écrire dans `M.c`, `M` gardée par `c`, une valeur non sûre pour `D` est refusé par E0305, aux mêmes conditions (même jugement de la valeur, mêmes lectures qui gardent, mêmes actions : toutes sauf `operator` appelée par le seul jeton). Pour une colonne de compte `default session.user_id`, la valeur sûre d'un `update` est celle de « Réattribuer une ligne » (`session.user_id`, `null`) : donner sa ligne à un autre compte la range parmi les siennes. `set c = excluded.c`, `c` dans la clé du conflit, ne déplace rien (E0216 l'interdit d'ailleurs). `unscoped (M)` sur la table écrite exempte le choix de la ligne, pas sa destination : la valeur écrite reste jugée, et la seule issue sans la contrôler reste `unscoped (D)` (`policy move_any: authenticated unscoped (entries, lists);`). Le message dit `the row would move into a row of `lists` of another user` ; la correction est celle de l'`insert` (`policy move_entry: <règle> and is_member(:other);`) et, appliquée telle quelle, compile ; l'échappatoire se lit `if any user may move rows of `entries` into any row of `lists``. `lingot access` ne change pas pour une écriture que la règle accepte ; une écriture sous `unscoped (M)` dont la valeur n'est pas sûre est décrite, sous `not trusted`, par sa valeur plutôt que par la dérogation.

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, même rapport `lingot access`) : aucun de leurs `update` n'écrit une colonne identifiante gardée avec une valeur non sûre.

### Colonnes de rôle (7 décembre 2026)

**Défaut.** Seules les colonnes identifiantes étaient suivies (« Tables d'autorité », limite « Rôle » d'« Après le rapport n° 35 »). `update members set role = :r where list_id = :l and user_id = session.user_id` sous `is_member(:l)` laissait une lectrice s'écrire `owner` : `owns(:l)`, qui lit `m.role = 'owner'`, la croyait, et elle retirait le vrai propriétaire. Cette section prévaut sur ces deux limites.

**Épreuve de rôle.** Dans une règle d'accès (vue ou action, prédicats développés), un `exists` non nié dont une ligne `y` est celle de l'utilisateur (`y.<colonne de compte> = session.user_id` au premier niveau) et porte au premier niveau un terme sur une colonne `y.r` qui n'est ni la clé, ni une colonne identifiante, ni un `id` : `y.r = 'c'`, `y.r in (...)`, `y.r <> 'c'`, `not (y.r in (...))`, `y.r = :p`, `y.r` (booléen), `not y.r`. Chaque terme accepte un ensemble de valeurs (`= :p` : toutes). `M.r` (`M` la table de `y`) est alors une **colonne de rôle**. Un terme sur une ligne qui n'est pas celle de l'utilisateur (`p.user_id = :staff_id and p.role = 'staff'`, `x.published = true`) n'en est pas une. Depuis le 8 décembre 2026, toute la règle est lue (comme pour « Droits dérivés ») : un `exists` à toute profondeur, un terme sous un `or` de la requête (`(m.role = 'owner' or m.role = 'editor')`) ou dans une condition de `case`, une ligne liée par une égalité où qu'elle soit ; un terme sous une négation (`not exists`, `not (...)`) accepte le complément de ses valeurs, un terme de polarité inconnue (condition d'un `case`) le terme et son complément. Ce qu'une règle **exige** (`S`, ci-dessous) reste lu au premier niveau.

**Droits d'une valeur** : les épreuves de `M.r` de toute l'application qui l'acceptent. Une valeur sans droit n'en passe aucune (`'reader'` quand seules `'owner'` et `('editor', 'owner')` sont éprouvées ; `null`).

**Écriture sûre.** Chaque écriture de `M.r` (`insert ... values`, défauts compris ; `insert ... select`, sous `json_each` compris ; `update ... set` ; `set` d'un `do update`) a un ensemble `V` de valeurs possibles : une constante ; un paramètre de type énumération ou `bool` : ses valeurs, resserrées par les `check :p in (...)`, `check :p = '...'`, `check :p <> '...'` qui précèdent l'écriture et par les mêmes termes de la règle ; `excluded.r` : la valeur proposée ; `case`, `coalesce` : la réunion ; toute autre valeur : n'importe laquelle. L'écriture est sûre si l'une de ces conditions tient :

1. aucune valeur de `V` n'a de droit (rétrograder, `'reader'`) ;
2. c'est un `insert` **fondateur** pour chaque épreuve que passe une valeur de `V` (rapport n° 40, 8 décembre 2026 ; remplace les règles de la ligne créatrice des rapports n° 38 et 39). Les **colonnes clé** d'une épreuve sont les colonnes de sa ligne de rôle qu'elle compare, où que ce soit dans la règle, à autre chose qu'une constante de rôle (un paramètre, une autre ligne, une constante d'identifiant), hors la colonne éprouvée et les colonnes de compte (comparées à `session.user_id`). L'`insert` est fondateur pour l'épreuve si chaque colonne de compte reçoit `session.user_id` ou le compte créé par `auth_signup`, et si chaque colonne clé est un `id` qui `references T(id)` et reçoit la clé d'une ligne de `T` créée par l'action (`let l = insert into lists ... returning id`) ; sans colonne clé (un rôle global, `profiles.role`), si l'épreuve accepte la valeur par défaut de la colonne de rôle (`role role not null default 'client'`), compte neuf ou non. Ainsi `new_list` écrit `'owner'` (clé `list_id` : la liste créée) et l'inscription le défaut `'client'`. Une colonne clé sans `references` (correction proposée : `list_id id not null references lists(id) on delete cascade`) ou d'un autre type (`int`, `text`), la clé de la ligne de rôle elle-même (`m.id = :m`), une ligne qui existait avant l'action, un compte qui n'est ni l'utilisateur ni un compte créé, une valeur au-delà du défaut dans un rôle global (`'admin'` à l'inscription) ne fondent rien : l'écriture est jugée par les conditions suivantes ;
3. la règle de l'action exige un rôle `S` dans `M.r`, et chaque valeur de `S` passe chaque épreuve que passe une valeur de `V`. `S` se lit dans la règle : `a and b` croise les rôles exigés, `a or b` les réunit si chaque branche en exige un (sinon : aucun) ; dans un `exists`, seule compte la ligne de l'utilisateur **du même conteneur** que la ligne écrite : elle est reliée, par des égalités entre colonnes identifiantes de même cible (corrélation d'un prédicat comprise), à une ligne désignée par le paramètre qui désigne aussi la ligne écrite (`where list_id = :l`, `where id = :member_id`, la valeur `:l` d'un `insert`, la clé d'un `on conflict`), ou c'est un rôle global (sa ligne n'a d'autre attache que le compte : `profiles.role`) ;
4. la règle de l'action prouve que l'utilisateur possède la ligne du conteneur par sa colonne de compte, de confiance : `exists (select 1 from lists x where x.id = :l and x.owner = session.user_id)` donne tout rôle dans `:l` ;
5. l'action, `operator`, est lancée par le code (suite `then`/`else`) : la valeur qui désigne la ligne est suivie jusqu'à chaque `perform` de chaque voie, qui doit la tenir d'une règle satisfaisant 3 ou 4 (huit effets au plus, mémoïsé) ; une action planifiée ne vaut jamais ;
6. l'action porte `unscoped (M)` : l'auteur en répond, `lingot access` le dit (la dérogation sert alors, même sur un `insert` ou un `update` couvert) ;
7. l'action est `operator` et seul le jeton l'appelle ; `lingot import` ne passe par aucune action.

Sinon `M.r` n'est pas de confiance, et **toute règle qui l'éprouve est refusée** par E0305, vue comme action : `the policy `owns(:list_id)` of view `members_of` tests the role in `members.role` (`members.role = 'owner'`), which a user may write without holding a role that grants as much, so the test proves nothing: action `set_my_role` (app.lingot:70) writes `:role` (any of `'reader'`, `'editor'` or `'owner'`) into `members.role`, a role that passes `members.role = 'owner'` and `members.role in ('editor', 'owner')`, while its policy `is_member(:list_id)` requires of its user no role in `members.role` for the row it writes`. Sous une règle insuffisante : `its policy `is_editor(:list_id)` also admits a user whose own role is only `'editor'`, which does not pass them all`.

**Correction.** Elle ajoute à la règle de l'action fautive la règle la plus courte de l'application (vue ou action, un seul paramètre, renommé) qui satisfait 3 ou 4 pour la valeur écrite : `policy set_my_role: is_member(:list_id) and owns(:list_id);` ; à défaut, un `exists` sur la ligne de rôle de l'utilisateur (`x.list_id = :l and x.user_id = session.user_id and x.role in (...)`). Puis, pour un paramètre, borner aux valeurs sans droit : `check :role in ('reader') else 'invalid_role';`. Appliquée telle quelle, elle compile.

**Ce qui reste admis.** Le propriétaire qui invite ou promeut (`share`, `promote` sous `owns(:list_id)`, ou par `x.id = :member_id and owns(x.list_id)`) ; un éditeur qui invite un lecteur ou un éditeur (`check :role in ('reader', 'editor')`) ; un membre qui se rétrograde, un éditeur qui se borne à ce qu'il a ; se retirer (`delete`). Refusés : un membre qui se promeut, un éditeur qui invite un propriétaire, un rôle donné dans une liste sous le rôle d'une autre (`owns(:mine) and is_member(:other)`), une suite lancée par un `perform` sans rôle, un compte qui se fait administrateur (`update profiles set role = :r where user_id = session.user_id` sous `authenticated`). Un administrateur qui nomme un autre compte déclare `unscoped (profiles)`. Le prix : un administrateur ne donne pas un rôle qu'il ne passe pas lui-même (`'client'`, si `is_client()` n'admet pas `'admin'`) sans `unscoped` ; une colonne comparée à un paramètre sur la ligne de l'utilisateur (`d.owner = session.user_id and d.shape = :s`) est une colonne de rôle, que son auteur écrit librement.

**`lingot access`.** La section `authority` ajoute `roles trusted: members.role` et, pour une colonne retenue par une dérogation, `role under `unscoped`: profiles.role: <écriture>`. En JSON : `{"name":"members.role","kind":"role","trusted":true}`. Une colonne de rôle écartée fait échouer `lingot check` : elle n'apparaît que dans les erreurs.

**Limites.** Les épreuves se lisent dans les règles seulement, pas dans un `check` du corps d'une action. Un terme qui compare deux colonnes (`m.role = x.role`) n'est pas une épreuve. Un rôle donné restait donné quand son donneur perdait le sien : levé le 8 décembre 2026 par « Rôle donné par un membre ».

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes) : leurs rôles ne s'écrivent qu'à la création (`new_list`, l'inscription, défaut `'client'`) et par le propriétaire (`share_list`, `invite_member` sous `owns`). `lingot access` ajoute `roles trusted: members.role` (les trois premières) et `roles trusted: profiles.role` (`reference/reservations`).

### Droits dérivés (7 décembre 2026)

**Défaut.** « De confiance » disait que chaque valeur d'une colonne était contrôlée **quand elle a été écrite**, pas qu'elle l'est encore (limite « Autorité dérivée » de « Tables d'autorité » et d'« Après le rapport n° 35 »). `pins (owner default session.user_id, list_id references lists)`, rempli par `pin` sous `is_member(:list_id)`, a une colonne `pins.list_id` de confiance ; une règle `exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)` donnait encore lecture et écriture à l'ancienne membre après son retrait de `members`, tant que l'épingle restait. Cette section prévaut sur ces deux limites.

**Table de preuve.** Dans une règle d'accès (vue ou action, prédicats développés, lue en entier : voir « Toute la règle » ci-dessous), une ligne atteinte depuis l'utilisateur (colonne de compte de confiance égale à `session.user_id`, puis de proche en proche par des colonnes de confiance) **affirme** par une colonne identifiante qui n'est pas la clé et dont le domaine n'est pas `auth_user` : `y.c = :p`, ou `y.c = z.k` qui atteint `z`. Sa table `T` sert alors de preuve d'appartenance : `members` par `m.list_id = :l`, `pins` par `p.list_id = :l`, `lists` par `mine.parent = :l`. Une ligne désignée par sa clé (`x.id = :p and x.owner = session.user_id`) n'affirme rien : c'est la propriété de la ligne elle-même.

**Toute la règle (8 décembre 2026).** La recherche lisait seulement les `exists` en conjonction : `exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from pins p where p.list_id = x.id and p.owner = session.user_id)))` était admise, et l'ancienne membre gardait la lecture par son épingle. Elle lit désormais **toute la règle** : chaque `exists` à toute profondeur (sous `or`, sous `case`, sous `not`, dans une requête imbriquée, ligne d'un `left join`), chaque égalité où qu'elle soit (`p.list_id = :l or p.list_id = :m`), les corrélations suivies dans les deux sens. Les branches d'un `or` comptent ensemble : une ligne liée à l'utilisateur dans l'une, une ligne qui affirme dans l'autre. Une ligne `y` affirme `z` si elle est atteinte depuis l'utilisateur **sans passer par `z`** : l'épingle liée par `p.owner` affirme la liste par `p.list_id = x.id`, même si `x` l'est aussi par `x.owner` ; l'entrée atteinte depuis la ligne de membre par `m.list_id = e.list_id` n'affirme rien de `m`. Le paramètre est retrouvé à travers les égalités (`p.list_id = x.id`, `x.id = :list_id`) : le message et la correction sont ceux de la règle simple. Au plus strict, un `not exists` sur une table dérivée est refusé aussi (la ligne restée après le retrait décide encore de l'accès ; le message dit `this policy would still decide access by it (it reads that table under `not`)`) : on ne suit pas la polarité à travers `case`, `coalesce` ou une comparaison à un booléen.

**Colonnes tenues de la propriété.** Le plus petit point fixe : aucune référence de confiance au départ (hors clés et colonnes de compte), puis, à chaque tour, les colonnes identifiantes dont chaque écriture est sûre (au sens de « Tables d'autorité ») avec celles déjà retenues ; les références d'une table de preuve n'y entrent jamais. Y entrent une référence écrite par la ligne créatrice (`returning id`), sous la propriété du conteneur ou d'un de ses ancêtres (`x.owner = session.user_id`), ou recopiée d'une telle colonne ; pas une référence écrite sous une appartenance.

**Écriture dérivée.** Une écriture (toute action, sauf `operator` appelée par le seul jeton ; `lingot import` ne passe par aucune action) d'une colonne de preuve de `T` (ou de la colonne de compte qui lie sa ligne) est **dérivée** si elle n'est pas sûre quand ne sont de confiance, parmi les références, que les colonnes tenues de la propriété et celles de `T` elle-même. Restent donc primaires : la ligne créatrice ; le propriétaire du conteneur qui invite ; un membre ou un propriétaire par rôle qui en invite un autre (la règle lit `T` elle-même : son retrait par le propriétaire retire la ligne qu'il retire, pas celles qu'il a données, voir les limites). Est dérivée l'épingle posée sous `is_member` (la règle lit `members`), la ligne de membre recréée depuis une épingle (`insert into members ... select p.list_id ... from pins p`), une référence posée sous une appartenance puis recopiée par une suite d'effet.

**Dérivée retenue : cascade vers la ligne de membre.** Une table `T` dont une écriture est dérivée reste une preuve si une de ses colonnes `r references A(id) on delete cascade`, où `A` est une table **primaire** (colonnes identifiantes toutes de confiance, une colonne de compte, une référence vers un conteneur, aucune écriture dérivée), reçoit dans **chaque** écriture dérivée la clé de la ligne de `A` de l'utilisateur qui la justifie, et si les colonnes de preuve de la même écriture viennent de cette même ligne :

```sql
table pins (
  id id primary key,
  member_id id not null references members(id) on delete cascade,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)
);
action pin(list_id id) as
begin
  insert into pins (member_id, list_id)
    select m.id, m.list_id from members m where m.list_id = :list_id and m.user_id = session.user_id
    on conflict do nothing;
end;
policy pin: is_member(:list_id);
```

La ligne source est une étape `x` de l'`insert ... select`, liée par sa colonne de compte à `session.user_id`, dont `x.id` va dans `r` ; ou, pour `values (:m, ...)`, une étape `y` d'un `exists` en conjonction dans la règle de l'action, liée de même, avec `y.id = :m`. Chaque autre colonne de preuve reçoit `null`, `session.user_id` (colonne de compte), une colonne de `x` de même cible, ou un `:q` que la ligne source égale à une colonne de même cible (`y.list_id = :q`). Une mise à jour sur conflit qui réécrit une colonne identifiante de `T`, une action (hors l'opérateur appelé par son jeton) qui réécrit `r`, `on delete restrict` ou `set null`, une ligne de membre d'un autre conteneur (`m.id = :m and m.user_id = session.user_id` sans `m.list_id = :list_id`) : non retenue. Retirer le membre retire alors l'épingle, par cascade.

**Règle (E0305).** Sinon, **toute règle qui s'appuie sur `T`** (une de ses lignes y affirme) est refusée, vue comme action, au nom de l'unité : `` the policy `pinned(:list_id)` of view `pinned_entries` relies on `pins` (through `pins.list_id`), whose rows are derived from the authority of another table and outlive it: action `pin` (app.lingot:62) writes `:list_id` into `pins.list_id` under its policy `is_member(:list_id)`, which draws that right from `members`; when that right is withdrawn (the member removed), the row of `pins` stays, and this policy would still grant access through it ``. La table dont l'écriture tire son droit est celle dont les seules références la rendraient sûre.

**Correction.** D'abord lire la table primaire : la règle de l'action dérivée, si elle n'a qu'un paramètre, renommé (`` rely on the table that carries the authority instead of `pins`: `policy pinned_entries: is_member(:list_id);` ``) ; appliquée telle quelle, elle compile. Puis garder la table et ajouter la colonne en cascade : `` declare `member_id id not null references members(id) on delete cascade` in `table pins` ``, remplie depuis la ligne de l'utilisateur dans la même instruction (`insert into pins (member_id, list_id, owner, ...) select x.id, x.list_id, x.user_id, ... from members x where ...`).

**`lingot access`.** Dans la section `authority`, une ligne par table dérivée : `derived kept: pins (by `pins.member_id`): <écritures dérivées>; each row goes with the row of `members` it comes from (...)` . Une table écartée fait échouer `lingot check` : elle n'apparaît que dans les erreurs (le texte prévoit `derived not kept: pins.list_id: <écriture>`). En JSON : `{"name":"pins.member_id","kind":"derived","trusted":true,"why":"..."}`. Rien sans table dérivée.

**Ce qui reste admis.** Une règle qui lit la table des membres (`is_member`) devant une vue qui lit les épingles ; supprimer sa propre épingle (`p.id = :id and p.owner = session.user_id` : par la clé) ; une épingle posée par le propriétaire du conteneur (la propriété ne se retire pas) ; une référence posée sous la propriété puis recopiée dans la table des membres par une suite d'effet ou une action.

**Limites.** Un rôle (ou une ligne de membre) donné par un membre restait donné quand celui-ci était retiré : la table se justifie par elle-même ; depuis le 8 décembre 2026, un don par un membre est lié à sa ligne ou déclaré (« Rôle donné par un membre »). Seul le retrait par `delete` est suivi : un membre « retiré » en changeant son rôle garde son épingle, même en cascade. Une règle qui lit une table dérivée est refusée même si elle exige aussi l'appartenance (`pinned(:l) and is_member(:l)`) : lire la table primaire seule, ou la cascade. Une écriture dérivée faite par une action lancée par le code n'est jamais retenue par la cascade (pas de règle où lire la ligne source). La ligne source d'une cascade (`values (:m, ...)`) se lit dans un `exists` en conjonction de la règle seulement : sous `or`, elle n'est pas retenue.

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, même rapport `lingot access`) : leurs tables de membres ne sont écrites que par la création du conteneur et par le propriétaire (par rôle dans `members`, ou par `profiles` pour les rôles globaux, qui n'affirment aucune référence), et aucune règle ne s'appuie sur un contenu.

### Rôle donné par un membre (8 décembre 2026)

**Défaut.** « Colonnes de rôle » exigeait de qui écrit un rôle un rôle au moins égal, mais ne liait pas le rôle donné à son donneur : si Alice, éditrice, invite Carol éditrice, puis que le propriétaire retire Alice (ou la rétrograde lectrice), Carol reste éditrice. Parfois voulu (des pairs égaux), parfois non (une délégation) ; rien ne le disait. Cette section prévaut sur la limite « Un rôle donné reste donné » de « Colonnes de rôle » et sur la première limite de « Droits dérivés ».

**Valeur fondatrice.** Une valeur de la colonne de rôle `M.r` est *fondatrice* si seules l'écrivent la ligne créatrice (condition 2), la propriété du conteneur par sa colonne de compte (condition 4) et l'opérateur appelé par son seul jeton (condition 7). Ne comptent pas : une écriture déjà refusée (son erreur suffit), un `update` de sa propre ligne (`<compte> = session.user_id` dans le `where`) sous un rôle suffisant (il ne donne rien). Dans `reference/todo`, `'owner'` est fondatrice : seule `new_list` l'écrit. Si une action permet à un propriétaire par rôle d'en nommer un autre, `'owner'` cesse de l'être.

**Don par un membre.** Une écriture de `M.r` sûre par la condition 3 (la règle exige un rôle `S` suffisant) dont chaque `S` suffisant contient une valeur non fondatrice est un *don par un membre* : un éditeur qui invite, un administrateur de groupe qui en nomme un autre, un propriétaire par rôle quand les propriétaires se nomment entre eux. Sauf l'`update` de sa propre ligne, elle doit lier la ligne écrite à celle de son auteur :

```sql
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null,
  granted_by id references members(id) on delete cascade,
  unique (list_id, user_id)
);
action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);
```

La colonne du donneur est une colonne de `M` qui `references M(id) on delete cascade` (`set null`, `restrict` : non). Elle reçoit la clé de la ligne de `M` de l'auteur **dans le même conteneur** : une variable `let g = select x.id from M x where ...` qui précède, une étape `x` d'un `insert ... select` (`x.id`), ou un paramètre que la règle désigne (`exists (select 1 from members y where y.id = :g and y.list_id = :list_id and y.user_id = session.user_id)`) ; la ligne est liée au compte par sa colonne de confiance, reliée à la ligne désignée par le paramètre de l'écriture (`x.list_id = :list_id`, ou par une jointure pour `where id = :member_id`), et ses colonnes fixées couvrent un `unique` de `M` (sinon l'auteur pourrait avoir deux lignes dans le conteneur ; un `let` l'exige déjà, E0216). Pour `on conflict ... do update set role = excluded.role`, aussi `granted_by = excluded.granted_by` ; pour un `update`, `set ..., granted_by = :giver`. Pour un rôle global (`profiles.role`), la ligne est `select x.id from profiles x where x.user_id = session.user_id` ; mais nommer un autre compte exige déjà `unscoped (profiles)`, qui déclare aussi la survie. Une suite d'effet ne porte pas la ligne du donneur : un don fait par une suite est refusé (faire l'écriture dans l'action qui lance l'effet, ou `unscoped`).

**Retirer, c'est supprimer.** La cascade ne court qu'à la suppression. Dans une table où un don est lié, un `update` (ou `do update`) du rôle qui peut retirer des droits à la ligne (une valeur d'avant, resserrée par le `where` : `and role = 'reader'`, a une épreuve qu'une valeur écrite ne passe pas) est refusé : ce que la ligne a donné survivrait à sa rétrogradation. On supprime la ligne (la cascade retire ce qu'elle a donné, de proche en proche) puis on en insère une autre ; ou on borne l'ancien rôle (`and role in ('reader')` pour une promotion). Toute écriture de la colonne du donneur qui n'est pas la ligne de l'auteur (`set granted_by = null`, une valeur libre, un `do update` qui ne reprend pas `excluded.granted_by`) est refusée aussi. Déplacer une ligne est un retrait (rapport n° 38, 8 décembre 2026) : un `update` (ou `do update`) qui écrit la colonne de son conteneur ou de son compte (`set list_id = :other`) la retire de son conteneur sans la supprimer, et ce qu'elle a donné y resterait ; il est refusé, avec les mêmes corrections (supprimer puis insérer, ou `unscoped (M)`).

**Survie déclarée.** `unscoped (M)` sur l'action dit que le rôle donné survit à son donneur (pairs égaux, transfert) ; `lingot access` le montre : `role under `unscoped`: members.role: action `invite` (...) ...; it is written under `unscoped`, so its author answers for it`. Elle vaut aussi pour la rétrogradation et la colonne du donneur.

**Règle (E0305).** Sinon, toute règle qui éprouve `M.r` est refusée, vue comme action, au nom de l'unité (même code que « Colonnes de rôle » : la faute est une écriture) : `` the policy `is_editor(:list_id)` of action `add_entry` tests the role in `members.role` (`members.role in ('editor', 'owner')`), which a member may give to another without tying the role given to the giver's own row, so the role given would outlive the giver's removal or demotion: action `invite` (app.lingot:56) writes `:role` (any of `'reader'` or `'editor'`) into `members.role` under its policy `is_editor(:list_id)`, whose required role ('editor', 'owner') is itself given by members, without tying the row written to the row of the member who gives it (a column `references members(id) on delete cascade` filled with that row): when the giver is removed or demoted, the role given stays ``. Rétrogradation : `` ... writes `'reader'` into `members.role` of a row whose role may grant more, in a table where a role given by a member goes with the giver's row (`members.granted_by`): the cascade runs only when that row is deleted, so the roles it gave would outlive its demotion ``.

**Correction.** Pour un don : `` in action `invite`, tie the role given to the row of the member who gives it, so that removing that member removes it: declare `granted_by id references members(id) on delete cascade` in `table members`; then, read that row before the write, `let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;`, and write `:giver` into `granted_by` in that `insert` (...); or, if the role must outlive its giver, say so: `policy invite: is_editor(:list_id) unscoped (members);` `` ; la seconde forme, appliquée telle quelle, compile, et la première aussi, écrite comme elle le dit. Pour une rétrogradation : borner l'ancien rôle (`add `and role in ('reader')` to the `where``), supprimer puis insérer, ou `unscoped`.

**Défaut voisin corrigé.** Une colonne d'un `insert` qui référence la table écrite elle-même (`granted_by`, `invited_by`) comptait comme la désignation du conteneur de la ligne écrite : tenir sa propre ligne de membre (`exists (select 1 from members y where y.id = :g and y.user_id = session.user_id)`) passait pour la propriété du conteneur (condition 4), et un simple membre insérait une ligne `'owner'`. Elle ne désigne plus rien.

**Ce qui reste admis.** Le propriétaire par la colonne de compte du conteneur donne tout rôle ; le propriétaire par rôle donne un rôle que seule la création donne à son propre niveau (`share` borné à `('reader', 'editor')`) ; un membre se rétrograde ou change son propre rôle dans une table sans don lié ; se retirer (`delete`).

**Limites.** Un fondateur qui se retire lui-même (supprime sa ligne) ou que l'on rétrograde dans une table sans don lié laisse ce qu'il a donné : la création n'est pas un don. Un rôle plus bas que celui du donneur ne survit pas davantage : la rétrogradation, même vers un rôle qui couvre encore ce qui a été donné, est refusée dans une table liée. L'ordre des rôles se lit dans les épreuves, comme dans « Colonnes de rôle ». Les épingles et autres tables dérivées suivent la ligne de membre (« Droits dérivés ») ; dans une table de membres liée, la rétrogradation par `update` étant refusée, elles la suivent aussi.

`reference/todo`, `examples/notes`, `poc/a`, `reference/reservations` et `demo/fil` compilent sans changement (mêmes comptes, même rapport `lingot access`, texte et JSON) : leurs rôles ne sont donnés que par la création et par le propriétaire, à des valeurs que lui seul a.

## Historique par ligne (8 décembre 2026)

Une table peut garder l'historique de ses lignes, avec leur auteur. L'application le montre dans une vue, sous le contrôle d'accès ordinaire.

```sql
table notes (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  title text not null,
  attachment file
) with history;

view note_history(id id) as
  select h.id, h.at, h.kind, h.action, u.email as author, h.title
  from history(notes) h
  left join auth_user u on u.id = h.author
  where h.row_id = :id
  order by h.id desc
  page 20;
policy note_history: can_read_note(:id);
```

**Écriture.** Chaque `insert`, chaque `update` qui change au moins une valeur et chaque `delete` d'une ligne de `notes` écrit une entrée dans `history(notes)`, dans la même transaction : une écriture refusée (règle, `check`, contrainte) ou défaite (action en échec, lot défait) ne laisse aucune entrée. Les suppressions en cascade et les `on delete set null` écrivent les leurs, au nom de l'action qui les cause. Un `upsert` écrit `insert` ou `update` selon ce qu'il fait.

**Colonnes de `history(t)`.** `id` (croissant), `row_id` (l'`id` de la ligne), `at` (`timestamp`, l'horloge de l'action à la seconde), `author` (`session.user_id` de l'action ; `null` pour une action `operator`, un travail planifié lancé par le code, un import), `action` (le nom de l'action, ou de la suite d'effet), `kind` (`'insert'`, `'update'`, `'delete'`), puis chaque colonne de `t` hors `id`, sous son nom et son type : la valeur après l'écriture, la valeur d'avant pour `delete`. Une colonne `file` ne garde que le nom, la taille et le type (`file_name`, `file_size`, `file_type`) : le contenu n'est pas recopié. Toutes ces colonnes sont lisibles comme celles d'une table ; aucune n'a de défaut, de contrainte ni de référence (une ligne référencée peut avoir disparu). Un travail par lots (`in batches`) écrit au nom du compte qui l'a mis en file.

**Lecture (E0224).** `history(t)` se lit seulement :
- dans une vue, en **première table** de son `select` (ni jointure, ni `exists`, ni `array`, ni règle, ni `check`, ni `let` d'action, ni `insert ... select`) ; il peut être suivi de jointures ordinaires (`auth_user` pour l'adresse de l'auteur) ;
- avec `h.row_id = :p`, terme de premier niveau du `where` (en `and`), `:p` un paramètre de la vue : l'accès est l'index `(row_id, id)`. Une vue sans cette égalité est E0224 ; avec une constante, E0401. **Pas de `scan`** : même une vue `operator` lit ligne par ligne ;
- sous une règle qui **contrôle `:p` pour `t`**, au sens d'E0305 : un `exists` de la règle compare `:p` à l'`id` de `t` (ou à une clé de même cible) et porte l'égalité de session, dans chaque branche d'un `or`. `authenticated`, `public` ou une règle sur un autre paramètre : E0224, dont la correction écrit la règle avec la colonne de compte de `t` ou sa table de membres. Une règle `operator` est admise ;
- une colonne `file` de l'historique ne se projette pas nue (`file_name(h.attachment)` oui).

Choix le plus strict retenu : l'historique d'une ligne supprimée n'est plus lisible par une vue (la règle ne trouve plus la ligne) ; l'opérateur le lit encore par une vue `operator`.

**Refus à la déclaration (E0224).** `with history` sur `auth_user` (et aucune table intégrée) ; une colonne de `t` nommée comme une colonne propre de l'historique (`row_id`, `at`, `author`, `action`, `kind`) ; une table où une action écrit une valeur tirée de `random_token()` (un secret ne doit pas survivre dans l'historique) ; `history(t)` pour une table sans historique.

**Coût.** Une écriture de ligne en fait deux, plus l'index `(row_id, id)` qu'une vue d'historique fait déduire ; ces écritures sont faites dans la transaction et le temps de l'action (pour un lot, dans le temps de son passage). Une vue d'historique lit au plus sa `page` (ou son `limit`), comptée dans `max_rows_read`. Sans `keep`, l'historique n'a pas de rétention : il grandit avec les écritures. Mesure dans `docs/08-decisions.md`.

**Cycle de vie.** L'historique est une table de la base (`history(t)`), et suit son modèle :
- ajouter `with history` crée `history(t)`, vide (les lignes existantes n'ont pas d'entrée) ; `lingot serve` refuse, `lingot migrate` applique ;
- retirer `with history` exige `migrate drop table history(t);` quand l'historique a des entrées ; c'est la seule déclaration `migrate` qui nomme un historique ;
- `migrate rename table`, `rename column`, `drop column` et les colonnes ajoutées sur `t` s'appliquent à l'historique sans autre déclaration ; une ancienne entrée a `null` dans une colonne ajoutée ;
- format de données 3 : un binaire plus ancien refuse la base.

Sauvegarde et restauration gardent l'historique. `lingot export` l'écrit dans `history(t).csv` comme toute table, sans les colonnes `file` ; `lingot import` le recharge tel quel, et les lignes qu'il charge n'ont pas d'entrée. `lingot-live` suit : une page qui lit `history(t)` est prévenue par toute écriture de `t`.

### Rétention d'un historique (8 décembre 2026)

```sql
table notes (
  id id primary key,
  title text not null
) with history keep 90 days;
```

**Forme.** `keep <n> days` (ou `day`) suit `with history` ; `n` est un entier de 1 à 36 500. Le serveur retire les entrées dont `at` a plus de `n` jours, à l'horloge de la source. Sans `keep`, rien n'est retiré.

**Refus.** `keep 0 days` et plus de 36 500 jours : E0224. Une autre unité (`hours`, `weeks`, `months`, `years`…) : E0224, dont la correction donne la durée en jours (une semaine fait 7 jours, un mois 30, un an 365, arrondi au jour supérieur). Un nombre de versions (`keep 100 versions`, `entries`, `rows`) : E0224 ; la rétention se compte en âge, pas en nombre d'entrées par ligne (il faudrait lire l'index de la ligne à chaque écriture). Un nombre manquant, négatif ou décimal, une unité manquante, `keep` sans `with history` : E0101.

**Ce qui part.** Toute entrée plus vieille que la rétention, celles d'une ligne supprimée comprises : l'historique d'une ligne supprimée suit la même règle, et disparaît entièrement `n` jours après la suppression. Une ligne qui n'a pas changé depuis `n` jours n'a plus d'entrée ; la ligne elle-même reste. Les entrées partent dans l'ordre où elles ont été écrites (`id` croissant), et la purge s'arrête à la première qui n'est pas assez vieille : une entrée écrite sous une horloge reculée (`clock_set`) part après celles qui la précèdent, jamais avant son âge.

**Quand.** Au démarrage de `lingot serve` et `lingot dev`, puis toutes les dix minutes. Par tranches de 250 entrées au plus, chacune seule dans sa transaction, passées par le fil d'écriture : les écritures des requêtes passent entre deux tranches, et aucune n'attend plus qu'une tranche. Rien ne part tant que l'horloge est figée, comme pour `schedule`. Une page en direct qui lit l'historique est prévenue. Rien n'est retiré à l'écriture d'une ligne : l'action garde son coût.

**Copies.** La rétention vaut pour la base servie. Une sauvegarde, un export, et la base qu'on en importe gardent les entrées telles qu'elles étaient ; le serveur qui sert la base restaurée ou importée les retire à son premier passage.

**Migration.** La rétention est enregistrée dans le modèle de la base. Ajouter, changer ou retirer `keep` sur un historique qui a des entrées fait refuser `lingot serve` avec le plan (`keep history(notes) 30 days (was: no limit); 1234 entries are older, removed by the server in slices`, ou `keep every entry of history(notes) (was: 30 days)`) ; `lingot migrate` l'enregistre sans rien retirer lui-même. Un historique créé avec sa rétention ne montre que `create table history(notes)` ; une base vide prend la rétention sans plan.

## Recherche plein texte (8 décembre 2026)

Une vue peut trouver les lignes d'une table par les mots de ses colonnes `text`. Le compilateur déduit un index inversé ; la recherche ne parcourt jamais la table, et passe par le contrôle d'accès ordinaire.

```sql
view search_notes(notebook_id id, q text = null) as
  select n.id, n.title
  from notes n
  where n.notebook_id = :notebook_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc
  page 20;
policy search_notes: can_read(:notebook_id);
```

**Forme.** `matches(x.c1, ..., x.cn, texte)` : une à huit colonnes `text` distinctes de la **première table** de la vue, puis le texte cherché, qui ne lit que des paramètres, la session, l'horloge et des constantes (ni colonne, ni sous-requête). C'est un terme de premier niveau du `where`, joint par `and` ; une vue en a un au plus. Les autres termes du `where` restent permis : les égalités de la table cherchée à un paramètre ou à `session.user_id` (hors `id`) bornent l'index, comme les colonnes de tête d'un index ordinaire ; les autres (constantes, intervalles, jointures) filtrent les lignes trouvées. L'ordre est l'un des deux :
- `order by rank desc, x.id desc` : les plus pertinentes d'abord, à égalité la plus récente ; toutes les lignes trouvées sont lues, puis classées ;
- `order by x.id desc` : les plus récentes d'abord ; la lecture s'arrête à la page.

`rank` ne s'écrit que dans cet `order by` ; aucune colonne projetée ne s'appelle `rank`. La vue se pagine (`page n`, curseur) ou se borne (`limit n`) ; le curseur d'une vue ne vaut que pour elle.

**Analyse.** Un mot est une suite de lettres et de chiffres Unicode ; tout autre caractère sépare (une marque combinante, elle, reste dans le mot). Les mots sont mis en minuscules, et leurs accents retirés (latin, grec, `ё`) : `Été` et `ete` sont le même mot. Un mot de moins de 2 caractères ou de plus de 40 est ignoré. Pas de racinisation ni de mots vides : `chats` ne trouve pas `chat`.

**Requête.** Le texte cherché s'analyse de même. Une ligne est trouvée si elle contient **tous** les mots, dans l'une quelconque des colonnes cherchées ; le **dernier** mot peut n'être que le début d'un mot (`jard` trouve `jardin`), pour une recherche à la frappe. Un texte `null`, vide ou sans mot ne trouve aucune ligne. Plus de 16 mots distincts : `too_costly`.

**Pertinence.** Chaque colonne a un poids : la dernière nommée 1, la précédente 2, et ainsi de suite (la première pèse le plus). Un mot vaut, dans une ligne, la somme sur les colonnes de poids × nombre d'occurrences, chaque nombre plafonné à 3 ; le `rank` d'une ligne est la somme de ses mots cherchés (pour le dernier, de tous les mots qui commencent par lui). L'ordre est stable : à `rank` égal, l'`id` le plus grand d'abord.

**Accès (E0225).** Sans égalité qui borne l'index, une vue cherche dans toute la table : elle n'est admise que sous `public` ou `operator`. Sous `authenticated` ou une règle, la vue doit borner la recherche aux lignes que l'appelant peut lire (`x.owner = session.user_id`, ou `x.notebook_id = :notebook_id` avec une règle qui contrôle `:notebook_id`) ; la correction proposée nomme la colonne. Une égalité à un paramètre suit la règle de toute vue : c'est la règle de la vue qui dit qui peut nommer ce paramètre. `scan (t)` avec `matches` est E0406.

**Refus (E0225).** `matches` ailleurs que dans le `where` d'une vue (projection, jointure, sous-requête, `or`, `not`, `case`, règle, prédicat, `check`, action) ; une colonne qui n'est pas `text`, en double, ou d'une autre table ; plus de huit colonnes ; un texte cherché qui lit une colonne ; deux `matches` ; un autre ordre ; `group by` ou un agrégat ; une recherche dans `auth_user` ou un historique ; une colonne projetée nommée `rank`. Moins de deux arguments : E0204 ; un texte cherché qui n'est pas `text` : E0205. Le nom `matches` est réservé : aucun prédicat ne s'appelle ainsi. `contains` et `starts_with` gardent leur sens.

**Écriture.** L'index est déduit de chaque couple (colonnes d'égalité, colonnes cherchées) distinct ; deux vues qui cherchent les mêmes colonnes sous les mêmes égalités le partagent. Chaque `insert`, `update` (seulement s'il change une colonne cherchée ou d'égalité), `delete`, suppression en cascade, `on delete set null`, import et migration le tient à jour dans la même transaction : une écriture défaite ne laisse rien dans l'index.

**Coût.** Une ligne écrite ajoute une entrée par mot distinct et par index. La recherche suit le mot le plus rare et saute dans les autres ; chaque saut, chaque entrée lue et chaque ligne chargée comptent dans `max_rows_read`. Classer par pertinence lit toutes les lignes trouvées : un mot fréquent dans une grande partition peut rendre `too_costly`, la recherche par les plus récentes non. Mesures dans `docs/08-decisions.md`.

**Cycle de vie.** Ajouter une vue qui cherche dans une table déjà remplie, ou changer ses colonnes, change le schéma : `lingot serve` refuse et montre le plan, `lingot migrate` construit l'index sur les lignes présentes. L'index n'est pas une donnée : sauvegarde et restauration le gardent, `lingot export` ne l'écrit pas, `lingot import` le reconstruit. Depuis le format de données 4, l'index range les lignes d'un mot par paquets de 256 `id` (même contenu, mêmes résultats, moins de clés) : un binaire plus ancien refuse la base, et une base dont l'index a l'ancien format le fait reconstruire par `lingot migrate` (`serve` refuse et montre le plan). `lingot-live` suit : une page qui cherche dans `t` est prévenue par toute écriture de `t`.


## Recherche géographique (8 décembre 2026)

Une vue peut trouver les lignes d'une table par leur position : à moins d'une distance d'un point, ou dans un rectangle de carte. Comme pour `matches`, le compilateur déduit un index (de cellules) ; la recherche ne parcourt jamais la table, et passe par le contrôle d'accès ordinaire.

```sql
table ads (
  id id primary key,
  seller id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  lat decimal(6) not null,
  lon decimal(6) not null
);

view ads_near(lat decimal(6), lon decimal(6), km decimal(3) = 5) as
  select a.id, a.title, distance
  from ads a
  where within(a.lat, a.lon, :lat, :lon, :km)
  order by distance, a.id
  page 20;
policy ads_near: public;

view ads_on_map(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select a.id, a.title, a.lat, a.lon
  from ads a
  where inside(a.lat, a.lon, :south, :west, :north, :east)
  order by a.id desc
  page 100;
policy ads_on_map: public;
```

**Position.** Deux colonnes `decimal(s)` de la table, latitude puis longitude, en degrés ; `decimal(6)` donne environ 0,1 m. Pas de type `point`. Une ligne dont une coordonnée est `null`, ou hors des bornes (latitude hors de [−90, 90], longitude hors de [−180, 180]), n'est trouvée par aucune recherche.

**Forme.** `within(x.lat, x.lon, lat, lon, km)` : les lignes à au plus `km` kilomètres du point. `inside(x.lat, x.lon, south, west, north, east)` : les lignes dans le rectangle, bornes comprises ; `west > east` est un rectangle qui passe l'antiméridien (de 170 à −170, il couvre 20 degrés). Les deux colonnes sont des colonnes `decimal` distinctes de la **première table** de la vue ; les autres arguments sont des `decimal` ou des `int` qui ne lisent que des paramètres, la session, l'horloge et des constantes. C'est un terme de premier niveau du `where`, joint par `and` ; une vue cherche une fois (`within`, `inside` ou `matches`). Les égalités de la table cherchée à un paramètre ou à `session.user_id` (hors `id`) partitionnent l'index ; les autres termes filtrent les lignes trouvées.

**Distance.** Orthodromique (haversine) sur une sphère de 6 371 km, arrondie au mètre le plus proche ; l'écart avec l'ellipsoïde WGS 84 va jusqu'à 0,5 %. Une ligne est à moins de `km` si sa distance arrondie est au plus `km` (exactement). Le calcul est fait en `f64` par des séries à nombre de termes fixe, sans la bibliothèque mathématique du système : le même résultat, au mètre près et au bit près, sur toute machine. `inside` compare les décimaux exactement, sans calcul. Les pôles et l'antiméridien ne sont pas des bords : toutes les longitudes se rejoignent au pôle, 180 et −180 sont le même méridien pour la distance (pour `inside`, la valeur comparée est celle qui est rangée).

**`distance`.** Dans une vue `within`, le nom seul `distance` vaut la distance de la ligne au point, un `decimal(3)` en kilomètres (au mètre), jamais nul : dans la projection (`select a.id, distance`, `round(distance, 1) as km`) et dans l'`order by`. Ailleurs, `distance` seul est E0210 ; une colonne nommée `distance` se lit qualifiée (`t.distance`). Aucune autre colonne projetée ne s'appelle `distance` dans une vue `within`.

**Ordre.** Une vue `within` s'ordonne par `order by distance, x.id` (les plus proches d'abord, à distance égale le plus petit `id` ; `asc` permis) ou `order by x.id desc` (les plus récentes d'abord) ; une vue `inside` par `order by x.id desc` (un rectangle n'a pas de centre). La vue se pagine (`page n`, curseur) ou se borne (`limit n`) ; le curseur d'une vue ne vaut que pour elle.

**Paramètres.** Un argument `null` : aucune ligne (et un curseur donné avec lui : curseur invalide). Latitude hors de [−90, 90], longitude hors de [−180, 180], rayon nul, négatif ou de plus de 1 000 km, `south > north` : 400 `invalid_param`. Un rayon plus grand n'est plus une recherche de proximité : `inside(x.lat, x.lon, -90, -180, 90, 180)` couvre le globe, sous le budget de lecture.

**Accès (E0226).** La règle d'E0225 : sans égalité qui borne l'index, une vue cherche dans toute la table et n'est admise que sous `public` ou `operator`. Sous `authenticated` ou une règle, la vue borne la recherche aux lignes que l'appelant peut lire (`x.owner = session.user_id and within(...)`, ou `x.map_id = :map_id and within(...)` avec une règle qui contrôle `:map_id`) ; la correction proposée nomme la colonne. `scan (t)` avec une recherche géographique est E0406.

**Refus (E0226).** `within` ou `inside` ailleurs que dans le `where` d'une vue (projection, jointure, sous-requête, `or`, `not`, `case`, règle, prédicat, `check`, action) ; une colonne qui n'est pas `decimal`, la même colonne deux fois, une colonne d'une autre table ; un argument de zone qui lit une colonne ; deux recherches dans une vue ; un autre ordre ; `group by` ou un agrégat ; une recherche dans `auth_user` ou un historique ; une colonne projetée nommée `distance` dans une vue `within`. Mauvais nombre d'arguments : E0204 ; un argument de zone qui n'est ni `decimal` ni `int` : E0205. Les noms `within` et `inside` sont réservés : aucun prédicat ne s'appelle ainsi.

**Écriture.** L'index est déduit de chaque couple (colonnes d'égalité, colonnes de position) distinct ; une vue `within` et une vue `inside` sur les mêmes colonnes et les mêmes égalités le partagent. Une entrée par ligne : chaque `insert`, `update` (seulement s'il change une coordonnée ou une colonne d'égalité), `delete`, suppression en cascade, import et migration la tient à jour dans la même transaction.

**Coût.** Une ligne écrite ajoute une entrée. La zone est couverte par au plus 32 cellules d'une grille à niveaux (courbe de Morton) ; chaque cellule lue, chaque entrée lue et chaque ligne chargée comptent dans `max_rows_read`. Par distance, la recherche lit des disques de rayon croissant à partir du point et s'arrête quand la page est pleine : la première page ne lit que le voisinage, la page `n` relit ce qui précède son curseur. Par récence, et pour un rectangle, toute la zone est lue puis rangée : une grande zone dans une ville dense peut rendre `too_costly`. Mesures dans `docs/08-decisions.md`.

**Cycle de vie.** Ajouter une vue qui cherche par position dans une table déjà remplie change le schéma : `lingot serve` refuse et montre le plan (`rebuild indexes of <table>`), `lingot migrate` construit l'index. L'index n'est pas une donnée : sauvegarde et restauration le gardent, `lingot export` ne l'écrit pas, `lingot import` le reconstruit. Format de données inchangé (4). `lingot-live` suit : une page qui cherche dans `t` est prévenue par toute écriture de `t`.

## Connexion par un fournisseur d'identité (OIDC) (8 décembre 2026)

Rien dans la source : une section de `lingot.toml` par fournisseur, et un lien dans un gabarit. Lingot sert le flux du code d'autorisation d'OpenID Connect avec PKCE (S256), `state` et `nonce`, et vérifie lui-même le jeton d'identité.

```toml
[oidc.google]
issuer = "https://accounts.google.com"
client_id = "1234.apps.googleusercontent.com"
client_secret = "GOOGLE_CLIENT"   # le nom du secret : LINGOT_SECRET_GOOGLE_CLIENT
redirect_uri = "https://app.example.com/_lingot/oidc/google/callback"
scopes = "openid email"           # facultatif ; défaut
```

```html
<a href="/_lingot/oidc/google/start?then=/account">Continuer avec Google</a>
```

**Section `[oidc.<nom>]`** (E0130). Nom en minuscules (`[a-z][a-z0-9_]*`, 32 caractères), huit fournisseurs au plus. Obligatoires : `issuer` (URL sans chaîne de requête, comparée octet pour octet à l'`iss` de la découverte et du jeton), `client_id`, `client_secret` (le **nom** d'un secret, lu au démarrage dans `LINGOT_SECRET_<NOM>` comme pour un effet ; `lingot serve` ne démarre pas sans lui), `redirect_uri` (URL absolue de chemin `/_lingot/oidc/<nom>/callback`, à enregistrer chez le fournisseur). Facultatifs : `scopes` (séparées par une espace, `openid` et `email` comprises), `allow_http = true`, qui seul admet `http://` et seulement vers la machine locale (`localhost`, `127.0.0.1`, `[::1]`) : un fournisseur d'essai. `lingot access` liste chaque fournisseur parmi les réglages (`[oidc]`), avec le nom de la variable du secret.

**Lien** (E0514). Un attribut d'URL `/_lingot/oidc/<nom>/start` nomme un fournisseur déclaré, chemin écrit en entier ; seule la chaîne de requête peut porter une interpolation. Paramètre unique, facultatif : `then`, la page où revenir, un chemin du même site (sinon `/`).

**Compte.** Le compte est lié à l'identité (émetteur, `sub`), jamais à l'adresse. À la première connexion, Lingot crée un compte `auth_user` avec l'adresse que le fournisseur dit vérifiée (`email_verified: true`), sans mot de passe, sous les règles de l'inscription : limite `signups_per_minute` (une tentative compte avant tout contrôle), adresse unique. Une adresse déjà portée par un autre compte, même vérifiée, donne `email_taken` et aucune liaison : se connecter d'abord par mot de passe ne lie pas non plus (pas de liaison d'un compte existant en v0). L'adresse d'un compte lié ne suit pas les changements chez le fournisseur. Aucune action de l'application ne s'exécute à la connexion ; un profil se crée ensuite par un formulaire.

**Session.** Comme après `auth_login` : une session neuve (celle que portait le navigateur est fermée), puis 303 vers `then`. `auth_logout` ferme la session locale, pas celle du fournisseur.

**Échecs.** 303 vers `login_page`, le code dans `request.error` : `oidc_state` (`state` absent, inconnu, déjà servi, expiré après dix minutes, commencé par un autre navigateur ou chez un autre fournisseur), `oidc_denied` (le fournisseur rend `error`), `oidc_invalid` (jeton refusé : signature, algorithme autre que RS256 et ES256, clé inconnue, `iss`, `aud`, `azp`, `exp`, `iat`, `nbf`, `nonce`, `iss` de retour), `oidc_unavailable` (découverte, clés ou jeton injoignables ou refusés, PKCE refusé), `email_unverified`, `email_invalid`, `email_taken`, `rate_limited` (aussi au-delà de 30 connexions commencées par minute et par client, de 60 par minute pour un même /48 IPv6, ou de 600 connexions en cours pour un même /48). `X-Lingot-Error` porte le détail, sans code, jeton ni secret.

Hors v0 : liaison d'une identité à un compte existant, déconnexion chez le fournisseur, jeton d'accès et `userinfo`, autres algorithmes (PS256, EdDSA), client public sans secret.

## Supervision de production (8 décembre 2026)

Tout serveur `lingot serve` (et `lingot dev`) mesure, garde et montre son propre fonctionnement, sans configuration, sans service tiers et sans dépendance nouvelle. Rien à déclarer dans la source : la supervision n'est pas une construction du langage, c'est le serveur qui l'apporte.

**Mesures.** Par route **déclarée** (page `GET /items/{id}`, formulaire `POST /_action/nom`, API, téléchargement, `GET /_lingot/oidc/<nom>/start` et `/callback` de chaque fournisseur d'identité, plus sept cases fixes : fichiers statiques, `/_lingot/health`, `/_lingot/jobs`, la supervision, le mode `dev`, le direct `GET /_lingot/live` (flux ouverts et refusés, et son script) et « (no route) ») : requêtes par classe de statut (`2xx`, `3xx`, `401`, `403`, `404`, `429`, autres `4xx`, `5xx`), échecs d'action par code (`check ... else`, refus, paramètres ; 15 codes au plus par route, le reste sous `other`), percentiles p50, p95, p99 de la durée totale, temps moyen de lecture et d'écriture redb. Jamais l'URL brute, un identifiant, un paramètre : le nombre de séries est celui des routes de l'application. Pour le serveur : écritures et commits par seconde, durée des commits, flux `lingot-live` ouverts, sessions en base, taille de la base et du cache, mémoire résidente, processeur, fils, durée de marche ; tâches d'effets et de lots (en attente, échouées, nouvelles tentatives) et tâches planifiées. Les compteurs sont des atomiques sans verrou ; un histogramme log-linéaire (8 cases par octave, de 1 µs à 268 s) donne les percentiles à ±6,25 %.

**Rétention.** Séries à pas fixe : 10 s sur 1 h, 1 min sur 24 h, 1 h sur 30 jours pour le serveur ; 1 min sur 1 h et 1 h sur 7 jours pour chaque route (256 routes au plus). Elles sont écrites toutes les cinq minutes et à l'arrêt dans un fichier à part, `.<fichier>.monitor` à côté de la base (`0600`, écrit dans un temporaire puis renommé, jamais dans une transaction de requête, moins de 4 Mo au pire), et relues au démarrage. Un fichier absent ou abîmé : la supervision repart vide, le serveur démarre.

**Erreurs et lenteurs.** Les 50 dernières erreurs `5xx`, regroupées par empreinte (route, statut, code, message), avec leur nombre, première et dernière date, et l'identifiant de la dernière requête. Le message interne est nettoyé : texte entre guillemets, adresses, mots qui contiennent un chiffre de n'importe quelle écriture (nombres, jetons hexadécimaux ou base64, `٣`, `３`) et mots de plus de 16 caractères remplacés, caractères de contrôle, de direction (bidi) et de largeur nulle retirés, 160 caractères au plus. Les 20 requêtes les plus lentes de l'heure (et de la précédente), avec la part lecture, écriture et le reste (rendu, réseau). Aucun paramètre, corps, cookie ni valeur de ligne.

**Journal.** Une entrée par requête (date, identifiant, route déclarée, méthode, statut, durée, temps redb, compte en identifiant seul ou anonyme, code d'échec), par tâche de fond (effet, lot, tâche planifiée : fin, échec, nouvelle tentative) et par événement du serveur (démarrage, arrêt, rechargement, ticket délivré et échangé, alerte). L'identifiant part dans l'en-tête de réponse `X-Request-Id` (sauf sur un 404, qui reste identique à la réponse d'une route inconnue, et sur une réponse `public`, qu'un cache partagé servirait à tous avec le même identifiant : rapport n° 56, m11) et se retrouve dans les erreurs et les lenteurs ; c'est un compteur passé dans une permutation à clé (clé du serveur), unique dans le processus, qui ne dit ni l'ordre ni le volume des requêtes. Lignes JSON dans `.<fichier>.logs/` (dossier `0700`, fichiers `0600`), écrites par un fil à part via une file bornée (16 384 entrées ; pleine, la ligne est perdue et comptée). Requêtes et tâches : `journal-*.jsonl`, segments de 16 Mio, 128 Mio et 7 jours au plus. Chaque classe de lignes a son débit (après le rapport n° 44) : en moyenne par seconde, 20 requêtes réussies, 10 avertissements de requête (4xx, échecs d'action, refus de charge `busy` ou 429), 5 erreurs 5xx, 5 lignes de tâches, avec un crédit d'une minute de ce débit pour les pointes (1 200 requêtes réussies d'affilée...) ; les suivantes sont comptées (`journal_sampled`, `journal_sampled_warn`, `journal_sampled_error`, `journal_sampled_jobs`) et non écrites. Un site dont le trafic moyen reste sous ces débits voit donc toutes ses requêtes au journal ; un déluge soutenu n'en écrit qu'un échantillon (les mesures, elles, comptent tout) : toutes classes saturées ensemble, 128 Mio durent environ 3 h 30 ; un flot de `GET` anonymes seul, plus de 7 heures ; de 404, 13 heures. Seuls les événements du serveur sont toujours écrits. Part réservée : `events-*.jsonl` (16 Mio, 30 jours), les événements du serveur et les 5xx (6 par minute, les suivantes dans `journal-`, sous leur débit), qu'aucun déluge de requêtes ne fait tourner. Au démarrage, le dernier segment est repris s'il a de la place ; la rétention se juge aux octets et à l'âge. Une ligne illisible (pas de l'UTF-8) est sautée et comptée. Console : `LINGOT_LOG=off` la coupe, `LINGOT_LOG=json` écrit les mêmes lignes en JSON, sinon une ligne texte par requête : date, méthode, **route déclarée** (jamais le chemin demandé), statut, durées, code. Mêmes débits que le disque (sous journald, un déluge ferait tourner les journaux de tout l'hôte) ; une ligne par seconde au plus dit combien de lignes n'ont pas été écrites (`lingot: N log line(s) not written ...`, code `lines_not_written` en JSON).

**Accès.** `GET /_lingot/monitor` (tableau de bord HTML, sans aucun script : graphiques SVG rendus par le serveur, info-bulles natives, rechargement par `<meta http-equiv="refresh">`, plages `?range=1h|24h|30d`), `GET /_lingot/monitor/json` (les mêmes mesures, `?series=0` sans les séries ; aussi `GET /_lingot/monitor.json`, pour l'en-tête seul) et `GET /_lingot/monitor/logs` (journal filtré : niveau, genre, route, statut `5xx` ou `404`, depuis `15m`…`30d`, identifiant de requête, texte ; formulaire `GET` ; une valeur illisible est ignorée ; recherche hors des fils du serveur, 2 à la fois, arrêtée après 2 s). Jamais publiques : sans accès, ces routes répondent exactement comme une route inconnue. Deux accès : l'en-tête de l'opérateur (`[operator]`, comparé en temps constant), ou le cookie d'un humain. `lingot monitor <app>` demande au serveur, par sa socket Unix (celle de `lingot backup`), un ticket à usage unique valable 60 s. L'adresse `GET /_lingot/monitor?ticket=...` ne le consomme pas (ni `HEAD`, ni un robot d'aperçu) : elle sert une page sans script dont le bouton envoie le formulaire `POST /_lingot/monitor`, qui l'échange contre le cookie `lingot_monitor` (`HttpOnly; Secure; SameSite=Strict; Path=/_lingot/monitor`, 12 h, valable pour `/_lingot/monitor`, `/_lingot/monitor/json` et `/_lingot/monitor/logs`) et se recharge sans le ticket. En `http://` hors de `localhost`, `127.0.0.1` et `[::1]`, le navigateur refuserait ce cookie : l'échange est refusé (400, message), ticket intact. `X-Forwarded-Proto: https` n'est cru que si `[server] proxies` déclare un mandataire ; sans lui, seule la boucle locale est admise, connexion comprise (un tunnel `ssh -L` arrive de `127.0.0.1` ; un `Host: localhost` venu d'ailleurs ne suffit pas). Le `POST` d'échange exige `Content-Type: application/x-www-form-urlencoded` et, quand le navigateur les envoie, un `Origin` de l'hôte de `Host` (`Origin: null`, celui d'une page `no-referrer`, avec `Sec-Fetch-Site: same-origin`), sinon `Sec-Fetch-Site: same-origin`, sinon un `Referer` de cet hôte ; autrement, la réponse d'une route inconnue, ticket intact. L'événement `ticket_redeemed` note l'adresse du client (IPv4, ou /64 d'une IPv6) et son `User-Agent` (ASCII imprimable, 80 caractères). Ce cookie n'ouvre rien d'autre ; une session d'application n'ouvre pas la supervision. En-têtes : `Content-Security-Policy: default-src 'none'; style-src 'sha256-...'` (la seule feuille de la page), `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`.

**Terminal.** `lingot monitor <app> [--json]` : résumé (dernière minute, depuis le démarrage, processus, tâches, routes, dernières erreurs) et l'adresse du tableau de bord. `lingot logs <app> [--follow] [--json] [--level=warn] [--kind=request|job|server] [--route=...] [--status=5xx] [--since=1h] [--id=...] [--q=...] [--limit=50]` lit le journal sur disque (serveur en marche ou arrêté, avec les droits du compte qui possède la base) ; une option illisible est refusée (`invalid_option`, code 2) ; `--follow` suit les nouvelles lignes.

**Alertes (facultatives).** Section `[monitor.alerts]` de `lingot.toml` : `webhook = "https://..."`, `secret = "NOM"` (lu dans `LINGOT_SECRET_NOM`, envoyé en `Authorization: Bearer`), et au moins un seuil : `error_rate_percent` (taux de `5xx` sur 5 minutes, 20 requêtes au moins), `p95_ms` (p95 d'une route sur la dernière minute, 10 requêtes au moins ; ni « (no route) » ni les routes `/_lingot/*` du serveur, sauf la connexion OIDC, qui restent dans les mesures), `jobs_pending` (tâches en attente). Jugées chaque minute ; une alerte part après 3 jugements consécutifs au-delà du seuil, sa fin après 3 en deçà ; un `POST` JSON par le client sortant des effets (TLS vérifié), sans nouvelle tentative, inscrit au journal. Une section mal formée ne compile pas (E0130) ; `lingot serve` ne démarre pas sans `LINGOT_SECRET_NOM`.

**Fichier des séries illisible.** Absent : la supervision part vide. Abîmé : ignoré, réécrit. Illisible pour une autre raison (droits) : gardé tel quel, rien de cette marche n'est persisté, et la console comme le journal le disent.

## Traductions (8 décembre 2026)

Une application peut parler plusieurs langues. Le texte des gabarits vient alors de catalogues, un par langue, tous vérifiés à la compilation.

```toml
# lingot.toml
[i18n]
languages = "fr en"   # codes séparés par une espace ; la première est la langue par défaut
```

Codes admis : `en`, `fr`, `de`, `es`, `it`, `pt`, `nl`, `ja`, `zh`, `ko`. Pas de variante régionale (`fr-CA`), pas de code en double (E0130).

**Catalogues.** `messages/<code>.toml`, un par langue déclarée, ni plus ni moins (E0109). Format : une ligne `clé = "texte"` par message, commentaires `#`, lignes vides ; ni section, ni tableau, ni autre type de valeur. Clé : segments `[a-z][a-z0-9_]*` séparés par des points, 120 caractères au plus ; une clé n'en prolonge pas une autre (`a` et `a.b` ensemble sont refusés). Texte : non vide, 2 000 caractères au plus, échappements `\"` et `\\` seuls, paramètres `{nom}` (10 au plus), aucune balise (`<` suivi d'une lettre, de `/` ou de `!`) : un message est du texte, échappé à la sortie. Fichier : 1 Mio, 10 000 clés au plus. Toute faute de format est E0109.

**Pluriel.** Une clé qui varie avec un nombre a deux formes, `clé.one` et `clé.other` ; `ja`, `zh` et `ko` n'ont que `clé.other`. `{count}` y est obligatoire comme paramètre de l'appel. Formes : `one` pour 1 en `en`, `de`, `es`, `it`, `nl` ; pour 0 et 1 en `fr` et `pt` ; `other` sinon. Les formes `zero`, `two`, `few`, `many` sont refusées (E0109). `one` et `other` sont réservés aux formes du pluriel : une clé `filtre.other` seule est un pluriel incomplet, à renommer (`filtre.autre`) si ce n'en est pas un.

**Accord des catalogues (E0228).** Chaque clé existe dans chaque langue, avec les mêmes paramètres, plurielle partout ou nulle part ; chaque clé est appelée par au moins un gabarit. Une clé absente est signalée dans le catalogue à qui elle manque (à la ligne de la clé qui la précède dans l'ordre alphabétique), avec le fichier, la ligne et le texte de la langue qui l'a ; une autre discordance, à la ligne de la clé ; une clé inutilisée, dans le catalogue de la langue par défaut, avec l'appel à écrire et ses paramètres (`{{t 'cle' count=... nom=...}}`). Une clé n'est dite inutilisée que si tous les gabarits ont été lus : un gabarit refusé n'est pas lu jusqu'au bout, et ses clés seraient faussement déclarées inutilisées. Cette erreur, déduite des gabarits, est rendue après les leurs (rapport n° 50, A1).

**Appel.** `{{t 'clé'}}`, `{{t 'clé' nom=chemin count=chemin}}` : la clé entre apostrophes, puis un `nom=chemin` par paramètre du message, ni plus ni moins, dans un ordre quelconque. La valeur est un chemin de gabarit, jamais un littéral (E0120 pour la forme, E0227 pour le reste : clé inconnue, avec les clés voisines proposées ; clé mal formée, avec une clé valide proposée ; forme plurielle appelée directement (`'post.likes.one'`, dite comme telle) ; paramètre en trop ou manquant ; `count` qui n'est pas un `int` ; liste). Le résultat est échappé comme une sortie `{{chemin}}` : texte ou attribut. Un appel dans un attribut d'URL est refusé (E0227). Dans le contenu d'un élément, chaque paramètre `text` est entouré des marques d'isolement bidirectionnel U+2068 et U+2069 : un titre qui contient U+202E ne retourne pas la suite du message. Les isolements de la donnée sont d'abord équilibrés : un U+2069 qui ne ferme rien est retiré, un U+2066, U+2067 ou U+2068 jamais fermé est fermé (après le rapport n° 44) ; les plongements et forçages (U+202A à U+202E) restent, que le U+2069 final termine tous. Pas d'isolement dans un attribut, ni dans `<textarea>`, `<option>` ou `<title>` : leur contenu est la valeur d'un champ envoyé (ou le titre de l'onglet), où les marques deviendraient des données.

**Valeurs écrites selon la langue.** Dans un message seulement (une sortie `{{x}}` ne change pas) : `int` avec séparateur de milliers (`12 345` en français, `12,345` en anglais), `decimal` avec le séparateur décimal de la langue, `date` en toutes lettres (`8 décembre 2026`, `December 8, 2026`), `timestamp` avec l'heure, au fuseau `[server] timezone` (`8 décembre 2026 à 14:05`, `December 8, 2026 at 2:05 PM`), `text` et `id` tels quels, `null` vide. `bool`, énumération, `json` et `file` sont refusés (E0227) : on choisit le message par `{{#if}}`.

**Langue d'une requête.** Dans l'ordre : le cookie `lingot_lang` s'il nomme une langue déclarée ; sinon `Accept-Language` (poids `q` respectés, code exact puis langue de base, `*` et `q=0` ignorés, 1 Kio et 32 entrées lus au plus) ; sinon la première langue déclarée. `{{request.lang}}` la donne ; la réponse porte `Content-Language` et, à deux langues ou plus, `Vary: Cookie, Accept-Language`. Sans `[i18n]`, `request.lang` est inconnu (E0505).

**Changer de langue.** `GET /_lingot/lang/<code>?then=/chemin` pose le cookie `lingot_lang` (`HttpOnly`, `SameSite=Lax`, un an, `Secure` derrière un mandataire HTTPS) et renvoie (303) vers `then` s'il est un chemin local, sinon vers `/`. `then` décodé est refusé s'il ne commence pas par un seul `/`, commence par `/\`, contient une barre oblique inverse ou un caractère de contrôle ; une espace ou un caractère non ASCII y est réencodé en pourcent (`/u/élodie` revient à `/u/%C3%A9lodie`). `?then={{request.target}}` ramène à la même page, chaîne de requête comprise ; `{{request.path}}` sans elle. Un autre paramètre répond 400, un code non déclaré 404. Un lien vers `/_lingot/lang/<code>` d'une langue non déclarée, ou sans `[i18n]`, ne compile pas (E0515). Ce n'est qu'une préférence d'affichage : pas de jeton CSRF.

**Ce qui est vérifié en plus quand il y a deux langues ou plus.**

- `<html>` porte exactement `lang="{{request.lang}}"` (E0515).
- Aucun texte écrit : contenu d'élément, attributs `alt`, `title`, `placeholder`, `label`, `abbr`, `aria-label`, `aria-description`, `aria-placeholder`, `aria-roledescription`, `aria-valuetext`, `aria-braillelabel`, `aria-brailleroledescription`, `value` d'un `<input type="submit|button|reset">` et d'un champ texte sans `name` (jamais envoyé, seulement montré ; avec un `name`, la valeur est une donnée par défaut), chaîne CSS montrée à une personne (`<style>` ou attribut `style` : `content`, `quotes`, `list-style`, `list-style-type`, `text-overflow`, `text-emphasis`, `hyphenate-character`, `string-set`, et les descripteurs `symbols`, `additive-symbols`, `prefix`, `suffix`, `pad`, `negative` de `@counter-style` ; échappements `\42` décodés), valeur littérale d'un attribut `data-*` lu par `attr()` dans une telle propriété, chaîne d'une propriété personnalisée lue par `var()` (de proche en proche, d'un gabarit à l'autre), qui contient une lettre est refusé (E0516), avec la correction : une clé et un `{{t}}`. `font-family`, `grid-template-areas`, `url("...")`, un sélecteur ou un commentaire ne montrent rien. Les références se lisent comme le navigateur les lit : `&#69;`, `&#69` (sans `;`) et `&Eacute;` sont des lettres, `&nbsp;`, `&rarr;`, `&mdash;` et les autres références de symboles non. Les ponctuations, nombres et symboles restent libres.

**Limites.** Les pages d'erreur intégrées (phrase de Lingot) restent en anglais ; pas de variante régionale, pas de langue à d'autres formes de pluriel, une accolade littérale ne s'écrit pas dans un message.

## Exports de documents (8 décembre 2026)

Une application de gestion laisse ses utilisateurs emporter leurs données ou un rapport : la liste filtrée qu'ils voient, ouverte dans Excel ou LibreOffice ; une facture, une fiche ou un relevé à imprimer ou à garder en PDF. Deux voies, sans construction nouvelle pour la seconde.

### Export CSV : `download ... as csv`

```sql
view my_entries(q text = null) as
  select e.id, e.created_at, e.label, e.amount
  from entries e
  where e.owner = session.user_id and (:q is null or contains(lower(e.label), lower(:q)))
  order by e.created_at desc, e.id desc
  page 500;
policy my_entries: authenticated;

download "/exports/entries.csv" (q text = null) from my_entries(q => :q) as csv;
```

```html
<a href="/exports/entries.csv?q={{params.q}}" download>CSV</a>
```

Forme : `download "<chemin>" (<paramètres>) from <vue>(<arguments nommés>) as csv;`. `csv` n'est lu qu'après `as` et n'est pas réservé. Tout ce qui n'est pas dit ici suit `download` : chemin et paramètres d'une page, hors `/api/`, `/static/`, `/_action/`, `/_lingot/` (E0605), sans recouvrir une page ni un autre `download` (E0602) ; arguments d'un `load` ; `HEAD`.

**Ce qui compile** (sinon **E0605**, avec la correction) :

- La vue est une vue de liste : `page n` (l'export lit **toutes** les pages) ou `limit n`. Une vue `returns one`, ou qui rend un fichier, est refusée.
- Chaque colonne est une valeur : pas d'`array(select ...)` (une cellule ne porte pas une liste ; projeter un total, ou exporter la liste par sa propre vue). Un alias pointé (`as auteur.nom`) donne la colonne `auteur.nom`.
- Ni `cursor =>` ni `limit =>` : l'export suit lui-même le curseur de la vue (`limit` sur une vue sans `page n max m` reste E0212).
- Le dernier segment du chemin est le **nom du fichier**, littéral : minuscules, chiffres, `.`, `_`, `-`, fini par `.csv`, sans point en tête, 100 caractères au plus. Les paramètres viennent avant (`"/lists/{list_id}/items.csv"`) ou dans la chaîne de requête. Aucun nom de fichier ne vient d'une donnée.
- La règle de la vue n'est pas `operator` (E0306).
- Application traduite (`[i18n]`) : l'en-tête de chaque colonne est le message `csv.<vue>.<colonne>` de chaque catalogue (`csv.my_entries.label = "Libellé"`), sans paramètre ni pluriel. Un message absent, à paramètre, ou qui ne nomme aucune colonne de la vue est refusé (E0605, sur la déclaration, avec les lignes à écrire). Ces messages comptent comme employés (E0228 ne les dit pas inutilisés) tant qu'un `download ... as csv` lit la vue.

**Accès.** Celui de la vue, avec les réponses d'une page, jugé avant le premier octet : anonyme renvoyé à `login_page`, règle refusée 403, paramètre mal formé 400, `check` de la vue son code et son statut, budget dépassé 400 `too_costly`.

**Réponse 200.**

| En-tête | Valeur |
|---|---|
| `Content-Type` | `text/csv; charset=utf-8; header=present` |
| `Content-Disposition` | `attachment; filename="<nom>"; filename*=UTF-8''<nom>` |
| `X-Content-Type-Options` | `nosniff` |
| `Content-Security-Policy` | `default-src 'none'; sandbox` |
| `Cache-Control` | `private, no-store` |
| `Content-Language`, `Vary` | Dans une application traduite, comme une page. |
| `Content-Length` | Si tout tient dans le premier paquet ; sinon `Transfer-Encoding: chunked`. |

**Le fichier** (RFC 4180) :

- UTF-8 précédé de la marque d'ordre des octets (`EF BB BF`) : sans elle, Excel lit le fichier dans la page de code du poste. Fins de ligne CRLF. Première ligne : les en-têtes.
- Séparateur `,` et point décimal, dans toutes les langues : un export se relit par une machine (issue #8, 21 décembre 2026). `as csv local` choisit la forme de la langue de la requête pour un fichier qu'on ouvre d'un double clic dans un tableur : dans une application traduite dont la langue écrit les décimaux avec une virgule (`fr`, `de`, `es`, `it`, `pt`, `nl`), séparateur `;` et virgule décimale, ce qu'Excel attend. Les autres langues (`en`, `ja`, `zh`, `ko`) et une application sans `[i18n]` gardent `,`. `local` n'est lu qu'après `csv` et n'est pas réservé.
- Cellule entre guillemets si elle porte le séparateur, un guillemet (doublé : `""`), un retour chariot ou un saut de ligne.
- **Formules neutralisées.** Une cellule de texte (texte, énumération, `json`, en-tête) dont le premier caractère est une tabulation, un retour chariot ou un saut de ligne, ou dont le premier caractère après les blancs est `=`, `+`, `-`, `@` ou leur forme pleine chasse (`＝`, `＋`, `－`, `＠`), est écrite entre guillemets, précédée d'une apostrophe : `"'=1+1"`. Le tableur l'affiche comme du texte au lieu de l'exécuter (`=HYPERLINK(...)`, `=cmd|...`). Les nombres ne sont pas touchés : `-12.50` reste un nombre. Un texte fait d'un signe `+` ou `-` suivi seulement de chiffres, d'espaces, de points et de virgules (`-2`, `+33 6 12 34 56 78`) n'appelle rien et reste tel quel (rapport n° 80, 23 décembre 2026). Les autres restent neutralisés dans les deux formes, `as csv` comme `as csv local` : le texte exact se lit par une route JSON (`expose`, ou `download ... through`).
- Valeurs : `null` vide ; `id` et `int` en chiffres ; `decimal(s)` avec ses `s` décimales ; `bool` `true` ou `false` ; `date` `2026-12-08` ; `timestamp` à l'heure de `[server] timezone`, à la seconde, `2026-12-08 14:05:09` (forme qu'un tableur reconnaît ; l'heure UTC et la fraction restent dans `lingot export` et l'API) ; énumération par sa valeur ; `json` sous sa forme compacte.

**Volume.** L'export lit la vue par paquets de 1 000 lignes, chacun dans sa propre transaction de lecture, en suivant le curseur : la mémoire du serveur ne dépend pas du nombre de lignes, et aucune lecture n'est retenue pendant qu'un client lent reçoit (deux paquets prêts d'avance au plus). La règle et les `check` de la vue sont jugés à chaque paquet ; le budget `[server] max_rows_read` vaut par paquet. Ce n'est pas un instantané : une ligne écrite pendant l'export y figure ou non selon sa place par rapport au curseur ; aucune ligne n'y figure deux fois.

**Borne.** `[server] max_export_rows` (1 000 000 par défaut, de 1 000 à 10 000 000) : lignes envoyées au plus. Au-delà, comme pour toute erreur après le premier paquet (règle qui refuse désormais, budget, arrêt du serveur, client qui ne lit plus rien pendant 30 secondes), la réponse est **interrompue** : la connexion se ferme sans le dernier morceau, le navigateur affiche un téléchargement échoué. Jamais un fichier tronqué qui aurait l'air complet. Le journal note `export_too_large`, `export_idle`, `export_stopped`, `policy` ou le code de la vue. Pour un volume plus grand : filtrer par les paramètres de la route (période, statut), ou `lingot export` côté exploitation.

**Formes (issue #38, 28 décembre 2026).**
- `as csv plain` : le même fichier sans la marque d'ordre des octets, pour un programme qui lit l'en-tête tel quel. Exclusif de `local` (E0101).
- `as json` : `{"rows": [...]}`, chaque ligne écrite comme le ferait l'API (`expose`) : objet imbriqué d'un alias pointé, liste d'un `array(...)` (admis ici, une cellule CSV ne le porte pas). Le nom du fichier finit par `.json` (E0605). `Content-Type: application/json`, mêmes en-têtes de sécurité, mêmes paquets, mêmes places. Les en-têtes traduits et `local` ne s'y appliquent pas.
- `max n` après `as csv [local|plain]` ou `as json` : les n premières lignes dans l'ordre de la vue, puis le fichier se termine normalement. C'est la coupe déclarée d'un cahier des charges (« au plus 10 000 lignes »), pas une erreur. n va de 1 à `[server] max_export_rows` (E0605 au-delà, avec la valeur à écrire ou la clé à relever).
- `sort => :sort` : un export suit le tri que la route reçoit, parmi ceux que la vue déclare par `sort (...)`, comme un `load`. Une clé inconnue répond 400 `invalid_param`. `cursor` et `limit` restent refusés (E0605).

```
download "/cities/export.csv" (q text = null, sort text = null) from cities_page(q => :q, sort => :sort) as csv plain max 10000;
download "/cities/export.json" (q text = null, sort text = null) from cities_page(q => :q, sort => :sort) as json max 10000;
```

**Places.** 8 exports en cours au plus dans le serveur (`[server] max_exports`), 2 par compte (`max_exports_per_client` ; par adresse pour un visiteur anonyme d'une vue `public`), chacun de 1 à 64 : au-delà, 503 `busy`, `Retry-After: 5`. Un client parti rend sa place.

**Dans `lingot access`.** La route paraît sous l'origine `csv`, avec la règle de la vue ; la vue liste `csv get /exports/entries.csv` dans ses routes.

### Document imprimable

Une facture, une fiche, un relevé : une **page** ordinaire (sa vue, sa règle, son gabarit), et une feuille d'impression dans `static/`. Le navigateur met en page, coupe les pages, applique les polices et imprime, ou enregistre en PDF (Ctrl+P, « Enregistrer au format PDF »).

```html
<link rel="stylesheet" href="/static/app.css">
<link rel="stylesheet" href="/static/print.css" media="print">
```

```css
/* static/print.css */
@page { size: A4; margin: 15mm; }
header, nav, form { display: none; }
tr, .line { break-inside: avoid; }
.invoice + .invoice { break-before: page; }
```

Pas de bouton « Imprimer » : `window.print()` est du JavaScript, qu'un gabarit ne porte pas (depuis le 10 décembre 2026, un module client peut l'offrir) ; la page peut dire « Ctrl+P ». Ni `<style>` ni `style=` (neutralisés par la politique de contenu) : la feuille vient de `static/`. Lingot ne produit pas de PDF côté serveur (décision du 8 décembre 2026 : une bibliothèque PDF demanderait un moteur de mise en page, des polices embarquées et la gestion des écritures ; le navigateur fait déjà tout cela).

**Limites.** Pas de XLSX ni d'ODS (le CSV suffit aux deux tableurs) ; pas de choix du séparateur hors de la langue ; un export n'est pas un instantané ; un en-tête n'est traduit que dans une application à `[i18n]` ; pas de PDF généré par le serveur, pas d'en-tête ni de pied de page par feuille (`@page` avec marges seulement : les navigateurs ignorent la plupart des boîtes de marge).


## Composants d'interface (8 décembre 2026)

Une application qui déclare `[ui]` dans `lingot.toml` reçoit une feuille de style que Lingot produit à la vérification : les composants d'ExhaustiveUI (préréglage Aura), rendus en HTML natif, ses icônes, et un sous-ensemble fermé des utilitaires de Tailwind 4. Aucun composant n'envoie de JavaScript, sauf la liste filtrée (`ui="select filter"`), servie par Lingot (9 décembre 2026, tranche 2). Sans `[ui]`, rien ne change : `static/` et ses feuilles restent la voie, et seul l'attribut `ui` est refusé (E0517).

### `[ui]`

```toml
[ui]
theme = "aura"       # aura (défaut), lara, material ou nora
themes = "lara nora" # autres thèmes au choix du visiteur (tranche 4)
primary = "indigo"   # palette de la couleur primaire ; défaut emerald
dark = "auto"        # auto (prefers-color-scheme), light ou dark ; défaut auto
max_css_bytes = 140000       # plafond de la feuille, défaut 140000
max_css_gzip_bytes = 20000   # plafond compressée, défaut 20000
max_js_bytes = 24000         # JavaScript d'une page, défaut 24000
max_js_gzip_bytes = 8000     # compressé, défaut 8000
```

- `theme` : un préréglage d'ExhaustiveUI, `aura`, `lara`, `material` ou `nora` (tranche 4, 9 décembre 2026). Les quatre tiennent le contraste AA (texte 4,5:1, contours 3:1) en clair et en sombre pour les 22 palettes, vérifié par un test de `lingot-ui` ; Lingot surcharge les jetons qui ne le tenaient pas (Material : texte de la couleur primaire en sombre pour `indigo`, `violet`, `purple`, en clair pour `orange`, `amber`, `yellow`, texte des zones surlignées ; Nora : couleur primaire et surlignage en sombre, surlignage en clair).
- `themes` (facultatif) : les autres thèmes qu'un visiteur peut choisir, séparés par des espaces, sans `theme` ni doublon (**E0130**). Une feuille est faite par thème, mêmes composants et mêmes classes, et chacune tient le budget. Le lien `<a href="/_lingot/theme/<nom>?then={{request.target}}">` pose le cookie `lingot_theme` (un an, `HttpOnly`, `SameSite=Lax`) et revient à `then` (un chemin local, sinon `/`), comme le choix de la langue ; un autre paramètre : 400. Il nomme un thème offert, écrit en entier (**E0517**, avec le thème à ajouter à `themes` s'il est connu). Un thème non offert n'a pas de route (404) ; un cookie qui ne nomme pas un thème offert donne `theme`. La page lie la feuille du thème choisi et porte `Vary: Cookie`. `{{request.theme}}` donne le thème de la requête (sans `[ui]` : **E0505**). Aucun script : un lien et un cookie.
- Clair ou sombre au choix (31 décembre 2026, #46) : dans `themes`, un nom suivi de `-light` ou `-dark` (`themes = "aura-light aura-dark"`) offre ce thème dans ce seul mode, par le même lien et le même cookie ; `/_lingot/theme/aura` revient au thème par défaut, donc au système sous `dark = "auto"`. Sa feuille ne lit plus `prefers-color-scheme` : `color-scheme` y est fixé (un `light-dark()` de `static/` suit), une classe `dark:` y vaut toujours (sombre) ou jamais (clair). Deux noms de même feuille (`dark = "dark"` et `aura-dark`) : **E0130**.
- `primary` : une des 22 palettes de Tailwind (`slate`, `gray`, `zinc`, `neutral`, `stone`, `red`, `orange`, `amber`, `yellow`, `lime`, `green`, `emerald`, `teal`, `cyan`, `sky`, `blue`, `indigo`, `violet`, `purple`, `fuchsia`, `pink`, `rose`).
- Valeur inconnue, clé inconnue, nombre hors de 1000..1000000 : **E0130**, avec le nom voisin (`indgo` → `did you mean indigo?`, `primay` → `did you mean primary?`). Dans tout `lingot.toml`, une clé écrite deux fois dans sa section, ou une section ouverte deux fois (sauf `[oidc.<nom>]`), est refusée de même.
- Jetons : les valeurs d'ExhaustiveUI (`{primary.color}`, `{form.field.border.color}`...) sont résolues à la vérification ; une référence inconnue ou un cycle est un défaut des données de Lingot, refusé à la construction (tests de `lingot-ui`). Les variables CSS suivent les noms de Tailwind 4 (`--color-indigo-600`, `--color-primary-500`, `--color-surface-200`, `--radius-md`) ; une valeur qui change avec le mode sombre devient `--ui-<jeton>`. La feuille ne déclare que les variables qu'elle lit.

### Composants : `ui="<composant> <option>..."`

```html
<form lingot-action="register" class="flex flex-col gap-4">
  <label ui="label">Email <input ui="input fluid" type="email" name="email"></label>
  <small ui="error">Invalid address, or already registered.</small>
  <label ui="label"><input type="checkbox" ui="switch" name="news"> News</label>
  <button ui="button">Create the account</button>
</form>
```

| Composant | Éléments | Options |
|---|---|---|
| `button` | `<button>`, `<a>` | gravité `secondary`, `success`, `info`, `warn`, `help`, `danger`, `contrast` ; `outlined`, `text`, `link` ; `small`, `large` ; `rounded` ; `raised` ; `fluid` |
| `input` | `<input>` texte (`text`, `email`, `password`, `search`, `tel`, `url`, `number`, `date`, `time`...) | `small`, `large` ; `filled` ; `fluid` ; `calendar` (sur `type="date"` seul : le sélecteur de date) |
| `textarea`, `select` | `<textarea>`, `<select>` natif | `small`, `large` ; `filled` ; `fluid` ; `markdown` (`textarea` seul, 10 décembre 2026 : barre d'outils et aperçu, voir « Texte mis en forme ») |
| `checkbox`, `radio` | `<input type="checkbox">`, `<input type="radio">` | `small`, `large` ; `filled` |
| `switch` | `<input type="checkbox">` (ajoute `role="switch"`) | |
| `file` | `<input type="file">` | `fluid` |
| `label` | `<label>` | |
| `error` | `<small>`, `<p>`, `<span>`, `<div>` | |
| `message` | `<div>`, `<p>`, `<section>`, `<aside>` | `success`, `warn`, `error`, `secondary`, `contrast` (défaut info ; `role="alert"` pour `error` et `warn`, sinon `status`) ; `outlined`, `simple` ; `small`, `large` |
| `card` | `<div>`, `<article>`, `<section>`, `<aside>`, `<li>` | |
| `tag` | `<span>`, `<a>` | `secondary`, `success`, `info`, `warn`, `danger`, `contrast` |
| `badge` | `<span>` | gravités de `tag` ; `small`, `large`, `xlarge` |
| `avatar` | `<img>`, `<span>` (la première lettre de son texte) | `large`, `xlarge` ; `circle` |
| `icon` | `<svg>` vide | un nom d'icône d'abord ; `sharp` ; `solid` ; `light`, `bold` ; `small`, `large`, `xlarge` ; `spin` |
| `accordion` | `<details>` (`name` : un seul ouvert) | `outlined` |
| `tabs` | `<div>` de `<details name>` (un seul `name`, un ouvert, 16 au plus), ou `<nav>` nommé de liens (`aria-current="page"`) | `fluid` |
| `dialog` | `<dialog>` avec `id` littéral et un nom | `small`, `large`, `xlarge` ; `top`, `bottom` |
| `drawer` | `<dialog>` avec `id` littéral et un nom | `left` (défaut), `right`, `top`, `bottom` ; `large`, `full` |
| `menu` | `<div>`, `<nav>` avec `id` littéral | `top` ; `end` |
| `popover` | `<div>`, `<section>`, `<aside>` avec `id` littéral | `top` ; `end` |
| `tooltip` | `<span>` enfant direct d'un `<button>` ou d'un `<a>` | `top` (défaut), `bottom`, `left`, `right` |
| `toast` | `<div>`, `<p>`, `<section>` ; `sticky` : `<dialog>` avec `id` | gravités de `message` ; `top-left`, `top-center`, `top-right`, `bottom-left`, `bottom-center`, `bottom-right` (défaut) ; `sticky` |
| `datatable` | `<table>` | `striped` ; `gridlines` ; `hover` ; `small`, `large` ; `sticky` (en-tête collé) ; `editable` (10 décembre 2026 : voir « Tableau éditable ») |
| `sort` | `<th>` d'un `datatable`, avec une colonne : `ui="sort name"` | |
| `paginator` | `<nav>` nommé, avec un chargement : `ui="paginator tasks"` | |
| `empty` | `<div>`, `<section>`, `<p>`, `<td>`, `<li>` | |
| `breadcrumb` | `<nav>` nommé d'un `<ol>` | |
| `steps` | `<ol>` | `vertical` |
| `progress` | `<progress>` (avec libellé) | `success`, `warn`, `danger` ; `small`, `large` |
| `meter` | `<meter>` (avec libellé) | `small`, `large` |
| `skeleton` | `<div>`, `<span>` (`aria-hidden` posé) | `circle`, `text` |
| `sidenav` | `<nav>` nommé | |
| `divider` (T5) | `<hr>`, `<div>` (un texte court) | `vertical` (`<hr>`) ; `dashed`, `dotted` ; `start`, `end` (`<div>`) |
| `fieldset` (T5) | `<fieldset>`, `<legend>` en premier | |
| `panel` (T5) | `<section>`, `<div>`, `<article>`, `<aside>`, `<header>` en premier | |
| `chip` (T5) | `<span>`, `<a>`, `<li>` | |
| `inputgroup` (T5) | `<div>`, `<span>` : un champ `input` ou `select`, des `<span>` et des boutons | |
| `iconfield` (T5) | `<span>`, `<div>` : une icône et un `input` | |
| `floatlabel` (T5) | `<label>` : un `input` ou `textarea`, puis `<span>` | `in`, `on` |
| `iftalabel` (T5) | `<label>` : un `input`, `textarea` ou `select`, puis `<span>` | |
| `slider` (T5) | `<input type="range">` (avec libellé) | `fluid` |
| `selectbutton` (T5) | `<fieldset>` : `<legend>`, puis des `<label>` à case ou bouton radio sans `ui` | `fluid` |
| `togglebutton` (T5) | `<label>` à une case sans `ui` | `small`, `large` |
| `listbox` (T5) | `<select size>` (2 au moins) ou `multiple` | `fluid` |
| `timeline` (T5) | `<ol>`, `<ul>` de `<li>` | `horizontal` |
| `buttongroup` (T5) | `<div>` nommé (`role="group"` posé) | |
| `overlaybadge` (T5) | `<span>` qui contient un `ui="badge"` | |
| `scrolltop` (T5) | `<a>` nommé (`href="#top"` posé) | |
| `scrollpanel` (T5) | `<div>`, `<section>` nommés (`tabindex="0"`, `role="region"` posés) | |
| `toolbar` (T5) | `<div>`, `<header>` | |
| `carousel` (T5) | `<ul>`, `<ol>` nommés de `<li>` (`tabindex="0"` posé) | `wide` |
| `tree` (T5) | `<ul>` ; branche `<details>` à `<summary>` en premier | |
| `password` (T6) | `<input type="password">` à `autocomplete="current-password"` ou `"new-password"` | `small` `large` ; `filled` ; `fluid` ; `meter` |
| `inputotp` (T6) | `<input>` à `maxlength` de 4 à 8 (`autocomplete="one-time-code"` posé) | `small` `large` ; `filled` ; `text` |
| `rating` (T6) | `<fieldset>` de boutons radio (à choisir) ; `<span>` vide à `data-rating` (à lire, `role="img"` posé) | `small` `large` |
| `scheduler` (T6) | `<div>` (`role="group"` posé), `<section>` nommés, qui contiennent la boucle de leurs événements | `week` `day` `month` ; `sunday` |
| `profile` (T6) | `<header>`, `<section>`, `<div>` | `center` |
| `chart` (14 décembre 2026) | `<figure>`, `<div>` (`role="group"` posé) nommés, qui contiennent la boucle de leurs points ; `<span>` pour `sparkline` (`role="img"` posé) | `bar` `line` `area` `pie` `donut` `sparkline` ; `horizontal` ; `stacked` ; `zero` ; `small` `large` |

`datatable` admet aussi `stack` (T5) : sous 40rem, chaque ligne devient une carte ; chaque `<td>` porte `data-label` (**E0518**) ; `stack` et `editable` s'excluent (**E0517**).

`select` admet aussi `filter` : la liste filtrée (section suivante), sans `multiple` ni `size`.

Les noms d'ExhaustiveUI et de PrimeNG sont compris et redirigés dans le `fix` (`inputtext` → `input`, `toggleswitch` → `switch`, `dropdown` → `select`, `datepicker` et `calendar` → `input calendar`, `table` → `datatable`, `pagination` → `paginator`, `stepper` → `steps`, `progressbar` → `progress`, `knob` → `meter`, `panelmenu` → `sidenav`, `fileupload` → `file`, `autocomplete` → `select filter`, `tabview` → `tabs`, `confirmdialog` → `dialog`, `sidebar` → `drawer`, `overlaypanel` → `popover`, `tieredmenu` → `menu`, `pi` → `icon`, `snackbar` → `toast` ; depuis le 10 décembre 2026, `markdown`, `editor`, `richtext`, `wysiwyg` → `textarea markdown`, `datagrid`, `grid`, `spreadsheet` → `datatable editable` ; tranche 5 : `separator` → `divider`, `checkboxgroup` et `radiobuttongroup` → `fieldset`, `splitbutton` → `buttongroup`, `segmented` → `selectbutton`, `inlinemessage` → `message simple small`, `inputnumber` → `input`, `timepicker` → `input` à `type="time"`, `treeview` → `tree`, `backtotop` → `scrolltop`, `range` → `slider`).

Rendu : l'attribut `ui` disparaît, ses classes `ui-*` passent en tête de `class` (`class="ui-button ui-button-outlined mt-2"`), et les attributs du composant s'ajoutent s'ils manquent. Échappement, URL, `E05xx` : inchangés.

Un gabarit (avec ou sans `[ui]`) ne contient aucun caractère de contrôle, sauf tabulation, saut de ligne, retour chariot et saut de page : **E0501**, avec la position. Les diagnostics montrent un caractère de contrôle venu de la source sous la forme `\u{1b}`, jamais brut.

**Refusés (E0517)** : `ui` sans `[ui]` ; valeur interpolée ; composant ou option inconnus (nom voisin proposé) ; deux options d'un même groupe ; deux `class` sur l'élément, ou `class` sans valeur ; composant sur un élément qu'il n'admet pas ; `aria-invalid` ou `aria-describedby` écrits sur un champ `ui`, `id` écrit sur un `ui="error"`, `role`, `aria-live`, `popover` ou `open` écrits sur un composant qui les pose (Lingot les pose). Un attribut écrit deux fois sur un élément : **E0501**. Dans une application `[ui]`, `style=` et `<style>` : **E0501** (la politique des pages les ignore).

**Accessibilité (E0518).**

- Chaque champ `ui` (`input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `file`) a un libellé : il est dans un `<label>` qui porte un texte ou une interpolation, ou son `id` littéral est nommé par un `<label for>` non vide du même gabarit, ou il porte `aria-label` non vide, ou `aria-labelledby` vers un `id` littéral du gabarit.
- Un champ `ui` à `name` littéral dans un formulaire `lingot-action` est rendu, quand ce formulaire a échoué et que `request.error_field` le nomme, avec la classe `ui-invalid` et `aria-invalid="true"`.
- `ui="error"` suit son champ `ui` dans le même formulaire : il est rendu seulement quand ce formulaire a échoué et que `request.error_field` nomme ce champ, reçoit `id="<action>-<champ>-error"`, et le champ reçoit `aria-describedby` vers lui. Un seul message par champ, fermé dans le même bloc (`{{#if}}`, `{{#each}}`), avec un texte ou une interpolation, sans `hidden` ni `aria-hidden`. Un `<input>`, `<select>`, `<textarea>` ou `<button>` sans `ui` placé entre le champ et le message le sépare de lui : refusé (le message parlerait du mauvais champ).
- **Le formulaire qui a échoué.** Un formulaire qui contient un champ `ui` nommé porte un champ caché de plus, `_form`, son rang parmi les formulaires de la même action dans la page (1, 2...). L'échec garde l'action et ce rang dans `lingot_flash` ; au retour, seuls les champs et messages du formulaire de même action et de même rang sont marqués. Deux formulaires `like` dans un `{{#each}}`, un formulaire de connexion dans l'en-tête et un autre dans la page : un seul est marqué, et les `id` restent uniques. `_form` absent ou invalide (client qui poste à la main) vaut 1. `request.error_field` et `request.error` restent lisibles partout, pour les conditions écrites par l'auteur. Limite : le rang se lit sur la page rendue de nouveau ; si une ligne s'ajoute avant le formulaire entre l'envoi et le retour, la marque passe au voisin.
- Contrastes et focus : ceux d'Aura, relevés là où Aura reste sous les seuils du WCAG (1.4.11, 3:1 pour un contour qui dit où est le champ). Le contour d'un champ et le fond d'un interrupteur éteint passent à `surface.500` (`surface.600` au survol ; en sombre `surface.500`, survol `surface.400`), le contour d'un champ invalide en clair à `red.600`, et l'anneau de focus des champs devient un trait plein de 2 px de la couleur primaire (Aura n'en dessine aucun). Ces écarts vivent dans `crates/lingot-ui/data/lingot.tokens`. La feuille ne retire aucun contour. Texte atténué lisible dans les deux modes : `text-surface-500 dark:text-surface-400`.

### Icônes

```html
<button ui="button"><svg ui="icon plus"></svg> New project</button>
<a ui="button text" href="/alerts"><svg ui="icon bell"></svg><span ui="tooltip">Notifications</span></a>
<svg ui="icon heart solid large" class="text-red-500"></svg>
```

- Les 278 icônes d'ExhaustiveUI (`packages/icons`, MIT), chacune en deux styles : arrondi (défaut) et `sharp` ; trait (défaut) ou `solid` ; épaisseur `light`, normale ou `bold` (exclue avec `solid`). Taille `1em` : l'icône suit la taille du texte ; `small`, `large`, `xlarge` la changent, `spin` la fait tourner (arrêtée sous `prefers-reduced-motion`). Couleur : `currentColor`, donc `text-*`.
- Le dessin est écrit dans la page à la vérification (`<path d="...">` dans le `<svg>`, avec `viewBox`, `width`, `height`, `fill`, `stroke`) : seules les icônes employées partent, sans requête ni police. L'élément s'écrit vide (`<svg ui="icon x"></svg>` ou `<svg ui="icon x" />`).
- Nom inconnu : **E0517**, avec le voisin (`hom` → `home`), le nom d'ExhaustiveUI renommé (`star-fill` → `star` avec `solid`), l'alias courant (`close` → `times`, `settings` → `cog`, `delete` → `trash`), le préfixe `pi-` retiré ; les logos de marque ne sont pas fournis. Les noms sont listés dans la recette `interface`.
- Accessibilité : une icône est décorative (`aria-hidden="true"`), sauf si elle porte `aria-label` ou `aria-labelledby` (`role="img"`) ; `aria-label="{{x}}"` vide au rendu la rend décorative. Un `<button>`, un `<a>` ou un `<summary>` qui ne contient qu'une icône doit avoir un nom : un texte `sr-only`, une infobulle, ou `aria-label` (**E0518**, `a <button> that holds only an icon has no name`). Ne comptent pas : un texte dans un élément `hidden` (sans variante qui le montre) ou `aria-hidden`, dans un `{{#if}}` sans `{{else}}` ou dans un `{{#each}}`. `aria-labelledby` nomme un `id` littéral du gabarit. Un bouton `ui="button"` qui ne montre qu'une icône (hors infobulle et `sr-only`) devient carré (`ui-button-icon-only`) ; un bouton qui montre aussi un avatar, une image ou une seconde icône (un chevron) ne l'est pas (rapport n° 48, M3). Un bouton ne rétrécit pas sous son contenu (`min-width: min-content`) : dans une barre serrée, ce sont ses voisins qui cèdent. Un `<a ui="button">` a un `href` (**E0517**, `` an `<a ui="button">` has no `href` ``) : sans lui, le lien n'est ni atteint au clavier ni annoncé ; un `<button>` envoie un formulaire ou ouvre un dialogue (rapport n° 50, B5).
- Refusés (E0517) : `viewBox`, `fill`, `stroke`, `width`, `height`... écrits sur une icône (Lingot les pose) ; un contenu dans le `<svg>`.

### Composants riches sans JavaScript

Ils reposent sur des éléments et attributs du navigateur : `<details name>`, `popover`, `<dialog>` et les commandes `commandfor` / `command`.

```html
<button ui="button danger" commandfor="confirm" command="show-modal"><svg ui="icon trash"></svg> Delete</button>
<dialog ui="dialog" id="confirm" aria-labelledby="confirm-title">
  <h2 id="confirm-title">Delete the project?</h2>
  <p>This cannot be undone.</p>
  <footer>
    <button ui="button text secondary" commandfor="confirm" command="close">Cancel</button>
    <form lingot-action="delete_project"><input type="hidden" name="id" value="{{project.id}}"><button ui="button danger">Delete</button></form>
  </footer>
</dialog>

<button ui="button text" popovertarget="account">Account</button>
<div ui="menu end" id="account">
  <a href="/settings"><svg ui="icon cog"></svg> Settings</a>
  <hr>
  <form lingot-action="auth_logout"><button><svg ui="icon sign-out"></svg> Sign out</button></form>
</div>

<div ui="tabs">
  <details name="plan" open><summary>Personal</summary><p>One seat.</p></details>
  <details name="plan"><summary>Team</summary><p>Ten seats.</p></details>
</div>

{{#if request.result.id}}<div ui="toast success"><p>Published.</p></div>{{/if}}
```

- **Dialogue et tiroir.** `<dialog ui="dialog">` ou `ui="drawer"`, avec un `id` littéral et un nom (`aria-label` ou `aria-labelledby`, sinon **E0518**), hors `{{#each}}` (**E0517**, comme `ui="menu"` et `ui="popover"` : chaque ligne répéterait l'`id`, et le bouton de chaque ligne ouvrirait la surcouche de la première ; pour agir sur une ligne, le dialogue vit sur la page de cette ligne). Un bouton l'ouvre par `commandfor="<id>" command="show-modal"` et le ferme par `command="close"` (ou `request-close`) ; Échap ferme. Un premier titre est le titre, un `<footer>` porte les boutons, à droite.
- **Menu et popover.** `ui="menu"` ou `ui="popover"`, avec un `id`, reçoivent `popover="auto"` ; un bouton `popovertarget="<id>"` les ouvre sous lui (`top` : au-dessus ; `end` : alignés à droite). Échap ou un clic ailleurs ferme. Dans un menu, `<a>`, `<button>` et `<form>` sont des entrées, `<hr>` un séparateur, un `<p>` un en-tête.
- **Commandes.** `command` et `commandfor` vont ensemble, sur un `<button>`. Commandes admises : `show-modal`, `close`, `request-close`, `toggle-popover`, `show-popover`, `hide-popover` ; une commande `--x` (qui demanderait un script), inconnue ou interpolée : **E0501**. Lingot ajoute `popovertarget` et `popovertargetaction` au bouton, et `popover="auto"` au dialogue : un navigateur sans commandes ouvre le dialogue en popover ; les écrire sur un bouton à commande : **E0501**.
- **Cibles (E0501).** `commandfor` et `popovertarget` nomment un `id` littéral, jamais interpolé  ; une surcouche n'est pas dans un `{{#each}}` (**E0517**). L'élément existe dans la page (gabarit, mise en page, inclusions) ; `show-modal`, `close`, `request-close` visent un `<dialog>` ; `*-popover` et `popovertarget` un élément `popover` (`ui="menu"`, `ui="popover"`, `popover` écrit), jamais un dialogue `ui`.
- **Onglets.** `ui="tabs"` sur un `<div>` de `<details>` de même `name`, chacun commençant par son `<summary>`, un seul `open`, 16 au plus, sans autre enfant ni texte (**E0517**) : les `<summary>` forment la barre, qui défile si elle déborde ; l'onglet ouvert ne se ferme pas d'un clic. Ou sur un `<nav>` nommé (`aria-label`, **E0518**) de liens, dont un porte `aria-current="page"` (onglets entre pages).
- **Accordéon.** `<details ui="accordion">` ; même `name` sur plusieurs : un seul ouvert.
- **Infobulle.** `<span ui="tooltip">` enfant direct d'un `<button>` ou d'un `<a>` (ailleurs, dans un `<b>` ou une autre infobulle : **E0517**) : visible au survol et au focus clavier, lue comme le nom du bouton ; le pointeur peut passer du bouton à l'infobulle sans qu'elle disparaisse (WCAG 1.4.13). Échap la cache sans déplacer le focus ni fermer le dialogue qui la contient ; elle revient au survol ou au focus suivant (tranche 4 : petit module `tooltip`, servi sur les pages qui ont une infobulle).
- **Notification.** `ui="toast"` : fixée dans un coin (en bas à droite par défaut, l'en-tête reste visible), elle s'efface après 6 s (pas au survol ni au focus). `sticky` la garde : elle s'écrit `<dialog ui="toast sticky" id="t">` et contient un bouton `commandfor="t" command="close"` (sinon **E0517**). Elle se rend dans un `{{#if}}`, d'ordinaire sur `request.result` après une action. `role="alert"` pour `error` et `warn`, sinon `status`. Une notification déjà là au chargement n'est pas annoncée par une région vivante : le module `toast` (tranche 4) recopie son texte, un instant après, dans une région cachée du même rôle, ce qu'un lecteur d'écran lit ; il la vide après 7 s.

**Prise en charge et repli** (relevés sur MDN et caniuse, décembre 2026). `popover`, `<dialog>`, `<details name>` : tous les navigateurs actuels. Commandes `commandfor` : Chrome 135, Firefox 144, Safari 26.2 (Baseline décembre 2025) ; avant, le dialogue s'ouvre en popover non modal, sans fond. Onglets : `::details-content` (Chrome 131, Firefox 143, Safari 18.4) ; avant, panneaux empilés. Position du menu (`position-area`, Chrome 129, Firefox 147, Safari 26) ; avant, centré dans la fenêtre. Sans `@starting-style`, pas d'animation d'entrée.

### Liste filtrée : le premier module JavaScript

```html
<label ui="label" for="country">Country</label>
<select ui="select filter fluid" id="country" name="country" required>
  <option value="">Choose a country</option>
  <optgroup label="Europe"><option>France</option><option>Germany</option></optgroup>
</select>
```

- Sans script, c'est un `<select>` natif. Avec, un module remplace sa vue par un champ `role="combobox"` et une `role="listbox"` (modèle du W3C APG, liste à complétion avec sélection automatique) : la frappe filtre les options (sans accents ni casse), la première est mise en avant, ↓ ↑ Page↑ Page↓ déplacent, Entrée choisit, Échap ferme puis efface. Tab et la perte du focus valident le texte s'il nomme une option, sinon l'option mise en avant, sinon rendent au champ le choix précédent. Le `<select>` caché garde la valeur et part avec le formulaire ; libellé (nom accessible stable), `required` (message du navigateur si le texte ne nomme aucune option), `aria-invalid`, `aria-describedby` passent au champ ; retour arrière (`pageshow`) et `reset` le resynchronisent. Une option vide donne le texte d'attente, `<optgroup>` les groupes (`role="group"`), `disabled` une option qu'on ne choisit pas. Saisie par méthode d'entrée (IME) respectée. Cent options affichées au plus, puis « +N » : 5 000 options restent sous 25 ms par frappe.
- Refusée (**E0517**) dans une zone `lingot-live`, directement ou par une inclusion : la zone réécrite perdrait le choix en cours.
- Le module est servi par Lingot, jamais écrit par l'application : `/_lingot/ui/combobox.<empreinte>.js`, `text/javascript`, immuable, gzip, `ETag` ; chargé par `<script type="module">` avant `</body>`, sur les seules pages qui emploient `select filter`. La politique des pages reste `default-src 'self'` : ni script en ligne ni `eval`.
- Options : celles de la page. Pas de source paginée côté serveur.

### Données et navigation (tranche 3, 9 décembre 2026)

Le tableau, le tri et les pages passent par l'adresse : chaque état a un lien, sans script. Lingot écrit les adresses ; l'auteur écrit les textes (langue de la page).

```html
<table ui="datatable striped hover">
  <thead><tr><th ui="sort name">Name</th><th ui="sort code" class="text-right">Code</th><th>Region</th></tr></thead>
  <tbody>
    {{#each countries.rows as c}}<tr><td>{{c.name}}</td><td class="text-right">{{c.code}}</td><td>{{c.region}}</td></tr>
    {{else}}<tr><td colspan="3" ui="empty">No country matches.</td></tr>{{/each}}
  </tbody>
</table>
<nav ui="paginator countries" aria-label="Pages"><a rel="first">First</a><a rel="prev">Previous</a><a rel="next">Next</a></nav>
```

- **Tableau.** `<table ui="datatable">` est rendu dans un `<div class="ui-datatable-wrap">` qui défile en largeur sur un petit écran (la page, elle, ne déborde pas) ; `sticky` borne sa hauteur et colle l'en-tête. Il montre le chargement de son premier `{{#each <load>.rows}}`.
- **En-tête triable.** `<th ui="sort <colonne>">` reçoit `scope="col"`, `aria-sort` sur la colonne du tri en cours (`ascending`, `descending` ; l'ordre écrit de la vue vaut quand `sort` est absent), un lien qui porte son texte et une icône décorative. Le lien trie par la colonne ; sur la colonne déjà triée, il inverse le sens. Il garde la requête de la page (filtres, `limit`), sans `cursor` : le tri repart de la première page.
- **Pagination.** `<nav ui="paginator <load>">` nommé, avec `<a rel="next">` et, au choix, `<a rel="first">` et `<a rel="prev">`, sans `href`, `role` ni `aria-disabled` (Lingot les écrit). `next` mène au `next_cursor` du chargement ; `first` à la première page, tri et filtres gardés. Sans page suivante (ou sur la première), le lien est rendu sans `href`, avec `role="link"` et `aria-disabled="true"` : il n'est plus focalisable, et reste annoncé comme un lien désactivé. **Page précédente (tranche 4).** `prev` mène à la page d'avant : son curseur (`{{x.prev_cursor}}`) est signé avec un sens « avant », et la vue est lue à rebours depuis la première ligne de la page ; à l'aller-retour, chaque page revient identique (ni doublon ni trou), et la page d'avant la première est la première page pleine. Un curseur « avant » forgé, repris avec d'autres filtres ou un autre tri, ou passé à l'API : 400 `invalid_cursor`. Une vue lue par recherche ou par distance ne se lit pas à rebours : `prev` y est refusé (**E0522**). Pas de numéros ni de total : compter coûterait une lecture de toutes les lignes.
- **E0522** quand le lien manque : chargement inconnu de la page (voisin proposé) ou d'une seule ligne, pagination d'une vue sans `page n` ou à laquelle la page ne passe pas `cursor`, colonne que la vue ne déclare pas dans `sort (...)`, page qui ne passe pas `sort`.
- **Refusés (E0517)** : `aria-sort` écrit (Lingot le pose), `sort` hors d'un `datatable` ou deux fois la même colonne, un lien de pagination sans `rel="first"`, `rel="prev"` ou `rel="next"` (`rel="previous"` compris), deux fois le même, avec `href`, `aria-disabled`, `tabindex` ou `target` ; une pagination sans `rel="next"` ; un `datatable` triable sans `{{#each}}` ; un fil d'Ariane sans `aria-current="page"`, des étapes sans `aria-current="step"`. **E0518** : `paginator`, `breadcrumb`, `sidenav`, `tabs` sans nom (`aria-label` ou `aria-labelledby` non vides), un en-tête triable sans texte, `progress` (« progress bar has no label ») et `meter` (« meter has no label ») sans libellé, un lien de pagination sans texte.
- **Structure, robuste aux blocs (rapport n° 48, M5).** Un en-tête triable n'est pas dans un `{{#each}}`, un lien de pagination ni dans un `{{#if}}` ni dans un `{{#each}}` (E0517) : leur nombre est celui de la source. `aria-current` (fil d'Ariane, étapes, menu latéral) est écrit une fois, hors bloc, avec la bonne valeur (`page` ou `step`) ; le fil d'Ariane est un `<ol>` dont la page courante est le dernier `<li>`. Le texte d'un en-tête triable est fixe : littéral, message traduit, ou les deux branches d'un `{{#if}}`. Rien d'interactif (`<a>`, `<button>`, champ, `<details>`, `<label>`, `<iframe>`, `<object>`, `<embed>`, `<audio>`, `<video>`, ni élément à `tabindex`, `contenteditable` ou `role`) dans un en-tête triable ni, hors ses liens, dans une pagination ; un lien de pagination n'est ni `hidden` ni `aria-hidden` ; un squelette est vide (ni texte ni élément) et sans `aria-hidden`, `tabindex`, `role` ni `aria-*` écrits (E0517). Ces composants, les étapes, le fil d'Ariane, le menu latéral et la rangée d'onglets ne contiennent pas d'inclusion `{{> nom}}` : leur structure se juge dans le gabarit où ils sont écrits (E0517, rapport n° 49) ; le composant entier peut vivre dans une inclusion, et un panneau d'onglets en contenir une. Un nom ou un texte fait seulement d'espaces, d'`&nbsp;`, de caractères sans largeur ou de contenu `hidden`/`aria-hidden` est vide ; `aria-labelledby` vers un élément vide est refusé (E0518). Les dates littérales d'un calendrier (`min`, `max`, `value`) existent (`2027-02-30` et l'an 0 refusés) et `value` est entre les bornes (E0517) ; un `<label>` contient un seul champ, `ui` ou non (E0518).
- **Liens écrits par Lingot.** Les liens de tri et de pagination gardent le chemin de la page et n'en recopient que les paramètres déclarés, sauf ceux qu'un `else 'code'` a écartés (le message ne revient pas à chaque tri) ; une adresse de plus de 2 048 octets perd sa requête, pas son chemin.
- **Fil d'Ariane.** `<nav ui="breadcrumb" aria-label="...">` d'un `<ol>` de `<li>` ; le dernier porte la page courante, `<span aria-current="page">`. Séparateurs dessinés en CSS, retournés en RTL. Trop long, il passe à la ligne.
- **Étapes.** `<ol ui="steps">` de `<li>` (un lien ou un `<span>`), un `aria-current="step"` : numéros par compteur CSS, étapes d'avant marquées faites, trait jusqu'à la suivante ; `vertical` les empile. Depuis le 12 décembre 2026, des étapes faites de liens peuvent n'en marquer aucune : Lingot pose alors `aria-current="step"` sur le lien dont le `href`, même interpolé, est le chemin de la page servie. Une étape marquée à la main l'emporte, et aucun lien n'est alors marqué. Ni marque ni lien : **E0517**. Depuis le rapport n° 64, une seule étape est courante : après le chemin, Lingot compare la requête de chaque lien (`/order?step=2`) aux paramètres de la page servie, valeurs par défaut comprises, et marque le lien qui en nomme le plus ; à égalité, le premier. Sans marque écrite, un lien au moins mène à une page de l'application, et deux étapes n'ont pas la même adresse littérale (**E0517**). Depuis le rapport n° 65, les étapes à venir peuvent rester du texte (`<li><a href="/cart">Cart</a></li><li><a href="/pay">Pay</a></li><li>Done</li>`) : c'est la forme d'un parcours écrit une fois dans un gabarit partagé, dont les étapes suivantes ne sont pas encore atteignables. N'est refusé que ce qui ne peut marquer aucune étape : aucun lien local, ou aucun lien vers le chemin d'une page déclarée (`/zz`, `/cart/`). Deux écritures d'une même adresse sont une adresse : l'ordre des paramètres, `%20` et `+`, `%61` et `a`, un `&` final, `/t` et `/t?`, un fragment, deux interpolations identiques des paramètres de la page. Limites : une page dont l'étape n'a pas de lien ne marque rien ; `n=1` et `n=01`, ou une valeur par défaut écrite, ne se comparent qu'au rendu, où le premier lien est marqué.
- **Progression et jauge.** `<progress ui="progress">` et `<meter ui="meter">` natifs, stylés ; sans `value`, la barre de progression est indéterminée (animée, sauf mouvement réduit). La jauge prend la couleur de sa zone (`low`, `high`, `optimum`).
- **Squelette, état vide, menu latéral.** `ui="skeleton"` (vide, `aria-hidden` posé par Lingot, lueur arrêtée sous `prefers-reduced-motion`) ; `ui="empty"` centre une icône, un texte et une action ; il n'est jamais dans le corps d'un `{{#each}}`, où il se répéterait à chaque ligne, mais dans son `{{else}}` ou hors boucle (**E0517**, rapport n° 50, B4), et garde l'affichage d'une cellule sur un `<td>` : Lingot y écrit une boîte collée au bord visible du tableau, de la largeur de la zone visible, si bien que le message reste lisible quand le tableau défile en largeur sur un téléphone (rapport n° 48, M2) ; `<nav ui="sidenav">` : liens, titres de groupe (`<p>`), séparateurs (`<hr>`), page courante par `aria-current="page"`.

### Sélecteur de date : le second module JavaScript

```html
<label ui="label">Arrival <input ui="input calendar" type="date" name="arrival" min="2026-12-10" max="2027-06-30" data-calendar-label="Choose the arrival date"></label>
```

- **Nom du bouton (tranche 4).** `data-calendar-label` nomme le bouton qui ouvre le calendrier, suivi de la date choisie (« Choose the arrival date, Friday, January 15, 2027 ») : un texte de l'application, traduisible (`{{t '...'}}`), aucun texte en dur dans Lingot. Absent ou vide : **E0518** (« the button of a calendar has no name »).
- **Modal (tranche 4).** Tant que le calendrier est ouvert, le reste de la page est `inert` (sauf le champ et son bouton : y revenir ferme le calendrier) ; tout redevient actif à la fermeture.

- Sans script, le champ natif reste et porte la valeur. Avec, le module ajoute un bouton et un dialogue (`role="dialog"`, `aria-modal`, nommé par le mois) qui contient une grille (`role="grid"`) : modèle « Date Picker Dialog » de l'APG. Flèches (jour, semaine ; inversées en RTL), Début et Fin (semaine), Page↑ Page↓ (mois), Maj+Page↑ Page↓ (année) ; Entrée ou Espace choisit et écrit `AAAA-MM-JJ` (événements `input` puis `change`) ; Échap ferme sans rien changer ; Tab reste dans le dialogue ; le focus revient au bouton.
- `min` et `max` sont respectés : les jours hors bornes ne sont ni focalisables ni choisissables, la navigation s'arrête aux bornes.
- Langue : le `lang` le plus proche du champ (sinon celui de la page). Noms des mois et des jours, premier jour de la semaine (`Intl.Locale` `getWeekInfo`), texte du bouton « aujourd'hui » (`Intl.RelativeTimeFormat`) : tout vient d'`Intl`, aucun texte en dur. Les flèches de navigation sont nommées par le mois ou l'année qu'elles montrent (« février 2030 »), jamais par rapport à aujourd'hui. Les années 1 à 99 sont lues telles quelles.
- **Placement (rapport n° 48, H1, H2).** Le panneau s'ouvre sous le champ, aligné sur son début logique (à droite en RTL) ; s'il n'y tient pas, aligné sur sa fin, puis au-dessus du champ. S'il ne tient d'aucun côté (petit écran, zoom), il est fixé au centre de la fenêtre, borné par elle et défilable. Il se replace quand la fenêtre change de taille. Le focus rendu au champ ferme le panneau.
- Au doigt (`pointer: coarse`), le module ne fait rien : le sélecteur natif du téléphone est meilleur. Le module est servi sur la page quand même (un `<script>` ne se charge pas selon un média) ; il agit aussi sans pointeur (clavier seul).
- Refusés (**E0517**) : `calendar` sur un autre `type` que `date`, ou dans une zone `lingot-live` ; `step` (le calendrier offrirait des jours que le navigateur refuse) ; `min` ou `max` littéral qui n'est pas une date `AAAA-MM-JJ`, `min` après `max`. **E0518** : deux champs dans un même `<label>` (le second n'aurait pas de nom propre). Module servi comme celui de la liste filtrée, sur les seules pages qui l'emploient (`/_lingot/ui/datepicker.<empreinte>.js`) ; politique des pages inchangée.

### Formulaire sans rechargement : `ui="form"` (interface riche, tranche 1, 9 décembre 2026)

```html
<form ui="form" lingot-action="add_remark" data-form-offline="{{t 'form.offline'}}"
      data-form-failed="{{t 'form.failed'}}" data-form-expired="{{t 'form.expired'}}">
  <label ui="label">Remark <textarea ui="textarea" name="body"></textarea></label>
  <small ui="error">Between 2 and 200 characters.</small>
  <button ui="button">Add</button>
</form>
<ul lingot-live>{{#each remarks.rows as r}}<li>{{r.body}}</li>{{/each}}</ul>
{{#if request.result.id}}<div ui="toast success"><p>Remark added.</p></div>{{/if}}

<form ui="form autosave" lingot-action="save_draft" data-form-offline="..." data-form-failed="..."
      data-form-expired="..." data-form-saving="Saving…" data-form-saved="All changes saved."
      data-form-conflict="Changed in another window: the latest version is shown." data-form-kept="Your text, not saved:">
  <input type="hidden" name="version" value="{{draft.version}}"> ...
</form>
```

- **Forme.** Un composant de plus, `form`, sur un `<form lingot-action>` : un mot, comme les autres composants, et tout ce qu'un formulaire moderne attend sans option à choisir. L'option `autosave` enregistre seule. Sans script, rien ne change : POST, 303, message flash, la page entière.
- **Envoi.** Le module (`/_lingot/ui/form.<empreinte>.js`, servi sur les seules pages qui l'emploient) envoie le formulaire par `fetch`, même corps (jeton CSRF compris, `multipart` si le formulaire l'est), avec l'en-tête `X-Lingot-Form: <action> <rang>` (rang parmi les formulaires de la page qui appellent la même action, à partir de 1). Pour cette requête seulement, le serveur remplace le 303 par `200` (succès) ou par le statut du code d'échec (`400`, `403`, `404`, `409`...), avec `X-Lingot-Location: <adresse>` et `Cache-Control: no-store`. Une action qui exige une session, envoyée sans session : `401`, `X-Lingot-Error: unauthenticated`, la même adresse (la connexion) que le 303 (rapport n° 54, m8). Tout `401` de Lingot porte `WWW-Authenticate` : `Bearer` pour l'API JSON, `Lingot-Session` sinon (rapport n° 55, m7). `X-Lingot-Location` ne désigne qu'une page ou un téléchargement de l'application : un `_back` qui n'en désigne pas donne `/` (m9), comme un chemin dont un paramètre typé ne se lit pas (`/notes/abc` pour `/notes/{id}` : rapport n° 56, m10). Origine, jeton et règles d’accès : inchangés, jugés avant tout ; un refus d'origine ou de jeton n'a pas d'`X-Lingot-Location`. ~~le message flash est posé comme d'habitude ; le module se rabat alors sur l'envoi ordinaire~~ (révisé le 9 décembre 2026, rapport n° 54 : le message ne passe plus par le cookie, et le module ne renvoie jamais un formulaire).
- **Retour.** Une adresse qui n'est pas la page d'où vient le formulaire : le module y va (`location.assign`). ~~Sinon, il relit la page avec le même en-tête~~ (révisé le 9 décembre 2026, rapport n° 54, M1 : la relecture, une seconde requête, pouvait rendre la version écrite par un autre entre-temps). Sinon, la réponse porte elle-même la page, rendue comme toujours (même gabarit, message de l'action) dans la lecture que le fil d'écriture ouvre juste après la validation de cette action, avant toute autre écriture, et `X-Lingot-Fragment: 1`. Le serveur n'en envoie que des morceaux : `<template data-part="form" data-count="N">` (ce formulaire, vidé ou marqué), un `data-part="live"` par zone `lingot-live`, un `data-part="toast"` par notification hors du formulaire. Le formulaire est reconnu à ses champs cachés (le plus de valeurs égales à celles envoyées, à égalité le rang) : une ligne ajoutée ou retirée par un autre ne fait plus marquer ni rendre un autre formulaire (M3). Révisé le 10 décembre 2026 (rapport n° 57, G2) : seul est retenu un formulaire dont **chaque** champ caché envoyé est égal à la valeur envoyée, sauf les paramètres de version de l'action (ceux que son `check ... status 409` compare à une colonne que son `update` écrit) et les champs de Lingot ; une ligne qui a quitté la page (tri, filtre, page suivante) ne fait jamais rendre le formulaire d'une autre ligne, même de version égale. Si aucun ne convient, la réponse n'a pas de formulaire et le module recharge la page. Le module remplace le formulaire et les zones (une zone qui a le focus est gardée), montre et annonce la notification (`role="status"`, dans le dialogue modal ouvert s'il y en a un). ~~Si la page n'a plus le même nombre de ces formulaires, elle est rechargée.~~ Rien n'est rechargé. Un succès ferme le `<dialog>` qui contient le formulaire, et ce qui a été tapé pendant l'envoi reste dans le formulaire vidé (m4, m7). Une requête GET avec l'en-tête rend toujours la page coupée (au rang).
- **Erreurs.** Le champ fautif est marqué par le serveur comme avant (`aria-invalid`, `aria-describedby`, message) ; le module garde ce qui a été tapé et les champs cachés d'origine (la version d'une ligne n'est adoptée qu'après un succès), et met le focus sur le premier champ fautif. Pendant l'envoi, `aria-busy="true"` et boutons `disabled` ; un second envoi n'en fait pas un second. Hors ligne ou réseau coupé : `data-form-offline` dans une zone `role="alert"`, rien de tapé n'est perdu. Une réponse sans `X-Lingot-Location` n'est jamais suivie d'un nouvel envoi (l'action a pu s'exécuter, m1) : `data-form-expired` pour `401` et un refus de jeton ou d'origine (`403`), `data-form-gone` pour `404`, `data-form-too-large` pour `413` (ces deux-là facultatifs), sinon `data-form-failed` ; la saisie reste. Un refus (`403`, `404`, `409`) rend les champs cachés tels qu'envoyés, jamais la version lue pour un autre visiteur (rapport n° 55, m8).
- **Retour arrière** (rapport n° 55, M5). Une page servie depuis le cache avant-arrière est rechargée si rien n'y attend d'être enregistré. ~~Dans un formulaire `autosave` ou qui a `data-form-kept`~~ (révisé le 10 décembre 2026, rapport n° 56, M3) Dans un formulaire dont l'action vérifie une version (`check ... status 409`), avec ou sans `autosave`, un texte restauré par le navigateur (différent de la valeur rendue par le serveur) n'est jamais envoyé avec la version du nouveau rendu : le champ reprend la valeur du serveur, le texte restauré est gardé à côté sous `data-form-kept`, et `data-form-conflict` est annoncé. Une case ou une liste restaurée reprend aussi la valeur du serveur, et `data-form-conflict` l'annonce (m5). Seul un retour arrière ou un rechargement est jugé ainsi : ce qui est tapé avant que le module ne s'exécute, sur une page neuve, reste et part à la frappe suivante (m1).
- **Validation à la sortie d'un champ.** Lingot écrit sur le formulaire (`data-rules`) ce qu'il sait de l'action : champ requis, longueur (`length(:p) between`, `>=`, `<=`), bornes d'un entier, `only(:p, '...')`, forme d'un `int`, `id`, `decimal(s)`, `date`. Le module les juge quand on quitte un champ (jamais à chaque touche) et montre le `ui="error"` du champ, que Lingot rend caché tant que le serveur n'a rien dit : le même texte, traduit, que le serveur. Il n'empêche pas l'envoi ; le serveur reste la référence. Un message qui ne s'écrit qu'à `request.error == '...'` montre sa branche `{{else}}`.
- **Sauvegarde automatique.** `autosave` envoie après une seconde sans frappe et à la sortie d'un champ modifié ; `data-form-saving` puis `data-form-saved` dans une zone `role="status"` (`aria-live` poli), « enregistré » seulement si rien n'a été tapé depuis l'envoi (m5). Le formulaire reste en place : après un succès, ses champs cachés (la version que cette sauvegarde a écrite) viennent de la réponse ; les marques d'erreur aussi. Un `409` montre `data-form-conflict` (`role="alert"`) : ~~l'enregistrement s'arrête~~ (révisé le 9 décembre 2026, rapport n° 54, m10) le module relit la page, montre la version actuelle dans le formulaire et garde la saisie à côté de chaque champ, en lecture seule, sous `data-form-kept` ; rien n'est écrit avant une nouvelle frappe, qui part sur cette version. Rien n'est jamais écrasé. Seuls un réseau coupé et un `502`, `503` ou `504` font réessayer, après 2, 4... 64 s, six fois au plus (puis au retour en ligne ou à la frappe suivante) ; tout autre refus arrête la sauvegarde avec son texte (M2). Une saisie non enregistrée (arrêt, hors ligne) fait demander le navigateur avant de quitter la page (`beforeunload`). L'action doit avoir un `check ... status 409` qui compare par `=` une colonne de version à un paramètre, avant un `update` de la même table qui l'écrit : `check exists (... version = :version) else 'stale' status 409; update ... set version = :version + 1`.
- **Refusés.** **E0518** : `data-form-offline`, `data-form-failed` ou `data-form-expired` absent ou vide ; avec `autosave`, `data-form-saving`, `data-form-saved`, `data-form-conflict` ou `data-form-kept` absent ou vide ; sans `autosave`, `data-form-kept` ou `data-form-conflict` absent ou vide quand l'action vérifie une version (rapport n° 56, M3 : même heuristique que pour `autosave`) ; `data-form-gone` ou `data-form-too-large` vide. **E0517** : `ui="form"` sans `lingot-action` ou dans une zone `lingot-live`, directement ou par une inclusion (la zone réécrite perdrait la saisie) ; `data-form-*` hors d'un `<form ui="form">`, ou `data-form-saving` et `data-form-saved` sans `autosave` ; `data-form-kept` ou `data-form-conflict` vers une action qui ne vérifie pas de version (rapport n° 56) ; `autosave` vers une action sans `check ... status 409` qui compare une colonne écrite par son `update` à un paramètre (heuristique : elle ne prouve ni que le `check` et l'`update` visent la même ligne, ni que la colonne change). **E0506** : deux versions de langue d'un gabarit qui diffèrent par la valeur d'un `ui` (composant ou option). Les textes sont ceux de l'application (`{{t '...'}}` permis), aucun dans Lingot. Changement cassant du 9 décembre 2026 (rapport n° 54) : `data-form-failed` et `data-form-expired` sont requis, `data-form-kept` avec `autosave`.
- **Événement.** Un formulaire remplacé reçoit `lingot:swap` : la liste filtrée et le calendrier qu'il contient sont repris.
- **Fins de ligne.** Un paramètre `text` reçu (formulaire, envoi du module, API) a ses `\r\n` et `\r` lus `\n` avant les règles : la longueur et la base sont les mêmes par tous les chemins (rapport n° 54, m11).
- **Limites.** ~~La notification d'un succès suivie d'un rechargement (nombre de formulaires changé) est perdue~~ (plus de rechargement, 9 décembre 2026) ; un formulaire `autosave` ne mène pas ailleurs ; la validation ne connaît que les règles d'un seul paramètre ; deux formulaires de même action aux champs cachés identiques se distinguent par leur rang seul.

### Tableau éditable : `ui="datatable editable"` (interface riche, tranche 2, 10 décembre 2026)

```html
<table ui="datatable editable" aria-labelledby="t">
  <thead><tr><th id="h">Title</th><th>Words</th></tr></thead>
  <tbody>{{#each notes.rows as n}}<tr>
    <td><form ui="form" lingot-action="rename_note" data-form-offline="..." data-form-failed="..."
          data-form-expired="..." data-form-conflict="..." data-form-kept="...">
      <input type="hidden" name="id" value="{{n.id}}"><input type="hidden" name="version" value="{{n.version}}">
      <input ui="input small" name="title" value="{{n.title}}" aria-labelledby="h">
      <small ui="error">2 to 40 characters.</small>
      <button ui="button small">Save</button>
    </form></td>
    <td>{{n.words}}</td>
  </tr>{{/each}}</tbody>
</table>
```

- **Forme.** Une option de `datatable`. Une cellule éditable est un `<td>` (ou `<th>`) dont l'enfant direct est un `<form ui="form">` : les clés de la ligne en champs cachés, **un** champ visible avec `ui`, un bouton d'envoi. Une colonne, une action ; une cellule sans formulaire est en lecture. Choix (10 décembre 2026) : HTML n'admet pas de `<form>` autour d'un `<tr>`, et l'attribut `form=` sépare le champ de son formulaire, ce que ni le jeton CSRF, ni le marquage des erreurs, ni la coupe de la réponse (`data-part="form"`) ne suivent. Le formulaire par cellule réemploie tel quel le protocole de `ui="form"` : erreurs par champ, version et `409`, CSRF, règle d'accès de l'action à chaque envoi, envoi ordinaire sans script.
- **Clavier** (APG *Data Grid*, module `datatable`). La table reçoit `role="grid"`, un seul arrêt de tabulation (la cellule active), les cellules sans formulaire `aria-readonly="true"`, et les boutons des cellules `hidden`. Flèches (inversées en écriture de droite à gauche), Début et Fin dans la ligne, Ctrl+Début et Ctrl+Fin, Page↑ et Page↓ (cinq lignes). Entrée ou F2 éditent, une lettre tapée édite en remplaçant ; Entrée enregistre (par `requestSubmit`, seulement si la valeur a changé), Échap rend la valeur rendue par le serveur et efface le refus, Tab enregistre et passe à la cellule suivante, Espace coche une case et l'enregistre ; quitter la cellule enregistre.
- **Après l'envoi.** `lingot:swap` porte le statut (`detail`). Succès : les champs cachés que la réponse a changés (la version) sont recopiés dans les autres cellules de la ligne qui portaient l'ancienne valeur. Refus avec un champ marqué : la cellule reste en édition, saisie gardée. Autre refus : `data-form-conflict` (`409`), `data-form-gone` (`404`) ou `data-form-failed` dans la zone `role="alert"` du formulaire.
- **Une ligne, un envoi à la fois** (rapport n° 57, M1). Tant qu'une cellule d'une ligne attend sa réponse, l'envoi d'une autre cellule de la même ligne attend, puis part avec la version que la première a écrite : pas de faux conflit avec soi-même, quelle que soit la latence.
- **Ligne qui change de place** (rapport n° 57, G2). Si l'écriture fait sortir la ligne de la page (grille triée par la colonne modifiée, filtre), la réponse ne contient pas son formulaire (voir « Formulaire sans rechargement ») et la page est rechargée ; le module vérifie en plus que la cellule rendue montre la valeur envoyée, et recharge sinon. Rien n'est jamais recopié d'une autre ligne. Une valeur en attente dans la même ligne (M1) est alors perdue, jamais écrite ailleurs.
- **Nom** (rapport n° 57, m9). La grille a un nom, `aria-label` ou `aria-labelledby` vers un `id` du gabarit (**E0518**) : un lecteur d'écran le dit en y entrant. Sans script, chaque cellule garde son bouton ; ses noms sont ceux qu'écrit l'auteur (`aria-label="Save {{n.title}}"` les distingue).
- **Refusés (E0517).** Un tableau `editable` sans cellule éditable (le message nomme l'inclusion d'où viendraient ses cellules : elles s'écrivent dans le gabarit du tableau), ou dans un autre ; dans un tableau éditable, un `<form>` qui n'est pas l'enfant direct d'une cellule ou n'est pas un `ui="form"`, un champ visible hors d'un formulaire de cellule ; un formulaire de cellule sans champ visible, avec des champs de plusieurs noms (deux `<input>` de même nom dans `{{#if}}`/`{{else}}`, une case cochée ou non, sont une colonne), avec un champ sans `ui`, ou sans bouton. L'action, ses paramètres et ses textes sont vérifiés comme pour tout `ui="form"` (E0507, E0503, E0504, E0518).
- **Limites.** Une cellule s'enregistre seule (pas de validation d'une ligne entière) ; ni ajout ni suppression de ligne dans la grille ; pas de copier-coller de plusieurs cellules.

### Texte mis en forme : `{{markdown x}}` et `ui="textarea markdown"` (interface riche, tranche 2, 10 décembre 2026)

```html
<textarea ui="textarea markdown" name="body" aria-label="Text"
  data-markdown-labels="Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview">{{note.body}}</textarea>
<article>{{markdown note.body}}</article>
```

- **Stockage et rendu.** Une colonne `text`, en Markdown restreint ; `{{markdown x}}` le rend côté serveur (`lingot_ui::markdown`, analyseur écrit à la main, sans dépendance). Choix (10 décembre 2026) : une construction de gabarit plutôt qu'un type de colonne. Le texte reste un `text` pour les vues, les `check`, la recherche et l'API ; seul l'affichage change, au point où le gabarit le demande, et le contrôle du placement se fait à la lecture du gabarit, comme pour `{{#code}}`.
- **Syntaxe.** Paragraphes ; titres `##` et `###` (`#` reste du texte : le `<h1>` est celui de la page) ; listes `-`, `*`, `+` et `1.` ; citation `>` ; bloc de code entre trois accents graves ; dans une ligne, `**gras**`, `__gras__`, `*italique*`, `_italique_`, `` `code` `` et `[texte](adresse)`. Un lien n'est pris que si l'adresse commence par `https://` suivi d'un hôte, ou est relative (pas de `:` avant le premier `/`, `?` ou `#`, pas de `//` en tête) et sans espace, contrôle, `<`, `>`, guillemet ni accent grave ; sinon tout le lien reste du texte. Le texte d'un lien s'arrête au premier `]` (`[[a](/x)` est un lien de texte `[a`) et ne contient pas d'autre lien.
- **Garanties.** Balises produites : `div` (l'enveloppe `class="markdown"`), `p`, `h2`, `h3`, `ul`, `ol`, `li`, `blockquote`, `pre`, `code`, `strong`, `em`, `a` ; seuls attributs : `class="markdown"` et `href="..." rel="nofollow ugc"`. Une liste numérotée qui ne commence pas à 1 porte aussi `start="N"` (un entier de neuf chiffres au plus). Tout autre caractère est échappé : ni balise écrite, ni `javascript:`, ni `on*`, ni `style`, ni image. Une adresse qui contient un caractère invisible ou de direction (U+200B à U+200F, U+202A à U+202E, U+2060 à U+2064, U+2066 à U+2069, U+FEFF, trait d'union conditionnel...) n'est pas un lien ; dans le texte, les forçages de direction (U+202A à U+202E, U+2066 à U+2069) sont retirés, les autres caractères restent (rapport n° 57, m7).
- **Temps linéaire, pour tout texte** (révisé le 10 décembre 2026, rapport n° 57, G1 : `[` répété devant une longue adresse refusée coûtait N × M). Imbrication bornée à 4 ; un lien se juge en temps constant (fermeture, fin et validité de l'adresse lues dans des tables calculées une fois par texte, sans copie ; un `]` refusé l'est pour tous les `[` qui le partagent) ; une recherche de fermeture qui échoue n'est pas refaite ; et un budget de 64 opérations par caractère : au-delà, le reste du texte s'écrit échappé, sans marque. Les tests comptent les opérations (au plus 24 par caractère, budget jamais atteint) sur 25 motifs pathologiques et un fuzz de motifs répétés, et mesurent le rapport de temps de 16 à 64 Kio.
- **Placement.** `{{markdown x}}` rend des blocs : refusé (**E0120**) dans `<head>`, `<title>`, `<textarea>`, `<option>` et un élément de texte (`<p>`, `<a>`, `<code>`, `<span>`, `<button>`, un titre...) ; depuis le rapport n° 57 (M2), aussi en enfant direct d'un élément qui ne tient pas de bloc (`<table>`, `<thead>`, `<tbody>`, `<tr>`, `<ul>`, `<ol>`, `<dl>`, `<select>`, `<picture>`, `<video>`...) et à toute profondeur dans `<template>`, `<noscript>`, `<iframe>`, `<xmp>`, `<plaintext>`, `<listing>`, `<frameset>`, `<object>`, `<svg>`, `<math>`, `<canvas>` ; depuis le rapport n° 58 (m3), le parent direct doit être l'un des éléments où un bloc va : `<body>`, `<main>`, `<div>`, `<section>`, `<article>`, `<aside>`, `<nav>`, `<header>`, `<footer>`, `<search>`, `<li>`, `<dd>`, `<td>`, `<blockquote>`, `<details>`, `<figure>`, `<figcaption>`, `<form>`, `<fieldset>`, `<dialog>` (une liste blanche, plutôt que la liste des refusés, qui oubliait `<output>`, `<meter>`, `<bdo>`, `<rt>`... ; `<th>`, `<dt>`, `<summary>` et `<address>` refusent un titre) ; et par une inclusion écrite à l'une de ces places, à toute profondeur, y compris le `{{> content}}` d'une mise en page (l'erreur est sur l'inclusion et nomme le gabarit qui a le `{{markdown}}`) ; dans un attribut, **E0501** ; une valeur qui n'est pas un `text`, et `{{markdown}}` sans chemin ou vers un champ inconnu, **E0505** (rapport n° 57 : la spécification disait E0120).
- **Champ** (module `markdown`). Une barre d'outils (APG *Toolbar* : `role="toolbar"`, un arrêt de tabulation, flèches, Début, Fin) avant le champ : gras, italique, lien, titre (`##` → `###` → rien), liste, liste numérotée, citation, code, et un bouton d'aperçu `aria-pressed`. Ctrl+B, Ctrl+I, Ctrl+K dans le champ (`aria-keyshortcuts`). Les outils écrivent la syntaxe autour de la sélection, annulable (`execCommand("insertText")`). Un champ dans un `<label>` en sort, nommé par `for`, pour que les boutons ne prennent pas son nom. L'aperçu (`role="region"`) vient du serveur : `POST /_lingot/ui/markdown` (une route à part dans la supervision, rapport n° 57, m1), corps `text/plain` de 64 Kio au plus (sinon `413` : l'aperçu montre, en `role="alert"`, le `data-form-too-large` du formulaire, ou son `data-form-failed` ; hors ligne, son `data-form-offline` ; m2), en-tête `X-Lingot-Markdown: 1` exigé (sinon `400`), réponse `text/html` sans cache, `Content-Security-Policy: default-src 'none'; sandbox`, servie seulement si une page a un champ Markdown. Pas de `contenteditable` : un `<textarea>` reste un champ que le navigateur, les lecteurs d'écran et l'envoi ordinaire connaissent ; sans script, il ne reste que lui.
- **Refusés.** **E0518** : `data-markdown-labels` absent, vide, ou qui ne nomme pas les dix parties (barre, huit outils, aperçu), séparées par `|` ; une partie faite de blancs, d'`&nbsp;` ou de caractères sans largeur, écrits ou en référence, est vide ; seul un `{{t '...'}}` est accepté comme valeur non littérale, compté au rendu, toute autre interpolation est refusée (rapport n° 57, m3, m4). **E0517** : un champ Markdown dans une zone `lingot-live`, directement ou par une inclusion, que le message nomme comme champ Markdown (la zone réécrite perdrait la saisie) ; `data-markdown-labels` ailleurs que sur un `textarea markdown`.
- **Mode éditorial : `{{markdown x editorial}}`** (30 décembre 2026, demande du site zockerfux). Le gabarit déclare que le texte vient de la rédaction de l'application, pas d'un visiteur. Trois ajouts au rendu, rien d'autre :
  - les liens n'ont pas de `rel` : un maillage interne est suivi par les moteurs ;
  - `![alt](/chemin "légende"){width=800 height=450}` donne `<img src alt [width height] loading="lazy" decoding="async">`. L'adresse est un chemin de même origine (`/…`, jamais `//`, aucun schéma), admis comme celle d'un lien ; le titre est facultatif (300 caractères au plus) ; la taille est facultative, deux entiers de 1 à 10 000, et une taille fausse reste du texte. Une image seule dans son paragraphe devient `<figure>`, avec `<figcaption>` quand elle a un titre ;
  - un tableau simple : une ligne d'en-tête `| a | b |`, une ligne `|---|:---:|`, puis des lignes `| … |`. Les cellules sont du texte en ligne, et `\|` y écrit une barre. L'alignement n'est pas rendu.

  Une autre image (autre origine, adresse refusée) reste du texte. Un autre mot après le chemin est refusé (**E0120**, `unknown mode`) ; la correction nomme les deux modes. Le temps reste linéaire : la fin d'un titre et celle d'une taille sont lues dans les tables du texte, et un essai passe les charges pathologiques connues et des images sans fermeture sans que le budget serve. Balises en plus : `img`, `figure`, `figcaption`, `table`, `thead`, `tbody`, `tr`, `th`, `td` ; attributs en plus : `src`, `alt`, `width`, `height`, `loading`, `decoding`. Le Markdown d'un visiteur (`{{markdown x}}`) ne change pas.

### Sélecteurs : `ui="multiselect"` et `ui="reference <vue>"` (interface riche, tranche 3, 10 décembre 2026)

```html
<select multiple ui="multiselect" name="notes" aria-label="Notes"
  data-multiselect-labels="Remove|No match|1 match|# matches">
  {{#each notes.rows as n}}<option value="{{n.id}}">{{n.title}}</option>{{/each}}
</select>
<select ui="reference find_notes" name="note_id" required aria-label="Note"
  data-reference-labels="No match|1 match|# matches|Search failed">
  <option value="">Search a note</option>
</select>
```

- **Plusieurs valeurs, un paramètre `json`.** Un `<select multiple name="p">` d'un formulaire `lingot-action` (natif ou `ui="multiselect"`) exige que `p` soit un paramètre `json` de l'action (**E0507** sinon). Le serveur réunit les valeurs envoyées sous ce nom, dans leur ordre, en une liste JSON d'identifiants : `p=3&p=8` donne `[3,8]`. Chaque valeur est un identifiant écrit canoniquement (entier de 1 à 2⁵³ − 1, la borne d'un `id`, chiffres seuls, sans zéro en tête ; 2⁶⁴ − 1 jusqu'au rapport n° 58, m6) ; sinon le formulaire est refusé, `invalid_param` sur ce champ. Rapport n° 58 (M1) : un doublon, que seul un envoi forgé produit, est retiré (le premier reste, l'ordre est gardé) ; plus de 1 000 valeurs distinctes : `invalid_param`. Aucune valeur : le paramètre est absent et prend son défaut (`json = null`). L'action lit la liste par `json_each(:p, '')` et `json_id(e.value, '')` (ou `json_int`), sous le contrôle des ingestions (**E0409** : chaque table lue a son `owner = session.user_id`). Refusés (**E0507**) : un `<select multiple>` dans un formulaire dont l'action reçoit un `file` (le corps `multipart` n'admet pas deux parties d'un même nom), et un paramètre qu'un autre formulaire remplit par un champ simple. Choix (10 décembre 2026) : le type `json` et son ingestion existaient ; une liste de valeurs en paramètre aurait étendu le langage. Le reste du formulaire garde sa règle : un nom répété hors d'un `<select multiple>` ne vaut que par sa dernière valeur.
- **`ui="multiselect"`** (module `picker`). Exige `multiple` ; refuse `size` (**E0517**). Le module cache le `<select>` (qui reste dans le formulaire et porte ce qui est envoyé) et met à sa place des étiquettes (`<ul>` de boutons « retirer », nommés par le premier texte suivi de celui de l'option) et un champ de filtre (APG *Combobox* avec une `listbox` `aria-multiselectable="true"`). Clavier : la frappe filtre (sans accents ni casse), Flèches, Page↑/↓, Entrée choisit ou retire l'option active et laisse la liste ouverte, Échap ferme puis vide ; Retour arrière dans un champ vide retire la dernière étiquette ; Flèche gauche au début du champ passe aux étiquettes, où les flèches se déplacent et Suppr ou Retour arrière retirent (le focus reste dans le groupe). Le nombre de résultats est annoncé dans une zone `role="status"` 300 ms après la frappe. `required` devient une validité du champ visible. Sans script : la liste native multiple.
- **`ui="reference <vue>"`** (module `picker`). La vue nommée (**E0524** sinon) : un seul paramètre, `text`, lu par `matches` ; deux colonnes, `id` puis un `text` nommé `label`, jamais `null` (rapport n° 58, m4 : une colonne `not null` d'une table qui n'est pas jointe par `left join`, un littéral, leur concaténation, ou un `coalesce` dont un terme l'est) ; `limit n` avec n ≤ 50 (pas `page`, pas `returns one`) ; pas `operator`. Le paramètre de l'action que le champ remplit est un `id` (**E0524**).
  **L'action relit la vue pour l'`id` reçu (rapport n° 58, G1, E0524).** Le champ n'empêche pas d'envoyer un autre `id` : l'action doit contenir un `check` dont un terme de premier niveau est `exists (select ... from <les tables de la vue> where <x>.id = :p and <chaque condition de la vue hors recherche>)`, ou `:p is null or exists (...)`. Mêmes tables, dans le même ordre, mêmes jointures et mêmes conditions de jointure ; chaque terme de premier niveau du `where` de la vue qui ne lit pas son paramètre (la portée : `c.owner = session.user_id`...) ; les alias peuvent différer, d'autres conditions peuvent s'ajouter. La règle de la vue vaut aussi : `authenticated` refuse une action `public` ; une règle écrite se retrouve, terme pour terme, dans la règle de l'action ou dans un `check`. Une action `operator` en est dispensée, comme d'E0409. La correction proposée donne le `check` exact :
  ```lingot
  action set_client(deal id, client_id id) as
  begin
    check exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';
    update deals set client_id = :client_id where id = :deal and owner = session.user_id;
  end;
  ```
  Limite : la preuve est syntaxique. Un prédicat de la règle de l'action qui contrôlerait l'`id` (`owns_client(:client_id)`), ou un `update ... where id = :p and owner = session.user_id` qui n'écrirait rien pour une ligne d'autrui, ne sont pas reconnus : le `check` reste exigé. Choix : relire la vue même, plutôt que réemployer le contrôle des écritures (E0305) ; la vue est déjà ce qui dit quelles lignes l'utilisateur peut choisir, et l'agent n'a qu'une forme à écrire. Le serveur ouvre alors `GET /_lingot/ui/reference/<vue>?q=<texte>`, seulement pour une vue qu'un champ nomme : `q` seul paramètre, 200 octets au plus, en-tête `X-Lingot-Reference: 1` exigé (sinon `400`), vue exécutée sous sa règle d'accès avec la session du cookie (`401` avec `WWW-Authenticate: Lingot-Session`, `403`), réponse `[{"id":3,"label":"Ada"}]`, `no-store`, `nosniff`. Rapport n° 58 (m9) : au plus 1 200 recherches par minute glissante et par client (adresse IPv4, /64 en IPv6, et autant par /48), puis 600 par compte ; au-delà, `429 rate_limited`, `Retry-After: 60`. La supervision range chaque vue sous sa route, `GET /_lingot/ui/reference/<vue>` (m1). Lingot pose `data-reference="<vue>"` ; l'écrire est refusé (**E0517**), comme `multiple`. Le module cherche à partir de deux caractères, 200 ms après la frappe, annule la requête dépassée ; Entrée, un clic ou Tab sur l'option active la choisissent (ajoutée au `<select>` si elle n'y est pas) ; un texte qui ne nomme aucune ligne rend le champ invalide et n'est pas envoyé ; Échap rend le choix courant. Choix (10 décembre 2026) : sans script, le `<select>` natif garde les `<option>` que la page écrit (le choix courant, et ce que l'auteur veut proposer) ; un champ de texte libre aurait fait envoyer un identifiant tapé à la main, et une page de choix aurait demandé une navigation de plus que la spécification ne décrit pas. La route n'est pas celle de l'API (`expose`), qui n'accepte que `Authorization: Bearer` : le module parle avec la session de la page.
- **Textes (E0518).** `data-multiselect-labels` : quatre textes séparés par `|`, retirer, aucun résultat, un résultat, plusieurs (`#` : le nombre, exigé dans le quatrième) ; `data-reference-labels` : aucun, un, plusieurs (`#` dans le troisième), échec de la recherche. Un `{{t '...'}}` est accepté. Ailleurs que sur leur composant : **E0517**.
- **Refusés aussi (E0517).** Un sélecteur dans une zone `lingot-live`, même inclus (la zone réécrite perdrait le choix en cours). `ui="reference"` avec `multiple` ; `ui="select filter"` avec `multiple` mène à `multiselect`.
- **Limites.** Le choix multiple filtre les options de la page (pas de recherche au serveur) ; la référence choisit une ligne (pas plusieurs) ; ni création d'une ligne depuis le champ, ni groupes d'options dans les résultats.

### Composants de mise en page et de choix (tranche 5, 10 décembre 2026)

Vingt composants en HTML natif, sans script ; leur CSS vient d'ExhaustiveUI (MIT). Règles vérifiées par `lingot check` :

- **Premier enfant.** `fieldset` et `selectbutton` : `<legend>` (**E0518**) ; `panel` : `<header>` (**E0517**) ; une branche d'arbre : `<summary>` (**E0517**, comme `<details>`).
- **Contenu (E0517).** `selectbutton` : des `<label>`, au moins un, chacun une case ou un bouton radio sans `ui` ; `togglebutton` : une case sans `ui` ; `inputgroup` : un seul champ `ui="input"` ou `ui="select"` ; `iconfield` : une icône et un `ui="input"` ; `floatlabel`, `iftalabel` : un seul champ `ui`, enfant direct, puis le texte dans un `<span>` ; `overlaybadge` : un `ui="badge"` ; `timeline`, `carousel` : des `<li>` seulement.
- **Nom (E0518).** `buttongroup`, `scrollpanel`, `carousel` : `aria-label` ou `aria-labelledby` ; `scrolltop`, comme un lien d'icône.
- **Posé par Lingot (E0517 si écrit).** `placeholder=" "` sur le champ d'un `floatlabel` (`:placeholder-shown` dit qu'il est vide) ; `href="#top"` sur `scrolltop` (la page déclare `id="top"`) ; `tabindex="0"` sur `scrollpanel` et `carousel` ; `role="group"`, `role="region"`, `aria-orientation="vertical"`.
- **Valeurs littérales (E0517).** `slider` : `min`, `max`, `step`, `value` sont des nombres, `step` > 0 ou `any`, `min` < `max`, `value` entre les deux. `input type="time"` : `min`, `max`, `value` en `HH:MM` ou `HH:MM:SS` ; `step` en secondes, > 0, ou `any` ; `min` > `max` reste permis (plage qui passe minuit). `listbox` : `size` de 2 au moins, ou `multiple`. Une valeur interpolée n'est pas jugée.
- **Clavier.** Les boutons à choix sont des cases et boutons radio natifs (flèches, Espace) ; l'arbre ouvre ses branches par Entrée ; `scrollpanel` et `carousel` prennent le focus et défilent aux flèches. `toolbar` ne pose pas `role="toolbar"`, qui promettrait une navigation aux flèches que le HTML natif n'a pas : Tab parcourt ses commandes.
- **Limites.** Le carrousel n'a ni boutons ni défilement automatique ; l'arbre ne charge pas ses branches à la demande ; `scrolltop` n'apparaît après défilement que dans les navigateurs qui ont `animation-timeline` (ailleurs il reste visible).

### Classes : un sous-ensemble fermé de Tailwind 4 (E0519)

Dans une application `[ui]`, chaque classe d'un `class` littéral est un utilitaire de Tailwind 4, nom et valeur exacts, de la liste de Lingot :

- mise en page : `block`, `flex`, `grid`, `hidden`, `sr-only`, positions, `flex-*`, `items-*`, `justify-*`, `self-*`, `grid-cols-*`, `col-span-*`, `gap-*`, `space-x-*`, `space-y-*`, marges et marges intérieures (`m-*`, `p-*`, `mx-auto`...), tailles (`w-*`, `h-*`, `min-*`, `max-w-*`, `size-*`), débordements, `z-*`, `object-*` ;
- texte : `text-xs` à `text-6xl`, `font-*`, `leading-*`, `tracking-*`, alignements, `underline`, `no-underline`, `uppercase`, `truncate`, `whitespace-*`, `break-*` ;
- couleurs : `text-`, `bg-`, `border-`, `ring-` avec les 22 palettes, `primary-*` et `surface-*` du thème, `white`, `black`, `transparent`, `current` ;
- bordures, `rounded-*`, `shadow-*`, `ring-*`, `opacity-*`, transitions ;
- préfixes : `sm:` (40rem), `md:` (48rem), `lg:` (64rem), `hover:`, `focus-visible:`, `print:`, et `dark:` quand `dark = "auto"`. Ils se combinent (`md:hover:bg-primary-700`).

Refusés : une classe hors de la liste (classe voisine proposée), une valeur arbitraire `[...]`, `!important`, un préfixe hors de la liste, une interpolation dans `class` (règle la plus stricte : la feuille se fait sur les classes lues ; pour varier l'aspect, deux éléments dans `{{#if}}` et `{{else}}`), une classe `ui-*` écrite à la main.

### La feuille

- Une par application, sous `/_lingot/ui/<empreinte>.css` (16 chiffres hexadécimaux du contenu), liée par `<link rel="stylesheet">` juste avant le premier `</head>` de chaque gabarit qui en a un (hors commentaire et hors texte de `<title>`, `<textarea>`, `<style>`).
- Couches `@layer theme, base, components, utilities` : les utilitaires l'emportent sur les composants. `:root` porte les variables, `@media (prefers-color-scheme: dark)` leurs valeurs sombres en mode `auto` ; la base est le preflight de Tailwind 4 suivi des couleurs du thème.
- Seuls entrent les composants, options et utilitaires que les gabarits emploient. Minifiée ; en-tête de licence (ExhaustiveUI et Tailwind CSS, MIT).
- Réponse : `text/css; charset=utf-8`, `Cache-Control: public, max-age=31536000, immutable`, `ETag`, `Vary: Accept-Encoding`, compressée en gzip (faite une fois, à la vérification) pour le client qui l'accepte (RFC 9110 : `gzip;q=0` refuse, `gzip` nommé l'emporte sur `*`), avec son propre `ETag` (`"<empreinte>-gz"`) ; `If-None-Match` comprend `W/` et `*`, `Content-Security-Policy: default-src 'none'; sandbox`. Une autre empreinte : 404.
- La politique des pages ne change pas (`default-src 'self'`) : ni `<style>` ni `style=`.
- `lingot check` affiche son poids, celui de chaque thème offert, et le JavaScript de la page la plus lourde : `stylesheet 39986 B (7176 B gzip), lara 39100 B (7090 B gzip), JavaScript at most 7502 B (2518 B gzip) on "/"` ; `--json` : `css_bytes`, `css_gzip_bytes`, `themes` (`theme`, `css_bytes`, `css_gzip_bytes`), `js_page`, `js_bytes`, `js_gzip_bytes`.

### Budget (E0521)

La feuille pèse au plus `max_css_bytes` (140000) et `max_css_gzip_bytes` compressée (20000, relevé de 19000 le 10 décembre 2026 avec la carte) : tous les composants et toutes leurs options en emploient, selon le thème, de 87 400 à 91 100 et de 11 900 à 12 400 (Aura 91 061 / 12 355, Lara 89 888 / 12 264, Material 90 254 / 12 435, Nora 87 424 / 11 949), il reste la place des utilitaires d'une application. Le JavaScript d'une page (le module de la liste filtrée, 12 800 octets et 4 300 compressés ; celui du calendrier, 9 700 et 3 700 ; le script de mise à jour en direct, 3 000 et 1 400 ; le formulaire sans rechargement, 13 491 et 4 808 depuis le rapport n° 54, le 9 décembre 2026) pèse au plus `max_js_bytes` (24000) et `max_js_gzip_bytes` (8000) : une page qui emploie les trois dépasse ce budget, qui se relève dans `[ui]` ; au-delà, **E0521** nomme la page et ses modules. Au-delà, la vérification échoue, avec le nombre de composants et d'utilitaires employés. Une erreur et pas un avertissement : Lingot n'a pas d'avertissements, et un budget qu'on peut ignorer n'en est pas un ; le plafond se relève dans `[ui]`. Depuis le 10 décembre 2026, le même budget compte aussi les bibliothèques embarquées (Leaflet : 147 552 octets, 42 456 compressés) et les modules de l'application ; une application sans `[ui]` l'écrit dans `[client]`.

### Compte, note et agenda (tranche 6, 12 décembre 2026)

Cinq composants. `rating`, `scheduler` et `profile` n'ont aucun script ; `password` et `inputotp` ont chacun un module, sans lequel ils restent des champs natifs.

```html
<label ui="label">New password <input ui="password meter" type="password" name="password" autocomplete="new-password" data-password-labels="Show password|Weak|Medium|Strong"></label>
<label ui="label">Code <input ui="inputotp" name="code" maxlength="6"></label>
<span ui="rating" aria-label="{{p.score}} out of 5" data-rating="{{p.score}}"></span>
<div ui="scheduler" lang="en" aria-label="Agenda" data-scheduler-date="{{params.day}}" data-scheduler-view="{{params.view}}" data-scheduler-labels="Previous|Next|Today|Day|Week|Month|No event">
  {{#each meetings.rows as m}}
  <a href="/meetings/{{m.id}}" data-start="{{m.starts_at}}" data-end="{{m.ends_at}}" data-category="{{m.kind}}">{{m.title}}</a>
  {{/each}}
</div>
```

- **Mot de passe.** `autocomplete` vaut `current-password` ou `new-password` (**E0517**) : c'est ce que lisent les gestionnaires de mots de passe. `data-password-labels` (**E0518**) : le nom du bouton qui affiche ou masque ; avec `meter`, réservé à `new-password` (**E0517**), quatre textes séparés par `|` (bouton, faible, moyen, fort). Le module pose le bouton (`<button type="button" aria-pressed>`), remet le champ masqué à l'envoi, et écrit la force dans un `role="status"`. Depuis le rapport n° 64, la jauge lit la longueur d'abord, dans toute écriture (un idéogramme compte double) : faible sous 8 caractères, avec moins de 5 caractères différents, ou d'une seule sorte sous 12 ; fort à 20 caractères, ou à 12 de deux sortes au moins, avec 8 caractères différents ; moyen entre les deux. Elle suit aussi une valeur posée par un script, et un formulaire remis à zéro. Depuis le rapport n° 65, les caractères qui suivent leur voisin ne comptent pas pour « fort », au-delà de deux : chiffres ou lettres consécutifs (`1234`, `abcd`), répétitions (`aaaa`), rangée de clavier (`qwerty`). La jauge informe ; la règle se vérifie dans l'action (`check length(:password) >= ...`). Refusé (**E0517**) : `value` sur le champ (le mot de passe serait dans la page), et le champ dans un `<form>` qui n'appelle pas d'action (un `method="get"` l'écrirait dans l'adresse) ; depuis le rapport n° 65, le champ écrit dans une page hors de tout formulaire d'action de même (dans un gabarit inclus `_nom.html`, il est jugé avec le formulaire qui l'inclut ; `form="id"` le lie à un formulaire). Les textes sont des textes ou un message `{{t '...'}}`, aucun n'est vide (**E0518**).
- **Code à usage unique.** Un seul `<input>` avec son libellé, donc une seule valeur envoyée. `maxlength` littéral de 4 à 8 (**E0517**). Lingot pose `autocomplete="one-time-code"`, `inputmode="numeric"`, `pattern="[0-9]*"`, `spellcheck="false"` ; avec `text`, lettres et chiffres en capitales. Le module dessine une case par caractère, retire ce qui n'est pas attendu (y compris d'un code collé) et garde le curseur en fin de saisie. Depuis le rapport n° 64 : ce que Lingot pose (`autocomplete`, `inputmode`, `pattern`, `autocapitalize`, `spellcheck`, `autocorrect`) ne s'écrit pas (**E0517**) ; le champ envoie son code à un paramètre `text` (**E0517** : un nombre perd les zéros de tête) ; ce paramètre est secret comme un mot de passe (ni témoin d'erreur, ni journal, ni `request.input`), et le champ revient donc vide après une erreur. Le module lit les chiffres de pleine chasse, arabes et persans comme des chiffres, prend dans un message collé la suite d'exactement `maxlength` chiffres, nettoie un texte inséré d'un coup avant de le couper, dessine une valeur posée par un script, et laisse un caractère tapé remplacer le code entièrement sélectionné. Depuis le rapport n° 65 : le champ est dans un formulaire d'action, ou lié à lui par `form="id"` (**E0517** hors de tout formulaire ou dans un `method="get"`, qui écrirait le code dans l'adresse) ; le module lit les chiffres décimaux de toute écriture (dévanagari, thaï…), jamais une fraction (`½`), et avec `text` prend dans un message le mot de `maxlength` caractères, tirets retirés (`AB12-CD34`). Sans script, le champ envoie ce qui est tapé : l'action juge.
- **Note.** À lire : un `<span>` vide (**E0517**) nommé par `aria-label` (**E0518**), `data-rating` de 0 à 5 par demi, ou une seule valeur `int` ou `decimal` (**E0517** pour un autre type), que le serveur arrondit à la demi-étoile et borne à 0 et 5 ; une valeur `null` écrit `data-stars=""`, qui n'est pas un zéro (rapport n° 64). Depuis le rapport n° 65, la forme dit la note, pas la seule teinte : une étoile vide est un contour, une étoile pleine un aplat, dans les quatre thèmes ; une note absente garde ses contours, barrés d'un trait, à pleine couleur. À choisir : un `<fieldset>`, sa `<legend>` en premier (**E0518**), puis de 2 à 10 `<label>` qui contiennent chacun un bouton radio sans `ui`, du même `name`, de `value` 1, 2, 3… dans l'ordre, et leur texte (**E0517**, **E0518**). Les étoiles se remplissent en CSS (`:has`) ; le clavier est celui des boutons radio.
- **Agenda.** L'élément est nommé (**E0518**) et ne contient qu'un `{{#each}}` sans `{{else}}`, d'un seul lien `<a href data-start>` sans `class`, dont le contenu est du texte et des valeurs (**E0548**). `data-start` : une valeur `timestamp`, ou `date` pour un jour entier ; `data-end` (même types, une heure sans lui) et `data-category` (`text` ou `enum`) sont facultatifs. `data-scheduler-date` et `data-scheduler-view`, facultatifs, nomment un paramètre `date` et un paramètre `text` de la page (`{{params.day}}`) : les liens de l'en-tête les changent et gardent les autres paramètres ; une vue inconnue rend la vue de départ. `data-scheduler-labels` (**E0518**) : sept textes séparés par `|`, aucun vide, sans valeur de la page (un message `{{t '...'}}` convient) ; un huitième, facultatif, est montré quand la vue a rendu autant de lignes que son `limit` (ou a une page suivante) : des événements manquent peut-être, et sans ce texte l'agenda écrit `…` ; un neuvième, facultatif, suit le nombre dans le nom du lien « +N » (`more` : « +2 more, January 13, 2027 »). Tout autre attribut `data-scheduler*`, un lien vide ou un élément dans le lien : **E0548**. Jours, mois et format de l'heure suivent `lang` sur l'élément, ou la langue de la requête quand l'application déclare `[i18n]` ; ni l'un ni l'autre : **E0548**. Les heures sont celles de `[server] timezone`.
  Le serveur écrit tout, au quart d'heure : la grille montre de 8 h à 18 h et s'élargit aux événements de la période ; ceux qui se chevauchent sont côte à côte, jusqu'à quatre de front ; un événement qui passe minuit est coupé par jour ; un jour entier va dans la ligne du haut.
  Règles du rapport n° 64. Le quart d'heure et la demi-heure minimale ne valent que pour le dessin : les heures écrites sont celles de la ligne, et un événement court en fin de soirée reste dans son jour. Une durée nulle est un instant (l'heure seule). Une fin antérieure au début est une donnée fausse que `lingot check` ne peut pas voir : l'événement est montré à son début, comme un instant. Au-delà de quatre de front, la semaine dessine trois couloirs et un lien « +N » vers la vue du jour (les autres événements restent écrits, pour la liste d'un écran étroit) ; la vue du jour, ou une semaine sans `data-scheduler-date`, devient alors une liste. Tout jour du type `date` (`0000-01-01` à `9999-12-31`) se montre ; à ces bornes, le lien qui en sortirait n'a pas d'adresse (`aria-disabled="true"`). Une heure locale qui existe deux fois (recul d'heure) porte son décalage : `02:30 UTC+2`. La grille est celle de l'horloge murale : au passage à l'heure d'été, l'heure qui n'existe pas garde sa ligne, vide. Pour un lecteur d'écran : `aria-current="date"` est sur le lien du jour, un jour entier dit ses jours, et aucune liste vide n'est annoncée. La couleur est le rang de la valeur dans son `enum`, ou une empreinte du texte, sur six couleurs. Sous 40rem de large (requête de conteneur), la semaine et le mois deviennent une liste par jour. L'agenda ne dessine que la période montrée : la vue borne ses lignes elle-même (`where m.starts_at >= coalesce(:day, today()) - 31 + interval '0 seconds'`, `limit`).
  Règles du rapport n° 65. Au recul d'heure, la fin écrite est l'heure murale de la donnée, même plus petite que le début (`02:40 UTC+2 – 02:20 UTC+1`) ; deux événements à la même heure murale gardent l'ordre de leurs instants, et `datetime` porte le décalage (`2027-10-31T02:30+02:00`). Sans `data-end`, l'heure par défaut ne sort pas du jour : un événement de 23:45 s'écrit « 23:45 – 00:00 », sans morceau le lendemain. Une fin à la même minute que le début n'est pas répétée. « +N » ne prend le quatrième couloir que là où plus de quatre événements sont de front : ailleurs dans le jour ce couloir garde son événement, et N vaut au moins 2. Le lien se lit en entier, sur une ligne, dans un couloir étroit (il déborde sur son voisin plutôt que de se couper), et son nom dit le nombre et le jour (`aria-label="+2, 13 janvier 2027"`).
- **Bannière de profil.** Dans l'ordre : une `<img>` de couverture facultative, en premier ; un seul `ui="avatar"` ; des `<div>` (le premier porte le titre `<h1>` à `<h4>`, exigé ; le suivant les actions) ; une `<dl>` de compteurs, chaque compteur un `<div>` de `<dt>` et `<dd>`. Tout autre enfant : **E0517**. Depuis le rapport n° 64 l'ordre est vérifié pour chaque partie : l'avatar avant le titre, un seul titre, dans le premier `<div>`, deux `<div>` au plus, une seule `<dl>`, en dernier. Depuis le rapport n° 65 : dans un compteur le `<dt>` précède son `<dd>`, et aucun texte n'est écrit hors de ces parties (**E0517**).
- **Hors de ces composants**, `data-start`, `data-end`, `data-category` et `data-rating` sont des attributs ordinaires, écrits tels quels. `data-scheduler-*` hors d'un agenda : **E0548**.

### Graphiques (14 décembre 2026)

Un composant, `chart`, sans script : le serveur dessine en SVG, dans le HTML de la page, les lignes d'une vue.

```html
<figure ui="chart bar stacked" lang="en" aria-label="Sales by month" data-chart-labels="Month|Sales|Data|No sale yet">
  {{#each sales.rows as s}}<data data-x="{{s.month}}" data-y="{{s.amount}}" data-series="{{s.region}}"></data>{{/each}}
</figure>
<p>Trend <span ui="chart sparkline" aria-label="Sales, rising">{{#each sales.rows as s}}<data data-y="{{s.amount}}"></data>{{/each}}</span></p>
```

- **Forme (E0549).** L'élément est nommé (`aria-label` ou `aria-labelledby`, **E0518**) et ne contient qu'un `{{#each}}` sans `{{else}}`, d'un seul `<data>` vide. `data-y` : une valeur `int` ou `decimal`. `data-x` : `text`, `enum`, `date`, `timestamp`, `int` ou `decimal` (facultatif sur un sparkline). `data-series`, facultatif : `text` ou `enum`. Chacun est une seule valeur de la ligne de la boucle (`{{s.month}}`), sans texte autour ; une valeur d'une autre vue (`{{total.n}}`) est refusée. Les `<data>` ne sont pas écrits dans la page.
- **Place (E0549, rapport n° 69).** Un graphique s'écrit là où un navigateur le dessine. Refusés : dans `<textarea>`, `<select>`, `<option>`, `<datalist>`, `<title>`, `<svg>` ; directement dans `<table>`, `<tr>`, `<ul>`, `<ol>`, `<dl>` (la correction l'enveloppe : `<td>`, `<li>`) ; un `<figure>` ou un `<div>` dans `<p>`, un titre, `<button>`, `<label>`, `<span>`, `<summary>` (un navigateur ferme le paragraphe avant lui). Un sparkline, sur `<span>`, tient dans une phrase. `aria-labelledby` nomme un `id` écrit dans le même gabarit (**E0518**).
- **Types.** `bar` (par défaut), `line`, `area`, `pie`, `donut`, `sparkline`. `horizontal` : barres couchées, le libellé et la valeur au-dessus de chaque barre (pour des libellés longs). `stacked` : barres ou aires empilées par série. `zero` : l'axe d'une courbe part de zéro (sinon il serre les valeurs ; barres et aires partent toujours de zéro). `small`, `large` : la hauteur. Une option sans objet pour le type est refusée (**E0517**, le code des options de composant), avec le type qui la prend.
- **Textes.** `data-chart-labels` (**E0518**) : quatre textes séparés par `|`, aucun vide, sans valeur de la page (un message `{{t '...'}}` convient) : le nom de l'axe, le nom de la valeur, le titre de la table des données, le texte du graphique vide. Un cinquième, facultatif (`Other` sinon), nomme le reste au-delà de huit séries ou parts ; un sixième, facultatif (`—` sinon), nomme la catégorie ou la série d'une ligne dont `data-x` ou `data-series` est `null`. Sans `[i18n]`, `lang` dit la langue des nombres et des dates (**E0549**). Un sparkline n'écrit aucun texte : ni `data-chart-labels` ni `lang`.
- **Données.** La vue groupe et ordonne (`group by`, `order by`) : le graphique dessine les lignes dans leur ordre. Deux lignes de même `data-x` et de même série sont sommées. `data-y` `null` : le point est omis. `data-x` ou `data-series` `null` (rapport n° 69) : la ligne est **gardée**, sous une catégorie ou une série nommée par le sixième texte ; un graphique n'est jamais vide quand sa vue rend une valeur. Sur l'axe continu d'une courbe, une ligne sans date n'a pas de place : elle est hors du dessin et dans la table. Une série `enum` de huit valeurs au plus garde une couleur par valeur, quelle que soit la sélection ; sinon les couleurs suivent l'ordre d'apparition. Au-delà de huit séries ou parts, les sept plus grandes (par somme des valeurs absolues) sont dessinées dans l'ordre de la vue, et **les plus petites** sont regroupées sous le cinquième texte ; la table des données garde chaque série et chaque part, avec sa valeur exacte. Un camembert ne dessine que les parts positives ; une part écrit `<0.1%` plutôt que `0%`, et `>99%` plutôt que `100%` quand elle n'est pas seule. Un texte venu des données est isolé pour le sens d'écriture (`<bdi>`, U+2068 dans le SVG) et ses caractères de contrôle ne sont pas écrits.
- **Nombre de points (E0549).** 500 au plus par défaut. Une vue dont le `limit` est plus grand ne compile pas : la correction proposée déclare `data-chart-max="<limit>"` (de 1 à 1 000 ; une vue relevée par `[server] max_view_rows` au-delà se groupe ou prend une vue à elle pour son graphique ; le plus qu'une vue rende) sur le graphique. C'est une déclaration, pas un mur : mille points coûtent environ 170 Ko de HTML (26 Ko compressés). Une vue paginée se juge de même, par le plus de lignes qu'une page rend (`page n max m` : `m` ; sinon `n`). Si le serveur doit malgré tout couper (plus de lignes que la borne), le titre de la table le dit : `Data (500 / 1,203)`.
- **Ce que le serveur écrit.** Une légende quand il y a plusieurs séries ; un axe des valeurs à graduations rondes (1, 2, 2,5, 5 × 10ⁿ, jamais plus fin que les décimales de la colonne), abrégées à partir de 10 000 (`20K`, `1.5M`, `3T` ; `20 k` en français) ; zéro en ligne de base, les valeurs négatives dessous ; les libellés de l'axe horizontal qui tiennent à la largeur du moment (quatre paliers de largeur, par requête de conteneur : un libellé qui toucherait son voisin est masqué, les plus longs coupés) ; sur des dates ou des instants, `line` et `area` ont un axe continu (un trou dans les données reste un trou) et des graduations rondes (heure, jour, semaine, mois, année) dans le fuseau de l'application ; un `<title>` par marque (survol : série, libellé entier, valeur exacte) ; une table des données repliée (`<details>`, `<caption>`, en-têtes `scope`) qui porte toutes les valeurs, exactes (une somme qui dépasse 64 bits est écrite entière) ; au-delà de huit séries, la table est en longueur, un groupe de lignes par série. Sur un axe de catégories, une courbe se coupe à la catégorie où sa série n'a pas de point (elle ne relie pas par-dessus) ; une aire empilée y compte zéro. Sans ligne : le quatrième texte, dans un cadre.
- **Largeur (rapport n° 69).** Un graphique prend la largeur que son parent lui donne. Là où le parent n'en donne pas (rangée `flex`, bloc `inline-block`, cellule d'une table sans largeur), il a une largeur propre de 20rem, grandit pour partager la rangée et rétrécit sous 20rem sur un écran étroit ; avec `flex-wrap`, deux graphiques passent l'un sous l'autre. Sous 10rem, les libellés de l'axe horizontal sont masqués.
- **Accessibilité.** Le dessin est `aria-hidden` : le lecteur d'écran lit le nom du graphique puis la table, ouvrable au clavier. Les huit couleurs de série (`chart.series.1` à `8` de la feuille des jetons, en clair et en sombre) ont 3:1 sur le fond des quatre thèmes et restent distinctes pour les trois daltonismes courants ; les courbes diffèrent aussi par leur trait (plein, tirets, points), la légende et la table nomment chaque série. Une seule série prend la couleur primaire du thème. Couleurs forcées : chaque marque a un contour. Impression : couleurs gardées, pas de coupure dans un graphique.
- **Poids.** Aucun script. La feuille de l'application ne reçoit que les règles des types employés (de 610 à 1 140 octets compressés selon le type, 1 396 pour les six) ; un partiel qu'aucune page n'inclut n'ajoute rien à la feuille (rapport n° 69) ; une application sans graphique n'en reçoit aucune.
- **Mise à jour.** Dans une zone `lingot-live`, le graphique est redessiné comme le reste de la zone ; un `<details>` ouvert par le lecteur (la table des données) reste ouvert, et le focus posé sur son titre y reste (rapport n° 69 : vrai pour tout `<details>` d'une zone tenue à jour).
- **Hors du composant**, `data-x`, `data-y` et `data-series` sont des attributs ordinaires, sauf sur `<data>` : un `<data data-y>` hors d'un graphique est un point perdu (**E0549**). `data-chart-*` hors d'un graphique : **E0549**.
- **Limites.** Pas de radar, d'aire polaire, de nuage de points, de bulles, de jauge ni de carte de chaleur ; pas de point cliquable ni de zoom ; pas de valeur écrite sur une barre verticale (elle est au survol et dans la table). Voie d'accès : un module client déclaré (`client/<nom>.js`), qui lit la vue et dessine.


### Référencement (E0520)

Dans une application `[ui]`, chaque page (son gabarit, sa mise en page et leurs inclusions) a `<html lang="...">` non vide, un `<head>` qui contient le `<title>`, et un `<h1>` (`<h1 class="sr-only">` s'il ne doit pas se voir). Ne compte qu'un `<h1>` toujours rendu : hors `{{#if}}`, `{{#each}}`, `<template>`, sans `hidden`. Chaque `<img>` d'un gabarit a `alt` (`alt=""` si décorative), `width` et `height`, entiers positifs littéraux ou interpolés ; `<input type="image">` a `alt`.

**`<meta name="viewport">` (10 décembre 2026, rapport n° 60).** Tout gabarit qui ferme un `<head>` sans écrire de `<meta name="viewport">` reçoit, avant `</head>`, `<meta name="viewport" content="width=device-width, initial-scale=1">`, avec ou sans `[ui]` : sans elle, un téléphone dessine la page sur 980 px et la réduit. Celle qu'écrit la mise en page, ou le `{{#head}}` d'une page, est gardée seule : Lingot n'ajoute alors rien sur cette page. Posée à la vérification : aucun coût au rendu.

**Limites.** Quatre préréglages (Aura, Lara, Material, Nora) ; pas de logos de marque ; cinq modules JavaScript (liste filtrée, sur les options de la page ; calendrier ; infobulle ; notification ; formulaire, depuis le 9 décembre 2026) ; pagination par curseur sans numéros ni total, et sans page précédente pour une vue lue par recherche ou par distance ; un tableau défile en largeur sur un téléphone, sauf avec `stack` (tranche 5) ; pas de choix de colonnes, de sélection de lignes ni de filtre par colonne dans le tableau (un formulaire GET de la page filtre) ;  pas de brotli (gzip seul) ; pas de classe calculée ; le `<h1>` et le `<title>` sont vérifiés présents, pas leur contenu.


## Sites publics (9 décembre 2026)

Trois ajouts pour un site public, bilingue et bien référencé : la langue dans le chemin, des pages qu'un cache partagé garde, des fichiers servis à la racine. L'application `examples/site/` les montre.

### La langue dans le chemin

```toml
[i18n]
languages = "fr en"
path = true

[seo]
origin = "https://example.com"
```

- `path = true` (`true` ou `false`, défaut `false`) exige deux langues ou plus et `[seo] origin` (**E0130**). `origin` : `https://` ou `http://`, l'hôte en minuscules, un port peut-être, ni chemin ni requête ; une barre finale est retirée.
- Une page déclarée une fois, `page "/docs"`, est servie à `/docs` dans la première langue et à `/<code>/docs` dans chacune des autres ; `/` devient `/en/`. `/en` répond 308 vers `/en/` ; `/fr/docs` (la première langue sous son préfixe) répond 308 vers `/docs`. Seules les pages ont une adresse par langue : `/en/static/...`, `/en/api/...`, `/en/_lingot/...`, `/en/_action/...`, un `download` ou un fichier de `public/` sous un préfixe répondent 404.
- `request.lang` vient du chemin, jamais du cookie `lingot_lang` ni d'`Accept-Language` : une adresse rend toujours la même langue, à un robot comme à une personne, et `/` n'est jamais redirigé. La réponse porte `Content-Language`, sans `Vary: Cookie, Accept-Language`. `request.path` et `request.target` restent l'adresse demandée, préfixe compris.
- **Liens internes.** Lingot préfixe à l'affichage la langue de la page devant les adresses qui mènent à une page : `href` d'un `<a>` ou d'un `<area>`, d'un `<link rel="prev">`, `rel="next"` ou `rel="alternate"` (rapport n° 51), `action` d'un `<form method="get">`, `formaction`, `lingot-then`. Une adresse est préfixée si son chemin (segments littéraux, un segment interpolé valant n'importe quel segment) correspond à une page déclarée et à aucun `download` ; `/static/`, `/api/`, `/_lingot/`, `/_action/`, un fichier de `public/` ne le sont jamais. Le chemin littéral est d'abord mis en forme normale, comme le lit le navigateur : `%XX` d'un caractère non réservé décodé, segments `.` et `..` retirés (`/./docs`, `/p/../docs`, `/%64ocs` deviennent `/docs`) ; un `.` ou `..` après une interpolation est refusé (**E0502**). L'auteur écrit `href="/docs"` ; une page anglaise rend `href="/en/docs"`. Le retour d'une action (`_back`) garde la langue de la page.
- **Changer de langue.** `<a href="/_lingot/lang/en">` est rendu avec l'adresse de la page courante dans cette langue, faite de la route reconnue (segments littéraux, paramètres de chemin réencodés) et de ses seuls paramètres de requête déclarés (`/en/docs?q=1`), jamais du chemin brut demandé. Sur une page d'erreur, il mène à la racine de la langue (`/`, `/en/`). Écrit avec une requête ou une ancre, il est refusé (**E0515**, avec le lien à écrire). La route `/_lingot/lang/<code>?then=/chemin` répond encore, par 303 vers `then` dans cette langue, sans cookie ; `then=/en` se lit `/en/`.
- **Adresses de redirection** (rapport n° 51). Un chemin qui porte `//` ou `\` répond 404 avant tout traitement : aucune route n'a de segment vide. Toute adresse `Location` que Lingot écrit (308 de la langue, 303 de `then`, d'une action, de la connexion) passe, après réécriture, par un seul validateur : un `/` unique en tête, ni `//` dans le chemin, ni `\`, ni caractère de contrôle, d'espace ou non ASCII ; une adresse absolue est refusée. Une adresse refusée devient la racine (de la langue pour `then`), ou 404 pour une redirection de langue. Seule la redirection vers un fournisseur d'identité (`oidc`) sort du site, vers l'adresse que sa configuration déclare.
- **`canonical` et `hreflang`.** Avant le premier `</head>` de chaque gabarit qui en a un, Lingot écrit `<link rel="canonical" href="<origin><adresse sans requête>">`, un `<link rel="alternate" hreflang="<code>" href="...">` par langue et `<link rel="alternate" hreflang="x-default">` vers la première langue. Les adresses sont absolues, sur `origin`, jamais sur l'en-tête `Host` qu'un client choisit. Rien sur une page d'erreur. Depuis le 30 décembre 2026 (demande du site zockerfux), le `canonical` s'écrit dès que `[seo] origin` existe, même pour une seule langue ou une langue hors du chemin, et alors sans `hreflang`. Un `<link rel="canonical">` écrit à la main est refusé (**E0501**) ; avant, une application d'une langue l'écrivait elle-même avec `{{request.url}}`. Le `canonical` d'une page qui charge une vue `numbered` garde `?page=N` quand N dépasse 1, et lui seul : la page 2 d'une liste n'est pas une copie de la page 1, alors qu'un tri ou un filtre montre le même contenu et désigne l'adresse nue.
- Une page dont le chemin commence par un code de langue déclaré (`page "/en/about"`) est refusée (**E0508**) ; une page déclarée deux fois l'était déjà. Une page `/{slug}` ne reçoit jamais `slug = en` : le préfixe l'emporte.

### Pages mises en cache : `cache`

```sql
page "/docs" ()
  load posts = recent_posts()
  cache interval '1 hour'
  render "docs.html" layout "base.html";
```

- `cache interval '<n> <unité>'`, juste avant `render`, d'une seconde à un jour (**E0523** au-delà ; une durée mal écrite est E0110 comme ailleurs).
- ~~La page sort en `Cache-Control: public, max-age=<secondes>`~~ (révisé le 9 décembre 2026) : la page sort en `Cache-Control: public, max-age=0, must-revalidate, s-maxage=<secondes>` (le cache partagé la garde, le navigateur revalide à chaque visite et reçoit 304), avec un `ETag` fort, l'empreinte SHA-256 du corps envoyé (`"<hex>-gz"` pour le corps compressé, qui est un autre corps), et `Vary: Accept-Encoding`. `If-None-Match` qui nomme cet `ETag` donne 304.
- Elle ne pose aucun cookie : ni `lingot_anon` (elle n'a pas de formulaire), ni l'effacement de `lingot_flash` (elle ne le lit pas). Toute réponse qui pose un cookie et se dit `public` est ramenée à `no-store` avant de partir, quelle que soit la route (garde testée).
- **Rendue comme pour un visiteur anonyme** (rapport n° 51). Une page `cache` ne lit aucun cookie (ni session, ni liaison anonyme, ni langue, ni thème) : `session.user_id` vaut `null` dans ses vues, prédicats et fonctions. Ses paramètres de requête non déclarés sont ignorés (`?utm_source=...` donne le même corps et le même `ETag`) : son corps ne dépend que de l'adresse déclarée. C'est une défense en profondeur derrière la vérification qui suit : si elle laissait passer une lecture de la session, la page serait fausse pour la personne connectée, jamais la donnée d'un visiteur servie à un autre.
- Refusé à la compilation (**E0523**), parce que la page serait différente d'un visiteur à l'autre : `authenticated` ; une vue chargée (par la page ou son `layout`) qui n'est pas `public` ou lit `session.user_id` où que ce soit (`where`, `select`, `join ... on`, `group by`, `order by`, `filter (where ...)` d'un agrégat, `array(...)`, sous-requête, `check`, variante de `sort`, prédicat ou fonction appelés), ou un argument `session.user_id` ; dans les gabarits (page, mise en page, inclusions), `session.*`, `request.error`, `request.error_field`, `request.input`, `request.result`, `request.theme`, un formulaire `lingot-action` (son jeton CSRF est propre au navigateur), un champ `ui` marqué après un échec, une zone `lingot-live` ; une application à deux langues sans `[i18n] path = true` (la langue viendrait d'un cookie) ; une application qui offre `[ui] themes` (le thème aussi).
- Le masquage du jeton CSRF ne s'applique pas : une page `cache` n'en a pas, son corps ne varie pas.
- Une page d'erreur (403, 404...) reste `no-store`.

### Fichiers servis à la racine : `public/`

- Le dossier `public/`, à côté de `static/`, est servi à la racine : `public/robots.txt` à `/robots.txt`, `public/llms.txt`, `public/favicon.ico`, et ses sous-dossiers à leur chemin (`public/fonts/a.woff2` à `/fonts/a.woff2`, 9 décembre 2026 ; avant, seul `public/.well-known/` l'était). Rapport n° 53 : un dossier de premier niveau nommé `static`, `api`, `_lingot`, `_action` ou comme une langue déclarée (`public/en/`) est refusé (**E0108**) : il masquerait `static/` ou l'espace `/api/`, ou ne serait jamais servi derrière le préfixe de langue. Pourquoi `public/` : c'est le nom que Vite, Next.js, Rails ou Laravel donnent à ce dossier ; un agent le reconnaît.
- Noms comme dans `static/` (minuscules, chiffres, `.`, `_`, `-`). Extensions de `static/` et `xml` : `txt`, `xml`, `ico`, `png`, `svg`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `css`, `woff2`. Ni HTML ni JavaScript. 1 Mio au plus par fichier, 50 fichiers au plus, trois niveaux de dossiers au plus, noms de dossier comme ceux des fichiers (seul `.well-known` commence par un point). Un dossier plus profond ou mal nommé, un lien, un fichier spécial : refusés. `/fonts/` sans fichier répond 404 : pas de liste. `public/` et `static/` eux-mêmes sont de vrais dossiers de l'application : un lien symbolique (même vers un dossier voisin) ou un fichier à leur place est refusé, à la vérification comme au démarrage, sans rien lire de ce qu'il désigne (rapport n° 51). Un fichier qui a l'adresse d'une page (`public/humans.txt` et `page "/humans.txt"`) ou d'un `download` est refusé. Tout écart : **E0108**.
- Réponse : type déduit de l'extension, `ETag`, `Cache-Control: public, no-cache` (un cache garde, revalide à chaque usage), `nosniff`, politique de contenu fermée.
- **`/favicon.ico` par défaut** (rapport n° 51). Sans `public/favicon.ico`, `GET /favicon.ico` répond 204, sans corps, `Cache-Control: public, max-age=86400` : un navigateur le demande à tout site qui ne nomme pas d'icône, et une page 404 dans la mise en page coûterait ses lectures à chaque onglet. Une icône se donne par `public/favicon.ico`, ou par `<link rel="icon" href="/favicon.svg">` et `public/favicon.svg`. Rapport n° 52 : la réponse 204 n'a pas de `Content-Type` ; une autre méthode que `GET` ou `HEAD` répond 405 (`Allow: GET, HEAD`) ; une page à paramètre (`/{slug}`) ne reçoit jamais `/favicon.ico`, une page littérale `page "/favicon.ico"` ou un fichier de `public/` l'emportent.

### Titre et description d'une page : `{{#head}}` (rapport n° 51)

```html
<!-- base.html, la mise en page : les valeurs par défaut -->
<head><meta charset="utf-8">{{#head}}<title>{{t 'site.name'}}</title>{{/head}}</head>

<!-- docs.html, une page : elles remplacent celles de la mise en page -->
{{#head}}<title>{{t 'docs.title'}}</title><meta name="description" content="{{t 'docs.summary'}}">{{/head}}
<h1>{{t 'docs.title'}}</h1>
```

- Un bloc `{{#head}} ... {{/head}}`, au premier niveau du gabarit (hors `{{#if}}`, `{{#each}}` et de tout élément), une fois au plus, ne contient que `<title>`, `<meta>` et `<link>`, sans inclusion. Dans une mise en page, il porte les valeurs par défaut ; dans le gabarit d'une page, il les remplace : Lingot écrit celui de la page à la place de celui de la mise en page, et rien dans le corps. Une page sans bloc, et une page d'erreur, gardent celui de la mise en page ; une page sans mise en page l'écrit là où il est. Une page à `{{#head}}` sous une mise en page qui n'en a pas est refusée (**E0506**), comme un bloc mal placé. Rapport n° 52 : dans une mise en page, le bloc est dans `<head>` ; dans une page, hors de tout élément ; il ne contient que des balises, des blancs et des commentaires, et le texte d'un `<title>` : `++`, `&nbsp;` ou `{{valeur}}` hors d'un `<title>` sont refusés (**E0506**), parce que le navigateur fermerait `<head>` et y mettrait tout le reste. Rapport n° 53 : le titre de la mise en page part avec son bloc ; dans une application `[ui]`, le `{{#head}}` d'une page porte donc un `<title>`, dans chaque version par langue (**E0520**).
- `<meta name="description" content="...">` admet une interpolation dans `content` (`{{t 'clé'}}` ou une valeur, échappée comme tout attribut). Depuis le 9 décembre 2026, de même les balises de partage : `property="og:title"`, `og:description`, `og:url`, `og:site_name`, `og:image:alt`, `name="twitter:title"`, `twitter:description`, `twitter:image:alt`. Toute autre interpolation dans `<meta>` reste refusée, comme `name` ou `property` interpolés, `name` et `property` ensemble, ou un `http-equiv`, `charset` ou `itemprop` sur la même balise (**E0501**). Leur `content` écrit en dur se traduit comme le texte de la page (E0516), sauf `og:url`. Changement cassant (rapport n° 52, B5) : une description écrite en dur dans une application à plusieurs langues ne compile plus ; la correction de E0516 nomme la clé à créer (`meta.description`) et la balise réécrite (`content="{{t 'meta.description'}}"`). Rapport n° 53 : une meta d'adresse (`og:url`, `og:image`, `og:video`, `og:audio` et leurs `:url`, `:secure_url`, `twitter:url`, `twitter:image`, `twitter:player`) n'admet que `{{request.url}}` ou une adresse absolue `https://` écrite en dur (**E0501**) : le visiteur ne choisit pas l'adresse qu'un réseau montre.

  Depuis le 30 décembre 2026 (demande du site zockerfux), `og:image`, `og:image:url`, `og:image:secure_url` et `twitter:image` admettent aussi un fichier du site, et Lingot le rend absolu sur `[seo] origin` :
  - écrit en dur : `content="/img/og.webp"` ;
  - ou tenu par une valeur `text` de la page : `content="{{article.cover}}"`. Au rendu, seul un chemin de même origine est écrit derrière l'origine (`/…`, sans `//`, blanc, contrôle, guillemet, `<`, `>`, `\` ni accent grave). Toute autre valeur (`https://autre`, `//autre`, `@autre/x`) laisse `content=""` : jamais une adresse choisie ailleurs.

  Sans `[seo]`, **E0505** ; une valeur qui n'est pas un `text`, **E0505**.
- **Données structurées : `{{#jsonld}} … {{/jsonld}}`** (30 décembre 2026, #44, demande du site zockerfux). Le script en ligne reste refusé ; ce bloc est la seule voie vers `<script type="application/ld+json">`, que Lingot écrit lui-même autour du document :

  ```html
  {{#head}}<title>{{a.title}}</title>{{#jsonld}}
  {"@context": "https://schema.org", "@type": "Article", "headline": "{{a.title}}",
   "datePublished": "{{a.published}}", "url": "{{request.url}}"}
  {{/jsonld}}{{/head}}
  ```

  - Le contenu est un objet JSON (ou une liste d'objets). Une valeur `{{chemin}}` ne va que dans une chaîne JSON ; elle y est échappée pour une chaîne dans un script : `"`, `\`, les contrôles, et `<`, `>`, `&`, U+2028, U+2029 en `\uXXXX`. Un texte de la base ne peut donc sortir ni de sa chaîne ni de l'élément. Un nombre ou une date s'écrit en texte (`"2026-12-30"`, `"5"`), ce que les moteurs lisent.
  - Refusés, **E0120** : une valeur hors d'une chaîne, une condition, une boucle ou un message dans le bloc (un bloc par cas, dans un `{{#if}}`), un document qui n'est pas un objet JSON une fois les valeurs posées, un `<` écrit (`\u003c`), un bloc non fermé ou un argument. Au-delà de 64 Kio, **E0106**. Dans `<title>`, `<textarea>` ou `<option>`, **E0120**.
  - Le bloc va dans `<head>`, dans le `{{#head}}` d'une page ou dans le corps. Un `{{#head}}` de page remplace celui de la mise en page : il porte donc ses propres données.
- Pourquoi un bloc plutôt que des clés imposées : un agent connaît la forme (`{% block %}` de Jinja et Twig, `@section` de Blade, `<svelte:head>`), une page dit son titre là où elle dit son contenu, et le titre peut lire les chargements de la page (`{{post.title}}`). Le contexte d'échappement est celui de l'élément écrit (texte d'un `<title>`, attribut d'un `<meta>`), jamais deviné.

### Sitemap : `[seo] sitemap = true`

- Lingot sert `/sitemap.xml` (`application/xml`), écrit à la vérification : chaque page `cache` sans paramètre de chemin, dans chaque langue quand la langue est dans le chemin, avec ses `<xhtml:link rel="alternate" hreflang>` et `x-default`. Les pages sans `cache` n'y sont pas : elles peuvent dépendre du visiteur.
- **Pages à paramètre (30 décembre 2026).** `sitemap <vue>`, juste avant `render`, y liste les adresses d'une page à paramètre de chemin : une par ligne de la vue, lue à chaque demande de `/sitemap.xml` comme un visiteur sans compte. La vue est `public`, sans paramètre ni `session.user_id`, et rend une colonne du nom et du type de chaque paramètre du chemin ; une colonne `lastmod` (`date` ou `timestamp`) donne `<lastmod>`. Lingot fait l'adresse depuis le chemin de la page, chaque valeur encodée en pourcent : elle existe toujours, et seul ce que la vue rend y figure (un brouillon que la vue écarte n'y est pas). Une ligne dont une valeur est `null` ou vide est sautée. Le nombre d'adresses suit la `limit` de la vue, sous `[server] max_view_rows`. Refus : **E0525**.
  ```
  view guides_listes() as select s.slug as jeu, g.slug, g.modifie as lastmod
    from guides g join jeux s on s.id = g.jeu_id where g.publie order by g.id limit 5000 scan (guides);
  policy guides_listes: public;
  page "/jeux/{jeu}/{slug}/" (jeu text, slug text) load g = guide(jeu => :jeu, slug => :slug)
    cache interval '10 minutes' sitemap guides_listes render "guide.html";
  ```
- Refusé : `public/sitemap.xml`, une page ou un `download` `/sitemap.xml` en plus (**E0108**) ; aucune page à lister, ni fixe ni par `sitemap <vue>` (**E0130**).

### Barre finale (9 décembre 2026)

- Un chemin de page peut finir par `/` : `page "/docs/"` est servie à `/docs/`, et `/fr/docs/` avec la langue dans le chemin. C'est la forme des adresses d'un hébergeur statique (`docs/index.html`) : un site repris garde ses adresses. Un `download` ou une route `/api/` n'en a pas (E0605, E0601), un segment vide ailleurs qu'à la fin reste refusé (E0508).
- `GET /docs` (sans barre), quand seule `/docs/` existe, répond 308 vers `/docs/`, chaîne de requête gardée, par le validateur des redirections. L'inverse n'est pas fait : `/docs` et `/docs/` sont deux pages si les deux sont déclarées.
- Les liens internes, le `canonical`, `hreflang` et le sitemap reprennent l'adresse déclarée, barre comprise.

### Blocs de code : `{{#code <langage>}}` (9 décembre 2026)

```html
<h2>{{t 'docs.views'}}</h2>
{{#code lingot}}
-- Une vue publique.
view recent_posts() as select p.id, p.title from posts p order by p.id desc limit 20;
{{/code}}
```

- Le code est un texte littéral du gabarit, coloré une fois, à la compilation, sans JavaScript. Langages : `lingot`, `html` (gabarit), `sh`, `toml`, `json`, `css`, et `text` sans couleur.
- Rendu : `<pre class="code" data-lang="lingot"><code>...</code></pre>`, chaque caractère échappé ; les seules balises écrites sont des `<span class="t-k">` (mot-clé), `t-s` (chaîne), `t-c` (commentaire), `t-p` (paramètre `:nom`, balise `{{...}}`, clé JSON). Ni balise ni `{{...}}` ne sont lues dans le code : un bloc n'écrit jamais de HTML et ne contourne aucun contrôle du gabarit.
- Le saut de ligne qui suit `{{#code x}}` et la dernière ligne blanche avant `{{/code}}` sont retirés. Les paires `{{#code ...}}` / `{{/code}}` du code sont comptées : un bloc peut en montrer un entier ; un `{{/code}}` seul ne se montre pas en bloc.
- Une application `[ui]` reçoit le style des blocs dans sa feuille quand un gabarit en a ; une autre les habille dans sa feuille de `static/` (classes `code`, `t-k`, `t-s`, `t-c`, `t-p`).
- Le code n'est pas un texte à traduire : E0516 ne le lit pas. Un code qui change avec la langue s'écrit dans `{{#if request.lang == 'fr'}}`, ou dans un gabarit par langue (« Contenu rédigé par langue »).
- Refusés (**E0120**) : langage absent ou inconnu (voisin proposé), bloc jamais fermé, `{{/code}}` sans ouverture, bloc dans `<head>`, un `<title>`, `<textarea>` ou `<option>`, ou un élément de texte (`<p>`, `<a>`, `<code>`, `<span>`, `<button>`, un titre...) où un `<pre>` ne va pas. Plus de 64 Kio : **E0106**.

### Rapport n° 52 et réécriture de lingot.run (9 décembre 2026)

**Attribut répété.** Un attribut écrit deux fois sur un élément est refusé sur tout élément (**E0501**, avec l'élément dans la correction) : le navigateur lit le premier, Lingot jugerait sinon sur un autre. Seuls `type` d'un `<input>` et `class` gardent leur propre message. Rapport n° 53 : un blanc avant ou après le `=` d'un attribut (`href = "/x"`) est refusé (**E0501**) : le navigateur y lit l'attribut, Lingot le lisait sans valeur. **`canonical` et `hreflang`.** Avec la langue dans le chemin, Lingot les écrit : `<link rel="canonical">` ou `<link rel="alternate" hreflang>` écrits dans un gabarit sont refusés (**E0501**) ; `rel="alternate"` sans `hreflang` (un flux) reste admis. **Segments `.` et `..`.** Un segment `.`, `..`, `%2E` ou `%2e%2E` d'une adresse demandée répond 404, comme `//`.

#### Page introuvable : `templates/404.html`

```html
{{#head}}<title>{{t 'nf.title'}}</title>{{/head}}
<h1>{{t 'nf.title'}}</h1>
<p><a href="/">{{t 'nf.home'}}</a></p>
```

- Facultatif. S'il existe, une route inconnue (404 `no_route`, et le 404 d'une route `operator` sans secret, qui lui est identique) le rend à la place de `{{> content}}`, dans la mise en page de `login_page` (sans page de connexion, application sans comptes : celle de la première page déclarée qui a une mise en page d'erreur utilisable ; 26 décembre 2026), dans la langue du chemin (`/en/nope` en anglais), au statut 404, avec `X-Lingot-Error: no_route`. Son `{{#head}}` remplace celui de la mise en page, comme une page.
- Il se compile comme la mise en page d'erreur : ni `params`, ni `load` de page ; des messages, `request.lang`, `request.path`, ses inclusions. Une erreur s'y signale à la vérification. `templates/404.html` sans mise en page d'erreur utilisable (la page de connexion n'a pas de `layout`, ou un `layout` qui lit la page) est refusé (**E0506**) : il ne serait jamais montré. Rapport n° 53 : un formulaire `lingot-action` dans `404.html` ou ses inclusions est refusé (**E0506**) : la réponse 404 ne pose aucun cookie, le formulaire sortirait sans jeton CSRF et serait toujours refusé ; un lien vers la page du formulaire, ou un `<form method="get">`, le remplacent.
- Les autres erreurs (400, 403~~, un `returns one` vide~~) gardent la phrase de Lingot dans la mise en page : elles disent une cause que la page n'aurait pas. Révisé le 9 décembre 2026 (rapport n° 53, m4) : un `returns one` vide (404, `X-Lingot-Error: not_found`) rend aussi `404.html` : pour le visiteur, `/post/999` est une page introuvable, comme `/nope`.
- Toute page d'erreur porte `X-Robots-Tag: noindex` : un moteur ne l'indexe pas, même rendue dans la mise en page.
- Pourquoi un fichier nommé plutôt qu'une déclaration : `404.html` est le nom que les hébergeurs statiques (GitHub Pages, Cloudflare Pages, Netlify) et Next.js donnent à cette page ; un agent le connaît.

#### Cache partagé et navigateur

- `cache interval` règle le cache partagé (`s-maxage`), pas le navigateur : `Cache-Control: public, max-age=0, must-revalidate, s-maxage=<secondes>`. Un CDN garde la page, un navigateur la redemande et reçoit 304 tant que l'`ETag` n'a pas changé. L'`ETag` est l'empreinte du corps : il change avec le binaire ou la source dès que la page change, et pas autrement.
- **Réponse gardée.** Le serveur garde le corps rendu d'une page `cache`, et sa version gzip (compressée une fois, au niveau le plus fort), par adresse (chemin et chaîne de requête), jusqu'à la première de deux bornes : sa durée, ou la prochaine écriture validée dans la base (une action, un import, une tâche). Une visite directe ne voit donc jamais une page plus vieille que la dernière écriture. 4 096 réponses et 64 Mio au plus ; au-delà, la réponse n'est pas gardée. Une page d'erreur ne l'est jamais.
- Rapport n° 53. Les 64 Mio comptent tout ce qu'une réponse retient : sa clé (chemin et paramètres déclarés), son corps, sa forme gzip et un forfait par entrée ; une clé de plus de 2 Kio n'est pas gardée. La forme gzip est faite à la première demande d'un client qui l'accepte, pas pour un client qui la refuse ; une réponse qui ne sera pas gardée est compressée au niveau 6, comme une page ordinaire (`ETag` `-gz6`). « Écriture validée » s'entend d'une écriture qui touche une table (ou l'heure de la source) : une action en échec, défaite, ou qui n'écrit aucune ligne, n'efface pas les réponses gardées.
- Pas de brotli : la bibliothèque coûterait une dépendance lourde pour un gain de l'ordre de 15 à 20 % sur du HTML, que le CDN, qui recompresse, apporte déjà.

#### Contenu rédigé par langue : un gabarit par langue

```
templates/docs.fr.html   <- texte français écrit en dur
templates/docs.en.html   <- texte anglais écrit en dur
pages.lingot:  page "/docs/" () render "docs.html" layout "base.html";
```

- Dans une application à deux langues ou plus, `templates/<nom>.<code>.html` est la version de `<nom>.html` dans la langue `<code>`. La page, la mise en page, `{{> nom}}` ou `404.html` nomment `<nom>.html` ; Lingot rend la version de `request.lang`.
- Le texte s'y écrit en dur : E0516 ne lit pas une version, sa langue est connue. Le reste du gabarit est vérifié comme ailleurs (échappement, liens, `{{#head}}`, `<h1>` et `<title>` de chaque version pour E0520).
- Vérifié (**E0506**) : une version par langue déclarée (les fichiers manquants sont nommés) ; pas de `<nom>.html` à côté de ses versions ; les versions ont la même structure : mêmes liens locaux (`href`, `src`, `action`, `formaction`, ~~sans requête ni ancre~~), mêmes formulaires, mêmes valeurs lues (`{{x}}`, arguments de `{{t}}`), mêmes `{{#each}}`, inclusions et `{{#head}}`. Seuls le texte, les ancres (`#acces`, `#access` : une ancre se traduit avec son titre) et les liens de langue (`/_lingot/lang/<code>`) changent. L'erreur dit ce qui n'est que dans l'une. Révisé le 9 décembre 2026 (rapport n° 53, m1) : la forme se lit dans l'analyse du gabarit, pas dans son texte (guillemets, casse, blancs et entités n'y changent rien) ; elle compte, avec leur élément, toutes les adresses (`href`, `src`, `srcset`, `poster`, `data`, `action`, `formaction`, `cite`..., locales ou non, requête comprise, ancre exceptée), tous les attributs `lingot-*`, chaque `{{valeur}}` d'un attribut et la condition de chaque `{{#if}}`. Une version cassée ou refusée ne donne pas d'autre erreur (ni « template does not exist », ni E0516). `templates/` se lit sans ses sous-dossiers : `sub/d.fr.html` n'est pas lu.
- Choisir : un texte court qu'un composant ou la mise en page répète (bouton, menu, message d'erreur) va au catalogue, `{{t 'clé'}}` ; un texte long rédigé (documentation, article, page d'accueil) s'écrit par langue. Les deux se mêlent : une version peut appeler `{{t}}`.
- Pourquoi des fichiers par langue : c'est la forme de Rails (`show.fr.html.erb`), de Hugo (`index.fr.md`) et de Docusaurus ; une phrase reste entière, avec ses liens et son balisage, là où un catalogue la coupe en morceaux. lingot.run est passé de 6 325 clés à 23.

#### Open Graph et adresse absolue : `request.url`

- `{{request.url}}` : l'adresse absolue de la page sur `[seo] origin`, préfixe de langue compris, sans chaîne de requête, faite de la route reconnue : celle du `canonical`. Elle exige `[seo]` (**E0505** sinon). Usage : `<meta property="og:url" content="{{request.url}}">`.
- Le `content` des balises de partage admet `{{t}}` et une valeur (section `{{#head}}`).

#### Section courante : `request.section`

- `{{request.section}}` : le premier segment de la route reconnue, sans le préfixe de langue : `docs` pour `/en/docs/access/`, vide pour `/` et pour une page d'erreur. Rapport n° 53 : un segment littéral de la route déclarée ; une route qui commence par un paramètre (`/{slug}`) a une section vide, jamais la valeur du visiteur. Pour marquer le menu : `{{#if request.section == 'docs'}}<a href="/docs/" aria-current="page">{{else}}<a href="/docs/">{{/if}}`, ou `<body class="s-{{request.section}}">`.
- Pourquoi pas une variable déclarée par page : la section est déjà dans l'adresse, qui est la structure du site ; une déclaration de plus serait à tenir à jour sur chaque page.

**Limites.** Pas d'export statique ; le `canonical` ignore la chaîne de requête ; la page de connexion (`login_page`) reste sans préfixe ; pas de purge du cache partagé : une page reste servie au plus `max-age` après un changement ; ~~pas de page d'erreur propre à l'application~~ (révisé le 9 décembre 2026 : `templates/404.html`) ; les autres erreurs (400, 403) gardent la phrase de Lingot, en anglais, dans la mise en page.

## Modules client et carte (10 décembre 2026)

La règle « une application n'envoie aucun JavaScript » est levée (décision du porteur du projet, `docs/08-decisions.md`). Le script en ligne reste refusé : `<script>` et `on*` dans un gabarit sont toujours E0501, et la politique de contenu des pages n'admet ni `unsafe-inline` ni `eval`.

### Module client : `client/<nom>.js` et `lingot-module`

Une seule forme. Le fichier `client/chart.js` est un module ES autonome :

```js
export default function (host, data, lingot) {
  const draw = (d) => { host.textContent = d.rows.map((r) => r.total).join(" "); };
  draw(data);
  host.addEventListener("click", async () => {
    await lingot.act("add_sale", { total: 1 });
    draw(await lingot.read());
  });
  return draw;
}
```

Son hôte, dans un gabarit :

```html
<div lingot-module="chart" lingot-data="sales" lingot-actions="add_sale" lingot-live>
  <ul>{{#each sales.rows as s}}<li>{{s.total}}</li>{{/each}}</ul>
</div>
```

- **L'interface, entière.** La fonction par défaut est appelée une fois par hôte, avec :
  - `host` : l'élément. Son contenu, rendu par le serveur, est le repli sans JavaScript ; le module en fait ce qu'il veut.
  - `data` : le chargement nommé par `lingot-data`, en JSON, sous la forme de l'API : `{"rows": [...], "next_cursor": ...}`, ou un objet pour une vue `returns one` (`null` si le chargement d'une mise en page n'a pas de ligne) ; `null` sans `lingot-data`. Toutes les colonnes de la vue y figurent, que le gabarit les affiche ou non : `lingot access` les liste. Lingot l'écrit dans l'attribut `data-lingot-json` de l'hôte, échappé : aucune requête de plus au chargement.
  - `lingot.read(params)` : relit ce chargement. La requête est celle de la page (`GET` du même chemin, paramètres de l'adresse, ceux de `params` par-dessus, `null` en retire un) avec l'en-tête `X-Lingot-Data: <chargement>` et le paramètre `_data=1` ; la réponse est le JSON du chargement, `no-store`, `Vary: X-Lingot-Data` (rapport n° 60 : la page elle-même porte ce `Vary`, et `_data`, que la page ignore, donne à la relecture une adresse qu'un cache partagé ne confond pas avec celle de la page `cache`). Page suivante : `lingot.read({cursor: data.next_cursor})` si la page déclare `cursor`. Même chemin d'exécution que la page : paramètres typés, session, règle d'accès de la vue, budget de lecture. Seul un chargement qu'un hôte de la page nomme se lit ainsi (404 `not_found` sinon).
  - `lingot.act(action, params)` : appelle une action de `lingot-actions` par `POST /_action/<action>`, avec le jeton CSRF que Lingot a posé sur l'hôte (`data-lingot-csrf`) et l'en-tête `X-Lingot-Module: 1`. La réponse est le JSON des valeurs de `return` (`{}` sans `return`). Un refus lève `{status, code, field}` : le code du `check` et son statut, `invalid_param`, `csrf` (403), `unauthenticated` (401, jamais une redirection), `not_declared` (403 : l'action n'est nommée par aucun `lingot-actions`, ou c'est une action intégrée, qui reste un formulaire), `no_route` (404). Tout refus rendu à un module est du JSON `{"error": {"code": ...}}`, y compris celui d'une route inconnue (rapport n° 60).
  - La valeur rendue, si c'est une fonction, est rappelée avec les données relues quand l'hôte porte `lingot-live` et qu'une action a écrit : l'hôte n'est alors pas réécrit par `lingot-live`.
- **L'hôte (E0544).** Un `<div>`, `<section>`, `<article>`, `<aside>`, `<figure>` ou `<span>`, avec sa balise fermante, hors de `{{#if}}` et `{{#each}}`, pas un composant `ui`, pas dans une zone `lingot-live` (l'attribut `lingot-live` se pose sur l'hôte lui-même). Les trois attributs sont littéraux. `lingot-data` nomme un chargement de chaque page qui rend le gabarit (E0542) ; `lingot-actions` des actions déclarées, séparées par un espace, ni intégrées, ni `operator`, ni à paramètre `file` (E0543). Une action ainsi nommée reçoit sa route `POST /_action/<nom>`, comme si un formulaire la postait. Une page `cache` ne porte pas d'hôte à `lingot-actions` (E0523, comme un formulaire).
- **Le fichier (E0540, E0541, E0547).** `client/<nom>.js` : nom en minuscules, chiffres et `_`, commençant par une lettre, 40 caractères au plus ; UTF-8, 1 Mio au plus, 32 fichiers au plus ; un `export default` (ou `export { f as default }`) ; ni `import ... from` ni `export ... from` d'un autre fichier (E0547, à la ligne de l'instruction : l'adresse servie porte une empreinte qu'un chemin relatif ne suit pas, et la politique des pages bloque un autre hôte). Révisé le 10 décembre 2026 (rapport n° 60) : le fichier est lu comme du JavaScript (commentaires, chaînes, gabarits et expressions régulières sautés) ; `eval(...)`, `Function(...)`, `import()` et un minuteur donné en chaîne ne sont plus refusés, car une bibliothèque éprouvée en contient sans les exécuter (d3) et la politique des pages les bloque de toute façon : `lingot check` les signale par une `note` (fichier, ligne, colonne), que `lingot access` reprend. Si la lecture se perd (chaîne jamais fermée), rien n'est refusé sur sa foi, et une note le dit. Un fichier que nul hôte ne nomme est une erreur. Lingot ne lit pas le reste du code : c'est le périmètre que le compilateur ne vérifie plus, et `lingot access` le signale au relecteur.
- **Service.** `/_lingot/client/<nom>.<empreinte>.js`, `text/javascript`, `immutable`, gzip fait à la vérification, `ETag`, `Content-Security-Policy: default-src 'none'; sandbox`. Une page qui porte l'hôte reçoit avant `</body>` un `<link rel="modulepreload" href="..." data-lingot-module="<nom>">` par module, puis le chargeur de Lingot, `<script type="module" src="/_lingot/client.<empreinte>.js">` (2 264 octets, 1 093 compressés), qui importe chaque module. Aucune autre page ne reçoit ni l'un ni l'autre.
- **Style.** La feuille ne contient que les classes lues dans les gabarits : un module emploie des classes qu'un gabarit emploie déjà, ou écrit `element.style.x = ...` (admis par la politique ; l'attribut `style` ne l'est pas).
- **Sans `[ui]`.** Un module client n'exige pas les composants d'interface.

### `[client]` dans `lingot.toml`

```toml
[client]
hosts = "https://api.example.org https://cdn.example.org"
max_js_bytes = 60000
max_js_gzip_bytes = 20000
```

- `hosts` : origines `https://hôte[:port]` (ni chemin ni joker, 16 au plus ; `http://localhost` pour les essais) que les modules peuvent joindre. Elles entrent dans `connect-src` et `img-src` de la politique des seules pages qui chargent un module client. Ces pages portent aussi `form-action 'self'` (plus l'origine des cibles littérales `action` et `formaction` que les gabarits nomment) et `base-uri 'none'` (omis si un gabarit écrit `<base>`) : un formulaire ou un `<base>` qu'un module injecterait ne mène pas ailleurs (rapport n° 60). Jamais dans `script-src` : aucun code tiers ne s'exécute. Sans la clé, rien ne sort.
- `max_js_bytes`, `max_js_gzip_bytes` : le budget de JavaScript d'une page (E0521) d'une application sans `[ui]` ; avec `[ui]`, il s'écrit là (les deux à la fois : E0130).

### Carte : `ui="map"`

Première bibliothèque éprouvée embarquée : Leaflet 1.9.4 (BSD-2-Clause, notice dans `crates/lingot-ui/data/LICENSE-THIRD-PARTY`), fichier publié `dist/leaflet.js` inchangé, dans le binaire.

```html
<div ui="map search" aria-label="Spots" data-map-labels="Zoom in|Zoom out|Close|# spots" data-map-view="48.85,2.35,5">
  <ul>{{#each spots.rows as s}}
    <li><a href="/spots/{{s.id}}" data-lat="{{s.lat}}" data-lon="{{s.lon}}">{{s.name}}</a></li>
  {{/each}}</ul>
</div>
```

- **Lieux.** Chaque `<a href data-lat data-lon>` dans la carte est un marqueur ; son texte est son nom, sa bulle porte le lien. La liste vient d'une vue par un `{{#each}}` ordinaire : elle reste sous la carte, et c'est toute la réponse sans JavaScript. Au moins un lieu écrit dans le gabarit, les deux coordonnées, sur un lien, dans une carte (E0546). Une coordonnée est un nombre littéral (latitude de -90 à 90, longitude de -180 à 180, point décimal, sans exposant) ou une seule valeur `int` ou `decimal` ; toute autre écriture est refusée (E0546, rapport n° 60). Une valeur de la base hors bornes n'a pas de marqueur : son lien reste dans la liste, et la console du navigateur le dit.
- **`[map]` (E0545, E0130).** `tiles = "https://hôte/{z}/{x}/{y}.png"` (`https://`, un seul hôte sans `{s}`, `{z}`, `{x}`, `{y}`, `{r}` admis) et `attribution = "..."` (texte, montré sur la carte), tous deux obligatoires. Aucun serveur de tuiles par défaut : la politique d'usage de `tile.openstreetmap.org` l'interdit aux applications en production. L'hôte entre dans `img-src` des seules pages à carte.
- **Options.** `small`, `large` : hauteur. `search` : quand le visiteur déplace la carte, le module relit la page (300 ms après le dernier mouvement) avec `south`, `west`, `north`, `east`, remplace la liste, redessine les marqueurs qui changent et met l'adresse à jour ; la page déclare ces quatre paramètres `decimal` avec un défaut (E0546) et les passe à une vue `inside(...)` (section « Recherche géographique »).
- **Attributs.** `aria-label` (E0518) nomme la zone de la carte. `data-map-labels` (E0518) : quatre textes séparés par `|`, zoom avant, zoom arrière, fermer la bulle, nombre de lieux (`#`). `data-map-view="lat,lon,zoom"`, littéral (E0546) : vue de départ ; sans lui, tous les lieux. `lingot-live` sur la carte : marqueurs redessinés quand une action écrit ; une carte dans une zone `lingot-live` est refusée (E0546).
- **Clavier et accessibilité.** La zone est une `region` nommée ; les marqueurs sont des boutons nommés, atteints par Tab, ouverts par Entrée, avec `aria-expanded` ; Échap ferme la bulle et rend le focus au marqueur ; flèches, `+` et `-` déplacent la carte ; la molette ne zoome que si la carte a le focus ; le nombre de lieux est annoncé (`role="status"`). Quatre thèmes ; en mode sombre les tuiles sont assombries (jeton `map.tile.filter`).
- **Service et poids.** `/_lingot/ui/leaflet.<empreinte>.js` (147 552 octets, 42 456 compressés) puis `/_lingot/ui/map.<empreinte>.js` (8 088 et 3 325), sur les seules pages à carte. Le budget par défaut ne les porte pas : l'application écrit `max_js_bytes = 170000` et `max_js_gzip_bytes = 52000` dans `[ui]` (E0521 le dit).
- **Limites.** Tuiles matricielles d'un seul hôte ; ni tracés, ni regroupement de marqueurs, ni tuiles vectorielles.

### Ce que voit le relecteur

- `lingot check` ajoute une ligne par page qui charge un module client ou une bibliothèque : `page "/map": 163510 B (49503 B gzip) of JavaScript (lingot-live, tooltip, leaflet, map, client, poll)` ; `--json` : `client` (`page`, `js_bytes`, `js_gzip_bytes`, `modules`, `libraries`).
- `lingot access` : sous `review first`, la ligne `JavaScript the application ships` ; une section `client` (chaque module : fichier, poids, pages, chargements lus avec la vue et sa règle, actions appelées avec leur règle, colonnes envoyées au navigateur (`sends to the browser`), notes de `lingot check` ; chaque bibliothèque embarquée : version, licence, poids, pages ; hôtes tiers ; poids par page) ; les routes `POST /_action/<nom>` atteintes par un module seul sont marquées `module` ; `[map] tiles` et `[client] hosts` figurent dans `settings`. En JSON : entrées de `kind` `module` et `library`.

### Garanties tenues, garanties cédées

- Tenues : aucun script en ligne, aucun code tiers exécuté, aucun `eval` (politique `default-src 'self'`) ; les données d'un module passent par une vue et sa règle ; ses écritures par une action, son `check` et le jeton CSRF ; rien ne sort vers un hôte non déclaré ; le poids de chaque page est borné et affiché.
- `lingot-actions` (rapport n° 60) : `lingot.act` n'atteint que les actions qu'un hôte nomme, le serveur refuse les autres (`not_declared`). Ce n'est pas un confinement : le code d'un module s'exécute dans la page avec la session du visiteur et peut poster toute action qu'un formulaire poste. `lingot access` le dit en tête de la section `client`.
- Cédées : le compilateur ne lit pas le code d'un module. Un module peut afficher ce qu'il veut dans la page, y compris du HTML qu'il construit lui-même (`innerHTML`) : l'échappement automatique des gabarits ne le couvre pas. Il peut appeler les actions de son hôte quand il veut. Le relecteur lit donc chaque fichier de `client/`.

## Fonctions d'extension : `extern function` (10 décembre 2026, étendu le 11)

Du code métier que la source ne décrit pas (barème, lecture d'un fichier, algorithme, export), écrit en Rust ou dans tout langage compilé vers `wasm32-unknown-unknown`, exécuté en bac à sable. L'étude, la comparaison des formes et les mesures sont dans `docs/09-point-d-extension.md` ; les décisions dans `docs/08-decisions.md` (10 et 11 décembre 2026).

```lingot
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

action quote_stay(base int, nights int, guests int, season text) as
begin
  let total = quote(:base, :nights, :guests, :season);
  check :total >= 0 else 'out_of_range';
  return :total as total_cents;
end;
```

- **Module.** `ext/tarifs.wasm`, à côté de `lingot.toml` : un module WebAssembly de 16 Mio au plus, qui exporte sa mémoire (`memory`), n'importe rien et n'a pas de fonction de démarrage (E0550). Nom simple : minuscules, chiffres, `_`, `-`, puis `.wasm`. Un lien symbolique n'est pas lu. La chaîne de construction (Rust et sa cible) vit sur la machine de qui écrit l'application ; le `.wasm` est un artefact de l'application, livré avec elle.
- **Types à la frontière** : `int`, `decimal(s)`, `bool`, `text`, `json`, `file`, en paramètre et en résultat. Tout autre type, ou une valeur par défaut, est une E0552. Un `id` ne passe pas : un module ne nomme jamais une ligne.
- **Contrôle à la vérification** : la fonction est exportée sous le nom déclaré, avec `i64` pour `int` et `decimal(s)`, `i32` pour `bool`, deux `i32` (adresse, longueur) pour `text`, `json` et `file` ; un résultat `text`, `json` ou `file` est un `i64` (adresse << 32 | longueur, adresse 0 pour `null`). Une fonction qui reçoit un `text`, un `json` ou un `file` demande l'export `lingot_alloc(i32) -> i32`. Sinon E0551, dont la correction donne la signature Rust.
- **Appel** : toute la valeur d'un `let` d'une action, `let v = f(args);`, la fonction d'une route `download ... through f`, ou, depuis le 13 décembre 2026, une colonne entière de la projection d'une vue (« Appel par ligne dans une vue », plus bas) ; nulle part ailleurs (E0553) : ni condition, ni `values`, ni `where`, ni `order by`. Arguments : le nombre et les types déclarés, sans lecture de table. Un argument `null` donne `null` sans appel. Un résultat `text`, `json` ou `file` peut être `null` ; un nombre ou un booléen ne l'est que si un argument peut l'être. Après `check :v is not null else '...'`, `:v` n'est plus nul. Le nom partage l'espace des fonctions et des prédicats (E0207). Depuis le 26 décembre 2026, aussi dans la condition d'un `check` de vue, à toute place de l'expression : la condition s'évalue une fois par lecture, avant la requête (`check mots_valides(:q) else 'invalid'`), sous le carburant et le débit des lectures.
- **Où l'appel s'exécute.** Chaque appel reçoit une instance neuve : aucun état d'un appel au suivant, ni horloge, ni aléa. Deux cas, que `lingot explain <app> <action>` affiche :
  - **avant la transaction**, hors du fil d'écriture, quand les arguments ne dépendent que de l'entrée de l'action : ses paramètres déclarés, des constantes, `session.user_id`, des calculs sur eux, le résultat d'un appel fait lui-même avant la transaction. Un module lent ne retarde alors aucune autre écriture. Le résultat est celui qu'un appel dans la transaction aurait rendu (le module est une fonction pure) ; l'ordre des `check` et des codes d'erreur de l'action est inchangé ;
  - **dans la transaction**, quand un argument vient d'une lecture (`let x = select ...`, `returning`), de `now()` ou d'un appel fait dans la transaction. Les autres écritures attendent la fin de l'appel : à garder court.
  Une action planifiée (`schedule`) et la suite d'un effet (`then`, `else`) font tous leurs appels dans la transaction.
- **Bornes**, pour toute unité, `operator` compris. Les valeurs par défaut ci-dessous se relèvent ou s'abaissent par application dans `[extensions]` (tableau plus bas) :
  - carburant, compté par action : 100 000 000 d'unités pour les appels faits avant la transaction (`fuel`), autant pour ceux faits dedans (`transaction_fuel`). Une action ne retient donc pas le fil d'écriture plus longtemps que `transaction_fuel` (75 ms au plus par défaut sur la machine de mesure), quel que soit le nombre de ses appels. Les opérations de masse (`memory.copy`, `memory.fill`, `memory.init`, `table.copy`…) sont comptées au volume, une unité par 8 octets (rapport n° 61 : à 64 octets l'unité, un budget de copies durait 413 ms) ;
  - 32 Mio de mémoire par appel (`memory_bytes`), 4 tables de 65 536 éléments au plus ; 1 Mio par résultat `text` (`text_bytes`), 65 536 octets et 32 niveaux d'imbrication par résultat `json` (`json_bytes`), 2 Mio par fichier, en argument comme en résultat (`file_bytes`). Un module qui déclare plus (mémoire ou table de départ hors bornes) ne peut servir aucun appel : `lingot check` le refuse (E0550) ;
  - débit (rapport n° 61) : la règle de l'action est jugée avant de préparer un appel, sur une lecture ; un appelant refusé ne fait rien tourner. Chaque appelant (le compte, sinon l'adresse ; le jeton d'opérateur à part) dépense au plus `[extensions] budgets_per_minute` budgets par minute (30 par défaut, de 1 à 100 000 ; un budget vaut `fuel`), comptés en carburant réellement dépensé ; au-delà `extension_rate_limited` (429), sans appel. Un appelant tient au plus un quart des fils de calcul (`caller_share_percent`), 16 appels en cours ou en attente (`caller_waiting` ; au-delà `extension_queue_full`, 429, `Retry-After: 1`, qui nomme ce réglage ; les visiteurs sans compte d'une même adresse sont un seul appelant), et un seul appel à la fois dans la transaction ; le fil d'écriture n'a jamais plus de deux actions à appel en file, tous appelants confondus : une écriture ordinaire n'attend pas plus de deux budgets de transaction.
  Au-delà du carburant, de la mémoire ou d'une taille : `too_costly` (400). Piège du module (panique, accès hors mémoire, division par zéro) ou résultat qui n'a pas le type déclaré (UTF-8 invalide, `json` invalide ou trop long, `file` sans nom ou sans contenu) : `extension_failed` (500), cause sur la sortie d'erreur du serveur. Dans tous les cas l'action est défaite et le serveur continue.
- **Empreinte.** `lingot check` (et l'outil `lingot_check`) note l'empreinte SHA-256 de chaque module dans `ext/modules.lock`, une ligne par module au format de `sha256sum`. `lingot serve` refuse de démarrer si un module n'a pas l'empreinte notée, ou si le fichier manque (E0554) : un module reconstruit ou remplacé après la vérification ne se sert pas. `lingot dev` ne contrôle pas : il recharge quand `ext/` change.
- **`lingot access`** : en tête, la liste des modules (`extension modules`), avec empreinte SHA-256, taille, fonctions, bornes (carburant par action et dans la transaction, mémoire, taille du résultat, taille d'un fichier en argument) et appelants (actions, routes `get <chemin>` d'un `download ... through`) ; une ligne `extension: quote from ext/tarifs.wasm` sous chaque action ; la route d'un `download ... through` est dite `extension` ; les clés `[extensions]` qui s'écartent du défaut sont listées avec les réglages. En JSON : la clé `extensions` de l'action, une entrée `"kind":"extension"` par fonction (avec `fuel`, `transaction_fuel`, `memory_bytes`, `result_bytes`), `"via":"extension"` sur la route.
- Exemple : `examples/extension/app/` (source du module dans `ext-src/tarifs/`). Recettes servies aux agents : `extensions`, `extensions-kit`, `extensions-module`.

### Fichiers à la frontière (11 décembre 2026)

```lingot
extern function read_listings(doc file) returns json from "tarifs.wasm";
extern function import_report(doc file) returns file from "tarifs.wasm";

action import_file(doc file) as
begin
  let rows = read_listings(:doc);
  check :rows is not null else 'bad_feed';
  let report = import_report(:doc);
  check :report is not null else 'bad_feed';
  let written = insert into listings (reference, title)
    select coalesce(json_text(e.value, '/reference'), ''), coalesce(json_text(e.value, '/title'), '')
    from json_each(:rows, '') e
    on conflict (owner, reference) do update set title = excluded.title;
  insert into imports (doc, report, written) values (:doc, :report, :written);
end;
```

- **Un `file` en argument** : le module reçoit les octets du contenu (adresse, longueur), rien d'autre. L'argument est un paramètre `file` de l'action, ou le résultat `file` d'un appel précédent ; un fichier déjà rangé ne se relit pas dans une action (E0553). Le contenu est lu dans le magasin d'objets (disque local ou seau) avant la transaction, hors du fil d'écriture. Plus de `[extensions] file_bytes` octets : `too_costly`, sans appel. La taille d'un envoi reste bornée par `[uploads] max_file_bytes`.
- **Un `file` en résultat** : le module rend un nom, un saut de ligne (`\n`), puis le contenu. Le résultat est une **entrée non fiable**, traitée comme un fichier envoyé : nom réduit à son dernier segment, sans caractère de contrôle, 1 024 caractères au plus ; type reconnu aux premiers octets du contenu, jamais au nom ; taille bornée par `file_bytes` (`too_costly` au-delà). Pas de ligne de nom (1 024 octets au plus), nom vide ou illisible, contenu vide : `extension_failed`. Le fichier se range dans une colonne `file` (`values (..., :f)`, `set doc = :f`), se lit par `file_name`, `file_size`, `file_type`, ou passe à un autre appel. Il se sert ensuite par `download`, sous la règle de sa vue et avec les en-têtes d'un fichier reçu : pièce jointe, `nosniff`, jamais du HTML actif.
- **Avant la transaction, toujours.** Un appel qui rend un `file` n'a que des arguments connus avant la transaction (paramètres, constantes, `session.user_id`, résultats d'appels faits avant) ; sinon E0553, dont la correction nomme `download ... through`. Le fichier produit est rangé dans le magasin d'objets avant la transaction, comme un fichier reçu ; l'action refusée ensuite ne le laisse pas derrière elle. Une action jouée sans préparation (action planifiée par `schedule`, suite d'un effet) fait l'appel sur place et la transaction range le fichier : sur un seau, l'envoi retient le fil d'écriture, à garder rare.
- **Un `json` large.** `json_bytes` relevé (jusqu'à 16 Mio) laisse un module rendre plus d'un document : le résultat se parcourt par `json_each` (10 000 éléments au plus) et se lit par `json_text`, `json_int`… Une colonne `json` garde sa taille de document : y ranger plus de 65 536 octets est `too_costly`.

### Export par un module : `download ... through` (11 décembre 2026)

```lingot
extern function listings_csv(doc json) returns file from "tarifs.wasm";

view all_my_listings() as
  select l.id, l.reference, l.title, l.base_cents, l.season
  from listings l where l.owner = session.user_id
  order by l.reference, l.id page 500;
policy all_my_listings: authenticated;

download "/exports/listings.csv" () from all_my_listings() through listings_csv;
```

Forme : `download "<chemin>" (<paramètres>) from <vue>(<arguments nommés>) through <fonction>;`. `through` n'est lu qu'à cette place et n'est pas réservé. C'est la forme bornée de « l'appel depuis une vue » : la vue répond, **un** appel transforme sa réponse en fichier.

- **La fonction** est déclarée `(doc json) returns file` (E0605 sinon). Elle reçoit la réponse de la vue telle qu'une route `expose` la rendrait : `{"rows": [{...}, ...]}` pour une liste, un objet pour une vue `returns one` (404 si aucune ligne). Elle rend le fichier, ou `null` (404).
- **La vue** ne rend pas un fichier (E0605) et sa règle n'est pas `operator` (E0306). La route lit **toutes** les pages de la vue, par paquets, chacun dans sa propre transaction de lecture, règle et `check` jugés à chaque paquet (comme `as csv`) ; `cursor`, `limit` et `sort` ne se passent pas (E0605). Le document s'arrête à `[extensions] file_bytes` octets de JSON ou à `[server] max_export_rows` lignes : `too_costly` (400) au-delà, sans appel.
- **L'accès est celui de la vue**, jugé avant tout appel : anonyme renvoyé à `login_page`, règle refusée 403. Un appelant que la règle écarte ne fait rien tourner.
- **L'appel** se fait hors du fil d'écriture et hors de toute transaction, sous `[extensions] fuel` et sous le partage entre appelants (`budgets_per_minute`, `caller_share_percent`, `caller_waiting`) : `extension_rate_limited` (429, minute dépensée, `Retry-After` : ce qui reste de la minute), `extension_queue_full` (429, file de l'appelant pleine, `Retry-After: 1`), `too_costly` (400), `extension_failed` (500). Chaque refus nomme le réglage qui le lève (issue #25).
- **Le type servi** se déclare (issue #7) : `through f type "text/csv"`. La liste est fermée, des formats de données : `text/csv`, `text/plain`, `text/calendar`, `text/tab-separated-values` (servis en UTF-8), `application/json`, `application/x-ndjson`, `application/xml`, `application/pdf`, `application/zip`, les classeurs Excel (`application/vnd.ms-excel`, `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet`). Un type `text/...` peut nommer son jeu de caractères : `text/csv; charset=windows-1252` (`utf-8`, `windows-1252`, `iso-8859-1`, `iso-8859-15` ; rapport n° 81). Un autre type est refusé (E0605, avec la liste) : HTML, SVG et JavaScript s'exécuteraient dans le navigateur. `type` n'est lu qu'après `through f` et n'est pas réservé.
- **La réponse** est celle d'un `download` : octets exacts, type déclaré, sinon type reconnu au contenu (`application/octet-stream` pour un CSV ou un texte), `Content-Disposition: attachment` avec le nom nettoyé, `nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`, `Cache-Control: private, no-store`. Rien n'est rangé : le fichier est produit à chaque demande. Pour un CSV simple, `download ... as csv` reste la voie sans module, en flux et sans borne de taille.

### Bornes déclarées : `[extensions]` (11 décembre 2026)

| Clé | Défaut | Plancher | Plafond dur | Ce qu'elle borne |
|---|---|---|---|---|
| `fuel` | 100 000 000 | 1 000 000 | 10 000 000 000 | Carburant d'une action pour ses appels faits avant la transaction, et d'un appel `download ... through`. Un budget de débit vaut `fuel`. |
| `transaction_fuel` | 100 000 000 | 1 000 000 | 1 000 000 000 | Carburant d'une action pour ses appels faits dans la transaction : le temps où elle retient le fil d'écriture. |
| `view_fuel` | 20 000 000 | 100 000 | 1 000 000 000 | Carburant d'une lecture d'une vue pour tous ses appels par ligne (13 décembre 2026). |
| `memory_bytes` | 33 554 432 | 2 097 152 | 1 073 741 824 | Mémoire linéaire d'un appel. |
| `text_bytes` | 1 048 576 | 1 024 | 67 108 864 | Taille d'un résultat `text`. |
| `json_bytes` | 65 536 | 65 536 | 16 777 216 | Taille d'un résultat `json`. |
| `file_bytes` | 2 097 152 | 1 024 | 268 435 456 | Taille d'un fichier en argument ou en résultat, et du document d'un `download ... through`. |
| `caller_share_percent` | 25 | 1 | 100 | Part des fils de calcul qu'un appelant tient à la fois. |
| `caller_waiting` | 16 | 1 | 1 024 | Requêtes à appel qu'un appelant a en cours ou en attente. |
| `budgets_per_minute` | 30 | 1 | 100 000 | Budgets (`fuel`) qu'un appelant dépense par minute. |
| `address_budgets_per_minute` | 120 | 1 | 100 000 | Budgets (`fuel`) que tous les comptes d'une même adresse dépensent par minute en lectures de vues à appels (14 décembre 2026). Jamais moins que `budgets_per_minute`. |
| `view_share_percent` | 50 | 1 | 100 | Part des fils du serveur que tiennent à la fois les lectures de vues à appels ; un fil au moins (14 décembre 2026). |

Hors de ces bornes : E0130, dont la correction donne le défaut et le plafond. Les bornes valent pour toute l'application, pas par fonction : le carburant se compte par action, et un seul endroit se relit. Relever `transaction_fuel` allonge l'attente des autres écritures ; relever `fuel` ne coûte qu'aux fils de calcul et au débit de l'appelant. Repère mesuré : lire un CSV de 10 000 lignes coûte environ 900 millions d'unités (155 ms).

### Appel par ligne dans une vue (13 décembre 2026)

```lingot
extern function week_label(base_cents int, season text) returns text from "tarifs.wasm";

view my_offers() as
  select l.id, l.reference, l.title, week_label(l.base_cents, l.season) as week
  from listings l
  where l.owner = session.user_id
  order by l.reference, l.id
  page 20;
```

- **Place.** Une colonne entière de la projection de la requête de tête d'une vue, nommée par `as` (E0206 sinon). Refusé, E0553 : dans `where`, `order by` (y compris par l'alias de la colonne, et `sort (...)`), `group by`, une sous-requête, un `array(...)`, à l'intérieur d'une autre expression (`upper(f(x))`), dans la règle d'accès, dans la requête d'une action (`let x = select f(...)`, `insert ... select f(...)`). La correction dit la sortie : calculer la valeur dans une action (`let v = f(...)`), la ranger dans une colonne, filtrer ou trier sur la colonne. Raison : hors de la projection, l'appel se ferait pour chaque ligne **lue**, pas pour chaque ligne rendue, et aucun index ne le servirait.
- **Arguments.** Toute expression de la ligne : colonnes, paramètres de la vue, constantes, calculs, `session.user_id`, agrégats d'une vue groupée (`quote(sum(l.base_cents), 1, 1, l.season)`). Pas de sous-requête. Le type exact de la déclaration. Une fonction qui prend ou rend un `file` ne s'appelle pas par ligne (E0553). Un argument `null` rend `null` sans appel ; le résultat est nullable comme dans une action.
- **Pureté : une règle, pas un mot.** Rien ne se déclare. Toute fonction d'un module est pure par construction : le module n'importe rien (ni horloge, ni aléa, ni écriture, ni réseau : E0550), n'a pas de fonction de démarrage, et chaque appel reçoit une instance neuve. Une variable `static` du module ne garde rien d'une ligne à la suivante, ni d'un appelant à un autre.
- **Coût proportionnel aux lignes rendues.** Les arguments sont évalués à la lecture de la ligne ; les appels se font après le tri, `limit` et la page. Une page de 20 lignes sur une table de 100 000 fait 20 appels par colonne calculée. Toute vue est bornée (E0402) : le nombre d'appels d'une lecture au plus est `lignes rendues au plus × colonnes calculées`.
- **Bornes.**
  - `[extensions] view_fuel` (20 000 000 d'unités par défaut, de 100 000 à 1 000 000 000) : le carburant de tous les appels d'une lecture de la vue. Un appel seul reste borné par `fuel`, et par `memory_bytes`, `text_bytes`, `json_bytes`.
  - Chaque appel compte, en plus des instructions du module, le forfait de son instance : 8 000 unités, plus une par 256 octets de mémoire que le module déclare au départ (8 512 pour le module de l'exemple). L'interpréteur ne compte que les instructions : sans ce forfait, une fonction de quatre instructions coûtait 4 unités et 9,7 µs.
  - Dépassement : `too_costly` (400), la lecture entière est refusée, jamais une page partielle ; la sortie du serveur nomme la fonction, la borne, la clé à relever et son plafond. Piège du module sur une ligne : `extension_failed` (500), lecture entière refusée.
  - Débit : le compte par minute de l'appelant (le compte, sinon l'adresse ; `budgets_per_minute` × `fuel`), celui des actions. Épuisé : `extension_rate_limited` (429, `Retry-After` : ce qui reste de la minute), avant tout appel. Depuis le 14 décembre 2026, les comptes d'une même adresse partagent en plus un compte d'adresse, et ces lectures ne tiennent qu'une part des fils (voir « Rapport n° 68 »). Une lecture qui échoue est comptée pour tout son budget restant.
- **Chemins de lecture.** Page (`load`), mise en page (`layout ... load`), zone `lingot-live` (la page est rejouée par sa route), API (`expose view`), sélecteur (`reference`), export `download ... as csv`. L'export fait un appel par ligne exportée et par colonne calculée ; tous ses paquets partagent `[extensions] fuel`. Refusé à la vérification : `download ... through f` sur une vue qui appelle déjà par ligne (E0605, la correction donne `as csv`).
- **Sécurité.** La règle d'accès de la vue est jugée avant tout appel. Le module ne reçoit que les valeurs des arguments écrits dans la vue, pour des lignes que la règle laisse lire.
- **Ce que disent les outils.** `lingot check` : une note par vue, « at most N calls per read, under `[extensions] view_fuel` », le forfait d'un appel, et une seconde note quand une lecture pleine ne tient pas dans la borne (`cannot render a full read`) ; une note par export CSV, avec le nombre de lignes que `fuel` laisse exporter au mieux. `lingot access` : la vue sous `called by: view <nom> (per row)`, et sous la vue `extension: f from ext/m.wasm as `col`, once per rendered row (at most N per read)` ; en JSON, la clé `extensions` de la vue et `callers` de la fonction. `lingot explain <app> <vue>` : une étape `Call f(args) as col`, et `extension calls at most: N per read` (`extension_calls_bound` en JSON).
- **Repères mesurés** (4 cœurs, `release`) : 9,7 µs et 12 356 unités par ligne pour une fonction triviale ; 14,8 µs et 33 400 unités pour mettre un montant en forme ; 190 µs et 826 530 unités pour noter un texte de 1 Kio. Par défaut, une lecture tient donc environ 1 600 appels triviaux, 600 mises en forme ou 24 notes d'un texte de 1 Kio.

### Écrire le module : le kit (11 décembre 2026)

```sh
lingot ext new <app> <module>     # écrit ext-src/<module>/ : un crate Rust qui compile tel quel
lingot ext build <app> <module>   # cargo build --release --target wasm32-unknown-unknown, puis ext/<module>.wasm
lingot check <app>                # vérifie le module et note son empreinte
```

`lingot ext new` écrit `ext-src/<module>/` : `Cargo.toml`, `.cargo/config.toml` (pile de 64 Kio), `src/lib.rs` (un exemple et son test) et `kit/`, la copie du crate `lingot-kit` embarqué dans le binaire (aucune dépendance, aucun accès au réseau ni à ce dépôt). Le module est du Rust ordinaire, que `cargo test` essaie en natif ; la liste `export!` répète les déclarations de la source :

```rust
fn slug(title: &str) -> String { /* ... */ }
fn read_listings(doc: &[u8]) -> Option<lingot_kit::Json> { /* ... */ }
fn listings_csv(doc: &str) -> Option<lingot_kit::File> { /* ... */ }

lingot_kit::export! {
    fn slug(title: text) -> text;
    fn read_listings(doc: file) -> json;
    fn listings_csv(doc: json) -> file;
}
```

| Lingot | Argument Rust | Résultat Rust |
|---|---|---|
| `int`, `decimal(s)` | `i64` | `i64` |
| `bool` | `bool` | `bool` |
| `text` | `&str` | `String` ou `Option<String>` |
| `json` | `&str` | `lingot_kit::Json` ou `Option<Json>` |
| `file` | `&[u8]` | `lingot_kit::File` ou `Option<File>` |

`None` est `null`. Le kit fournit `lingot_kit::json` (lire et écrire un document) et `lingot_kit::csv` (lire un CSV envoyé, en écrire un qu'un tableur ouvre, cellules à formule neutralisées). Le seul `unsafe` est dans le kit, justifié ligne à ligne. Un module écrit à la main, en Rust ou dans un autre langage, reste possible : la convention d'appel ci-dessus est tout le contrat (recette `extensions-module`).

- Hors de cette tranche : appel d'une fonction d'extension dans l'expression d'une vue (par ligne) ; la voie est de calculer à l'écriture et de ranger le résultat, ou `download ... through` pour un document. Proposition chiffrée dans `docs/08-decisions.md` (11 décembre 2026).

### Après le contre-essai n° 63 (12 décembre 2026)

Rapport : `essais/rapport-testeur-63.md`. Ce qui change dans le contrat ; la décision est dans `docs/08-decisions.md`.

**Un fichier en cours de rangement.** Qu'il vienne d'un formulaire ou d'un module, un fichier compte dans `max_bytes` et dans `max_account_bytes` dès qu'il est admis, avant son premier octet écrit, et jusqu'à ce que sa transaction l'attache ou le refuse. Deux rangements en cours du même compte qui dépasseraient ensemble son quota : le second reçoit `quota_exceeded` sans rien écrire. Un seul rangement en cours est toujours admis et laissé au jugement de la transaction (un fichier qui en remplace un autre rend d'abord la place de l'ancien). Une requête abandonnée pendant le rangement (connexion coupée, délai) ne laisse rien : l'objet est retiré dès que son écriture finit, sauf si une ligne le référence déjà. L'arrêt ordinaire du serveur (SIGTERM) attend au plus 5 s que les rangements en cours soient attachés ou retirés. Un arrêt brutal (SIGKILL, panne) peut laisser un objet sans ligne : `lingot storage <app>` le compte (`N object(s) in the store attached to no row, B bytes`), le ramasse-miettes le retire après une heure.

`lingot storage <app>` ne crée plus de base : sans fichier de données au chemin `[data] path` lu depuis le dossier courant, la commande répond `error[no_data_file]` et nomme le dossier où elle a cherché.

**Débit : deux comptes par appelant.** Chaque appelant a par minute :

- un compte **total** de `budgets_per_minute` × `fuel` unités (inchangé) ;
- un compte **de transaction** de `budgets_per_minute` × 100 000 000 unités, où ne s'inscrit que le carburant dépensé dans la transaction, fil d'écriture tenu. Ni `fuel` ni `transaction_fuel` ne le relèvent : relever `fuel` pour lire un gros fichier avant la transaction ne donne pas plus de temps du fil d'écriture. Par défaut : 3 milliards d'unités, environ 2,2 s du fil d'écriture par minute et par appelant sur la machine de mesure.

L'un ou l'autre épuisé : `extension_rate_limited` (429). `budgets_per_minute` relève les deux. `lingot access` écrit les deux comptes.

**`too_costly` nomme sa borne.** La réponse d'une action garde son code seul ; la sortie d'erreur du serveur porte une ligne `lingot: action <a>: extension function <f> (ext/<m>): too_costly: ...` qui nomme la borne passée, sa valeur, la clé `[extensions]` à relever et son plafond (`fuel`, `transaction_fuel`, `memory_bytes`, `text_bytes`, `json_bytes`, `file_bytes`). `lingot try` renvoie à cette ligne. Une route `download ... through` écrit la même phrase dans sa réponse. Un résultat `json` plus large que `json_bytes` est `too_costly` (c'était `extension_failed` entre une et quatre fois la borne) ; plus de 32 niveaux d'imbrication reste `extension_failed` : ce n'est pas une borne relevable. Une valeur de plus d'1 Mio (1 048 576 octets) n'entre pas dans une colonne `text` : `too_costly`, avec la colonne nommée au journal ; `text_bytes` relevé sert à lire ou découper un texte large, pas à le ranger tel quel (un contenu large est un `file`). Depuis le 13 décembre 2026 la colonne relève sa limite par `max_bytes` (voir « Décisions du 13 décembre 2026 »).

**Nom d'un fichier produit.** La ligne de nom se lit jusqu'à 4 096 octets (1 024 avant) ; le nom est ensuite nettoyé et réduit comme celui d'un fichier envoyé. Le kit garde les 1 024 derniers caractères d'un nom plus long, dans 4 096 octets (l'extension reste ; rapport n° 84, m8).

**`download ... through` : l'appelant est jugé avant la lecture.** Dans l'ordre : compte exigé par la règle (renvoi à `login_page`), part et débit de l'appelant (`extension_queue_full`, `extension_rate_limited`), puis seulement lecture de la vue, appel, réponse. La mémoire que tiennent ensemble les exports en cours (document JSON, puis fichier rendu) est bornée par le budget des envois du serveur (256 Mio, ou le quart de la mémoire du conteneur) : au-delà `503 busy`, `Retry-After: 5`. Un export seul passe toujours, jusqu'à deux fois `file_bytes`. `HEAD`, `If-None-Match` et `Range` relisent la vue et rappellent le module : le fichier n'existe pas avant l'appel, donc rien ne se valide sans lui. Une vue lourde demandée souvent se range par une action et se sert par un `download` ordinaire.

**`lingot.toml`.** Un nombre s'écrit avec des `_` entre chiffres (`fuel = 1_000_000_000`). `lingot check` note (sans refuser) des bornes `[extensions]` qui se contredisent : `file_bytes`, `text_bytes` ou `json_bytes` au-dessus de `memory_bytes` ; `file_bytes` au-dessus de `[uploads] max_file_bytes` pour une fonction qui reçoit un fichier, ou au-dessus d'un quota `[storage]` pour une fonction qui en rend un.

**`lingot ext`.** `lingot ext build` impose le dossier de sortie (`--target-dir target`) : `CARGO_TARGET_DIR` et `build.target-dir` ne le déplacent plus. `lingot ext new` et `build` refusent un lien symbolique à la place de `ext-src`, `ext-src/<module>` ou `ext` ; un lien posé à `ext/<module>.wasm.part` est remplacé, sa cible n'est pas écrite. Une sortie fermée n'interrompt plus la commande après la copie. `cargo` exécute le `build.rs` et les macros des dépendances du module sur la machine, hors du bac à sable : c'est le module construit qui est borné, pas sa construction. La macro `export!` ne pose `no_mangle` que pour la cible `wasm32` : une fonction nommée `read`, `write`, `malloc` se teste en natif.

**Kit.** `csv::Writer` met entre guillemets une cellule qui contient `,` ou `;`, quel que soit le séparateur choisi (un tableur réglé sur l'autre ne la découpe plus). `json::parse` refuse `\u+041` (quatre chiffres hexadécimaux exigés).

**E0551.** Pour une fonction que le module n'exporte pas, la correction donne d'abord la forme du kit (`fn f(doc: file) -> file;` dans la liste `export!`), puis la convention nue.

**Note sur une vue sans le prédicat des autres.** Une garde écrite dans la condition d'un `left join` ne garde que l'alias joint : `from posts p left join posts q on q.id = p.id and can_see(q.author_id, q.private)` reçoit la note pour `p`. `unguarded (T)` déclaré sur une vue qui garde déjà chacune de ses lectures de `T` reçoit une note (`remove T from unguarded`) : laissée là, la déclaration ferait taire la note le jour où la garde disparaît.

**`lingot try`.** Sans réponse sur la boucle locale, le message nomme l'adresse appelée et le cas d'un serveur lancé avec `--host=<adresse>` ; quand un serveur répond sans la route d'essai, il nomme les cas possibles (`lingot serve`, autre programme, conteneur ou relais) et la commande à lancer dans le conteneur.

## Banc n° 1 : ajouts (10 décembre 2026)

Un agent neuf a écrit un réseau social avec la seule documentation MCP. Ses frictions ont donné les ajouts suivants ; la décision est dans `docs/08-decisions.md`.

### `columns` : une liste de colonnes reprise par plusieurs vues

```sql
columns card(p, a) as
  p.id, p.body, a.handle, p.author_id = session.user_id as mine,
  (select count(*) from likes l where l.post_id = p.id) as like_count;

view feed() as
  select card(p, x), t.id as position
  from timeline t join posts p on p.id = t.post_id join profiles x on x.user_id = p.author_id
  where t.owner = session.user_id order by t.id desc page 20;
```

- `columns <nom>(<alias>, ...) as <colonnes>;` : les colonnes s'écrivent comme dans un `select`, avec les alias déclarés. Ce n'est ni une vue ni une fonction : `select nom(p, x)` recopie la liste dans la vue, chaque alias déclaré remplacé, dans l'ordre, par l'alias de table donné. La vue est ensuite vérifiée comme si les colonnes y étaient écrites : types, accès, plan et coût sont ceux de la vue.
- Un alias de sous-requête de la liste (`l` ci-dessus) masque un alias déclaré de même nom.
- Refusés, avec correction : nom déjà pris par une fonction, un prédicat ou une autre liste (E0207) ; alias déclaré deux fois (E0207) ; liste qui en reprend une autre, reprise avec `as`, nombre d'alias différent, argument qui n'est pas un alias de table de la vue, emploi hors de la liste de colonnes d'une vue (E0204).
- Une faute dans la liste est rendue à sa place dans la liste, une fois par vue qui la reprend.

### Fichier : `f is [not] null`

`f is null` et `f is not null` se lisent sur une colonne ou un paramètre `file`, partout où une condition s'écrit (projection, `where`, `check`) : « y a-t-il un fichier ? ». Les autres lectures restent `file_name`, `file_size`, `file_type` (E0219 sinon).

### `unscoped` et `json_each`

Hors `operator`, une table lue sous `json_each` porte l'égalité de session (E0409). `unscoped (t)`, après la règle, déclare la lecture des lignes d'autres comptes pour une table qui a une colonne de compte : c'est la forme de « notifier les comptes nommés ». La dérogation ne couvre jamais `auth_user`, ni une action `public` ; `lingot access` la liste en tête. Avant le 10 décembre 2026, elle ne valait que pour une table sans colonne de compte.

### Gabarits

- **Zéro est faux.** `{{#if n}}` est faux pour `null`, `false`, le texte vide, une liste vide, et pour le nombre zéro (`int` ou `decimal`). Avant, un `int` à zéro était vrai.
- **Comparaisons d'ordre.** `<`, `<=`, `>`, `>=` dans `{{#if}}` : un chemin `int`, `decimal` ou `date` contre un littéral (`{{#if cart.count > 0}}`, `'9.99'`, `'2027-01-01'`), ou deux chemins de même type (`timestamp` compris). Tout autre type : E0505.
- **`{{date chemin}}`** écrit un `date` ou un `timestamp` en toutes lettres (« 2 mars 2027 », « 2 mars 2027 à 09:00 », à l'heure de `[server] timezone`), dans la langue de la requête quand l'application déclare `[i18n]`. Sans `[i18n]`, la langue se nomme : `{{date chemin 'fr'}}` (les codes de `[i18n] languages`) ; l'omettre est une erreur E0505 dont la correction donne la forme. `{{chemin}}` reste la forme ISO. Refusé dans un attribut (E0501).
- **`{{money chemin 'EUR'}}`** (15 décembre 2026) écrit un `int` compté dans la plus petite unité de la devise (des centimes) comme un montant : `1990` devient « 19,90 € » en français, « €19.90 » en anglais, « € 19,90 » en néerlandais. La langue suit la règle de `{{date}}` : celle de la requête avec `[i18n]`, sinon nommée (`{{money chemin 'EUR' 'fr'}}` ; l'omettre est une E0505 dont la correction donne la forme). Devises : `EUR`, `USD`, `GBP`, `CHF`, `CAD`, `AUD`, `JPY`, `CNY`, `KRW`, `SEK`, `NOK`, `DKK`, `PLN`, `BRL`, `MXN`, `INR`, `MAD`, `XOF` (une autre : E0505, avec la liste) ; `JPY`, `KRW` et `XOF` n'ont pas de décimales. Une valeur `null` n'écrit rien. Refusé dans un attribut (E0501) et dans un champ (E0120) : `{{chemin}}` y reste l'entier. Une vue de page n'a donc plus à projeter le montant mis en forme à côté du montant : la même vue sert la page et l'API.
- **`{{number chemin}}`** (26 décembre 2026) écrit un `int` ou un `decimal` groupé par milliers, dans la langue de la requête avec `[i18n]`, sinon dans la langue nommée (`{{number city.population 'fr'}}`) : `12 345` (espace fine insécable) en français, `12,345` en anglais, `3 141,59` pour un `decimal`. Une autre valeur est refusée (E0505) ; `null` n'écrit rien. Comme `{{date}}` et `{{money}}`, refusé dans la valeur d'un champ.
- **`{{links chemin tag='/tag/' mention='/u/'}}`** écrit un `text` échappé, les sauts de ligne en `<br>`, et fait un lien de chaque `#mot` (vers `tag` suivi du mot) et de chaque `@nom` (vers `mention` suivi du nom). Un mot : lettres, chiffres, `_`, 64 caractères au plus, non précédé d'une lettre ou d'un chiffre (`a#b`, `x@y.z` ne sont pas des liens). Le mot est mis en minuscules et encodé dans l'adresse. Un préfixe au moins, chacun commençant par `/` (jamais `//`). Rien d'autre n'est interprété : ce n'est pas du Markdown, et aucun HTML de l'utilisateur ne sort. Refusé dans `<a>`, `<button>`, `<label>`, `<title>`, `<option>`, `<summary>` (E0120) et dans un attribut (E0501).
- **Partiel à argument.** `{{> post p=post}}` inclut `_post.html` en lui donnant une ligne sous le nom qu'il lit : un chargement `returns one` ou une variable de boucle. Plusieurs arguments se suivent (`{{> pair a=x b=y}}`). Sans argument, un partiel lit comme avant les chargements, `params` et les variables de boucle de qui l'inclut. Une liste ou un nom inconnu : E0505.
- **Onglet courant.** Dans `<nav ui="tabs">`, un lien sans `aria-current` écrit reçoit `aria-current="page"` quand son `href`, sans chaîne de requête ni ancre, est le chemin de la page. L'exigence d'un `aria-current` écrit est levée : un `href` interpolé ne pouvait pas la tenir.

### Messages

- Erreurs identiques (même code, même message, même correction) : une seule est rendue, suivie de `also at:` et des autres positions ; la correction n'est écrite qu'une fois. La dernière ligne compte erreurs et causes (`4 error(s), 1 cause(s)`). En JSON : `total`, `causes`, et par erreur `also` (50 positions au plus) et `more`.
- Une icône inconnue reçoit toujours des voisines qui existent (mots communs, synonymes d'autres jeux d'icônes, puis distance d'édition).
- Un `bool` comparé à une autre valeur (`only(t, 'abc') = t`) : la correction dit d'écrire la condition seule.
- `extract(` suivi d'autre chose que `<champ> from` : le message dit que `extract` est intégrée, et qu'une fonction de l'application doit changer de nom.
- `lingot serve` écrit au démarrage le chemin entier du fichier de données : `[data] path` se lit depuis le dossier de lancement.

### `lingot access`

- Nouvelle ligne de `review first` : `views reading a table without the predicate most other views apply to it`. Un prédicat garde une table quand la majorité stricte des vues qui la lisent (deux au moins, hors vues bornées à l'utilisateur par une colonne de cette table) l'appellent sur une de ses colonnes ; les autres sont nommées, avec la table, le prédicat et le nombre de vues qui l'appliquent. C'est un signalement, pas un refus.
- Section `authority` : une ligne par colonne écartée ne porte plus que la première écriture en cause, sans sa parenthèse, puis le nom des autres actions ; le JSON (`why`) garde tout.

## Banc n° 2 : ajouts (11 décembre 2026)

Un second agent a écrit un réseau social avec la seule documentation MCP. Ce qui suit lève ses frictions ; la décision du même jour dans `docs/08-decisions.md` dit pourquoi et ce qui a été écarté.

### Bouton d'action dans une zone `lingot-live`

```html
<ul lingot-live>
  {{#each posts.rows as p}}
  <li>{{p.body}}
    <form ui="form" lingot-action="like_post">
      <input type="hidden" name="post_id" value="{{p.id}}">
      <button ui="button text" aria-pressed="{{p.liked}}">Aimer ({{p.likes}})</button>
    </form>
  </li>
  {{/each}}
</ul>
```

Remplace « `ui="form"` dans une zone `lingot-live` : E0517 » de la section du composant `form`.

- **Règle.** Un `ui="form"` est admis dans une zone `lingot-live`, directement ou par une inclusion, s'il n'a **aucun champ à saisir** : ni `<select>`, ni `<textarea>`, ni `<input>` d'un autre type que `hidden`, `submit`, `button`, `reset`, `image`. Avec un champ à saisir, E0517 reste (« has a field to fill ») : la zone réécrite perdrait la saisie. Le motif du refus d'origine était celui-là seul ; un formulaire sans saisie n'a rien à perdre.
- **Textes.** Sans champ à saisir, `data-form-offline`, `-failed` et `-expired` sont facultatifs (E0518 ne les exige que d'un formulaire à saisie, jugé à sa balise fermante). Absents, un envoi qui échoue hors ligne ou sur une réponse illisible retombe sur l'envoi ordinaire du navigateur.
- **Envoi.** Le module `form` envoie comme toujours (`X-Lingot-Form`). La réponse porte les zones `lingot-live` de la page, relues dans la lecture qui suit la validation ; le module remplace la zone du formulaire (et les autres), puis rend le focus au bouton équivalent de la zone neuve, retrouvé par l'action et les champs cachés du formulaire. Un refus (`check`) s'affiche par le `ui="toast"` de la page. Le bouton n'est pas désactivé pendant l'envoi : la zone entière est remplacée.
- **Sans script.** POST ordinaire et 303, comme tout formulaire.
- **Poids.** La page charge le module `form` (servi par Lingot, en cache). Les scripts de Lingot sont désormais servis sans leurs lignes de commentaire (`crates/lingot-ui/build.rs`).
- **Réponse perdue** (rapport n° 62, M1). Une requête partie n'est jamais renvoyée : ni par le module, ni par un POST ordinaire de repli. Si la réponse n'arrive pas (réseau coupé après l'envoi, 502 ou 504 d'un relais), le module relit la page, remplace les zones par l'état vrai, puis écrit le texte de `data-form-failed` du formulaire (ou `data-form-offline` hors ligne) sous le bouton équivalent de la zone neuve, en `role="alert"` ; le texte tient jusqu'à l'envoi suivant. Le POST ordinaire de repli ne sert plus que lorsque rien n'a pu partir et que le formulaire ne déclare pas de texte. Il en va de même d'un `ui="form"` ordinaire qui ne déclare pas ses textes (E0518 les exige dès qu'il a un champ à remplir).
- **Annonce** (m4). Quand le bouton qui remplace celui qu'on a actionné n'a pas le focus et que la page n'affiche pas de notification, son nom accessible est annoncé (`aria-live`).
- **Limite.** Le focus n'est pas rendu si les champs cachés du formulaire changent entre deux rendus (un numéro de version, par exemple). Un bouton d'action sans `data-form-failed` dont la réponse se perd voit sa zone relue, sans texte : déclarer `data-form-failed` sur ces formulaires.

### Formulaires : champs d'un gabarit inclus et attribut `form`

Un formulaire `lingot-action` se juge avec tous ses champs, où qu'ils soient écrits (rapport n° 62, M3) :

- **Gabarit inclus.** Les champs d'un `{{> nom}}` écrit dans le formulaire (et de ses propres inclusions) sont ceux du formulaire : paramètres de l'action (E0503, E0504), mot de passe tenu secret, formulaire « à remplir » dans une zone `lingot-live` (E0517) et textes exigés (E0518). `{{> content}}` dans un formulaire `lingot-action` est refusé (E0506).
- **`form="id"`.** Un `<input>`, `<select>`, `<textarea>` ou `<button>` hors du formulaire, lié par `form="id"`, appartient au `<form id="id">` du même gabarit. L'attribut est littéral, et il nomme un formulaire de ce gabarit (E0507 sinon) : un champ ne se rattache pas à un formulaire d'un autre gabarit.
- **Limite.** Le composant `ui="error"` d'un champ écrit dans un gabarit inclus n'est pas rattaché au champ par cette lecture.

### `let n = insert ...;` : lignes écrites

```sql
let added = insert into likes (post_id, user_id) values (:post_id, session.user_id)
  on conflict do nothing;
update posts set likes = likes + :added where id = :post_id;
```

`let nom = insert ...;` sans `returning` donne un `int` jamais nul, le nombre de lignes écrites : 1 pour un `insert ... values`, 0 si `on conflict do nothing` l'a écarté, 1 pour `on conflict (...) do update` (ligne créée ou mise à jour ; 0 quand le `where` qui suit le `set` est faux, la ligne restant telle quelle), le nombre de lignes pour un `insert ... select`. Refusé avec `in batches` (E0901). Avec `returning`, rien ne change.

### Gabarits

- **`{{else if c}}`.** Dans un `{{#if}}`, autant de fois qu'il faut, avant un `{{else}}` final facultatif. `{{#if a}}A{{else if b}}B{{else}}C{{/if}}` vaut `{{#if a}}A{{else}}{{#if b}}B{{else}}C{{/if}}{{/if}}`. Dans un `{{#each}}` : E0501. Tout autre mot après `else` : E0120. Une chaîne à plat n'est pas une imbrication (rapport n° 62, m8) : elle ne compte pas dans les 32 niveaux de blocs ; 64 branches `{{else if}}` ouvertes à la fois au plus (E0106, dont la correction propose une colonne `case when ... end` dans la vue).
- **Attribut booléen conditionnel.** Dans une balise ouvrante, `{{#if c}}attr{{/if}}` pose ou non un attribut booléen : `checked` (`<input>`), `selected` (`<option>`), `disabled` (`<input>`, `<select>`, `<textarea>`, `<button>`, `<option>`, `<optgroup>`, `<fieldset>`), `required` (`<input>`, `<select>`, `<textarea>`), `readonly` (`<input>`, `<textarea>`). Le bloc contient le nom de l'attribut seul : ni valeur, ni `{{else}}`, ni second attribut ; le même attribut n'est pas écrit deux fois. Toute autre forme dans une balise reste refusée (E0501), et la correction montre celle-ci. C'est la seule interpolation de structure admise dans une balise : l'ensemble des sorties possibles est fini et connu à la compilation, rien d'interpolé ne devient un nom d'attribut.
- **Valeur d'attribut.** Un `bool` interpolé rend `true` ou `false` : `aria-pressed="{{p.liked}}"`.
- **E0518, second champ d'un `<label>`.** La correction nomme le cas d'une case écrite deux fois dans `{{#if}}` et `{{else}}` et montre la forme à une balise.

### Classes de l'application (E0519)

Dans une application `[ui]`, une classe est admise si une feuille `static/*.css` de l'application la déclare **et** si la page qui l'emploie lie cette feuille. `lingot check` lit ces feuilles ; une classe ni Tailwind ni déclarée reçoit, dans `fix`, la classe déclarée voisine (faute de frappe) ou la ligne à écrire dans `static/app.css`. Une classe `ui-*` reste refusée, et une classe de l'application ne prend pas de préfixe (`md:chart`) : la variante s'écrit dans la feuille.

Règles précisées le 11 décembre 2026 (rapport n° 62, m5 à m7) :

- **Déclarer.** Une classe est déclarée par le sélecteur d'une règle qui porte au moins une déclaration (`propriété: valeur`), directement ou dans une règle qu'elle enferme ; une règle `@media`, `@layer` ou `@supports` autour ne change rien. Ne déclarent rien : une règle vide (`.ghost {}`), une déclaration mal formée (`.ghost { color }`), et une classe seulement citée (`:not(.ghost)`, `:has(.ghost)`, `[href$=.ghost]`, `@supports selector(.ghost)`, une chaîne).
- **Lier.** La feuille doit être liée (`<link rel="stylesheet" href="/static/app.css">`) par un gabarit de la page : le sien, sa mise en page ou une inclusion. Sinon E0519 : « class `chart` is declared by `static/other.css`, which page "/x" does not link », et la correction donne la ligne `<link>` et le gabarit où l'écrire.
- **Poids.** Les feuilles de l'application qu'une page lie comptent, avec la feuille de Lingot, dans `[ui] max_css_bytes` et `max_css_gzip_bytes` : au-delà, E0521 sur la page, avec le plafond à écrire. `lingot check` écrit « application stylesheets at most N B (M B gzip) on "/page" » (JSON : `app_css_bytes`, `app_css_gzip_bytes`, `app_css_page`), `lingot access` a une section `stylesheets` (JSON : entrées `"kind":"stylesheet"`).
- **Collision.** Une feuille qui redéfinit un utilitaire que Lingot produit (`.flex`) ou une classe de composant (`.ui-button`) reçoit une note de `lingot check` (JSON : `css_notes` ; outil MCP : `notes`), reprise par `lingot access`. Une note, pas un refus : la surcharge peut être voulue.
- **Limites.** Lingot ne lit pas les valeurs : une règle dont toutes les déclarations sont invalides pour le navigateur déclare quand même sa classe. Un `@import` n'est pas suivi. Sans `[ui]`, aucune de ces règles ne s'applique (les classes ne sont pas jugées) ; seul le poids est rapporté.

### `lingot check` : vue sans le prédicat des autres

Quand une vue lit une table sans le prédicat que les autres vues lui appliquent, `lingot check` l'écrit en une ligne après son résumé, sans refuser : `note: view `trends` reads `posts` without `can_see_post`, which 7 other views apply to it: ...`. En JSON : `"unguarded": [{"view", "table", "predicate", "applied_by", "tie"?}]` ; l'outil MCP `lingot_check` rend `notes`.

Calcul (revu le 11 décembre 2026, rapport n° 62, M4 et m9) :

- **Le prédicat d'une table** est celui que le plus de vues appellent, dans leur requête, sur des colonnes de cette table ; il en faut deux. La majorité stricte n'est plus exigée : deux vues gardées et trois qui ne le sont pas donnent trois notes.
- **Lectures.** Sont lues la requête de la vue, les conditions de ses jointures et ses sous-requêtes à toute profondeur (`exists (...)`, `(select count(*) ...)`, `array(select ...)`). Chaque lecture de la table doit être gardée : une vue gardée dont une sous-requête relit la table sans le prédicat est notée.
- **Garder.** Une lecture est gardée par le prédicat appelé avec les colonnes que les autres vues lui passent, par une égalité `t.col = session.user_id`, ou par un autre prédicat que deux vues au moins appliquent à la table ; deux alias de la table liés par `a.id = b.id` nomment la même ligne et partagent leur garde. Une vue à règle `operator` n'est jamais notée. Ne garde pas : le prédicat appelé avec un littéral ou une autre colonne à la place d'une colonne d'usage (la note écrit alors `can_see(author_id, private)`), un prédicat qu'aucune autre vue n'applique à la table, une garde niée ou sous un `or` dont l'autre branche ne garde rien.
- **Règle de la vue.** Une vue dont la règle appelle le prédicat sur ses paramètres (`policy one: can_see(:author_id, :private);`), et dont le `where` égale ces paramètres aux colonnes (`p.author_id = :author_id and p.private = :private`), est gardée. Ces appels ne font pas d'un prédicat celui de la table : des vues que chacune garde par sa règle ne font noter personne.
- **Appartenance écrite par une jointure** (28 décembre 2026, retours de Notes v0.2). Un prédicat dont le corps est `exists (select 1 from T x where ...)`, une table sans jointure, chaque condition une égalité d'une colonne de `x` à un paramètre (tous) ou à `session.user_id` (une au moins), comme `is_member(notebook_id)`, s'écrit aussi en ligne : `from members m join notes n on n.notebook_id = m.notebook_id where m.user_id = session.user_id` garde `n` comme `is_member(n.notebook_id)`. Les égalités valent de proche en proche (`b.id = n.notebook_id and m.notebook_id = n.notebook_id` garde `b` par `is_member(b.id)`) ; le côté gardé peut être joint par un `left join` (sa condition filtre ses lignes), jamais le côté `members`. Une autre table bornée au compte ne vaut pas appartenance (`profiles me join notes n on n.lang = me.lang` reste noté).
- **Règle qui garde la même ligne.** Une vue dont la règle appelle un prédicat sur le paramètre que son `where` égale à `t.id` (`policy note: can_read_note(:note_id);` et `n.id = :note_id`, directement ou de proche en proche) reçoit les gardes que le corps du prédicat donne à sa propre lecture de cette ligne (`notes n join members m ... where n.id = :note_id and m.user_id = session.user_id` : `is_member(n.notebook_id)` en ligne).
- **Correction exacte.** Quand la règle de la vue appelle déjà le prédicat sur un paramètre et qu'aucune égalité ne lie la table lue à ce paramètre (une note jointe par une colonne recopiée), la note donne l'égalité à écrire : « add `n.notebook_id = :notebook_id` to its `where` » (JSON : `"tie"`).
- **Déclarer.** Une vue qui lit tout à dessein le dit dans sa règle : `policy trends: public unguarded (posts);` (plusieurs tables : `unguarded (a, b)` ; après la règle, quelle qu'elle soit). La note se tait pour cette vue et ces tables ; `lingot access` l'écrit dans la règle de la vue et dans `review first` (« views reading a table without that predicate on purpose (`unguarded`) »). Refusé (E0305) : une table que la vue ne lit pas, une table nommée deux fois, la déclaration sur la règle d'une action (ses écritures s'exemptent par `unscoped`).
- **Ce que la note ne voit pas.** Elle compare des écritures, elle ne prouve rien : le corps du prédicat n'est lu que pour les deux formes ci-dessus (un prédicat toujours vrai appliqué par deux vues garde), une garde écrite en clair autre que l'égalité de session (`t.private = false`) n'est pas reconnue, les lectures d'une action (`let x = select`, `insert ... select`) et les `check` d'une vue ne sont pas regardés, ni une vue `generate_series`. Une table que moins de deux vues gardent n'a pas de prédicat à comparer. `lingot access` reste la revue : il liste ce que chaque règle laisse lire.

### `lingot try` : exécuter une action sans navigateur

```
lingot try <app> <action> [--as <email>] [nom=valeur ...]
```

- Parle au serveur `lingot dev` de l'application (port de `lingot.toml`) : `POST /_lingot/dev/try/<action>?as=<email>`, corps `nom=valeur` encodé comme un formulaire, en-têtes `X-Lingot-Try` et `X-Lingot-App` (le dossier de l'application, pour que le serveur d'une autre application qui tiendrait le même port refuse : `409 other_app`).
- L'action passe par le chemin d'un formulaire : paramètres lus comme des champs (absent ou vide : défaut ou `null`), règle d'accès jugée pour le compte nommé (anonyme sans `--as`), `check`, contraintes, transaction. Ce que l'essai écarte est la session (mot de passe, cookie, jeton CSRF), pas la règle.
- Réponse : `{"ok":true,"status":200,"returns":{...}}`, ou `{"ok":false,"status":n,"code":"...","why":"..."}` avec le statut que rendrait une route `expose`. Codes propres à l'essai : `unknown_action` (liste des actions), `unknown_param` et `invalid_param` (signature), `unknown_account`, `file_param` (un `file` exigé ou donné ; facultatif et absent, il vaut `null`), `operator_rule` (403 : l'action a la règle `operator`, l'essai joue un compte, jamais l'opérateur ; sa route `expose` ou `schedule` s'appelle avec l'en-tête et le jeton de `[operator]`), `other_app` (409). La commande sort avec 0 ou 1.
- **Bornes** (revues le 11 décembre 2026, rapport n° 62, G1 et M2). La route n'existe qu'en mode `dev` (404 sous `lingot serve`). Elle juge l'adresse de la **connexion**, jamais un en-tête : la connexion vient de la boucle locale, l'en-tête `Host` nomme la boucle locale (`localhost`, `127.0.0.1`, `[::1]`, avec ou sans port), la requête ne porte aucune trace de relais (`X-Forwarded-*`, `Forwarded`, `Via`, `X-Real-IP`) ni d'en-tête `Origin`, et porte `X-Lingot-Try`. Toute autre requête reçoit `404 no_route`, le même corps que sous `lingot serve`, avant toute lecture : ni les noms d'action ni l'existence d'un compte ne s'apprennent ainsi. `[server] proxies` n'y change rien. Les actions intégrées (`auth_login`...) n'y passent pas.
- **Jamais derrière un tunnel ni un relais.** Un tunnel (`ssh -R`, ngrok, cloudflared) ou un relais local se connecte depuis la boucle locale : seuls `Host` et les en-têtes de relais le trahissent, et un relais qui les réécrit rend la route à qui l'atteint, sans mot de passe. Un serveur `lingot dev` ne s'expose pas ; pour montrer une application, `lingot serve`.
- **Écoute.** `lingot serve` écoute toutes les adresses IPv4 ; depuis le 30 décembre 2026 (retour du site zockerfux), `--host=127.0.0.1` (ou `::1`, ou l'adresse d'une carte) le restreint, par exemple derrière un mandataire de la même machine, et la prise de main sans coupure garde cette adresse. Une option inconnue de `serve` est maintenant refusée (`bad_argument`) au lieu d'être ignorée. `lingot dev` n'écoute que `127.0.0.1`. `lingot dev <app> --host=0.0.0.0` (ou une autre adresse IPv4 de la machine) l'ouvre au réseau, par exemple pour un téléphone ; la route d'essai reste fermée aux connexions qui ne viennent pas de la machine. `GET /_lingot/dev/status` ne répond qu'à un `Host` écrit comme une adresse ou `localhost` (un nom étranger résolu vers la machine reçoit 404).
- **Chemins joués** (essais du 11 décembre 2026) : une action `in batches` va à son terme sous le compte joué, un `perform` part et sa suite `then` s'exécute, une fonction d'extension est appelée ; les champs sont lus par la fonction du formulaire (même verdict pour un champ inconnu, un texte vide, un octet nul dans un `text`, que les deux chemins admettent). Ce que le chemin d'un formulaire fait en plus et que l'essai écarte : jeton CSRF, `Origin`, envoi de fichier, `403 not_declared` d'un module client. E0524 (champ de référence) est jugé à la vérification, donc pour les deux.

### Essais déclarés : `lingot test` (issue #15, 29 décembre 2026)

Les essais d'une application s'écrivent en Lingot, dans n'importe quel `.lingot` de l'application (`tests.lingot` par convention). Avant ce jour, la liste « Hors v0 » les excluait : un agent vérifiait son application par `curl` ou des scripts écrits dans un autre langage, qu'il relançait à la main et qui ne se vérifiaient pas contre la source.

```
test "<nom>" [seed "<dossier>"] as
begin
  <étape> [expect <attente> ...]...;
  ...
end;
```

- **Étapes.** `as '<email>'` fait jouer les étapes suivantes à ce compte, créé avant la première étape (il n'a pas de mot de passe utilisable). `as anonymous` les fait jouer sans compte, `as operator` par l'opérateur. Au départ, l'essai joue sans compte.
  - `at '<timestamp>'` fige l'horloge de l'application à cet instant, jusqu'au `at` suivant (section « L'horloge » : `now()`, `today()`, les défauts de colonne ; pas les sessions). Au départ, l'horloge est réelle.
  - `[let x =] do <action>(<nom> => <valeur>, ...)` exécute l'action par le chemin de `lingot try` : paramètres lus comme des champs, règle, `check`, contraintes, transaction. La valeur liée est l'objet de son `return`.
  - `[let x =] see <vue>(...)` lit la vue sous sa règle et ses `check`, première page seulement. La valeur liée est sa première ligne (`null` s'il n'y en a pas).
  - `get "<chemin>"` envoie la requête au serveur de l'essai, sur un port de la boucle locale, avec la session du compte courant. Les redirections ne sont pas suivies : le statut d'une redirection est rendu, et son `Location` sert de texte. `{x.champ}` dans le chemin est remplacé par la valeur, encodée.
- **Valeurs.** Une valeur est un littéral (`'texte'`, `3`, `-2`, `12.50`, `true`, `false`, `null`) ou `:x.champ` (`:x.a.b` pour une clé d'objet imbriqué). `null` laisse le paramètre absent, comme un champ non envoyé.
- **Attentes.** `expect` porte une ou plusieurs attentes jusqu'au `;`, et peut se répéter :
  - `ok` ; un statut (`404`) ; un code de refus (`'invalid_title'`, `'not_found'`) ;
  - `rows n` (`see`) ;
  - `(champ = valeur, ...)` : `return` d'un `do`, première ligne d'un `see` ;
  - `contains 'texte'`, `lacks 'texte'` (`get`) : le texte, tel quel ou échappé comme le fait un gabarit.

  Sans attente de statut ni de code, l'étape doit réussir (200). Deux nombres sont égaux s'ils valent la même chose (`12.5` et `12.50`).
- **Vérification.** `lingot check` juge chaque essai avec la source, sous le code E1001 :
  - l'action est déclarée et n'est pas intégrée ; la vue existe ;
  - chaque argument nomme un paramètre, une fois, avec un littéral de son type, et chaque paramètre obligatoire est donné ;
  - `:x.champ` est lié plus haut, et le champ est rendu par l'action ou la vue ;
  - l'attente convient à l'étape, le chemin commence par `/` ;
  - le nom de l'essai est unique, l'essai a au moins une étape `do`, `see` ou `get` ;
  - le dossier de `seed` reste dans l'application ;
  - l'instant d'un `at` est un `timestamp` RFC 3339 avec son décalage.

  Une action qui exige un `file` ne s'essaie pas : l'essai n'envoie pas de fichier. Le résumé de `lingot check` compte les essais.
- **Exécution.** `lingot test <app> [<nom>] [--json]` vérifie l'application, puis joue chaque essai dont le nom contient `<nom>`, l'un après l'autre. Chaque essai a sa base neuve dans un dossier temporaire, effacé ensuite ; `seed` y importe d'abord les CSV du dossier, au format de `lingot import`.
  - La première étape en échec arrête l'essai. Elle est rapportée par sa position, l'étape (`do create_note`, `get /notes/3`), l'attendu et le reçu. Pour un refus, le reçu donne le statut, le code et la raison ; pour une page, le début de son texte visible.
  - `--json` rend `{"passed":n,"failed":m,"tests":[{"name","file","line","ms","ok","failure":{"line","column","step","expected","got"}}]}`.
  - Code de sortie : 0 si tout passe, 1 sinon, 1 aussi si aucun essai n'est déclaré ou si aucun nom ne contient `<nom>`.
- **Hors essai** (pour l'instant) : un fichier envoyé, les lots suivants d'un `in batches` (le premier lot s'exécute dans l'action), les `schedule` (retirés du programme de l'essai, pour qu'un essai rende toujours le même résultat).
- **Ce que le serveur en fait.** Rien : un `test` ne change ni les routes, ni le schéma, ni le rapport d'accès.

### Mode `dev` et import

- `GET /_lingot/dev/status` rend aussi `pending` : vrai tant que les sources sur le disque diffèrent de celles du dernier chargement, réussi ou refusé. La comparaison porte sur une empreinte de chaque fichier (chemin, date, taille) : un fichier remplacé par un plus ancien (`cp -p`, `git checkout`) est vu (rapport n° 62, m10). Le serveur regarde toutes les 300 ms : un agent qui lit l'état juste après avoir écrit voyait `reloads` inchangé et concluait que rien n'était pris en compte. Attendre `"pending": false`.
- `lingot import` lancé pendant qu'un serveur s'arrête (verrou tenu, socket muette) attend la fin de ce serveur, 12 s au plus, au lieu de refuser `data_file_in_use`. Un serveur qui sert fait toujours refuser aussitôt. Le message d'attente ne suppose plus un serveur : le verrou peut être tenu par une autre commande (`lingot import`), il le dit (rapport n° 62, m11).

## Banc n° 3 : ajouts (12 décembre 2026)

Un troisième agent a écrit une application de cabinet à trois rôles avec la seule documentation MCP. Ce qui suit lève ses frictions ; la décision du même jour dans `docs/08-decisions.md` dit pourquoi, ce qui a été écarté, et les essais changés à dessein.

### Rôle global prouvé (E0305, forme G)

```sql
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate can_manage(case_id id) as
  exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id) or is_admin();

policy rename_case: can_manage(:case_id);   -- plus de `unscoped (cases)`
```

Une règle, ou une branche d'`or` d'une règle, qui exige un **rôle global prouvé** couvre toutes les écritures de l'action (`update`, `delete`, dépôt par `insert` ou `set` dans une ligne gardée, clé d'un `on conflict`), pour tout domaine. Les autres branches de l'`or` suivent la règle de toujours : chacune rattache la ligne au compte. L'`or` est aussi lu à l'intérieur d'un `exists` (`exists (select 1 from parts p where p.id = :part_id and can_manage(p.case_id))`), jusqu'à quatre niveaux.

Un test de rôle est **global** quand son `exists` lit une ligne attachée au seul compte (`colonne de compte = session.user_id`, sans autre lien à un paramètre ni à une ligne), sans groupement, agrégat, `limit` ni suite, et compare la colonne de rôle à des valeurs littérales (`=`, `in`). Il est **prouvé** quand les quatre conditions tiennent :

1. la table du rôle a une seule colonne `references auth_user(id)`, et une contrainte `unique` sur cette colonne seule : une ligne par compte ;
2. l'ensemble des valeurs exigées est fini et ne contient pas le défaut de la colonne ;
3. chaque écriture de la colonne de rôle qui peut y mettre une de ces valeurs (`insert`, `update`, `set` d'un `on conflict`) est faite par une action dont la règle exige elle-même un rôle global compris dans cet ensemble ; une valeur bornée par un `check :role in (...)` hors de l'ensemble ne compte pas ;
4. chaque `update` de la colonne de compte de cette table est fait sous la même exigence.

Rien n'en dispense : ni `unscoped`, ni une ligne fondatrice, ni une action lancée par `then` ou `schedule`. Sont hors du compte, parce qu'ils ne sont pas un utilisateur : une action `operator` et `lingot import`, d'où viennent les premiers titulaires.

Restent à déclarer, rôle prouvé ou non : `auth_set_password` et `auth_revoke_tokens` sur un autre compte (`unscoped (auth_user)` : seule l'identité désigne un compte), une ligne trouvée par un jeton (`public` ; depuis le 13 décembre 2026 la forme prouvée (T) la couvre, voir « Jeton prouvé »), et l'action qui donne le rôle (`policy set_role: is_admin() unscoped (profiles);`, règle « rôle donné » du 7 décembre, inchangée).

`lingot access` écrit, après les tables d'autorité : `global role proven: profiles.role = 'admin' (...); whoever holds it writes any row (another holder's included) that these actions name: rename_case, ...`. Le rapport JSON porte une entrée par rôle prouvé (13 décembre 2026, ci-dessous).

### Une erreur par cause

- Un rôle global **non prouvé** sur lequel comptent plusieurs écritures donne **une** E0305, à la position de la première : elle nomme le rôle, l'action qui le laisse prendre (ou la condition qui manque), la correction, puis la liste des actions (« Not covered: ... » ; une entrée par action depuis le 13 décembre 2026).
- Les refus d'un même rôle testé (règle du 7 décembre) qui partagent leur correction sont une erreur : « One cause, one correction: it also refuses the policy of ... ».
- Le `fix` d'E0305 finit par `lingot://erreurs/E0305` au lieu d'énumérer toutes les formes.

### Dérogation inutile : dite mot pour mot

- Une dérogation de précaution reste une erreur E0305, et son `fix` donne la ligne à écrire : ``write `policy a: <règle> [unscoped (ce qui reste)];` ``.
- Une dérogation qu'un rôle global prouvé a rendue inutile est une **note** de `lingot check`, avec la même ligne à écrire. Ce n'est pas une erreur : une application qui compilait avant la preuve compile toujours.

### `random_code(n)`

`let code = random_code(6);` rend un `text` de `n` chiffres décimaux, zéros de tête gardés. `n` est un entier littéral de 4 à 12 (E0204 sinon). Même générateur que `random_token()`, chaque chiffre uniforme. Mêmes règles : seulement comme valeur entière d'un `let` d'action (E0217 ailleurs), jamais dans une table d'historique.

### Compter un échec

Un `check` refusé défait toute l'action. Compter les essais d'un code ne demande pas de construction nouvelle : l'action ne refuse pas. Elle lit si le code est bon (`let good = select count(*) ...`, 0 ou 1), écrit le compteur sous `and :good = 0`, agit sous `and :good = 1`, et rend le résultat (`return case when :good = 1 then '/a' else '/b' end as redirect;`). Recette MCP `code`.

### `date_trunc`

`date_trunc('week' | 'month' | 'year', x)` : le lundi de la semaine, le premier jour du mois ou de l'année de `x`. `x` est une `date` ou un `timestamp` (son jour à l'heure de l'application) ; le résultat est une `date`. L'unité est un littéral (E0204 sinon). Il n'y a pas d'intervalle d'un mois : le premier jour du mois suivant s'écrit `date_trunc('month', date_trunc('month', :d) + 31)`. Une borne ainsi écrite est une borne d'index comme `today()`.

Une expression nommée locale à une vue (`let` de vue) n'est pas ajoutée : elle toucherait l'analyse de toute vue pour épargner une répétition.

### `download ... from a(...) or b(...)`

```sql
download "/exports/cases.csv" () from all_cases() or my_cases() as csv;
```

Comme `load ... or` : deux à quatre vues, chacune avec ses arguments ; la première dont la règle admet l'appelant répond, sinon le dernier refus. Toutes sont de la même sorte (fichier, `as image`, `as csv`, `through`), et chacune est vérifiée comme un `download` seul.

### Corrections proposées

- E0404, sous-requête d'agrégat liée à une valeur de `generate_series` par une inégalité : le `fix` nomme la jointure groupée, `from generate_series(...) g left join t x on x.owner = session.user_id and ... group by g.value` avec `count(x.id)`.
- E0120, `{{links x}}` sans `tag=` ni `mention=` : le `fix` dit comment rendre un texte de plusieurs lignes, `<p class="whitespace-pre-line">{{x}}</p>`.
- E0517, `aria-current` sous condition dans `<ol ui="steps">` : quand une valeur décide de l'étape sur une seule adresse, une liste entière par étape, chacune dans sa branche `{{#if}}`. Il n'y a pas d'attribut conditionnel non booléen.

### Onglets dans une rangée `flex`

`<nav ui="tabs">` et `<div ui="tabs">` enfants d'une rangée `flex` gardent leur largeur. La barre de liens n'est plus un conteneur de taille ; la forme à panneaux prend la place restante.

## Contre-essai n° 66 : ajouts (13 décembre 2026)

Le testeur a contre-essayé le banc n° 3. La preuve du rôle global tient ; ce qui suit dit ce qu'elle ne fait pas, et corrige sept points. Décision du même jour dans `docs/08-decisions.md`.

### Un rôle global ne cloisonne pas ses porteurs

`policy x: is_staff();` couvre toute écriture de l'action pour quiconque tient le rôle : un membre du personnel écrit donc la ligne d'un autre, et peut se l'attribuer (`update cases set staff_id = session.user_id where id = :id`). C'est la règle, et elle est maintenant dite trois fois.

**La ligne de `lingot check`.** Après `ok: ...`, une ligne nomme les rôles prouvés et le nombre d'actions que chacun couvre :

```
global roles proven: profiles.role = 'admin' (5 actions), profiles.role in ('staff', 'admin') (2 actions) (a holder writes any row these actions name; `lingot access` lists them)
```

`lingot check --json` et l'outil MCP `lingot_check` portent `"global_roles":[{"role":"...","actions":5}]`. `lingot access --json` porte une entrée par rôle : `{"name":"profiles.role = 'admin'","kind":"global_role","proven":true,"actions":["rename_case", ...]}`.

**La note.** Une note par action, quand les quatre conditions tiennent :

1. un `update`, un `delete` ou une mise à jour sur conflit de l'action n'est couvert **que** par le rôle global : sans lui, la règle ne rattacherait pas la ligne au compte (`can_manage(:id) or is_admin()` rattache par sa première branche : pas de note pour le référent, et la note ne regarde que le rôle de la seconde) ;
2. la table écrite a une colonne de compte par laquelle l'application dit ailleurs « cette ligne est à l'utilisateur » : `c.staff_id = session.user_id` dans l'`exists` d'une règle (vue ou action), ou au `where` d'un `update` ou d'un `delete` ;
3. cette colonne désigne des **pairs** : une action dont la règle exige un rôle global compris dans celui de l'action y écrit `session.user_id` (le personnel ouvre ses dossiers), ou une vue réservée à un tel rôle y lit « ses lignes » (`where c.staff_id = session.user_id` sous `policy my_cases: is_staff();`), ou l'écriture jugée y met elle-même `session.user_id` (elle prend la ligne) ;
4. le `where` ne porte pas `colonne is null` : prendre une ligne qui n'est à personne ne la prend à personne.

Un rôle plus étroit que celui des porteurs inscrits n'en fait pas des pairs : l'administrateur (`role = 'admin'`) qui écrit le dossier d'un membre du personnel (`role in ('staff', 'admin')`) est au-dessus, pas à côté. Ni `demo/reservations`, ni la recette `roles` ne reçoivent de note.

La note donne les deux sorties : cloisonner, `policy x: exists (select 1 from cases x where x.id = :id and x.staff_id = session.user_id);` (avec `or <rôle supérieur>` pour un administrateur) ; ou dire que c'est voulu, `policy x: is_staff() unscoped (cases);`. La dérogation n'est alors pas « inutile » (pas de note), et l'action est rangée sous « à relire d'abord » par `lingot access`.

**`unscoped` sous un rôle prouvé.** Une écriture faite sous `unscoped (M)` écartait toujours la colonne des colonnes de confiance. Exception : quand la règle exige d'un bout à l'autre un rôle global prouvé, le rôle contrôle déjà la ligne ; la valeur écrite est jugée comme sans dérogation (`session.user_id` et `null` restent sûrs dans un `update`). Sans cela, faire taire la note aurait refusé les règles du référent.

### Une erreur par cause, suite

- Un rôle écrit par un paramètre sous `authenticated` donnait trois E0305 (l'écriture, la règle qui éprouve le rôle, l'écriture que ce rôle aurait couverte). Il en reste une : la règle refusée, avec la correction (`policy set_role: is_admin();`).
- Une écriture de rôle ne retire sa preuve qu'aux épreuves que passe une valeur qu'elle peut mettre : `set role = case when :up then 'staff' else 'client' end` sous `authenticated` refuse `is_staff()`, pas `is_admin()`.
- La liste d'un rôle non prouvé a une entrée par action, rangée par fichier : `Not covered: actions.lingot: `rename` (12), `wipe` (30)`.
- E0224 nomme le tirage en cause : `random_code(6)` ou `random_token()`.

### `timestamp` comparé à une `date`

Un `timestamp` se compare à une `date` par `>=` et par `<` (dans l'autre sens : `date <= timestamp`, `date > timestamp`). La date vaut minuit de ce jour à l'heure de l'application, comme dans `date + interval`. Ce sont les deux seuls sens où « l'instant de minuit » et « le jour » disent la même chose.

```sql
where n.at >= date_trunc('month', :m) and n.at < date_trunc('month', date_trunc('month', :m) + 31)   -- le mois
where n.at >= :d and n.at < :d + 1                                                                   -- le jour
```

`>`, `<=`, `=`, `<>` et `between` restent refusés (E0205) : « après ce jour » ou « jusqu'à ce jour » se lirait de deux façons. La correction donne les deux formes, et `date(x)` pour comparer des jours. La borne est une borne d'index ; `+ interval '0 seconds'` n'est plus nécessaire et reste admis.

### `download ... or` : colonnes différentes

Deux vues jointes par `or` dans un `download ... as csv` ou `through` dont les colonnes diffèrent (noms ou ordre) donnent une **note** de `lingot check` : le fichier change de forme selon l'appelant. Ce n'est pas une erreur : une colonne de plus pour l'administrateur peut être voulue.

### Recettes

- `code` : un seul code vivant par compte (`unique (owner)`), pas de nouveau code avant dix minutes (409), compteur gardé dans la fenêtre : cinq essais par compte et par dix minutes. `on delete set null` vers la ligne confirmée, pour que sa suppression n'efface pas le compteur.
- `roles` : `invite` ne rend un jeton que si le dossier attend un client (409 sinon), et le jeton vaut sept jours.

## Décisions du 13 décembre 2026 : `text` relevable, jeton prouvé

### `max_bytes` : la limite d'une colonne `text`

Une colonne `text` garde 1 048 576 octets (1 Mio). Le schéma relève cette limite, colonne par colonne :

```sql
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null max_bytes 4194304
);
```

- `max_bytes <entier>` est une contrainte de colonne, à toute place parmi les autres (`not null`, `default`, `references`). Elle ne se pose que sur un `text`, une seule fois, et vaut de 65 537 à 16 777 216 (16 Mio, le plafond). Hors de là : E0209, avec la sortie (un nombre plus petit n'est pas une validation : `check length(:body) <= 2000 else 'too_long';` ; plus grand : une colonne `file`). Sous 1 048 576 (rapport n° 67), elle sert aussi : une colonne sans `max_bytes` garde 1 Mio (import, fonction d'extension), mais une requête ne lui apporte que 65 536 octets ; `body text max_bytes 262144` dit ce que la colonne garde **et** ouvre le corps de l'action qui la remplit.
- Une écriture au-dessus de la limite est refusée, code `too_costly`. La ligne écrite dans la sortie d'erreur nomme la colonne, la taille, la limite, la déclaration qui la relève, son plafond et la voie `file`. En mode `dev` (rapport n° 67), cette phrase suit le code dans l'en-tête `X-Lingot-Error` de la réponse (API, formulaire) et dans le `why` de `lingot try` ; servie, l'application ne rend que le code.
- **Le corps d'une requête suit.** Un corps sans fichier reste borné à 65 536 octets, sauf pour une action dont un paramètre `text` déclaré est écrit dans une colonne qui porte `max_bytes`, tel quel ou pris dans le calcul de la valeur (`values (:body)`, `set body = trim(:body)`, `do update set body = :body`) : sa borne est 65 536 + trois fois la limite de la colonne (le codage d'un formulaire triple au pire). Un paramètre passé par un `let` compte de même (`let b = trim(:body);` puis `values (:b)`), pour au plus 65 536 octets, ce qu'un `let` tient (retours de Notes v0.3, 29 décembre 2026 : 20 000 « é » d'un formulaire répondaient 413). Elle vaut pour le formulaire, le corps `multipart` et l'API JSON. Seul un corps qui dépasse 65 536 octets, reçu ou annoncé, est compté dans la mémoire des envois (`[uploads]`) et soumis au débit minimal d'un envoi : il prend l'une des deux places d'envoi de son compte (ou de son client sans session), et la troisième simultanée reçoit **503 `busy`** avec `Retry-After: 5`. Un corps plus petit vers la même action est lu comme toute requête, sans place (issue #11, 24 décembre 2026 : avant, vingt créations simultanées de quelques octets d'un même compte donnaient dix-huit `busy`) ; refusé, la réponse 413 dit la borne et la déclaration (page d'erreur, ou en-tête `x-lingot-error` d'une réponse d'API). Si cette borne dépasse `[uploads] max_request_bytes`, `lingot check` refuse (E0130) et donne la valeur à écrire : une valeur que la colonne admet n'est jamais refusée en chemin sans que la clé soit nommée.
- Un texte **calculé** (`trim(:body)`, `||`, `upper`, `lpad`) s'arrête à 65 536 octets (`overflow`) dans une vue. Dans une action, il suit la plus grande limite de colonne `text` de l'application, jamais moins que 1 Mio (la limite par défaut d'une colonne) : un `let`, un `check` ou une comparaison (`where body <> trim(:body)`) passent sur tout texte qu'une colonne admet (règle du 26 décembre 2026 ; avant, seul le calcul écrit dans la colonne suivait sa limite, rapport n° 67). La colonne écrite refuse ensuite ce qui la dépasse (`too_costly`). Le refus nomme la borne et les sorties (journal du serveur ; réponse en mode `dev`). La mémoire reste bornée : chaque nœud de l'expression tient au plus la limite de la colonne, et une seule écriture s'exécute à la fois.
- **Ce n'est pas une migration.** La limite est une règle d'écriture : elle n'entre ni dans le modèle ni dans l'empreinte du schéma. La relever vaut aussitôt. La baisser ne touche aucune ligne : les valeurs plus longues restent, se lisent entières, et la ligne qui les porte s'écrit encore tant que cette valeur ne change pas ; une valeur nouvelle tient dans la limite du jour. `lingot import` refuse en entier un dossier dont une valeur dépasse la limite de sa colonne, et nomme le fichier, la ligne, la colonne et `max_bytes`. `lingot export`, `backup` et `restore` ne connaissent pas la limite.
- **Index.** Une colonne relevée au-dessus de 1 Mio qui entre dans un index (`unique (body)`, ou un `order by` ou un `where` dont un index est déduit) reçoit une note de `lingot check` : la valeur entière entre dans chaque clé (mesuré à 16 Mio : 0,8 s de fil d'écriture au lieu de 0,25 s, et la valeur rangée deux fois).
- **Place sur disque.** redb alloue une valeur par puissances de deux : une ligne occupe la puissance de deux au-dessus de sa taille, plus 10 % (16 Mio pile : 35 Mio ; 16 Mio moins 4 Kio : 17,6 Mio). Une ligne réécrite laisse sa version d'avant en pages libres, réemployées mais jamais rendues : `lingot compact <app>`, serveur arrêté, les rend au système.
- `lingot access` liste les colonnes qui portent `max_bytes` (`column limits`, et en JSON une entrée `{"name": "notes.body max_bytes", "kind": "setting", "value": ..., "default": 1048576}`).
- **Coût.** Une ligne se lit et s'écrit entière : une vue qui parcourt des lignes paie leur taille même sans sélectionner la colonne, et modifier une autre colonne réécrit la valeur. Mesures : `docs/08-decisions.md`, même date.

### Jeton prouvé : forme (T) d'E0305

Une écriture (`update`, `delete`) dont le `where` désigne sa ligne par un jeton est couverte sans `unscoped`, sous toute règle, `public` comprise :

```sql
action join_case(token text, email text, password text) as
begin
  let uid = auth_signup(:email, :password);
  let n = update cases set client_id = :uid, invite = null, invite_until = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_token' status 404;
end;
policy join_case: public;
```

La preuve tient à huit conditions, toutes exigées ; celle qui manque est nommée par E0305, avec sa correction.

1. **Désignation.** `K = :p` au premier niveau du `where`, sur la ligne écrite ; `:p` est un paramètre `text` déclaré de l'action.
2. **Une valeur, une ligne.** `K` est une colonne `text` d'une table de l'application, sans défaut ni `references`, `unique (K)` à elle seule. La table n'a pas d'historique (E0224).
3. **Source.** Toute écriture de `K` y met `null`, ou la variable d'un `let t = random_token();` de la même action. Ni paramètre, ni `random_code`, ni calcul, ni autre colonne, ni `insert ... select`, ni `on conflict ... do update`. Une action `operator` appelée par son seul jeton n'est pas jugée.
4. **Émission contrôlée.** L'action qui pose le jeton par `update` contrôle la ligne par une forme ordinaire (ou un rôle global prouvé), jamais par une colonne de compte libre ; elle n'est pas lancée par le code (`schedule`, `then`), n'écrit pas `in batches`. Un `unscoped` sur cette table ne la disqualifie que si rien d'autre ne couvre l'émission (rapport n° 67 : la ligne de silence de la note « pair »).
5. **Pas de copie.** La variable du jeton ne sert qu'à remplir `K`, dans `return` et en argument de `perform` ; l'effet ne la passe pas à sa suite (`then`, `else`).
6. **Jamais lue.** Aucune vue, règle ni action ne lit `K` : ni projection, ni tri, ni borne, ni préfixe, ni `matches`, ni `returning`, ni comparaison à une autre colonne. Deux lectures sont admises : `K = :param` (un paramètre déclaré) et `K is [not] null`.
7. **Usage unique.** L'écriture couverte efface le jeton dans la même instruction (`K = null` dans son `set`, ou `delete`), sans `in batches`. Aucune action ne nomme une ligne par `K = :p` sous `unscoped` sans le consommer : le même lien y resservirait, et la preuve tombe pour toute la colonne (rapport n° 67).
8. **Échéance.** Le `where` porte au premier niveau `E > now()` (ou `>=` ; `E >= today()` pour une `date`), `E` étant une colonne de la même ligne ; chaque émission écrit `E` dans l'instruction qui pose le jeton.

`lingot access` nomme l'écriture : `token proven: cases.invite (random_token(), never read, single use, until cases.invite_until; issued by invite); ...: join_case`, et en JSON `{"name": ..., "kind": "token", "proven": true, "actions": [...]}`. Une action couverte n'est pas rangée sous « à relire d'abord », et les colonnes qu'elle écrit restent des preuves (jugées par leur valeur, comme sous toute forme d'E0305). Une dérogation `unscoped` écrite avant cette forme reste valable ; `lingot check` note qu'elle ne sert plus.

La ligne trouvée par le jeton dans un `let` puis écrite par son `id` n'est pas couverte : entre les deux instructions rien ne lie l'écriture au jeton. E0305 propose alors la forme ci-dessus. `auth_set_password` d'un compte trouvé par un jeton reste une dérogation (`unscoped (auth_user)`).

## Rapport n° 67 (13 décembre 2026) : colonne libre, note « pair », bornes nommées

### Colonne de compte libre

La forme (A) d'E0305 (`<colonne de compte> = session.user_id` sur la ligne écrite) vaut même quand la colonne n'est pas de confiance : le compte y a été désigné par qui contrôlait la ligne. Une exception : la colonne est **libre** quand un `update` ou un `on conflict ... do update` y met un compte (autre que `null`) dans une action qui déclare `unscoped` sur la table, sans qu'une forme ordinaire ni un rôle global prouvé ne couvre cette écriture. Quiconque appelle cette action s'inscrit sur la ligne de son choix.

Une colonne libre ne couvre plus :

- un `update` (ou `do update`) qui écrit une colonne identifiante de la ligne (`references ...`, colonne de compte), sauf à vider la colonne libre elle-même (`set client_id = null where client_id = session.user_id`) ;
- l'émission d'un jeton (condition 4 de la forme (T)).

Elle couvre toujours ce que la dérogation a déclaré : modifier une autre colonne, supprimer la ligne. L'erreur est E0305 sur l'action qui s'appuie sur la colonne ; elle nomme l'action `unscoped` qui la rend libre, et la correction vise celle-ci (un rôle global prouvé, un jeton prouvé, ou une règle qui contrôle la ligne).

### Note « pair »

- La note ne vise pas une règle « le propriétaire, `or` un rôle au-dessus » (`can_manage(:id)`, soit le référent `or is_admin()`), quand la colonne désigne aussi des comptes d'un rôle plus large que celui de la branche : c'est la forme qu'elle conseille.
- La ligne de silence qu'elle propose (`policy a: <règle> unscoped (T);`) compile telle quelle : une dérogation sur une écriture qu'une forme ordinaire couvre déjà n'est qu'une déclaration. Ce que l'action écrit reste jugé par sa valeur, et un jeton qu'elle émet reste prouvé.
- Table fille : la note vaut aussi pour une ligne rattachée par `references` (un saut) à une ligne dont la colonne de compte désigne des pairs (`notes.case_id` vers `cases.staff_id`), avec la règle à écrire (`exists (select 1 from notes y join cases x on x.id = y.case_id where y.id = :id and x.staff_id = session.user_id)`). Une chaîne de deux références ou plus n'est pas suivie.

### Preuve d'un rôle global

`lingot access` écrit `no action lets a user reach it without holding it` seulement quand c'est vrai. Si une action fixe le mot de passe d'un compte qu'elle ne contrôle pas (`auth_set_password` sous `unscoped (auth_user)`) sans exiger ce rôle, la ligne la nomme : ``no action writes it without holding it, BUT `pw` sets the password of any account under `unscoped (auth_user)`: whoever may call it signs in as a holder`` ; en JSON, `"reached_by_password": ["pw"]` ; la ligne `global roles proven` de `lingot check` le dit aussi. La preuve n'est pas retirée : une réinitialisation de mot de passe par lien est une action de ce genre, et toute application à rôles en a une.

### `lingot compact` et `lingot ext build`

- `lingot compact <app>`, serveur arrêté : compacte le fichier de données et rend les pages libres au système ; affiche la taille avant et après.
- `lingot ext build` refuse, avant `cargo`, un module dont le bloc `export!` déclare une fonction ou un paramètre nommé par un mot réservé de Rust (`gen`, `type`, `match`...), et dit de le renommer.

## Rapport n° 68 (14 décembre 2026) : référence libre, part des lectures à appels

### Référence libre

La règle du rapport n° 67 vaut pour toute colonne identifiante, pas seulement pour une colonne de compte. Une colonne `references T(id)` est **libre** quand un `update` ou un `on conflict ... do update` y met une valeur autre que `null` dans une action qui déclare `unscoped` sur sa table, sans qu'une forme ordinaire ni un rôle global prouvé ne couvre la ligne écrite. Contrôler la valeur ne suffit pas (`check my_client(:client)`) : quiconque appelle l'action range la ligne de son choix sous une ligne à lui.

Une référence libre ne prouve rien, où qu'elle soit et par quelque chaîne qu'on y arrive :

- elle ne relie plus la ligne écrite à l'utilisateur dans une forme (B) (`where id = :p and my_client(client_ref)`), ni dans une règle (`exists (... join clients k on k.id = c.client_ref ...)`), ni au milieu d'une chaîne de références, ni à travers une table de membres remplie depuis elle ;
- comparée à un paramètre contrôlé, elle ne couvre rien (forme (C)) ;
- elle ne couvre ni l'écriture d'une autre colonne, ni la suppression, ni l'émission d'un jeton ; un `do update` sur elle ne vaut pas la forme (E).

Une colonne de compte libre garde la règle du rapport n° 67 (elle couvre ce que la dérogation a déclaré), à une précision près : comparée à un paramètre (`where staff_id = :me` sous `:me = session.user_id`), elle ne couvre plus rien non plus.

Conséquence pour le conteneur gardé (rapport n° 37) : le déplacement ouvert d'une ligne, `policy move_any: authenticated unscoped (entries, lists);`, n'est admis que si aucune action ne relie une ligne de `entries` à l'utilisateur par la colonne déplacée ; sinon la correction dit de contrôler la ligne et la valeur.

Restent admis : la référence que seul un `insert` écrit ; celle qu'un `update` déplace quand la règle contrôle la ligne (`policy attach: manages(:case_id) and my_client(:client)`) ; la remise à `null`. L'erreur est E0305 sur l'action qui s'appuie sur la colonne ; elle nomme l'action `unscoped` et sa dérogation, et la correction vise celle-ci : faire contrôler la ligne par sa règle et retirer la table de `unscoped`, ou ne laisser qu'un `insert` écrire la colonne.

### Lectures de vues qui appellent un module

- **Part des fils.** Ces lectures ne tiennent à la fois que `[extensions] view_share_percent` des fils du serveur (50 % par défaut, un fil au moins). Une lecture prend sa place à son premier appel ; sans place, elle attend, son fil rendu au serveur. Après 1 s d'attente, ou si 32 lectures par place attendent déjà : `extension_busy` (429), sans carburant compté, avec `Retry-After` (le temps de servir la file, 1 s au moins). Les pages sans appel et les actions gardent les autres fils. L'opérateur et les exports CSV (qui ont leurs propres places) n'y passent pas.
- **Compte par adresse.** Les lectures des comptes d'une même adresse (un bloc /48 en IPv6) dépensent aussi un compte commun de `address_budgets_per_minute` × `fuel` unités par minute (120 budgets par défaut, jamais moins que `budgets_per_minute`). Épuisé : `extension_rate_limited` pour tout compte de cette adresse, y compris un compte neuf. Les visiteurs sans compte de l'adresse gardent le leur. Les actions ne dépensent pas ce compte.
- **`Retry-After`** dit le délai réel : ce qui reste de la minute pour `extension_rate_limited` (de 1 à 60), le temps de la file pour `extension_busy`.
- **`too_costly`** nomme la borne épuisée : quand la mémoire du module ne grandit plus faute de carburant, c'est `view_fuel` (ou `fuel`), pas `memory_bytes`.
- **Sélecteur `reference`.** Le libellé de sa vue peut être l'appel d'une fonction `text` (`select l.id, week_label(...) as label`) ; une ligne dont l'appel rend `null` n'est pas listée.
- **Mise en page.** Une mise en page qui charge une vue à appels (`layout "base.html" load h = v();`) fait dépenser le compte à chaque page : l'appelant épuisé reçoit 429 sur toutes. Y charger une vue sans appel, ou ranger la valeur dans une colonne.
- **`sort (...)`** : E0410 ne propose pas l'alias d'un appel. Une fonction nommée comme un agrégat (`count`) : E0207, seule.
- **Supervision.** Une requête qui a dépensé du carburant en lectures porte `ext_fuel=<unités>` au journal (`lingot logs`, texte et JSON). `lingot monitor` montre le carburant dépensé depuis le démarrage, les lectures en cours et en attente, les places, les refus `extension_busy` (bloc `extensions` en JSON).
- **`lingot check`** annonce la part et le compte par adresse dès qu'une vue appelle.

### Commandes

- `lingot compact <app>` sans fichier de données : `error[no_data_file]`, code 1, rien n'est créé.
- `lingot ext build` lit le bloc `export!` sans ses commentaires, et refuse aussi une fonction nommée `memory` ou `lingot_alloc` (noms que tout module exporte déjà).
- Un export CSV en flux laisse une ligne de journal, à la fin du flux : coupé, elle porte la méthode, le statut envoyé (200) et le code de la coupure.

## Banc n° 4 : ajouts (14 décembre 2026)

Décision : `docs/08-decisions.md`, « Banc n° 4 ».

### Débit déclaré : `limit` dans une règle

```
policy <vue ou action>: <règle> [limit <n> [failures] per interval '<durée>' [by account]]
                        [unscoped (...)] [unguarded (...)];
```

- `n` de 1 à 100 000 ; la durée d'une seconde à un jour ; la fenêtre est glissante et exacte (chaque appel compté garde son instant). (Révisé le 15 décembre 2026 : section « Rapport n° 70 ».)
- Le compte est tenu **par adresse cliente** : l'adresse IPv4, le /64 et le /48 en IPv6 (les deux doivent avoir de la place), l'adresse transmise par le mandataire quand `[server] proxies` est déclaré. C'est la source d'adresse de la limite de connexion. `by address` ne s'écrit pas : c'est le défaut (refusé à la lecture, la correction le dit).
- `by account` : le compte est tenu par compte connecté ; la règle n'est pas `public` (E0307).
- `failures` : seuls les appels refusés comptent (règle, `check`, erreur d'exécution). La place est prise avant l'exécution et rendue si l'appel réussit ; une requête abandonnée la garde. La limite atteinte, tout appel est refusé, le bon code compris. Sans `failures`, chaque appel compte.
- Au-delà : code `rate_limited`. Une route `expose`, un module client ou une page répondent 429 avec `Retry-After`, en secondes, jusqu'à la première place libre. Un formulaire répond 303 vers sa page : `request.error` vaut `rate_limited`, et `request.retry_after` (un `int`, nul hors de ce cas) porte les secondes.
- Une vue se borne de même : chaque lecture compte (page, route, `download`, sélecteur `reference`) ; un chargement de `layout` rendu sans requête d'un client n'est pas compté. Un export `as csv` ou `through` compte chaque appel, `failures` ou non.
- Ne sont pas comptés : l'opérateur (une règle `operator` ne porte pas de limite, E0307), `schedule`, `effect`.
- Les compteurs vivent en mémoire, par serveur : un redémarrage les vide. Bornes : 65 536 clés et 1 048 576 instants par règle ; au-delà, les clés nouvelles partagent un même compte (le refus reste possible, jamais l'oubli d'une clé connue).
- L'horloge est celle de l'opérateur (`clock_set`), comme `now()`.
- `lingot access` : la règle affichée porte la limite, une ligne `limit:` la dit en clair ; `--json` : `"limit": {"count", "counts": "failures" | "calls", "seconds", "by": "address" | "account"}`.
- `lingot check` note chaque action `public` déclarée par l'application, sans limite, qui écrit ou qui juge une saisie par un `check` ; la note donne la ligne à écrire (`failures` quand l'action juge, chaque appel quand elle écrit). `auth_login` et `auth_signup` gardent leur limite intégrée.

E0307 : limite hors bornes, `by account` sous `public`, limite sur une règle `operator`.

### Rôle écrit sous un rôle global prouvé (E0305)

Une action dont la règle **exige** un rôle global prouvé (forme G, toutes les branches) peut écrire une colonne de rôle d'une autre table (nommer un responsable d'équipe) sans `unscoped`, à une condition : dans chaque règle de l'application, chaque épreuve que la valeur écrite satisfait est dans un `or` dont une branche admet ce rôle global. Le porteur du rôle global passait déjà chacune de ces règles : la valeur qu'il donne n'ouvre rien qu'il n'ait.

Sinon l'erreur reste, et sa correction commence par la ligne à écrire, `policy a: is_admin() unscoped (<table>);`, puis dit la forme qui s'en passe (`or <rôle global>` à côté de chaque épreuve). Le rôle global lui-même ne se donne pas par ce chemin.

### Ligne trouvée par un jeton puis recopiée (E0305)

Une action qui trouve une ligne par un jeton (`where i.token = :token`) et en recopie les colonnes dans une autre table (`insert into members ... select ... from invitations i`) n'est pas la forme (T) : la ligne écrite n'est pas celle que le jeton nomme. `lingot check` rend **une** erreur, à la première action qui recopie ; elle nomme les autres, compte les E0305 retenues, et sa correction montre la forme prouvée : la place est la ligne de la table d'arrivée sans compte (`user_id` nul, `invite`, `invite_until`), que l'acceptation met à jour en une instruction. Recette `roles`, « Inviter dans une équipe ».

### Série agrégée dans un `array(...)`

Un `array(select ...)` admet les agrégats quand il porte un `group by` :

```sql
array(select g.value as back, count(j.id) as n
      from generate_series(0, 11) g
      left join jobs j on j.workshop_id = w.id and j.day = today() - g.value
      group by g.value order by g.value limit 12) as weeks
```

- Les règles d'un `array` restent : `order by`, `limit` de 1 à 100, une égalité avec la ligne externe (dans le `where`, ou dans le `on` de la jointure quand la sous-requête part d'une suite).
- `count(x.id)` sur une jointure gauche rend 0 pour une valeur de la suite sans ligne.
- Coût : un sous-plan par ligne de la vue, qui lit les lignes liées ; `lingot explain` l'écrit (`Collect array, one sub-plan per row`, puis `Aggregate n group column(s)`). Le budget de lecture d'une requête s'applique.
- Un agrégat sans `group by` rend une valeur : E0404, dont la correction donne les deux formes (le total par ligne sans `array`, la série avec `group by`).

### Un curseur par liste paginée

`cursor => :p` reçoit un paramètre de page nommé `cursor` ou dont le nom finit par `_cursor` (`found_cursor text = null`). Deux chargements paginés d'une page ne lisent pas le même paramètre (E0212, la correction nomme `<chargement>_cursor`). `<nav ui="paginator x">` écrit ses liens dans le paramètre du chargement `x` et garde les autres paramètres de la requête : « suivant » d'une liste ne déplace pas l'autre.

### `unaccent(t)`

`unaccent(text)` rend le texte en minuscules, sans accents (la forme que cherche `matches` : `Éléonore` donne `eleonore`, `œ` donne `oe`), nul pour nul. Un `text` se compare et se trie octet par octet : `order by unaccent(c.name), c.id` trie sans casse ni accents, en mémoire, sous `limit`. Pour une vue `page n`, l'application range la clé dans une colonne qu'elle écrit (`name_key`, `unaccent(:name)`) et trie par elle : l'index sert, aucun fichier de données ne change de format. L'ordre d'un `text` nu reste celui des octets.

## Rapport n° 70 (15 décembre 2026) : lecture liée, débit garanti, `unaccent`

Décision : `docs/08-decisions.md`, « Rapport n° 70 ». Ce qui suit remplace, là où les deux diffèrent, la section « Banc n° 4 ».

### Une table lue dans un `array(...)` est liée à la ligne extérieure

Sous une règle autre que `public` et `operator`, chaque table d'un `array(select ...)` porte une égalité avec une colonne de la ligne extérieure (`x.workshop_id = w.id`), que la sous-requête parte d'une suite ou non. Une égalité avec `g.value` ne lie rien : la table serait lue pour tous les conteneurs, sous une règle qui n'en prouve qu'un. **E0404**, dont la correction est la jointure récrite (`left join interventions x on x.workshop_id = w.id and x.day = today() - g.value`), à coller telle quelle. Une suite sans table (`array(select g.value from generate_series(0, 6) g ...)`) n'a rien à lier. Sous `public`, la règle ne cloisonne rien : l'`array` mené par une suite reste admis comme au 6 décembre.

Hors d'un `array`, une vue menée par une suite qui joint une table par la seule valeur de la suite reste admise (la lecture est bornée par l'index, comme une égalité avec un paramètre), et `lingot access` le dit.

`lingot access` écrit une ligne `by value:` (`--json` : `"by_value"`, présent seulement quand il y a quelque chose à dire) pour une vue qui atteint une table par la valeur d'une suite (`interventions.day = a value of generate_series`) ou par une égalité sur une colonne qui n'est ni clé, ni référence, ni paramètre, ni compte (`x.client_name = w.name`) : admis (une jointure par code est légitime), mais les lignes lues sont celles de tous les conteneurs qui portent la valeur. Ces vues ouvrent la liste « review first ».

`lingot explain` écrit le nombre de valeurs d'une suite à bornes littérales (`at most 1000 values (12 here)`). `lingot check` note une vue `public` dont une borne de suite est un paramètre, avec la garde à écrire (`check :n between 0 and 31 else 'bad_n'`).

### Débit déclaré : ce qui est garanti

- **Le compte.** Jusqu'à 16 appels par fenêtre, une fenêtre glissante exacte. Au-delà, la fenêtre est découpée en 31 périodes et le compte se tient par période : jamais plus de `n` appels comptés dans une fenêtre ; un refus peut durer une période de plus qu'un compte exact. `lingot check` le note quand la période dépasse une minute. La mémoire d'une clé ne dépend plus de `n` ni de la durée.
- **La clé.** L'adresse IPv4 ; le /64 en IPv6. Un /48 suit 64 de ses /64 à part ; les suivants comptent ensemble dans le /48. Dix échecs d'un /64 ne ferment plus ses voisins.
- **Table pleine.** 32 768 clés par règle, par famille d'adresses et par niveau. Le niveau plein, une adresse nouvelle compte avec son préfixe : /24 puis /16 en IPv4, /48 puis /32 en IPv6, sous la même limite. Une adresse déjà suivie garde son compte. Remplir la table ne ferme donc l'action à personne d'autre qu'aux voisins de préfixe de qui la remplit, et n'ouvre rien : un préfixe compte plus large, jamais moins. `by account` : 65 536 comptes suivis, les suivants partagent un compte.
- **`failures`.** Seul un appel refusé compte, à sa fin. Un appel en cours réserve une place ; quand échecs inscrits et appels en cours atteignent la limite, un appel de plus attend la fin d'un autre, une seconde au plus (puis 429, `Retry-After: 1`). Des appels justes simultanés passent tous ; des appels faux simultanés ne sont jamais jugés plus de `n` fois. `Retry-After` est le délai réel jusqu'à la première place.
- **Ce qui compte comme un échec.** Un `check` refusé, une erreur d'exécution, la règle refusée à un compte connecté (403), une requête abandonnée. Un anonyme renvoyé à la connexion (401) n'est pas compté : rien n'a été jugé.
- **`lingot dev`** vide les compteurs à chaque rechargement de la source ; `lingot serve` les garde jusqu'au redémarrage.
- **Place de la limite.** Après la règle, avant `unscoped` / `unguarded` ; écrite après, E0101 donne la ligne entière dans l'ordre. Une page et un `download` n'en portent pas : E0101 dit de l'écrire dans la règle de la vue. Une correction qui récrit une règle (E0305, E0409) garde sa limite.
- `lingot check` note aussi `failures` sur une vue de liste sans `check` (rien n'y échoue), avec la ligne sans `failures`.

### `unaccent(t)`

La clé est celle du texte décomposé : une lettre précomposée (`ệ`) et la même en marques combinantes ont une clé. Sont pliés : latin, grec et cyrillique accentués (`й` donne `и`), ligatures (`ﬁ` donne `fi`), formes de pleine chasse. Les marques combinantes arabes et hébraïques sont retirées. Au-delà de 65 536 octets la clé est coupée, sur une limite de caractère : un texte long ne fait plus échouer la liste qu'il trie. Une clé déjà rangée dans une colonne (`name_key`) se recalcule pour les caractères nouvellement pliés. `matches` garde son pliage.

### Curseurs, invitation recopiée, graphiques

- E0212 : la correction du curseur d'une seconde liste nomme d'emblée `<chargement>_cursor` ; le message nomme le paramètre écrit.
- E0305, invitation recopiée : la correction ne montre que la forme prouvée (la place est la ligne de la table d'arrivée) ; la voie `unscoped`, qui ne compilait pas telle quelle, n'est plus proposée.
- E0549 : un `<figure ui="chart">` est refusé dans un élément de phrase (`<em>`, `<strong>`, `<small>`, `<a>`, `<pre>`, `<dt>`, `<code>`…) ; tout graphique l'est dans `<template>` et `<noscript>`. Un sparkline reste admis dans une phrase.
- Dans une rangée `flex` sans retour à la ligne, les figures partagent la largeur et le disque d'un camembert rétrécit avec la sienne ; un sparkline y garde sa largeur.
- Le rendu n'annonce plus de coupe (`Data (500 / 1 203)`) : la vérification refuse déjà une vue qui rendrait plus de points que le graphique n'en dessine, la branche n'était pas atteignable.
