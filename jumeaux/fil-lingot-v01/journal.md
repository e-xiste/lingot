# Journal — Fil en Lingot (agent A, v01)

- Début : 2026-12-30 17:43 UTC (heure du serveur)
- Spécification lue : docs/11-fil-cahier-des-charges.md (17 653 octets)

## Ressources MCP lues

-` : `lingot://spec 12170 octets
-` : `lingot://exemples/notes 14452 octets
-` : `lingot://recettes/fil 1938 octets
-` : `lingot://ref/vues 6363 octets
-` : `lingot://ref/actions 3354 octets
-` : `lingot://ref/acces 7456 octets
-` : `lingot://ref/pages 1957 octets
-` : `lingot://ref/gabarits 3143 octets
-` : `lingot://ref/api 1400 octets
-` : `lingot://recettes/api 2594 octets
-` : `lingot://recettes/api-contrat 2092 octets
-` : `lingot://recettes/auth 2091 octets
-` : `lingot://recettes/comptes 1788 octets
-` : `lingot://recettes/effets 2258 octets
-` : `lingot://recettes/exploitation 4428 octets
-` : `lingot://recettes/debit 3125 octets
-` : `lingot://recettes/gabarit-commun 1990 octets
-` : `lingot://recettes/pagination 2514 octets
-` : `lingot://recettes/formulaires 2150 octets
-` : `lingot://recettes/direct 2739 octets
-` : `lingot://recettes/mentions 1831 octets
-` : `lingot://ref/expressions 3469 octets
-` : `lingot://ref/donnees 2968 octets
-` : `lingot://recettes/fonctions 2338 octets
-` : `lingot://recettes/agregats 2272 octets
-` : `lingot://recettes/verifications 1856 octets
-` : `lingot://recettes/gabarits 2431 octets
-` : `lingot://recettes/operateur 1995 octets
-` : `lingot://ui 6100 octets
-` : `lingot://recettes/interface 2290 octets
- Sous-total à 17:45 : 107 552 octets (30 ressources).

## Conception (17:45–17:48)

- Fil « tiré » (recette `fil`) : chaque compte se suit lui-même (`follows.own = true`) ; le fil se pagine par jointure follows → posts, rien n'est écrit à la publication, donc publier depuis le compte aux 50 000 abonnés coûte une ligne.
- Compteurs : aucun compteur tenu à la main, des `(select count(*) ...)` que Lingot sert par index comptés (`CountedRange`) : exacts sous concurrence, sans travail à l'import.
- Réponse à un message supprimé : `reply_to ... on delete set null` + `is_reply` ; `reply_to_deleted = is_reply and reply_to is null`.
- Notifications : écrites par les actions, idempotence par `let n = insert ... on conflict do nothing` puis `... where :n = 1`.
- API : vues `*_api` à règle `authenticated` (une vue `public` exposée répondrait sans jeton) ; forme exacte de l'annexe B par `columns` et objets imbriqués (`author.handle`). Codes renommés par `[api.errors]` (`invalid_param` → `invalid`, `unauthenticated` → `unauthorized`).
- E-mail : `effect` vers `{origin:MAIL}` + `secret('MAIL_KEY')`, `retry 20 every 30 s`, puis une seconde salve par `else` → action `operator` qui refait `perform` (20 min de reprises).

## lingot check

1. 17:47 — échec, 3 causes : E0130 (`login_attempts_per_minute`/`signups_per_minute` bornés à 1000 ; correction proposée « = 10 » non retenue, mis 1000), E0212 (`limit` littéral dans un `load` : correction proposée appliquée telle quelle, compile).
2. 17:47 — échec, 3 : E0306 (section `[operator]` manquante, correction appliquée telle quelle), E0519 ×2 (classes `notif`, `profile` non déclarées ; retirées).
3. 17:48 — réussi.
