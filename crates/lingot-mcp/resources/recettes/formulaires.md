# Recette : formulaires

```sql
action rename_notebook(notebook_id id, name text) as
begin
  check length(:name) between 1 and 80 else 'name_length';
  update notebooks set name = :name where id = :notebook_id;
end;
policy rename_notebook: owns(:notebook_id);
```

```html
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}

<form lingot-action="rename_notebook" lingot-then="/notebooks/{{notebook.id}}">
  <input type="hidden" name="notebook_id" value="{{notebook.id}}">
  <input name="name" value="{{notebook.name}}">
  <button>Renommer</button>
</form>
```

- N'écris ni `method`, ni `action`, ni jeton : Lingot les ajoute. Chaque `name` est un paramètre de l'action ; chaque paramètre sans défaut a un champ.
- Succès : redirection vers `lingot-then`, sinon vers la page courante. Échec d'un `check` : retour à la page, `request.error` vaut le code (`name_length`), une seule fois.
- `bool` : `<input type="checkbox" name="pinned">` (`on` = `true`, absent = `false`) ou un champ caché `value="true"`.
- Énumération : `<select name="role"><option value="reader">Lecture</option></select>`. Pour présélectionner : `{{#if m.role == 'reader'}}<option value="reader" selected>...</option>{{else}}<option value="reader">...</option>{{/if}}`.
- Champ vide : `null` si le paramètre a un défaut `null`, chaîne vide pour un `text` obligatoire.
- Limite lue avant d'écrire : `let n = select count(*) from notes x where x.notebook_id = :notebook_id; check :n < 500 else 'notebook_full';`. Saisie normalisée : `upper(trim(:code))`.

Résultat d'une action, lu une fois par la page suivante :

```html
{{#if request.result.token}}<code>{{request.result.token}}</code>{{/if}}
<form lingot-action="auth_create_token"><input name="label" value="api"><button>Créer</button></form>
```

Les noms de `request.result` sont ceux du `return ... as nom`. `return '/notes/' || :id as redirect;` : ce chemin local remplace `lingot-then` et ouvre la ligne créée.
