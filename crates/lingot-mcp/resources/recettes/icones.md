# Recette : icônes

```html
<button ui="button"><svg ui="icon plus"></svg> New</button>
<a ui="button text" href="/alerts"><svg ui="icon bell"></svg><span ui="tooltip">Alerts</span></a>
<svg ui="icon heart solid large" class="text-red-500"></svg>
```

- `<svg ui="icon <nom> <options>">` vide. Options : `sharp` (angles vifs), `solid` (plein), `light` ou `bold` (pas avec `solid`), `small`/`large`/`xlarge`, `spin`. Taille du texte, couleur `text-*`.
- Décorative (`aria-hidden`) ; `aria-label` la rend lue (`role="img"`). Un bouton ou lien qui n'a qu'une icône a un nom : infobulle, `<span class="sr-only">` ou `aria-label` (E0518).
- Nom inconnu : E0517 propose le voisin ; l'outil `ui_icon` vérifie des noms avant de les écrire. Pas de logos de marque.

Noms, `a(-b|-c)` = `a-b`, `a-c` ; `a(|-b)` = `a`, `a-b` ; suite dans `lingot://recettes/icones-suite` :

address-book align(-center|-justify|-left|-right) angle(-double-down|-double-left|-double-right|-double-up|-down|-left|-right|-up) arrow(-circle-down|-circle-left|-circle-right|-circle-up|-down|-down-left|-down-left-and-arrow-up-right-to-center|-down-right|-left|-right|-right-arrow-left|-up|-up-left|-up-right|-up-right-and-arrow-down-left-from-center) arrows(-alt|-h|-v) asterisk at backward ban barcode bars bell(|-slash) bolt book bookmark box briefcase building(|-columns) bullseye calculator calendar(|-clock|-minus|-plus|-times) camera car caret(-down|-left|-right|-up) cart(-arrow-down|-minus|-plus) chart(-bar|-line|-pie|-scatter) check(|-circle|-square) chevron(-circle-down|-circle-left|-circle-right|-circle-up|-down|-left|-right|-up) circle(|-off|-on) clipboard clock clone cloud(|-download|-upload) code cog comment comments compass copy credit-card crown database delete-left desktop directions(|-alt) dollar download
