# Recette : interface riche

Sans JavaScript, sauf la liste filtrée (module servi par Lingot).

```html
<button ui="button danger" commandfor="bye" command="show-modal">Delete</button>
<dialog ui="dialog" id="bye" aria-labelledby="bye-t">
  <h2 id="bye-t">Delete this note?</h2>
  <footer>
    <button ui="button text" commandfor="bye" command="close">Cancel</button>
    <form lingot-action="delete_note"><input type="hidden" name="id" value="{{note.id}}"><button ui="button danger">Delete</button></form>
  </footer>
</dialog>
<button ui="button text" popovertarget="me">Account</button>
<div ui="menu end" id="me"><a href="/settings">Settings</a><hr><form lingot-action="auth_logout"><button>Sign out</button></form></div>
<div ui="tabs">
  <details name="t" open><summary>Week</summary><p>...</p></details>
  <details name="t"><summary>Month</summary><p>...</p></details>
</div>
<select ui="select filter" name="country" aria-label="Country"><option value="">Choose</option><option>France</option></select>
{{#if request.result.id}}<div ui="toast success"><p>Saved.</p></div>{{/if}}
```

- `dialog`, `drawer` (`left` `right` `top` `bottom`) : `<dialog>` avec `id` et `aria-label`/`aria-labelledby` (E0517, E0518). Commandes : `show-modal`, `close`, `request-close`, `toggle-popover`, `show-popover`, `hide-popover`, avec `commandfor` sur un `<button>` (E0501).
- `menu`, `popover` (`top`, `end`) : `id`, ouverts par `popovertarget`.
- `tabs` : `<div>` de `<details>` de même `name`, ou `<nav>` de liens avec `aria-current="page"`. `accordion` : `<details>`.
- `tooltip` : `<span>` dans un `<button>`/`<a>`. `toast` : gravités de `message`, coins `top-left`... `bottom-right`, `sticky`.
- `select filter` : le module part sur les seules pages qui l'emploient (E0521 au-delà de `max_js_bytes`).
