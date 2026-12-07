# Fil : cahier des charges d'un réseau social réduit

Troisième sujet d'épreuve de Lingot, après la liste de tâches et les réservations. Il vise ce que les deux premiers ne mesurent pas : de gros volumes, un fil d'actualité, des compteurs, des notifications, un appel vers l'extérieur.

Ce sujet n'a pas de suite d'acceptation cachée : il est jugé par une relecture, des essais à la main et une mesure de charge. Ses résultats ne se comparent donc pas à ceux des deux premiers.

## Comptes

- Inscription : adresse e-mail, mot de passe (8 caractères au moins), identifiant public (`handle` : 3 à 15 caractères parmi `a-z`, `0-9`, `_`, unique), nom affiché (1 à 50 caractères).
- Connexion, déconnexion. Jetons d'API pour l'API JSON.
- À l'inscription, un e-mail de bienvenue part par un service HTTP : `POST http://127.0.0.1:8099/mail`, corps JSON `{"to": ..., "template": "welcome", "handle": ...}`, en-tête `Authorization: Bearer <secret MAIL_KEY>`. Si le service est en panne, l'inscription réussit quand même et l'envoi est repris.

## Messages

- Publier un message de 1 à 280 caractères. Répondre à un message (la réponse est un message qui en cite un autre).
- Supprimer un de ses messages : ses réponses restent, ses « j'aime » et les notifications qui le citent disparaissent.
- Page d'un message : le message, puis ses réponses, les plus anciennes d'abord, par pages de 20.

## Abonnements

- Suivre un compte, ne plus le suivre. On ne se suit pas soi-même.
- Profil `/u/{handle}` : nom, nombre de messages, d'abonnés et d'abonnements, « je le suis » ou non, et ses messages, les plus récents d'abord, par pages de 20.
- Listes des abonnés et des abonnements d'un compte, par pages de 50.

## Fil d'accueil

- Les messages des comptes que je suis et les miens, les plus récents d'abord, par pages de 20, avec pour chacun : auteur, texte, date, nombre de « j'aime », nombre de réponses, « je l'aime » ou non.
- Le fil se met à jour sans rechargement quand un message arrive.
- Quand je suis un compte, ses messages passés entrent dans mon fil ; quand je ne le suis plus, ils en sortent. (Borne admise : ses 200 derniers messages.)

## « J'aime »

- Aimer un message, ne plus l'aimer. Une fois par compte et par message.

## Notifications

- Je reçois une notification quand un compte me suit, aime un de mes messages ou y répond. Jamais pour mes propres actes.
- Liste, les plus récentes d'abord, par pages de 20 ; nombre de non lues affiché sur toutes les pages ; « tout marquer comme lu ».

## Recherche

- Chercher un compte par le début de son identifiant (2 caractères au moins), 20 résultats au plus.

## API JSON

Les mêmes fonctions sous `/api/`, avec un jeton : publier, supprimer, suivre, ne plus suivre, aimer, ne plus aimer, fil, profil, messages d'un compte, notifications, recherche.

## Accès

- Tout demande une session, sauf l'inscription, la connexion, un profil et la page d'un message, qui sont publics.
- Personne ne publie, ne supprime, n'aime ni ne suit au nom d'un autre. Personne ne lit les notifications ni le fil d'un autre.

## Volumes et performance

Jeu de données : 100 000 comptes, 1 000 000 de messages, 2 000 000 d'abonnements. Un compte est suivi par 50 000 autres ; les autres suivent 20 comptes en moyenne. Fichiers CSV :

- `users.csv` : `id,email,password,handle,name`
- `posts.csv` : `id,author_id,reply_to,body,created_at`
- `follows.csv` : `follower_id,followee_id,created_at`
- `likes.csv` : `user_id,post_id,created_at`

Cibles, sur ce jeu, à 64 connexions : fil d'accueil, profil et page d'un message en moins de 20 ms au 99e centile ; publier un message en moins de 100 ms pour un compte ordinaire. Publier depuis le compte aux 50 000 abonnés ne doit ni échouer ni bloquer les autres écritures plus d'une seconde.

## Livraison

Un dossier `app/` (source Lingot), un `run.sh` (`import <dossier>` puis `start`, port 8080), et un fichier `LIVRAISON.md` : ce qui est fait, ce qui ne l'est pas, ce qui a été difficile ou impossible à écrire, et ce qui manquait dans la documentation.
