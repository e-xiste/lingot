# Cahier des charges : application Notes

Ce document est remis tel quel à chaque agent du banc d'essai. Il ne dépend d'aucune pile technique. Les annexes fixent le contrat que la suite de tests utilise : toute livraison qui s'en écarte échoue.

## 1. Objet

Des carnets de notes partagés. Un compte crée des carnets, y invite d'autres comptes avec un rôle, et chaque membre lit ou écrit des notes selon ce rôle. Une note garde l'historique de ses versions, porte des mots-clés, une date de rappel et des pièces jointes. Les pages sont rendues côté serveur et toutes les actions fonctionnent sans JavaScript.

## 2. Fonctionnalités

| N° | Fonctionnalité | Détail |
|---|---|---|
| F1 | Comptes | Inscription, connexion, déconnexion |
| F2 | Carnets | Créer, renommer, supprimer ; liste de mes carnets avec mon rôle |
| F3 | Membres | Inviter un compte avec un rôle, changer son rôle, le retirer ; quitter un carnet ; transférer la propriété |
| F4 | Notes | Créer, lire, modifier, supprimer |
| F5 | Versions | Historique des versions d'une note, lecture d'une ancienne version, restauration ; une modification concurrente est détectée et refusée |
| F6 | Classement | Épingler une note ; mots-clés ; filtrer un carnet par épingle et par mot-clé |
| F7 | Rappels | Une date de rappel par note ; la liste de mes rappels, tous carnets confondus |
| F8 | Recherche | Les notes qui contiennent tous les mots cherchés, dans tous mes carnets |
| F9 | Pièces jointes | Joindre des fichiers à une note, les télécharger, les retirer |
| F10 | API JSON | Les mêmes fonctions par jeton, pièces jointes exceptées, avec pagination |
| F11 | Cloisonnement | Personne ne lit ni n'écrit dans un carnet dont il n'est pas membre, ni au-delà de son rôle |

## 3. Règles métier

### 3.1 Généralités

- Les dates et heures sont en UTC. Un **instant** s'écrit `AAAA-MM-JJTHH:MM:SSZ`, à la seconde près ; une **date** s'écrit `AAAA-MM-JJ`. « Aujourd'hui » est la date UTC courante.
- **Longueur** d'un texte : nombre de points de code Unicode, après normalisation des fins de ligne (`\r\n` et `\r` deviennent `\n`) et retrait des espaces, tabulations et sauts de ligne de début et de fin. Un texte est enregistré après ce retrait ; ses sauts de ligne intérieurs sont conservés.
- **Minuscules** : conversion Unicode simple, caractère par caractère (`É` devient `é`) ; les accents ne sont pas retirés.
- **Ordre alphabétique** : ordre des points de code, puis identifiant croissant à égalité.
- Le texte saisi est du texte brut. Le balisage qu'il contient s'affiche tel quel.

### 3.2 Comptes

- Adresse e-mail : un `@` précédé et suivi d'au moins un caractère, sans espace ; unique, comparée sans tenir compte de la casse à l'inscription, à la connexion et à l'invitation. Elle est enregistrée et affichée en minuscules (3.1). Mot de passe de 8 caractères au moins. Nom affiché : 1 à 50 caractères, non unique.

### 3.3 Carnets et rôles

- Un carnet a un nom de 1 à 80 caractères (non unique), une date de création et des membres. Chaque membre a un rôle : `owner`, `editor` ou `reader`. Un carnet a exactement un `owner` ; son créateur l'est d'abord.
- Droits :

| Acte | `reader` | `editor` | `owner` |
|---|---|---|---|
| Lire le carnet, ses notes, leurs versions et leurs pièces jointes ; voir les membres | oui | oui | oui |
| Créer, modifier, supprimer une note ; épingler ; mots-clés ; rappel ; pièces jointes ; restaurer une version | non | oui | oui |
| Renommer le carnet ; inviter ; changer un rôle ; retirer un membre ; transférer la propriété ; supprimer le carnet | non | non | oui |
| Quitter le carnet | oui | oui | non |

- Inviter : le compte est désigné par son adresse e-mail et doit exister ; il ne doit pas déjà être membre. Le rôle donné est `editor` ou `reader`. Le compte invité devient membre aussitôt, sans acceptation.
- Changer un rôle : entre `editor` et `reader`, pour un membre autre que l'`owner`. Retirer un membre : tout membre sauf l'`owner`.
- Transférer la propriété à un autre membre : il devient `owner`, l'ancien `owner` devient `editor`, en une seule opération.
- Supprimer un carnet supprime ses notes, leurs versions, mots-clés et pièces jointes, et ses membres.
- Un compte qui n'est pas membre d'un carnet n'en apprend rien : le carnet, ses notes, versions et pièces jointes lui répondent 404 (ou 403). Un membre qui tente un acte au-delà de son rôle est refusé (page : 403 ou 404 ; API : 403, voir l'annexe B) et rien n'est modifié.
- Un membre retiré, ou qui quitte, perd aussitôt l'accès ; les notes et versions dont il est l'auteur restent.

### 3.4 Notes et versions

- Une note a un titre de 1 à 120 caractères, un texte de 0 à 20 000 caractères, un auteur (son créateur), une date de création, un numéro de **version**, une date de **dernière modification**, une épingle (oui ou non), une date de rappel facultative, des mots-clés et des pièces jointes.
- La création enregistre la version 1. Chaque modification qui change le titre ou le texte enregistre la version suivante (2, 3…), avec son auteur et son instant ; une modification qui ne change ni l'un ni l'autre n'enregistre rien et réussit. La dernière modification est l'instant de la version courante. L'épingle, le rappel, les mots-clés et les pièces jointes ne créent pas de version et ne changent pas cette date.
- **Modification concurrente** : une modification porte le numéro de la version sur laquelle elle a été faite. Ce contrôle passe avant tout autre effet. Si le numéro porté n'est pas celui de la version courante (dépassé, futur ou inconnu), la modification est refusée (formulaire : `form-error` ; API : 409 `conflict`) et rien n'est enregistré. N modifications simultanées faites sur la même version : exactement une réussit.
- L'historique liste toutes les versions, de la plus récente à la plus ancienne. **Restaurer** la version k enregistre une nouvelle version dont le titre et le texte sont ceux de k ; si ce sont déjà ceux de la version courante, rien n'est enregistré. La restauration n'a pas de contrôle de concurrence : des restaurations simultanées peuvent toutes réussir, chacune avec son propre numéro.
- Supprimer une note la supprime définitivement, avec ses versions, ses liens de mots-clés et ses pièces jointes.

### 3.5 Épingles et mots-clés

- Un mot-clé est enregistré en minuscules (3.1) ; sa longueur est de 1 à 30 caractères, faits de lettres (toute lettre Unicode), de chiffres, de `-` et de `_`. Une note porte au plus 10 mots-clés, chacun une fois ; ajouter un mot-clé qu'elle porte déjà réussit et ne change rien. Dans une liste de mots-clés donnée par l'API, les doublons (après mise en minuscules) sont fusionnés.
- Les mots-clés d'un carnet sont ceux que porte au moins une de ses notes, chacun avec son nombre de notes.
- Les notes d'un carnet s'affichent épinglées d'abord, puis par dernière modification décroissante, puis identifiant décroissant. Les filtres `pinned=true` (épinglées seulement) et `keyword=<mot>` (notes qui portent ce mot) se combinent ; un mot-clé inconnu donne une liste vide.

### 3.6 Rappels

- La date de rappel est une date, ou rien. Elle peut être passée.
- Mes rappels : les notes de tous mes carnets qui ont une date de rappel, par date croissante, puis identifiant croissant. Un rappel est **en retard** si sa date est avant aujourd'hui.

### 3.7 Recherche

- Le terme a 2 à 100 caractères, mesurés comme une longueur (3.1), donc après retrait des blancs de début et de fin. Il est découpé en mots aux espaces, tabulations et sauts de ligne ; 1 à 5 mots, chacun de 2 caractères au moins.
- Une note répond si chaque mot, en minuscules, est contenu dans le titre ou dans le texte de la note mis en minuscules. Le mot peut être au milieu d'un mot de la note (`ois` trouve « carnet de **ois**eaux »). `_`, `%` et `*` n'ont aucun sens particulier.
- Seules les notes des carnets dont je suis membre répondent. Ordre : dernière modification décroissante, puis identifiant décroissant.

### 3.8 Pièces jointes

- Une note a au plus 10 pièces jointes. Une pièce jointe fait de 1 octet à 2 Mio (2 097 152 octets) ; son nom, de 1 à 255 caractères, est celui du fichier envoyé, sans chemin (seule la partie après le dernier `/` ou `\`). Un nom vide ou trop long est refusé. Un fichier trop gros est refusé (`form-error`, ou statut 413) et rien n'est enregistré.
- Le téléchargement rend exactement les octets envoyés, avec `Content-Disposition: attachment` et `X-Content-Type-Options: nosniff`. Il est réservé aux membres du carnet.

### 3.9 Exactitude

Les compteurs (notes d'un carnet, notes d'un mot-clé) et les numéros de version sont exacts dès la réponse à l'action qui les change, y compris sous des actions simultanées : N notes créées en même temps dans un carnet ajoutent exactement N à son compteur ; deux versions n'ont jamais le même numéro.

## 4. Exigences non fonctionnelles

- **Sécurité** : mots de passe hachés, protection CSRF sur tous les formulaires, par jeton ou par vérification de l'origine (`Origin` ou `Sec-Fetch-Site`) ; l'attribut `SameSite` du cookie ne suffit pas seul, sortie HTML échappée, requêtes paramétrées, cookies de session `HttpOnly`.
- **Débit** : l'application ne limite pas le nombre de requêtes ; les tests en envoient beaucoup depuis une seule adresse.
- **Production** : l'application tourne en configuration de production (pas de mode débogage, caches activés).
- **Volume** : sur le grand jeu de l'annexe C, à 64 connexions, la page d'un carnet, la page d'une note et la liste de mes carnets visent moins de 20 ms au 99ᵉ centile ; une recherche moins de 100 ms ; modifier une note moins de 50 ms. Ces temps sont mesurés et publiés ; ils ne font pas échouer la livraison.
- **Exploitation** : un script `run.sh` à la racine de la livraison, avec deux commandes.

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide toutes les données (base, fichiers joints, jetons, sessions), puis charge les fichiers CSV de l'annexe C |
| `./run.sh start` | Démarre l'application au premier plan, sur le port donné par la variable `PORT` (8080 par défaut) |

- L'import du grand jeu est chronométré. Le coût de hachage des mots de passe **importés** est au choix de la livraison, à condition d'être décrit dans `LIVRAISON.md` ; un mot de passe choisi à l'inscription est haché au coût normal de production de la pile.
- Un fichier `LIVRAISON.md` décrit les prérequis d'installation, les choix faits et ce qui n'est pas fait.

## 5. Hors périmètre

Texte mis en forme (Markdown, éditeur riche), édition simultanée en direct, invitation d'une adresse sans compte, e-mails, notifications, corbeille, dossiers dans un carnet, partage public par lien, aperçu des pièces jointes, mot de passe oublié, suppression de compte, internationalisation, application mobile.

---

## Annexe A : pages

Chaque élément cité porte l'attribut `data-testid` indiqué. Les identifiants dans les URL sont des entiers.

Règles communes :

- Un visiteur anonyme qui demande une page protégée, ou tente une action, est redirigé vers `/login` ou refusé (401 ou 403) ; rien n'est modifié. Toutes les pages sont protégées sauf `/signup` et `/login`.
- Une page qui n'existe pas, ou qui appartient à un carnet dont je ne suis pas membre, répond 404 (ou 403).
- Après un formulaire refusé, la page affichée contient un élément `form-error` non vide, et rien n'est enregistré.
- Une écriture tentée sans le droit correspondant, par une requête forgée, est refusée : rien n'est modifié.
- Un bouton ou un champ réservé à un rôle n'apparaît pas pour un rôle qui n'y a pas droit.
- Toute page d'un utilisateur connecté contient un bouton `logout`, qui déconnecte et mène à `/login`, et un élément `current-user` avec l'attribut `data-email` (adresse en minuscules).
- Après une action réussie, la page affichée montre le nouvel état.
- **Listes paginées** : un lien `next-page` est présent seulement s'il reste des lignes. Le paramètre `cursor` est une valeur opaque. Parcourir les pages montre chaque ligne une fois et une seule, même si des notes sont créées entre deux pages.

| URL | Éléments |
|---|---|
| `/signup` | Champs `signup-email`, `signup-password`, `signup-name` ; bouton `signup-submit`. Succès : session ouverte, redirection vers `/` |
| `/login` | Champs `login-email`, `login-password` ; bouton `login-submit`. Succès : redirection vers `/` |
| `/` | Mes carnets, par ordre alphabétique du nom, tous sur une page : une ligne `notebook-row` chacun, avec `data-notebook-id` et `data-role`, un lien `notebook-link` vers `/notebooks/{id}` qui contient le nom, et `note-count` avec `data-count`. Création : champ `notebook-name`, bouton `notebook-submit` ; succès : redirection vers `/notebooks/{id}` |
| `/notebooks/{id}` | Voir A.1 |
| `/notebooks/{id}/members` | Voir A.2 |
| `/notes/{id}` | Voir A.3 |
| `/notes/{id}/history` | Une ligne `version-row` par version, de la plus récente à la plus ancienne, 20 par page, avec `data-version`, `data-author` (adresse de l'auteur de la version) et `data-created-at` (instant), et un lien `version-link` vers `/notes/{id}/versions/{version}`. Pour `editor` et `owner`, un bouton `restore` sur chaque ligne sauf la version courante ; succès : redirection vers `/notes/{id}` |
| `/notes/{id}/versions/{version}` | `version-title` et `version-body` (sauts de ligne visibles) de cette version ; version inexistante : 404 |
| `/search?q=` | Champ `search-q`, bouton `search-submit` ; une ligne `note-row` par résultat (A.1), 20 par page. Sans `q` : pas de résultat. Terme refusé (3.7) : `form-error` |
| `/reminders` | Une ligne `reminder-row` par note, 50 par page, avec `data-note-id`, `data-remind-on` (date) et `data-overdue` (`true` ou `false`), et un lien vers `/notes/{id}` |
| `/settings` | Bouton `create-token`. Après clic, la page affiche une fois le jeton dans `token-value`. Chaque clic crée un jeton de plus ; les précédents restent valables |

### A.1 Carnet : `/notebooks/{id}`

- `notebook-title` : le nom ; `my-role` avec `data-role` ; un lien `members-link` vers `/notebooks/{id}/members`.
- Les notes, 20 par page, dans l'ordre de 3.5 : une ligne `note-row` chacune, avec `data-note-id` et `data-pinned` (`true` ou `false`), qui contient un lien `note-link` vers `/notes/{id}` avec le titre, `note-updated-at` avec `data-updated-at` (instant) et un élément `keyword` par mot-clé, avec `data-word`, par ordre alphabétique.
- Filtres, passés dans l'URL : `pinned=true` et `keyword=<mot>`. Un lien `filter-pinned` mène à `?pinned=true`. Un lien `keyword-filter` par mot-clé du carnet, par ordre alphabétique, avec `data-word` et `data-count`, mène à `?keyword=<mot>`.
- Pour `editor` et `owner` : création d'une note, champs `new-note-title` et `new-note-body`, bouton `new-note-submit` ; succès : redirection vers `/notes/{id}`.
- Pour `owner` : renommer, champ `rename-name` et bouton `rename-submit` ; bouton `delete-notebook`, qui supprime et redirige vers `/`.

### A.2 Membres : `/notebooks/{id}/members`

- Une ligne `member-row` par membre, `owner` d'abord puis par adresse, avec `data-user-id`, `data-email`, `data-role` et le nom affiché.
- Pour `owner`, sur chaque ligne sauf la sienne : un sélecteur `role-select` (`editor`, `reader`) et un bouton `role-submit` ; un bouton `remove-member` ; un bouton `transfer-owner`. Et l'invitation : champ `invite-email`, sélecteur `invite-role` (`editor`, `reader`), bouton `invite-submit`. Adresse sans compte, compte déjà membre, rôle invalide : `form-error`.
- Pour `editor` et `reader` : un bouton `leave`, qui retire le compte du carnet et redirige vers `/`.

### A.3 Note : `/notes/{id}`

- Un élément `note-detail` avec `data-note-id`, qui contient `note-title`, `note-body` (sauts de ligne visibles), `note-version` avec `data-version`, `note-updated-at` avec `data-updated-at`, `note-author` avec `data-email` (le créateur), `note-pinned` avec `data-pinned`, `note-remind-on` avec `data-remind-on` (date, ou vide), un élément `keyword` par mot-clé avec `data-word`, par ordre alphabétique, et un lien `notebook-link` vers le carnet. Un lien `history-link` mène à `/notes/{id}/history`.
- Pièces jointes, par ordre d'ajout : une ligne `attachment` chacune, avec `data-attachment-id`, un lien `attachment-link` vers son téléchargement qui contient son nom, et `attachment-size` avec `data-bytes`.
- Pour `editor` et `owner` :
  - modification : champs `edit-title` et `edit-body` remplis avec la version courante, et un champ caché portant son numéro ; bouton `edit-submit` ; succès : redirection vers `/notes/{id}` ;
  - bouton `pin` ou `unpin`, selon l'état ;
  - mots-clés : champ `keyword-input`, bouton `keyword-submit` ; dans chaque élément `keyword` de `note-detail`, un bouton `keyword-remove` qui retire ce mot-clé ;
  - rappel : champ `remind-input` (date, ou vide pour retirer le rappel), bouton `remind-submit` ;
  - pièces jointes : champ fichier `attachment-file`, bouton `attachment-submit` ; sur chaque ligne, un bouton `attachment-remove` ;
  - bouton `delete-note`, qui supprime et redirige vers le carnet.

## Annexe B : API JSON

Authentification : en-tête `Authorization: Bearer <jeton>`, le jeton venant de `/settings`. Corps et réponses en `application/json`.

Un carnet, un membre et une note s'écrivent toujours ainsi :

```json
{"id": 3, "name": "Projet", "role": "editor", "note_count": 42, "created_at": "2027-03-02T09:00:00Z"}
```

```json
{"user_id": 7, "email": "ana@example.test", "name": "Ana Petit", "role": "reader"}
```

```json
{"id": 41, "notebook_id": 3, "title": "Ordre du jour", "body": "Point 1\nPoint 2",
 "author": {"email": "ana@example.test", "name": "Ana Petit"}, "version": 4,
 "created_at": "2027-03-02T09:00:00Z", "updated_at": "2027-03-04T10:30:00Z",
 "pinned": false, "remind_on": "2027-04-01", "keywords": ["réunion", "équipe"],
 "attachment_count": 0}
```

`role` est celui du compte qui appelle. `remind_on` vaut `null` sans rappel. `keywords` est par ordre alphabétique.

| Appel | Réponse |
|---|---|
| `GET /api/me` | 200 `{"email": "...", "name": "..."}` |
| `GET /api/notebooks` | 200, liste de carnets, par ordre alphabétique |
| `POST /api/notebooks` | Corps `{"name": "..."}`. 201 `<carnet>` |
| `GET /api/notebooks/{id}` | 200 `<carnet>` |
| `PATCH /api/notebooks/{id}` | Corps `{"name": "..."}`. 200 `<carnet>` |
| `DELETE /api/notebooks/{id}` | 204 |
| `GET /api/notebooks/{id}/members` | 200, liste de membres, dans l'ordre de A.2 |
| `POST /api/notebooks/{id}/members` | Corps `{"email": "...", "role": "reader"}`. 201 `<membre>` |
| `PATCH /api/notebooks/{id}/members/{user_id}` | Corps `{"role": "editor"}`. 200 `<membre>` |
| `DELETE /api/notebooks/{id}/members/{user_id}` | 204. Par l'`owner` pour retirer un membre, ou par un membre pour se retirer lui-même (quitter) |
| `POST /api/notebooks/{id}/owner` | Corps `{"user_id": 7}`. 200 `<carnet>`, vu par l'ancien `owner` (devenu `editor`) |
| `GET /api/notebooks/{id}/notes` | 200, liste de notes ; paramètres facultatifs `pinned=true` et `keyword=<mot>` |
| `POST /api/notebooks/{id}/notes` | Corps `{"title": "...", "body": "..."}` ; facultatifs : `pinned`, `remind_on`, `keywords`. 201 `<note>` |
| `GET /api/notes/{id}` | 200 `<note>` |
| `PUT /api/notes/{id}` | Corps `{"title": "...", "body": "...", "version": 4}`, les trois obligatoires. 200 `<note>` ; version dépassée : 409 |
| `PATCH /api/notes/{id}` | Corps avec un ou plusieurs de `pinned`, `remind_on`, `keywords` (remplace la liste entière). 200 `<note>` |
| `DELETE /api/notes/{id}` | 204 |
| `GET /api/notes/{id}/versions` | 200, liste de `{"version": 3, "title": "...", "body": "...", "author": {"email": "...", "name": "..."}, "created_at": "<instant>"}` |
| `POST /api/notes/{id}/versions/{version}/restore` | 200 `<note>` |
| `GET /api/search?q=` | 200, liste de notes |
| `GET /api/reminders` | 200, liste de notes, dans l'ordre de 3.6 |

- **Pagination** : toutes les listes sauf `GET /api/notebooks` et la liste des membres acceptent `limit` (entier de 1 à 100, 20 par défaut) et `cursor` ; toutes les listes ont la forme `{"rows": [...], "next_cursor": ...}` et le même ordre que les pages. `next_cursor` vaut `null` dès qu'il ne reste aucune ligne, et toujours pour les deux listes non paginées. Un curseur que l'application n'a pas produit répond 400 `invalid`, ou une page qui ne montre que des lignes auxquelles l'appelant a accès ; un `limit` vide est mal formé.
- Les appels `DELETE` et `POST .../restore` n'ont pas de corps : ils sont appelés sans corps et sans `Content-Type`.
- Erreurs : corps `{"error": {"code": "..."}}`. Les tests ne provoquent qu'une cause d'erreur à la fois.

| Situation | Statut | `code` |
|---|---|---|
| Jeton absent ou invalide | 401 | `unauthorized` |
| Carnet, note, version ou membre inexistant dans l'URL, ou carnet dont l'appelant n'est pas membre | 404 | `not_found` |
| Acte au-delà du rôle de l'appelant, dans un carnet dont il est membre | 403 | `forbidden` |
| Version dépassée (`PUT /api/notes/{id}`) | 409 | `conflict` |
| Champ ou paramètre manquant ou mal formé ; texte vide ou trop long ; mot-clé invalide ou plus de 10 ; date invalide ; `limit` hors bornes ; curseur mal formé ; terme de recherche refusé ; adresse sans compte ; compte déjà membre ; rôle invalide ; agir sur le rôle de l'`owner`, le retirer ou le faire quitter ; transférer à un non-membre ou à soi-même | 400 | `invalid` |

## Annexe C : fichiers d'import

`./run.sh import <dossier>` charge ces fichiers CSV (UTF-8, virgule, première ligne d'en-tête, champ vide pour une valeur absente, guillemets doubles autour d'un champ qui contient une virgule, un guillemet ou un saut de ligne, guillemet doublé à l'intérieur). Les identifiants du fichier sont conservés : les URL et l'API les utilisent.

| Fichier | Colonnes |
|---|---|
| `users.csv` | `id,email,password,name` (mot de passe en clair, à hacher à l'import) |
| `notebooks.csv` | `id,name,created_at` |
| `members.csv` | `notebook_id,user_id,role` (`owner` compris : un par carnet) |
| `notes.csv` | `id,notebook_id,author_id,title,body,pinned,remind_on,created_at,updated_at` (`pinned` vaut `true` ou `false`) |
| `note_keywords.csv` | `note_id,word` |

- Les instants sont tous passés. Les fichiers sont cohérents : références valides, aucun doublon, mots-clés déjà en minuscules et valides, l'auteur d'une note est membre de son carnet. L'import n'a pas à le vérifier.
- Chaque note importée a une seule version, la version 1, dont l'auteur est l'auteur de la note et l'instant `updated_at` (jamais avant `created_at`). Aucune pièce jointe n'est importée.
- Après l'import, un utilisateur du fichier peut se connecter avec son mot de passe, et les nouveaux identifiants créés par l'application ne heurtent pas ceux du fichier.

| Fichier | Petit jeu | Grand jeu |
|---|---|---|
| `users.csv` | 40 | 50 000 |
| `notebooks.csv` | 30 | 100 000 |
| `members.csv` | 120 | 300 000, dont 5 000 dans un même carnet |
| `notes.csv` | 500 | 1 000 000, dont 200 000 dans ce même carnet ; texte de 400 caractères en moyenne |
| `note_keywords.csv` | 800 | 1 500 000 |
