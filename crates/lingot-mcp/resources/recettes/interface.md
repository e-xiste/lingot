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
  <label ui="label"><input type="checkbox" ui="switch" name="news"> News</label>
  <button ui="button">Create</button>
</form>
<div ui="message success">Saved.</div>
```

- Composants : `button` (`secondary`... `danger`, `outlined`/`text`/`link`, `small`/`large`, `rounded`, `raised`, `fluid`), `input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `label`, `error`, `message`, `card`, `tag`, `badge`, `avatar`. Valeur littérale ; option inconnue : E0517.
- Chaque champ `ui` a un libellé : dans `<label>`, `<label for>`, ou `aria-label` (E0518).
- `ui="error"` suit son champ dans le formulaire ; montré quand `request.error_field` le nomme, le champ reçoit `aria-invalid` et `aria-describedby`.
- `class` : utilitaires Tailwind 4 (mise en page, texte, couleurs, bordures, ombres), préfixes `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:` (`dark = "auto"`) `print:`. Autre classe, interpolation, `ui-*` écrit : E0519.
- Chaque page : `<html lang>`, `<title>`, un `<h1>` ; chaque `<img>` : `alt`, `width`, `height` (E0520).
- Budget : `max_css_bytes = 60000`, `max_css_gzip_bytes = 12000` (E0521).
