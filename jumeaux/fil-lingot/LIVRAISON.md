# Livraison : Fil, écrit avec Lingot

## Prérequis

- Le binaire `lingot` (ici `lingot-e460cd6`), désigné par la variable `LINGOT` (défaut : `lingot` du `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seule) : il convertit les CSV de l'annexe C en un CSV par table avant `lingot import`.
- `bash`, `sed`, `cp`.

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import <dossier>   # vide data/ puis charge users.csv, posts.csv, follows.csv, likes.csv
LINGOT=/chemin/lingot PORT=8080 MAIL_KEY=... ./run.sh start
```

- `import` supprime `data/fil.redb` (base, sessions, jetons, envois en attente : tout est dans ce fichier), convertit les CSV (`import.py`), appelle `lingot import`, puis `lingot compact`.
- `start` lance `lingot serve` (mode production) au premier plan. `MAIL_KEY` est passée à Lingot sous le nom `LINGOT_SECRET_MAIL_KEY`. Si `MAIL_URL` diffère de `http://127.0.0.1:8099/mail`, l'application est recopiée dans `data/app-run/` avec cette URL (voir « Manques de Lingot »).
- Les données restent dans `data/` (hors git).

## Choix

- **Hachage des mots de passe importés** : `[auth] import_password_cost = "reduced"`, 40 fois moins coûteux que le coût normal (30 ms de processeur par compte au coût entier, soit 50 minutes de processeur pour 100 000 comptes). La première connexion réussie de chaque compte importé refait son hachage au coût entier. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot.
- **E-mail de bienvenue** : l'inscription écrit une ligne `outbox` et lance l'effet `welcome` (une tentative, `retry 1`). Réponse 2xx : `then mail_sent` marque la ligne envoyée (jamais refaite). Échec : `else mail_failed` la rend échue 3 s plus tard ; une action planifiée (`schedule mail_retry every interval '2 seconds'`) relance la plus ancienne ligne échue. Les reprises n'ont pas de fin (au-delà des 10 minutes exigées) et survivent au redémarrage (tout est en base). Vérifié : service en panne, inscriptions en 24 ms, application redémarrée, service revenu : e-mails reçus 2 à 4 s après, une fois chacun ; service qui ne répond pas : tentative abandonnée par Lingot au bout d'environ 10 s, puis reprise.
- **Fil** : table `timeline` écrite à la publication (une ligne par lecteur). La diffusion aux abonnés se fait `in batches` : 1 000 lignes dans la transaction, le reste par lots de 1 000 après la réponse, sans retenir les autres écritures (compte aux 50 000 abonnés). Suivre un compte recopie ses **200 derniers messages** (limite permise par 3.5) ; ne plus le suivre les retire. L'import écrit le fil de chacun de la même façon (ses messages + les 200 derniers de chaque compte suivi).
- `timeline` n'a que trois index (clé, compte, tri) : `post_id` et `author_id` sans `references`, pas de `unique` ; un message supprimé sort du fil par la jointure avec `posts` (ses lignes de fil restent, invisibles).
- **Compteurs** tenus à l'écriture (`post_count`, `follower_count`, `following_count`, `like_count`, `reply_count`), dans la même transaction que l'action, incrémentés du nombre de lignes réellement écrites (`let n = insert ... on conflict do nothing`) : exacts sous concurrence, lecture en O(1). Non lues : `count(*)` borné à l'index `(user_id, unread)` du compte.
- **Réponse dont l'origine est supprimée** : `reply_to ... on delete set null` + `is_reply` ; `reply_to_deleted` se déduit sans écrire chez les autres.
- **Suppression d'un message** : ses « j'aime », ses notifications et ses lignes de fil partent par cascade.
- **Codes d'erreur de l'API** : ceux de Lingot renommés par `[api.errors]` (`unauthenticated` → `unauthorized`, `invalid_param`, `invalid_cursor`, `invalid_json`, `bad_query` → `invalid`) ; les `check` de l'application rendent `invalid`, `not_found` (404), `forbidden` (403).
- **Fil en direct** : attribut `lingot-live` sur la liste du fil (script de Lingot, 2,7 Ko, servi seulement sur `/`). Le formulaire de publication est hors de la zone : la saisie est conservée.
- **Pas de `[ui]`** (composants et Tailwind de Lingot) : une feuille `app.css` de 1,3 Ko suffit.

## Mesures (machine de 4 cœurs, grand jeu fabriqué d'après l'annexe C)

- Import du grand jeu : 3 min 15 à 3 min 37 (conversion Python ~35 s, `lingot import` 155 à 173 s dont 16 s de hachage réduit, compactage 6 s), pic de 4,2 Go de mémoire, base de 3,4 Go (20,8 millions de lignes de fil).
- Démarrage à froid : 0,05 s ; mémoire du serveur : 17 Mo au repos, ~400 Mo après les essais de charge.
- Lecture à 64 connexions (client Python, lui-même le goulet) : ~6 000 req/s pour le fil, un profil, un message ; p99 de 39 à 55 ms vu du client, p99 de 1,3 ms vu du serveur pour `/api/feed`.
- Publier : 12 ms au p50 sur une connexion (p99 100 ms) ; à 64 connexions, ~80 publications/s, p50 ~850 ms. Sans abonnés : 2 900/s, p50 19 ms. Le coût est la diffusion (~20 lignes de fil par message, dispersées dans un index de 20 millions de lignes).
- Poids : `/` 27 Ko de HTML (20 messages, jetons CSRF des boutons), `/u/…` 16 Ko, `/p/…` 5 Ko ; `app.css` 1,3 Ko ; script du direct 2,7 Ko, sur `/` seulement.

## Écarts connus au cahier

- **Compte aux 50 000 abonnés** : la publication répond 201 (110 à 430 ms) et ne bloque pas les autres écritures plus d'une seconde (« j'aime » simultanés : p99 0,5 s), mais la diffusion à tous les abonnés dure **~24 s** (104 lots), au-delà des 5 s exigées par 3.5. Les 1 000 premiers abonnés l'ont dès la réponse.
- **Publier à 64 connexions simultanées** : au-delà des 100 ms visées (p50 ~850 ms), voir Mesures.
- Le fil d'un compte importé contient ses messages et les 200 derniers de chaque compte suivi (le jeu fourni n'atteint pas ce plafond en moyenne).
- Lingot abandonne un envoi sans réponse après ~10 s et non 5 s ; l'envoi est repris ensuite.
- Le code d'erreur d'un formulaire refusé est affiché tel quel (`handle_invalid`, `invalid_credentials`…) dans `form-error`.

## Non vérifié

- Le fil en direct dans un vrai navigateur : vérifié seulement le signal (`/_lingot/live` émet `data:` 1 s après une publication) et le script de Lingot (relit la page et remplace la zone ; le formulaire de publication est hors de la zone).
- Les mesures sous un outil de charge natif : seul un client Python était disponible.

## Manques de Lingot rencontrés

- **Reprises d'un effet trop espacées** : les reprises intégrées s'allongent jusqu'à 2 h ; mesuré : service revenu, e-mail reçu 5 min après. Contournement par `outbox` et `schedule` (voir Choix) ; la planification sans travail écrit `schedule mail_retry failed: idle` toutes les 2 s dans la sortie d'erreur, faute de `perform` conditionnel.
- **Lenteur après un gros import** : sans `lingot compact`, chaque écriture coûtait ~800 ms juste après l'import (observé une fois ; le second import n'a rien libéré au compactage).
- **Débit d'écriture du fil** : ~2 000 lignes de fil par seconde ; le modèle « fil écrit à la publication » (seul paginable en Lingot, recette `fil`) ne tient pas les 5 s pour 50 000 abonnés.
- **URL d'un effet littérale** : `effect` exige une URL écrite dans la source ; `MAIL_URL` ne peut pas être lue à l'exécution. Contournement : `run.sh start` recopie l'application avec l'URL donnée quand elle diffère du défaut.
- **Taille de page littérale** : un `load` ne peut pas passer `limit => 50` ; il a fallu deux vues (page HTML de 50, API de 20 par défaut).
- **Partiel** : un partiel ne peut ni lire un paramètre que toutes les pages qui l'incluent n'ont pas, ni recevoir un drapeau littéral ; deux partiels pour le bouton « supprimer » qui ramène à `/` depuis la page d'un message.
