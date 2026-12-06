# Livraison B : application Todo (Symfony 8.2, Doctrine ORM, PostgreSQL 18)

## Prérequis

- Linux x86_64, Docker (l'image `postgres:18` est tirée si elle manque).
- Rien d'autre : PHP et le serveur HTTP sont fournis par `bin/frankenphp`
  (binaire statique FrankenPHP 1.14.1, PHP 8.6.0 embarqué avec OPcache, pdo_pgsql, intl).
  Les dépendances Composer sont déjà dans `app/vendor/` (`--no-dev`, chargeur de classes optimisé).
- Ports : 8080 pour l'application, 127.0.0.1:5433 pour PostgreSQL (le conteneur est en réseau `host`).
- Composer est facultatif : s'il est présent, `run.sh` compile les `.env` en `.env.local.php`.

## Commandes

```
./run.sh start            # démarre PostgreSQL si besoin (conteneur poc-b-pg, volume poc-b-pgdata),
                          # crée le schéma s'il manque, chauffe le cache prod, sert sur :8080 au premier plan
./run.sh import <dossier> # vide la base, charge les six CSV de l'annexe C (~12 s pour 1 M de tâches)
```

Variables facultatives : `PORT` (8080), `PG_PORT` (5433), `FRANKENPHP_WORKERS` (32), `FRANKENPHP_THREADS` (40).
`import` fonctionne aussi pendant que le serveur tourne. Au premier `start`, un `APP_SECRET` aléatoire est écrit dans `app/.env.local`.

## Choix

- **Serveur** : FrankenPHP en mode worker (le noyau Symfony reste en mémoire entre les requêtes, support natif
  de `symfony/runtime`), 32 workers, OPcache sans vérification d'horodatage, compression zstd/gzip,
  en-têtes de sécurité (CSP sans script, `X-Frame-Options`, `nosniff`). Aucun JavaScript.
- **Production** : `APP_ENV=prod`, `APP_DEBUG=0`, cache Doctrine (métadonnées, requêtes) et Twig compilés.
- **Doctrine** : entités ORM (`User`, `TodoList`, `Member`, `Task`, `ApiToken`) pour le fournisseur
  d'utilisateurs, l'inscription et les créations ; DBAL avec SQL paramétré pour les lectures en volume
  (tableau de bord, page de liste, aujourd'hui, API) et les mises à jour ponctuelles. Le schéma est
  dans `app/sql/` (index `NULLS LAST`, contrainte `NULLS NOT DISTINCT`, déclencheurs) plutôt que généré.
- **Pagination** : par clé (`due`, `id`), curseur opaque en base64url ; deux parcours d'index bornés
  (tâches datées, puis sans échéance) : coût constant même au fond d'une liste de 200 000 tâches.
- **Tableau de bord** : la table `list_stats` (comptes par liste, `done`, `due`) est tenue par des
  déclencheurs au niveau instruction (tables de transition) ; « en retard » se calcule par rapport à la
  date UTC du jour au moment de la lecture. Le tableau de bord lit quelques centaines de lignes au lieu de
  compter les tâches.
- **Aujourd'hui** : un parcours d'index borné à 200 par liste accessible, puis fusion.
- **Tri par nom** : colonne `name` en collation `C` (ordre des points de code, déterministe).
- **Sécurité** : Symfony Security (form_login, CSRF avec jeton de session sur tous les formulaires, y
  compris connexion et déconnexion), bcrypt coût 10, cookie de session `HttpOnly` + `SameSite=Lax`,
  Une liste illisible répond 404, un droit manquant répond 403. Les jetons d'API
  sont stockés hachés (SHA-256) et affichés une seule fois.
- **Sessions** : fichiers natifs de PHP dans `app/var/sessions/prod` (verrou par session : pas de mise à
  jour perdue entre deux requêtes parallèles d'un même utilisateur).
- **CSRF** : un seul champ caché `_token` (identifiant de jeton `app`, lié à la session) dans tous les
  formulaires, connexion et déconnexion comprises.
- **E-mails** : toute adresse `local@domaine` sans espace, accents compris (adresses internationalisées) ;
  la casse saisie est conservée, les comparaisons l'ignorent (index unique sur `lower(email)`).
- **Journal d'exploitation** : `app/var/log/requests.log`, une ligne par requête POST et par réponse
  d'erreur (méthode, chemin, statut, utilisateur, noms des champs, motif ; jamais les valeurs).
- **Import** : `COPY` en parallèle par `docker exec psql` (colonnes prises de l'en-tête), mots de passe
  hachés par 8 processus PHP (les mots de passe en clair n'entrent jamais en base), puis index, clés
  étrangères, compteurs, recalage des séquences et `VACUUM ANALYZE`.
- **Validation** : titre 1 à 200 caractères (après suppression des espaces aux bords), étiquette 1 à 50,
  20 étiquettes par tâche, date `AAAA-MM-JJ` réelle, priorité `low|normal|high`, mot de passe ≥ 8.
  Les formulaires portent `novalidate` : c'est le serveur qui juge et affiche `form-error` (statut 200).
- **API** : erreurs `{"error":{"code":...}}` (`unauthorized`, `not_found`, `forbidden`, `invalid_title`,
  `invalid_due`, `invalid_priority`, `invalid_json`, `invalid_query`) ; `GET /api/lists` renvoie toutes
  les listes, `next_cursor` vaut toujours `null`.

## Vérifications

`checks/http_check.py` (Python, `requests` + `lxml`) parcourt F1 à F10 et les annexes A et B par HTTP
avec plusieurs utilisateurs (156 contrôles). `checks/gen_big.py` produit un jeu d'un million de tâches
(dont une liste de 200 000) ; `checks/multi_ab.sh` mesure le débit avec 8 utilisateurs en parallèle.
