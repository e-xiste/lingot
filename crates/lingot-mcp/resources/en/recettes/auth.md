# Recipe: sign-up and login

`auth_user`, sessions and tokens are built in: two public pages and forms to the built-in actions are enough.

```toml
[auth]
login_page = "/login"
password_min_length = 8
```

```sql
page "/signup" () render "signup.html" layout "base.html";
page "/login" ()  render "login.html" layout "base.html";
```

```html
<!-- signup.html -->
<form lingot-action="auth_signup" lingot-then="/">
  <input type="email" name="email">
  <input type="password" name="password">
  <button>Créer le compte</button>
</form>

<!-- login.html: the same form with lingot-action="auth_login" -->

<!-- base.html -->
{{#if session.user_id}}
<form lingot-action="auth_logout" lingot-then="/login"><button>Déconnexion</button></form>
{{/if}}
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}
<main>{{> content}}</main>
```

- `auth_signup` and `auth_login` open the session. Codes: `email_invalid`, `email_taken`, `password_too_short`, `invalid_credentials`, `rate_limited`.
- `rate_limited`: after 10 failures in 60 s for one e-mail address and one client, even the right password is refused. Settings: `[auth] login_attempts_per_minute`, and `signups_per_minute` (300) for sign-up, up to 100,000 (company NAT, load test).
- Behind a proxy, write `[server] proxies = 1` (the number of proxies, 0 to 4), otherwise all visitors count as a single client. Without a proxy, leave 0: otherwise a forged `X-Forwarded-For` lifts the limit.
- The `auth_*` actions have no `policy`: do not write one.
- Profile created at sign-up, page according to the role: `lingot://recettes/comptes`. Password forgotten or changed: `lingot://recettes/mot-de-passe`.
- In the source: `session.user_id`. For a user's address, join `auth_user u on u.id = m.user_id` and project `u.email`.
- Tying a row to its author: column `owner id not null references auth_user(id) on delete cascade default session.user_id`.
- Session: 30 days from login; `[auth] session_days = 365` (from 1 to 400) sets the session and its cookie.
