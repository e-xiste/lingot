# Recipe: rich interface

Without JavaScript, except the filtered list (a module served by Lingot).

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

- `dialog`, `drawer` (`left` `right` `top` `bottom`): `<dialog>`, a literal `id` (one for all rows), `aria-label`/`aria-labelledby` (E0517, E0518). Commands: `show-modal`, `close`, `request-close`, `toggle-popover`, `show-popover`, `hide-popover`, with `commandfor` on a `<button>` (E0501).
- `menu`, `popover` (`top`, `end`): `id`, opened by `popovertarget`.
- `tabs`: a `<div>` of `<details>` sharing a `name`, one `open`, or a `<nav aria-label>` of links with `aria-current="page"`. `accordion`: `<details>`.
- `tooltip`: a `<span>` direct child of a `<button>`/`<a>`; Escape hides it. `toast`: severities, corners (`bottom-right` by default), read on load.
- Native elements: no `role="tablist"`, `menuitem` or `role="tooltip"`, whose keyboard (arrows) needs a script. If the specification requires them: your own HTML and a module (`lingot://recettes/modules-client`).
- `select filter`: outside a `lingot-live` zone, without `multiple`; module on those pages only.
