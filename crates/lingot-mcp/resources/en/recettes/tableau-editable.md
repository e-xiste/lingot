# Recipe: editable table, like a spreadsheet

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
<h2 id="items-t">Items</h2>
<table ui="datatable editable gridlines" aria-labelledby="items-t">
  <thead><tr><th>#</th><th id="c-name">Name</th></tr></thead>
  <tbody>{{#each items.rows as i}}<tr><td>{{i.id}}</td>
    <td><form ui="form" lingot-action="rename_item" data-form-offline="Offline." data-form-failed="Not saved."
          data-form-expired="Session expired." data-form-conflict="Changed elsewhere." data-form-kept="Yours:">
      <input type="hidden" name="id" value="{{i.id}}"><input type="hidden" name="version" value="{{i.version}}">
      <input ui="input small" name="name" value="{{i.name}}" aria-labelledby="c-name">
      <small ui="error">1 to 60 characters.</small>
      <button ui="button small" aria-label="Save {{i.name}}">Save</button>
    </form></td>
  </tr>{{/each}}</tbody>
</table>
```

- Cell: a `<form ui="form">` child of the `<td>`, hidden keys, one labelled `ui` field, one button (E0517). Named grid (E0518). Access policy on every send.
- Keyboard: arrows, Home/End, Page Up/Down; Enter or a letter edits; Enter saves, Escape cancels, Tab saves and moves on; Space ticks.
- Error inside the cell, input kept. A row sends one cell at a time, with the version written by the previous one; `409`: `data-form-conflict`.
- A row leaving the page (sort, filter): page reloaded, nothing written elsewhere.
- Without script: one form per cell.
- Checkbox: `{{#if}}` around `checked`, two `<input>`s with the same name; `done bool = false`.
