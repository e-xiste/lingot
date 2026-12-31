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
- Total : 107 552 octets (30 ressources), tout lu avant d’écrire ; aucune autre lecture ensuite.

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
4. 17:56 — réussi (attributs `autocomplete` ajoutés).
5. 17:59 — réussi (titres stylés dans `static/app.css`).

Total : 5 `lingot check`, 2 en échec (5 erreurs, 4 causes). Aussi : 1 `lingot access` (aucune fuite : tout ce qui est lisible par tous l'est à dessein dans un réseau social public ; `guessable` sur `post_api`/`replies_api` voulu), 7 `lingot explain` (toutes les vues chaudes sur index, aucun balayage hors `scan (profiles)` de la recherche, 21 lignes au plus).

## Essais (17:49–17:59)

- Petit jeu (60/600/400/1000, noms accentués, virgules, guillemets, balisage, sauts de ligne, 280 « é ») et grand jeu (100 000 comptes, 1 000 000 messages, 2 000 000 abonnements dont ~100 000 vers user1, 1 000 000 « j'aime »).
- HTML par client Python (cookies, CSRF repris des formulaires) : inscription et ses 9 refus (`form-error`), connexion (casse), suivre/ne plus suivre, publier (281 refusé, blancs refusés, 280 « é » accepté), répondre, aimer/ne plus aimer, notifications et « tout lu », suppression (redirection `/`, puis 404, réponse « supprimé »), recherche (court, absent, `%`), listes paginées par 50, anonyme redirigé vers `/login`, 404.
- API : tous les appels de l'annexe B, erreurs 400/401/404/405, pagination et curseur, `limit` 0/101/x, idempotence.
- Sécurité : sans jeton CSRF 403, origine croisée 403, suppression forgée refusée, cookie `HttpOnly`, CSP de Lingot.
- Concurrence : 30 comptes + 30 fois le même → `like_count` 31, non lues 31 ; follow ×2 en parallèle → 30.
- E-mail (serveur à moi sur 127.0.0.1:8099) : corps, en-têtes et chemin exacts ; service en panne → inscription en 0,04 s, reprises toutes les 30 s, survivent au redémarrage, reçu < 30 s après retour, pas renvoyé ; service muet → reprise 40 s plus tard.
- Chrome headless (CDP) : connexion, fil en direct (nouveau message en tête en 0,1 s, tous les éléments A.1, brouillon conservé), « j'aime » et publication par les boutons, déconnexion.
- `run.sh import` puis `run.sh start` depuis une copie propre (`git archive`) ; `start` sans import crée la base.
- Grand jeu : import 55 s (pic 1,06 Go) ; serveur 359 Mo de RSS après la charge ; à 64 connexions (client Python, qui sature avant le serveur) fil p99 6,6 ms, profil 5,3 ms, message 5,4 ms, publication 9,1 ms ; publication depuis le compte très suivi 1,5–1,8 ms, visible aussitôt dans le fil d'un abonné. Pages HTML isolées : 0,5–0,7 ms.

## Blocages

- Aucun blocage de plus de quelques minutes. Pertes de temps : chemin `/mail/` (l'origine seule ajoute un `/` : découpage de `MAIL_URL` dans `run.sh`, 2 min) ; mon propre client de test (expression régulière, suivi des redirections, 3 min).

## Non vérifié

- Le comportement exact sous la charge de la suite cachée (mon client de charge est en Python et sature vers 13 000 req/s).
- 10 minutes complètes de reprises d'e-mail (observé 2 min et la configuration : 20 + 20 reprises).

## Bilan

- Fin : 2026-12-30 18:09 (26 min). Serveurs arrêtés par PID, fichiers temporaires supprimés.
- Écrit par moi : 5 fichiers `.lingot` (384 lignes), 15 gabarits HTML (170), 1 `lingot.toml` (28), 1 CSS (22), 1 shell `run.sh` (35), 1 Python `tools/convert.py` (54). Plus `LIVRAISON.md` et ce journal.
- `unscoped` : 0 (les notifications écrites pour d'autres comptes passent sans dérogation : `lingot check` et `lingot access` n'en demandent pas).

## Tour 2 : corrections après la suite cachée (début 18:34 ; horloge du serveur à 02:25 au commit)

Échecs signalés : F3-13 (réponses d'un message importé, par pages de 20) et F4-05 (profil, 20 par page).

- Cause : les vues de liste publiques `user_posts` et `replies` lisaient `session.user_id` (colonne `is_liked`). Lingot lie alors le curseur à la session du lecteur. Or un visiteur anonyme reçoit un cookie `lingot_anon` sur la première page : un client qui garde ses cookies (navigateur, client de test) présente sur la page 2 un cookie absent à la page 1, et le lien `next-page` répond **400** (vérifié par `curl -c/-b` : 400 ; sans cookie ou connecté dans la même session : 200, d'où mes essais verts au tour 1). Lu dans la doc au tour 1 (« d'une vue liée à la session, il ne sert qu'à son lecteur »), sans en tirer la conséquence.
- Correction : `load posts = user_posts(...) or user_posts_pub(...)` (et de même `replies` / `replies_pub`). La vue `authenticated` garde `is_liked` (boutons like/unlike) pour l'utilisateur connecté ; la vue `public` (columns `msg_pub`, `false as is_liked`) ne lit pas la session, donc son curseur sert à tout visiteur anonyme. Les vues `*_api` en double sont supprimées : l'API expose directement les vues `authenticated`.
- `lingot check` n° 6 : réussi du premier coup.
- Vérifié sur un jeu importé (1 message à 58 réponses aux horodatages en partie égaux, 1 compte à 62 messages) : parcours par `curl` avec et sans fichier de cookies (20/20/20/2 et 21/21/19 posts, 200 partout), parcours connecté avec publications entre deux pages (chaque ligne une fois), boutons like/unlike connectés, API `replies` et `posts` (200 avec jeton, 401 sans).
- Reste connu : connecté, un curseur ne sert qu'à la session qui l'a reçu (comportement de Lingot) ; en changer en cours de parcours (nouvelle connexion) donne 400.
- Durée du tour : environ 10 min de travail (l'horloge du serveur a sauté entre-temps : 18:34 → 02:25).
