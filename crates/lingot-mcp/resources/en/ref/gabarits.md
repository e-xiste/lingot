# Reference: templates and forms

Completes `lingot://spec` (syntax, paths, conditions, an example form). Components `ui="..."` and classes: `lingot://ui`.

## Templates

- `{{> name p=row}}`, `{{date x}}`, `{{money x 'EUR'}}`, `{{number x}}`, `{{links x}}`, current tab: recipe `gabarits`.
- Text typed on several lines: `<p class="whitespace-pre-line">{{x}}</p>` keeps its line breaks (`whitespace-pre-wrap`: its spaces too); `{{links x tag='/t/'}}` only to link `#word` or `@name`.
- Other paths: `request.target`, `request.lang`, `request.theme`, `request.section`, `request.url`.
- An `array`: `{{#each n.keywords as k}}`.
- `{{else if c}}`: inside an `{{#if}}`, as many as needed, before the final `{{else}}`; not inside an `{{#each}}`.
- Conditional boolean attribute, inside the tag: `<option value="a" {{#if x.color == 'a'}}selected{{/if}}>`. Allowed: `checked` (`input`), `selected` (`option`), `disabled`, `required`, `readonly`, alone in its `{{#if}}`, without `{{else}}`. An attribute value interpolates: `aria-pressed="{{p.liked}}"` renders `true` or `false`. The rest (`ui`, `class`, `lingot-action`): two elements in `{{#if}}`/`{{else}}`.
- Live: `<ul lingot-live>` reloads when an action writes (recipe `direct`).
- Languages: `{{t 'key'}}`, recipe `traductions`.
- Forbidden: `<script>`, `on*` (recipes `modules-client`, `carte`); any interpolation in `<style>`, `style=`, a comment, `<meta>` (except the `content` of a description), `<base>`, an SVG animation or a `url()` attribute.
- URL attributes (start with `/`, `?` or `#`): `href`, `src`...
- Styles: `[ui]`, components, icons, Tailwind 4 (recipe `interface`); otherwise `static/*.css`, linked by `<link rel="stylesheet" href="/static/app.css">`: a class the stylesheet declares (`.chart { ... }`) is written in `class`; undeclared, E0519 proposes the nearest one. `style=`, `<style>` neutralized.

## Forms

- `\r\n` read as `\n`.
- `lingot-then` is computed at display time; opening the created row: `redirect`, `ref/actions`.
- Failure: 303 to the page (header `X-Lingot-Error`), `request.error` (code; `rate_limited`: `request.retry_after`, seconds, recipe `debit`), `request.error_field` (field), `request.input.<field>` (what was typed): recipe `formulaires`. A `check ... status 403` too: through a form, 303 and the code; the status only counts through the API (`lingot try` shows both).
- Refused by the action's policy: 403 page, without `request.error`. Offer the form only to whoever has the right: wrap it in an `{{#if}}` on a column of the view, a comparison or a projected predicate (`can_edit(n.notebook_id) as editable`).
- A field sent empty: the parameter's default. Unknown field: ignored (the API refuses it). Repeated field: the last value counts, so any field, hidden ones included, can be forged; the `policy` judges the value received.
- `<form method="get" action="/path">` is free (filters); a `post` requires `lingot-action`.
- Without reload: recipe `formulaire-direct`; action button (like, follow) in a `lingot-live` zone: recipe `direct`; spreadsheet: recipe `tableau-editable`; formatted text: recipe `markdown`; `<select multiple>` (`json`), reference (`id` read back, E0524): recipe `selecteurs`.
