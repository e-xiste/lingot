# Recipe: icons

```html
<button ui="button"><svg ui="icon plus"></svg> New</button>
<a ui="button text" href="/alerts"><svg ui="icon bell"></svg><span ui="tooltip">Alerts</span></a>
<svg ui="icon heart solid large" class="text-red-500"></svg>
```

- `<svg ui="icon <name> <options>">`, empty. Options: `sharp` (sharp corners), `solid` (filled), `light` or `bold` (not with `solid`), `small`/`large`/`xlarge`, `spin`. Size of the text, colour `text-*`.
- Decorative (`aria-hidden`); `aria-label` makes it read (`role="img"`). A button or link that holds only an icon has a name: tooltip, `<span class="sr-only">` or `aria-label` (E0518).
- Unknown name: E0517 proposes the nearest; the `ui_icon` tool checks names before you write them. No brand logos.

Names, `a(-b|-c)` = `a-b`, `a-c`; `a(|-b)` = `a`, `a-b`; continued in `lingot://recettes/icones-suite`:

address-book align(-center|-justify|-left|-right) angle(-double-down|-double-left|-double-right|-double-up|-down|-left|-right|-up) arrow(-circle-down|-circle-left|-circle-right|-circle-up|-down|-down-left|-down-left-and-arrow-up-right-to-center|-down-right|-left|-right|-right-arrow-left|-up|-up-left|-up-right|-up-right-and-arrow-down-left-from-center) arrows(-alt|-h|-v) asterisk at backward ban barcode bars bell(|-slash) bolt book bookmark box briefcase building(|-columns) bullseye calculator calendar(|-clock|-minus|-plus|-times) camera car caret(-down|-left|-right|-up) cart(-arrow-down|-minus|-plus) chart(-bar|-line|-pie|-scatter) check(|-circle|-square) chevron(-circle-down|-circle-left|-circle-right|-circle-up|-down|-left|-right|-up) circle(|-off|-on) clipboard clock clone cloud(|-download|-upload) code cog comment comments compass copy credit-card crown database delete-left desktop directions(|-alt) dollar download
