# Fil en Lingot : livraison de l'agent A (v01)

## Prérequis

- Le binaire Lingot (`lingot-a256fea`), donné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seule) : `run.sh import` convertit les CSV de l'annexe C en un CSV par table Lingot.
- Rien d'autre : pas de base externe, pas de Node, pas de compilation.

## Commandes

```sh
LINGOT=/chemin/lingot-a256fea ./run.sh import <dossier>   # vide data/ puis charge users, posts, follows, likes
LINGOT=/chemin/lingot-a256fea PORT=8080 MAIL_KEY=... ./run.sh start   # premier plan, production
```

- `import` supprime `data/fil.redb` (base, sessions, jetons, envois en attente : tout est dans ce fichier), convertit les CSV dans un dossier temporaire de `data/`, puis `lingot import`. Aucun e-mail n'est envoyé.
- `start` lit `PORT` (8080), `MAIL_URL` (`http://127.0.0.1:8099/mail`, doit finir par `/mail`) et `MAIL_KEY`. Il les passe à Lingot sous les noms qu'il attend : `LINGOT_ORIGIN_MAIL` (l'URL sans `/mail`) et `LINGOT_SECRET_MAIL_KEY`. Un jeton opérateur aléatoire (`FIL_OPERATOR_TOKEN`) est tiré à chaque démarrage : aucune route opérateur n'est exposée.
- Les données vivent dans `data/` à côté de `run.sh` (hors git).

## Coût du hachage des mots de passe importés

`[auth] import_password_cost = "reduced"` : les mots de passe du fichier sont hachés à l'import à un coût réduit (40 fois plus rapide que le coût normal), puis **re-hachés au coût normal à la première connexion réussie** de chaque compte. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot. Sur cette machine (4 cœurs), 100 000 comptes : 16 s de hachage ; import complet du grand jeu : 55 s (conversion Python ~6 s, `lingot import` 49 s).

## Choix

- **Fil tiré, pas poussé** : chaque compte se suit lui-même (ligne `follows.own = true`, créée à l'inscription et à l'import, cachée des listes et des compteurs). Le fil est une page fusionnée follows → posts sur l'index `(author_id, created_at desc, id desc)` : publier écrit une ligne, quel que soit le nombre d'abonnés (compte aux 50 000 abonnés compris), et le message est dans tous les fils dès la réponse. Suivre fait entrer tout l'historique du compte suivi (pas de limite à 200).
- **Compteurs exacts sans compteur tenu** : `like_count`, `reply_count`, `post_count`, `follower_count`, `following_count`, `unread_count` sont des `count(*)` lus sur des index comptés de Lingot (`CountedRange`, une lecture par valeur) : exacts sous concurrence (vérifié : 30 comptes qui aiment en même temps + 30 fois la même demande d'un compte = +31), et rien à calculer à l'import.
- **Idempotence** : contraintes `unique` + `on conflict do nothing` ; la notification n'est écrite que si la ligne l'a été (`let n = insert ...` puis `where :n = 1`). Ne plus suivre / ne plus aimer supprime la notification correspondante.
- **Message supprimé** : `reply_to ... on delete set null` et une colonne `is_reply` ; `reply_to_deleted` = réponse dont le parent n'existe plus. Les « j'aime » et notifications du message partent en cascade.
- **Fil en direct** : attribut `lingot-live` sur la zone du fil (script de Lingot, ~2,7 Ko) ; le formulaire de publication est hors zone, sa saisie est conservée. Vérifié dans Chrome headless : message d'un compte suivi en tête en ~0,1 s.
- **API** : vues `*_api` à règle `authenticated` pour que toute route exige le jeton (une vue `public` exposée répondrait sans jeton) ; forme exacte de l'annexe B (`columns` + objets imbriqués). Codes de Lingot renommés dans `[api.errors]` : `invalid_param`, `invalid_cursor`, `invalid_json`, `bad_query` → `invalid` ; `unauthenticated` → `unauthorized`.
- **E-mail** : `effect` Lingot (file en base, survit au redémarrage, `Idempotency-Key`), `retry 20 every 30 s`, puis une seconde salve de 20 par l'`else` (action opérateur qui refait `perform`) : au moins 20 minutes de reprises, une toutes les 30 s (40 s quand le service ne répond pas : délai d'attente de Lingot ~10 s). Vérifié : service en panne, redémarrage de l'application pendant les reprises, retour du service, e-mail reçu en < 30 s, pas renvoyé ensuite.
- **Sécurité** : jeton CSRF et contrôle de l'origine de Lingot sur tous les formulaires ; cookie de session `HttpOnly; SameSite=Lax` ; CSP `default-src 'self'` ; sortie échappée ; aucune requête construite. Limites de Lingot relevées au maximum permis (1000/min) pour la connexion et l'inscription.
- **Recherche** : `starts_with` sur l'index unique de `handle` (`scan (profiles)`), 21 lignes lues au plus.

## Écarts connus et limites

- Connecté, le curseur des listes (profil, réponses, fil) ne sert qu'à la session qui l'a reçu (Lingot) ; anonyme, il sert à tout visiteur.
- `GET /api/posts/abc` (identifiant non entier) répond 400 `invalid`, pas 404 ; un `/p/abc` HTML répond bien 404.
- Les erreurs d'API de Lingot portent parfois des clés en plus dans `error` (`param`, `expected`), à côté de `code`.
- Le délai d'attente d'un envoi d'e-mail est celui de Lingot (~10 s), pas 5 s : une absence de réponse est bien traitée en échec et reprise, mais 10 s plus tard.
- Plafond des tentatives de connexion et d'inscription : 1000 par minute et par client (maximum que Lingot accepte) ; au-delà, `rate_limited`.
- `MAIL_URL` doit finir par `/mail` (l'URL d'un `effect` est littérale ; seule l'origine se règle).
- L'e-mail de bienvenue porte l'adresse telle que saisie (la casse n'est pas changée) ; la base la garde en minuscules.

## Manques de Lingot rencontrés

- Bornes de `login_attempts_per_minute` / `signups_per_minute` à 1000 : une application qui ne doit pas limiter le débit (exigence du cahier) ne peut pas lever la limite.
- L'URL d'un `effect` ne se règle que par son origine : un chemin complet venu de l'environnement (`MAIL_URL`) demande un découpage dans `run.sh`, et `{origin:X}` seul ajoute un `/` final.
- Délai d'attente des effets non réglable (pas de `timeout 5 seconds`).
