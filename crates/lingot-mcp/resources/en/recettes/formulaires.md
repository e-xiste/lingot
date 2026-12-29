# Recipe: forms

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

- Write neither `method`, `action` nor token: Lingot adds them. Every `name` is a parameter of the action; every parameter without default has a field.
- Success: to `lingot-then`, otherwise the current page. Failure: back to the page, read once: `request.error` (code), `request.error_field` (the parameter at fault: a `check` that reads only it, `invalid_param`, a column of a `unique`; otherwise empty), `request.input.<field>` (what was typed, never a password or a file). A name cited: a field of a form of the page (E0505).
- `bool`: `<input type="checkbox" name="pinned">` (absent = `false`) or a hidden field `value="true"`.
- Enumeration: `<select name="role"><option value="reader">Lecture</option></select>`; preselection: `{{#if m.role == 'reader'}}<option value="reader" selected>...</option>{{else}}...{{/if}}`.
- Empty field: `null` if the default is `null`, empty string for a required `text`.
- A field of an `{{> include}}` written inside the form, or tied by `form="id"` to the `<form id>` of the same template, is a field of the form (same checks).

The result of an action, read once by the next page (names of the `return ... as name`):

```html
{{#if request.result.token}}<code>{{request.result.token}}</code>{{/if}}
<form lingot-action="auth_create_token"><input name="label" value="api"><button>Créer</button></form>
```

`return '/notes/' || :id as redirect;`: this local path replaces `lingot-then` and opens the created row.
