# Journal : Fil en Symfony (agent B)

Début : 2026-12-15 16:35 (UTC du serveur).

## Étapes

- 16:35 Lecture complète du cahier `docs/11-fil-cahier-des-charges.md`.
- 16:40 Outils présents : PHP 8.5.13 (CLI hôte), Composer 2.11.4, Docker ; pas de FrankenPHP sur l'hôte. Dernière Symfony stable vérifiée par `composer show -a` : 8.2.1. Image `dunglas/frankenphp:php8.5-bookworm` tirée (FrankenPHP 1.14.1, PHP 8.5.13 ZTS, Caddy 2.11.9) ; il lui manque pdo_pgsql, pgsql, apcu, intl : image dérivée à construire.
- 16:42 `composer create-project symfony/skeleton:8.2.*`.
- 16:49 Code écrit (config, sécurité, domaine, contrôleurs, gabarits, import, Docker, run.sh). Premier build.
- 16:50 Premier build de l'image (1 min 09 s), import du petit jeu (0,3 s dans la commande, 4,8 s avec Docker), démarrage. Script de vérification par HTTP (requests) : 2 échecs sur ~110, tous deux des erreurs du script lui-même (hypothèses fausses sur le petit jeu). E-mail de bienvenue reçu avec le bon en-tête et le bon corps.
- 16:55 Commit de la première version.
- 16:53 E-mail : service en panne (503) puis muet (8 s) à l'inscription ; l'inscription répond en 0,41 s ; reprises toutes les ~11 s ; application arrêtée et relancée pendant la panne ; service revenu → les deux e-mails arrivent ~10 s après, une seule fois. File vide ensuite.
- 16:55 Grand jeu généré (script Python, 100 000 / 1 000 000 / 2 000 000 / 1 000 000, 50 000 abonnés vers le compte 1) ; import : 10,9 s dans la commande, 14,8 s pour `run.sh import`.
- 16:56 Mesures (outil `oha` en conteneur, 64 connexions) : fil 680 req/s, p99 139 ms ; profil 930 ; message 950. Trop lent.
- 16:57–17:07 Recherche du goulot (≈ 10 min) :
  - `docker-proxy` entre l'application et la base (port publié) : 23 % d'un cœur → base en réseau hôte, puis socket Unix partagé par un volume. Gain faible.
  - Journal des requêtes PostgreSQL : chaque requête est analysée et planifiée à chaque appel (planification 0,3 à 0,6 ms, plus que l'exécution). Cause : DBAL active par défaut `Pdo\Pgsql::ATTR_DISABLE_PREPARES` (lu dans `vendor/doctrine/dbal/src/Driver/PDO/PgSQL/Driver.php`). Erreur de ma part au passage : j'avais d'abord moi-même activé cette option en croyant gagner un aller-retour. Correction : option à `false` et petite couche `App\Db\Sql` qui garde les requêtes préparées d'une requête HTTP à l'autre (mode worker). Micro-mesure : 0,16 ms par requête au lieu de 0,6 ms.
  - Profilage xhprof (extension installée dans un conteneur jetable) : seules les fonctions natives apparaissent ; utile quand même pour voir que `PDOStatement::execute` dominait.
  - Fil : requête en deux temps (identifiants par parcours d'index seul, puis lecture des 20 messages) et `VACUUM ANALYZE` à l'import pour la carte de visibilité.
  - Gabarits : un seul jeton CSRF par page, boucle des messages en ligne au lieu d'un `include` par message.
  - Résultat : fil 1 400 req/s, profil 1 750, message 2 090. 8 workers aussi rapides que 16 ou 24, p99 meilleur : 8 retenus.
