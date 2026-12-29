# Recipe: what the shared layout shows (current user, menu)

The `layout` template serves every page. What it reads is declared once, not in each page:

```sql
view who() returns one as
  select p.name, p.role, p.role = 'admin' as admin
  from profiles p where p.user_id = session.user_id;
policy who: public;

layout "base.html" load me = who();

page "/" () load items = catalogue() render "home.html" layout "base.html";
page "/login" () render "login.html" layout "base.html";
```

```html
<nav>
  {{#if session.user_id}}
    <span>{{me.name}}</span>
    {{#if me.admin}}<a href="/admin">Administration</a>{{/if}}
    <form lingot-action="auth_logout" lingot-then="/"><button>Quitter</button></form>
  {{else}}
    <a href="/login">Connexion</a>
  {{/if}}
</nav>
{{> content}}
```

- The view is `public`, without `scan` (E0511). Filter it yourself by `session.user_id`: nothing forces you to, and an unfiltered view would show its rows to every visitor.
- `returns one` without a row (anonymous, account without a profile): the fields are `null`, the page is not refused. "Signed in?" is tested with `session.user_id`. In a page's `load`, the same view would answer 404.
- Arguments: literals or `session.user_id`, never a page parameter. Several `load`s in a row, one declaration per template.
- `<meta name="viewport">`: Lingot sets it in `<head>` if missing.
- The name (`me`) is read by the shared layout, the page and their includes; a page does not declare a `load` with the same name.
- A role is tested through a projected flag (`p.role = 'admin' as admin`); numbers and dates: `{{#if me.unread > 0}}`.
- This loading protects nothing: a page's access follows from its own `load`s, or from `authenticated`. The 4xx error pages (page refused, form refused, unknown route: template of `login_page`) display inside it with its own `load`s only, status unchanged; a template that reads a `load` or `params` of the page leaves them bare.
