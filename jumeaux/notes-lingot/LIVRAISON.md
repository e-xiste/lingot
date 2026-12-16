# Livraison : Notes (Lingot)

## Prérequis

- Le binaire Lingot, donné par la variable `LINGOT` (sinon `lingot` dans le `PATH`). Essayé avec `lingot-e460cd6`.
- `python3` (3.8 ou plus, bibliothèque standard seulement) : il convertit les CSV de l'annexe C avant `lingot import`.
- Linux, bash. Rien d'autre : ni base externe, ni serveur web devant.
- Le module `app/ext/txt.wasm` est livré construit. Pour le reconstruire depuis `app/ext-src/txt/` : Rust et la cible `wasm32-unknown-unknown`, puis `lingot ext build app txt` et `lingot check app`.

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
- **Module d'extension `txt`** (Rust compilé en wasm, 146 lignes avec ses tests) : il porte les règles de texte que les fonctions de Lingot n'expriment pas. `app_trim` normalise `\r\n` et retire seulement espaces, tabulations et sauts de ligne (le `trim` de Lingot retire aussi les autres blancs Unicode). `app_kw` valide un mot-clé : lettres et chiffres Unicode, `-`, `_`. `app_kw_list` traite la liste `keywords` de l'API : liste de textes valides, doublons fusionnés, 10 au plus. `app_search_qs` découpe le terme cherché (3.7). Budget relevé : `[extensions] budgets_per_minute = 100000`.
- **Recherche à plusieurs mots** : le formulaire de `/search` poste l'action `search_go`. Elle valide le terme (2 à 100 caractères, 1 à 5 mots séparés par espace, tabulation ou saut de ligne, chacun de 2 caractères au moins ; sinon `form-error`), puis redirige vers `/search?q=…&w1=…&w5=…`. La vue de la page exige chaque mot présent dans le titre ou le texte, la présélection par trigrammes portant sur le premier.
- **Corps des notes sans `max_bytes`** : déclarer `notes.body max_bytes` relève la taille admise d'une requête qui remplit la colonne depuis un paramètre, mais déclenche `503 busy` dès quelques écritures simultanées d'un même compte (2 à 5 succès sur 20). Sans elle, 30 créations simultanées réussissent toutes. Contrepartie : une requête de plus de 64 Kio est refusée (413) ; voir les écarts.
- **Champs ajoutés à un formulaire** : `create_note` et `update_note` déclarent `author_id`, `notebook_id`, `version` (création), `created_at` et `updated_at` comme paramètres facultatifs, ignorés. Un champ inconnu est refusé par Lingot (`invalid_param`) sur les autres actions ; rien n'est modifié.
- **Production** : `[server] max_rows_read = 2000000`, pour que la recherche et les rappels de l'API restent justes sur le grand jeu (voir les écarts).

## Mesures relevées (machine de développement, 4 cœurs, grand jeu généré par `outils/gen.py`)

- Import du grand jeu : 118 s de bout en bout (conversion Python ~10 s, `lingot import` 108 s), 2,2 Go de mémoire au plus ; base de 1,4 Go.
- Démarrage à froid : moins de 2 s ; mémoire du serveur après les essais de charge : environ 125 Mo.
- À 64 connexions (client Python asyncio, latence vue du client), au 99ᵉ centile : liste de mes carnets 5 à 11 ms ; carnet de 200 000 notes 18 ms ; carnet d'un petit compte 8 ms ; page d'une note 5 ms ; recherche d'un petit compte 19 ms. Le client plafonne vers 15 000 requêtes/s.
- Modification d'une note (PUT) : 4 ms seule ; à 64 écritures simultanées, environ 800/s, avec p50 à 90 ms et p99 à 250 ms (écritures sérialisées par Lingot, environ 1,2 ms chacune).

## Écarts connus au cahier

1. **PATCH impossible** : Lingot n'expose une action qu'en `post`, `put` ou `delete` (E0101, « no patch »). `PATCH /api/notebooks/{id}` (renommer), `PATCH /api/notebooks/{id}/members/{user_id}` (rôle) et `PATCH /api/notes/{id}` (épingle, rappel, mots-clés) répondent 405. Ces fonctions existent dans les pages. À la création (`POST .../notes`), `pinned`, `remind_on` et `keywords` sont acceptés.
2. **Recherche à plusieurs mots par URL directe** : seule la recherche passée par le formulaire découpe le terme en mots. `GET /search?q=deux mots` sans `w1…` et `GET /api/search` cherchent le terme entier comme une seule sous-chaîne, et ne contrôlent que sa longueur (2 à 100). Une vue ne peut appeler un module d'extension que dans une colonne, pas dans un `where`, et un `load` ne lit pas un autre `load`.
3. **Corps de plus de 64 Kio** : une requête de plus de 64 Kio répond 413 `body_too_large`. C'est le cas de 20 000 « é » en JSON échappé (`\u00e9`, 120 Ko), de 20 000 emoji, ou d'un formulaire de 20 000 caractères multioctets encodé. 20 000 « é » en UTF-8 brut (40 Ko) passent. C'est le prix du choix « Corps des notes sans `max_bytes` ».
4. **`limit=` vide** : Lingot le lit comme absent (taille par défaut), au lieu de répondre 400.
5. **Liste des membres** : 1 000 lignes au plus (borne `limit` de Lingot) ; le carnet de 5 000 membres n'en montre que 1 000, sur la page comme dans l'API.
6. **Nom de pièce jointe de plus de 255 caractères** : Lingot le tronque à 255 avant l'action, qui ne peut donc pas le refuser.
7. **Recherche et rappels sur une grande base, compte sans très grand carnet** : la page montre les 20 premiers résultats (50 rappels), sans lien `next-page`. L'API reste paginée et juste, mais elle balaie la table (jusqu'à 3 s sur le grand jeu).
8. **Champs inconnus d'un formulaire** (hors `create_note` et `update_note`) : refusés en `invalid_param`, sans effet.
9. **Téléchargement par un non-membre** : 403 (admis par 3.3).

Corrigé au second tour : invitation par un non-membre (404) ; mots-clés en lettres Unicode ; `\r\n` et blancs Unicode de bord dans l'API ; liste `keywords` dédoublonnée ; recherche par formulaire à plusieurs mots, termes refusés (mot d'un caractère, plus de 5 mots) ; `503 busy` des créations simultanées.

## Manques de Lingot rencontrés (et ce qu'il faudrait au langage)

- **Pas de `PATCH`** : il faudrait `expose action … as patch`, avec des paramètres facultatifs qui distinguent « absent » de `null`, par exemple `remind_on date = absent` et `:x is absent`. Sans cela, `"remind_on": null` (retirer) ne se distingue pas de l'omission.
- **Pas de découpage de texte** : il faudrait `split(t, seps)` rendant une liste exploitable par `json_each`, ou `contains_all(col, :q)`. Faute de quoi, le découpage passe par un module wasm et une redirection.
- **Extension interdite dans `where`, et un `load` ne lit pas un autre `load`** : il faudrait autoriser une extension pure sur les seuls paramètres dans `where` (évaluée une fois), ou `load b = v(x => a.col)`.
- **Une règle refusée répond toujours 403** : il faudrait `policy … else not_found`, ou un 404 automatique quand la ligne désignée n'est pas lisible. Aujourd'hui il faut des `check` et des `unscoped`.
- **`max_bytes` couple taille admise et admission mémoire** : il faudrait une borne de requête par route (`expose … max_body 256k`), qui ne réserve pas la mémoire par compte, ou un réglage de l'admission. Le `503 busy` qu'elle provoque n'est pas documenté.
- **Noms de fichier tronqués en silence à 255** : il faudrait que `file_name` garde le nom reçu (ou refuse), pour que l'application décide.
- **`limit` vide lu comme absent**, et `limit` borné à 1 000 sans moyen de rendre une liste complète plus longue.
- **`or` entre vues exige la même forme** (`page` ou `limit`), et une vue `page` ne trie que sur sa première table.
- **Champ inconnu d'un formulaire refusé** (`invalid_param`) : il faut déclarer chaque champ à ignorer.

## `unscoped` (6 actions) et `unguarded` (6 vues)

- Compteurs partagés, sans propriétaire : `kw_counts` (create_note, delete_note, add_keyword), `app_stats` (create_note, delete_note, delete_notebook).
- Contrôle par `check` plutôt que par la règle, pour répondre 404 puis 403 : `notebooks` (create_note), `notes` (update_note, restore_version, add_keyword).
- `unguarded (notes)` : notebook_notes, keyword_notes, note_versions_list (gardées par le `check` de tête), note_page (jointure `members` sur la session), search_mine et reminders_mine (première table `members`, bornée par la session).
