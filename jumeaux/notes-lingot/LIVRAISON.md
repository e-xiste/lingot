# Livraison : Notes (Lingot)

## Prérequis

- Le binaire Lingot, donné par la variable `LINGOT` (sinon `lingot` dans le `PATH`). Essayé avec `lingot-e460cd6`.
- `python3` (3.8 ou plus, bibliothèque standard seulement) : il convertit les CSV de l'annexe C avant `lingot import`.
- Linux, bash. Rien d'autre : ni base externe, ni serveur web devant.

## Commandes

```sh
LINGOT=/chemin/vers/lingot ./run.sh import <dossier>   # vide data/, convertit, importe
LINGOT=/chemin/vers/lingot PORT=8080 ./run.sh start    # sert au premier plan (production)
```

- Toutes les données sont sous `data/` : la base `data/notes.redb` (comptes, sessions, jetons, carnets, notes…) et les fichiers joints (`data/.notes.redb.objects/`). `import` supprime ce dossier avant de charger.
- `start` lance `lingot serve app --port $PORT`, en production. Arrêt : SIGTERM ou SIGINT.
- `outils/prep.py` convertit les CSV : `users.csv` donne `auth_user.csv` et `profiles.csv` (nom affiché) ; `notes.csv` passe tel quel (lien symbolique) ; il écrit la version 1 de chaque note, les compteurs (notes par carnet, notes par mot-clé, total) et recopie l'épingle et la date de modification dans `note_keywords`.
- `outils/gen.py <dossier> petit|grand` fabrique un jeu au format de l'annexe C (essais seulement).

## Choix

- **Hachage des mots de passe importés** : `[auth] import_password_cost = "reduced"`, environ 40 fois moins coûteux que le coût normal (8,1 s pour 50 000 comptes, au lieu d'environ 25 min de processeur). À la première connexion réussie, Lingot hache le mot de passe de nouveau au coût entier. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot.
- **Accès** : toutes les lectures et écritures passent par la table `members`, propriétaire compris. L'annexe B exige 404 pour un non-membre et 403 pour un membre sans le rôle requis ; une règle Lingot refusée répond toujours 403. Les règles sont donc `authenticated`, et chaque action ou liste commence par `check can_read(...) else 'not_found' status 404`, puis `check can_edit(...)/owns(...) else 'forbidden' status 403`. Les vues d'un seul objet joignent `members` sur `session.user_id` (aucune ligne : 404).
- **Versions** : `note_versions` a une ligne par version. Son titre et son texte restent `null` tant qu'elle est la version courante : le texte est alors celui de `notes`. Ils sont recopiés au moment où une version suivante la remplace. L'import n'écrit donc pas deux fois 400 Mo de texte. Le contrôle de version (409) passe avant la validation. Les écritures de Lingot étant sérialisées, une seule de N modifications simultanées réussit (vérifié : 1 × 200 et 19 × 409).
- **Compteurs exacts** : `notebooks.note_count` et `kw_counts.n` sont tenus dans la transaction de chaque action, pour ne jamais compter 200 000 notes à l'affichage.
- **Filtre par mot-clé** : `note_keywords` recopie `pinned` et `updated_at` de sa note, si bien qu'un carnet filtré par mot-clé se lit et se pagine sur son propre index, même pour un mot rare d'un carnet de 200 000 notes. La route et la page choisissent cette vue ou la vue ordinaire par `or`, selon que `keyword` est donné.
- **Recherche** : `contains(lower(titre))` ou `contains(lower(texte))`, avec l'index de trigrammes de Lingot, dans les carnets du compte (`can_read`), par dernière modification décroissante. Sur une grande base (plus de 50 000 notes, total tenu dans `app_stats`), un compte qui n'est membre d'aucun carnet d'au moins 20 000 notes cherche par ses adhésions (rapide). Les autres comptes balaient la table dans l'ordre des dates, avec présélection par trigrammes. Le choix est un filtre évalué une fois par requête. Les rappels suivent le même principe.
- **Production** : `[server] max_rows_read = 2000000`, pour que la recherche et les rappels de l'API restent justes sur le grand jeu (voir les écarts).

## Mesures relevées (machine de développement, 4 cœurs, grand jeu généré par `outils/gen.py`)

- Import du grand jeu : 118 s de bout en bout (conversion Python ~10 s, `lingot import` 108 s), 2,2 Go de mémoire au plus ; base de 1,4 Go.
- Démarrage à froid : moins de 2 s ; mémoire du serveur après les essais de charge : environ 125 Mo.
- À 64 connexions (client Python asyncio, latence vue du client), au 99ᵉ centile : liste de mes carnets 5 à 11 ms ; carnet de 200 000 notes 18 ms ; carnet d'un petit compte 8 ms ; page d'une note 5 ms ; recherche d'un petit compte 19 ms. Le client plafonne vers 15 000 requêtes/s.
- Modification d'une note (PUT) : 4 ms seule ; à 64 écritures simultanées, environ 800/s, avec p50 à 90 ms et p99 à 250 ms (écritures sérialisées par Lingot, environ 1,2 ms chacune).

## Écarts connus au cahier

1. **PATCH impossible** : Lingot n'expose une action qu'en `post`, `put` ou `delete` (E0101, « no patch »). `PATCH /api/notebooks/{id}` (renommer), `PATCH /api/notebooks/{id}/members/{user_id}` (rôle) et `PATCH /api/notes/{id}` (épingle, rappel, mots-clés) répondent 405. Ces fonctions existent dans les pages. À la création (`POST .../notes`), `pinned`, `remind_on` et `keywords` sont acceptés.
2. **Recherche à plusieurs mots** : Lingot n'a aucune fonction pour découper un texte en mots, et son plein texte (`matches`) ne cherche ni au milieu d'un mot ni hors d'un carnet désigné (E0225). Le terme entier, blancs de bord retirés, est donc cherché comme une seule sous-chaîne : `point 1` trouve « Point 1 », mais `point réunion` ne trouve pas une note qui contient les deux mots séparés. Le terme est validé sur sa longueur (2 à 100) ; le nombre de mots et la longueur de chaque mot ne sont pas contrôlés.
3. **`limit=` vide** : Lingot le lit comme absent (taille par défaut), au lieu de répondre 400.
4. **Liste des membres** : 1 000 lignes au plus (borne `limit` de Lingot) ; le carnet de 5 000 membres n'en montre que 1 000, sur la page comme dans l'API.
5. **Inviter, non-membre** : `POST /api/notebooks/{id}/members` par un non-membre répond 403, et non 404. La règle `owns(:notebook_id)` y est obligatoire : sans elle, Lingot ne fait plus confiance à la table `members` (E0305).
6. **Recherche et rappels sur une grande base, compte sans très grand carnet** : la page montre les 20 premiers résultats (50 rappels), sans lien `next-page`. L'API reste paginée et juste, mais elle balaie la table (jusqu'à 3 s sur le grand jeu). Pour un membre du très grand carnet, un mot présent dans presque toutes les notes coûte environ 50 ms (présélection par trigrammes), et un mot moyen dont les notes sont anciennes peut coûter jusqu'à 3 s.
7. **Écritures simultanées d'un même compte** : au-delà de quelques requêtes d'écriture simultanées d'un même compte, Lingot répond `503 busy` avec `Retry-After: 5`, avant tout effet. Ce n'est pas documenté et aucun réglage ne le change ; observé surtout avec de nouvelles connexions, pas avec des connexions persistantes. Rejouées, les créations donnent un compteur exact (31 notes, 31 au compteur).
8. **Fins de ligne de l'API** : `\r\n` est normalisé dans les formulaires (Lingot), pas dans le JSON de l'API.
9. **Mots-clés** : « toute lettre Unicode » est approché par une liste d'exclusion (blancs, ponctuation ASCII et quelques signes courants). Lingot n'a pas de classe « lettre ».
10. **Téléchargement par un non-membre** : 403 (admis par 3.3).

## Manques de Lingot rencontrés

- Pas de méthode `PATCH`.
- Pas de découpage d'un texte en mots (ni `split`, ni sous-chaîne, ni position) ; `matches` ne cherche pas au milieu d'un mot et ne sert pas une recherche sur plusieurs carnets.
- Une règle refusée répond toujours 403 : distinguer 404 (non-membre) de 403 (rôle) oblige à des `check` et à des `unscoped` (7 actions), et `lingot access` marque alors les vues `guessable`.
- `or` entre vues exige la même forme (`page` ou `limit`) : un plan paginé et un plan trié en mémoire ne se combinent pas sur une route.
- Une vue `page` ne trie que sur sa première table : « les notes de tous mes carnets » ne se pagine que par un balayage de toute la table.
- `limit` borné à 1 000, sans moyen de rendre une liste complète plus longue.
- `503 busy` par compte, non documenté, sans réglage.
- `limit` vide lu comme absent.

## `unscoped` (7 actions) et `unguarded` (6 vues)

- Compteurs partagés, sans propriétaire : `kw_counts` (create_note, delete_note, add_keyword), `app_stats` (create_note, delete_note, delete_notebook).
- Contrôle par `check` plutôt que par la règle, pour répondre 404 puis 403 : `notebooks` (create_note), `notes` (update_note, restore_version, add_keyword).
- `members` (transfer_owner) : le rôle `owner` donné survit, voulu, à l'ancien propriétaire devenu `editor`.
- `unguarded (notes)` : notebook_notes, keyword_notes, note_versions_list (gardées par le `check` de tête), note_page (jointure `members` sur la session), search_mine et reminders_mine (première table `members`, bornée par la session).
