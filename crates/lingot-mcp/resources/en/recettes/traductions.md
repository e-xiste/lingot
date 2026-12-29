# Recipe: translations

One catalogue per language, one key per text; everything is checked at compile time.

```toml
[i18n]
languages = "fr en" # the first is the default language
```

```toml
# messages/fr.toml; messages/en.toml has the same keys
nav.home = "Accueil"
lang.en = "English"
note.by = "Note de {name}, le {at}"
note.likes.one = "{count} j'aime"
note.likes.other = "{count} j'aime"
```

```html
<html lang="{{request.lang}}">
<a href="/">{{t 'nav.home'}}</a>
<p title="{{t 'note.by' name=n.author at=n.created_at}}">{{t 'note.likes' count=n.likes}}</p>
<a href="/_lingot/lang/en?then={{request.target}}">{{t 'lang.en'}}</a>
```

- A request's language: the one chosen through the link `/_lingot/lang/<code>` (cookie), otherwise `Accept-Language`, otherwise the first. `{{request.lang}}` gives it; `{{request.target}}` (path and query) leads back to the same page, `{{request.path}}` without the query.
- One line per key, `"..."` (escapes `\"`, `\\`), parameters `{name}`. Text only: no tags, everything is escaped.
- Plural: `.one` and `.other` (`ja`, `zh`, `ko`: `.other` alone), called by its key with `count=` (an `int`).
- Values written according to the language: `int`, `decimal`, `date`, `timestamp` (application time zone). Boolean, enumeration: choose the message with `{{#if}}`.
- Refused: a key missing from a language, different parameters, an unused key (E0228), a wrong call (E0227), hard-coded text when there are two languages (E0516: content, `title`, `alt`, `<meta>` description, `aria-*`, `value` of a button or of a text field without `name`, CSS strings shown), `<html>` without `lang="{{request.lang}}"` (E0515).
- Long text (documentation, article): one template per language, `templates/page.fr.html` and `page.en.html`, hard-coded text, same links and values; `render "page.html"` picks the version of `request.lang` (E0506).
- Languages: `en`, `fr`, `de`, `es`, `it`, `pt`, `nl`, `ja`, `zh`, `ko`.
