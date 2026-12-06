# Recette : inscription et connexion

Rien à écrire côté données : `auth_user`, les sessions et les jetons sont intégrés. Il suffit de deux pages publiques et de formulaires vers les actions intégrées.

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

<!-- login.html : même formulaire avec lingot-action="auth_login" -->

<!-- base.html -->
{{#if session.user_id}}
<form lingot-action="auth_logout" lingot-then="/login"><button>Déconnexion</button></form>
{{/if}}
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}
<main>{{> content}}</main>
```

- `auth_signup` et `auth_login` ouvrent la session. Codes : `email_invalid`, `email_taken`, `password_too_short`, `invalid_credentials`, `rate_limited`.
- `rate_limited` : après 10 échecs dans la minute pour une adresse e-mail et un client, même le bon mot de passe est refusé jusqu'à la minute suivante. Réglage : `[auth] login_attempts_per_minute`.
- Derrière un mandataire, écris `[server] proxies = 1` (le nombre de mandataires, 0 à 4), sinon tous les visiteurs comptent pour un seul client. Sans mandataire, laisse 0 : sinon un client lève la limite en forgeant `X-Forwarded-For`.
- Les actions `auth_*` n'ont pas de `policy` : n'en écris pas.
- Une page dont les vues exigent un utilisateur renvoie l'anonyme vers `login_page`. Une page sans `load` se protège par `authenticated`.
- Dans la source : `session.user_id`. Pour l'adresse d'un utilisateur, joindre `auth_user u on u.id = m.user_id` et projeter `u.email`.
- Rattacher une ligne à son auteur : colonne `owner id not null references auth_user(id) on delete cascade default session.user_id`.
