# Recipe: interface

`[ui]` in `lingot.toml`: Lingot makes the stylesheet and links it.

```toml
[ui]
theme = "aura"      # aura, lara, material, nora
themes = "lara"     # chosen by the visitor (optional)
primary = "indigo"  # emerald (default), blue, violet...
dark = "auto"       # auto, light, dark
```

```html
<form lingot-action="register" class="flex flex-col gap-4">
  <label ui="label">Email <input ui="input fluid" type="email" name="email"></label>
  <small ui="error">Invalid address.</small>
  <label ui="label">Photo <input ui="file" type="file" name="photo"></label>
  <small ui="error">Not an image.</small>
  <button ui="button">Create</button>
</form>
<div ui="message success">Saved.</div>
```

- Components: `button` (`secondary`... `danger`, `outlined`/`text`/`link`, `small`/`large`, `rounded`, `fluid`), `input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `file`, `label`, `error`, `message`, `card`, `tag`, `badge`, `avatar`. Unknown option: E0517. Dialog, menu, tabs, filtered list: `lingot://recettes/interface-riche`; icons: `lingot://recettes/icones`.
- Every `ui` field has a label: `<label>`, `<label for>`, `aria-label` or `aria-labelledby` (E0518).
- `ui="error"` comes right after its `ui` field (no field or button between them, E0518), with a text; shown only in the form that failed (same action, same row of an `{{#each}}`).
- `class`: Tailwind 4 utilities, prefixes `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:` (`dark = "auto"`) `print:`. A class of your own: declared in `static/*.css` by a non-empty rule (`.chart { color: red }`; `:not(.chart)` declares nothing), stylesheet linked by the page (`<link rel="stylesheet" href="/static/app.css">` in its `<head>`), its weight counted in the CSS budget; redefining `.flex` or `.ui-*`: a note. Another class, interpolation, `ui-*` written: E0519. Muted: `text-surface-500 dark:text-surface-400`.
- Every page: `<html lang>`, `<title>` in `<head>`, one `<h1>` outside `{{#if}}`/`{{#each}}`; every `<img>`: `alt`, integer `width`, `height` (E0520).
- Visitor's choice: `<a href="/_lingot/theme/lara?then={{request.target}}">` (E0517), `{{request.theme}}`. Light or dark, remembered: `themes = "aura-light aura-dark"`, links `/_lingot/theme/aura-dark`, `/_lingot/theme/aura` (system).
- Budgets (E0521), per theme: CSS 140000 (20000 gzip); JS of a page 24000 (8000).
