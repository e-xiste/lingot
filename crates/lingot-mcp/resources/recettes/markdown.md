# Recette : texte mis en forme (Markdown restreint)

```html
<form ui="form" lingot-action="save_note" data-form-offline="Offline." data-form-failed="Not saved."
      data-form-expired="Session expired." data-form-too-large="Too long.">
  <input type="hidden" name="id" value="{{note.id}}">
  <label ui="label">Text <textarea ui="textarea markdown fluid" name="body" rows="8"
    data-markdown-labels="Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview">{{note.body}}</textarea></label>
  <small ui="error">4,000 characters at most.</small>
  <button ui="button">Save</button>
</form>
<article>{{markdown note.body}}</article>
```

- Stockage : une colonne `text`, du Markdown. Affichage : `{{markdown x}}` (E0505 si `x` n'est pas un `text`), là où va un `<div>` (E0120 sinon) : ni dans `<p>`, `<a>`, un titre, `<textarea>`, ni enfant direct de `<table>`, `<tr>`, `<ul>`, `<select>`, ni dans `<template>`, `<noscript>` ; une inclusion à ces places, ou le `{{> content}}` d'une mise en page, non plus. Dans un attribut : E0501.
- Reconnu : `**gras**`, `*italique*`, `` `code` ``, `[lien](https://…)` ou relatif, `## titre`, `### titre`, `- liste`, `1. liste`, `> citation`, bloc ```` ``` ````. Le reste est du texte échappé. Liens : `rel="nofollow ugc"`, sans caractère invisible. Temps linéaire garanti.
- `ui="textarea markdown"` : barre d'outils au clavier (flèches, Ctrl+B, Ctrl+I, Ctrl+K), aperçu rendu par le serveur (64 Kio ; au-delà, `data-form-too-large`). `data-markdown-labels` : dix libellés visibles séparés par `|`, ou `{{t '...'}}` (E0518) ; hors `lingot-live` (E0517).
- Sans script : un `<textarea>` ordinaire.
- Texte de la rédaction (articles, guides), jamais d'un visiteur : `{{markdown article.body editorial}}`. Liens sans `rel` (suivis). Image de même origine : `![Carte](/img/carte.webp "Légende"){width=800 height=450}` donne `<img … loading="lazy">`, et une `<figure>` avec `<figcaption>` quand elle est seule dans son paragraphe. Tableau : `| a | b |`, puis `|---|---|`, puis les lignes. Une image d'une autre origine reste du texte.
