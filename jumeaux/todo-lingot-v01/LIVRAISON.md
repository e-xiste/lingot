# Livraison : Todo en Lingot (v01)

## Prérequis

- Le binaire Lingot (`lingot-a256fea`), seul : aucune autre dépendance (ni base, ni interpréteur, ni Node).
- Linux, un shell POSIX.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot-a256fea   # défaut : `lingot` dans le PATH
./run.sh import <dossier>                   # vide data/todo.redb puis charge les CSV de l'annexe C
PORT=8080 ./run.sh start                    # sert au premier plan (défaut 8080), mode production
```

Les données vont dans `data/` (à côté de `run.sh`, hors de git). Arrêt : SIGTERM ou SIGINT.

## Arborescence

- `app/lingot.toml` : configuration (port, page de connexion, mot de passe ≥ 8, chemin des données).
- `app/schema.lingot` : tables `lists`, `members`, `tasks`, `tags`, `task_tags` (+ `auth_user` intégrée), mêmes noms et colonnes que les CSV : `lingot import` les charge directement, identifiants conservés, compteurs repris au-delà.
- `app/policies.lingot` : prédicats `can_read`, `can_write`, `owns` (et leurs variantes par tâche) ; une règle par vue et par action.
- `app/views.lingot`, `app/actions.lingot`, `app/pages.lingot` : vues, actions, pages et routes d'API.
- `app/templates/*.html`, `app/static/app.css` (911 o) : gabarits serveur, aucun JavaScript.

## Choix

- **Accès** : tout passe par `members`, propriétaire compris (rôle `owner`, `write`, `read`). Les règles (`policy`) refusent par défaut : 403 pour une liste, une tâche, une action ou un appel d'API non autorisé ; liste inexistante : 403 aussi (la règle ne distingue pas). Aucun `unscoped`.
- **Tri des listes** (tableau de bord et `/api/lists`) : par nom, octet par octet (ordre des points de code), puis identifiant.
- **Page d'une liste** : une seule vue `list_tasks` (page de 50, curseur signé par Lingot) sert la page HTML et `GET /api/lists/{id}/tasks`, tri `due nulls last, id` servi par l'index `(list_id, due)` ; filtre `done` servi par l'index `(list_id, done, due)` ; filtre `tag_id` par un `exists` sur `task_tags (task_id, tag_id)`.
- **Tableau de bord** : un agrégat `count(...) filter` par liste, lu dans un index compté (pas de compteur tenu à la main).
- **Aujourd'hui** : page fusionnée membres → tâches sur l'index `(list_id, done, due)` : lecture bornée à 200 lignes quel que soit le volume.
- **Étiquettes** : `add_tag` crée l'étiquette dans la liste si le nom est inconnu (`on conflict do nothing`), l'attache, puis refuse au-delà de 20 (tout est défait).
- **Validation** : titre 1 à 200 caractères (un titre fait de blancs est refusé, le titre est gardé tel quel), étiquette 1 à 50, nom de liste 1 à 200 ; date et priorité validées par leur type (400 par l'API, `form-error` par les pages). Les messages de `form-error` sont en français.
- **Sécurité** : CSRF, cookies `HttpOnly; SameSite=Lax`, CSP `default-src 'self'`, échappement HTML et requêtes paramétrées sont ceux de Lingot ; mots de passe hachés par Lingot.
- **Import** : `[auth] import_password_cost = "reduced"` : les 1 000 mots de passe du fichier sont hachés 40 fois plus vite à l'import, puis rehachés au coût entier à la première connexion réussie de chaque compte. Coût : jusqu'à cette connexion, un hachage volé se devine plus vite. Retirer la ligne de `lingot.toml` rend le coût entier (environ 30 ms par compte à l'import).
- Pas de champs `required`/`type="email"` côté navigateur : la validation est celle du serveur, identique avec ou sans JavaScript.

## Mesures relevées (machine de dev, 4 cœurs, jeu de 1 000 comptes, 10 000 listes, 1 000 000 de tâches, 456 266 liens d'étiquettes)

- Import : 7 à 12 s ; fichier de données 178 Mo.
- Démarrage à froid jusqu'à la première réponse : ~70 ms. Mémoire résidente : 18 Mo au démarrage, 47 Mo après les essais.
- Latence p50 d'une requête isolée (client Python, sans charge) : `/` 1,4 ms, `/today` 2,1 ms, `/lists/{id}` 1,2 ms, filtrée 1,1 à 1,3 ms, `/tasks/{id}` 1,0 ms, `GET /api/lists` 1,0 ms, `GET /api/lists/{id}/tasks` 1,2 ms ; 400 créations par l'API sur 16 fils en 0,96 s, aucune perdue.

## Écarts connus au cahier

- Liste inexistante ou inaccessible : 403 (le cahier admet 403 ou 404).
- Un champ d'étiquette ou de titre composé seulement de blancs est refusé (interprétation de « titre vide »).
- Le filtre par étiquette parcourt les tâches de la liste dans l'ordre et teste l'étiquette : rapide pour des listes de quelques milliers de tâches ; une liste de plus de 200 000 tâches filtrée par une étiquette rare atteindrait la borne `max_rows_read` de Lingot (400 `too_costly`).

## Manques de Lingot rencontrés

- Aucun bloquant. `lingot check` proposait, pour une vue paginée triée sur une table jointe (E0403), « utilise `limit` » ; la bonne forme (page fusionnée : joindre la table triée directement à `members`) venait de la recette `fil`, que le message ne cite pas.
- Pas d'index pour un filtre par étiquette trié par échéance (ce serait une table dénormalisée à tenir soi-même).
