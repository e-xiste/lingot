# Recette : inscription et connexion

`auth_user`, les sessions et les jetons sont intégrés : deux pages publiques et des formulaires vers les actions intégrées suffisent.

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
- `rate_limited` : après 10 échecs en 60 s pour une adresse e-mail et un client, même le bon mot de passe est refusé. Réglages : `[auth] login_attempts_per_minute`, et `signups_per_minute` (300) pour l'inscription, jusqu'à 100 000 (NAT d'entreprise, banc de charge).
- Derrière un mandataire, écris `[server] proxies = 1` (le nombre de mandataires, 0 à 4), sinon tous les visiteurs comptent pour un seul client. Sans mandataire, laisse 0 : sinon `X-Forwarded-For` forgé lève la limite.
- Les actions `auth_*` n'ont pas de `policy` : n'en écris pas.
- Profil créé à l'inscription, page selon le rôle : `lingot://recettes/comptes`. Mot de passe oublié ou changé : `lingot://recettes/mot-de-passe`.
- Dans la source : `session.user_id`. Pour l'adresse d'un utilisateur, joindre `auth_user u on u.id = m.user_id` et projeter `u.email`.
- Rattacher une ligne à son auteur : colonne `owner id not null references auth_user(id) on delete cascade default session.user_id`.
- Session : 30 jours depuis la connexion ; `[auth] session_days = 365` (de 1 à 400) règle la session et son cookie.
