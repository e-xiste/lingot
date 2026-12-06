# Livraison : application Todo en Lingot

## Prérequis

- Le binaire `lingot` dans le `PATH`. Rien d'autre : ni base externe, ni runtime, ni dépendance.
- `bash` pour `run.sh`.

## Exploitation

```sh
./run.sh import <dossier>   # supprime data/todo.redb, puis charge les six CSV de l'annexe C
./run.sh start              # lingot serve app : production, port 8080, au premier plan
```

La base est le fichier `data/todo.redb`, relatif au dossier de livraison (`run.sh` s'y place lui-même).

## Contenu

```
run.sh                 import et démarrage
app/lingot.toml        configuration (port 8080, page de connexion, mot de passe de 8 caractères au moins)
app/schema.lingot      tables lists, members, tasks, tags, task_tags (noms = fichiers CSV)
app/policies.lingot    prédicats d'accès et une règle par vue et par action
app/views.lingot       tableau de bord, listes, tâches paginées, aujourd'hui, partage
app/actions.lingot     écritures (listes, partage, tâches, étiquettes)
app/pages.lingot       pages HTML et API JSON
app/templates/*.html   gabarits (data-testid de l'annexe A)
essais/                mes scripts d'essai HTTP (Python 3, bibliothèque standard seule)
```

## Choix

- **Accès** : une seule table `members` porte tous les droits, propriétaire compris (`owner`, `write`, `read`). Lecture = être membre ; écriture des tâches et étiquettes = `owner` ou `write` ; renommer, supprimer, partager, retirer un partage = `owner`. Les règles sont vérifiées par Lingot à chaque vue et action : une requête forgée sans droit reçoit 403 et rien n'est écrit. Les boutons sans droit ne sont pas rendus.
- **Suppression d'une liste** : `on delete cascade` sur tâches, étiquettes, membres et liens tâche-étiquette.
- **Tri des tâches** : `due asc nulls last, id`, pages de 50 par curseur ; la page HTML et l'API utilisent la même vue (`list_tasks`). Le lien `next-page` reprend `done` et `tag_id`.
- **Vingt étiquettes au plus** : le langage n'a ni comptage dans un `check` ni arithmétique ; la limite est tenue par une colonne `slot` et la contrainte `unique (task_id, slot)`. L'action `add_tag` essaie les emplacements 1 à 20 (`on conflict do nothing`), puis vérifie que l'étiquette est attachée, sinon erreur `too_many_tags`. Les liens importés n'ont pas d'emplacement (`slot` vide) : une tâche importée qui a déjà k étiquettes peut en recevoir encore 20 (dans le jeu d'essai réduit, une tâche porte 5 étiquettes au plus).
- **Aujourd'hui** : date UTC (pas de `timezone` dans `lingot.toml`).
- **Erreurs de formulaire** : le gabarit commun affiche le code d'erreur de Lingot dans `form-error` (`title_length`, `user_not_found`, `already_member`, `invalid_credentials`, `password_too_short`...).
- **API** : `GET /api/lists` (trié par nom, `next_cursor` toujours `null`), `GET /api/lists/{id}/tasks` (`done`, `tag_id`, `cursor`), `POST /api/lists/{id}/tasks` (201 `{"id": n}`). Jeton créé sur `/settings`.
- **Bouton `remove-tag`** : sans texte (libellé dans `aria-label`), pour que le texte de l'élément `task-tag` reste le nom de l'étiquette.

## Limites connues (du cadre, pas de l'application)

- Lingot limite `auth_login` à 10 essais par minute et par adresse, connexions réussies comprises ; au-delà, `form-error` vaut `rate_limited`. Rien dans la documentation ne permet de le régler.
- Une écriture refusée par une règle rend une page 403 nue (sans bouton `logout`), comportement fixé par Lingot.

## Mesures relevées sur ma machine (jeu synthétique de même volume)

Jeu généré : 1 000 utilisateurs, 10 000 listes, 30 000 membres, 1 000 000 de tâches, 50 000 étiquettes, 1 500 000 liens.

- Import : 13,0 s, 595 Mo de mémoire au plus, base de 272 Mo.
- Pages servies par `lingot serve`, un utilisateur à 31 listes : `/` 3,5 ms, `/today` (200 lignes) 9,1 ms, `/lists/{id}` 3,7 ms, `/tasks/{id}` 0,7 ms, API 0,5 à 0,8 ms (médianes).
- `ab -c 16` : `/` 4 900 req/s, `/today` 3 500 req/s, `/lists/{id}` 10 200 req/s.
