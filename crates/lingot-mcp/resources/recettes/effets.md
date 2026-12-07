# Recette : appeler un service extérieur

Un appel HTTP sortant se déclare (`effect`) ; une action le met en file (`perform`). Il part après la validation de l'action : si elle échoue, rien ne part.

```lingot
effect send_mail(to text, subject text) as
  post "https://api.mail.example/v1/messages"
  header "Authorization" = 'Bearer ' || secret('MAIL_KEY')
  json (to => :to, subject => :subject)
  retry 5
  then mail_done(to => :to, status => response.status)
  else mail_failed(to => :to, status => response.status);

action mail_done(to text, status int) as
begin
  update invites set sent = true where email = :to;
end;
policy mail_done: operator;
```

Dans une action : `perform send_mail(to => :email, subject => 'Bienvenue');` (100 au plus par action).

- Clauses dans cet ordre : `query (k => v)`, `header` (plusieurs), `json (k => v)`, `retry n` (1 à 20), `then`, `else`. Méthodes `get`, `post`, `put`, `delete`.
- L'URL est un littéral `https://` (`http://` vers `localhost` seulement) ; `{param}` dans le chemin. Une valeur de `query`, `json`, `then`, `else` est un paramètre ou un littéral, sans calcul : prépare le texte dans l'action.
- `secret('NOM')` : seulement dans un `header`, lu dans la variable d'environnement `LINGOT_SECRET_NOM`. Jamais de jeton en littéral.
- `then` : après une réponse 2xx ; `else` : échec définitif (4xx, redirection, tentatives épuisées). Arguments : paramètres, littéraux, `response.status` (0 sans réponse), `response.body` (texte, 65 536 octets au plus). L'action a la règle `operator`.
- Reprises sur 5xx, 408, 429 ou sans réponse : 10 s, 1 min, 5 min, 30 min, puis 2 h. Livré au moins une fois, avec l'en-tête `Idempotency-Key`.
- Les paramètres d'un travail restent 7 jours dans la base : n'y passe pas un mot de passe.
- Suivi : `GET /_lingot/jobs` avec l'en-tête de l'opérateur. Erreurs : E0801 à E0803.
