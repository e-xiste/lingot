# Recette : interface

`[ui]` dans `lingot.toml` : Lingot fait la feuille et la lie avant `</head>`.

```toml
[ui]
primary = "indigo"  # palette Tailwind : emerald (défaut), blue, violet...
dark = "auto"       # auto (prefers-color-scheme), light, dark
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

- Composants : `button` (`secondary`... `danger`, `outlined`/`text`/`link`, `small`/`large`, `rounded`, `fluid`), `input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `file`, `label`, `error`, `message`, `card`, `tag`, `badge`, `avatar`. Valeur littérale ; option inconnue : E0517. Dialogue, menu, onglets, liste filtrée : `lingot://recettes/interface-riche` ; icônes : `lingot://recettes/icones`.
- Chaque champ `ui` a un libellé non vide : dans `<label>`, `<label for>`, `aria-label` ou `aria-labelledby` vers un `id` du gabarit (E0518).
- `ui="error"` suit juste son champ `ui` (sans champ ni bouton entre eux, E0518), avec un texte ; montré seulement dans le formulaire qui a échoué (même action, même ligne d'un `{{#each}}`), le champ marqué `aria-invalid`.
- `class` : utilitaires Tailwind 4, préfixes `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:` (`dark = "auto"`) `print:`. Autre classe, interpolation, `ui-*` écrit : E0519. Texte atténué : `text-surface-500 dark:text-surface-400`.
- Chaque page : `<html lang>`, `<title>` dans `<head>`, un `<h1>` hors `{{#if}}`/`{{#each}}` ; chaque `<img>` : `alt`, `width`, `height` entiers (E0520).
- Budgets (E0521) : `max_css_bytes` 120000, `max_css_gzip_bytes` 16000 ; JavaScript d'une page `max_js_bytes` 24000, `max_js_gzip_bytes` 8000.
