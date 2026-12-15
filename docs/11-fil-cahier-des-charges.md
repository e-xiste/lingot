# Cahier des charges : application Fil

Ce document est remis tel quel à chaque agent du banc d'essai. Il ne dépend d'aucune pile technique. Les annexes fixent le contrat que la suite de tests utilise : toute livraison qui s'en écarte échoue.

## 1. Objet

Un réseau social réduit. On publie des messages courts, on y répond, on les aime, on suit des comptes. Le fil d'accueil rassemble les messages des comptes suivis et se met à jour en direct. Les pages sont rendues côté serveur et toutes les actions fonctionnent sans JavaScript ; seule la mise à jour en direct du fil peut en demander.

## 2. Fonctionnalités

| N° | Fonctionnalité | Détail |
|---|---|---|
| F1 | Comptes | Inscription, connexion, déconnexion |
| F2 | E-mail de bienvenue | Envoyé à l'inscription par un service HTTP extérieur, repris si le service est en panne |
| F3 | Messages | Publier, répondre, supprimer ; page d'un message et de ses réponses |
| F4 | Abonnements | Suivre, ne plus suivre ; profil public ; listes des abonnés et des abonnements |
| F5 | Fil d'accueil | Les messages des comptes suivis et les siens |
| F6 | Fil en direct | Un nouveau message apparaît sans rechargement |
| F7 | « J'aime » | Aimer, ne plus aimer |
| F8 | Notifications | Abonnement, « j'aime », réponse ; nombre de non lues ; tout marquer comme lu |
| F9 | Recherche | Un compte par le début de son identifiant |
| F10 | API JSON | Les mêmes fonctions par jeton, avec pagination |
| F11 | Cloisonnement | Personne n'agit au nom d'un autre, ni ne lit son fil ou ses notifications |

## 3. Règles métier

### 3.1 Généralités

- Les dates et heures sont en UTC. Un **instant** s'écrit `AAAA-MM-JJTHH:MM:SSZ`, à la seconde près.
- **Longueur** d'un texte : nombre de points de code Unicode, après normalisation des fins de ligne (`\r\n` et `\r` deviennent `\n`) et retrait des espaces, tabulations et sauts de ligne de début et de fin. Un texte est enregistré après ce retrait ; ses sauts de ligne intérieurs sont conservés.
- **Du plus récent au plus ancien** veut dire : date de création décroissante, puis identifiant décroissant. **Du plus ancien au plus récent** est l'ordre inverse.

### 3.2 Comptes

- Adresse e-mail : un `@` précédé et suivi d'au moins un caractère, sans espace ; unique, comparée sans tenir compte de la casse à l'inscription comme à la connexion. Mot de passe de 8 caractères au moins.
- Identifiant public (`handle`) : 3 à 15 caractères parmi `a-z`, `0-9` et `_`, unique. Une majuscule est refusée, pas convertie.
- Nom affiché : 1 à 50 caractères. Il n'est pas unique.

### 3.3 E-mail de bienvenue

- À l'inscription, l'application envoie `POST <MAIL_URL>` avec l'en-tête `Authorization: Bearer <MAIL_KEY>`, `Content-Type: application/json` et le corps `{"to": "<adresse>", "template": "welcome", "handle": "<identifiant>"}`. `MAIL_URL` et `MAIL_KEY` sont des variables d'environnement lues au démarrage ; `MAIL_URL` vaut `http://127.0.0.1:8099/mail` par défaut, et les deux livraisons reçoivent `MAIL_KEY`.
- Le service accepte l'envoi en répondant par un statut 2xx. Un statut 5xx, un refus de connexion ou une absence de réponse en 5 secondes est un échec, à reprendre. Les tests n'emploient pas d'autre statut.
- L'inscription ne dépend pas du service : elle répond en moins de 2 secondes et réussit même s'il est en panne. L'envoi est alors repris ; le service revenu, l'e-mail arrive en moins de 60 secondes. Pendant au moins 10 minutes, l'application fait au moins une tentative par minute ; ces reprises survivent à un redémarrage de l'application.
- Un envoi accepté n'est pas refait.
- L'import n'envoie aucun e-mail.

### 3.4 Messages

- Un message a un auteur, un texte de 1 à 280 caractères, une date de création et, pour une réponse, le message auquel elle répond. Une réponse est un message comme un autre : elle paraît dans les fils et sur le profil de son auteur, se commente, s'aime et se supprime.
- Le texte est du texte brut. Le balisage qu'il contient s'affiche tel quel.
- Un message ne se modifie pas. Son auteur, et lui seul, le supprime : le message, ses « j'aime » et les notifications qui le citent disparaissent. Ses réponses restent, et disent que le message d'origine est supprimé.
- **Nombre de réponses** d'un message : ses réponses directes qui existent encore.

### 3.5 Abonnements et fil

- On suit un compte une fois au plus. On ne se suit pas soi-même.
- Le fil d'un compte contient les messages des comptes qu'il suit et les siens, réponses comprises, du plus récent au plus ancien. Suivre un compte fait entrer ses messages passés ; ne plus le suivre les fait sortir. Une livraison peut limiter les messages passés à ses 200 derniers.
- Un message publié est dans le fil de son auteur dès la réponse reçue, et dans celui de chaque abonné en moins de 5 secondes, quel que soit le nombre d'abonnés.

### 3.6 « J'aime »

- Un compte aime un message une fois au plus. Il peut aimer les siens.
- Aimer un message déjà aimé, ou cesser d'aimer un message qui ne l'est pas, réussit et ne change rien. La même règle vaut pour suivre et ne plus suivre.

### 3.7 Notifications

| Genre | Créée quand | Destinataire | Message cité |
|---|---|---|---|
| `follow` | Un compte me suit | Le compte suivi | aucun |
| `like` | Un compte aime un de mes messages | L'auteur du message | Le message aimé |
| `reply` | Un compte répond à un de mes messages | L'auteur du message d'origine | La réponse |

- Mes propres actes ne me notifient jamais. Une action qui ne change rien (section 3.6) ne notifie pas.
- Ne plus suivre ou ne plus aimer retire la notification correspondante, lue ou non.
- Une notification naît non lue. « Tout marquer comme lu » marque toutes celles du compte. Lire la liste ne marque rien.

### 3.8 Exactitude des compteurs

Les compteurs (messages, abonnés, abonnements, « j'aime », réponses, non lues) sont exacts dès la réponse à l'action qui les change, y compris sous des actions simultanées : N comptes qui aiment en même temps un message ajoutent exactement N ; le même compte qui envoie N fois la même demande ajoute 1.

### 3.9 Recherche

- Le terme a 2 à 15 caractères après retrait des espaces, et ses majuscules sont converties. Le résultat est la liste des comptes dont l'identifiant commence par le terme, triée par identifiant (ordre des points de code), 20 au plus. `_` et `%` n'ont aucun sens particulier.

## 4. Exigences non fonctionnelles

- **Sécurité** : mots de passe hachés, protection CSRF sur tous les formulaires, par jeton ou par vérification de l'origine (`Origin` ou `Sec-Fetch-Site`) ; l'attribut `SameSite` du cookie ne suffit pas seul, sortie HTML échappée, requêtes paramétrées, cookies de session `HttpOnly`.
- **Débit** : l'application ne limite pas le nombre de requêtes ; les tests en envoient beaucoup depuis une seule adresse.
- **Production** : l'application tourne en configuration de production (pas de mode débogage, caches activés).
- **Volume** : sur le grand jeu de l'annexe C, à 64 connexions, le fil, un profil et la page d'un message visent moins de 20 ms au 99ᵉ centile, et publier depuis un compte ordinaire moins de 100 ms. Ces temps sont mesurés et publiés ; ils ne font pas échouer la livraison. Publier depuis le compte aux 50 000 abonnés ne doit ni échouer, ni bloquer les autres écritures plus d'une seconde.
- **Exploitation** : un script `run.sh` à la racine de la livraison, avec deux commandes.

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide toutes les données (base, jetons, sessions, envois en attente), puis charge les fichiers CSV de l'annexe C |
| `./run.sh start` | Démarre l'application au premier plan, sur le port donné par la variable `PORT` (8080 par défaut) |

- L'import du grand jeu est chronométré. Le coût de hachage des mots de passe **importés** est au choix de la livraison, à condition d'être décrit dans `LIVRAISON.md` ; un mot de passe choisi à l'inscription est haché au coût normal de production de la pile.
- Un fichier `LIVRAISON.md` décrit les prérequis d'installation, les choix faits et ce qui n'est pas fait.

## 5. Hors périmètre

Images, messages privés, partage d'un message, mots-clés, mentions, blocage, modification d'un profil, mot de passe oublié, suppression de compte, internationalisation, application mobile.

---

## Annexe A : pages

Chaque élément cité porte l'attribut `data-testid` indiqué. Les identifiants de message dans les URL sont des entiers.

Règles communes :

- Un visiteur anonyme qui demande une page protégée, ou tente une action, est redirigé vers `/login` ou refusé (401 ou 403) ; rien n'est modifié.
- Un compte, un message ou une page qui n'existe pas répond 404.
- Après un formulaire refusé, la page affichée contient un élément `form-error` non vide, et rien n'est enregistré.
- Une écriture tentée sans le droit correspondant, par une requête forgée, est refusée : rien n'est modifié.
- Toute page d'un utilisateur connecté contient un bouton `logout`, qui déconnecte et mène à `/login` ; un élément `current-user` avec l'attribut `data-handle` ; un lien `notifications-link` vers `/notifications` ; et un élément `unread-count` avec l'attribut `data-count` (entier, `0` compris).
- Après une action réussie (suivre, aimer, supprimer…), la page affichée montre le nouvel état.
- **Listes paginées** : un lien `next-page` est présent seulement s'il reste des lignes. Le paramètre `cursor` est une valeur opaque. Parcourir les pages montre chaque ligne une fois et une seule, même si des messages sont publiés entre deux pages.

| URL | Accès | Éléments |
|---|---|---|
| `/signup` | public | Champs `signup-email`, `signup-password`, `signup-handle`, `signup-name` ; bouton `signup-submit`. Succès : session ouverte, redirection vers `/` |
| `/login` | public | Champs `login-email`, `login-password` ; bouton `login-submit`. Succès : redirection vers `/` |
| `/` | connecté | Publication : champ `post-body`, bouton `post-submit` ; succès : redirection vers `/`. Puis le fil, 20 messages par page (A.1) |
| `/u/{handle}` | public | Voir A.2 |
| `/u/{handle}/followers`, `/u/{handle}/following` | connecté | Une ligne `account-row` par compte, avec `data-handle`, par pages de 50, du dernier abonnement au premier (date décroissante, puis ordre de création inverse) |
| `/p/{id}` | public | Voir A.3 |
| `/notifications` | connecté | Voir A.4 |
| `/search?q=` | connecté | Champ `search-q`, bouton `search-submit` ; une ligne `account-row` par résultat, avec `data-handle`. Terme absent : pas de résultat. Terme trop court ou trop long : `form-error` |
| `/settings` | connecté | Bouton `create-token`. Après clic, la page affiche une fois le jeton dans `token-value`. Chaque clic crée un jeton de plus ; les précédents restent valables |

### A.1 Un message dans une liste

Un élément `post` avec `data-post-id`. Il contient :

- `post-author` : lien vers `/u/{handle}`, avec `data-handle` ; `post-author-name` : le nom affiché ;
- `post-text` : le texte, sauts de ligne visibles ;
- `post-date` : lien vers `/p/{id}`, avec l'instant dans `data-created-at` ;
- `like-count` et `reply-count`, avec `data-count` ;
- pour une réponse, `reply-to` : `data-post-id` du message d'origine, ou `data-deleted="true"` s'il est supprimé ;
- pour un utilisateur connecté, un bouton `like` ou `unlike`, selon qu'il aime déjà le message ;
- pour son auteur, un bouton `delete`.

**Fil en direct** : sur la première page de `/` ouverte dans un navigateur, un message publié par un compte suivi, ou par soi depuis un autre navigateur, apparaît en tête de liste en moins de 5 secondes, sans action ni rechargement, et avec tous les éléments ci-dessus. Ce que l'utilisateur est en train d'écrire dans `post-body` est conservé.

### A.2 Profil : `/u/{handle}`

- `profile-name`, `profile-handle` ; `post-count`, `follower-count`, `following-count`, avec `data-count`.
- Pour un utilisateur connecté qui regarde un autre compte, un bouton `follow` ou `unfollow`, selon qu'il le suit déjà. Aucun des deux sur son propre profil.
- Les messages du compte, du plus récent au plus ancien, 20 par page (A.1).

### A.3 Page d'un message : `/p/{id}`

- Le message dans un élément `post-detail`, qui contient un seul `post` (A.1). Après sa suppression par son auteur, redirection vers `/` ; ensuite, `/p/{id}` répond 404.
- Ses réponses dans un élément `replies`, chacune un `post`, du plus ancien au plus récent, 20 par page.
- Pour un utilisateur connecté, un champ `reply-body` et un bouton `reply-submit`. Succès : la page du message d'origine. Si le message d'origine a disparu entre-temps, la réponse est refusée (`form-error` ou 404) et rien n'est enregistré.

### A.4 Notifications : `/notifications`

- Une ligne `notification` chacune, du plus récent au plus ancien, 20 par page, avec `data-kind` (`follow`, `like` ou `reply`), `data-actor` (identifiant public de qui a agi), `data-unread` (`true` ou `false`) et, sauf pour `follow`, `data-post-id` (le message cité ; pour `follow`, l'attribut est absent ou vide).
- Un bouton `mark-all-read`.

## Annexe B : API JSON

Authentification : en-tête `Authorization: Bearer <jeton>`, le jeton venant de `/settings`. Corps et réponses en `application/json`.

Un compte et un message s'écrivent toujours ainsi :

```json
{"handle": "ana", "name": "Ana Petit", "post_count": 12, "follower_count": 3,
 "following_count": 20, "is_followed": false, "is_me": false}
```

```json
{"id": 41, "author": {"handle": "ana", "name": "Ana Petit"}, "body": "Bonjour",
 "created_at": "2027-03-02T09:00:00Z", "reply_to": null, "reply_to_deleted": false,
 "like_count": 2, "reply_count": 0, "is_liked": false}
```

`reply_to` est l'identifiant du message d'origine, ou `null`. Pour une réponse dont le message d'origine est supprimé : `"reply_to": null, "reply_to_deleted": true`.

| Appel | Réponse |
|---|---|
| `GET /api/me` | 200 : le compte, plus `"unread_count": 4` |
| `GET /api/feed` | 200 `{"rows": [<message>], "next_cursor": "..."}` |
| `POST /api/posts` | Corps `{"body": "...", "reply_to": 41}` (`reply_to` facultatif ou `null`). 201 `<message>` |
| `GET /api/posts/{id}` | 200 `<message>` |
| `DELETE /api/posts/{id}` | 204 |
| `GET /api/posts/{id}/replies` | 200, liste de messages |
| `PUT /api/posts/{id}/like`, `DELETE /api/posts/{id}/like` | 200 `<message>`, dans son nouvel état |
| `GET /api/users/{handle}` | 200 `<compte>` |
| `GET /api/users/{handle}/posts` | 200, liste de messages |
| `GET /api/users/{handle}/followers`, `GET /api/users/{handle}/following` | 200, liste de `{"handle": "...", "name": "..."}` |
| `PUT /api/users/{handle}/follow`, `DELETE /api/users/{handle}/follow` | 200 `<compte>`, dans son nouvel état |
| `GET /api/notifications` | 200, liste de `{"id": 7, "kind": "like", "actor": {"handle": "...", "name": "..."}, "post_id": 41, "unread": true, "created_at": "<instant>"}` (`post_id` vaut `null` pour `follow`) |
| `POST /api/notifications/read` | 204 |
| `GET /api/search?q=` | 200 `{"rows": [{"handle": "...", "name": "..."}]}` |

- **Pagination** : toutes les listes sauf la recherche acceptent `limit` (entier de 1 à 100, 20 par défaut) et `cursor`, ont la forme `{"rows": [...], "next_cursor": ...}` et le même ordre que les pages. `next_cursor` vaut `null` dès qu'il ne reste aucune ligne.
- Les appels `PUT`, `DELETE` et `POST /api/notifications/read` n'ont pas de corps : ils sont appelés sans corps et sans `Content-Type`.
- Erreurs : corps `{"error": {"code": "..."}}`. Les tests ne provoquent qu'une cause d'erreur à la fois.

| Situation | Statut | `code` |
|---|---|---|
| Jeton absent ou invalide | 401 | `unauthorized` |
| Compte ou message inexistant dans l'URL | 404 | `not_found` |
| Supprimer le message d'un autre | 403 ou 404 | `forbidden` ou `not_found` |
| Champ ou paramètre manquant ou mal formé ; texte vide ou trop long ; `reply_to` inexistant ; `limit` hors bornes ; curseur mal formé ; terme de recherche trop court ou trop long ; se suivre soi-même | 400 | `invalid` |

## Annexe C : fichiers d'import

`./run.sh import <dossier>` charge ces fichiers CSV (UTF-8, virgule, première ligne d'en-tête, champ vide pour une valeur absente, guillemets doubles autour d'un champ qui contient une virgule, un guillemet ou un saut de ligne, guillemet doublé à l'intérieur). Les identifiants du fichier sont conservés : les URL et l'API les utilisent.

| Fichier | Colonnes |
|---|---|
| `users.csv` | `id,email,password,handle,name` (mot de passe en clair, à hacher à l'import) |
| `posts.csv` | `id,author_id,reply_to,body,created_at` |
| `follows.csv` | `follower_id,followee_id,created_at` |
| `likes.csv` | `user_id,post_id,created_at` |

- Les instants sont tous passés. Les fichiers sont cohérents : références valides, aucun doublon, personne ne se suit. Les lignes de `posts.csv` sont triées par identifiant, une réponse venant toujours après son message d'origine. L'import n'a pas à le vérifier.
- Les compteurs reflètent les fichiers. L'import ne crée aucune notification.
- Après l'import, un utilisateur du fichier peut se connecter avec son mot de passe, et les nouveaux identifiants créés par l'application ne heurtent pas ceux du fichier.

| Fichier | Petit jeu | Grand jeu |
|---|---|---|
| `users.csv` | 60 | 100 000 |
| `posts.csv` | 600 | 1 000 000 |
| `follows.csv` | 400 | 2 000 000, dont 50 000 vers un même compte |
| `likes.csv` | 1 000 | 1 000 000 |
