# Recipe: formatted text (restricted Markdown)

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

- Storage: a `text` column, holding Markdown. Display: `{{markdown x}}` (E0505 if `x` is not a `text`), where a `<div>` can go (E0120 otherwise): not in `<p>`, `<a>`, a heading, `<textarea>`, not a direct child of `<table>`, `<tr>`, `<ul>`, `<select>`, not in `<template>`, `<noscript>`; an include at those places, or a layout's `{{> content}}`, neither. In an attribute: E0501.
- Recognized: `**bold**`, `*italic*`, `` `code` ``, `[link](https://…)` or relative, `## heading`, `### heading`, `- list`, `1. list`, `> quote`, a ```` ``` ```` block. The rest is escaped text. Links: `rel="nofollow ugc"`, without invisible characters. Linear time guaranteed.
- `ui="textarea markdown"`: toolbar usable from the keyboard (arrows, Ctrl+B, Ctrl+I, Ctrl+K), preview rendered by the server (64 KiB; beyond, `data-form-too-large`). `data-markdown-labels`: ten visible labels separated by `|`, or `{{t '...'}}` (E0518); outside `lingot-live` (E0517).
- Editors' text (articles, guides), never a visitor's: `{{markdown article.body editorial}}`. Links get no `rel` (followed). A same-origin image, `![Map](/img/map.webp "Caption"){width=800 height=450}`, gives `<img … loading="lazy">`, and a `<figure>` with `<figcaption>` when it stands alone in its paragraph. Table: `| a | b |`, then `|---|---|`, then the rows. An image from another origin stays text.
- Without script: an ordinary `<textarea>`.
