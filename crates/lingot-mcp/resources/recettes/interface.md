# Recette : interface

`[ui]` dans `lingot.toml` : Lingot fait la feuille de style et la lie avant `</head>`.

```toml
[ui]
theme = "aura"      # seul thème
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

- Composants : `button` (`secondary`... `danger`, `outlined`/`text`/`link`, `small`/`large`, `rounded`, `raised`, `fluid`), `input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `file`, `label`, `error`, `message`, `card`, `tag`, `badge`, `avatar`. Valeur littérale ; option inconnue : E0517.
- Chaque champ `ui` a un libellé non vide : dans `<label>`, `<label for>`, `aria-label` ou `aria-labelledby` vers un `id` du gabarit (E0518).
- `ui="error"` suit juste son champ `ui` (E0518 après un champ sans `ui` ou un bouton), avec un texte. Montré seulement dans le formulaire qui a échoué (même action, même ligne d'un `{{#each}}`) ; le champ reçoit `aria-invalid` et `aria-describedby`.
- `class` : utilitaires Tailwind 4, préfixes `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:` (`dark = "auto"`) `print:`. Autre classe, interpolation, `ui-*` écrit : E0519. Texte atténué : `text-surface-500 dark:text-surface-400`.
- Chaque page : `<html lang>`, `<title>` dans `<head>`, un `<h1>` hors `{{#if}}`/`{{#each}}` ; chaque `<img>` : `alt`, `width`, `height` entiers (E0520).
- Budget : `max_css_bytes = 100000`, `max_css_gzip_bytes = 14000` (E0521).
