# Recette : écran CRUD

`[ui]`, `base.html` : `<html lang>`, `<title>`, `<h1>`.

```sql
table people (id id primary key, owner id not null references auth_user(id) on delete cascade, name text not null);
view mine() as select p.id, p.name from people p where p.owner = session.user_id
  order by p.name, p.id page 20 sort (name);
action add(name text) as
begin
  check :name <> '' else 'empty';
  let id = insert into people (owner, name) values (session.user_id, :name) returning id;
  return :id as id;
end;
action remove(id id) as
begin
  delete from people where id = :id and owner = session.user_id;
end;
policy mine: authenticated;
policy add: authenticated;
policy remove: authenticated;
page "/" (sort text = null, cursor text = null)
  load people = mine(sort => :sort, cursor => :cursor) render "list.html" layout "base.html";
page "/people/{id}" (id id) render "one.html" layout "base.html";
```

`list.html` :
```html
<form lingot-action="add" class="flex gap-3">
  <label ui="label">Name <input ui="input" name="name"></label>
  <small ui="error">Required.</small>
  <button ui="button">Add</button>
</form>
{{#if request.result.id}}<div ui="toast success">Added.</div>{{/if}}
<table ui="datatable">
  <thead><tr><th ui="sort name">Name</th></tr></thead>
  <tbody>{{#each people.rows as p}}<tr><td><a href="/people/{{p.id}}">{{p.name}}</a></td></tr>
  {{else}}<tr><td ui="empty">No one.</td></tr>{{/each}}</tbody>
</table>
<nav ui="paginator people" aria-label="Pages"><a rel="first">First</a><a rel="next">Next</a></nav>
```

`one.html` (hors `{{#each}}`, E0517) :
```html
<button ui="button danger" commandfor="del" command="show-modal">Delete</button>
<dialog ui="dialog" id="del" aria-label="Delete">
  <p>Delete it?</p>
  <footer><button ui="button text" commandfor="del" command="close">Cancel</button>
    <form lingot-action="remove" lingot-then="/"><input type="hidden" name="id" value="{{params.id}}"><button ui="button danger">Delete</button></form></footer>
</dialog>
```
