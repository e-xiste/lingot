# Recipe: a page that updates live (`lingot-live`)

Mark the zone to keep up to date; nothing else to write:

```html
<h1>Réservations du jour</h1>
<ul lingot-live>
  {{#each bookings.rows as b}}
    <li>{{b.start}} {{b.client}} ({{b.status}})</li>
  {{else}}
    <li>Aucune réservation.</li>
  {{/each}}
</ul>
```

As soon as an action writes (form, API, scheduled job, from another visitor or the same one), the zone shows the new rows, without reloading the page.

- How: Lingot adds its own script to the page. The server signals "something changed", the browser rereads the current page and replaces the content of each zone. You write no JavaScript (otherwise: `lingot://recettes/modules-client`).
- Security: the reread is an ordinary request of the page, under its access policies. The signal carries no data; it opens only to whoever can read the page.
- `lingot-live` is a bare attribute, on the element that wraps what changes (list, table, counter). Several zones per page; never inside an `{{#if}}`, an `{{#each}}` or another zone, even through `{{> include}}` (E0512): wrap the block.
- Outside the zone: forms with input (typing in progress delays the update, then is replaced) and an action's messages (`request.error`, `request.result` are empty on reread).
- Inside the zone, an action button without reload: a `ui="form"` without a field to type in (hidden fields, buttons). The click sends the action, the zone is reread, focus goes back to the button; refusal: the page's `ui="toast"`; without script, POST and 303. Response lost (network, 504): never resent, the zone is reread and the form's `data-form-failed="..."`, if written, shows under the button. No module to write:

```html
<ul lingot-live>
  {{#each posts.rows as p}}
  <li>{{p.body}}
    <form ui="form" lingot-action="like_post">
      <input type="hidden" name="post_id" value="{{p.id}}">
      <button ui="button text" aria-pressed="{{p.liked}}">Aimer ({{p.likes}})</button>
    </form>
  </li>
  {{/each}}
</ul>
```

- What triggers: an action that writes at least one row. Not a refused or ineffective action, nor a login.
- If the page is no longer accessible (session closed, access removed), it reloads: login or error page.
- Delay: one second at most between two rereads. A hidden tab waits to be shown.
- Cost: every visitor of a live page rereads it when a table it reads (views, policies) is written. Keep `lingot-live` for the pages that need it.
- Limits: 10,000 live visitors, 64 per address; beyond, the page stays readable, without updates, and retries.
