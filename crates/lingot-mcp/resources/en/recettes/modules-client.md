# Recipe: the application's JavaScript (client module)

When no `ui` component is enough (chart, editor, drag and drop). `client/chart.js`, a self-contained ES module:

```js
export default function (host, data, lingot) {
  const draw = (d) => { host.textContent = d.rows.map((r) => r.total).join(" "); };
  draw(data);
  host.addEventListener("click", async () => {
    await lingot.act("add_sale", { total: 1 });
    draw(await lingot.read());
  });
  return draw; // called again with the reread data (`lingot-live`)
}
```

Its host, in a template:

```html
<div lingot-module="chart" lingot-data="sales" lingot-actions="add_sale" lingot-live>
  <ul>{{#each sales.rows as s}}<li>{{s.total}}</li>{{/each}}</ul>
</div>
```

- `host`: the element; its content rendered by the server: the fallback without JavaScript.
- `data`: the `load` of `lingot-data`, as JSON like the API (`{"rows": [...], "next_cursor"}`; object or `null` for `returns one`), every column of the view, under its policy; `null` without `lingot-data`.
- `lingot.read(params)`: rereads that `load`; `params` replaces parameters of the page (`{q: "x"}`, `{cursor: data.next_cursor}`, `null` removes one).
- `lingot.act(action, params)`: calls an action of `lingot-actions`, only those (otherwise `not_declared`); returns its `return`. Refusal: exception `{status, code, field}`.
- Host: `<div>`, `<section>`, `<article>`, `<aside>`, `<figure>`, `<span>`, outside `{{#if}}` and `{{#each}}` (E0544). Unknown names: E0540, E0542, E0543.
- File: `client/<name>.js`, `export default` (E0541), without `import` (E0547): paste the library inside. `eval`, `Function()`: blocked in the browser, noted by `lingot check`.
- Style: classes a template already uses, or `el.style.x = ...`; no `style` attribute.
- Third-party host (`fetch`, images): `[client] hosts = "https://api.example.org"`; nothing else goes out.
- Weight: budget E0521 (`[ui]`, or `[client]` without it). `lingot access` lists modules, views, actions.
