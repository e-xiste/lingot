# Recette : interface

`[ui]` dans `lingot.toml` : Lingot fait la feuille et la lie.

```toml
[ui]
theme = "aura"      # aura, lara, material, nora
themes = "lara"     # au choix du visiteur (facultatif)
primary = "indigo"  # emerald (défaut), blue, violet...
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

- Composants : `button` (`secondary`... `danger`, `outlined`/`text`/`link`, `small`/`large`, `rounded`, `fluid`), `input`, `textarea`, `select`, `checkbox`, `radio`, `switch`, `file`, `label`, `error`, `message`, `card`, `tag`, `badge`, `avatar`. Option inconnue : E0517. Dialogue, menu, onglets, liste filtrée : `lingot://recettes/interface-riche` ; icônes : `lingot://recettes/icones`.
- Chaque champ `ui` a un libellé : `<label>`, `<label for>`, `aria-label` ou `aria-labelledby` (E0518).
- `ui="error"` suit juste son champ `ui` (sans champ ni bouton entre eux, E0518), avec un texte ; montré seulement dans le formulaire qui a échoué (même action, même ligne d'un `{{#each}}`).
- `class` : utilitaires Tailwind 4, préfixes `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:` (`dark = "auto"`) `print:`. Classe à toi : déclarée dans `static/*.css` par une règle non vide (`.chart { color: red }` ; `:not(.chart)` ne déclare rien), feuille liée par la page (`<link rel="stylesheet" href="/static/app.css">` dans son `<head>`), son poids compté dans le budget CSS ; redéfinir `.flex` ou `.ui-*` : note. Autre classe, interpolation, `ui-*` écrit : E0519. Atténué : `text-surface-500 dark:text-surface-400`.
- Chaque page : `<html lang>`, `<title>` dans `<head>`, un `<h1>` hors `{{#if}}`/`{{#each}}` ; chaque `<img>` : `alt`, `width`, `height` entiers (E0520).
- Choix du visiteur : `<a href="/_lingot/theme/lara?then={{request.target}}">` (E0517), `{{request.theme}}`. Clair ou sombre retenu : `themes = "aura-light aura-dark"`, liens `/_lingot/theme/aura-dark`, `/_lingot/theme/aura` (système).
- Budgets (E0521), par thème : CSS 140000 (20000 gzip) ; JS d'une page 24000 (8000).
