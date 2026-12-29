# Recipe: templates (partial with argument, dates, links, comparisons)

```html
{{#each posts.rows as p}}{{> post}}{{/each}}
{{> post p=post}}
```

`templates/_post.html`:

```html
<article>
  <a href="/u/{{p.handle}}">{{p.handle}}</a>
  <time datetime="{{p.created_at}}">{{date p.created_at 'fr'}}</time>
  <p>{{links p.body tag='/tag/' mention='/u/'}}</p>
  {{#if p.likes}}<span>{{p.likes}}</span>{{/if}}
  {{#if p.likes >= 100}}<strong>Populaire</strong>{{/if}}
</article>
```

- A partial is copied in place: it reads the `load`s, `params` and loop variables of whoever includes it. `{{> post p=post}}` gives it a row under the name it reads: a `returns one` `load` or a loop variable (`{{> post p=row}}`), never a list (E0505). Several: `{{> pair a=x b=y}}`.
- Condition: false if `null`, `false`, `0`, empty. `< <= > >=`: `int`, `decimal`, `date` against a literal (`'9.99'`, `'2027-01-01'`) or a path of the same type; `timestamp` between paths.
- `{{date x}}`: a `date` or `timestamp` in words ("2 mars 2027 à 09:00", `[server] timezone` time), in the request's language with `[i18n]`; otherwise name it: `{{date x 'fr'}}` (codes: recipe `traductions`). `{{x}}` stays ISO, for `datetime=`. Not in an attribute.
- `{{money x 'EUR'}}`: an `int` in cents written as an amount (`19,90 €`, `€19.90`), language as for `{{date}}` (`{{money x 'EUR' 'fr'}}` without `[i18n]`). The view returns cents, not text. Not in an attribute.
- `{{number x}}`: an `int` or a `decimal` grouped by thousands (`12 345` with a narrow no-break space, `12,345`), language as for `{{date}}` (`{{number x 'fr'}}` without `[i18n]`). No formatting to write yourself.
- `{{links x tag='/tag/' mention='/u/'}}`: the escaped text, line breaks as `<br>`, `#word` and `@name` (letters, digits, `_`, not mid-word) as `<a href="/tag/word">`, word lower-cased and encoded, 200 links at most. One prefix is enough, starting with `/`. Nothing else is interpreted (Markdown: recipe `markdown`). Not in `<a>`, `<button>`, `<label>`, nor in an attribute.
- `<nav ui="tabs">`: Lingot sets `aria-current="page"` on the link whose `href` (without `?`) is the page's path, even interpolated (`href="/u/{{u.handle}}/followers"`).
- A `lingot-live` zone also goes inside a `lingot-module` host.
- `ui="card"` stacks its children in a column: a row (`class="flex gap-3"`) goes on a child `<div>`.
