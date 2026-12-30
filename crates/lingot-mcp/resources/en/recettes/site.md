# Recipe: public site

One address per language, pages a CDN keeps, files at the root.

```toml
[i18n]
languages = "fr en"   # fr at the root, en under /en/
path = true
[seo]
origin = "https://example.com"
sitemap = true
```

```sql
page "/docs/" () cache interval '1 hour' render "docs.html" layout "base.html";
```

```html
<!-- base.html -->
<head>{{#head}}<title>{{t 'site.name'}}</title>{{/head}}</head>
<body class="s-{{request.section}}"><a href="/docs/">{{t 'nav.docs'}}</a>  <!-- /en/docs/ in English -->
<a href="/_lingot/lang/en">{{t 'lang.en'}}</a>  <!-- this page in English -->
<!-- docs.fr.html and docs.en.html: hard-coded text, same links -->
{{#head}}<title>Docs</title><meta property="og:url" content="{{request.url}}">{{/head}}
```

- `/docs/` in French, `/en/docs/` in English; `/docs` leads to `/docs/` (308). `request.lang` comes from the path.
- Links to a page keep the language. Before `</head>`, Lingot writes `canonical` and `hreflang` (by hand: E0501). With one language, `[seo] origin` is enough for the `canonical` (a `numbered` list keeps `?page=N` in it).
- A page's `{{#head}}` replaces that of `base.html`: `<title>`, `<meta>`, `<link>`, without text. `{{t}}` allowed in the `content` of `description`, `og:title`, `og:description`, `twitter:*`. `og:image` and `twitter:image`: a file of the site, `content="/img/og.webp"` or `content="{{article.cover}}"` (a `text` holding `/…`), made absolute on `[seo] origin`. Structured data: `{{#jsonld}}{"@context": "https://schema.org", "@type": "Article", "headline": "{{a.title}}"}{{/jsonld}}` in the `{{#head}}`, values inside strings only, no condition or loop (E0120).
- Long text: `docs.<code>.html` per language (E0506 if one is missing or if the links differ); short text: `{{t}}`.
- `request.section`: `docs` on `/en/docs/x/`. `request.url`: absolute address (`og:url`).
- `templates/404.html`: unknown route, empty `returns one`; layout of `login_page`, otherwise of the first page that has one; without a form.
- `cache`: `s-maxage`, the browser revalidates (304); body kept until the next write. E0523 with `authenticated`, a view that is not `public` or that reads `session.user_id`, a form, `lingot-live`.
- Pages with parameters in the sitemap: `page "/games/{game}/{slug}/" (...) ... sitemap guides_listed render ...`; a `public` view without parameter, one column per path parameter (`s.slug as game, g.slug`), optional `lastmod`, read at each request: only what it gives is listed (E0525).
- `public/` served at the root, 3 levels: `robots.txt`, `fonts/a.woff2`, `favicon.ico` (otherwise 204); not the address of a page (E0108).
- `{{#code lingot}}...{{/code}}` (`html`, `sh`, `toml`, `json`, `text`): highlighted code, escaped (E0120).
