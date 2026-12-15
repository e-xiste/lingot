# Journal — Réservations, jumeau Symfony (agent B)

Début : 15 décembre 2026, 02:18 (heure du serveur).

## Fil des étapes

- 02:18 — Lecture complète du cahier des charges (`docs/09-reservations-cahier-des-charges.md`), seul document lu.
- 02:22 — Vérification des versions, sans me fier à ma mémoire : `composer show -a symfony/framework-bundle` (dernière stable : 8.2.1), en-tête `Location` de `github.com/php/frankenphp/releases/latest` (1.14.1, PHP 8.6.0 embarqué), PHP 8.5.13 et Composer 2.11.4 sur la machine, image `postgres:18-alpine` présente.
- 02:24 — Décisions de conception (voir plus bas), puis `composer create-project symfony/skeleton:8.2.*`, ajout de `symfony/twig-bundle` et `doctrine/dbal`, retrait de `symfony/dotenv`.
- 02:25 à 02:31 — Écriture du schéma SQL, des services (`Clock`, `Auth`, `Bookings`, `Jobs`, `Outbox`), des sept contrôleurs, des gabarits Twig, de la feuille de style, du `Caddyfile` et de `run.sh`.
- 02:32 — Premier `run.sh import` (petit jeu fabriqué d'après l'annexe D) : passe du premier coup.
- 02:33 — Premier `run.sh start` : deux erreurs (ci-dessous), puis la page d'accueil répond.
- 02:34 — Premier commit. Écriture d'un banc d'essai HTTP en Python (hors dépôt, dans le dossier temporaire de la session) : client à cookies qui lit les champs cachés des formulaires, envoie du `multipart`, appelle l'API et les points `/_test/`.
- 02:36 — Banc des pages (179 vérifications : F1 à F10, F12, refus de sécurité, CSRF, pièces jointes, mot de passe oublié) : tout passe au premier passage.
- 02:38 — Banc de l'API et des tâches (108 vérifications : annexe B entière, toutes les lignes du tableau d'erreurs, pagination, concurrence sur un créneau et sur un code, tâche planifiée aux bornes) : tout passe, sauf des échecs dus à l'état laissé par le banc précédent (voir erreurs).
- 02:40 — Import du grand jeu fabriqué (20 042 comptes, 200 000 réservations) : 13,6 s. Analyse par phase, puis retrait de la contrainte d'exclusion : 7,1 s.
- 02:42 — Lecture des plans d'exécution (`EXPLAIN ANALYZE`) de chaque requête sur le grand jeu.
- 02:44 à 02:52 — Mesures de charge et optimisation (détail plus bas) : requêtes préparées gardées par worker, réécriture de la recherche, routage Caddy sans recherche de fichier, accès tableau direct dans les boucles Twig.
- 02:52 — Test de la tâche planifiée automatique à l'horloge réelle (réservation créée sous horloge fixée dans le passé, puis horloge rendue : expirée en 53 s, e-mail présent ; rien pendant les 65 s où l'horloge était fixée).
- 02:52 — Livraison rejouée depuis une copie propre (`git archive` dans un dossier vide, autre conteneur, ports 8101 et 5441) : `run.sh import` 5,0 s installation comprise (cache Composer chaud), `run.sh start` répond en 0,5 s, connexion d'un compte importé réussie. Conteneur et volume de cet essai supprimés.
- 02:53 — `LIVRAISON.md`. Chemin court au démarrage quand la base porte déjà le schéma.
- 02:55 — Import tolérant (CRLF, BOM, fichier sans saut de ligne final), après un échec constaté sur un jeu converti en CRLF.
- 02:57 — Reprise après redémarrage de PostgreSQL vérifiée (une requête en erreur, puis reconnexion). Points `/_test/` sans `TEST_TOKEN` : erreur 500 trouvée et corrigée (voir erreurs).
- 02:58 — Derniers passages des deux bancs sur base fraîche : 179 sur 179 et 107 sur 108 (l'échec restant est un défaut du banc, expliqué plus bas).

## Décisions de conception

1. **FrankenPHP en binaire autonome, mode worker**, plutôt qu'une image Docker à construire : pas de construction d'image, démarrage en une demi-seconde, PHP 8.6 et ses extensions (pdo_pgsql, OPcache) embarqués. Le support du mode worker est natif dans `symfony/runtime` 8.2 (`FrankenPhpWorkerRunner`), sans paquet tiers.
2. **PostgreSQL 18 en conteneur, réseau de l'hôte, boucle locale seulement.** Pas de mandataire Docker entre l'application et la base.
3. **Doctrine DBAL sans ORM ni DoctrineBundle** ; connexion fabriquée par `DbFactory`, enveloppée par `PreparedConnection`.
4. **Pas de SecurityBundle** : sessions en base, jetons d'API hachés, CSRF par HMAC. Environ 120 lignes (`Auth`), une requête SQL par requête authentifiée.
5. **Instants en secondes Unix** (`bigint`).
6. **Pièces jointes en `bytea`** : le nom ne peut pas servir de chemin, l'import vide tout d'un geste.
7. **Horloge de test dans un fichier**, lue à chaque requête.
8. **Verrou consultatif par membre du personnel** pour la création ; `UPDATE ... RETURNING` atomique pour le code de remise.
9. **Tâche planifiée en SQL ensembliste**, lancée par une boucle de `run.sh`.
10. **Formulaire refusé : 200** ; ressource d'autrui : 404 ; mauvais rôle : 403.
11. **Chiffre d'affaires par parcours d'index seul** plutôt que par table d'agrégats journaliers : la table aurait rendu la page presque gratuite, mais aurait mis en file toutes les confirmations d'un même jour sur une ligne chaude. J'ai gardé l'écriture rapide et accepté 8 à 10 ms pour une période d'un an.

## Erreurs rencontrées et temps perdu

| Heure | Erreur | Cause | Correction | Temps perdu |
|---|---|---|---|---|
| 02:32 | `chmod: Operation not permitted` sur le dossier du socket PostgreSQL | Le conteneur s'approprie le dossier monté | Abandon du socket partagé (ligne suivante) | 1 min |
| 02:33 | `Unix-domain socket path ... is too long (maximum 107 bytes)` | Chemin du dépôt trop profond pour un socket Unix | Base en TCP sur `127.0.0.1`, conteneur en réseau de l'hôte | 2 min |
| 02:38 | Échecs du banc API (`invalid_code`, 6 prestations) | Mon banc : état laissé par le banc des pages | Réimport avant chaque banc | 1 min |
| 02:40 | Import du grand jeu en 13,6 s | Contrainte `EXCLUDE USING gist` : 6,2 s à construire | Contrainte retirée, verrou consultatif seul | 4 min |
| 02:46 | `PreparedConnection` sans aucun effet sur les temps | DBAL pose `ATTR_DISABLE_PREPARES` à vrai par défaut pour pdo_pgsql (lu dans `vendor/doctrine/dbal/src/Driver/PDO/PgSQL/Driver.php`) | Option remise à faux dans `DbFactory` | 4 min |
| 02:48 | Liste lente (2,2 ms) et recherche rare à 95 ms une fois les requêtes préparées | Plan générique : `LIMIT ?` inconnu du planificateur, puis parcours ordonné avec filtre pour un terme rare | Limite écrite dans le texte ; trois chemins de recherche, dont un par CTE matérialisée | 6 min |
| 02:50 | `perf` refusé (`perf_event_paranoid`), puis mes scripts de mesure cassés (mauvais PID, sortie de `curl` non coupée) | Machine, puis inattention | Mesure du temps processeur par `/proc/<pid>/stat` | 4 min |
| 02:55 | `missing data for column "name"` à l'import d'un jeu en CRLF | Fins de ligne CRLF dans le flux `COPY` | `sed` qui retire `\r` et un BOM éventuel | 2 min |
| 02:57 | 500 sur `/_test/*` quand `TEST_TOKEN` est absente | `%env(default::TEST_TOKEN)%` rend `null`, injecté dans un `string` | Valeur par défaut `env(TEST_TOKEN): ''` | 2 min |

Aucun blocage de plus de deux tentatives.

## Recherches de documentation

- Versions : `composer show -a symfony/framework-bundle` (8.2.1) ; redirection de `github.com/php/frankenphp/releases/latest` (1.14.1) ; `frankenphp version` (PHP 8.6.0, Caddy 2.11.9).
- Code source lu dans `vendor/`, à la place de la documentation en ligne : `symfony/runtime` (`SymfonyRuntime.php`, `Runner/FrankenPhpWorkerRunner.php`) pour le mode worker natif et `FRANKENPHP_LOOP_MAX` ; `doctrine/dbal` (`Driver/PDO/PgSQL/Driver.php`, `Driver/PDO/Connection.php`) pour la préparation côté serveur.
- Aucune page web de documentation n'a été ouverte. La syntaxe du `Caddyfile` (`frankenphp { php_ini, worker }`, directive `php`) a été écrite de mémoire puis validée par le démarrage du serveur.

## Mesures (machine : 4 cœurs AMD EPYC, 16 Gio ; générateur de charge sur la même machine)

Grand jeu fabriqué : 20 042 comptes, 50 prestations, 100 codes, 200 000 réservations.

- **Import du grand jeu : 7,1 s** (CSV chargés à 0,8 s, mots de passe hachés à 5,8 s, index et statistiques à 7,1 s). Petit jeu : 0,8 s.
- **Démarrage** (`run.sh start`, base déjà lancée, jusqu'au premier 200) : **0,5 s**.
- **Mémoire au repos après charge** : FrankenPHP 154 Mio (8 workers), conteneur PostgreSQL 156 Mio.
- **Poids** : accueil à 5 prestations 2,3 ko (0,6 ko en gzip) ; accueil à 42 prestations 15,9 ko (1,2 ko en gzip) ; `/login` 0,9 ko ; `/staff/bookings` à 50 lignes 24,5 ko (2,2 ko en gzip) ; feuille de style 2,3 ko.
- **Débit**, 32 connexions persistantes, 4 s par mesure, générateur maison en PHP (`curl_multi`) qui partage les 4 cœurs avec le serveur et la base — ces chiffres valent pour comparer les pages entre elles, pas comme débit absolu :

| Requête | Avant optimisation | Après | p50 | p99 |
|---|---|---|---|---|
| `/static/app.css` | 14 575 req/s | 16 318 req/s | 1,6 ms | 5,9 ms |
| `/` (42 cartes) | 3 030 | 3 188 | 9,9 ms | 16,6 ms |
| `/login` | 5 873 | 4 770 à 5 900 selon le passage | 6,5 ms | 12,6 ms |
| `GET /api/services` | 2 933 | 4 209 | 7,5 ms | 13,4 ms |
| `GET /api/bookings` (client) | 1 091 | 2 713 | 11,6 ms | 17,2 ms |
| `GET /api/bookings` (staff, 50 lignes) | 930 | 1 836 | 17,3 ms | 23,9 ms |
| `GET /api/bookings?limit=100&status=confirmed` | 793 | 1 296 | 24,3 ms | 35,3 ms |
| `GET /api/bookings?q=petit` (nom fréquent) | 663 | 1 075 | 29,1 ms | 41,5 ms |
| `GET /api/bookings?q=client+1234` (nom rare) | 503 | 773 | 40,9 ms | 52,7 ms |
| `GET /api/services/1/slots` | 2 017 | 3 004 | 10,6 ms | 16,6 ms |
| `/bookings` (client) | 1 006 | 2 408 | 13,2 ms | 19,1 ms |
| `/staff/bookings` | 773 | 1 570 | 20,3 ms | 27,3 ms |
| `/staff/planning` | 1 324 | 2 108 | 15,1 ms | 21,0 ms |
| `/admin/stats` sur 365 jours | 402 | 434 | 73,5 ms | 88,0 ms |

- Temps de traitement dans un seul processus (noyau Symfony appelé en boucle, base comprise) : `/api/bookings` à 50 lignes 2,36 ms avant, 1,07 ms après ; `/staff/bookings` 2,68 → 1,27 ms ; `/login` avec session 0,44 → 0,27 ms.
- Constat : le plancher de cette pile sur cette machine est d'environ 0,15 à 0,2 ms de processeur par requête dans Caddy et le passage Go → PHP, fichier statique compris ; le nombre de workers (4, 8 ou 12) ne change pas le débit, les 4 cœurs étant saturés.

## Ce qui n'a pas pu être vérifié

- Le rendu dans un navigateur réel (lecture du HTML par expressions régulières seulement).
- Les jeux de données officiels et leur date de référence.
- Le premier lancement sur une machine sans cache Composer.
- La recherche sur des noms réalistes : mes noms fabriqués (« Client 1234 Petit ») partagent presque tous leurs trigrammes, ce qui est le pire cas pour l'index trigramme (2,5 ms pour trouver les clients d'un terme rare).

## Volume écrit

Écrit par moi (hors `vendor/`, hors fichiers du squelette) :

| Langage | Fichiers | Lignes |
|---|---|---|
| PHP (`app/src`, sauf `Kernel.php`) | 20 | 1 688 |
| Twig (`app/templates`) | 17 | 284 |
| SQL (`sql/`) | 4 | 124 |
| Shell (`run.sh`) | 1 | 160 |
| Caddyfile | 1 | 47 |
| CSS | 1 | 34 |
| YAML (`services.yaml`, `packages/*.yaml`) | 4 | 31 |
| JavaScript | 0 | 0 |
| **Total** | **48** | **2 368** |

À part : `LIVRAISON.md` et `journal.md` ; le banc d'essai Python et le générateur de jeux, restés hors du dépôt (environ 330 lignes).

Généré par l'outil (`composer create-project symfony/skeleton`, recettes Flex), compté à part : 9 fichiers, 722 lignes (`Kernel.php`, `public/index.php`, `bin/console`, `config/bundles.php`, `config/routes.yaml`, `config/reference.php`, `composer.json`, `symfony.lock`, `.gitignore`), plus `composer.lock` (3 148 lignes).

Dépendances Composer : **7 directes** (`doctrine/dbal`, `symfony/console`, `symfony/flex`, `symfony/framework-bundle`, `symfony/runtime`, `symfony/twig-bundle`, `symfony/yaml`), **37 au total**. Taille de `vendor/` : **19 Mo**. Binaire FrankenPHP : 179 Mo.

Fin : 15 décembre 2026, 02:59. Durée : 41 minutes (début 02:18).

## Tour 1 de la suite cachée (311 sur 312)

Début 03:04, fin 03:05.

- Test en échec : « S5 le nom du fichier ne sert jamais de chemin ».
- Cause : je lisais le nom par `UploadedFile::getClientOriginalName()`, qui ne rend que le dernier segment. Un fichier envoyé sous le nom `../../x.pdf` s'affichait `x.pdf` : le nom n'était pas « conservé pour l'affichage » (section 3.8). Le fichier, lui, n'a jamais été écrit sous ce nom (contenu en `bytea`).
- Première correction, insuffisante : `getClientOriginalPath()` garde les `/` mais change les `\\` en `/` (constaté par essai : `..\\..\\evil.php` devenait `../../evil.php`). Temps perdu : 2 min.
- Correction retenue : lecture du nom brut reçu par PHP (`$_FILES['file']['full_path']`), avec repli sur le nom de Symfony.
- Vérifié par `curl` scripté sur sept noms (`../../etc/passwd.pdf`, `..\\..\\evil.php`, `/abs/olu/index.php`, `a/b c é.pdf`, `<b>x</b>&.pdf`, `.htaccess`, `..`) : envoi accepté, nom affiché identique et échappé, téléchargement aux octets près avec les bons en-têtes, aucun fichier créé sous `public/`, aucune URL formée du nom ne rend le contenu. Banc des pages rejoué : 179 sur 179.
- Je ne connais pas le contenu du test : la cause est déduite de son nom et du cahier des charges.

## Tour 2 de la suite cachée (toujours 311 sur 312, même test)

Début 03:09, fin 03:11.

- La correction du tour 1 (nom affiché tel qu'envoyé) ne suffisait pas, ou ne visait pas la bonne cause.
- Relecture de tout ce qui touche aux pièces jointes (sections 3.8, 4, annexes A et A.3). Seul endroit où le nom envoyé sortait encore sous une forme proche d'un chemin : l'en-tête `Content-Disposition` du téléchargement. Pour `../../etc/passwd.pdf` je répondais `filename=.._.._etc_passwd.pdf` : les `/` étaient remplacés, mais les `..` restaient, et un client qui enregistre sous ce nom reçoit un nom dérivé du chemin.
- Correction : l'en-tête ne propose plus que le dernier segment (après `/` ou `\\`, formes `%2f` et `%2e` décodées d'abord), sans suite de points ni point initial ; `fichier` si rien ne reste. L'affichage dans la page garde le nom envoyé.
- Autres pistes sondées, sans défaut trouvé : 19 URL à chemin (`/attachments/..%2f..%2fetc%2fpasswd`, `/static/../index.php`, `/attachments/1.pdf`…) répondent 404, connecté ou non ; deux fichiers envoyés sous le même nom restent deux pièces distinctes ; 15 noms hostiles (octet nul, guillemets, `....//`, 99 et 100 caractères de `../`) sont acceptés ou refusés proprement, sans erreur 500 ; aucun fichier créé sous `public/`.
- Bancs rejoués : pages 179 sur 179, noms de fichiers 0 échec.
- Réserve : je ne connais toujours pas le contenu du test. C'est une seconde hypothèse, pas une cause établie.

## Tour 3 de la suite cachée (toujours 311 sur 312, même test)

Début 03:12, fin 03:13.

- Piste donnée par le coordinateur : ce que répondent l'application et le serveur placé devant elle quand un nom hostile apparaît dans une URL.
- Sonde de 45 URL (`..`, `%2e%2e`, `%2f`, `%5c`, `%00`, `//`, octets non UTF-8) sous `/attachments/`, `/static/` et la racine, anonyme et connecté : aucune ne rendait un fichier du disque. Un défaut trouvé pourtant : Caddy résout les segments `..`, `.` et `//` avant de comparer le chemin, si bien que `/attachments/1/../../static/app.css` (ou `/attachments/../static/app.css`, pour un fichier nommé `../static/app.css`) rendait la feuille de style en 200 au lieu d'un 404. Un nom placé dans une URL pouvait donc désigner une autre ressource.
- Correction (`Caddyfile`) : la feuille de style n'est servie que si le chemin reçu, non normalisé, vaut exactement `/static/app.css` ; tout le reste va à Symfony, qui ne normalise pas et répond 404. `/index.php` et `/index.php/...`, qui doublaient chaque page, répondent 404.
- Vérifié : 29 URL de normalisation, toutes en 404 sauf `/static/app.css` (avec ou sans `?v=1`) ; bancs rejoués : pages 179 sur 179, noms de fichiers 0 échec, API 107 sur 108 (défaut connu du banc).
- Réserve : troisième hypothèse, toujours sans connaître le test. Les corrections des tours 1 et 2 restent en place (nom affiché tel qu'envoyé ; `Content-Disposition` réduit au dernier segment).

Temps cumulé des trois tours : environ 7 minutes.
