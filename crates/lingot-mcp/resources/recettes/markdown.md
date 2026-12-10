# Recette : texte mis en forme (Markdown restreint)

```html
<form ui="form" lingot-action="save_note" data-form-offline="Offline." data-form-failed="Not saved."
      data-form-expired="Session expired.">
  <input type="hidden" name="id" value="{{note.id}}">
  <label ui="label">Text <textarea ui="textarea markdown fluid" name="body" rows="8"
    data-markdown-labels="Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview">{{note.body}}</textarea></label>
  <small ui="error">4,000 characters at most.</small>
  <button ui="button">Save</button>
</form>
<article>{{markdown note.body}}</article>
```

- Stockage : une colonne `text`, du Markdown. Affichage : `{{markdown x}}` (E0505 si `x` n'est pas un `text`), là où va un `<div>` : ni dans `<p>`, `<a>`, un titre, `<textarea>` (E0120), ni dans un attribut (E0501).
- Reconnu : `**gras**`, `*italique*`, `` `code` ``, `[lien](https://…)` ou relatif, `## titre`, `### titre`, `- liste`, `1. liste`, `> citation`, bloc ```` ``` ````. Le reste est du texte échappé : ni HTML, ni image, ni `javascript:`, ni `style`, ni `on*`. Liens : `rel="nofollow ugc"`.
- `ui="textarea markdown"` : barre d'outils au clavier (flèches, Ctrl+B, Ctrl+I, Ctrl+K) et aperçu rendu par le serveur. `data-markdown-labels` : dix libellés séparés par `|`, dans la langue de la page (E0518) ; hors `lingot-live` (E0517).
- Sans script : un `<textarea>` ordinaire.
