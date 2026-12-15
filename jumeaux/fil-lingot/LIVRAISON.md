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

- `import` supprime `data/fil.redb` (base, sessions, jetons, envois en attente : tout est dans ce fichier), convertit les CSV (`import.py`) puis appelle `lingot import`.
- `start` lance `lingot serve` (mode production) au premier plan. `MAIL_KEY` est passée à Lingot sous le nom `LINGOT_SECRET_MAIL_KEY`. Si `MAIL_URL` diffère de `http://127.0.0.1:8099/mail`, l'application est recopiée dans `data/app-run/` avec cette URL (voir « Manques de Lingot »).
- Les données restent dans `data/` (hors git).

## Choix

- **Hachage des mots de passe importés** : `[auth] import_password_cost = "reduced"`, 40 fois moins coûteux que le coût normal (30 ms de processeur par compte au coût entier, soit 50 minutes de processeur pour 100 000 comptes). La première connexion réussie de chaque compte importé refait son hachage au coût entier. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot.
- **Fil** : table `timeline` écrite à la publication (une ligne par lecteur). La diffusion aux abonnés se fait `in batches` : 1 000 lignes dans la transaction, le reste par lots de 1 000 après la réponse, sans retenir les autres écritures (compte aux 50 000 abonnés). Suivre un compte recopie ses **200 derniers messages** (limite permise par 3.5) ; ne plus le suivre les retire. L'import écrit le fil de chacun de la même façon (ses messages + les 200 derniers de chaque compte suivi).
- **Compteurs** tenus à l'écriture (`post_count`, `follower_count`, `following_count`, `like_count`, `reply_count`), dans la même transaction que l'action, incrémentés du nombre de lignes réellement écrites (`let n = insert ... on conflict do nothing`) : exacts sous concurrence, lecture en O(1). Non lues : `count(*)` borné à l'index `(user_id, unread)` du compte.
- **Réponse dont l'origine est supprimée** : `reply_to ... on delete set null` + `is_reply` ; `reply_to_deleted` se déduit sans écrire chez les autres.
- **Suppression d'un message** : ses « j'aime », ses notifications et ses lignes de fil partent par cascade.
- **Codes d'erreur de l'API** : ceux de Lingot renommés par `[api.errors]` (`unauthenticated` → `unauthorized`, `invalid_param`, `invalid_cursor`, `invalid_json`, `bad_query` → `invalid`) ; les `check` de l'application rendent `invalid`, `not_found` (404), `forbidden` (403).
- **Fil en direct** : attribut `lingot-live` sur la liste du fil (script de Lingot, 2,7 Ko, servi seulement sur `/`). Le formulaire de publication est hors de la zone : la saisie est conservée.
- **Pas de `[ui]`** (composants et Tailwind de Lingot) : une feuille `app.css` de 1,3 Ko suffit.

## Écarts connus au cahier

Voir aussi la section « Vérifié » plus bas.

## Manques de Lingot rencontrés

- **URL d'un effet littérale** : `effect` exige une URL écrite dans la source ; `MAIL_URL` ne peut pas être lue à l'exécution. Contournement : `run.sh start` recopie l'application avec l'URL donnée quand elle diffère du défaut.
- **Reprises de l'e-mail** : les reprises de Lingot vont de 10 s à 2 h (croissantes). Après une panne longue du service (plus de quelques minutes), la reprise suivante peut tomber plus de 60 s après le retour du service ; le cahier demande moins de 60 s. Pas de réglage de l'intervalle maximal trouvé dans la documentation.
- **Taille de page littérale** : un `load` ne peut pas passer `limit => 50` ; il a fallu deux vues (page HTML de 50, API de 20 par défaut).
- **Partiel** : un partiel ne peut ni lire un paramètre que toutes les pages qui l'incluent n'ont pas, ni recevoir un drapeau littéral ; deux partiels pour le bouton « supprimer » qui ramène à `/` depuis la page d'un message.
