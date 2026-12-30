# Recette : appeler un service extérieur

`effect` déclare un appel HTTP sortant ; une action le met en file par `perform`. Il part après la validation de l'action : si elle échoue, rien ne part.

```lingot
effect send_mail(to text, subject text) as
  post "https://api.mail.example/v1/messages"
  header "Authorization" = 'Bearer ' || secret('MAIL_KEY')
  json (to => :to, subject => :subject)
  retry 5
  then mail_done(to => :to, status => response.status)
  else mail_failed(to => :to, status => response.status);

policy mail_done: operator; -- comme mail_failed
```

Dans une action : `perform send_mail(to => :email, subject => 'Bienvenue');`, 100 au plus par action (`too_many_effects`), 10 000 en attente par effet (`effects_backlog`).

- Clauses dans cet ordre : `query (k => v)`, `header` (plusieurs), `json (k => v)` (objet plat), `retry n` (1 à 20), `then`, `else`. Aussi `get`, `put`, `delete`.
- URL littérale `https://` (`http://` vers `localhost`, `127.0.0.1` seulement) ; `{param}` dans le chemin. Hôte propre à chaque déploiement : `post "{origin:MAIL}/v1/messages"`, origine lue dans `LINGOT_ORIGIN_MAIL` (`https://hôte[:port][/préfixe]`) ; absente, `lingot serve` ne démarre pas. URL entière dans l'environnement : `post "{origin:MAIL}"` seul, sans `/` ajouté. Valeur de `query`, `json`, `then`, `else` : paramètre ou littéral, sans calcul.
- `secret('NOM')` : dans un `header` seulement, lu dans la variable `LINGOT_SECRET_NOM` ; absente, `lingot serve` ne démarre pas. Jamais de jeton littéral.
- `then` : après une réponse 2xx ; `else` : échec définitif (4xx, redirection, tentatives épuisées). Arguments : paramètres, littéraux, `response.status` (0 sans réponse), `response.body` (texte, 65 536 octets au plus, écrit par le tiers), `response.json` (`lingot://recettes/json`). Actions `operator` sans jeton : une clé écrite vient d'un `perform` contrôlé, jamais d'une ligne choisie ni de la réponse. Si `then` échoue, rien n'est repris : pas de `check` qui refuse.
- Reprises (5xx, 408, 429, sans réponse) : de 10 s à 2 h, ou constantes avec `retry 20 every interval '30 seconds'` (1 s à 2 h). Livré au moins une fois, en-tête `Idempotency-Key`.
- Délai d'une tentative, connexion et réponse : `[effects] timeout_seconds` (10 par défaut) ; appels simultanés : `[effects] concurrency`.
- Paramètres gardés 7 jours en base : pas de mot de passe.
- Suivi : `GET /_lingot/jobs` (opérateur). Erreurs : E0801 à E0803.
