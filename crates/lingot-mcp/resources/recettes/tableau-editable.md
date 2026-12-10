# Recette : tableau éditable, comme un tableur

```sql
table items (id id primary key, name text not null, version int not null default 0);
action rename_item(id id, version int, name text) as
begin
  check length(trim(:name)) between 1 and 60 else 'name_length';
  check exists (select 1 from items i where i.id = :id and i.version = :version) else 'stale' status 409;
  update items set name = trim(:name), version = :version + 1 where id = :id;
end;
```

```html
<table ui="datatable editable gridlines">
  <thead><tr><th>#</th><th id="c-name">Name</th></tr></thead>
  <tbody>{{#each items.rows as i}}<tr><td>{{i.id}}</td>
    <td><form ui="form" lingot-action="rename_item" data-form-offline="Offline." data-form-failed="Not saved."
          data-form-expired="Session expired." data-form-conflict="Changed elsewhere." data-form-kept="Yours:">
      <input type="hidden" name="id" value="{{i.id}}"><input type="hidden" name="version" value="{{i.version}}">
      <input ui="input small" name="name" value="{{i.name}}" aria-labelledby="c-name">
      <small ui="error">1 to 60 characters.</small>
      <button ui="button small">Save</button>
    </form></td>
  </tr>{{/each}}</tbody>
</table>
```

- Cellule éditable : `<form ui="form">` enfant du `<td>`, clés cachées, un champ visible avec `ui` et libellé, un bouton (E0517). Sans formulaire, la cellule reste en lecture.
- Action vérifiée : existante (E0507), champs = paramètres (E0503, E0504), règle d'accès à chaque envoi.
- Clavier : flèches, Début/Fin, Page préc./suiv. ; Entrée ou une lettre édite ; Entrée enregistre, Échap annule, Tab enregistre et avance ; Espace coche une case.
- Erreur : dans la cellule, saisie gardée. La version écrite passe aux autres cellules de la ligne ; un 409 dit `data-form-conflict`.
- Sans script : chaque cellule est un petit formulaire avec son bouton.
- Case : `{{#if}}` autour de `checked`, deux `<input>` de même nom ; `done bool = false`.
