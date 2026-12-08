# Recette : connexion par un fournisseur d'identité (OIDC)

Lingot sert le flux du code (PKCE S256, `state`, `nonce`) et vérifie lui-même le jeton d'identité (RS256, ES256). Rien dans la source : une section par fournisseur, un lien dans un gabarit.

```toml
[oidc.google]
issuer = "https://accounts.google.com"
client_id = "1234.apps.googleusercontent.com"
client_secret = "GOOGLE_CLIENT" # nom : LINGOT_SECRET_GOOGLE_CLIENT
redirect_uri = "https://app.example.com/_lingot/oidc/google/callback"
scopes = "openid email" # facultatif
```

```html
<!-- login.html -->
<a href="/_lingot/oidc/google/start?then=/">Continuer avec Google</a>
{{#if request.error}}<p class="error">{{request.error}}</p>{{/if}}
```

- Enregistre `redirect_uri` chez le fournisseur ; son chemin est `/_lingot/oidc/<nom>/callback`. `https://` seulement (`allow_http = true` : fournisseur d'essai sur la machine).
- Un lien vers un fournisseur non déclaré ne compile pas (E0514).
- Le compte est trouvé par l'émetteur et le `sub`, jamais par l'adresse. Première connexion : compte créé avec l'adresse vérifiée (`email_verified`), sans mot de passe, sous `signups_per_minute`. Adresse d'un autre compte : `email_taken`, aucune liaison.
- Succès : session neuve, retour à `then` (chemin du même site, sinon `/`). Échec : retour à `login_page`, code dans `request.error` : `oidc_state`, `oidc_denied`, `oidc_invalid`, `oidc_unavailable`, `email_unverified`, `email_taken`, `rate_limited`.
- Aucune action ne s'exécute à la connexion : un profil se crée ensuite par un formulaire. Déconnexion : `auth_logout`.
