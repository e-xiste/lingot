# Livraison : Notes en Lingot (v05)

Application Notes du cahier `docs/12-notes-cahier-des-charges.md`, écrite en Lingot (binaire `lingot-a256fea`).

## Prérequis

- Le binaire Lingot, désigné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- `python3` (3.8 ou plus, bibliothèque standard seule) pour convertir les CSV de l'annexe C à l'import.
- Rien d'autre : ni base externe, ni JavaScript, ni service.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot-a256fea
./run.sh import <dossier>   # vide data/ (base, fichiers joints, sessions, jetons), puis charge les CSV
PORT=8080 ./run.sh start    # sert au premier plan, configuration de production
```

- Données : `data/notes.redb` et le magasin des pièces jointes `data/.notes.redb.objects/`, hors de git.
- `./run.sh start` sans import démarre sur une base vide.
- Arrêt : SIGTERM ou SIGINT.

## Fichiers

| Fichier | Rôle |
|---|---|
| `app/lingot.toml` | configuration (limites relevées, codes d'erreur de l'API renommés) |
| `app/schema.lingot` | tables |
| `app/policies.lingot` | prédicats d'appartenance et une règle par vue et par action |
| `app/views.lingot` | lectures (pages et API) |
| `app/actions.lingot` | écritures |
| `app/functions.lingot` | normalisation des textes, validité du terme de recherche et des mots-clés |
| `app/pages.lingot` | pages, téléchargement, routes de l'API |
| `app/templates/*.html`, `app/static/app.css` | gabarits et feuille de style (aucun JavaScript) |
| `import.py` | annexe C → un CSV par table Lingot |

## Choix

- **Accès** : la table `members` porte tous les accès, propriétaire compris. Non-membre : 404 (règles `is_member(...) else not_found`) ; membre au-delà de son rôle : 403. Les boutons réservés ne sont rendus qu'au rôle qui y a droit, et chaque action revérifie la règle côté serveur.
- **Versions** : table `versions` (une ligne par version, auteur et instant) ; la version courante est recopiée dans `notes`. Le numéro porté par une modification est contrôlé en premier dans la transaction de l'action : sur N modifications simultanées de la même version, une seule réussit (vérifié : 10 PUT simultanés → 1 × 200, 9 × 409).
- **Compteurs exacts** tenus dans la transaction de chaque écriture : `notebooks.note_count`, `keywords.note_count` (vérifié sous 40 créations et 15 suppressions simultanées).
- **Filtre par mot-clé** : liens `note_keywords` avec carnet, épingle et date recopiés, pour paginer `?keyword=` par l'index dans l'ordre du carnet (0,5 ms sur le carnet de 200 000 notes, au lieu de 780 ms par parcours).
- **Recherche** : colonne `notes.ft` = minuscules(titre + espace + texte) et `contains_all` (sous-chaîne, chaque mot). Un index de trigrammes est tenu sur `ft` ; il est déclaré par une vue `operator` (`ft_index`) jamais servie aux comptes, et lu par la page fusionnée membres → notes (`Preselect`). Le terme refusé s'affiche dans la page (`form-error`) grâce à un drapeau projeté (`search_term`) ; l'API répond 400 `invalid` par un `check` de vue.
- **Textes** : fins de ligne normalisées, blancs ASCII de début et de fin retirés (`trim_ascii`), longueurs en points de code. Colonnes `body` relevées à 256 Kio (`max_bytes`) pour admettre 20 000 caractères quelconques dans un formulaire.
- **Pièces jointes** : magasin d'objets local de Lingot ; nom gardé sans chemin (après le dernier `/` ou `\`), 1 à 255 caractères ; 10 par note ; 2 Mio (`[uploads] max_file_bytes`), au-delà `form-error` (ou 413 pour une requête démesurée). Téléchargement : `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff`, réservé aux membres.
- **API** : codes de Lingot renommés dans `[api.errors]` (`unauthenticated` → `unauthorized`, `invalid_param`/`invalid_cursor`/`invalid_json` → `invalid`) ; réponses des écritures rendues par la vue de lecture (`returns`), donc toujours à la forme de l'annexe B.
- **Sécurité** : CSRF par jeton et contrôle de l'origine (Lingot), cookies `HttpOnly`, CSP `default-src 'self'`, sortie HTML échappée, aucune requête construite à l'exécution, mots de passe hachés par Lingot.
- **Hachage à l'import** : `[auth] import_password_cost = "reduced"` (40 fois plus rapide, ~8 s pour 50 000 comptes) ; la première connexion réussie d'un compte refait le hachage au coût entier. Inscription : coût normal de Lingot.

## Mesures relevées (machine de développement, 4 cœurs, jeu généré de 1 000 000 de notes dont 200 000 dans un carnet à 5 000 membres)

- Import : 2 min 22 s (conversion Python ~30 s + `lingot import` 110 s), base de 2,3 Gio, pic mémoire de l'import 3,2 Gio.
- Démarrage à froid : ~80 ms jusqu'à la première réponse.
- Mémoire du serveur : ~200 Mio sous charge.
- 64 connexions (générateur sur la même machine), p99 : carnet de 200 000 notes 13 ms, note 13 ms, mes carnets 11 ms, recherche (400 termes variés) 15 ms, `GET /api/notes/{id}` 11 ms, PUT concurrents 20 ms.
- Poids : page d'un carnet ~12 Kio (20 notes), note ~6 Kio, CSS 1,5 Kio, 0 JavaScript.

## Écarts connus et limites

- `[auth] login_attempts_per_minute` et `signups_per_minute` sont plafonnés par Lingot à 1 000 par minute et par client : au-delà, `rate_limited`. Le cahier demande de ne rien limiter ; je les ai mis au maximum permis.
- Page des membres vue par l'`owner` d'un carnet de 5 000 membres : ~8,8 Mio (trois formulaires par ligne, chacun avec son jeton CSRF), 35 ms.
- La normalisation `trim_ascii` retire les blancs ASCII de début et de fin ; l'espace insécable est gardée.
- Erreurs de l'API : le corps porte `code` et, pour un paramètre mal formé, `param` et `expected` en plus (ajoutés par Lingot).
- Pour `GET /api/reminders`, la page ajoute `overdue` mais l'API rend la forme de note exacte.
- Le nom envoyé dans `Content-Disposition` est celui que Lingot garde (nom reçu) ; le nom affiché dans la page est sans chemin.

## Manques de Lingot rencontrés

- Pas d'échappement dans les chaînes (`'\n'`, `'\t'` impossibles, chaîne sur plusieurs lignes refusée) : contourné par `json_text('["\n","\r","\t"]', '/0')`.
- Pas de découpage en mots ni de boucle : la règle « chaque mot d'au moins 2 caractères » s'écrit par 7 `replace('  ', ' ')` puis `split_part` sur 5 positions.
- Un index de trigrammes ne se déclare que par une vue `scan` ou `operator` qui l'utilise : vue `ft_index` sans autre rôle.
- Un `check` de vue rend une page d'erreur : pour afficher un terme refusé dans la page, il faut une vue drapeau à part.
- Limites d'authentification non désactivables (1 000/min au plus).
- `json_each` n'est permis qu'en première source d'un `insert ... select` : les mots-clés d'une liste JSON se valident après insertion, par un `check` qui défait la transaction.
