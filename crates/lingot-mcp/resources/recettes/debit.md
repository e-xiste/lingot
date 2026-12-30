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

- `limit <n> [failures] per interval '<durée>' [by account]`, après la règle, avant `unscoped` / `unguarded` (pas sur une page ni un `download` : dans la règle de la vue). `n` de 1 à 100 000, durée d'une seconde à un jour, fenêtre glissante.
- Compté **par adresse cliente** : adresse IPv4, /64 en IPv6 (derrière `[server] proxies`, l'adresse que le mandataire transmet). `by account` : par compte, règle non `public`.
- Garanti : jamais plus de `n` appels comptés par clé dans la fenêtre. Jusqu'à 16, compte exact ; au-delà, par 31 périodes : un refus peut durer une période de plus (`lingot check` le note quand elle dépasse une minute).
- Qui épuise son compte ne ferme rien aux autres, avec ces bornes : au-delà de 64 /64 suivis dans un /48, les suivants comptent ensemble ; au-delà de 32 768 adresses suivies par règle, une adresse nouvelle compte avec son préfixe (/24 puis /16 ; /48 puis /32), sous la même limite. Jamais plus large qu'une limite par adresse ; une adresse derrière un préfixe partagé (école, opérateur) peut être refusée plus tôt.
- `failures` : seul un appel refusé compte, à sa fin (un `check`, une erreur, la règle pour un compte connecté : 403). Un anonyme renvoyé à la connexion (401) n'est pas compté. La limite atteinte, même le bon code est refusé. Des appels simultanés ne sont jamais jugés à plus de `n` : au-delà, l'appel attend la fin d'un autre (1 s au plus, puis 429 `Retry-After: 1`) ; des appels justes passent tous. Sans `failures`, chaque appel compte (courriel, inscription).
- Au-delà : code `rate_limited`. API et route : 429 avec `Retry-After` (secondes). Formulaire : 303 vers la page, `request.error` vaut `rate_limited` et `request.retry_after` les secondes.
- Une vue se borne de même (`policy by_code: public limit 60 per interval '1 minute';`) : sa page ou sa route répond 429. `failures` n'y a de sens qu'avec un `check` ou `returns one`.
- L'opérateur, `schedule` et `effect` ne sont pas comptés. Les compteurs sont en mémoire : un redémarrage les vide, `lingot dev` aussi à chaque rechargement de la source ; plusieurs serveurs comptent chacun.
- `lingot access` liste chaque limite (`--json` : `"limit"`). `lingot check` note une action `public` qui écrit ou juge une saisie sans limite, avec la ligne à écrire. `auth_login` et `auth_signup` ont déjà la leur.
- Un plafond par compte lié à une donnée (un code vivant, cinq essais) : recette `code`.
- Formulaire public (contact, commentaire) : la limite, plus un champ piège qu'un robot remplit. `action contact(body text, website text = '')`, en tête du `begin` : `check :website = '' else 'invalid';`. Dans le formulaire : `<input name="website" value="" hidden tabindex="-1" autocomplete="off">`.
