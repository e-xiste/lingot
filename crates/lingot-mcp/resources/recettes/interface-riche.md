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
<dialog ui="toast warn sticky" id="w"><p>Offline.</p><button commandfor="w" command="close">OK</button></dialog>
```

- `dialog`, `drawer` (`left` `right` `top` `bottom`) : `<dialog>`, `id` littéral (un pour toutes les lignes), `aria-label`/`aria-labelledby` (E0517, E0518). Commandes : `show-modal`, `close`, `request-close`, `toggle-popover`, `show-popover`, `hide-popover`, avec `commandfor` sur un `<button>` (E0501).
- `menu`, `popover` (`top`, `end`) : `id`, ouverts par `popovertarget`.
- `tabs` : `<div>` de `<details>` d'un `name`, un `open`, ou `<nav aria-label>` de liens avec `aria-current="page"`. `accordion` : `<details>`.
- `tooltip` : `<span>` enfant direct d'un `<button>`/`<a>` ; Échap le cache. `toast` : gravités, coins (`bottom-right` par défaut), lu au chargement.
- Éléments natifs : ni `role="tablist"`, ni `menuitem`, ni `role="tooltip"`, dont le clavier (flèches) demande un script. Un cahier des charges les exige : ton HTML et un module (`lingot://recettes/modules-client`).
- `select filter` : hors zone `lingot-live`, sans `multiple` ; module sur ces seules pages.
