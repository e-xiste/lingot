# Lingot v0 : le cœur

Des déclarations et des gabarits HTML, vérifiés par `lingot check`, servis par un binaire. Le reste est refusé : un code, un `fix`. Ce cœur suffit pour commencer ; l'index, à la fin, dit quoi lire pour chaque sujet, quand tu y arrives. `ref/vues` se lit à `lingot://ref/vues`, `recettes/api` à `lingot://recettes/api`.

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
timezone = "Europe/Paris" # facultatif, IANA ; défaut UTC
proxies = 1 # facultatif : mandataires devant Lingot
[auth]
login_page = "/login" # une page déclarée ; inutile sans comptes
password_min_length = 8
[data]
path = "data/notes.redb" # depuis le dossier de lancement
```

## Lexique et types

Mots-clés et identifiants en minuscules (`[a-z_][a-z0-9_]*`), préfixe `auth_` réservé. Mots réservés (sauf comme paramètre, `:from`) : `select from where join left on and or not is null in exists between as order group by limit true false insert update delete into values set session`. Commentaires `--`. Chaînes `'...'` (`''` : une apostrophe). Paramètres `:nom`. Compte courant : `session.user_id` (`null` si anonyme). Chaque déclaration finit par `;`.

Types : `id`, `int`, `bool`, `text`, `date` (`AAAA-MM-JJ`), `timestamp` (UTC, rendu `2027-03-02T09:00:00Z`), `decimal(2)`, `json`, `file`, énumérations. `null` possible sauf `not null`.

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

Index déduits. Table intégrée, lecture seule : `auth_user (id, email, created_at)`, adresses en minuscules.

```sql
predicate can_read(notebook_id id) as
  exists (select 1 from members m
    where m.notebook_id = :notebook_id and m.user_id = session.user_id);
```

Prédicat : condition nommée, appelée `can_read(n.notebook_id)` ; pas de récursion.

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

- Toute vue porte `returns one` (un objet), `page n` (curseur ; le tri finit par une colonne unique, souvent `id`) ou `limit n` (n ≤ 1000, relevée par `[server] max_view_rows`).
- Chaque colonne s'écrit avec son alias de table (`n.title`). Une expression exige `as nom`.
- `from` : une table avec alias, puis `join` / `left join` sur une égalité entre colonnes ou avec un paramètre.
- `where` : `and or not = <> < <= > >= between`, `is [not] null`, `in ('a', 'b')`, `[not] exists (select 1 ...)`, prédicats.
- Filtre optionnel, seule forme admise : `(:p is null or <condition avec :p>)`.
- Chaque table est atteinte par une égalité sur un paramètre, `session.user_id` ou une colonne de jointure (E0401) ; liste sans égalité : `scan (...)`.
- Existent aussi (`ref/vues`) : agrégats `count(*)`, `sum`, `min`, `max` avec `filter (where ...)`, `group by`, `order by ... nulls last`, `array(select ...)` (lignes imbriquées), total par ligne, objet imbriqué, `check` avant le `select`, suite `generate_series`. Fonctions (`today()`, `coalesce`, `contains`, `case`...), calculs, durées, texte : `ref/expressions`.

```sql
action create_note(notebook_id id, title text, remind_on date = null) as
begin
  check length(:title) between 1 and 120 else 'title_length';
  let note_id = insert into notes (notebook_id, title, remind_on)
    values (:notebook_id, :title, :remind_on) returning id;
  return :note_id as id;
end;
```

Une action : une transaction, tout ou rien : `check <cond> else '<code>' [status 409];` · `insert into t (cols) values (...)` ou `... select ...`, puis `on conflict do nothing` au besoin · `let nom = ...;` (lu ensuite par `:nom`) · `update t set c = expr, ... where <cond>;` · `delete from t where <cond>;` · `return <expr> as nom, ...;` en dernier. Le `where` est obligatoire et borné comme une vue. Détail, codes d'erreur de Lingot : `ref/actions`.

Actions intégrées : `auth_signup(email, password)`, `auth_login(email, password)`, `auth_logout()`, `auth_create_token(label)` ; pages : `recettes/auth`.

```sql
policy notebook_notes: can_read(:notebook_id);
policy my_notebooks: authenticated;
```

`policy <vue ou action>: public | authenticated | operator | <condition>;` **Chaque vue et chaque action a exactement une règle.** Une condition lit les paramètres, `session.user_id`, des prédicats, `exists (...)` ; elle doit dépendre de `session.user_id`.

Écritures (E0305) : hors `operator`, le `where` de chaque `update` et `delete` porte en `and` une égalité qui rattache la ligne au compte : `<colonne de compte> = session.user_id`, un prédicat (`and can_read(notebook_id)`), ou `notebook_id = :notebook_id` quand la règle de l'action éprouve ce paramètre (`policy a: can_read(:notebook_id);`). Les autres cas, `unscoped` : `ref/acces`.

```sql
page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notebook = notebook_detail(notebook_id => :notebook_id)
  load notes = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html" layout "base.html";

page "/settings" () authenticated render "settings.html" layout "base.html";
```

- `{nom}` du chemin : paramètre sans défaut. Les autres : chaîne de requête ; vide vaut `null`.
- `load nom = vue(param => valeur, ...)` : arguments nommés, optionnels omis ; valeur = `:param` de la page, littéral ou `session.user_id`.
- L'accès découle des vues chargées : anonyme renvoyé à `login_page`, règle refusée 403, `returns one` vide 404. Une page sans `load` est publique, sauf `authenticated`.
- Le `layout` place le contenu par `{{> content}}`. Suite : `ref/pages`.

```sql
expose view notebook_notes as get "/api/notebooks/{notebook_id}/notes";
expose action create_note as post "/api/notebooks/{notebook_id}/notes" status 201;
```

API JSON sous `/api/` (vue en `get`, action en `post`, `put`, `patch` ou `delete`), jeton `Authorization: Bearer <jeton>`. Réponses, erreurs : `ref/api`.

## Gabarits

`{{chemin}}` (échappé), `{{#if cond}}...{{else if c}}...{{else}}...{{/if}}`, `{{#each liste as x}}...{{else}}...{{/each}}`, `{{> nom}}` (`templates/_nom.html`).

- Chemins : noms des `load`, `params.<nom>`, `session.user_id`, `request.path`, `request.error`, `request.result.<nom>` (dernière action, lu 1 fois).
- Vue `returns one` : `{{note.title}}`. Sinon : `{{#each notes.rows as n}}`, et pour `page`, `{{notes.next_cursor}}` (vide à la fin).
- Conditions : un chemin (faux si `null`, `false`, `0`, vide), `== != < <= > >=` entre chemins ou littéraux, `and`, `or`, `not`.
- Interdits : `<script>`, `on*`, `style=`. Un attribut d'URL commence par `/`, `?` ou `#` : `href="/notes/{{n.id}}"`. `{{#if}}`, `{{#each}}` entourent des balises entières ; dans une balise, seul un attribut booléen : `<input type="checkbox" name="pinned" {{#if n.pinned}}checked{{/if}}>`.

```html
<form lingot-action="create_note" lingot-then="/notebooks/{{notebook.id}}">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  <input name="title">
  <button>Ajouter</button>
</form>
```

Chaque `name` est un paramètre ; chaque paramètre sans défaut a le sien. Lingot ajoute méthode, cible, jeton CSRF. Succès : vers `lingot-then` (défaut : cette page). Échec : retour à la page, `request.error` (code). Suite : `ref/gabarits`, `recettes/formulaires`.

## Outils

`lingot_check` après chaque changement : suis le `fix`, ou lis `lingot://erreurs/<code>` ; ses `notes` nomment une vue qui lit une table sans le prédicat que les autres lui appliquent. **Avant d'essayer l'application, `lingot_access`** : ce que chaque règle laisse lire, écrire (`guessable` : à corriger sauf partage voulu) ; une fuite se voit là, pas dans un navigateur. `lingot_explain` : plan d'une vue. `lingot_dev` sert ; `lingot try <app> <action> --as <email> nom=valeur` exécute une action sous sa règle (`recettes/exploitation`).

## Index : quoi lire, quand

Application entière : `lingot://exemples/notes`, avant ta première application.

Par type d'application :

- Réseau social, messagerie : `fil`, `mentions`, `direct`, `images`, `recherche`.
- Outil interne, CRUD : `ecran-crud`, `tableau`, `partage`, `exports`.
- Réservation, agenda : `creneaux`, `verifications`, `upsert`.
- Site public, blog : `site`, `markdown`, `traductions`.
- Tableau de bord : `agregats`, `modules-client`, `direct`.
- API seule : `api`, `api-contrat`.

Références, avant d'écrire la partie :

- `ref/donnees` : fichiers, historique, `function`, `columns`, défauts de paramètre.
- `ref/vues` : dès qu'une vue joint, compte, trie ou imbrique ; performance.
- `ref/expressions` : fonctions, calculs, dates et durées, texte.
- `ref/actions` : `let`, `on conflict`, lignes comptées (`let n = insert`), `redirect`, codes, comptes.
- `ref/acces` : dès qu'une action écrit pour un rôle ou pour d'autres comptes.
- `ref/pages` : paramètres de requête, `load ... or`, `layout ... load`, `download`.
- `ref/gabarits` : chemins `request.*`, attribut conditionnel, classes à toi, interdits, formulaires.
- `ref/api` : paramètres, réponses, erreurs, `returns`, `rows only`.

Interface : `lingot://ui` (composants `ui="..."`, `[ui]`), puis les outils `ui_component`, `ui_class`, `ui_icon` (ce nom d'icône existe-t-il) ; `lingot://ui/classes` (Tailwind 4). `recettes/interface`, `recettes/interface-riche` (dialogue, menu, onglets), `recettes/ecran-crud` (écran complet), `recettes/tableau`, `recettes/tableau-editable`, `recettes/icones`, `recettes/icones-suite`, `recettes/selecteurs`, `recettes/markdown`, `recettes/carte`.

Recettes, selon le besoin :

- Comptes : `recettes/auth`, `recettes/comptes` (profil, rôle), `recettes/mot-de-passe`, `recettes/code`, `recettes/debit`, `recettes/oidc`, `recettes/visiteur` (sans compte).
- Partage : `recettes/partage` ; rôles : `recettes/roles` ; notifier d'autres comptes : `recettes/mentions`.
- Listes : `recettes/pagination`, `recettes/listes` (`scan`, `contains`), `recettes/agregats`, `recettes/collections` (`array`), `recettes/fil`, `recettes/creneaux` (`generate_series`), `recettes/verifications` (`check` de vue).
- Recherche : `recettes/recherche` (plein texte), `recettes/geo`.
- Types : `recettes/decimaux`, `recettes/json`, `recettes/fonctions` (type rendu, noms pris), `recettes/historique`.
- Écritures : `recettes/upsert`, `recettes/lots` (`in batches`), `recettes/flux` (`json_each`), `recettes/effets` (appel HTTP), `recettes/extensions`, `recettes/extensions-kit`, `recettes/extensions-fichiers`, `recettes/extensions-module`, `recettes/extensions-vues`.
- Gabarits : `recettes/formulaires` (erreur, saisie rendue), `recettes/gabarits` (partiel à argument, `{{date}}`, `{{links}}`), `recettes/gabarit-commun` (utilisateur courant), `recettes/formulaire-direct`, `recettes/direct` (`lingot-live`, bouton d'action sans rechargement), `recettes/traductions`, `recettes/site` (site public, cache), `recettes/modules-client` (JavaScript).
- Fichiers : `recettes/fichiers`, `recettes/images`, `recettes/stockage`, `recettes/exports` (CSV, impression).
- API : `recettes/api`, `recettes/api-contrat`.
- Exploiter : `recettes/essais` (`lingot test`), `recettes/exploitation` (servir, importer, essayer), `recettes/migrations`, `recettes/operateur` (règle `operator`, horloge, `schedule`), `recettes/deploiement` (conteneur), `recettes/production`, `recettes/supervision`.
