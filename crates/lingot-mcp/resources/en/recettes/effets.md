# Recipe: call an external service

`effect` declares an outgoing HTTP call; an action queues it with `perform`. It leaves after the action commits: if the action fails, nothing leaves.

```lingot
effect send_mail(to text, subject text) as
  post "https://api.mail.example/v1/messages"
  header "Authorization" = 'Bearer ' || secret('MAIL_KEY')
  json (to => :to, subject => :subject)
  retry 5
  then mail_done(to => :to, status => response.status)
  else mail_failed(to => :to, status => response.status);

policy mail_done: operator; -- like mail_failed
```

Inside an action: `perform send_mail(to => :email, subject => 'Bienvenue');`, 100 at most per action (`too_many_effects`), 10,000 waiting per effect (`effects_backlog`).

- Clauses in this order: `query (k => v)`, `header` (several), `json (k => v)` (flat object), `retry n` (1 to 20), `then`, `else`. Also `get`, `put`, `delete`.
- A literal `https://` URL (`http://` to `localhost`, `127.0.0.1` only); `{param}` in the path. A host specific to each deployment: `post "{origin:MAIL}/v1/messages"`, origin read from `LINGOT_ORIGIN_MAIL` (`https://host[:port][/prefix]`); missing, `lingot serve` does not start. Whole URL in the environment: `post "{origin:MAIL}"` alone, no `/` added. A value of `query`, `json`, `then`, `else`: a parameter or a literal, no computation.
- `secret('NAME')`: in a `header` only, read from the variable `LINGOT_SECRET_NAME`; missing, `lingot serve` does not start. Never a literal token.
- `then`: after a 2xx response; `else`: final failure (4xx, redirect, attempts exhausted). Arguments: parameters, literals, `response.status` (0 without a response), `response.body` (text, 65,536 bytes at most, written by the third party), `response.json` (`lingot://recettes/json`). `operator` actions without a token: a key written comes from a checked `perform`, never from a chosen row or from the response. If `then` fails, nothing is retried: no refusing `check`.
- Retries (5xx, 408, 429, no response): from 10 s to 2 h, or constant with `retry 20 every interval '30 seconds'` (1 s to 2 h). Delivered at least once, header `Idempotency-Key`.
- Time for one attempt, connection and answer: `[effects] timeout_seconds` (10 by default); simultaneous calls: `[effects] concurrency`.
- Parameters kept 7 days in the database: no passwords.
- Tracking: `GET /_lingot/jobs` (operator). Errors: E0801 to E0803.
