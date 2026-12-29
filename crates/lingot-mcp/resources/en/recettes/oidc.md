# Recipe: login through an identity provider (OIDC)

Lingot serves the code flow (PKCE S256, `state`, `nonce`) and checks the identity token itself (RS256, ES256). Nothing in the source: one section per provider, one link in a template.

```toml
[oidc.google]
issuer = "https://accounts.google.com"
client_id = "1234.apps.googleusercontent.com"
client_secret = "GOOGLE_CLIENT" # name: LINGOT_SECRET_GOOGLE_CLIENT
redirect_uri = "https://app.example.com/_lingot/oidc/google/callback"
scopes = "openid email" # optional
```

```html
<!-- login.html -->
<a href="/_lingot/oidc/google/start?then=/">Continuer avec Google</a>
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}
```

- Register `redirect_uri` with the provider; its path is `/_lingot/oidc/<name>/callback`. `https://` only (`allow_http = true`: a test provider on the machine).
- A link to an undeclared provider does not compile (E0514).
- The account is found by the issuer and the `sub`, never by the address. First login: account created with the verified address (`email_verified`), without password, under `signups_per_minute`. Address of another account: `email_taken`, no linking.
- Success: a fresh session, back to `then` (a path of the same site, otherwise `/`). Failure: back to `login_page`, code in `request.error`: `oidc_state`, `oidc_denied`, `oidc_invalid`, `oidc_unavailable`, `email_unverified`, `email_taken`, `rate_limited`.
- No action runs at login: a profile is created afterwards through a form. Logout: `auth_logout`.
