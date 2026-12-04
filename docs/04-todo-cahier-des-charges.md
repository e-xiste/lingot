# Cahier des charges : application Todo

Ce document est remis tel quel aux deux agents du POC. Il ne dépend d'aucune pile technique. L'annexe fixe le contrat que la suite de tests utilise : toute livraison qui s'en écarte échoue.

## 1. Objet

Une application web de listes de tâches, multi-utilisateur, avec partage de listes et API JSON. Les pages sont rendues côté serveur et fonctionnent sans JavaScript.

## 2. Fonctionnalités

| N° | Fonctionnalité | Détail |
|---|---|---|
| F1 | Comptes | Inscription par adresse e-mail et mot de passe (8 caractères au moins), connexion, déconnexion |
| F2 | Listes | Créer, renommer, supprimer. Le créateur est propriétaire. Supprimer une liste supprime ses tâches, ses étiquettes et ses partages |
| F3 | Tâches | Créer, modifier, terminer, rouvrir, supprimer. Une tâche a un titre (1 à 200 caractères), une échéance facultative et une priorité : `low`, `normal` (défaut) ou `high` |
| F4 | Étiquettes | Une tâche porte zéro à vingt étiquettes. Une étiquette (1 à 50 caractères) appartient à une liste ; ajouter un nom inconnu la crée |
| F5 | Page d'une liste | Tâches triées par échéance croissante, sans échéance en dernier, puis par identifiant. Filtres : toutes, ouvertes, terminées, et par étiquette. Pagination par curseur, 50 tâches par page |
| F6 | Partage | Le propriétaire partage une liste avec un utilisateur existant, en lecture ou en écriture, et peut retirer un partage |
| F7 | Tableau de bord | Pour chaque liste accessible : nombre de tâches ouvertes, en retard et terminées |
| F8 | Aujourd'hui | Tâches non terminées dont l'échéance est aujourd'hui ou passée, toutes listes accessibles confondues, 200 au plus |
| F9 | API JSON | Par jeton : lire ses listes, lire les tâches d'une liste, créer une tâche |
| F10 | Cloisonnement | Aucune donnée d'une liste n'est visible ni modifiable sans y avoir accès, par les pages comme par l'API |

Définitions :

- **Ouverte** : non terminée. **En retard** : ouverte, avec une échéance strictement antérieure à aujourd'hui. Une tâche en retard compte aussi comme ouverte.
- **Aujourd'hui** : la date du jour en UTC.
- **Droits** : la lecture d'une liste appartient à son propriétaire et à tout utilisateur avec qui elle est partagée. L'écriture des tâches et des étiquettes appartient au propriétaire et aux partages en écriture. Renommer, supprimer et partager la liste appartiennent au seul propriétaire.

## 3. Exigences non fonctionnelles

- **Sécurité** : mots de passe hachés, protection CSRF sur tous les formulaires, sortie HTML échappée, requêtes paramétrées, cookies de session `HttpOnly`.
- **Production** : l'application tourne en configuration de production (pas de mode débogage, caches activés).
- **Volume** : l'application reste utilisable avec 1 000 utilisateurs, 10 000 listes et 1 000 000 de tâches.
- **Exploitation** : un script `run.sh` à la racine de la livraison, avec deux commandes :

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide la base, puis charge les fichiers CSV de l'annexe C |
| `./run.sh start` | Démarre l'application sur le port 8080, au premier plan |

- Un fichier `LIVRAISON.md` décrit les prérequis d'installation et les choix faits.

## 4. Hors périmètre

Mise à jour en direct, envoi d'e-mails, réinitialisation de mot de passe, téléversement de fichiers, internationalisation, application mobile.

---

## Annexe A : pages

Chaque élément cité porte l'attribut `data-testid` indiqué. Les identifiants dans les URL sont des entiers.

Règles communes :

- Un visiteur anonyme qui demande une page protégée est redirigé vers `/login`.
- Une page d'une liste ou d'une tâche inaccessible répond 403 ou 404.
- Après un formulaire refusé par la validation (titre vide, adresse inconnue, mot de passe trop court, identifiants faux), la page affichée contient un élément `form-error` non vide.
- Une écriture tentée sans le droit correspondant, par une requête forgée, est refusée : rien n'est modifié.
- Toute page d'un utilisateur connecté contient un bouton `logout`, qui déconnecte et mène à `/login`.

| URL | Accès | Éléments |
|---|---|---|
| `/signup` | public | Champs `signup-email`, `signup-password` ; bouton `signup-submit`. Succès : session ouverte, redirection vers `/` |
| `/login` | public | Champs `login-email`, `login-password` ; bouton `login-submit`. Succès : redirection vers `/` |
| `/` | connecté | Une ligne `dashboard-row` par liste accessible, avec l'attribut `data-list-id`, triée par nom. Dans chaque ligne : lien `list-link` (texte : nom de la liste), `count-open`, `count-late`, `count-done`. Création : champ `new-list-name`, bouton `new-list-submit` |
| `/lists/{id}` | lecture | Voir A.1 |
| `/lists/{id}/share` | propriétaire | Voir A.2 |
| `/tasks/{id}` | lecture | Voir A.3 |
| `/today` | connecté | Une ligne `task-row` par tâche (attribut `data-task-id`), triée par échéance puis identifiant, avec `task-title`, `task-due`, `task-list-name` |
| `/settings` | connecté | Bouton `create-token`. Après clic, la page affiche une fois le jeton dans `token-value` |

### A.1 Page d'une liste : `/lists/{id}`

Paramètres de requête : `done=true` ou `done=false` (absent : toutes), `tag_id=<identifiant>`, `cursor=<valeur opaque>`.

- `list-name` : nom de la liste.
- Une ligne `task-row` par tâche, 50 au plus, avec les attributs `data-task-id` et `data-done` (`true` ou `false`). Dans chaque ligne : `task-title`, `task-due` (`AAAA-MM-JJ` ou vide), `task-priority` (`low`, `normal`, `high`), un `task-tag` par étiquette (texte : son nom), lien `task-edit-link` vers `/tasks/{id}`.
- `next-page` : lien présent seulement s'il reste des tâches. Il conserve les filtres.
- Un lien `tag-filter` par étiquette de la liste, avec `data-tag-id`.
- Avec droit d'écriture : dans chaque ligne, bouton `task-toggle` (termine ou rouvre) et bouton `task-delete` ; formulaire de création avec `new-task-title`, `new-task-due`, `new-task-priority` (liste déroulante) et `new-task-submit`.
- Propriétaire seulement : champ `rename-list-name` et bouton `rename-list-submit` ; bouton `delete-list` (mène à `/`) ; lien `share-link`.
- Sans le droit correspondant, ces éléments sont absents.

### A.2 Partage : `/lists/{id}/share`

- Une ligne `share-row` par membre, avec `data-user-email`, et `share-role` (`owner`, `write` ou `read`). Bouton `share-revoke` sur chaque ligne sauf celle du propriétaire.
- Invitation : champ `share-email`, liste déroulante `share-role-select` (valeurs `read`, `write`), bouton `share-submit`.
- Partager avec une adresse inconnue ou déjà membre affiche `form-error`.

### A.3 Tâche : `/tasks/{id}`

- `task-title` : titre de la tâche.
- Avec droit d'écriture : champs `edit-title`, `edit-due`, `edit-priority` et bouton `edit-submit` (mène à la page de la liste).
- Un élément `task-tag` par étiquette, avec `data-tag-id` ; avec droit d'écriture, un bouton `remove-tag` dans chacun, et le champ `add-tag-name` avec le bouton `add-tag-submit`.

## Annexe B : API JSON

Authentification : en-tête `Authorization: Bearer <jeton>`, le jeton venant de `/settings`. Corps et réponses en `application/json`.

| Appel | Réponse |
|---|---|
| `GET /api/lists` | 200 `{"rows": [{"id": 12, "name": "Courses", "role": "owner"}], "next_cursor": null}`, trié par nom |
| `GET /api/lists/{id}/tasks` | 200 `{"rows": [{"id": 7, "title": "Lait", "done": false, "due": "2026-12-31", "priority": "normal", "tags": [{"id": 3, "name": "frais"}]}], "next_cursor": "..."}` |
| `POST /api/lists/{id}/tasks` | Corps `{"title": "...", "due": "AAAA-MM-JJ" ou null, "priority": "..."}` (`due` et `priority` facultatifs). 201 `{"id": 8}` |

- `GET /api/lists/{id}/tasks` accepte `done`, `tag_id` et `cursor`, avec le même tri et la même pagination que la page. `next_cursor` vaut `null` à la dernière page.
- `due` vaut `null` quand la tâche n'a pas d'échéance.
- Erreurs : corps `{"error": {"code": "..."}}`.

| Situation | Statut |
|---|---|
| Jeton absent ou invalide | 401 |
| Liste inaccessible ou inexistante | 403 ou 404 |
| Écriture sur une liste partagée en lecture | 403 |
| Titre invalide, priorité ou date mal formée | 400 |

## Annexe C : fichiers d'import

`./run.sh import <dossier>` charge ces fichiers CSV (UTF-8, virgule, première ligne d'en-tête, champ vide pour une valeur absente). Les identifiants du fichier sont conservés : les URL et l'API les utilisent.

| Fichier | Colonnes |
|---|---|
| `auth_user.csv` | `id,email,password` (mot de passe en clair, à hacher à l'import) |
| `lists.csv` | `id,name,created_at` |
| `members.csv` | `id,list_id,user_id,role` (`owner`, `write`, `read`) |
| `tasks.csv` | `id,list_id,title,done,due,priority,created_at` |
| `tags.csv` | `id,list_id,name` |
| `task_tags.csv` | `id,task_id,tag_id` |

Après l'import, un utilisateur du fichier peut se connecter avec son mot de passe, et les nouveaux identifiants créés par l'application ne heurtent pas ceux du fichier.
