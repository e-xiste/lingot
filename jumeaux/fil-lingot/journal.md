# Journal : Fil en Lingot (agent A)

Début : 2026-12-15 14:55 (heure de la machine).

## Ressources MCP lues (taille en octets)

| Ressource | Octets |
|---|---|
| resources/list + tools/list | ~22 000 (liste) |
| lingot://spec | 11 994 |
| lingot://exemples/notes | 14 453 |
| lingot://recettes/fil | 2 613 |
| lingot://recettes/direct | 2 740 |
| lingot://recettes/effets | 1 996 |
| lingot://recettes/lots | 1 999 |
| lingot://recettes/comptes | 1 789 |
| lingot://recettes/auth | 1 974 |
| lingot://recettes/gabarit-commun | 1 991 |
| lingot://recettes/exploitation | 4 036 |
| lingot://ref/vues | 5 664 |
| lingot://ref/actions | 2 748 |
| lingot://ref/acces | 7 065 |
| lingot://ref/api | 1 338 |
| lingot://ref/pages | 1 425 |
| lingot://ref/gabarits | 3 128 |
| lingot://recettes/api | 1 999 |
| lingot://recettes/api-contrat | 1 998 |
| lingot://recettes/pagination | 1 944 |
| lingot://recettes/formulaires | 2 151 |
| lingot://recettes/verifications | 1 857 |
| lingot://recettes/mentions | 1 832 |
| lingot://ref/expressions | 2 855 |

## Décisions de conception

- Compteurs (messages, abonnés, abonnements, « j'aime », réponses) tenus à l'écriture dans `profiles` et `posts` : lecture en O(1) même pour le compte aux 50 000 abonnés ; exacts car chaque action est une transaction et `let n = insert ... on conflict do nothing` compte les lignes réellement écrites. Non lues : `count(*)` borné au compte (pas de compteur à tenir à travers les cascades).
- Fil : table `timeline` écrite à la publication (recette `fil`), la diffusion aux abonnés `in batches`. Suivre recopie les 200 derniers messages du compte suivi ; ne plus suivre les retire.
- Réponse dont l'origine est supprimée : `reply_to ... on delete set null` + `is_reply` ; `reply_to_deleted = is_reply and reply_to is null`, sans écriture chez les autres.
- Mot de passe importé : `[auth] import_password_cost = "reduced"` (40 fois plus rapide ; la première connexion refait le hachage au coût entier).
- Codes d'erreur de l'API renommés par `[api.errors]` (`unauthenticated` → `unauthorized`, `invalid_param`/`invalid_cursor` → `invalid`).

## lingot check

| # | Heure | Résultat | Code | Correction proposée compilée telle quelle ? |
|---|---|---|---|---|
| 1 | 14:58 | ok (schéma seul) | | |
| 2 | 14:59 | échec (17) | E0301 ×17 (vue sans règle) | oui (règles ajoutées) |
| 3 | 14:59 | échec | E0405 (`returns one` sur generate_series) | oui (`limit 1`) |
| 4 | 14:59 | ok | | |
| 5 | 15:00 | échec (6) | E0305 ×5 (écriture d'une ligne d'autrui : compteurs), E0205 (`:uid` peut être null) | E0305 : oui (`unscoped (posts)` / `(profiles)`) ; E0205 : non, `coalesce` proposé, j'ai préféré `check :uid is not null else 'not_found' status 404` |
| 6 | 15:00 | échec | E0305 (follow) | oui |
| 7 | 15:00 | ok | | |
| 8 | 15:01 | échec (3) | E0520 ×2 (page sans `<h1>`), E0517 (`ui="form"` exige `[ui]`) | E0520 : oui (`sr-only`, classe déclarée dans app.css) ; E0517 : non, j'ai retiré `ui="form"` plutôt que d'ajouter `[ui]` (poids) |
| 9 | 15:01 | ok | | |
| 10 | 15:02 | échec (2) | E0505 (`params.post_id` lu par un partiel inclus ailleurs) | non : contourné par deux partiels |
| 11 | 15:02 | échec | E0120 (bloc `{{#if}}` ouvert dans un partiel, fermé dans un autre) | oui (restructuré) |
| 12 | 15:02 | ok | | |
| 13 | 15:04 | échec | E0212 (`limit => 50` littéral refusé dans un `load`) | non : vue dédiée `page 50` pour la page HTML, `page 20 max 100` pour l'API |
| 14 | 15:04 | ok | | |
| 15 | 15:10 | échec (2) | E0802 (argument d'effet peut être null) | oui (`check ... is not null` d'abord) |
| 16 | 15:10 | ok | | |

## Blocages

- **E-mail repris trop tard** (15:03 → 15:10, ~7 min perdues) : les reprises intégrées d'un `effect` s'espacent (10 s, 20 s, 40 s… jusqu'à 2 h). Mesuré : service revenu à 15:04:20, e-mail reçu à 15:09:17 (> 60 s exigées). Contournement : `retry 1` + table `outbox` + `then`/`else` + `schedule mail_retry every interval '2 seconds'` (une ligne échue par passage). Revérifié : panne, deux inscriptions, redémarrage de l'application, service revenu à 15:10:51, deux e-mails à 15:10:53 et 15:10:55, une fois chacun. Coût : la planification qui n'a rien à faire écrit `schedule mail_retry failed: idle` toutes les 2 s dans la sortie d'erreur (seul moyen trouvé de ne pas appeler `perform` sans ligne).
- Lecture de `/_lingot/jobs` : il faut `[operator]` (ajouté, jeton `OPS_TOKEN` facultatif).
- `lingot://recettes/gabarits` (2 213 octets) et `lingot://recettes/operateur` (1 996 octets) lus en plus.
| 17 | 15:17 | ok (timeline allégée) | | |

## Mesures et performance (grand jeu fabriqué d'après l'annexe C : 100 000 / 1 000 000 / 2 000 000 dont 50 000 vers user1 / 1 000 000)

- Premier import : conversion Python 33 s, `lingot import` 331 s (hachage réduit : 16 s), 6 min 06 au total, 8 Go de mémoire résidente au pic, base de 4,8 Go (20,8 millions de lignes de fil).
- **Blocage (~15 min)** : après l'import, chaque écriture coûtait ~800 ms (publier, aimer). `lingot compact` (113 s) les ramène à ~10 ms. `run.sh import` compacte désormais après l'import.
- Lecture à 64 connexions (client Python, lui-même goulet) : fil 6 200 req/s, p50 5,9 ms, p99 40 ms côté client ; côté serveur (journal de Lingot) p99 1,3 ms pour `/api/feed`, 0,24 ms pour `/u/…`. Démarrage à froid : 0,07 s ; mémoire du serveur : 17 Mo au démarrage, ~190 Mo après les essais de charge.
- Écriture : « j'aime » 617/s à 64 connexions. Publier : 70/s à 64 connexions (p50 ~1 s), 28/s à 4 connexions (p50 143 ms) : chaque publication écrit ~20 lignes de fil dispersées, et chaque ligne touchait 6 index (copie sur écriture de redb : la base a grossi de 2 Go en 700 publications). Décision : `timeline.post_id` et `author_id` sans `references`, sans `unique (owner, post_id)` (doublon impossible : les transactions sont sérialisées), un message supprimé sort du fil par la jointure. Mesure après ce changement : voir plus bas.
- Message du compte aux 50 000 abonnés : 201 en 114 ms ; 50 014 lignes de fil en 152 lots, en tête du fil d'un abonné quelques secondes après.

## Pause

- Arrêt demandé par le porteur du projet à 15:19 ; reprise à 16:01. La pause (42 min) n'est pas comptée dans la durée. Le second import du grand jeu, interrompu par l'arrêt, est relancé.
| 18 | 16:08 | échec | E0305 (essai : `timeline.owner` sans `references`) | oui (`unscoped (posts, auth_user)`), puis essai annulé : aucun gain mesuré |
| 19 | 16:09 | ok (retour au schéma précédent) | | |

## Suite des mesures (après la pause)

- Import du grand jeu avec le fil allégé : 3 min 37 (`lingot import` 173 s, compactage 6 s, 0 octet libéré), pic 4,2 Go, base 3,4 Go. Démarrage à froid 0,05 s.
- Publier : 50/s sur 1 connexion (p50 12 ms, p99 101 ms), 79/s à 64 connexions (p50 889 ms). Mêmes chiffres avec un cache de 3 Go (`LINGOT_CACHE_MB`) et sans l'index du compte : la diffusion dispersée coûte, pas le cache. Comptes sans abonné : 2 900/s, p50 19 ms.
- Compte aux 50 000 abonnés : 201 en 426 ms ; diffusion en 24 s (104 lots) : **écart** aux 5 s du cahier ; « j'aime » simultanés p99 508 ms (moins d'une seconde).
- Lecture à 64 connexions : fil 6 400/s, profil 5 900/s, message 6 100/s (p99 client 39 à 55 ms, le client Python étant le goulet ; p99 serveur ~1 ms). Mémoire après charge : 400 Mo.
- Service e-mail qui ne répond pas : tentatives toutes les ~14 s (Lingot attend ~10 s), service revenu à 16:02:14, e-mail à 16:02:17.
- Dossier propre (`git archive`) : `run.sh import` puis `run.sh start` avec `MAIL_URL` différente : e-mail reçu sur la nouvelle URL, connexion d'un compte importé.

## Vérifié par curl / client HTTP (petit jeu de 60 comptes, plusieurs comptes)

Inscription (erreurs : e-mail pris sans casse, majuscule dans l'identifiant, mot de passe court, identifiant pris, nom vide, identifiant trop court), connexion d'un compte importé, publication (retrait des blancs, balisage échappé, sauts de ligne gardés, 280 points de code acceptés, 281 refusés, vide refusé), suivre / ne plus suivre (compteurs, fil, bouton), aimer / ne plus aimer (notification retirée), répondre, notifications et « tout marquer comme lu », suppression (réponses « supprimé », redirection vers `/` depuis la page du message, 404 ensuite), suppression forgée d'un message d'autrui refusée, CSRF absent refusé (403), anonyme renvoyé à `/login` sur les pages protégées et les actions, 404 sur compte et message absents, pagination du fil (75 lignes, chacune une fois), lien `next-page` absent à exactement 20 lignes, recherche (casse, blancs, trop court, trop long, absente), API complète (codes 401/404/403/400 `invalid`, `limit` hors bornes, curseur forgé, `reply_to` absent, se suivre soi-même, idempotence), compteurs exacts sous 39 « j'aime » simultanés (dont 10 du même compte) et 35 abonnements simultanés, cookie `HttpOnly`, e-mail de bienvenue (en-têtes, corps), panne + redémarrage + retour.

## Bilan

- Fin : 2026-12-15 16:14. Durée de travail : 14:55 → 15:19 puis 16:01 → 16:14, soit ~37 min (pause de 42 min non comptée ; une grande part du temps a été de l'attente d'imports et de mesures).
- `lingot check` : 19 exécutions, 9 en échec.
- Documentation lue : ~108 Ko (liste des ressources et outils ~22 Ko, 25 ressources 85 798 octets).
- Fichiers écrits : 7 `.lingot`/configuration (5 `.lingot` 457 lignes, `lingot.toml` 23), 14 gabarits (200 lignes), 1 CSS (19 lignes), 0 JavaScript, `run.sh` (41 lignes), `import.py` (98 lignes, Python).
- `unscoped` : 6, tous pour des compteurs tenus à l'écriture sur la ligne d'un autre compte : `posts` (`like_count`, `reply_count` : create_post, delete_post, like_post, unlike_post) et `profiles` (`follower_count` : follow, unfollow).
