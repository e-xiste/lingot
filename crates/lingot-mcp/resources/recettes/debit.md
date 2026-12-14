# Recette : débit déclaré (anonyme ou compte)

Une action `public` qui juge un code ou écrit pour un anonyme se borne dans sa règle, sans table ni compteur :

```sql
action open_tracking(code text) as
begin
  let pid = select p.id from parcels p where p.code = :code;
  check :pid is not null else 'unknown_code' status 404;
  let token = random_token();
  insert into visits (parcel_id, token) values (:pid, :token);
  return :token as token;
end;
policy open_tracking: public limit 10 failures per interval '10 minutes';
```

```html
{{#if request.error == 'rate_limited'}}<p>Trop d'essais : réessayez dans {{request.retry_after}} s.</p>{{/if}}
```

- `limit <n> [failures] per interval '<durée>' [by account]`, après la règle, avant `unscoped` / `unguarded`. `n` de 1 à 100 000, durée d'une seconde à un jour, fenêtre glissante.
- Compté **par adresse cliente** (IPv4 ; /64 et /48 en IPv6 ; derrière `[server] proxies`, l'adresse que le mandataire transmet) : un visiteur qui épuise son compte ne ferme rien aux autres. `by account` : par compte, règle non `public`.
- `failures` : seuls les appels refusés comptent (un `check`, la règle, une erreur) ; la limite atteinte, même le bon code est refusé. Sans `failures`, chaque appel compte (envoi d'un courriel, inscription).
- Au-delà : code `rate_limited`. API et route : 429 avec `Retry-After` (secondes exactes). Formulaire : 303 vers la page, `request.error` vaut `rate_limited` et `request.retry_after` les secondes.
- Une vue se borne de même (`policy by_code: public limit 60 per interval '1 minute';`) : sa page ou sa route répond 429.
- L'opérateur, `schedule` et `effect` ne sont pas comptés. Les compteurs sont en mémoire : un redémarrage les vide ; plusieurs serveurs comptent chacun.
- `lingot access` liste chaque limite (`--json` : `"limit"`). `lingot check` note une action `public` qui écrit ou juge une saisie sans limite, avec la ligne à écrire. `auth_login` et `auth_signup` ont déjà la leur.
- Un plafond par compte lié à une donnée (un code vivant, cinq essais) : recette `code`.
