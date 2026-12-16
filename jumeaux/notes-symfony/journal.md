# Journal — Notes en Symfony (agent B)

Horloge : celle du serveur, `date -u` (UTC).

- **Début : 2026-12-16 15:07:56 UTC** (lecture du cahier des charges).

## Étapes

- 15:08–15:10 : lecture complète de `docs/12-notes-cahier-des-charges.md`.
- 15:10 : versions vérifiées sur Packagist (pas de mémoire) : symfony/framework-bundle v8.2.2, doctrine/dbal 4.6.0. PHP local 8.5.13 ; images Docker présentes `postgres:18-alpine`, `dunglas/frankenphp:php8.5-bookworm`.
- 15:10 : `composer create-project symfony/skeleton:"8.2.*" app` puis `composer require symfony/twig-bundle doctrine/dbal symfony/password-hasher`.

## Décisions de conception

- Pile : Symfony 8.2 (FrameworkBundle + Twig), Doctrine DBAL 4 sans ORM (requêtes SQL écrites à la main, paramétrées), PostgreSQL 18, FrankenPHP en mode worker (Docker, réseau hôte).
- Pas de SecurityBundle ni de Form : sessions en table PostgreSQL (une requête indexée par page qui rend utilisateur + jeton CSRF ; pas de verrou de fichier de session qui sérialiserait les requêtes d'un même compte), jeton CSRF par session vérifié sur tout POST, formulaires écrits en Twig. Hachage par le composant symfony/password-hasher (algorithme `auto`).
- Base créée avec le fournisseur de locale `builtin` `C.UTF-8` : `lower()` fait la conversion Unicode simple (3.1) et l'ordre est celui des points de code (3.1), comme `mb_convert_case(..., MB_CASE_LOWER_SIMPLE)` côté PHP.
- Compteurs maintenus dans la même transaction (notebooks.note_count, notebook_keywords.count) : exacts sous concurrence (verrou de ligne), lus sans COUNT(*) sur le carnet à 200 000 notes.
- Versions : la version courante vit dans `notes` ; `note_versions` ne garde que les versions passées. L'import n'écrit donc pas un second million de textes.
- Modification concurrente : `SELECT ... FOR UPDATE` sur la note, comparaison du numéro, puis écriture.
- Pagination par curseur de clé (keyset), curseur signé HMAC (un curseur forgé répond 400).
- Recherche : index GIN pg_trgm sur `lower(title) || E'\n' || lower(body)` ; LIKE échappé.
