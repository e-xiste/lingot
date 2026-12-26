# Livraison : Notes en Lingot (v0.1)

L'application du cahier `docs/12-notes-cahier-des-charges.md`, écrite en Lingot. Pages rendues par le serveur, sans aucun JavaScript (elles marchent donc pareil avec ou sans JavaScript), API JSON par jeton.

## Prérequis

- Le binaire Lingot, donné par la variable `LINGOT` (sinon `lingot` dans le `PATH`). Essayé avec `lingot-e8bf52c`.
- `python3` (bibliothèque standard seule) : il prépare les CSV de l'import.
- Rien d'autre à l'exécution. Le module d'extension `app/ext/norm.wasm` est livré compilé. Pour le reconstruire : Rust avec la cible `wasm32-unknown-unknown`, puis `lingot ext build app norm` et `lingot check app`.

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import <dossier des CSV de l'annexe C>
LINGOT=/chemin/lingot PORT=8080 ./run.sh start
```

- `import` supprime `data/` (base, fichiers joints, sessions, jetons), convertit les CSV de l'annexe C en un CSV par table (`tools/prepare_import.py`, dans `data/import/`, supprimé ensuite), puis lance `lingot import`.
- `start` lance `lingot serve app` au premier plan, en production, sur `PORT` (8080 par défaut). Les données sont dans `data/notes.redb`, à côté de `run.sh`.
- Coût de hachage des mots de passe **importés** : `[auth] import_password_cost = "reduced"` (environ 40 fois plus rapide ; 50 000 comptes en 8 s). Chaque compte importé est haché de nouveau au coût entier à sa première connexion réussie. Un mot de passe choisi à l'inscription est haché au coût normal de Lingot.

## Structure

- `app/schema.lingot` : tables. `app/policies.lingot` : prédicats d'accès. `app/views.lingot` : lectures. `app/actions.lingot` : écritures de l'API (et des formulaires sans équivalent d'API). `app/forms.lingot` : écritures des formulaires dont l'API a une jumelle. `app/pages.lingot` : pages, téléchargement, routes d'API.
- `app/templates/` : gabarits ; `app/static/` : feuille de style (3,4 Ko) et icône.
- `app/ext-src/norm/src/lib.rs` : module Rust (WebAssembly, bac à sable) : normalisation des titres et noms, validation des mots-clés (lettres Unicode), liste JSON de mots-clés, nom de fichier sans chemin, validation du terme de recherche pour la page.
- `tools/` : préparation de l'import, générateur de jeux d'essai (`gen_data.py`), vérification de bout en bout (`verify.py`, 109 contrôles), charge (`load.js`, `mkscen.py`), captures et parcours Chrome (`shot.js`, `flow.js`).

## Choix

- **Accès** : tout passe par `members` (owner compris). Les routes d'API répondent 404 à un non-membre (`policy ...: is_member(...) else not_found`) et 403 à un membre dont le rôle ne suffit pas (`check ... else 'forbidden' status 403`). Les formulaires utilisent des actions `f_*` dont la règle exige le rôle : une requête forgée y reçoit une page 403, rien n'est modifié.
- **Compteurs exacts** : `notebooks.note_count` et `notebook_keywords.n` sont tenus dans la transaction de chaque écriture (Lingot sérialise les écritures) ; les compter à la lecture dépasserait la borne de lecture sur le carnet de 200 000 notes.
- **Versions** : `note_versions` garde une ligne par version ; celle de la version courante n'a ni titre ni texte (ils sont dans `notes`), ce qui évite de recopier un million de textes à l'import. Le contrôle de version passe en premier ; N modifications simultanées sur la même version : une seule réussit (vérifié à 20).
- **Filtre par mot-clé** : `note_keywords` recopie l'épingle et la date de la note pour se paginer par son propre index dans l'ordre du carnet ; la page et l'API choisissent la vue selon la présence de `keyword`.
- **Recherche** (sous-chaîne, tous les mots) : `contains_all(lower(titre || ' ' || texte), lower(q))` sur la fusion de mes carnets ; pour un membre d'un carnet de 20 000 notes ou plus et un terme d'un seul mot, parcours de toutes les notes présélectionné par l'index de trigrammes de Lingot et filtré par l'appartenance (un mot rare passe de 2 s à 8 ms sous charge).
- **Pagination** : curseurs signés de Lingot ; `limit` de 1 à 100 sur l'API.
- **Sécurité** : CSRF par jeton de formulaire et contrôle de l'origine (Lingot), CSP `default-src 'self'`, cookies `HttpOnly`, sortie échappée, aucun SQL écrit à la main. Téléchargements en `attachment` avec `nosniff`.
- **Débit** : limites d'inscription et d'échecs de connexion montées au maximum permis (1 000 par minute) ; file des appels d'extension relevée.

## Mesures (machine de développement, 4 cœurs, client de charge sur la même machine)

Grand jeu généré d'après l'annexe C (50 000 comptes, 100 000 carnets, 300 003 membres dont 5 000 dans le carnet 1, 1 000 000 de notes dont 200 000 dans le carnet 1, 1 500 000 mots-clés), 64 connexions, 15 s :

| Scénario | req/s | p50 | p99 |
|---|---|---|---|
| Liste de mes carnets `/` | 10 700 | 5,5 ms | 11,2 ms |
| Page du carnet de 200 000 notes | 7 230 | 8,1 ms | 17,6 ms |
| Page d'une note | 10 770 | 5,5 ms | 11,7 ms |
| Recherche, mots fréquents | 2 445 | 26 ms | 49 ms |
| Recherche, mot absent | 7 320 | 8,4 ms | 16,9 ms |
| Modifier une note (`PUT`) | 4 970 | 11,9 ms | 27,2 ms |

Import du grand jeu : 150 s (préparation Python 22 s, `lingot import` 128 s), 1,5 Go sur disque. Démarrage à froid : 47 ms. Mémoire : 23 Mo au démarrage, 417 Mo après les charges (cache du stockage). Pages : 2,7 Ko (accueil) à 18 Ko (rappels), 1 à 2,4 Ko compressées ; CSS 3,4 Ko.

## Tour de correction (26 déc., 15 min)

Suite cachée sur la première livraison : 144/155. Corrigés : gestion du carnet (renommer, supprimer) sortie d'un `<details>` replié (F2-06, F2-07) ; champ caché du carnet renommé `nb` à la création, `notebook_id`, `author_id`, `version` ajoutés au formulaire ignorés (S4-05) ; mot d'un caractère refusé par l'API de recherche (F8-04, en partie) ; minuscule simple de `İ` dans les mots-clés. Restent : `limit=` vide (F10-03), plus de 5 mots par l'API, et des tests dont mes sondes ne reproduisent pas l'échec (F4-02, F5-02, F6-05, F9-03/04/06) ; détail dans `journal.md`.

## Écarts connus au cahier

- **Terme de recherche par l'API** : longueur (2 à 100) et mot d'un caractère (lettres a-z, chiffres et lettres accentuées françaises, énumérés) refusés en 400 ; plus de 5 mots n'est refusé que sur la page (`form-error`), car une vue Lingot ne peut ni découper un texte ni appeler une extension dans un `check`.
- **`limit=` ou `cursor=` vides** : lus comme absents (200) au lieu de 400 ; le `limit` implicite de `page ... max ...` ne se contrôle pas.
- **Recherche multi-mots par un membre du très grand carnet** sur un mot rare : parcours des 200 000 notes (environ 0,45 s seul) ; sous forte concurrence, Lingot répond `503 busy` (Retry-After 1) aux requêtes en attente.
- **Blancs** : le retrait de début et de fin du texte d'une note utilise `trim` de Lingot, qui retire aussi les autres blancs Unicode (espace insécable) ; un `\r` isolé envoyé par l'API n'est pas converti en `\n` (les formulaires le font). Titres, noms et mots-clés suivent exactement 3.1 (extension).
- **Membres** : la page et l'API rendent 1 000 membres par page (lien `next-page`, `next_cursor`) ; le cahier n'en pagine pas la liste. Seul le carnet de 5 000 membres est concerné.
- **Taille** : un texte de plus de 64 Kio (20 000 caractères de 4 octets) se crée et se modifie, mais sa restauration depuis l'historique échoue (`overflow`), une variable Lingot étant bornée à 64 Kio.
- Un formulaire refusé pour rôle insuffisant répond 403 (page d'erreur) ; un formulaire invalide répond par la page et `form-error`.

## Manques de Lingot rencontrés

- Pas de découpage de texte ni d'extension dans un `check` de vue : impossible de valider « 1 à 5 mots » côté API.
- `matches` cherche des mots entiers ; la sous-chaîne au milieu d'un mot exige `contains_all`, non indexé, ou `contains` (trigrammes) d'un seul motif dans une vue `scan`.
- Une règle ne peut pas répondre 404 à un non-membre et 403 à un membre de rôle insuffisant ; un `check ... status 403` répond 303 par un formulaire. D'où les actions `f_*` (environ 170 lignes dupliquées). Le correctif proposé par `lingot check` (`... else not_found and owns(...)`) ne compile pas.
- Un `let`, un `check` ou une comparaison sur un texte calculé est borné à 64 Kio, même quand la colonne admet plus.
- Pas de distinction entre `limit` absent et vide.
