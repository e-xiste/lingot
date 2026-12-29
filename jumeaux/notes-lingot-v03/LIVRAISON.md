# Livraison : Notes en Lingot (v0.3)

Application du cahier `docs/12-notes-cahier-des-charges.md`, écrite en Lingot (binaire `lingot-34804e2`).

## Prérequis

- Le binaire Lingot, donné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- Python 3 (bibliothèque standard seule) pour convertir les CSV de l'annexe C à l'import.
- Bash. Aucune autre dépendance, aucun service extérieur : la base (redb) et les fichiers joints vivent dans `data/`.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot-34804e2
./run.sh import <dossier>   # vide data/ (base, fichiers joints, jetons, sessions), convertit puis importe les CSV
./run.sh start              # sert au premier plan sur $PORT (8080 par défaut), configuration de production
```

`run.sh` se place dans son propre dossier : les données vont toujours dans `data/` à côté de lui. L'arrêt se fait par SIGTERM ou SIGINT (les requêtes en cours finissent).

## Contenu

| Fichier | Rôle |
|---|---|
| `app/lingot.toml` | configuration (port, limites, codes d'erreur de l'API renommés vers ceux de l'annexe B) |
| `app/schema.lingot` | tables |
| `app/policies.lingot` | prédicats d'accès, fonctions de validation (terme de recherche, mot-clé) |
| `app/views.lingot` | vues (lectures), toutes bornées par un index |
| `app/actions.lingot` | actions (écritures), chacune une transaction |
| `app/pages.lingot` | pages, téléchargement, routes de l'API |
| `app/templates/*.html`, `app/static/*` | gabarits, feuille de style (1,8 Ko), icône |
| `convert.py` | conversion des CSV de l'annexe C en un CSV par table |

## Choix

- **Rendu serveur, sans JavaScript** : chaque action est un formulaire ; Lingot ajoute le jeton CSRF à chaque formulaire et le vérifie, pose `HttpOnly` sur le cookie de session, une CSP `default-src 'self'` et échappe toute sortie. Aucune requête SQL n'est construite : le langage n'en a pas les moyens.
- **Cloisonnement** : toute lecture et toute écriture passent par la table `members` (propriétaire compris). Un non-membre reçoit 404 (pages et API), un membre au-delà de son rôle 403. Les boutons réservés n'apparaissent qu'au rôle qui y a droit.
- **Versions** : table `versions` (une ligne par version, `unique (note_id, version)`). Une modification porte le numéro de version ; il est contrôlé en premier (409 `conflict`), et la version suivante n'est écrite que si le titre ou le texte change. Les écritures Lingot sont sérialisées : sur N modifications simultanées d'une même version, une seule réussit (vérifié à 20).
- **Texte courant** : rangé une seule fois, dans `versions` ; `notes.cur_vid` désigne la version courante. `notes.haystack` (titre et texte en minuscules) sert la recherche.
- **Recherche** : `contains_all(haystack, lower(:q))`, donc sous-chaîne, sans sens spécial pour `_ % *`, accents gardés. Lingot tient un index de trigrammes sur `haystack` : un terme rare ou absent ne lit que les notes candidates (2 ms au lieu de 600 ms sur le grand jeu). Contrepartie mesurée : l'import et les écritures coûtent plus (voir Mesures).
- **Mots-clés** : `keywords` (un mot par carnet) et `note_keywords`, qui recopie l'épingle et la date de dernière modification de sa note pour paginer le filtre `keyword=` sur un index, sans parcourir les 200 000 notes du gros carnet. Les compteurs (`note_count`, compteur par mot-clé) sont des agrégats lus sur des index comptés : exacts dès la réponse, même sous écritures simultanées (vérifié : 30 créations simultanées, +30).
- **Pagination** : curseurs signés par Lingot (opaques ; forgés : 400 `invalid`), ordre fini par l'identifiant : chaque ligne une fois, même si des notes sont créées entre deux pages (vérifié).
- **Rappels** : bornés par un index (`remind_on` non nul), 50 par page dans la page HTML, 20 par défaut dans l'API.
- **Import** : `convert.py` écrit les CSV par table (comptes, profils, versions 1 avec l'auteur de la note et l'instant `updated_at`, mots-clés), puis `lingot import`. Les identifiants du fichier sont gardés ; ceux que l'application crée ensuite les suivent.
- **Hachage des mots de passe importés** : `[auth] import_password_cost = "reduced"`, environ 40 fois moins coûteux que le coût normal ; la première connexion réussie de chaque compte refait le hachage au coût normal. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot.
- **Débit** : les limites de Lingot sur les connexions échouées et les inscriptions sont montées au maximum qu'il admet (1 000 par minute et par client) ; aucune autre limite de requêtes.

## Mesures (machine de développement, 4 cœurs, client de charge sur la même machine)

Grand jeu généré d'après l'annexe C : 50 000 comptes, 100 000 carnets, 300 000 membres (5 000 dans le carnet 1), 1 000 000 de notes (200 000 dans le carnet 1, texte de 385 caractères en moyenne), 1 500 887 mots-clés.

- Import complet (`run.sh import`) : 2 min 32 s (conversion Python 24 s, `lingot import` 128 s dont 10 s de hachage réduit ; mémoire maximale de l'import 2,3 Go). Base : 1,85 Go. Sans l'index de trigrammes, `lingot import` prenait 71 à 85 s.
- Démarrage à froid du serveur : 40 ms jusqu'à la première réponse ; 22 Mo de mémoire résidente au démarrage, 573 Mo après les essais de charge (cache du stockage plafonné par Lingot à 512 Mo).
- 64 connexions, 10 s par scénario, client `node` sur la même machine, base fraîchement importée (latences vues du client) :

| Scénario | Débit | p50 | p99 |
|---|---|---|---|
| Page du carnet de 200 000 notes (`/notebooks/1`) | 9 489 req/s | 6,3 ms | 14,2 ms |
| Page d'une note (au hasard parmi 200 000) | 11 103 req/s | 5,2 ms | 12,5 ms |
| Liste de mes carnets (`/`) | 11 108 req/s | 5,3 ms | 12,3 ms |
| Recherche de deux mots fréquents | 2 101 req/s | 30 ms | 61 ms |
| Recherche d'un terme absent (index de trigrammes) | 9 318 req/s | 6,6 ms | 13,9 ms |
| Modifier une note (`PUT`, 22 rédacteurs du carnet 1) | 2 267 req/s | 15,8 ms | 389 ms |

Le p99 des écritures vient de pauses rares (max 0,9 s) que je n'ai pas su attribuer ; la médiane reste à 16 ms. Sans l'index de trigrammes, les écritures montaient à environ 3 100 req/s (p50 16 ms, p99 240 ms), mais un terme absent coûtait 0,5 à 3 s.

## Écarts connus au cahier

- **Taille de la base** : 1,85 Go après l'import ; 3,7 Go après mes essais de charge (environ 22 000 modifications de notes) suivis de 20 h de serveur inactif. Non analysé (`lingot compact` rend les pages libres, serveur arrêté).

- **Recherche de mots fréquents après beaucoup d'écritures** : les notes se parcourent par date de modification décroissante jusqu'à 20 résultats. Si les notes les plus récentes ne contiennent pas les mots (cas de mon essai de charge, qui remplace les textes), une recherche lit des dizaines de milliers de notes (40 ms seule, près d'une seconde à 64 connexions sur 4 cœurs). L'index de trigrammes ne sert que si les candidates sont peu nombreuses (4 096 au plus).
- **Terme de recherche** : un mot d'un seul caractère séparé des autres par un saut de ligne (et non une espace ou une tabulation) n'est pas refusé : une chaîne Lingot ne peut pas contenir de saut de ligne, je ne peux donc pas le ramener à une espace avant le découpage. Les espaces et tabulations sont traitées.
- **Nom d'une pièce jointe** : un navigateur (et `requests`) encode `"` en `%22` dans le nom de fichier envoyé ; le nom gardé est celui reçu.
- **Mot-clé sans note** : quand sa dernière note le perd, la ligne `keywords` reste, mais elle n'est plus affichée (compteur à 0 filtré dans le gabarit).
- **API, identifiant non numérique dans l'URL** (`/api/notebooks/abc`) : 400 `invalid` (paramètre mal formé), pas 404.
- **Page des membres d'un carnet de 5 000 membres, vue par l'`owner`** : 9 Mo de HTML (156 Ko compressés), à cause des trois formulaires par ligne qu'exige l'annexe A.
- La minuscule des textes importés (colonne de recherche) est faite par Python (`str.lower`, repli caractère par caractère si la longueur change) : identique à `lower()` de Lingot sauf cas rarissimes.

## Manques de Lingot rencontrés

- Pas de saut de ligne ni d'échappement dans une chaîne littérale (voir le terme de recherche).
- Pas de classe « lettre Unicode » pour valider un mot (`only` prend une liste explicite).
- `expose view` ne connaît pas `when (...)` (que `load` connaît) : j'ai choisi la vue par sa règle (`:keyword is not null`), avec la même liste de paramètres dans les deux vues.
- Pas de tableau JSON validé élément par élément : j'insère les éléments refusés dans une table toujours vide (`kw_rejects`), puis un `check` sur leur nombre défait la transaction.
- Un `let x = trim(:body)` fait perdre au corps de requête la limite relevée par la colonne `max_bytes` (413 pour 20 000 « é » d'un formulaire) : il faut écrire `trim(:body)` à chaque usage.
- La sous-requête de total par ligne (`(select count(*) ...)` dans une vue `returns one`) est signalée comme lecture non gardée ; `unguarded (notes)` l'accepte.
- Le serveur de développement mis à part, rien pour suivre les écritures lentes ; les p99 d'écriture (≈ 250–300 ms à 64 connexions) paraissent venir des validations sur disque.

## `unscoped` (4) et `unguarded` (2)

- `invite_member`, `set_role`, `transfer_owner` : `unscoped (members)`. Le rôle est donné par l'`owner` du carnet et doit survivre à un changement de propriétaire (le cahier ne lie pas un rôle à celui qui l'a donné).
- `patch_note` : `unscoped (keywords)`. Le remplacement de la liste de mots-clés joint `keywords` par `notebook_id` de la note que la règle prouve (`can_edit_note(:note_id)`) ; Lingot ne voit pas ce lien à travers `json_each`.
- `unguarded (notes)` : `notebook` (total des notes du carnet, dont la règle prouve l'appartenance) et `search_index` (vue jamais servie, qui fait seulement tenir l'index de trigrammes).

## Vérifié / non vérifié

Vérifié par `curl`, scripts Python et Chrome headless (avec et sans JavaScript) : toutes les pages et leurs `data-testid`, chaque règle de validation (entrées invalides comprises), droits des quatre rôles (owner, editor, reader, non-membre) en page et en API, requêtes forgées refusées sans effet, CSRF (sans jeton, jeton faux, origine étrangère : 403), CSP, cookie `HttpOnly`, conflit de version (page et API, 20 simultanés), restaurations simultanées sans doublon de numéro, compteur exact sous 30 créations simultanées, recherche multi-mots, au milieu d'un mot, `%` littéral, pièces jointes (octets exacts, `Content-Disposition: attachment`, `nosniff`, 2 Mio pile accepté, 2 Mio + 1 refusé, fichier vide, nom vide ou de 256 caractères refusé, 10 au plus), pagination stable, `run.sh import` puis `run.sh start` depuis un dossier propre.

Non vérifié : comportement sous une charge mixte de longue durée (mes essais durent 8 à 10 s par scénario) ; mémoire du serveur sous charge mesurée seulement à l'œil ; la suite de tests cachée.

## Tour de correction (29 décembre, 22:37–22:45)

La suite cachée donnait 151/155. Causes trouvées et corrections :

- **F4-02 (longueurs en points de code)** : les longueurs étaient justes, mais `trim()` de Lingot retire tous les blancs Unicode (espace insécable, U+3000…), alors que le cahier ne retire que les espaces, tabulations et sauts de ligne : un titre fait d'une espace insécable était refusé, et ces caractères disparaissaient en début et fin de texte. Correction : fonction `ws_trim` (`policies.lingot`) qui met ces blancs à l'abri dans la zone privée Unicode le temps du `trim()`, employée pour les titres, textes, noms de carnet et noms affichés.
- **F6-05 (PATCH des mots-clés)** : « toute lettre Unicode » était approchée par une liste de ponctuations refusées : un émoji ou un symbole (`©`) passait ; `"keywords": null` ou un objet vidait la liste au lieu d'être refusés. Correction : module d'extension Rust `app/ext-src/kw` (`kw_list`, `kw_word` : retrait, minuscules simples, lettres et chiffres Unicode, `-`, `_`, 1 à 30 caractères, doublons fusionnés, 10 au plus) ; `null` ou une valeur qui n'est pas un tableau de textes valides : 400 `invalid`, rien de changé. La table `kw_rejects` disparaît.
- **S4-05 (champs ajoutés au formulaire)** : un champ `notebook_id` ajouté au formulaire de création, envoyé après le mien, l'emportait (Lingot garde la dernière valeur) : la note partait dans un autre carnet de l'utilisateur. Correction : le champ caché du carnet s'appelle `nb` (route d'API `/api/notebooks/{nb}/notes`), et le formulaire de modification passe par une action `edit_note` dont la version portée s'appelle `base` : un `notebook_id`, `author_id` ou `version` ajouté est ignoré (Lingot ignore les champs inconnus).
- **F5-02 (ancienne version, 404)** : je n'ai pas reproduit d'échec (page de version, 404 pour 0, 3, −1, `abc`, note d'un autre carnet, note supprimée). Hypothèse : l'essai lit une version par l'API. Ajout de `GET /api/notes/{id}/versions/{version}` (objet version de l'annexe B, 404 `not_found` si elle n'existe pas). Peut rester en échec si la cause est ailleurs.

Coût des extensions : Lingot limite par compte les appels d'extension ; `[extensions] budgets_per_minute = 100000` et `caller_waiting = 1024` lèvent ces limites. Une création sans mots-clés n'appelle pas le module (`null` ne l'appelle pas). Vérifié : 40 PATCH et 40 créations simultanés, tous réussis. Reconstruire le module : `lingot ext build app kw` (cible `wasm32-unknown-unknown`) ; `app/ext/kw.wasm` est livré.

Manque de Lingot ajouté : `trim()` n'a pas de variante qui ne retire que les blancs ASCII ; une expression ne peut pas dépasser 32 niveaux d'imbrication (la fonction est coupée en trois).
