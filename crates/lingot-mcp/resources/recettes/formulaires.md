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
  {{#if request.error_field == 'name'}}<input name="name" value="{{request.input.name}}">{{else}}<input name="name" value="{{notebook.name}}">{{/if}}
  <button>Renommer</button>
</form>
```

- N'écris ni `method`, ni `action`, ni jeton : Lingot les ajoute. Chaque `name` est un paramètre de l'action ; chaque paramètre sans défaut a un champ.
- Succès : vers `lingot-then`, sinon la page courante. Échec : retour à la page, lu une fois : `request.error` (code), `request.error_field` (paramètre en cause : `check` qui ne lit que lui, `invalid_param`, colonne d'un `unique` ; sinon vide), `request.input.<champ>` (saisie, jamais mot de passe ni fichier). Nom cité : un champ d'un formulaire de la page (E0505).
- `bool` : `<input type="checkbox" name="pinned">` (absent = `false`) ou un champ caché `value="true"`.
- Énumération : `<select name="role"><option value="reader">Lecture</option></select>` ; présélection : `{{#if m.role == 'reader'}}<option value="reader" selected>...</option>{{else}}...{{/if}}`.
- Champ vide : `null` si le défaut est `null`, chaîne vide pour un `text` obligatoire.
- Un champ d'un `{{> inclus}}` écrit dans le formulaire, ou lié par `form="id"` au `<form id>` du même gabarit, est un champ du formulaire (mêmes contrôles).

Résultat d'une action, lu une fois par la page suivante (noms du `return ... as nom`) :

```html
{{#if request.result.token}}<code>{{request.result.token}}</code>{{/if}}
<form lingot-action="auth_create_token"><input name="label" value="api"><button>Créer</button></form>
```

`return '/notes/' || :id as redirect;` : ce chemin local remplace `lingot-then` et ouvre la ligne créée.
