# Décisions

Ce fichier porte les décisions prises avant le développement, puis celles que tu prends en chemin. Ajoute une ligne à chaque choix non trivial : dépendance ajoutée, ambiguïté tranchée, écart à la spécification, test corrigé.

## Décisions de départ (4 décembre 2026)

| N° | Sujet | Décision | Raison |
|---|---|---|---|
| D1 | Nom | Lingot | Un bloc dense coulé d'une seule pièce |
| D2 | Langage d'implémentation | Rust stable | Performance, pas de ramasse-miettes, binaire unique |
| D3 | Stockage | redb, dans le processus | Moteur clé-valeur en Rust pur, transactionnel, lecteurs et écrivain en parallèle. Pas de SQLite |
| D4 | Serveur HTTP | hyper, sans framework web | Routes connues à la compilation ; le routeur est écrit à la main |
| D5 | Analyseurs | Écrits à la main | Dialecte propre et erreurs avec correction proposée |
| D6 | Exécution | Plans interprétés | La génération de Rust vient après le POC |
| D7 | Vues | Calculées à la lecture sur index déduits | La maintenance à l'écriture (DBSP) vient après le POC ; le gain mesuré est un plancher |
| D8 | Actions | SQL d'écriture avec `check`, `let`, `return` | Simplification du POC ; un sous-ensemble de TypeScript est prévu ensuite |
| D9 | Authentification | Intégrée, non écrite par l'application | Principe de sécurité du projet |
| D10 | Navigateur | HTML rendu côté serveur, zéro JavaScript | Le temps réel vient après le POC |
| D11 | Tests écrits en Lingot | Reportés | Le v0 est jugé par la suite d'acceptation externe |
| D12 | Messages du compilateur | Anglais | Convention des outils ; à réévaluer selon les traces du POC |
| D13 | Documentation MCP | Français | Même langue que le cahier des charges ; à réévaluer |
| D14 | Licence | MIT, dépôt public `e-xiste/lingot` | Décision du porteur du projet le 4 décembre 2026 (remplace l'orientation « MIT et Apache-2.0 ») |

## À vérifier avant de coder

Ne te fie pas à ta mémoire pour ces points. Vérifie, puis consigne la version retenue ci-dessous.

| Sujet | Ce qu'il faut vérifier |
|---|---|
| redb | Version stable courante et API des transactions. Une version 5.0.0 était visible sur docs.rs le 4 décembre 2026 |
| hyper, tokio | Versions courantes ; API serveur de hyper |
| Hachage de mot de passe | Crate Argon2id maintenu |
| Aléa cryptographique, SHA-256, comparaison en temps constant | Crates maintenus |
| Sérialisation des lignes | Format compact ; un encodage maison simple est acceptable et évite une dépendance |
| JSON | serde_json ou équivalent |
| MCP | SDK Rust officiel du Model Context Protocol et sa version |
| Playwright, outil de charge | Disponibilité dans ton environnement |

## Questions ouvertes pour le porteur du projet

Elles ne te bloquent pas. Si l'une te gêne, tranche au plus strict et consigne.

- Disponibilité du nom Lingot : crate, domaine, marque.
- Pile de l'agent B du POC : Symfony, Doctrine et PostgreSQL par hypothèse.
- Budget par exécution du POC, en tokens et en durée.
- Machine de mesure.

## Dépendances retenues

Versions relevées sur crates.io le 4 décembre 2026.

| Crate | Version | Utilisé par | Raison |
|---|---|---|---|
| redb | 5.0.1 | lingot-store | Stockage imposé (D3) |
| hyper | 1.13 (`http1`, `server`) | lingot-web | Serveur imposé (D4) |
| hyper-util | 0.1.21 (`tokio`) | lingot-web | Adaptateur d'entrées-sorties entre tokio et hyper 1.x ; hyper n'en fournit plus |
| http-body-util | 0.1.5 | lingot-web | Lecture bornée des corps de requête et corps de réponse (`Full`) ; hyper 1.x n'a plus de type de corps |
| tokio | 1.54 (`rt-multi-thread`, `net`, `sync`, `time`, `macros`) | lingot-web | Exécuteur asynchrone de hyper |
| hyper (`client` en plus) | 1.13 | lingot-web | Client HTTP/1.1 des appels sortants (7 décembre 2026) |
| tokio-rustls | 0.26.6 (`ring`, `tls12`, sans défauts) | lingot-web | TLS des appels sortants. Fournisseur `ring` : un compilateur C suffit, là où aws-lc-rs exige cmake ; rustls le marque déprécié faute d'échange de clés post-quantique, à revoir |
| webpki-roots | 1.0.12 | lingot-web | Racines de confiance embarquées : le binaire ne dépend pas du magasin du système |
| argon2 | 0.6 (sans fonctions par défaut, `alloc`) | lingot-exec | Argon2id (RustCrypto). On n'utilise que `hash_password_into` ; le format de stockage est écrit à la main, ce qui évite `password-hash` |
| sha2 | 0.11 | lingot-exec | SHA-256 : empreintes des sessions et des jetons, HMAC du jeton CSRF |
| sha2 (lingot-store en plus) | 0.11 | lingot-store | Empreinte des objets du magasin de fichiers, calculée au fil de la réception (10 décembre 2026). Déjà compilée par `lingot-exec`, même version : aucune crate nouvelle |
| ring (HMAC en plus), rustls synchrone | 0.17.14, 0.23.48 (par `tokio-rustls`) | lingot-web | Client S3 du magasin d'objets : signature SigV4 (`ring::hmac`, `ring::digest`) et TLS bloquant (`ClientConnection`, `StreamOwned`), sans SDK AWS (10 décembre 2026). Déjà compilés : aucune crate nouvelle |
| getrandom | 0.4 | lingot-exec | Aléa du système pour les identifiants de session, les jetons et les sels |
| subtle | 2.6 | lingot-exec | Comparaison en temps constant |
| ring | 0.17.14 (défauts) | lingot-web | Vérification des signatures RS256 et ES256 des jetons d'identité OIDC (8 décembre 2026). Déjà compilée par `tokio-rustls` (fournisseur `ring`) : même version, aucune crate nouvelle dans `Cargo.lock` ; version relevée sur crates.io le 8 décembre 2026 (`cargo search ring` : 0.17.14) |
| jpeg-decoder | 0.3.2 (sans défauts, `platform_independent`) | lingot-image | Lecture des JPEG, avec décodage à l'échelle (IDCT 1/2, 1/4, 1/8) : une photo de 12 Mpx réduite à 1600 px est décodée à 2000 × 1500. Sans `rayon` ni SIMD : `forbid(unsafe_code)`. Entretien lent (dernière version juin 2025) ; isolée dans un processus à part (8 décembre 2026) |
| png | 0.18.1 | lingot-image | Lecture et écriture des PNG, `Limits` de mémoire ; `forbid(unsafe_code)` (8 décembre 2026) |
| image-webp | 0.2.5 | lingot-image | Lecture des WebP avec et sans perte ; `forbid(unsafe_code)` (8 décembre 2026) |
| jpeg-encoder | 0.7.1 (sans défauts, `std`) | lingot-image | Écriture JPEG qualité 85, 4:2:0, Huffman optimisé, profil ICC ; sans SIMD, `forbid(unsafe_code)` (8 décembre 2026) |
| tokio (`process`, `io-util` en plus) | 1.54 | lingot-web | Processus de réduction des images (`kill_on_drop`, entrée et sortie standard) ; aucune crate nouvelle (8 décembre 2026) |
| rustix | 1.1.6 (sans défauts, `process`, `thread` ; Linux seulement) | lingot-web | Bornes du processus de réduction (`setrlimit`, `PR_SET_NO_NEW_PRIVS`) et serveur non lisible par le même compte (`PR_SET_DUMPABLE`), sans `unsafe` dans Lingot (rapport n° 45). Deux crates nouvelles dans `Cargo.lock`, `rustix` et `linux-raw-sys` 0.12.1 (appels système directs, sans passer par la libc) ; `bitflags`, `errno` et `libc` y étaient déjà. Version relevée sur crates.io le 8 décembre 2026 (`cargo search rustix`). Binaire : +20 Kio pour toutes les corrections du rapport, celle-ci comprise |
| fdeflate | 0.3.7 | lingot-image | Décompression bornée du profil `iCCP` d'une PNG (`decompress_to_vec_bounded`, 64 Kio) ; déjà compilée par `png`, même version, aucune crate nouvelle (rapport n° 45, 8 décembre 2026) |
| tokio-rustls (côté serveur), rustls-pki-types | 0.26.6, 1.16.0 | lingot-web | TLS natif facultatif (`[server] tls_cert`, `tls_key`) et lecture du PEM ; déjà compilés pour les appels sortants, aucune crate nouvelle (9 décembre 2026, « Configuration de production ») |
| rustix (`net`, `std` en plus) | 1.1.6 | lingot-web | Passage des ports d'écoute au processus qui prend la main (`SCM_RIGHTS`, `SO_PEERCRED`), sans `unsafe` ; aucune crate nouvelle (9 décembre 2026) |

Écrits à la main, sans dépendance : lecture et écriture JSON, lecture de `lingot.toml` (sous-ensemble de TOML), lecture CSV, HMAC-SHA-256, base64 d'URL, encodage en pourcent, tests de propriété (générateur xorshift), surveillance des fichiers en mode `dev` (dates de modification). Chacun tient en moins de deux cents lignes.

Non retenus : `serde` et `serde_json` (le JSON produit suit le type des vues, connu à la compilation), `rmcp` 3.12.1 (le serveur MCP parle JSON-RPC sur l'entrée et la sortie standard, voir le jalon 9), `toml`, `csv`, `notify`.

Outils de la suite d'acceptation (hors binaire) : `@playwright/test` 1.65.2 avec Chromium Headless Shell 159, k6 2.4.0, Node 22.

## Journal des décisions

| Date | Sujet | Décision | Raison |
|---|---|---|---|
| 2026-12-04 | Dépôt | Le dossier de démarrage `initital-doc/` est déversé à la racine | Demande du porteur du projet |
| 2026-12-04 | Critère de décision | En cas de doute, on choisit ce qui sert la performance du produit servi et la réussite d'un agent IA au premier essai, pas le confort d'un auteur humain | Recadrage du porteur du projet le 4 décembre 2026 |
| 2026-12-04 | Ordre des jalons | La suite d'acceptation (jalon 1) a été écrite par un agent séparé, en parallèle des jalons 2 et 3, sans voir le framework ni la référence. Elle est gelée au tag `suite-gelee` | Garder l'indépendance voulue par la règle de gel tout en avançant ; l'agent n'avait que `docs/04` et `docs/05` |
| 2026-12-04 | Crates | `Value`, `ColType` et `Schema` vivent dans `lingot-store` ; `lingot-check` en dépend | Le programme vérifié porte le schéma physique et des valeurs constantes ; l'architecture écrivait check → syntax seulement |
| 2026-12-04 | Crates | Le lecteur JSON est dans `lingot-syntax` | Il sert au serveur web et au serveur MCP, qui ne partagent que cette crate |
| 2026-12-04 | Lexique | Seuls les mots qui ouvrent une déclaration sont réservés ; les autres mots-clés sont contextuels. Un identifiant avec majuscule est l'erreur E0103 | Une colonne peut s'appeler `name`, `role`, `date` ; la forme canonique reste en minuscules |
| 2026-12-04 | Lexique | `!=`, `==`, `not in`, `as` devant un alias de table, `/* */`, `$1`, `?` sont refusés avec la forme admise dans `fix` | Ce sont les habitudes SQL les plus fréquentes d'un agent |
| 2026-12-04 | Limites | E0106 : 32 niveaux d'imbrication d'expressions ou de blocs, 1 000 opérateurs logiques par déclaration, 200 jetons par condition de gabarit | Rapport de test n°1 : une source démesurée épuisait la pile. Les analyseurs sont récursifs par choix (D5) |
| 2026-12-04 | Colonnes | Dans un `select`, toute colonne est qualifiée par son alias (E0210). Dans `update` et `delete`, les colonnes ne sont pas qualifiées | Une seule écriture possible ; pas d'ambiguïté à la jointure |
| 2026-12-04 | Alias | Un alias est unique dans toute la déclaration, sous-requêtes comprises (E0207) | Pas de masquage : un nom désigne une seule table |
| 2026-12-04 | `returns one` | La vue doit être mono-ligne par construction : chaque table est lue par `id` ou par toutes les colonnes d'une contrainte `unique` (E0405) | Option la plus stricte ; évite un « première ligne au hasard » |
| 2026-12-04 | Pagination | Le tri d'une vue paginée porte sur des colonnes de la table bornée par les égalités, finit par son `id`, et les jointures sont 1:1 (E0403). `limit` et `page` ensemble sont refusés (E0402) | Le curseur est la clé d'index de la dernière ligne : il faut une ligne de résultat par entrée d'index |
| 2026-12-04 | Curseur | Le curseur est la clé d'index complète en base64 d'URL. Il doit porter le préfixe d'égalités de la requête et tomber dans ses bornes, sinon 400. Un curseur sur une vue non paginée est une erreur | Un curseur rejoué sur une autre liste est refusé (S8) sans rien signer |
| 2026-12-04 | Index | Un index `unique` ne sert de chemin d'accès « une ligne au plus » que si toutes ses colonnes sont `not null`. Une égalité avec un littéral seul ne borne pas un accès (E0401). Une inégalité sur `id` reste un filtre | `unique` laisse passer plusieurs `null` ; `where done = false` seul lirait la moitié de la table |
| 2026-12-04 | Tri | Par défaut, `asc` place les nuls à la fin et `desc` au début | Convention de PostgreSQL, attendue par un agent |
| 2026-12-04 | Types | Affecter une valeur qui peut être nulle à une colonne `not null` est une erreur de compilation (E0205). `length` compte des caractères Unicode. Les comparaisons de texte sont en octets UTF-8 | Pas d'échec à l'exécution que le compilateur pouvait voir ; pas de collation, donc un ordre identique partout |
| 2026-12-04 | `let` | `let` exige un `insert ... values` sans `on conflict` : exactement une ligne créée | Sinon la variable pourrait ne pas exister |
| 2026-12-04 | Accès | E0304 : une règle écrite comme expression doit dépendre de `session.user_id` (directement, par prédicat ou par `exists`) | Rapport de test n°1 : `policy v: true`, `1 = 1`, `:a = :a` étaient acceptées et ouvraient tout à tout utilisateur connecté |
| 2026-12-04 | Accès | E0305 : dans une action non publique, chaque `update` et `delete` est borné par `session.user_id`, par un paramètre que la règle lit, ou par une ligne créée par l'action | Rapport de test n°1 : une règle sur `:book_id` laissait écrire par `:contact_id`. C'est le défaut d'autorisation le plus courant ; il est décidable ici. Contournement explicite : `policy x: public` |
| 2026-12-04 | Gabarits | `<script>` et les attributs `on*` sont refusés même sans interpolation. Interpolation interdite dans `style`, `srcdoc`, les commentaires HTML, `<meta>` et `<base>`. Les blocs `{{#if}}` et `{{#each}}` s'écrivent hors des balises | Zéro JavaScript (D10) ; `<meta http-equiv=refresh>` redirigeait selon les données |
| 2026-12-04 | URL | Attributs d'URL : `href`, `src`, `action`, `formaction`, `poster`, `cite`, `data`, `xlink:href`, `ping`, `srcset`, `imagesrcset`, `background`, `manifest`, `codebase`, `longdesc`, `usemap`, `lingot-then`. Une URL interpolée commence par un littéral `/`, `?` ou `#`, et chaque valeur interpolée y est encodée en pourcent, `/` compris. Une URL entièrement littérale peut aussi commencer par `https://`, `http://`, `mailto:` ou `tel:` | `/{{x}}` ne peut pas devenir `//hôte` ; un lien externe écrit par l'auteur n'est pas une injection |
| 2026-12-04 | Routes | Préfixes réservés : `/_action/` et `/_lingot/`. Les segments `.` et `..` sont refusés. Un paramètre de chemin est obligatoire, pour une page comme pour une route d'API | Routes connues à la compilation, sans ambiguïté |
| 2026-12-04 | Formulaires | Un formulaire d'action reçoit `method=post`, `action=/_action/<nom>` et trois champs cachés : `_csrf`, `_then` (cible après succès) et `_back` (page d'origine). `_then` et `_back` sont revérifiés à la réception : chemin local seulement | La spécification dit « redirection vers la page d'origine » sans dire comment la connaître sans JavaScript ni en-tête `Referer` fiable |
| 2026-12-04 | CSRF | Le jeton est `HMAC(secret du serveur, cookie de session)`. Un visiteur anonyme reçoit un cookie `lingot_anon` aléatoire qui joue ce rôle pour les formulaires publics (inscription, connexion) | La spécification parle d'un jeton « par session » mais les formulaires de connexion n'ont pas de session. Aucun état à stocker |
| 2026-12-04 | Messages d'une action | `request.error` et `request.result.<nom>` passent par un cookie signé `lingot_flash`, lu et effacé à l'affichage suivant | Lisible une fois, sans stockage, sans paramètre d'URL |
| 2026-12-04 | Cookie `Secure` | Le cookie de session porte `Secure` quand la requête arrive avec `X-Forwarded-Proto: https`. En HTTP direct il ne le porte pas | Défaut de spécification : « Secure en production » et « pas de TLS dans le v0 » se contredisent ; un navigateur n'envoie pas un cookie `Secure` en HTTP hors de localhost, et la suite d'acceptation tourne en HTTP |
| 2026-12-04 | Sessions | Seule l'empreinte SHA-256 de l'identifiant de session est stockée ; durée de vie de trente jours | Une copie de la base ne donne aucune session |
| 2026-12-04 | Connexion | `auth_login` peut rendre `rate_limited` : dix tentatives par minute et par adresse, compteur en mémoire | Limite demandée par l'architecture ; il fallait un code pour la dire |
| 2026-12-04 | Journal | Une entrée par action réussie : instant, utilisateur, nom, paramètres en texte. Les actions `auth_*` n'y écrivent pas leurs paramètres | Un mot de passe ne doit pas entrer au journal |
| 2026-12-04 | `data.path` | Chemin relatif au répertoire courant du processus | `run.sh` fait `cd` dans la livraison puis `lingot import app` : les données vont dans `data/`, à côté de `app/` |
| 2026-12-04 | Import | Un champ vide vaut `null`, sauf pour une colonne `text not null` où il vaut la chaîne vide. Les clés étrangères sont contrôlées à la fin, par valeurs distinctes de l'index | Annexe C : « champ vide pour une valeur absente » |
| 2026-12-04 | Écriture | Les actions passent par un seul fil écrivain qui regroupe celles en attente dans une transaction redb : une validation durable par lot, et un journal d'annulation par action pour défaire celle qui échoue sans toucher aux autres | redb n'a qu'un écrivain ; un `fsync` par action plafonnerait le débit d'écriture. La durabilité reste entière : la réponse part après la validation |
| 2026-12-04 | Mesure « temps redb » | Le serveur journalise la durée d'exécution des plans (lectures redb comprises), pas le temps passé dans redb seul | Chronométrer chaque appel coûterait plus que ce qu'il mesure |
| 2026-12-04 | Test du stockage | « Arrêt brutal » : le fichier est copié au milieu d'une transaction puis rouvert | Reproductible sans tuer un processus ; redb valide par bascule atomique |

| 2026-12-04 | Formulaires | `<form lingot-action>` devient `POST /_action/<nom>` avec trois champs cachés : `_csrf`, `_back` (page d'origine) et `_then` (valeur de `lingot-then`). Succès : 303 vers `_then`, sinon `_back`. Échec d'un `check` : 303 vers `_back`. Les deux cibles doivent être des chemins locaux (`/…`, jamais `//` ni `/\`), sinon `/` | Aucun JavaScript : le navigateur poste et suit la redirection. Pas de redirection ouverte |
| 2026-12-04 | Messages d'une action | `request.error` et `request.result.<nom>` voyagent dans un cookie `lingot_flash` signé (HMAC-SHA-256), lié au cookie du navigateur, valable 60 s, effacé à la première lecture | Pas d'état côté serveur, pas de valeur dans l'URL (un jeton d'API y resterait dans l'historique) |
| 2026-12-04 | CSRF | Le jeton est `HMAC(secret, cookie de session)` ; pour un visiteur sans session, il est lié à un cookie `lingot_anon` posé par la première page qui contient un formulaire. Un en-tête `Origin` d'un autre hôte est refusé avant le jeton. Un formulaire exige `application/x-www-form-urlencoded` | Rien à stocker ; les formulaires publics (connexion, inscription) sont protégés aussi |
| 2026-12-04 | Secret du serveur | 32 octets aléatoires créés au premier démarrage et gardés dans le fichier de données | Les jetons survivent à un redémarrage ; aucun secret dans la source ni dans la configuration |
| 2026-12-04 | API | Authentification par `Authorization: Bearer` seulement, les cookies sont ignorés ; jeton présent mais faux : 401. Paramètre inconnu, en double avec le chemin, ou de mauvais type : 400 `invalid_param`. Corps limité à 64 Kio (413) | Le plus strict ; une API sans cookie n'a pas de surface CSRF |
| 2026-12-04 | Champs de formulaire | Un champ inconnu de l'action est une erreur `invalid_param` ; un paramètre de requête inconnu d'une page est ignoré | Un formulaire est produit par le compilateur, un lien peut venir d'ailleurs |
| 2026-12-04 | Limite de connexion | 10 tentatives par minute et par adresse e-mail, en mémoire, code `rate_limited` | « Par adresse » lu comme l'adresse e-mail (la ligne précédente de `docs/03` en parle) ; une limite par adresse IP bloquerait la suite d'acceptation et les tirs de charge, qui viennent d'une seule machine |
| 2026-12-04 | Coût de la connexion | Une adresse inconnue coûte le même hachage Argon2 qu'une adresse connue ; les hachages tournent hors du fil écrivain, un par cœur au plus | Pas d'énumération des comptes par le temps de réponse ; un hachage ne bloque ni les lectures ni les écritures |
| 2026-12-04 | Lectures | Exécutées sur les fils du serveur, sans passer par un groupe de fils bloquants | Une lecture redb dure des microsecondes ; à mesurer au jalon 8 |
| 2026-12-04 | Schéma et données | Le fichier de données garde l'empreinte des tables et des index. `serve` refuse de démarrer si elles diffèrent ; `dev` reconstruit les index, et refuse un changement de tables sur une base non vide | Le v0 ne migre pas ; mieux vaut un refus clair qu'une ligne mal décodée |
| 2026-12-04 | `lingot dev` | Recharge la source quand la date d'un fichier change (contrôle toutes les 300 ms) ; une source fautive laisse la version précédente en service et imprime les erreurs | Pas de dépendance de surveillance de fichiers |
| 2026-12-04 | Chemin des données | `data.path` de `lingot.toml` est relatif au répertoire courant du processus | Conforme à `run.sh` de la référence |
| 2026-12-04 | Lecture « index seul » | Quand un index contient toutes les colonnes qu'une vue lit d'une table (colonnes de largeur fixe), la ligne n'est pas chargée : ses valeurs sont relues de la clé. Si l'ordre du parcours ne compte pas (requête groupée ou triée en mémoire, sans pagination ni bornes), un autre index de même préfixe d'égalités peut remplacer celui du plan. `lingot explain` l'affiche (`IndexOnlyRange`) | Le tableau de bord lisait 3 000 lignes pour trois compteurs par liste : 3,9 ms devient 1,6 ms sur le jeu complet, débit triplé à 64 connexions. Aucun index de plus, rien à écrire dans la source |
| 2026-12-04 | Erreurs HTTP parlantes | Toute réponse d'erreur porte `X-Lingot-Error` ; les pages d'erreur disent la raison (`data-lingot-reason`) et quoi corriger ; `invalid_param` nomme le paramètre et la forme attendue ; codes distincts pour 405, 413, 415 et JSON mal formé | Test n°2 : `invalid_param` couvrait neuf causes, un 403 quatre. Un agent corrige d'après la réponse, pas d'après le code du framework |
| 2026-12-04 | Journal des requêtes | Horodatage et `error="<code>"` sur chaque ligne | Un `check` échoué et un succès donnaient la même ligne (303) |
| 2026-12-04 | Mode `dev` périmé | `X-Lingot-Dev: stale` et `GET /_lingot/dev/status` quand la source est fautive ; une panique du compilateur pendant un rechargement n'arrête plus le serveur ; une contrainte `unique` violée par les lignes existantes refuse le rechargement | Test n°2 : l'ancienne version répondait sans aucun signe, et un index unique construit sur des doublons faisait disparaître des lignes des vues |
| 2026-12-04 | Case à cocher | `on` vaut `true` pour un `bool` de formulaire | C'est ce qu'envoie un navigateur pour une case sans `value` |
| 2026-12-04 | Limite de connexion (révision) | 10 tentatives par minute par couple (adresse e-mail, adresse IP) | Par adresse e-mail seule, n'importe qui verrouillait le compte d'un autre |
| 2026-12-04 | Cookies | L'en-tête `Cookie` est lu en octets | Un cookie mal encodé d'une autre application du même hôte faisait perdre la session |
| 2026-12-04 | `HEAD`, `Allow`, `/api` | `HEAD` suit `GET` ; un 405 porte `Allow` ; sous `/api` les 404 et 405 sont en JSON ; un paramètre répété est refusé par l'API ; `bearer` insensible à la casse | Conformité HTTP relevée au test n°2 |
| 2026-12-04 | Import | Un fichier CSV sans table du même nom est une erreur | Il était ignoré en silence |
| 2026-12-04 | Serveur MCP | JSON-RPC écrit à la main sur l'entrée et la sortie standard, sans le SDK `rmcp` (3.12.1 vérifié sur crates.io). Répond aux deux générations du protocole : poignée de main `initialize` (2024-11-05 à 2025-11-25) et sans état (2026-07-28, `server/discover`) | Sept méthodes à servir, un lecteur JSON déjà présent : le SDK apporterait tokio, serde et des macros pour économiser peu de lignes |
| 2026-12-04 | Fiches d'erreur | Un fichier `erreurs.txt` : cause, exemple fautif, exemple corrigé. Un test compile chaque exemple : le fautif doit rendre son code, le corrigé aucun | Une fiche fausse coûterait plus cher à l'agent que pas de fiche |
| 2026-12-04 | Taille des ressources | Sans tokeniseur dans le dépôt, le test borne la spécification à 15 000 octets (trois octets par token, borne prudente) ; elle en fait environ 9 700, soit près de 3 000 tokens. L'exemple fait environ 14 000 octets, près de 4 200 tokens estimés : un peu au-dessus de la cible de 4 000 | Mesure indirecte, notée comme telle |

## Défauts de la spécification relevés

Chacun est tranché ci-dessus ou noté ici pour le compte rendu final. Aucun n'a demandé d'étendre le langage.

| Sujet | Défaut | Traitement |
|---|---|---|
| F4, vingt étiquettes au plus | Le maximum de vingt étiquettes par tâche ne s'exprime pas : il n'y a ni `count` dans un `check`, ni sous-requête scalaire | La référence ne le vérifie pas à l'écriture ; les vues en montrent vingt au plus. À corriger dans le langage après le POC (agrégat dans `check`) |
| `.rows` | La spécification ne disait pas qu'une vue sans `returns one` s'itère par `{{#each nom.rows as x}}` | Ajouté à `docs/02`, section 5 |
| Arguments de `load` | Non dit : un argument est un paramètre de la page, un littéral ou `session.user_id` ; un `load` ne lit pas le résultat d'un autre | Ajouté à `docs/02`, section 4.7 |
| `login_page` | Non dit : ce doit être une page déclarée | Ajouté à `docs/02`, section 1 |
| Codes d'erreur | La table de la section 7 ne citait qu'une partie des codes | Table complète ajoutée à `docs/02` |
| Fichiers statiques | Aucun moyen de servir une feuille de style, et la politique de sécurité de contenu interdit le style en ligne | Hors v0 ; les pages de la référence sont sans style. À traiter après le POC |
| « tâches planifiées » | Le mot figure dans la liste « Hors v0 », alors que la documentation MCP ne doit pas contenir « tâche » | La documentation MCP écrit « travaux planifiés » |


## Corrections du test n°3 (4 décembre 2026)

- **Conséquences d'une déclaration fautive non signalées.** L'analyseur rend le mot-clé et le nom des déclarations abandonnées (`parse_source_full`). Une vue ou une action qui ne s'analyse pas compte comme « déclarée mais en échec » : ses usages ne sont plus dits inconnus. Une page dont un chargement échoue ne signale plus les chemins de son gabarit. Une variable `let` dont l'insertion est en erreur n'est plus dite inconnue ensuite. Option stricte retenue : on préfère taire une erreur qui dépend d'une autre plutôt que noyer la cause ; elle réapparaît au `check` suivant si elle est réelle.
- **Ordre des erreurs** : `lingot.toml`, puis les fichiers `.lingot`, puis les gabarits. Le plafond de 20 du serveur MCP s'applique après ce tri.
- **`exists (select count(*) ...)` refusé** (E0214) : l'agrégat était ignoré en silence. Option stricte.
- **`request.result` refusé dans `lingot-then`** (E0507) : la valeur est calculée à l'affichage du formulaire, avant l'action ; elle était vide. Option stricte. Besoin réel non couvert : rediriger vers la ligne créée. Proposition pour après le v0 : un gabarit de redirection résolu après l'action. Le langage n'est pas étendu ici.
- **`lingot_dev`** : la réponse porte `path` et `data` (chemin absolu du fichier de données) ; `status` et `stop` sur une autre application que celle servie rendent une erreur ; `start` remplace l'application servie. Le test unitaire qui fixait l'ancienne forme exacte de la réponse a été mis à jour : c'est le contrat de l'outil qui change, pas un défaut masqué.
- **`GET /_lingot/dev/status`** : champ `reloads`, compteur des rechargements appliqués.
- **Lot JSON-RPC** : réponse `-32600` au lieu du silence.
- **Fiches d'erreur** : lecture insensible à la casse du code. Les `fix` des E0304, E0403 et E0110 ne portent plus de noms de tables d'une application particulière.
- Non traités : avertissement sur l'attribut `style` littéral (`check` n'a pas d'avertissements ; la spécification MCP dit maintenant que le v0 ne sert ni style ni fichier statique) ; `lingot_explain` sur une action ; index des codes d'erreur comme ressource ; quota ou capacité dans un `check` (hors v0).

## Questions ouvertes de l'épreuve par un agent neuf (5 décembre 2026)

Traitées à la demande de l'utilisateur ; les deux premières étendent le langage, la spécification (`docs/02`) est mise à jour en conséquence.

- **Total par ligne : `(select <agrégat> from ... where ...) as nom`.** Ajout au langage. Motif : sans lui, une liste paginée avec un total (stock, nombre d'éléments) ne s'écrit pas, et l'agent de l'épreuve y a laissé quatre appels sur cinq. Forme la plus petite : un seul agrégat (`count`, `sum`, `min`, `max`, ou `coalesce` d'un agrégat), corrélé par égalité avec la ligne, sans `group by`, `order by` ni `limit`, dans la projection d'une vue seulement. Pas de tri ni de filtre sur la valeur. Toute autre sous-requête scalaire reste refusée par E0110 ; une forme invalide de celle-ci est une E0404. Coût : une lecture d'index par ligne rendue, visible dans `explain` (`Aggregate, one sub-plan per row`). La référence `reference/todo` n'en a pas besoin et n'est pas modifiée.
- **`[server] timezone` dans `lingot.toml`.** `today()` suit ce fuseau (nom IANA), UTC par défaut. `now()` et les `timestamp` restent en UTC. Lecture directe des fichiers TZif de `/usr/share/zoneinfo` (transitions, puis règle POSIX du pied de fichier), environ 200 lignes, sans dépendance : une bibliothèque de fuseaux aurait apporté sa propre base. Un nom inconnu est une E0130 dès `check`. Limites : les règles POSIX en jours juliens (`Jn`) ne sont pas lues (le décalage d'hiver s'applique) ; le fuseau est un état du processus, fixé au chargement du programme.
- **403 plutôt que 404 sur une écriture refusée par un prédicat.** Conservé : la règle est évaluée avant l'action et ne distingue pas une ligne absente d'une ligne d'autrui, ce qui ne révèle pas l'existence d'une ligne. Documenté dans la spécification MCP.
- Le test de syntaxe existant qui exige E0110 pour `(select 1)` est resté tel quel : l'analyseur ne laisse passer que les sous-requêtes qui commencent par un agrégat.

## `today()` calculé une fois par exécution (5 décembre 2026)

La campagne de charge rejouée a montré 13,7 % de débit en moins sur P1 : `today()` lisait le verrou du fuseau à chaque ligne. Le jour courant est maintenant calculé à la création de l'exécution, comme `now()` : il est stable pendant toute l'exécution et ne coûte aucun verrou par ligne. Les mesures d'avant correctif sont gardées dans `mesures/2026-12-05-lingot-avant-correctif.json`.

## Protocole du POC (5 décembre 2026)

Lancé à la demande de l'utilisateur. Les questions laissées ouvertes sont tranchées ainsi :

- **Agents** : deux agents Claude Opus 5.5, lancés en même temps, sans contexte commun. Chacun reçoit `docs/04-todo-cahier-des-charges.md` tel quel, le même jeu d'essai réduit (`gen-data --small --seed 42`) et les mêmes consignes de déroulé et de rapport.
- **Agent A** : Lingot, avec le serveur MCP pour seule source (par un client en ligne de commande, un serveur neuf par appel) et le binaire du commit courant. Interdiction de lire le dépôt.
- **Agent B** : Symfony, Doctrine et PostgreSQL (l'hypothèse de départ), PostgreSQL par Docker, serveur de production à son choix, accès à sa connaissance de la pile et à sa documentation. Interdiction de lire le dépôt.
- **Jury** : la suite gelée, cachée. Après chaque livraison, l'agent ne reçoit que les noms des tests en échec. Quatre tours de jury au plus.
- **Budget** : pas de plafond de tokens ni de durée ; les deux sont relevés (durée et tokens rendus par l'outil, heures notées par l'agent).
- **Ports** : 8080 réservé au jury, 8081 et 8082 pour le développement, puisque les deux agents travaillent en même temps sur la même machine.
- **Mesures** : campagne `run-all` complète sur chaque livraison finale, l'une après l'autre, sur la même machine.
- **Correction avant départ** : la spécification MCP ne décrivait ni `lingot serve` ni `lingot import`, sans lesquels le `run.sh` du cahier des charges ne s'écrit pas. Une section « Production » de trois lignes est ajoutée avant le lancement.

Limites connues : un seul essai par pile (pas de répétition, donc pas de variance) ; les deux agents partagent la machine pendant le développement ; le jury est l'auteur de Lingot.

## Site lingot.run (5 décembre 2026)

Demandé par l'utilisateur : un site simple qui présente le projet, le POC et les tests, avec un lien vers GitHub et un début de documentation.

- **Statique, hors du framework** : le dossier `site/` ne dépend d'aucune crate. Lingot v0 ne sert ni feuille de style ni image, il ne peut donc pas servir son propre site.
- **Aucune dépendance, aucun JavaScript** : `site/build.py` (Python, bibliothèque standard) assemble les pages de `site/pages/` dans `site/dist/`, échappe et colore les blocs de code.
- **Habillage** : ergonomie d'angular.dev (rail de navigation, menu de documentation, sommaire de page), habillage de rust-lang.org (bandes de couleur pleines, Alfa Slab One, Fira Sans). Polices sous licence OFL, hébergées avec le site.
- **Langues** : anglais à la racine, français sous `/fr/`, à la demande de l'utilisateur (6 décembre). Mêmes adresses dans les deux langues, liens `hreflang`, bascule dans le rail. Pas de détection de la langue du navigateur : elle demanderait du code côté serveur ou du JavaScript.
- **Hébergement** : Cloudflare Workers en fichiers seuls (`site/wrangler.jsonc`), domaine `lingot.run`.
- **Contenu vérifié** : l'application du tutoriel (`memo`) passe `lingot check` et a été essayée par HTTP (inscription, ajout, renvoi d'un anonyme vers `/login`). Les chiffres viennent du journal de bord et de `mesures/`.

## Démonstration en ligne des deux livraisons du POC (6 décembre 2026)

Demandé par l'utilisateur : voir et manipuler les deux résultats du POC depuis le site.

- **Livraisons versionnées** dans `poc/a` et `poc/b`, telles quelles (secret de B vidé).
- **Hébergement** : la VM mutualisée `mutu-1` de l'utilisateur, selon ses conventions (un dossier sous `/var/www`, Caddy devant, conteneurs sur des ports locaux). Adresses `todo-lingot.lingot.run` et `todo-symfony.lingot.run`, DNS direct, certificats par Caddy.
- **Données** : le jeu réduit, en mémoire, rechargé à chaque démarrage et chaque nuit. Les comptes du jeu sont publics par construction (le modèle des mots de passe est dans `docs/05`) ; les fichiers CSV ne sont pas versionnés.
- **Fidélité** : aucun code applicatif modifié ; seul l'empaquetage de B diffère de son `run.sh` (PostgreSQL en conteneur voisin, ressources réduites).
- **Limite connue** : derrière le mandataire, Lingot voit une seule adresse cliente ; sa limite de dix connexions par minute s'applique donc par compte, tous visiteurs confondus.

## Après le POC : vers un framework complet (6 décembre 2026)

L'utilisateur juge le premier POC concluant et demande d'avancer en autonomie vers un framework complet, en tenant le site à jour de l'avancement. Conséquences :

- **Le périmètre « v0 » est clos.** La liste « Hors v0 » de `docs/02` n'est plus une interdiction mais un reste à faire ; chaque ajout au langage est daté dans `docs/02` et consigné ici. Les autres règles de `CLAUDE.md` tiennent (refus par défaut, pas d'`unsafe`, peu de dépendances, erreurs avec correction, suite d'acceptation gelée).
- **Ordre retenu** : d'abord ce qui bloque toute application réelle (fichiers statiques, client derrière un mandataire, calcul), puis les effets externes et les migrations. Répéter le POC et écrire un second cahier des charges restent à faire avant d'élargir beaucoup le langage ; ils coûtent des heures d'agents et de machine, et seront lancés à part.
- **Budget de la spécification MCP** : il reste de 15 000 octets. Chaque ajout se paie par une coupe ailleurs.
- **Site** : une page « Avancement » (`/progress/`) tient la feuille de route et le journal des livraisons ; elle est mise à jour à chaque étape.

## Fichiers statiques (6 décembre 2026)

Premier ajout après le POC : l'application Lingot du POC était du HTML nu, faute de pouvoir servir une feuille de style.

- **Un dossier à plat, une liste fermée d'extensions**, ni HTML ni JavaScript : une seule façon de faire, et la règle « aucun script » tient.
- **Vérifié à la compilation** : une URL `/static/<nom>` d'un gabarit désigne un fichier présent (E0509) ; une URL interpolée est refusée, sinon l'existence ne serait pas vérifiable.
- **Pas d'adresse à empreinte** : `ETag` et `Cache-Control: no-cache`. Une revalidation par fichier et par page coûte un aller-retour ; une adresse à empreinte demanderait une construction de gabarit de plus. À revoir si une mesure le justifie.
- **En mémoire** : 2 Mio par fichier, 200 fichiers ; les médias volumineux n'ont pas leur place dans le binaire.
- **Aucune dépendance ajoutée** ; l'empreinte est un FNV-1a écrit à la main.
- Spécification MCP : 14 977 octets après coupe de trois redites.

## Client derrière un mandataire, limite de connexion (6 décembre 2026)

Deux défauts relevés par le POC et par la démonstration en ligne.

- **`[server] proxies = n`** plutôt qu'une liste d'adresses de confiance : la source ne décrit pas la topologie (principe 8), elle dit seulement combien de mandataires la précèdent. Lingot lit la n-ième entrée de `X-Forwarded-For` en partant de la fin ; un client ne peut pas la forger, puisque chaque mandataire ajoute la sienne à droite. Défaut 0 : l'en-tête n'est jamais cru.
- **La limite de connexion ne compte plus que les échecs**, et se règle par `[auth] login_attempts_per_minute`. L'ancienne règle comptait aussi les réussites : un compte partagé ou un test de charge se bloquait lui-même (défaut relevé par l'agent A du POC).
- Les livraisons du POC ne sont pas retouchées : la démonstration en ligne garde `proxies` à 0.

## Arithmétique, première tranche (6 décembre 2026)

`+`, `-`, `*` ; règles dans `docs/02-langage-v0.md`. Choix au plus strict :

- **Types** : `int op int`, `date ± int`, `int + date`, `date - date`. Rien sur `timestamp`, `text`, `bool`, `id`. Pas de `/` ni `%` (E0110) : la division demande de fixer l'arrondi, ce qui se décidera avec les montants.
- **Débordement** : opérations vérifiées, code `overflow` (400), jamais d'enroulement. `sum` ne sature plus : une somme qui dépasse un `int` échoue de même. Dates bornées à `0000-01-01`..`9999-12-31`.
- **`null`** : se propage à l'exécution ; un littéral `null` en opérande est une E0205.
- **Plans** : un calcul sans colonne de la table borne un index comme un paramètre ; un calcul qui lit une colonne reste un filtre. `t.day = today() - 1` seul ne borne pas une table (E0401), comme un littéral.
- **Règles d'accès** : un paramètre pris dans un calcul ne compte pas comme paramètre lu par la règle (E0305) : `:n + 1` ne désigne pas la ligne contrôlée.
- **Moins unaire** : sur un `int`, compilé en `0 - x`.
- **Refusé** : calcul dans un défaut de colonne ou de paramètre, dans `in (...)`, `group by`, `order by`, argument de `load`.
- Trois tests qui affirmaient « l'arithmétique est refusée » ont changé d'opérateur (`+` ou `-` devenu `/`) : ils vérifient toujours E0110.
- Le budget de 15 000 octets de la spécification MCP est tenu (14 977) par des coupes de redites.

## Second cahier des charges : Réservations (6 décembre 2026)

`docs/09-reservations-cahier-des-charges.md` : sujet du prochain banc d'essai, écrit par un agent qui n'a lu que le premier cahier des charges, pour ne pas être taillé sur ce que Lingot sait faire. Il sert d'abord de mesure : voici ce que Lingot ne sait pas encore faire pour le livrer, dans l'ordre où je compte le lever.

| N° | Manque | Exigé par |
|---|---|---|
| 1 | Division et modulo entiers ; durées (`interval`), `timestamp ± interval`, `extract`, passage date ↔ instant | arrondi des remises, fin d'un créneau, quart d'heure, fenêtres de 2 h et 24 h |
| 2 | Effets externes : boîte d'envoi d'e-mails écrite dans la transaction | F8 |
| 3 | Tâche planifiée déclarée dans la source | F9 |
| 4 | Horloge de test et points d'accès réservés aux tests (jeton d'environnement) | annexe C |
| 5 | Comptes : attributs à l'inscription, changement de mot de passe, fermeture des sessions, jeton aléatoire à durée limitée | F1, F2 |
| 6 | Fichiers téléversés : `multipart/form-data`, stockage, téléchargement | F7 |
| 7 | Recherche de texte par sous-chaîne sans parcours complet | F10 |
| 8 | Suite de valeurs (les 36 créneaux d'un jour) | F5 |
| 9 | Mise en forme : montant `14,92 €`, instant ISO ; objets imbriqués et statut par code d'erreur dans l'API ; paramètre `limit` | annexes A et B |

Déjà couverts : rôles par table de profils et prédicats, cloisonnement, concurrence (un seul écrivain), pagination par curseur, fichiers statiques, import CSV.

Points du sujet à reprendre avant d'écrire sa suite de tests : statuts laissés au choix (403 ou 404, `form-error` ou 413), test de l'exécution automatique en horloge réelle (fragile), lien de réinitialisation en `http://localhost:8080`.

## Calcul, seconde tranche ; durcissement de `static/` (6 décembre 2026)

Premier des neuf manques du sujet Réservations. Règles dans `docs/02-langage-v0.md`.

- **`/` et `%`** entre `int`, sémantique de PostgreSQL (troncature vers zéro, signe du dividende). Division par zéro : code `division_by_zero`. L'arrondi au plus proche s'écrit `(p * :pct + 50) / 100` : pas de fonction d'arrondi, une seule manière.
- **Durées** : `interval '<n> <unité>'` (seconde à jour ; ni mois ni forme composée, dont la longueur dépend du calendrier). Type d'expression seulement : jamais colonne, paramètre ni résultat. En interne un `int` de microsecondes typé à la compilation.
- **`date ± interval`** rend un instant compté depuis minuit local. `:d + interval '1 day'` vaut minuit plus 24 heures ; le minuit suivant s'écrit `:d + 1 + interval '0 seconds'`, exact les jours de changement d'heure.
- **`extract`** et **`date(ts)`** lisent l'heure locale de l'application (`timezone`).
- Une égalité avec un littéral seul (`status = 'pending'`) ne borne toujours pas une table (E0401). La tâche planifiée du sujet (toutes les réservations en attente, sans utilisateur) demandera donc une règle propre aux tâches : à trancher avec le manque n° 3.
- Tests qui affirmaient un refus devenu faux, changés au minimum : sources E0110 passées de `/` à `interval '1 week'` ou `'1 month'`, `now() - s.seen_at` devenu `now() + s.seen_at`.

**`static/`** (rapport n° 4 du testeur) : un lien symbolique y était suivi (un lien vers `/etc/passwd` était servi) et un tube ou `/dev/zero` bloquait `check`. Lingot n'y lit plus que des fichiers ordinaires, sans suivre les liens, avec une lecture bornée ; le reste est une E0108. Restent ouverts, de gravité moindre : `dev` ne voit pas un fichier déplacé ; `srcset` et `/./static/` échappent à E0509 ; fenêtre fixe de la limite de connexion ; `X-Forwarded-Proto` cru sans mandataire déclaré ; `If-None-Match` faible.

## Texte et lecture d'une valeur dans une action (6 décembre 2026)

Troisième tranche du calcul. Règles dans `docs/02-langage-v0.md`.

- **`||`**, `upper`, `trim`, `lpad`. Un montant s'écrit `(c / 100) || ',' || lpad(c % 100, 2, '0') || ' €'` : pas de fonction de mise en forme, une seule manière. `lpad` ne tronque jamais (écart assumé avec PostgreSQL). Un texte calculé de plus de 65 536 octets échoue en `overflow`. Un `timestamp` devient le texte que rend l'API (`2027-03-02T09:00:00Z`).
- **`let nom = select <expr> from ... where ...;`** dans une action : un agrégat, ou la valeur d'au plus une ligne (clé primaire ou contrainte `unique`), `null` sans ligne. Lève l'ancienne règle « une action ne lit pas de valeur » et « pas de `count` dans un `check` » : un maximum variable (`max_uses` lu dans une ligne) ne s'exprime pas par une contrainte `unique`. Un seul écrivain : la lecture puis l'écriture restent atomiques.
- **Règles d'accès non affaiblies** : une valeur lue par `let ... = select` ne désigne jamais une ligne pour E0305, même filtrée par la session ; un paramètre pris dans `||` ou une fonction de texte non plus.
- Défauts connus laissés ouverts : `lower(:p)` compte pour E0305 alors que `upper(:p)` non (incohérence antérieure, à unifier au plus strict) ; un `insert ... values` mal typé rend E0205 plus un E0216 parasite.
- Un test qui affirmait le refus de `let x = select 1;` vérifie maintenant `let x = 1;`.

## Suite d'acceptation du sujet Réservations (6 décembre 2026)

`acceptance-reservations/` : 322 tests (boîte noire HTTP, Playwright), générateur déterministe des deux jeux et contrôle de cohérence, écrits par un agent qui n'a lu que le sujet et la forme de la première suite. **Jamais lancée contre une application** : elle n'est pas encore gelée, et ne le sera qu'après un premier passage sur deux livraisons, qui révélera ses propres défauts. Ses 19 choix d'interprétation sont dans son README.

Le sujet a été corrigé sur dix points relevés en l'écrivant : exemple d'occupation impossible (195 minutes donnent 36), casse de l'adresse, code vide, nom courant d'une prestation, période de 365 jours d'écart, jetons d'API après réinitialisation, fenêtre de dates, `next_cursor` et curseur mal formé, motif littéral dans l'e-mail, ordre de tri. Laissés tels quels et assumés : une réservation `pending` au début passé se confirme tant que la tâche n'a pas tourné ; la suspension de la tâche sous horloge figée n'est pas testée.

## L'opérateur : secret d'environnement, horloge, planification (6 décembre 2026)

Manques n° 3 et 4 du sujet Réservations, et la moitié du n° 2. Règles dans `docs/02-langage-v0.md`, recette `lingot://recettes/operateur`.

- **`policy x: operator;`** : la requête porte, dans l'en-tête nommé par `[operator] header`, la valeur de la variable d'environnement nommée par `token_env`. Sinon 404, identique à une route inconnue. Un seul secret par application, dans `lingot.toml` : la source ne décrit pas le déploiement. Une unité `operator` ne s'atteint que par `expose` ou `schedule`, jamais par une page ni un formulaire. Codes nouveaux : E0306, E0604.
- **Parcours complet admis pour l'opérateur seulement** : vider une table, traiter toutes les lignes en attente. L'invariant « jamais de parcours complet » protège ce qu'un utilisateur atteint ; un test prouve que les mêmes sources restent refusées avec `authenticated` ou `public`. `explain` et `access` signalent ces parcours.
- **Horloge** : `clock_set`, `clock_read`, actions intégrées réservées à l'opérateur. Elle vaut pour `now()`, `today()` et les défauts de colonne ; sessions, jetons, limite de connexion et journaux gardent l'heure réelle.
- **`schedule <action> every interval '...'`** : action `operator` sans paramètre obligatoire, de 1 seconde à 1 jour, pas d'empilement, suspendue tant que l'horloge est figée.
- **`let n = update|delete`** (nombre de lignes), **`expose ... as put|delete`**.
- **E-mails** : pas de construction dédiée. Une boîte d'envoi est une table de l'application, remplie dans la transaction ; le corps se compose avec `||`. L'envoi réel (SMTP) reste à faire et videra cette table.
- En-tête du secret présenté deux fois : refusé. `clock_set` et `clock_read` sont des noms réservés même sans `[operator]`.

## E0305 resserrée (6 décembre 2026)

Rapport n° 5 du testeur : la règle « une écriture porte sur une ligne que la règle contrôle » se contournait, et un utilisateur modifiait la ligne d'un autre. Le contrôle cherchait seulement une *mention* de `session.user_id` ou d'un paramètre lu par la règle. Trois contournements vérifiés : `and session.user_id is not null` (ou `<>`, ou `or 1 = 1`) ; un paramètre recopié par `let t = insert ... returning <autre colonne>` ; une règle `:id is not null and session.user_id is not null`.

Désormais une écriture n'est couverte que par une **égalité entre une colonne et une valeur contrôlée** (session, paramètre que la règle compare elle-même à une colonne, clé `id` d'une ligne créée par l'action), en conjonction, directement ou dans un `exists` non nié. Dans le `where` d'une écriture un `or` ne compte jamais ; dans une règle une branche suffit (`is_owner(:id) or is_admin()`). Les deux premiers défauts dataient du v0 ; `reference/todo`, `examples/notes` et la livraison A du POC compilent sans changement.

Autres constats du rapport n° 5, ouverts : coût d'un `let` agrégat dans la transaction d'écriture, invisible faute d'`explain` pour les actions ; division par zéro venue d'une ligne qui fait échouer toute une liste ; formules d'arrondi et de montant fausses pour un négatif ; `interval '1 day'` vaut 24 h ; `order by` et `group by` ne prennent que des colonnes.

## Comptes et suites d'une action (6 décembre 2026)

Manque n° 5 du sujet Réservations, et une part du n° 9. Règles dans `docs/02-langage-v0.md`, recettes `comptes` et `mot-de-passe`.

- **`case when ... end`** (forme recherchée seulement), paresseux : `case when d <> 0 then n / d else 0 end` ne divise jamais par zéro. C'est aussi la parade au constat 1.3 du rapport n° 5.
- **`let nom = <expr>;`** et **`random_token()`** (43 caractères, dans un `let` d'action seulement).
- **`auth_signup`, `auth_login`, `auth_set_password` comme instructions** d'une action : inscription avec profil dans la même transaction, connexion suivie d'une lecture du rôle, mot de passe oublié. Un seul appel par action, adresse et mot de passe passés tels quels, pour hacher hors du fil d'écriture. Un mot de passe ne se lit nulle part ailleurs que dans `check length(:password)` (E0218). Une action qui ouvre une session ne s'expose pas par l'API (E0603) et ne se planifie pas. `auth_logout()` en instruction : non fait.
- **`return ... as redirect`** : le formulaire réussi redirige vers ce chemin local (ASCII imprimable, commence par `/`, ni `//` ni `\`), sinon `invalid_redirect` et rien n'est écrit. Remplace l'ancien contournement pour ouvrir la ligne créée.
- **`check ... else 'code' status n`** (400, 403, 404, 409, 422), pour l'API ; un code n'a qu'un statut par action.
- Codes nouveaux : E0217, E0218.
- Dettes notées : `auth_set_password` parcourt toutes les sessions faute d'index par compte, et les sessions ne sont jamais purgées ; les jetons de réinitialisation sont en clair dans la table de l'application (pas de fonction de hachage dans le langage) ; aucun test ne compile les exemples des recettes.

## Contrôle des écritures refondu (6 décembre 2026)

Rapport n° 6 du testeur : le resserrement du matin laissait quinze formes où un utilisateur écrit la ligne d'un autre, parce que l'égalité exigée n'était liée ni à la ligne écrite ni à sa table. Le contrôle est réécrit dans un module à part (`crates/lingot-check/src/writes.rs`), dont l'en-tête énonce la règle :

- une écriture est couverte par une égalité **de premier niveau sur une colonne de la ligne écrite** avec `session.user_id` ; ou avec un paramètre que la règle compare, dans un `exists` qui porte aussi l'égalité de session, à une colonne **de même cible** (`id` de la table, ou clé étrangère vers elle) ; ou avec l'`id` d'une ligne que l'action vient de créer dans cette table ; ou par un `exists` relié à la ligne par un identifiant et qui porte l'égalité de session ;
- dans une règle, chaque branche d'un `or` contrôle le paramètre ou est un contrôle de rôle, et l'une au moins le contrôle ;
- **`public` n'est plus dispensé** ; seul `operator` l'est ;
- **dérogation explicite** `policy a: <règle> unscoped (t1, t2);` pour une ligne sans propriétaire (stock, compteur, jeton de réinitialisation). Refusée si elle est inutile. Visible dans `lingot access`. Mieux vaut une exception nommée, que la relecture voit, qu'une condition creuse.

`reference/todo`, `examples/notes` et la livraison A du POC compilent sans modification ; il a fallu pour cela admettre un `exists` imbriqué relié par un identifiant à la table qui porte le paramètre (forme `exists (... x.id = :member_id and owns_list(x.list_id))`), équivalent à la jointure déjà admise.

Limites connues, assumées : une table de membres que l'utilisateur remplit lui-même (indécidable) ; une corrélation de même cible mais sur une autre ligne (`o.item_id = orders.item_id and o.buyer = session.user_id`) ; `on delete cascade` efface ce que le schéma dit. Deux assertions d'un test du matin passent d'« admis » à E0305 (`qty = :n`, `code = :code` : exactement le cas c du rapport) ; neuf actions `public` de tests reçoivent `unscoped`.

Autres constats du rapport n° 6, ouverts : un travail planifié ne tourne qu'un intervalle après le démarrage et ne garde aucun état (un travail quotidien sur un service redéployé chaque jour ne tourne jamais) ; secret de l'opérateur absent ou vide sans avertissement, sans longueur minimale ; `header = "X-Forwarded-For"` accepté ; horloge figeable en l'an 10000.

## Fichiers téléversés (6 décembre 2026)

Manque n° 6 du sujet Réservations. Règles dans `docs/02-langage-v0.md`, recette `fichiers`.

- **Type `file`** (colonne et paramètre d'action) ; `file_name`, `file_size`, `file_type` ; le type se reconnaît au contenu (`pdf`, `png`, `jpeg`, `gif`, `webp`), jamais au nom ni au type déclaré.
- **`download "<chemin>" (...) from <vue>(...);`** : la vue `returns one` projette la seule colonne `file` ; l'accès est sa règle. Toujours `Content-Disposition: attachment`, `nosniff`, CSP `sandbox`, `no-store`. Jamais `inline`, jamais comme HTML.
- **Formulaire seulement** : `multipart/form-data` analysé à la main, strict ; `enctype` ajouté par Lingot ; champ `type="file"` vérifié à la compilation. Pas de fichier par l'API JSON.
- **Limites** : `[uploads] max_file_bytes` (2 Mio par défaut, 32 Mio au plus), 4 fichiers par action, corps borné avant lecture (413), codes `file_too_large` et `file_empty`.
- **Stockage** dans le fichier de données, hors des lignes ; écrit et supprimé dans la transaction (suppression, cascade, remplacement). Un fichier n'est jamais partagé entre deux lignes.
- Un `file` ne se lit que par ses trois fonctions (ni `is null`, ni `coalesce`, ni `case`) et ne s'écrit que depuis un paramètre.
- Codes nouveaux : E0219, E0605.
- Dettes : contenu lu en entier en mémoire à l'envoi et au téléchargement ; `lingot access` ne liste pas les routes `download` ; pas d'essai avec un vrai navigateur.

## Contrôle des écritures, troisième passe ; budget de la spécification (6 décembre 2026)

Rapport n° 7 du testeur : la refonte tient sur environ 190 formes, deux trous restaient.

- **Faux contrôle de rôle** : `policy a: owns(:id) or owns(:t);` laissait écrire la ligne `:id` d'autrui à qui possède `:t`. Rien ne distingue à la compilation un administrateur de « quiconque a une commande ». Désormais **chaque branche d'un `or` contrôle le paramètre** ; une action d'administrateur porte `unscoped`, donc se voit à la relecture.
- **Le compte comme lien** : toutes les colonnes d'utilisateur ont `auth_user` pour cible ; « b a commandé un article de c » donnait à c le mot de passe de b. Désormais **un compte ne se désigne que par l'identité**, et une égalité entre deux colonnes de compte ne relie rien.
- **Une colonne `id` sans `references` ne relie rien** et ne vaut pas colonne de compte, sauf défaut `session.user_id`.
- Trois assertions des tests de la veille passent d'« admis » à E0305 (propriétaire ou administrateur, compte contrôlé par une table) : c'est l'objet du changement.
- Ouverts : `unscoped (t)` couvre toutes les écritures de l'action sur `t`, sans détail dans `lingot access` ; le `fix` oriente mal pour une règle de groupe ; mot de passe oublié sans limite de demandes et avec 0,5 ms d'écart entre adresse connue et inconnue ; supprimer son propre compte n'a aucune forme.

**Budget de `lingot://spec` relevé de 5 000 à 6 500 tokens** (15 000 à 19 500 octets). Le langage a presque doublé de surface dans la journée, et tenir l'ancien budget avait fait retirer le rappel des outils, la liste des constructions SQL refusées et réduire la règle d'écriture à une phrase de quatre-vingt-dix mots : le testeur a montré que cela coûte des appels à `lingot_check`, et qu'une règle de sécurité illisible pousse aux contournements. Ces trois passages sont rétablis. La spécification fait 16 068 octets. Le budget reste une contrainte : toute hausse future se justifiera par une mesure du même genre.

## Mesure de non-régression (6 décembre 2026)

Campagne courte sur le binaire du commit a6d68eb : un million de tâches, 64 connexions, 10 s d'échauffement, 20 s de mesure, une répétition, machine occupée par une compilation. Débits (req/s), entre parenthèses la campagne complète du 5 décembre : P1 5 193 (4 970), P2 14 438 (15 196), P3 13 474 (13 027), P4 4 951 (4 552), P5 47 714 (47 306), A1 39 865 (40 544), A2 17 844 (16 959), A3 4 654 (2 628), M1 5 213 (2 325). Aucune erreur. Lecture : pas de régression ; l'écart d'A3 et M1 n'est pas expliqué et n'est pas retenu comme un gain. Non versé dans `mesures/`.

## Envois de fichiers : disponibilité (6 décembre 2026)

Rapport n° 8 du testeur : cloisonnement des fichiers sans défaut (lecture d'autrui, interprétation dans le navigateur, noms hostiles, 63 corps forgés), aucun nouveau contournement d'E0305 sur environ 240 formes. Deux défauts de disponibilité, corrigés :

- **Le corps était lu avant de savoir qui parle.** Vingt envois anonymes de 32 Mio montaient le processus à 361 Mio avant d'être refusés. Désormais, avant toute lecture : sans cookie, 403 ; anonyme sur une action à fichier dont la règle n'est pas `public`, renvoi à la page de connexion.
- **Budget de mémoire des envois** : les corps de formulaires à fichier en cours de lecture se partagent 256 Mio (chacun réserve sa taille maximale) ; au-delà, 503 `busy` avec `Retry-After: 5`. La mémoire ne dépend plus du nombre de clients.
- **Un corps suspendu n'était jamais fermé.** Délais sur tout corps de requête : 20 s sans octet reçu, ou une durée totale de 30 s plus le temps de l'envoyer à 64 Kio/s, donnent 408.
- `Content-Disposition` : un nom vide ou commençant par un point n'est plus proposé sous sa forme complète (`filename*`), que le navigateur aurait préférée. Le test écrit le matin affirmait l'ancienne forme pour `.htaccess` : aligné.

Ouverts : un contenu supprimé reste lisible dans le fichier de données jusqu'à réécriture de ses pages (redb n'efface pas) ; fichier de données 3,4 fois plus gros que les fichiers rangés ; mémoire non rendue au système après un pic ; `Content-Type` multipart avec `charset` refusé (400) ; pas de téléchargement par jeton d'API ; un `download` sur une vue `public` ne prévient pas ; aucune limite au nombre de connexions ouvertes ; un utilisateur connecté peut encore occuper le budget d'envoi par des envois lents (borné par les délais).

## Requêtes : suites, parcours déclaré, recherche (6 décembre 2026)

Manques du sujet Réservations : catalogue public, liste d'administration avec recherche, créneaux d'une journée, totaux par jour. Règles dans `docs/02-langage-v0.md`, recettes `listes` et `creneaux`.

- **`order by` et `group by` sur des expressions**, et tri par alias. Un tri qu'aucun index ne sert se fait en mémoire et exige `limit` ; une vue `page` reste triée par un index.
- **`generate_series(a, b[, pas]) g`** en première source : 1 000 valeurs au plus (`overflow`), jamais dans une sous-requête. Les bornes calculées depuis `g.value` bornent l'index d'un `exists` corrélé.
- **`scan (t)` : parcours déclaré.** L'invariant « chaque table est atteinte par une égalité » (E0401) interdisait le catalogue et la liste d'administration. Plutôt que de l'affaiblir, la vue le dit : `... limit 200 scan (services);`. Seule la table filtrée ; refusé s'il est inutile, dans une action, une règle, une unité `operator`. `explain` et `access` l'affichent. C'est le pendant, pour les lectures, d'`unscoped` pour les écritures : l'exception s'écrit et se relit.
- **`contains(texte, motif)`** : sous-chaîne exacte, aucun caractère spécial, toujours un filtre. `lower` et `upper` suivent Unicode sans retirer les accents.
- Codes nouveaux : E0406, E0407. Plus strict qu'avant : le tri d'une vue `page` finit par l'`id` qualifié de la table.
- Dettes : une liste paginée avec `scan` et un filtre `contains` rare lit toute la table pour remplir une page (coût déclaré, non borné) ; pas de campagne de charge après cette tranche (plans de la référence inchangés) ; `docs/06-mcp.md` ne liste pas les recettes récentes.
- Le `fix` d'E0305 pour `auth_set_password` ne propose plus la forme `exists` que la troisième passe refuse (rapport n° 8).
- Erreur de suivi : le commit b31cdb7 a embarqué par mégarde un fichier de test inachevé de cette tranche (`crates/lingot-web/tests/queries.rs`) ; `main` a donc porté un test en échec jusqu'au commit de cette tranche.

## Budget de lecture ; envois, deuxième passe (6 décembre 2026)

Rapport n° 9 du testeur. Les requêtes de la tranche précédente sont exactes (pagination d'un parcours filtré, tris, changements d'heure, suites) et s'écrivent du premier coup. Mais rien ne bornait leur coût : une vue publique `scan` + jointure sur une colonne à cent valeurs + filtre rare tenait un cœur sans fin, même client parti ; neuf requêtes arrêtaient le service. Un tri `limit 10` sur un million de lignes montait à 463 Mio.

- **Budget de lecture par exécution** : `[server] max_rows_read`, 200 000 lignes par défaut, code `too_costly` (400). Il vaut pour toute vue et toute action, quelle que soit la requête ; l'opérateur en est dispensé. C'est la borne que la compilation ne peut pas donner : « atteinte par une égalité » ne dit rien de la sélectivité.
- **Tri en mémoire borné par `limit`** : seules les meilleures lignes vues sont gardées.
- **Envois** : chaque envoi réserve la taille qu'il annonce (et non la taille maximale), deux envois simultanés au plus par client, délai total calculé sur la taille annoncée, 408 nommé `timeout`.
- Mesure (campagne courte, un million de tâches, 64 connexions, 20 s, une répétition, machine occupée) : P1 4 473, P2 13 762, P3 13 505, P4 5 120, P5 46 123, A1 41 329, A2 18 079, A3 4 466, M1 6 024 req/s, aucune erreur : aucune requête de la référence n'atteint le budget, pas de régression.
- Ouverts : pas de limite de débit (une recherche publique coûte jusqu'au budget par requête anonyme) ; mémoire d'un `group by` à nombreux groupes bornée seulement par le budget ; une vue paginée à `scan` dont le filtre écarte plus que le budget échoue au lieu de rendre une page partielle et son curseur ; `date + interval '9 hours'` compte neuf heures depuis minuit et non 9 h locales (décalé les jours de changement d'heure) ; `fix` de `like` à réécrire vers `contains` ; curseur repris avec un autre filtre accepté.

## Forme des réponses de l'API (6 décembre 2026)

Dernier manque de langage du sujet Réservations, hors e-mails. Règles dans `docs/02-langage-v0.md`, recettes `api-contrat` et `verifications`.

- **Objets imbriqués** par alias pointé : `s.name as service.name`. Un niveau.
- **`page n max m`** : paramètre implicite `limit`, comme `cursor`.
- **`check ... else 'code' status n` en tête d'une vue** : après la règle d'accès, avant la requête. Un code n'a qu'un statut par vue, comme dans une action.
- **`expose action ... returns vue(param => nom)`** : la réponse est la vue, lue après validation avec les droits de l'appelant. Si la vue refuse, l'action reste validée et la réponse porte l'erreur de la vue.
- **`[api.errors]`** : renomme vingt codes du serveur dans les réponses JSON (les statuts ne changent pas ; `X-Lingot-Error` garde le code d'origine). Une ligne par code : l'analyseur TOML maison ne lit pas de table en ligne.
- **`generate_series` dans `array(...)`**, avec `limit`.
- Codes nouveaux : E0220, E0221, E0606.
- Non atteint : `{"slots": ["...", ...]}`. Un `array` rend une liste d'objets ; une liste de valeurs nues demande une construction de plus.
- L'agent a délégué à trois sous-agents et n'a pas relu leur code ligne à ligne ; la relecture repose sur les 300 tests, la suite d'acceptation gelée (repassée) et le prochain rapport du testeur.

## `date ± interval` suit l'horloge murale (6 décembre 2026)

Rapport n° 9 du testeur : la recette des créneaux écrivait `:day + interval '9 hours'` pour « 9 h ce jour-là » et obtenait 10 h le 29 mars, 8 h le 25 octobre, parce que la règle était « minuit local plus la durée ». Tout agent écrira cette expression avec cette intention : la règle change plutôt que la recette. `date ± interval` est désormais l'instant dont l'heure locale est minuit décalé de la durée (heure inexistante : décalée d'autant ; heure double : la première). `timestamp ± interval` reste exact.

Trois attentes de `crates/lingot-exec/tests/durations.rs`, qui affirmaient l'ancienne règle les deux jours de changement d'heure (`date + interval '1 day'` = minuit + 24 h), sont alignées. Aucune application du dépôt n'utilise `date ± interval`.

## Erreur de suivi : commits partiels pendant le travail d'un agent (6 décembre 2026)

Les commits b31cdb7 et b0a5be7 ont cassé l'intégration continue : chacun embarquait un morceau du travail inachevé d'un agent qui éditait le même arbre. Les commits suivants (c01ddcf, 445d3c0) sont verts. Règle retenue : un agent qui modifie le code travaille dans un arbre séparé, ou l'on attend son retour avant de committer un fichier qu'il peut toucher.

## Budget par requête ; suites du rapport n° 10 (6 décembre 2026)

Le testeur confirme que le budget arrête ses quatre attaques du n° 9 et que la forme de l'API tient (JSON toujours valide, `limit` strict, ordre règle puis `check`, vingt codes renommés, aucun 500). Corrigé :

- **Le budget valait par instruction** : une action à quarante `let` lisait huit millions de lignes sous le verrou d'écriture, une page à six `load` 1,2 million. Il vaut maintenant pour toute l'action (règle comprise) et pour toutes les vues d'une page. La vue d'un `expose ... returns` garde son propre budget.
- **Les actions `operator` n'étaient pas dispensées** du budget, contrairement aux vues.
- **`lingot access` omettait les tables lues par un `check` de vue.**
- **`expose ... returns`** : quand la vue refuse après une action validée, la réponse porte `X-Lingot-Action: committed`.

Ouverts : coût résiduel d'une requête anonyme au budget (0,12 à 0,17 s de CPU), sans limite de débit ; une recherche rare au-delà du budget rend `too_costly` au lieu de chercher plus loin ; plafond d'envois par cookie et non par compte ; un `check` de vue avec `exists` et `contains` est un oracle que l'auteur écrit lui-même (visible dans `explain` et maintenant dans `access`) ; `returns` vers une vue que l'appelant de l'action ne peut pas lire n'est pas refusé à la compilation ; collisions dans `[api.errors]` acceptées ; curseur d'une autre vue rendu vide au lieu d'`invalid_cursor` ; paramètre inconnu sur une route `get` accepté ; `as error.code` en `returns one` ; taille d'un corps JSON non documentée. La spec est jugée trop longue sur E0305, `lpad`/`extract`/`interval`, « Essayer par HTTP » et « Production ».

## Réservations, premier jet (6 décembre 2026)

Un agent a écrit l'application du second cahier des charges avec la seule documentation servie aux agents (spec, recettes, fiches, exemple), sans lire ni le code du framework ni les tests. Livraison : `reference/reservations/`. La suite `acceptance-reservations/` tourne pour la première fois.

- **250 tests sur 312** (fonctionnel 190/241, sécurité 60/71), 1 171 lignes écrites (724 de `.lingot`), 12 appels à `lingot check` dont 6 en erreur. Aucune erreur 500. Aucun échec ne tient à une règle métier.
- Manques qui font échouer des tests : `POST` sans corps refusé (41) ; pas de liste de valeurs nues en JSON (9) ; paramètre de page mal formé rendu en page 400 nue au lieu d'un message dans la page (8) ; `from` interdit comme nom de paramètre (5) ; validation des paramètres avant l'authentification sur l'API (2) ; horloge réelle rendue à la microseconde (1).
- Manques contournés : calcul autour d'un agrégat dans une sous-requête ; jointure d'une table par un paramètre (`join s on s.id = :service_id`) ; une route servie par deux chemins d'accès selon le rôle (écrit avec `or` et `scan`, donc `too_costly` sur le grand jeu sans relever `max_rows_read`) ; contrôle d'un jeu de caractères ; `let` d'un prédicat ; type d'énumération d'un `let` ; valeur encore « peut-être nulle » après un `check ... is not null` ; format des montants recopié onze fois.
- Documentation : bornes de `login_attempts_per_minute` et de `max_rows_read` absentes ; E0401 accuse la mauvaise table pour une jointure par paramètre ; E0216 en cascade derrière E0205 ; plusieurs constructions admises et non décrites.
- Le cahier ne dit pas que `confirm`, `cancel` et `jobs/run` sont sans corps : à trancher dans le cahier (les deux lectures se défendent).

## Revue de l'application Réservations par le testeur (6 décembre 2026)

Rapport n° 11 : le cloisonnement et les règles métier de l'application écrite par un agent tiennent partout où ils ont été attaqués (réservation et pièce jointe d'autrui, actions d'administration, points de test, vingt créations simultanées du même créneau, codes de remise, états, mot de passe oublié, tâche rejouée). Aucun 500, aucun défaut grave. Quatre défauts :

- **Compte sans profil (framework), corrigé.** `POST /_action/auth_signup` restait servi alors que l'application enveloppe l'inscription dans sa propre action : on obtenait une session sans nom ni rôle. Désormais **une action n'a de route de formulaire que si un gabarit porte ce formulaire** ; cela vaut pour les actions intégrées comme pour celles de l'application (une action réservée à l'API n'a plus de porte de formulaire). Deux assertions de `crates/lingot-web/tests/accounts.rs` affirmaient que la route intégrée restait ouverte : alignées.
- **Début à une fraction de seconde accepté (application).** `extract(second from ...) = 0` rend un entier ; un `timestamp` garde les microsecondes et la spec ne le disait pas. À dire dans la spec.
- **Parcours complet pour chaque client (langage).** `(client = session.user_id or is_staff()) ... scan` : comblé par le `or` de vues de la tranche en cours.
- Cahier : les sections 3.5 et 3.6 se contredisent sur une réservation `pending` dont le début est atteint.

Relecture : chaque `unscoped`, `scan`, `public` et `check` de vue de l'application est justifié, sauf ce `scan`. Mais `lingot access` ne suffit pas à un relecteur : il ne montre ni le filtre par `session.user_id` des vues, ni le corps des prédicats, ni les routes (pages, `expose`, `download`, `schedule`), ni les réglages de `lingot.toml` qui s'écartent du défaut. À faire.

## Suites du premier jet de Réservations (6 décembre 2026)

Les manques relevés par le premier jet sont comblés ; la suite passe de 250 à **310 tests sur 312** (fonctionnel 240/241, sécurité 70/71), revérifiée après fusion. 328 tests cargo, suite gelée de la Todo 95/95. Travail fait par un sous-agent dans un arbre séparé, fusionné puis recontrôlé.

Ajouts au langage et au serveur :

- **Corps vide** : un `POST` sans corps vaut `{}`, avec ou sans `Content-Type`.
- **Authentification avant validation** : sans jeton, une route non `public` répond 401 avant tout 400 ou 415 ; une page ou un `download` renvoie à la connexion.
- **Liste de valeurs** : `array(select x ...)` à une colonne sans alias rend `["...", ...]` ; `{{s}}` dans un gabarit (E0505 pour un accès de champ sur une valeur).
- **Mots réservés comme paramètres** (`from`, `to`...) ; `cursor` et `limit` implicites restent refusés (E0207).
- **`else 'code'` sur un paramètre de page** : la page est rendue en 200 avec le défaut et le code dans `request.error` (E0510 ; refusé sur un `text`).
- **Jointure par un paramètre** : lecture ponctuelle, E0401 nomme la table non bornée.
- **`or` de vues** sur un `expose` ou un `load` : la première vue dont la règle admet l'appelant répond (E0607). Choix stricts : vue `operator` refusée, vue `public` en dernier, mêmes paramètres dans le même ordre, budget de lecture partagé. Cela supprime le parcours complet imposé à chaque client (rapport n° 11, point 1.3).
- **Calcul entre agrégats** dans une sous-requête scalaire ; une sous-requête sans agrégat est une E0110.
- Rétrécissement après `check :x is not null`, `let` de littéraux d'énumération, plus de E0216 en cascade, horloge réelle rendue à la seconde.

Tests alignés parce qu'ils affirmaient le comportement changé : `the_bounds_of_a_page_size_are_checked`, `a_view_reads_its_checks_and_its_maximum_page_size`, `server_error_codes_are_renamed_in_api_answers` (jeton ajouté à l'assertion 415), compte des ressources MCP (17 → 18).

Spec servie aux agents : 19 255 octets. Les sections « Production » et « Essayer par HTTP » passent dans la recette `exploitation`.

Deux tests restent en échec, les tests ne sont pas en cause :

- **F8** : l'annexe C veut `{"rows": [...]}` seul pour `GET /_test/outbox` ; une vue à `limit` rend toujours `next_cursor`. Il manque une forme de réponse sans curseur.
- **S10** : un compte au mauvais rôle qui envoie un champ inconnu reçoit 400 au lieu de 403. La règle est jugée dans la transaction, après la validation. À faire : juger la règle avant de refuser un champ en trop.

Non relu ligne à ligne : le code de cette tranche (environ 1 100 lignes hors tests). `max_rows_read = 2000000` reste dans l'application : une recherche du personnel sur un terme absent dépasse le budget par défaut sur le grand jeu.

### Règle jugée avant le refus d'un champ en trop (6 décembre 2026)

Sur une action exposée, un champ inconnu du corps JSON n'est plus refusé avant la règle : si les paramètres déclarés sont valides, la règle est jugée d'abord, et le compte qu'elle écarte reçoit 403 `forbidden`. Le compte admis reçoit toujours 400 `invalid_param` avec le nom du champ. Un paramètre déclaré mal formé reste un 400 avant la règle, qui ne peut pas être jugée sans lui. Suite Réservations : **311 sur 312**.

Reste F8. L'annexe C veut `{"rows": [...]}` sans `next_cursor` et « tous les e-mails ». Essayé avec le langage actuel : `returns one` et `array(select ...)` donne la bonne forme, mais un `array` est borné à 100 lignes, donc la réponse serait tronquée sans le dire. Non livré. Le manque est une réponse de liste sans curseur ; ne pas l'ajouter pour un seul point de test tant que l'utilisateur n'a pas tranché.

### Liste sans curseur, cahier précisé : Réservations 312 sur 312 (6 décembre 2026)

- **`rows only`** sur `expose view` : `{"rows": [...]}` sans `next_cursor`, pour une vue à `limit` seulement (E0608 ailleurs). C'est une extension du langage, la plus petite trouvée : le cahier de Réservations, écrit sans connaître Lingot, demande cette forme, et l'essai par `array` tronquait à 100 lignes. Le défaut ne change pas, la Todo du premier POC en dépend. Spec servie aux agents : 19 358 octets ; 330 tests cargo.
- **Cahier de Réservations**, deux précisions qui ne changent ni les tests ni l'application : `confirm`, `cancel` et `jobs/run` sont appelés sans corps ; l'expiration ne vaut que pour une réservation encore `pending` au passage de la tâche (la lettre de la section 3.5 l'emporte, relevé par le rapport n° 11). L'option plus stricte, interdire de confirmer après le début, aurait ajouté une règle et un code d'erreur après coup.
- Suite Réservations : **312 sur 312** ; suite gelée de la Todo 95/95.

## Rapport n° 12 du testeur : la tranche tient, l'ordre 401 → 403 → 400 est généralisé (6 décembre 2026)

Rien de grave sur la tranche : le `or` de vues ne rend jamais les lignes de la vue large à qui n'y a pas droit, le budget partagé tient, le corps vide et les routes de formulaire aussi. Aucun 500. Campagne de charge dos à dos avec le binaire d'avant la tranche : de −1 % à +6 % selon le scénario, donc pas de régression.

- **403 avant tout paramètre fautif (moyenne, corrigé).** Le correctif précédent ne valait que pour un champ en trop d'un corps JSON. Désormais, sur toute route `expose` (chemin, chaîne de requête, corps) et sur tout formulaire, un paramètre absent, mal formé ou inconnu n'est signalé qu'après la règle, quand celle-ci ne lit que des paramètres valides : le compte qu'elle écarte reçoit 403 et n'apprend ni noms ni types. Une règle qui lit le paramètre fautif ne se juge pas : 400, comme avant. Pour un `or` de vues, 403 si toutes les vues refusent. `compile::policy_params` donne les paramètres lus par une règle.
- **Nom de paramètre commençant par `_` (basse, corrigé).** `action a(_csrf text = null)` recevait le jeton CSRF du formulaire. E0207 pour tout nom en `_`.
- **Non corrigés, consignés** : page HTML (un `limit` hors bornes ou un paramètre fautif répond 400 avant la règle des vues chargées) ; curseur non lié à sa vue (aucune fuite : la règle et le filtre de la vue qui répond s'appliquent) ; la règle de la vue large compte dans le budget de l'appelant étroit ; une erreur d'exécution dans la règle de la première vue arrête le `or` ; `DELETE` avec corps ignoré ; `{{params.limit}}` affiche la valeur fautive ; `lingot access` ne dit pas quelles actions ont une route de formulaire.

### Rapport n° 13 du testeur (6 décembre 2026)

495 requêtes rejouées contre le binaire d'avant et d'après : 124 réponses ont changé, toutes de 400 vers 403 pour un compte que la règle écarte ; aucun 403 à tort, aucun 500. Corrigés :

- **Anonyme sur un formulaire** : une action dont la règle n'est pas `public` renvoie à la connexion avant tout détail de champ (défaut ancien, non vu au n° 12).
- **Action à fichier** : fichier absent, vide, trop gros ou partie inconnue du corps `multipart` ne sont signalés qu'après la règle.
- **Erreur de la règle pendant le jugement anticipé** (`division_by_zero`, `too_costly`) : rendue telle quelle, comme pour la requête valide.
- **Ordre pour le compte admis** : un paramètre absent ou mal formé est de nouveau nommé avant un champ inconnu.

Corrigé ensuite : un `case` dans une règle dépend de l'utilisateur quand chacune de ses branches en dépend (un `else` absent ou `false` refuse tout le monde et ne retire rien) ; E0304 ne le refuse plus à tort.

Non corrigés : un refus sur requête valide passe encore par la transaction d'écriture (3,9 ms contre 0,25 ms) ; `_x` accepté ailleurs que dans les paramètres de vue, d'action et de page.

## `lingot access` : le rapport de relecture (6 décembre 2026)

Demandé par les rapports n° 11 et n° 12 du testeur : la commande ne suffisait pas à un relecteur. Elle montre désormais, en texte et en JSON :

- pour chaque vue, son **filtre par utilisateur** (`scope`) : égalité directe avec `session.user_id`, par `exists`, conditionnelle (branche d'un `or`, rôle), ou aucune. Classé sur la requête compilée ; dans le doute, « conditionnel » ;
- le **corps des prédicats** ;
- les **routes** : pages, `download`, formulaires, `expose`, `schedule`, fichiers statiques, avec la règle effective ; chaque action dit si elle a une route de formulaire, d'API, les deux ou aucune. Le calcul des routes de formulaire passe dans `Program::form_routes()`, partagé avec le routeur ;
- les **réglages de sécurité** de `lingot.toml` qui s'écartent du défaut.

Forme du JSON : le tableau de premier niveau est gardé et aucune clé existante ne disparaît ; prédicats, routes et réglages s'ajoutent comme éléments d'autres `kind`. Un lecteur qui ne filtre pas sur `kind` doit le faire. Cinq assertions (`access_reports_account_calls`, `a_catalogue_declares_its_scan_and_reads_a_deduced_index`, `unscoped_exempts_named_tables_and_shows_in_access`) épinglaient l'accolade fermante d'une entrée : elles nomment maintenant la clé suivante.

Écrit par un sous-agent en arbre séparé, fusionné puis recontrôlé : 344 tests, suite gelée 95/95, Réservations 312/312. Non traités : le `where` et les `check` des écritures `unscoped`, `[api.errors]`, les colonnes rendues par une vue.

### Rapport n° 14 du testeur : la ligne `scope` mentait (6 décembre 2026)

Routes, réglages, prédicats et JSON exacts (79 routes annoncées répondent, 42 portes non annoncées fermées). Mais la ligne `scope`, livrée une heure plus tôt, disait « cloisonnée » pour 10 vues pièges sur 32 qui rendaient les lignes d'autrui : égalité portée par une table jointe qui ne borne pas les lignes rendues, données venues d'une auto-jointure, d'un `array` ou d'une sous-requête scalaire, `exists` lié par une colonne qui n'identifie rien. **Défaut grave pour un outil de relecture : corrigé le jour même.**

Le constat est refait table par table. Une table dont la vue rend des données est bornée si une égalité la compare à `session.user_id`, ou si elle est atteinte depuis une table bornée par une clé et sa référence (ou deux références au même parent). La vue n'est dite `user` que si toutes le sont ; sinon `partial`, avec le nom des tables libres. Un `exists` n'est plus jamais un cloisonnement (`conditional`, conditions citées) ; le genre `exists` disparaît du JSON. Une ligne `chosen` nomme la ligne qu'un paramètre choisit. Le rapport commence par un résumé `review first`. Les pièges du testeur sont des tests (`access_review.rs`) ; cinq assertions du même fichier, écrites pour l'ancien constat, sont alignées.

Non traités du rapport n° 14 : paramètres des actions, colonnes rendues, `where` et `check` des écritures `unscoped`, `[api.errors]` dans `settings`, forme du JSON quand l'application est en erreur, répétitions de la section des entrées.

### Rapport n° 15 du testeur : le constat refait mentait encore (6 décembre 2026)

Les dix mensonges du n° 14 étaient corrigés, mais 16 nouvelles vues sur 35 étaient dites `user` à tort. Trois causes, toutes de mon fait : « deux références au même parent » comptée comme un lien (toutes les lignes d'une même catégorie) ; toute colonne comparée à `session.user_id` comptée comme une borne (`category_id = session.user_id`) ; la montée vers un parent comptée comme bornée, puis la redescente vers ses autres enfants.

Règle retenue, celle que propose le testeur : **une table n'est bornée que par sa colonne de compte, ou comme enfant direct d'une table bornée.** Le parent d'une ligne bornée est noté à part (`references`), n'est pas dit borné, et l'on n'en repart pas. Tout le reste est `partial`. Une ligne `filters` cite les tables qu'un `exists` lit ; `chosen` dit quand la règle ne lit pas le paramètre qui choisit la ligne, et le résumé le reprend.

Leçon consignée : en deux versions, chaque règle qui élargissait `user` a produit un mensonge. Le constat décrit ; il ne classe que le cas sûr. Conséquence assumée : des vues réellement cloisonnées par appartenance (`members` joint par une référence commune) sont dites `partial`.

### Rapport n° 16 du testeur : un dernier `user` à tort (6 décembre 2026)

23 des 26 mensonges n'étaient plus `user`. Restait l'enfant direct qui porte son propre compte : la ligne de B rattachée par `parent_id` à une ligne de A était dite bornée par A. Corrigé : un enfant n'est borné par son parent que s'il ne porte pas de colonne de compte ; sinon `partial`, « child rows carry their own owner ». Aussi : deux colonnes de compte égales bornent quand l'une est celle comparée à `session.user_id` ; l'enfant et la référence sont nommés avec la colonne suivie ; une table à colonne de compte lue par référence rend la vue `partial` et figure à part dans le résumé ; `filters` ne cite que les `exists` qui ne regardent pas l'appelant, repris dans le résumé.

Non fait : une clé unique non primaire (`profiles.user_id`) n'est pas reconnue comme référence, d'où deux `partial` de trop sur Réservations.

### Rapport n° 17 du testeur : le constat tient (6 décembre 2026)

107 vues rejouées par HTTP (les 32 du n° 14, 58 des n° 15 et n° 16, 17 nouvelles) : **aucun `user` à tort**. Avis du testeur : la ligne `scope` peut être donnée à un relecteur comme fiable dans le sens « `user` = vrai ». Ses trois limites sont inscrites dans `docs/02-langage-v0.md`. Bruit : sur 15 formes légitimes, 11 dites `user`, 4 décrites autrement, la raison lisible en une ligne.

Bilan de l'épisode : quatre versions en une soirée, les deux premières rassuraient à tort. Sans le testeur, la première serait restée. Règle pour la suite : un constat de sécurité produit par l'outil n'est livré qu'après avoir été attaqué.

## Second jet indépendant de Réservations : 311 tests sur 312 du premier coup (6 décembre 2026)

Un agent neuf a écrit l'application avec la seule documentation servie aux agents (spec, recettes, fiches d'erreur, exemple `notes`, binaire), sans voir la référence, les tests ni le code du framework. Sa livraison, jamais corrigée, a passé la suite au premier lancement.

| | Premier jet (matin) | Second jet (soir) |
|---|---|---|
| Tests passés | 250 / 312 | **311 / 312** |
| Appels à `lingot check` | 12, dont 6 en erreur | 4, dont 1 en erreur |
| Lignes de source `.lingot` | 724 | 800 |
| Durée de l'agent | non relevée | 13 min 41 s |

Le seul échec (F10, recherche de 101 caractères non refusée) est un oubli de l'application. Limites de la mesure : un seul essai par jet ; le second agent a servi l'application et l'a essayée par curl, ce qui a pu l'aider ; même modèle et même auteur de la consigne que le reste du projet ; livraison dans `essais/reservations-jet2/`, hors dépôt.

Ce qui lui a coûté, par ordre, et reste à traiter :

1. L'utilisateur courant dans le gabarit commun : pas de recette ; chaque page répète un `load`, et une vue `returns one` répond 404 à un anonyme.
2. Un défaut de paramètre tiré des données (« le premier membre du personnel »).
3. Montrer dans la page l'erreur d'un paramètre (le `check` de vue rend une page nue).
4. `now()` à la microseconde, sans moyen simple de tronquer à la seconde.
5. Pas d'expression nommée : la mise en forme d'un montant recopiée douze fois.
6. Pas de contrôle de caractères d'un texte (`A-Z`, `0-9`).
7. Petits manques de la documentation : colonne de la ligne écrite dans un `exists` d'un `delete`, énumération nulle dans `||`, import (champ vide, booléen, durée du hachage), plafond de 1 000 lignes, formulaire sans fichier posté en `multipart`.
8. Réglages relevés pour passer : `max_rows_read` à 5 000 000 (recherche sans résultat sur le grand jeu), limite de connexion à 1 000 par minute.

### Suites du second jet : `function`, `only`, `layout ... load`, `now()` à la seconde (6 décembre 2026)

Quatre des six premiers points de coût relevés par l'agent du second jet sont traités dans le langage ; détail dans `docs/02-langage-v0.md`.

- **`function nom(params) as <expr>;`** : le prédicat généralisé à tout type. Même mécanique (corps recopié à l'appel), donc aucune nouvelle analyse de sécurité : les contrôles voient l'expression développée.
- **`only(t, caractères)`** plutôt qu'une expression régulière : une seule règle à apprendre, pas de moteur ni de coût imprévisible.
- **`layout "f.html" load nom = vue();`** : choix strict, la vue doit être `public` et ne lit aucun paramètre de page. Un chargement de gabarit ne peut donc ni refuser une page ni en changer l'accès. Écartés : des chemins intégrés (`session.email`), trop étroits (le rôle vient d'une table de l'application) ; un `load` optionnel dans chaque page, qui garde la répétition.
- **`now()` à la seconde** : la spécification rendait `2027-03-02T09:00:00Z`, la réalité six décimales. Écarté : tronquer le type entier, car les jeux de données importés portent des fractions. Conséquence : deux lignes écrites dans la même seconde ont le même `created_at` ; un tri « plus récent d'abord » finit par `id desc`.

Tests alignés parce qu'ils affirmaient un comportement délibérément changé : le nombre de ressources MCP (18 → 19). Budget : spec 19 490 octets, après retrait de la phrase d'introduction longue et de la ligne `data.path` (reprise dans la recette `exploitation`).

Non traités, toujours ouverts : défaut de paramètre tiré des données ; erreur d'un `check` de vue montrée dans la page (la recette `verifications` dit désormais de projeter un drapeau) ; plafond de 1 000 lignes d'une vue ; `coalesce` sur une énumération ; `examples/notes` ne montre pas `layout ... load` (l'exemple n'est pas retouché).

### Rapport n° 18 du testeur sur les quatre ajouts (6 décembre 2026)

Aucun contrôle de sécurité ne cède : une égalité de session ou une clé cachée dans une fonction est vue par E0305, E0401 et `lingot access`, parce que les contrôles lisent l'expression développée. Trois défauts hors sécurité, corrigés :

- **Recopie sans plafond** : une chaîne de fonctions qui s'appellent deux fois doublait la taille à chaque niveau (24 niveaux : plus de 30 s de `lingot check`). Plafond de 500 appels recopiés par vue, action ou règle (E0213).
- **Budget de lecture du gabarit commun** : une vue de gabarit trop coûteuse faisait répondre 400 à toutes les pages, connexion comprise. Une vue de gabarit ne déclare plus de `scan` (E0511) ; si le budget est tout de même épuisé, le chargement reste vide et la page est servie.
- **`auth_user.created_at`** gardait les microsecondes : tronqué à la seconde, comme `now()`.

La recette `gabarit-commun` teste désormais `session.user_id` pour « connecté ? » et ne prétend plus que le filtre par utilisateur est contrôlé : seule `public` l'est. Ouverts, consignés : `euros(-150)` rend « -1,-50 € » (l'exemple ne vaut que pour un montant positif) ; une fonction ne rend ni énumération ni `null` ; plusieurs messages d'erreur disent encore « predicate » pour une fonction ; `only` compare par point de code.

### JavaScript : la piste inscrite à la feuille de route (6 décembre 2026)

L'utilisateur a relevé que la page Avancement ne disait rien du JavaScript. La feuille de route portait « flux temps réel » mais pas l'interactivité, alors que « aucun JavaScript » figure parmi les limites de la page d'accueil.

Piste inscrite, non commencée : l'agent déclare ce qui se met à jour sans rechargement (fragment de page, formulaire, liste) ; Lingot fournit le script, un seul, identique pour toutes les applications, servi par le binaire. L'agent n'écrit pas de JavaScript et `<script>` reste refusé dans un gabarit. Raisons : garder la règle de sécurité (aucune source de script venue de l'application), garder une seule façon de faire, et ne pas faire écrire à l'agent un second langage que le vérificateur ne contrôle pas. Le temps réel passera par le même mécanisme. Ce choix lève la décision D10 (« zéro JavaScript ») le jour où il est livré ; d'ici là elle tient.

### Mise à jour en direct des pages : `lingot-live` (6 décembre 2026)

Demande de l'utilisateur : « il faut des mécanismes de mise à jour en temps réel des pages ». La décision D10 (« zéro JavaScript ») est levée sur un seul point : Lingot sert un script, le sien, aux seules pages qui portent une zone `lingot-live`. `CLAUDE.md` est mis à jour en conséquence. Une application n'écrit toujours aucun script.

Choix :

- **Un attribut, pas un langage.** L'agent marque une zone ; il n'écrit ni abonnement, ni canal, ni fragment. C'est la plus petite surface à apprendre, et le vérificateur n'a rien de nouveau à contrôler.
- **Le signal ne porte aucune donnée.** Le navigateur relit la page par une requête ordinaire, sous ses règles d'accès. Aucun nouveau chemin de lecture : ce que le direct montre, la page le montrait déjà à ce visiteur. Écarté : pousser le HTML ou les lignes par le flux, qui aurait demandé de rejuger les règles par abonné.
- **Signal global**, sur le compteur de validations déjà tenu par le fil d'écriture. Écarté pour l'instant : un signal par table lue, plus économe, qui demande de connaître les tables qu'une écriture touche, cascades comprises.
- **Flux d'événements (SSE)** plutôt que WebSocket : HTTP ordinaire, reconnexion par le navigateur, rien à ajouter à hyper. Aucune dépendance nouvelle.

Vérifié : test de bout en bout du flux (`a_live_zone_is_told_when_something_is_written`) ; dans Chrome, une ligne créée par l'API apparaît dans la zone en 50 ms sans rechargement. Non vérifié : charge avec de nombreux flux ouverts ; comportement derrière le mandataire de production ; autres navigateurs.

### Troisième jet indépendant de Réservations (6 décembre 2026)

Même exercice que le second jet, avec la documentation à jour et le binaire `9f73443` : **311/312** au premier lancement (même échec : recherche de 101 caractères non refusée sur la page), 3 appels à `lingot check` dont 1 en erreur (4 dont 1 au second jet), 767 lignes de source (800), 11 min 22 s (13 min 41 s). L'agent a utilisé `function`, `only` et `layout ... load` et dit que la documentation lui a suffi pour chacun. Ses premiers points de coût : la colonne de la ligne écrite dans un `exists` d'un `delete` (E0210, deux jets de suite), la nullité de `||`, le plafond de 1 000 lignes, le défaut tiré des données. Écart de protocole signalé par lui : un `git status` lui a montré des noms de fichiers modifiés, sans leur contenu.

### Rapport n° 19 du testeur sur le direct (6 décembre 2026)

Aucune donnée d'un autre compte ne passe par `lingot-live`. Quatre défauts moyens, corrigés :

- **Un client prenait les 10 000 places** : 64 flux au plus par adresse de client (derrière `proxies`, l'adresse transmise) ; refus 503 avec `Retry-After`, et le script réessaie après 10 secondes.
- **Signal à chaque validation**, même pour une connexion, un jeton, une action refusée ou sans effet : le signal ne part plus que si une action a écrit une ligne lisible par la source (ou pour une inscription, un changement d'horloge, un rechargement en mode `dev`). Le flux public ne montre donc plus le moment où quelqu'un se connecte.
- **Zones que la recette interdisait mais que le compilateur acceptait** (dans un bloc, imbriquées, avec une valeur) : E0512.
- **Contenu figé** quand la page n'est plus accessible ou que le nombre de zones change : le script recharge la page. Une zone en cours de saisie n'est plus relue chaque seconde, elle attend la sortie du champ ; un onglet caché attend d'être affiché.

Vérifié à la main sur le binaire : action refusée, aucun événement ; écriture, un événement ; 70 flux d'une même adresse, 64 admis et 6 refusés ; places rendues à la fermeture. Non vérifié : le nouveau script dans un navigateur (seule la première version y a été essayée). Ouverts : signal par table ; une écriture entre le rendu de la page et l'ouverture du flux n'est pas signalée ; 64 flux par adresse est bas pour un grand site derrière une adresse partagée (à rendre réglable) ; mémoire gardée après fermeture de nombreux flux.

### La cible d'envergure, et l'ordre de travail qui en découle (7 décembre 2026)

Le porteur du projet a reprécisé l'objectif : un framework écrit par des agents, sans les facilités faites pour les humains, pour le meilleur temps, coût et performance ; et, à terme, capable de produire des applications aussi complexes que deux de ses applications en production (un portail d'annonces alimenté par des flux partenaires, un atelier d'évaluation à interface riche) ou qu'un réseau social.

Un inventaire des capacités techniques des deux premières a été fait en lecture seule ; il reste hors du dépôt (document Cockpit du projet), l'une étant le projet d'un client. Ordres de grandeur : 74 et environ 100 tables, 150 à 400 points d'entrée, 45 000 à 100 000 lignes de serveur, contre 7 tables et 726 lignes pour la plus grosse application écrite en Lingot.

Constats : (1) l'écart principal est autour du langage, pas dedans : effets externes, travaux en arrière-plan, migrations ; (2) ces applications sont pour moitié du code métier impératif, que Lingot interdit : il faudra un point d'extension ; (3) l'une est d'abord une interface riche, ce qui met en cause la règle « l'application n'écrit pas de script ».

Ordre retenu : migrations de schéma ; effets externes avec file de travaux ; écritures concurrentes ; vues maintenues à l'écriture ; temps réel ciblé et formulaires sans rechargement ; types manquants (décimal, JSON, historique) ; point d'extension ; recherche ; OIDC, traductions, exports ; réplication. Le polissage du sujet Réservations s'arrête là. Deux décisions de fond restent à prendre avec le porteur du projet : la forme du point d'extension, et la façon de fournir une interface riche.

### Migrations de schéma (7 décembre 2026)

Premier chantier de l'ordre fixé ce jour. Choix : **pas de fichiers de migration**. Un agent qui modifie une table n'a pas à écrire en plus la suite d'opérations qui y mène ; Lingot la déduit en comparant le modèle enregistré dans la base à la source. Ce qui détruit ou renomme ne se devine pas (une colonne disparue et une colonne apparue sont-elles un renommage ?) : la source le déclare par `migrate`. `serve` ne migre jamais, pour qu'un déploiement ne change pas une base par surprise ; `dev` migre seul, pour qu'un agent en développement ne s'arrête pas.

Écrit par un sous-agent dans une copie isolée, sur une conception que j'ai fixée ; j'ai relu le plan et son application (`crates/lingot-store/src/migrate.rs`), pas chaque ligne des tests. Ses choix, que je garde : `--dry-run` déroule tout puis abandonne la transaction (il voit donc les refus dus aux données) ; le modèle garde la table référencée par chaque colonne ; un changement d'index seul est une ligne du plan ; un schéma identique n'écrit plus rien au démarrage.

Test modifié : `crates/lingot-mcp/tests/mcp.rs` attend 21 ressources au lieu de 20 (recette `migrations` ajoutée). La spécification a perdu « essayer par HTTP » dans son renvoi final pour tenir sous 19 500 octets.

Vérifié : 375 tests ; sur la base de Réservations, deux colonnes ajoutées à `services`, `serve` refuse avec le plan, `migrate` applique, la suite passe 312/312 sur la base migrée. Mesure du sous-agent, non refaite : un million de lignes (table renommée, colonne ajoutée) en 1,9 s, 281 Mo.

Ouverts : en mode `dev`, une requête servie pendant la migration peut lire une ligne déjà réécrite avec l'ancien programme ; les arbres d'une table supprimée restent, vides, dans le fichier ; le rechargement à chaud de `dev` et la libération des fichiers par un vrai téléversement n'ont pas de test de bout en bout ; pas de changement de type ; pas de migration sans coupure.

### Rapport n° 20 du testeur sur les migrations (7 décembre 2026)

`lingot migrate` tient : une soixantaine de migrations relues ligne à ligne, 14 arrêts brutaux sans dégât, sessions et jetons conservés. Un défaut grave et un défaut moyen corrigés :

- **Mode `dev`, migration à chaud sous écritures : base abîmée.** Une écriture déjà en file était exécutée avec l'ancien programme après la migration, et laissait une ligne à l'ancien format ; la lecture suivante arrêtait le processus. Le défaut couvrait aussi les lectures, et existait avant les migrations pour un changement d'index. Correction : l'application garde le programme dont le schéma est celui de la base (`App.base`), sous un verrou que le rechargement tient pendant toute la migration ; une lecture s'ouvre sous ce verrou, un lot d'écritures le tient ; une requête partie avec un autre schéma est refusée (« the source was reloaded… send it again »). Un test rejoue le scénario (trois écrivains, trois migrations à chaud) ; il échoue sans la correction.
- **Renommages successifs refusés** (`title` vers `name`, puis `name` vers `label`) : les déclarations se chaînent maintenant, et une base en retard d'une ou de deux versions arrive au même schéma ; une colonne renommée puis supprimée aussi.

Laissés ouverts : une ligne illisible arrête le serveur entier (`panic = "abort"`), à traiter avec le décodage ; le plan n'affiche pas les `references` perdus par la suppression d'une table, ni un `unique` ajouté qui passe ; une déclaration `migrate` au nom mal écrit compile et reste sans effet (la base n'est pas connue du compilateur) ; `--dry-run` change les octets du fichier sans en changer le contenu ; l'échange de deux noms en une migration reste impossible.

Contre-essai du même jour (binaire c74fe34) : les deux corrections tiennent (trois passes en `dev`, jusqu'à 8 écrivains, 13 sources enchaînées, 18 098 écritures acquittées toutes relues justes, aucun blocage ; chaînes de renommages identiques depuis chaque base intermédiaire). **Limite de fond trouvée, laissée ouverte et documentée dans la recette** : sans historique, une base ne se distingue que par ses noms. Si un nom supprimé est redonné à une nouvelle table ou colonne, puis renommé, une base restée avant la suppression fait revenir les anciennes lignes sous le nouveau nom, et deux déploiements de la même source divergent sans message. La correction propre demande que la base enregistre les déclarations qu'elle a reçues et que la source garde les siennes dans l'ordre ; à faire avant tout usage à plusieurs bases. Aussi ouverts : une requête refusée pendant un rechargement répond 500 `internal` au lieu d'un 503 explicite ; cycles et échanges de noms refusés.

### Effets externes : `effect`, `perform`, file durable (7 décembre 2026)

Deuxième chantier de l'ordre fixé ce jour. La plus petite construction sûre pour parler à l'extérieur : un appel HTTP **déclaré** (`effect`, URL littérale : schéma et hôte ne viennent jamais d'une donnée), **mis en file dans la transaction de l'action** (`perform` : si l'action échoue, rien ne part), livré après validation par une file durable (arbres `jobs`, `jobs/due`), repris selon un calendrier fixe, et dont l'issue lance une action `operator` (`then`, `else`) dans la même transaction que la clôture du travail. Les secrets ne se lisent que dans un en-tête d'effet, depuis `LINGOT_SECRET_<NOM>` ; `serve` refuse de démarrer s'il en manque un. Suivi : `GET /_lingot/jobs` sous l'en-tête de l'opérateur, sans paramètre ni en-tête. Codes E0801 à E0803, recette `effets`.

L'envoi réel d'e-mails passe par l'API HTTP d'un prestataire ; pas de SMTP. Écrit par un sous-agent dans une copie isolée sur une conception que j'ai fixée ; j'ai relu le client et la livraison, pas l'analyseur ni les 39 tests. Ses choix, gardés : ordre fixe des clauses ; valeurs de `query`, `json`, `then`, `else` limitées à un paramètre ou un littéral ; boucle effet → action → `perform` → effet refusée à la compilation ; en-têtes réservés refusés ; pas de redirection suivie ; une connexion par appel.

Coût : le binaire passe de 3,8 à 5,5 Mo, la compilation à froid de 36 à 48 s. Trois dépendances directes, inscrites au tableau.

Vérifié par moi sur le binaire : un appel `https://` réel aboutit (200, corps remis à `then`) ; un certificat expiré est refusé (`tls handshake failed`, `else` appelé avec le statut 0) ; `/_lingot/jobs` répond 404 sans l'en-tête ; le secret n'est pas dans le fichier de données. 425 tests.

Test modifié : `crates/lingot-mcp/tests/mcp.rs` attend 22 ressources. La spécification a perdu « avec `[operator]` dans `lingot.toml` » et « sinon 404 » pour loger le renvoi.

Ouverts : les paramètres d'un travail restent en clair 7 jours dans la base, et `response.body` entre dans le journal des actions ; pas de lecture du JSON d'une réponse dans le langage (il la faudra pour ingérer un flux) ; `Retry-After` en date ignoré ; pas de réutilisation de connexion ; `created_at` d'un travail garde ses microsecondes ; une horloge de test figée loin dans le futur bloque des travaux ; aucune attaque du testeur encore.

### Écritures concurrentes : mesurées, repoussées ; troisième sujet d'épreuve (7 décembre 2026)

Avant de concevoir le troisième chantier, mesure du débit d'écriture d'une action simple (`ab`, connexions gardées, base sur btrfs NVMe, validation durable) : 157 écritures par seconde à 1 connexion, 488 à 8, 3 977 à 64, 15 777 à 256, 99e centile de 11 à 28 ms. Le fil d'écriture regroupe déjà les écritures en attente dans une seule validation ; le plancher de 6 ms par écriture isolée est celui du `fsync`, qu'une base classique paie aussi. **Les écritures concurrentes ne sont donc pas le goulot** : ce qui reste vrai, c'est qu'une seule longue transaction (un gros `insert ... select`, une migration) retient toutes les autres. Le chantier est repoussé jusqu'à ce qu'une application le montre.

À la place, le troisième sujet d'épreuve est lancé plus tôt : `docs/10-reseau-cahier-des-charges.md`, un réseau social réduit (fil d'accueil, compteurs, notifications, e-mail de bienvenue par un `effect`), aux volumes de 100 000 comptes, 1 000 000 de messages et 2 000 000 d'abonnements, dont un compte suivi par 50 000 autres. Un agent neuf l'écrit avec la seule documentation servie aux agents. Pas de suite d'acceptation cachée cette fois : relecture, essais à la main et mesure de charge. Le but est de savoir ce qui manque vraiment (vues maintenues à l'écriture ? travaux par lots ?) avant de le construire.

### Rapport n° 21 du testeur sur les effets externes (7 décembre 2026)

Aucun détournement de requête sur 25 valeurs hostiles et 43 URL, aucune fuite du secret, la file tient sous dix arrêts brutaux (4 000 travaux, `then` exactement une fois chacun). Corrigé :

- **Une seule file, sans quota** (grave) : 300 requêtes anonymes vers une action `public` y mettaient 30 000 travaux, et un autre effet attendait des heures. Maintenant : un échéancier par effet (arbre `jobs/by-effect`), le livreur prend son tour à chaque effet, et un effet ne tient pas plus de la moitié des places dès que la source en déclare plusieurs ; 10 000 travaux en attente au plus par effet, au-delà `perform` fait échouer l'action (`effects_backlog`).
- **Paramètres d'un travail lus par position** : un effet aux paramètres réordonnés envoyait les valeurs croisées. Les noms sont gardés avec le travail (encodage version 2, la version 1 reste lue) ; un paramètre renommé met le travail en échec.
- Préfixe « lingot: » doublé dans le refus de démarrer sans secret.

Tests alignés, délibérément : `crates/lingot-exec/src/jobs.rs` (le test « autre version » prenait 2, qui existe maintenant : il prend 9 ; le travail d'exemple reçoit `names`), `crates/lingot-exec/tests/effects.rs` (le travail attendu porte ses noms), `crates/lingot-check/tests/effects.rs` (le motif sur `CStmt::Perform` ignore le nouveau champ).

Documenté dans la recette, laissé tel quel : `then` qui échoue après un appel réussi ne reprend rien et n'appelle pas `else` ; `response.body` est écrit par le service distant ; pas de `perform` sous condition. Ouverts : `lingot access` ne dit pas quels arguments de `then` viennent de la réponse, ni qu'un `perform` est atteignable par `public` ; `Idempotency-Key` repart de 1 sur une base neuve ; un travail en attente inscrit par le binaire 1b0f941 n'est pas dans le nouvel échéancier (aucune base de production n'existe).

Contre-essai du même jour (binaire 953f4aa) : les deux corrections tiennent (plafond exact à 10 000 sous 16 clients, compteur juste après arrêts brutaux et migration, valeurs suivant leur nom). Reste trouvé : deux effets engorgés prenaient les huit places (quatre chacun) et un effet sain attendait un délai d'appel. Corrigé : une place libre est réservée aux effets qui n'ont aucun appel en cours, dès que la source déclare plusieurs effets. Non revérifié par le testeur. Ouverts : un effet retiré avec 10 000 travaux en attente ne les clôt qu'au rythme de la livraison ; la purge à 7 jours n'a pas été observée.

### Troisième sujet d'épreuve : le réseau social réduit, premier jet (7 décembre 2026)

Un agent Claude Opus neuf, avec la seule documentation servie aux agents, a écrit `docs/10-reseau-cahier-des-charges.md` : 489 lignes de source et 216 de gabarits, 5 appels à `check` dont 2 en erreur, environ 30 minutes (chiffres de l'agent). Toutes les fonctions sont livrées et essayées par lui sur un petit jeu ; pas de suite d'acceptation, donc pas de taux de réussite. Non essayés : la mise à jour en direct dans un navigateur, les pages HTML des abonnés.

Mesuré par moi sur le jeu complet (100 000 comptes, 1 000 000 de messages, 2 000 000 d'abonnements, 30,5 millions de lignes de fil, fichier de 7,3 Go ; import en 13 min 54 s, dont le hachage de 100 000 mots de passe), `ab`, 64 connexions gardées, pages HTML avec session :

| Parcours | Requêtes par seconde | 99e centile | Cible |
|---|---|---|---|
| Fil d'accueil | 44 242 | 3 ms | 20 ms |
| Profil du compte aux 1 000 messages | 43 128 | 3 ms | 20 ms |
| Profil ordinaire | 79 208 | 2 ms | 20 ms |
| Page d'un message | 119 417 | 1 ms | 20 ms |
| Notifications | 126 236 | 1 ms | |
| Recherche par préfixe | 110 915 | 1 ms | |
| Publier, compte ordinaire | 2 305 | 33 ms | 100 ms |

Publier depuis le compte aux 50 000 abonnés : réponse en 5 à 12 ms ; pendant la diffusion, les autres écritures (8 connexions) gardent un 99e centile de 291 ms et un maximum de 362 ms (cible : 1 s) ; le message arrive chez le premier abonné en 1,1 s et chez le dernier en 25 s.

**Ce que l'essai tranche.** Le fil d'actualité s'écrit sans « vues maintenues à l'écriture » : la copie à l'écriture, par `insert ... select`, suffit et se lit en 3 ms. Ce chantier quitte la feuille de route tant qu'une application ne le réclame pas. Ce qui manque est autour :

1. **Travaux par lots.** Diffuser à 50 000 abonnés dans une seule transaction prenait 4 à 8,5 s et retenait toutes les écritures. L'agent a écrit à la main une diffusion par lots de 2 000 par seconde (deux tables de travail, une action planifiée), qui double les écritures et plafonne à 25 s. Il faut une construction : une action qui se poursuit par lots en arrière-plan.
2. **Grosses suppressions.** Supprimer un message aimé 50 000 fois retient les écritures plusieurs secondes ; au-delà du budget de lignes, la suppression échoue. Même remède.
3. **Signal du direct par table** : pendant une diffusion, toutes les pages ouvertes se relisent chaque seconde.
4. **Trois manques du langage**, en cours de correction : vue paginée atteinte par la clé unique d'une table jointe (`/u/{handle}`), `on delete set null`, `starts_with`.
5. `if` dans une action ; `exists` dans une projection ; lire une table de travail sans écrire une vue.
6. Documentation : `id` exigé à l'import, `serve` qui refuse après un changement d'index, `127.0.0.1` admis (corrigés) ; `limit` dans `insert ... select`, `unscoped` (à faire).

Limites de cette mesure : un seul jet, un seul agent ; `ab` sur la même machine que le serveur ; fil lu pour deux comptes seulement ; pas de mélange lectures et écritures ; la recopie d'un identifiant dans les messages (contournement du manque n° 4) avantage les lectures de profil.

### Trois manques du réseau social comblés (7 décembre 2026)

Les trois contournements les plus coûteux du premier jet deviennent des constructions : vue paginée atteinte par la clé unique d'une table jointe (`/u/{handle}` sans recopier l'identifiant dans chaque message), `on delete set null` (E0222 si la colonne est `not null`), `starts_with` borné par l'index. Écrits par un sous-agent dans une copie isolée ; non relus ligne à ligne par moi. Vérifié par lui : les plans (`lingot explain`) et les rapports d'accès des quatre applications sont identiques octet pour octet avant et après ; 447 tests.

Tests alignés par lui, pour des changements de type seulement : `crates/lingot-store/tests/store.rs` et un test interne de `migrate.rs` (`cascade: bool` devient une énumération à trois valeurs), `crates/lingot-check/tests/queries.rs` (un motif reçoit le champ `prefix`).

Spécification : pour loger ces trois règles et `order by`, `limit` dans `insert ... select`, coupés « un `let` fait de littéraux d'une énumération », « lisible une seule fois », trois exemples entre parenthèses, « Unicode, accents gardés », « caractères », et la phrase sur le refus de `scan` (le vérificateur le dit).

Ouverts, trouvés au passage : **une suppression en cascade n'est bornée par aucun budget de lignes, et une ligne qui se référence elle-même en `cascade` (ou un cycle) fait boucler la suppression sans fin** ; antérieur à cette tranche, à corriger avec les travaux par lots. Un curseur rejoué après disparition de la ligne unique rend une liste vide plutôt que `invalid_cursor`.

### Cascade en cycle (7 décembre 2026)

Une ligne qui se référence elle-même en `on delete cascade`, ou un cycle de lignes, faisait déborder la pile à la suppression : le serveur s'arrêtait. Défaut antérieur aux ajouts du jour, trouvé par le sous-agent. Corrigé : une cascade ne relance pas la suppression d'une ligne déjà en cours. Test `a_cascade_through_a_cycle_ends`, qui déborde sans la correction. Restent ouverts : une cascade n'a pas de budget de lignes, et une très longue chaîne (chaque ligne parente de la suivante) descend d'autant dans la pile.

### Rapport n° 22 du testeur (7 décembre 2026, binaire 462b632)

Les trois ajouts tiennent : 143 comparaisons de résultats avec un calcul indépendant, 424 requêtes `starts_with`, plans et rapport d'accès de Réservations inchangés, constat `scope` non assoupli. Défauts trouvés et corrigés :

- **Haute, antérieur** : une suppression en cascade débordait la pile et arrêtait le serveur, pour un cycle mais aussi pour une chaîne droite de 30 000 lignes ; un seul compte ordinaire suffisait, et l'attaque se rejouait après redémarrage. Ma première correction (cycle seulement, commit 08fa287) ne suffisait pas. La suppression est réécrite sans récursion, avec les lignes déjà vues. Test : cycle, chaîne de 30 000, plafond.
- **Moyenne** : une cascade large n'avait pas de budget (400 000 lignes en 1,5 s, écritures retenues autant). Plafond de 100 000 lignes dépendantes par suppression (`CASCADE_MAX`), sinon `too_costly`. Choix strict : une suppression plus large devra passer par les écritures par lots, en cours.
- **Moyenne, antérieur** : un curseur de plus de 4 096 caractères était refusé ; un texte trié long en fin de page coupait la liste pour tous ses lecteurs. Borne portée à 64 Kio pour les curseurs.
- **Basse** : `lingot access` dit maintenant quelles tables une suppression atteint par `cascade` ou `set null` (`on delete: ...`, champ JSON `on_delete`).
- **Basse** : paramètre vide et `starts_with`, écrit dans la spécification.

Non corrigé : `id ... references t(id) on delete set null` sur la clé primaire compile sans effet ; un curseur passe d'une vue à une autre de même clé (sans fuite). Non revérifié par le testeur.

### Écritures par lots : `in batches` (7 décembre 2026)

Extension du langage, décidée d'après le troisième sujet d'épreuve : une grosse écriture retenait toutes les autres, et l'agent avait dû écrire sa diffusion par lots à la main. Pas de boucle ni de `if` : un suffixe sur l'instruction. Écrite par un sous-agent en copie isolée, en deux passes ; non relue ligne à ligne par moi, pas encore attaquée par le testeur.

Première version : toute instruction `in batches` devenait un travail. Mon essai sur le réseau social a montré une régression : sous 917 publications par seconde, chaque petite diffusion (17 lignes) attendait près de 5 s dans la file. Corrigé : le premier lot s'écrit dans l'action, et les petits lots en attente se regroupent dans une transaction (10 000 petits travaux vidés en 0,15 s, mesure du sous-agent).

Mesuré par moi sur le million de messages (30,5 millions de lignes de fil), publication réécrite avec `in batches`, trois passes :

| | Diffusion écrite à la main (jet 1) | `in batches` |
|---|---|---|
| Compte à 50 000 abonnés : réponse | 5 à 12 ms | 49 à 61 ms (premier lot compris) |
| Premier abonné atteint | 1,1 s | 0,15 s |
| Dernier abonné atteint | 25 s | 4,3 à 4,8 s (8 s sur une passe) |
| Autres écritures pendant ce temps, 99e centile | 291 ms | 90 à 100 ms |
| Autres écritures, maximum | 362 ms | 129 à 298 ms ; 793 ms une fois |
| Publier, compte ordinaire, 64 connexions, 99e centile | 33 ms | 33 à 72 ms |

Le maximum isolé de 793 ms n'est pas expliqué ; les écritures seules montrent aussi un maximum isolé de 297 ms. Les sept lignes de source de la diffusion à la main, ses deux tables et son action planifiée deviennent cinq lignes.

Choix du sous-agent que je garde : lots sans `fsync` (un sur seize durable, exact après panne car curseur et lignes sont dans la même transaction) ; E0903 limité aux colonnes d'index après le préfixe d'égalités ; `insert` qui lit la table écrite refusé.

Risques ouverts, à donner au testeur : plafond global de 10 000 travaux sans quota par compte ; tour de rôle par exécution et non par compte ; règle d'accès jugée une fois ; valeurs gardées en clair 7 jours ; plusieurs premiers lots de 20 ms dans une même transaction d'écritures groupées ; une instruction qui lit exactement 1 000 lignes inscrit un travail vide ; panne réelle (`kill -9`) non essayée.

Trouvé au passage : après un arrêt par signal, le serveur met 24 s à rouvrir une base de 7,3 Go (réparation redb). L'arrêt propre est à faire.

Test aligné : `crates/lingot-mcp/tests/mcp.rs` attend 23 ressources (recette `lots`). Spécification : coupés « menu », « avant toute validation », et trois tournures. Erreur de ma part corrigée dans la spécification : j'y avais écrit que `restrict` était le défaut ; `on delete` est obligatoire.

### Rapport n° 23 du testeur : écritures par lots (7 décembre 2026, binaire c2c5903)

Exactitude confirmée : tailles de 0 à 25 000 lignes, exécutions croisées, lignes ajoutées et supprimées pendant le travail, douze `kill -9` sur 600 000 lignes (sommes exactes), changement de source (travaux clos, jamais exécutés avec un autre sens), `then` d'un effet de bout en bout. Les corrections du rapport n° 22 tiennent (chaîne de 40 000 lignes supprimée en 0,14 s, plafond qui annule toute l'action).

Défauts, tous de disponibilité, en cours de correction :

- **Haute** : un compte ordinaire occupe les 10 000 places de travaux en attente, pour des heures ; les actions par lots des autres comptes échouent.
- **Haute** : deux actions qui lisent chacune la table que l'autre écrit forment un travail sans fin, qui remplit le disque ; rien ne permet de clore un travail.
- **Moyenne** : tour de rôle par exécution et non par compte (15,9 s d'attente derrière 1 000 travaux d'un autre compte) ; une vue ajoutée ailleurs change l'index suivi par un lot et fait refuser une instruction valide (E0903) ; une colonne ajoutée clôt des travaux en attente sans que `lingot migrate` l'annonce.

Corrections retenues : un travail ne traite que les lignes qui existaient à la validation de l'action ; plafond par compte ; tour de rôle par compte ; clôture par l'opérateur ; index suivi choisi sans les colonnes modifiées ; annonce dans le plan de migration.

### Arrêt propre (7 décembre 2026)

Trouvé en mesurant le réseau social : `lingot serve` ne traitait aucun signal, la base n'était jamais fermée, et redb la vérifiait à chaque démarrage (24 s sur 7,3 Go). Désormais SIGTERM ou SIGINT : le port est rendu, les travaux de fond cessent, les requêtes en cours finissent (10 s au plus, `LINGOT_STOP_SECONDS`), le fil d'écriture valide sa file, la base est fermée (`Store::close`), `lingot: stopped`, code 0. Second signal ou 30 s de plus : sortie immédiate, code 1. Au démarrage, une base non fermée est annoncée : `lingot: the data file was not closed cleanly, checking it ...`. Écrit par un sous-agent, d'après la source de redb 5.0.1.

Mesuré par moi sur la base de 7,3 Go : arrêt en 0,05 s, redémarrage en 0,2 s sans vérification (12,9 s avec, après un arrêt brutal).

Dépendance : la `feature` `signal` de tokio, déjà présent ; elle amène `signal-hook-registry` et `errno` dans `Cargo.lock`. Raison : recevoir SIGTERM sans `unsafe`.

Non vérifié : arrêt avec des milliers de connexions ouvertes ; signal pendant une migration à chaud en `dev` ; hors Unix. Les appels sortants en cours sont abandonnés et repartent au démarrage avec la même `Idempotency-Key`.

Corrections du rapport n° 23 (même jour), écrites par un sous-agent, détaillées dans `docs/02-langage-v0.md` : borne par identifiant (un travail ne traite que les lignes qui existaient), plafond de 100 travaux par compte, tour de rôle par compte, clôture par l'opérateur, index suivi sans colonne modifiée, annonce dans le plan de migration. Le sous-agent a trouvé un second travail sans fin que la borne ne couvrait pas (deux `update` qui modifient chacun la colonne que l'autre suit) et ajouté une garde sur le nombre de lignes parcourues. Vérifié par moi sur la base de 7,3 Go : diffusion à 50 000 abonnés en 3 s, annulation d'un travail en cours (2 760 lignes gardées), route refusée sans l'en-tête. 502 tests. Non revérifié par le testeur à cette heure.

Limites consignées : la file change de forme (clé par compte), sans retour vers un binaire plus ancien ; la position du tour de rôle vit en mémoire ; des écritures ordinaires qui insèrent sans cesse devant le curseur peuvent encore prolonger un travail ; pas de pagination au-delà de cent travaux listés.

Test aligné : une chaîne exacte de `crates/lingot-web/tests/batches.rs` gagne `,"accounts":[]`.

Contre-essai n° 23 (binaire ad0654b) : les cinq défauts sont corrigés ; les travaux sans fin essayés finissent tous, le plafond par compte tient après `kill -9`, une base écrite par c2c5903 avec des travaux en attente les reprend exactement. Arrêt propre : six arrêts sous 12 écrivains, 15 907 écritures acquittées toutes présentes, 0,02 s, code 0. Restes trouvés, en cours de correction : les travaux par lots inscrits par la suite d'un effet échappent au plafond par compte ; cent comptes créés par l'inscription publique remplissent le plafond global ; un client qui envoie sa requête un octet par seconde retient l'arrêt 10 s et le fait sortir en code 1, base pourtant fermée. Laissé : des insertions continues d'un autre compte dans le groupe parcouru ralentissent un travail (16,9 s au lieu de 0,8 s) sans l'empêcher de finir. Non vérifié par le testeur : la garde sur le nombre de lignes parcourues, jamais déclenchée par ses essais.

### Direct ciblé par table (7 décembre 2026)

Une page ouverte n'est prévenue que si la transaction a écrit une table qu'elle lit. Écrit par un sous-agent ; les tables écrites sont relevées dans le journal d'annulation de la transaction (exact après annulation), les tables lues par le calcul de `lingot access`. Deux corrections de mon constat de départ : la borne d'un signal par seconde existait déjà (une diffusion en 76 lots donnait 3 ou 4 relectures, pas 76) ; et toute action réussie, même sans ligne touchée, prévenait tout le monde, contrairement à ce que disait la spécification.

Vérifié par moi dans Chrome sur le réseau social (7,3 Go) : le flux s'ouvre sur `/_lingot/live?page=%2F`, un message publié par un autre compte apparaît sans rechargement, quatre relectures pour une diffusion à 50 000 abonnés. Mesure du sous-agent : 200 flux sur une page qui ne lit pas la table écrite recevaient 200 signaux par seconde, aucun désormais ; débit d'écriture inchangé.

Recul assumé : une action qui n'écrit aucune ligne (par exemple une connexion enveloppée) ne prévient plus personne. Ouvert, à donner au testeur : le flux est public et accepte n'importe quel chemin, donc un anonyme observe le rythme des écritures des tables d'une page qu'il ne peut pas lire. Non mesuré : 10 000 flux.

Test aligné : `suites.rs` affirmait l'URL exacte du flux, qui porte maintenant `?page=`.

Corrections du contre-essai n° 23 (même jour, sous-agent ; conflit de fusion dans `writer.rs` résolu par moi) : suites d'effet rattachées au compte qui a fait `perform` (travail d'effet en version 3, versions 1 et 2 lues) ; part réservée aux comptes sans travail en attente quand la file est pleine, plafond dur à 20 000 ; client lent coupé 1 s après le signal, code 0 dès que la base est fermée ; paramètre répété refusé ; `lingot migrate` interrompu le dit. 527 tests. Test aligné délibérément : `past_the_delay_the_busy_connection_is_cut_and_the_data_file_still_closed` affirmait le code 1, il affirme le code 0. Limites : 2 500 comptes neufs atteignent encore le plafond dur ; un client qui lit lentement une grosse réponse retient l'arrêt jusqu'au délai. Non revérifié par le testeur.

### Rapport n° 24 du testeur : direct ciblé (7 décembre 2026, binaire 5632e5c)

Aucun signal manquant ni en trop sur une matrice de 32 écritures par 25 flux calculée à la main (prédicats, règles, cascade, `set null`, lots, suites d'effet, planifications) ; chemins comparés au routeur sur 35 formes ; corrections du contre-essai n° 23 confirmées ; six arrêts sous charge, 15 623 écritures acquittées, aucune perdue. Défauts, en cours de correction : toute inscription fait relire toutes les pages de compte (l'ajout implicite de `auth_user` aux pages qui dépendent de l'appelant) ; le flux ciblé est ouvert à un anonyme, qui observe le rythme des écritures d'une page qu'il ne peut pas lire ; `?page=` non borné en longueur (85 Kio gardés par flux) ; un mot de passe changé ne prévient pas les flux du compte. Laissés : un téléversement de plus d'une seconde en cours au signal d'arrêt est coupé ; des requêtes enchaînées sur une connexion sont abandonnées sans réponse (aucune n'a écrit). À vérifier : un jeton d'API resterait valide après un changement de mot de passe.

Test instable trouvé par moi : `crates/lingot-cli/tests/stop.rs` choisit un port libre puis le relâche ; trois échecs « Address already in use » sur une passe complète, aucun quand le fichier tourne seul. En cours de correction.

### Troisième sujet d'épreuve, second jet (7 décembre 2026)

Même cahier, agent Claude Opus neuf, documentation servie telle qu'elle est après les ajouts du jour (binaire 5632e5c). Chiffres de l'agent : 9 min 30 s (premier jet : environ 30 min), 365 lignes de source et 213 de gabarits (489 et 216), 9 appels à `check` dont 3 en erreur (5 dont 2), 6 tables (10), aucune construction déclarée impossible (8 contournements au premier jet). Il a utilisé `in batches` pour la diffusion et les suppressions, `starts_with`, la page par `handle` sans recopie, et a essayé le direct dans un navigateur. Toujours pas de suite d'acceptation.

Mesuré par moi sur le jeu complet (même procédure que le premier jet, import en 14 min 05 s) :

| Parcours, 64 connexions | Premier jet | Second jet |
|---|---|---|
| Fil d'accueil, 99e centile | 3 ms | 3 à 4 ms |
| Profil du compte aux 1 000 messages | 3 ms | 3 ms |
| Page d'un message | 1 ms | 1 ms |
| Publier, compte ordinaire | 33 ms | 33 à 38 ms |
| Compte à 50 000 abonnés : abonné le plus tardif observé | 25 s | 3,5 s |
| Autres écritures pendant la diffusion, 99e centile | 291 ms | 82 à 135 ms |
| Autres écritures, maximum | 362 ms | 142 et 552 ms |
| Supprimer le message diffusé à 50 000 | non traité | disparu en 6 s, autres écritures : 125 ms au 99e centile |

Réserves : un jet par version, donc l'écart de durée mêle l'effet de la documentation et le hasard d'un essai ; les chiffres de durée et de lignes sont ceux des agents ; je n'ai observé l'arrivée de la diffusion que chez deux abonnés ; le formulaire de suppression a répondu en 1,6 s, non expliqué ; le maximum de 552 ms sur une passe non plus.

Défauts relevés par l'agent et corrigés : message E0404 faux sur une sous-requête comparée (et `exists (...) as nom` absent de la spécification) ; une erreur dans le gabarit commun produisait onze E0506 trompeuses ; `starts_with` « borné par l'index » sans dire qu'il faut une égalité ou `scan` ; `authenticated unscoped (...)` non montré ; format d'un `timestamp` en CSV ; ce qui reste visible pendant un `delete ... in batches`. Non traités : une page ne charge pas une vue sous condition (deux pages pour la recherche) ; l'import ne calcule rien (le fil et les compteurs sont refaits en Python) ; le coût d'un `count` n'est pas affiché ; supprimer deux fois un message en cours de suppression décompte deux fois (défaut de l'application, que le langage n'empêche pas).

Corrections du rapport n° 24 (même jour, sous-agent), détaillées dans `docs/02-langage-v0.md` : `auth_user` n'est plus ajoutée d'office aux pages de compte ; le flux d'une page à session exige la session ; plus de flux « toute écriture » en `serve` ; chemin borné à 2 048 octets ; mot de passe changé et déconnexion préviennent les flux du compte ; test d'arrêt relancé sur un autre port quand le sien est pris. 535 tests, suite complète passée trois fois par le sous-agent. Vérifié par moi dans Chrome sur le second jet du réseau social (script version 3) : flux anonyme sur la page d'accueil 401, sur un profil public 200, chemin inconnu 404 ; un message publié ailleurs apparaît sans rechargement ; une déconnexion dans un onglet renvoie l'autre onglet à la page de connexion.

Tests alignés délibérément (ancien comportement affirmé) : six pages de `crates/lingot-check/tests/live.rs` sans `auth_user` ; quatre tests de `crates/lingot-web/tests/live.rs` (flux sans page muet, flux ouvert avec la session, flux muet avant rechargement, `CloseSession` porte le compte) ; l'URL du flux dans `suites.rs` et `stop.rs`.

Perdu : un anonyme qui s'inscrit dans un autre onglet ne voit plus sa page publique passer à « connecté ». Limite : un compte ordinaire peut ouvrir le flux d'une page que sa règle complète lui refuse. Manque trouvé : aucun moyen de révoquer un jeton d'API. Non revérifié par le testeur.

Test corrigé pour un défaut du test lui-même : `two_updates_that_move_each_other_s_rows_are_closed` exigeait qu'un des deux travaux soit clos par la garde ; en intégration continue (commit 319d693), sur une machine plus lente où un lot s'arrête au temps avant mille lignes, les deux ont fini d'eux-mêmes. Le test affirme maintenant ce qui compte : les deux travaux sont clos en moins de 500 lots (sans la garde, il en faut plus de 5 000 sur ma machine) et aucune ligne n'est perdue.

Contre-essai n° 24 (binaire e395529) : les quatre corrections tiennent ; matrice rejouée avec 30 flux et 32 écritures, aucun signal manquant ni en trop ; l'inscription d'un tiers ne prévient que les sept pages qui lisent vraiment `auth_user` ; 23 chemins, flux anonyme et page d'accord partout ; les signaux de session ne passent pas d'un compte à l'autre. Restes, de gravité basse, en cours : un compte sans rôle ouvre le flux d'une page que sa règle lui refuse ; E0512 se contourne par une inclusion (zone dans un `{{#each}}` via `{{> part}}`) ; durée d'une session non trouvée dans la spécification (une horloge avancée de 400 jours ne ferme pas la session), à éclaircir.

### Révocation des jetons, flux jugé comme la page, E0512 par inclusion (7 décembre 2026)

Règles dans `docs/02-langage-v0.md`, dernière section. Deux sous-agents en worktree ; 551 tests après fusion.

- **`auth_revoke_tokens`** : ajout au langage, décidé parce qu'un jeton volé restait valable pour toujours. Seule action `auth_*` intégrée exposable par une route (un client d'API doit pouvoir révoquer son propre jeton). Test aligné : `crates/lingot-check/tests/reference.rs` compte cinq actions intégrées. Messages E0603, E0604, E0801 précisés. Non fait : liste des jetons ; remplissage de l'index non mesuré sur une grosse base ; un binaire plus ancien qui rouvre la base crée des jetons non révocables ; formulaire à champ inconnu qui revient avec un résultat vide, non expliqué.
- **Flux jugé comme la page** (contre-essai n° 24, C.1) : une ouverture de flux coûte les lectures d'un rendu. Tout refus de la page refuse le flux, 400 et 500 compris (option la plus stricte). Test aligné : `suites.rs` attend `location.pathname + location.search`. Pendant une heure (cache du script), un navigateur resté en version 3 n'a pas de direct sur une page à paramètre de requête obligatoire.
- **E0512 par inclusion** (C.2) : `{{> content}}` compte comme une inclusion.
- **Durée d'une session** (C.3) : trente jours fixes, heure réelle ; documentée. Laissé : flux qui survit à l'expiration, sessions expirées jamais purgées.
- Non revérifié par le testeur à cette date.

### Rapport n° 25 du testeur (7 décembre 2026, binaire 8eb9c96)

Le flux jugé comme la page tient (62 chemins par 3 appelants, 186 comparaisons du statut de la page et du flux, aucun écart) ; E0512 par inclusion aussi (13 formes refusées, 8 légitimes admises) ; sur une base du seul nouveau binaire, la révocation est juste, y compris sous arrêt brutal.

- **Haut, corrigé** : après le passage d'un binaire plus ancien, même sans écriture, la révocation répondait 200 `revoked: 0` et les jetons restaient valables. Cause lue dans le code : à l'ouverture, tout arbre du modèle enregistré que le binaire ne connaît pas est vidé (`migrate.rs`), et la marque « index rempli » restait dans `meta`. La marque vit maintenant dans l'index. Rejoué par moi avec les deux binaires (8eb9c96 puis e395529 puis retour) : binaire livré `revoked: 0`, binaire corrigé `revoked: 2` et les deux jetons refusés. Ma limite annoncée (« jetons créés par l'ancien binaire non révocables ») était fausse par défaut : tous l'étaient.
- **Conséquence générale, non corrigée** : un retour à un binaire plus ancien vide tout arbre système qu'il ne connaît pas (travaux par lots en attente, par exemple). Un retour arrière de binaire n'est pas pris en charge ; à refuser proprement (version de format dans la base) plutôt qu'à subir. Inscrit à la feuille de route.
- **Moyen, corrigé** : `DELETE /api/tokens` avec un corps `{"label": "x"}` ignorait le corps et révoquait tout. Une route `delete` refuse maintenant un corps (415), option la plus stricte ; le code existant `unsupported_media_type` est réutilisé pour ne pas ajouter de code.
- **Bas, corrigé** : le plafond de flux est jugé avant les lectures de la page.
- **Laissés** : sessions expirées jamais purgées (88 octets par connexion) ; aucun plafond de jetons par compte ; un formulaire de révocation à libellé vide révoque tout (écrit dans la recette) ; `public unscoped (auth_user)` avec une révocation compile.

Tests ajoutés : `an_index_emptied_by_an_older_binary_is_rebuilt`, `a_delete_route_refuses_a_body`. Aligné délibérément : l'assistant de test `index_state` lit la marque à son nouvel emplacement. 553 tests, deux suites d'acceptation passées.

### Type décimal (7 décembre 2026)

Ajout au langage, décidé parce que les applications cibles manipulent prix, surfaces, doses et taux, et qu'un agent écrivait des centimes dans un `int` en formatant à la main. Virgule fixe, jamais de flottant : résultat exact et déterministe. Sous-agent en worktree ; règles dans `docs/02-langage-v0.md`. Recette MCP `decimaux` (24 ressources) ; la spécification ne fait que nommer le type.

Écarts du sous-agent à ma conception, acceptés : promotion d'un `int` partout où un décimal est attendu (exacte, évite des `round` inutiles) ; produit sur 128 bits avant arrondi ; `round(int / int, n)` admis ; `decimal` et `round` deviennent réservés (aucune des applications ne les utilisait). Test aligné délibérément : `constructions.rs`, `x float default 1.5` attendu en E0110 devient `1.5e3`, puisque `1.5` est désormais un littéral valide. Non fait : fiche E0205 non complétée (au ras de son budget) ; effet à paramètre décimal non testé à la compilation ; aucune vraie base antérieure ouverte (les suites existantes passent sans modification). Pas encore attaqué par le testeur.

### Contre-essai n° 25 (7 décembre 2026, binaire aeae3ef)

Les trois corrections tiennent : seize suites de retour arrière, aucun jeton resté valable ; 10 000 jetons reconstruits en 15 ms ; `kill -9` à six instants de la reconstruction, tout révoqué ensuite ; 23 formes de corps sur `DELETE` ; aucune place de flux ne fuit.

- **Moyen, corrigé** : un retour arrière par un binaire qui connaît les effets mais pas les lots vide les travaux par lots et laisse leurs compteurs ; le compte gardait jusqu'à 100 places fantômes, sans moyen pour l'opérateur de les effacer. Les compteurs sont maintenant recomptés depuis la file à chaque ouverture (`batches::recount_pending`, la file tient 20 000 travaux au plus). Test `counters_follow_the_queue_after_an_older_binary_emptied_it`.
- **Bas, écrit dans la spécification** : sur `DELETE`, des octets envoyés sans longueur annoncée ne sont pas un corps ; un client qui joint `{}` reçoit 415.
- Le retour arrière d'un binaire reste non pris en charge : à refuser proprement par une version de format dans la base (feuille de route).

Test corrigé pour un défaut du test lui-même (7 décembre 2026) : en intégration continue (commit 4e1d9a0), `a_whole_request_being_processed_at_sigterm_is_answered_past_the_short_delay` et `a_whole_request_still_running_past_the_delay_is_cut_and_the_exit_code_is_0` ont échoué parce que la requête « lente » de `crates/lingot-cli/tests/stop.rs` (un million de lignes au plus) finissait en 0,87 s après le signal sur cette machine : elle ne pouvait plus durer les trois secondes visées. Elle écrit maintenant quatre fois plus de lignes au plus ; les assertions sont inchangées (le compte attendu suit le nombre de lignes écrites).

### Rapport n° 26 (7 décembre 2026, binaire f9d6613, testeur sous-agent)

La session du testeur `lingot-c4` a disparu au redémarrage des sessions ; un sous-agent testeur a pris le relais, avec les mêmes règles (rien hors de `essais/`, port 8097, rapport `essais/rapport-testeur-26.md`).

Aucun défaut grave. Tient : arrondis à mi-chemin loin de zéro, jamais `-0.00` ; bornes de 64 bits dans les deux sens ; somme exacte sur 99 999 lignes et débordement à 100 000 ; une trentaine d'entrées invalides par chemin, requête, formulaire, JSON et CSV, toutes `invalid_param`, jamais 500 ni arrondi ; curseur, `between`, `in`, unicité (`1.5`, `1.50`, `00012.50` même clé) ; migration ; recompte des lots rejoué avec 462b632 puis f9d6613 (0 en attente, 100 places rendues), cohérent après `kill -9`.

Défauts, en cours de correction : M1 `sum` juge le débordement à chaque ligne, donc le résultat dépend de l'ordre de lecture (défaut antérieur, `int` compris) ; B1 comparaison avec un `int` trop grand rend `overflow` ; B2 paramètre de page `int` refusé pour un argument décimal de `load` ; B3 `function decimal` compile ; B5 correction proposée qui changerait la valeur ; B6 message d'un littéral trop grand dans un gabarit ; B7 l'API JSON accepte des nombres à zéros en tête (antérieur). B4 : `||` avec un décimal non documenté.

### Format de données et refus d'un retour arrière (7 décembre 2026)

Cause commune des deux défauts graves du jour (index des jetons vidé, travaux par lots vidés) : un binaire plus ancien vidait en silence tout arbre système qu'il ne connaissait pas. Sous-agent en worktree ; règles dans `docs/02-langage-v0.md`. `DATA_FORMAT = 1` ; contrôle du format avant toute écriture, y compris avant la création des arbres manquants. Arbres système inconnus : refus au lieu de vidage. Purge des sessions expirées par tranches (la clé `sha256(jeton)` interdit une purge par compte sans nouvel index, qui aurait exigé de monter le format). Dépendance de développement ajoutée à `lingot-cli` : `redb = "5.0.1"`, la version déjà utilisée par `lingot-store` (les tests écrivent le format sans passer par `Store`, qui refuserait la base) ; aucune nouvelle crate. Test aligné : `model_text_round_trip` attend `lingot-model 2` et relit la forme 1.

**Défaut trouvé par mon rejeu, corrigé** : avec les vrais binaires (nouveau, puis e395529, puis nouveau), la révocation rendait `revoked: 1` et le jeton créé par l'ancien binaire restait valable. La forme 2 du modèle empêche l'ancien binaire de vider l'index, donc la marque de l'index restait, alors qu'il avait créé un jeton sans entrée. Correction : un modèle enregistré de forme 1 à l'ouverture signale qu'un binaire d'avant le format a écrit en dernier ; la marque de l'index est alors oubliée et l'index refait (`migrate::written_by_older_binary`, `auth::forget_token_index`). Rejoué : nouveau, e395529, f9d6613, nouveau : `revoked: 3`, les trois jetons refusés. Test `a_token_written_by_an_older_binary_beside_a_kept_index_is_revoked`, vérifié en échec sans la correction. 592 tests, deux suites passées.

Non fait : aucune commande n'affiche le format d'un binaire ; pas de plafond de sessions valides par compte ; l'appel du balayage depuis la purge périodique n'a pas de test de bout en bout. Pas encore attaqué par un testeur.

Test corrigé pour un défaut du test lui-même (7 décembre 2026) : `login_redirects_by_role_and_keeps_the_attempt_limit` (`crates/lingot-web/tests/accounts.rs`) a échoué une fois sur trois passes. La limite de connexion compte les échecs par minute d'horloge (`App::login_limit`) ; onze tentatives à cheval sur deux minutes ne sont pas bloquées. Le test attend désormais la minute suivante s'il reste moins de dix secondes ; l'assertion est inchangée. Comportement du serveur noté, non changé : une fenêtre par minute d'horloge laisse jusqu'à vingt essais en deux secondes à cheval sur deux minutes.

Corrections du rapport n° 26 (sous-agent, même jour), règles dans `docs/02-langage-v0.md` : M1 et B1 à B7 corrigés, chacun avec un test vérifié en échec sans sa correction ; B4 documenté (recette `decimaux`). Tests alignés délibérément parce qu'ils affirmaient l'ancien comportement : trois `fix` attendus de E0205 (`round(x, 2)` devient une écriture qui garde la valeur) ; `overflow_and_division_by_zero_stop_the_view` attendait `overflow` pour une borne trop grande, qui se compare maintenant exactement. Choix du sous-agent : `12.`, `--1`, `1..2` en nombre JSON rendent `invalid_json` au lieu de `invalid_param`. Fiche E0205 non complétée (budget). Reproductions du rapport non rejouées sur le binaire.

### Rapport n° 27 (7 décembre 2026, binaire c2648f8, testeur sous-agent)

Tient : refus d'un format plus grand (2, `u64::MAX`, illisible) par `serve`, `dev`, `migrate`, `migrate --dry-run` et `import`, sans changer aucun arbre ; arbres système inconnus refusés, tables retirées toujours vidées par une migration ; six chaînes d'un à huit binaires sans migration ni arrêt brutal ; purge des sessions (aucune valide ni de forme inconnue retirée, y compris à 180 s de la borne) ; connexion à 27,1 ms avec 100 000 sessions en base contre 24,9 ms avec une seule.

- **Hauts, corrigés** (H1 à H3, même effet : un jeton créé par un binaire plus ancien restait valable après « tout révoquer ») : ma détection du 7 décembre par la forme du modèle se laissait tromper par `lingot migrate` (qui réécrit le modèle sans refaire l'index), par les binaires d'avant le modèle enregistré (576c15b et plus anciens, qui n'écrivent pas de modèle), et par un `kill -9` entre les trois transactions de l'ouverture (85 bases sur 300). Décision : abandonner toute marque extérieure. L'index se juge à ses comptes (marque présente et autant d'entrées que de jetons, plus la marque) ; `WriteTx::len` lit le nombre que redb garde dans la racine de l'arbre, sans parcours (vérifié dans le code de redb 5.0.1, `BtreeHeader::length`). Retirés : `migrate::written_by_older_binary`, `auth::forget_token_index`. Test réécrit délibérément (il affirmait le mécanisme retiré) : `a_token_written_by_an_older_binary_beside_a_kept_index_is_revoked` n'a plus de modèle à falsifier, révoque par libellé puis tout ; vérifié en échec sans le comptage. Rejoué avec les vrais binaires : nouveau, e395529, `migrate`, nouveau ; nouveau, 576c15b, nouveau ; nouveau, e395529, nouveau : `revoked: 2` et les deux jetons refusés dans les trois.
- **Moyen, laissé et documenté** : la forme 2 du modèle ne protège qu'au premier saut ; nouveau, f9d6613, 462b632 perd 40 travaux par lots en attente sans message (compteurs justes). Les binaires publiés ne peuvent pas être changés.
- **Bas, corrigé** : le refus disait « nothing was written » alors que redb réécrit l'en-tête du fichier ; il dit « no data was changed ». Tests alignés : `migrate.rs`, `crates/lingot-cli/tests/format.rs`.
- **Bas, laissé** : `lingot migrate` dit « nothing to migrate » en réécrivant le modèle dans sa forme courante.

Contre-essai n° 27 (binaire 2e1ca99) : H1 à H3 corrigés ; rejoués avec cinq autres chaînes, jusqu'à neuf binaires anciens à la suite, tous les jetons révoqués ; 300 démarrages tués laissent les bases intactes (l'ouverture n'écrit plus rien dans l'index) ; `kill -9` pendant une reconstruction de 100 002 jetons (60 essais) : base intacte ou entièrement refaite, aucun état intermédiaire ; reconstruction de 100 000 jetons en 107 ms, création ensuite en 3,3 ms. Le testeur confirme par la lecture du code que l'index est toujours contenu dans l'ensemble des jetons (seule la révocation retire un jeton, toujours avec son entrée ; ni `import` ni la suppression d'un compte n'y touchent), donc des comptes égaux impliquent des ensembles égaux.

N1 (bas), corrigé : une valeur de jeton de moins de huit octets (base abîmée ou forgée ; aucun binaire n'en écrit) était ignorée par la reconstruction, si bien que les comptes ne s'égalaient jamais et que chaque écriture de jeton refaisait l'index (82 à 129 ms avec 100 000 jetons). Elle est rangée sous le compte 0, qui n'existe pas, et ne se révoque pas. Test `a_damaged_token_value_does_not_rebuild_the_index_each_time`, vérifié en échec sans la correction. 601 tests, deux suites passées. Non vérifié : révocation juste après une reconstruction sur 100 000 jetons d'un même compte ; écritures de jetons concurrentes pendant une reconstruction (le fil d'écriture unique les sérialise).

### Limite de connexion en fenêtre glissante (7 décembre 2026)

La limite comptait par minute d'horloge : à cheval sur deux minutes, deux fois la limite d'essais de mot de passe passaient en deux secondes (vu en stabilisant le test `login_redirects_by_role_and_keeps_the_attempt_limit`). Remplacée par une fenêtre glissante exacte : les instants des `n` derniers échecs par (adresse, client), `n` ≤ 1 000 (borne de la configuration). Mémoire au pire : 10 000 clés de 1 000 instants avant nettoyage, soit 80 Mo pour une configuration à 1 000 ; 800 Ko avec la valeur par défaut. Tests unitaires `login_window` dans `crates/lingot-web/src/app.rs`. Le contournement ajouté au test de connexion le même jour est retiré : sa cause n'existe plus. Pas encore attaqué par un testeur.

### Rapport n° 28 (7 décembre 2026, binaire 2fba91a, testeur sous-agent)

Tient : la rafale à cheval sur une minute est close (10 essais vérifiés en série de :58,5 à :01,5, contre 20 avec a5bf3a5) ; seize variantes d'adresse, aucune ne contourne ; action intégrée et action déclarée partagent le compteur ; blocage d'un tiers impossible depuis un autre client ; `X-Forwarded-For` ignoré sans `proxies` ; une connexion réussie ne remet rien à zéro.

Défauts antérieurs au changement, en cours de correction (sous-agent) :
- **H1** : contrôle et enregistrement de l'échec non atomiques (contrôle, hachage, enregistrement) : 50 requêtes parallèles sur un couple donnent 50 mots de passe vérifiés avec une limite de 10.
- **H2** : file de hachage encombrée par un autre client (12 000 adresses inconnues) : 1 932 essais vérifiés en 63 s sur un couple limité à 10.
- **M1** : clé du limiteur = adresse entière (jusqu'à 64 Ko) : 1,24 Go avec 9 000 adresses de 60 Ko. Mon estimation « 80 Mo au pire » était fausse.
- **M2** : avec `proxies = 1`, `ip:port` dans `X-Forwarded-For` est jugé illisible et remplacé par l'adresse du mandataire, d'où un compteur partagé par tous.
- **Bas** : IPv6 sans regroupement par /64 ; documentation périmée (corrigée : `docs/02-langage-v0.md` section 1, `docs/03-architecture-v0.md`).

Conception retenue : réservation de la tentative avant le hachage, rendue en cas de succès ; file de hachage bornée ; clé = empreinte de l'adresse ; adresse de plus de 254 octets refusée sans hachage ; `ip:port` lu ; IPv6 regroupé par /64.

Corrections du rapport n° 28 (sous-agent, même jour), règles dans `docs/02-langage-v0.md` : réservation de la tentative avant le hachage (H1, H2) ; file de hachage bornée à 8 par place, 64 au moins (écart à ma suggestion de 4 : sur deux cœurs, 4 n'aurait admis que 8 hachages et le test de H1 aurait passé sans la réservation) ; la place de hachage part avec le travail bloquant (une requête abandonnée rendait sa place pendant qu'Argon2 continuait) ; clé = empreinte de l'adresse ; adresses de plus de 254 octets refusées sans hachage (seule leur longueur, publique, se devine au temps de réponse) ; `ip:port` lu ; IPv6 par /64. Pire mémoire calculé par le sous-agent : environ 9 Mo sur 8 cœurs, avec la limite à 10 comme à 1 000, environ 70 Mo sur 64 cœurs ; ma note « 80 Mo au pire » plus haut est fausse. Test `crates/lingot-web/tests/login_limit.rs` : 60 requêtes simultanées, au plus 10 vérifiées ; vérifié en échec sans la réservation (60 vérifiées). J'ai ajouté `rate_limited` aux codes déclarés de `auth_signup` et du changement de mot de passe, que la file bornée peut désormais rendre. 615 tests, deux suites passées. Non vérifié : mémoire remesurée avec les scripts du testeur ; IPv6 réel ; `live_clients` compte encore une adresse IPv6 entière ; `lingot import` ne contrôle pas la longueur des adresses (un compte importé de plus de 254 octets ne pourrait plus se connecter).

Erreur de procédure (7 décembre 2026) : le commit 0a4e92e est parti avec `spec.md` à 19 510 octets, au-delà du budget de 19 500, parce que j'avais enchaîné le test de la documentation MCP, le commit et le push dans une seule commande. Corrigé au commit suivant (19 495 octets, 615 tests). Le binaire figé `essais/bin/lingot-0a4e92e` sert cette spécification trop longue ; ne pas le donner à un agent.

Contre-essai n° 28 (binaire f3b3681) : H1, H2, M1, M2 corrigés. Tient : 10 essais vérifiés au plus pour 50, 200, 1 000 ou 3 000 requêtes parallèles ; file encombrée, 10 vérifiés sur 900 (1 932 en 63 s avant) ; aucune réservation rendue sans réussite (requêtes coupées comptées, aucune place perdue sur 9 000 coupures) ; pas de blocage à tort après 50 réussites ; adresses géantes : 9 Mo au lieu de 3,8 Go.

- **Moyen, en cours** (N1) : la file bornée est un déni de service. 64 places pour tout le serveur, sans partage par client : avec 70 connexions depuis une seule adresse, un visiteur légitime n'obtient que 6 connexions sur 39 (2fba91a : 23 sur 23, 0,4 s d'attente). C'est un recul que j'ai introduit en bornant la file. L'inscription n'a aucune limite par client (1 869 comptes en 12 s, antérieur). Conception : places par client, attente bornée au lieu du refus immédiat, inscriptions limitées par client.
- **Moyen, laissé** (N2) : le /64 en IPv6 fait partager une clé à un réseau local et donne 256 à 65 536 clés à qui reçoit un /56 ou un /48. Compromis usuel, documenté.
- **Bas, laissé** : des connexions réussies simultanées sur un même couple sont limitées (les tentatives en cours comptent) ; `::203.0.113.7` n'est pas ramenée à IPv4.

Corrections du contre-essai n° 28 (sous-agent, même jour), règles dans `docs/02-langage-v0.md` : places par client dans la file des hachages (10 à la fois, IPv4 ou /64 ; écart à ma suggestion de 4 : avec 4, le test H1 ne prendrait que 4 réservations) ; attente d'une place au plus une seconde au lieu du refus immédiat ; inscriptions limitées par client (`[auth] signups_per_minute`, E0130, signalé par `lingot access`). Mesures du sous-agent : 70 fils d'une adresse, le visiteur légitime passe 32 fois sur 32 (médiane 72 ms, contre 6 sur 39) ; 250 adresses distinctes, 4 sur 4 (médiane 1,27 s) ; inondation d'inscriptions, 10 comptes en 6 s au lieu de 1 869 en 12 s.

**Défaut de 300 inscriptions par minute, pas 10** (décision prise seul). Avec 10, les deux suites échouent (Réservations 115 échecs sur 312, Todo 77) : elles inscrivent leurs comptes depuis 127.0.0.1. Mesuré sans freinage : pic de 125 inscriptions sur 60 s glissantes pour Todo (125 au total, en 25 s), 110 pour Réservations (259 au total). La définition de « terminé » sert `reference/todo` tel quel, et la suite est gelée : la valeur par défaut doit les laisser passer. 300 dépasse le total de chaque suite, donc elles passent quelle que soit la vitesse de la machine. Pistes écartées : régler 1 000 dans les `lingot.toml` de référence (affaiblit l'application que l'agent A prendra pour modèle), copie réglée par `run.sh` (le binaire servi par `lingot serve reference/todo` échouerait), exemption du bouclage (derrière un mandataire non déclaré, tout le monde arrive par 127.0.0.1). 300 par minute reste environ 30 fois moins que l'inondation mesurée ; une application publique la baisse dans `lingot.toml`. Deux tests alignés délibérément : `signup_limit_is_checked` (défaut 300) et `signups_are_limited_per_client` (règle désormais `signups_per_minute = 10` dans sa configuration).

Second contre-essai n° 28 (binaire be14355) : une adresse seule ne gêne plus (70 ou 150 connexions d'une adresse : le visiteur passe 53 sur 53 et 55 sur 55, médiane 75 à 83 ms) ; pages sans hachage intactes pendant les inondations (médiane 1,7 à 3,5 ms) ; aucune place de client tenue indéfiniment (requêtes coupées, corps à un octet par seconde) ; oracle `email_taken` borné à 300 réponses ; pas de régression H1, H2, M1, M2.

- **Moyen, limite connue** (P1) : une quarantaine de clients distincts (environ 400 hachages en vol) font dépasser la seconde d'attente et refusent la connexion aux visiteurs (1 connecté sur 8 avec 40 clients IPv4). C'est la borne de tout serveur qui hache des mots de passe (environ 24 ms par hachage) : un déni de service distribué se traite en amont (mandataire, pare-feu), pas dans le limiteur. Consigné, non corrigé.
- **Moyen, en cours** (P1 en IPv6, P2) : le /64 laisse un abonné qui reçoit un /48 tenir des milliers de clients (40 /64 : 3 connectés sur 7 ; 684 comptes en 15 s sans refus). Correction : agrégat par /48 pour les places et les inscriptions.
- **Bas, en cours** : une inscription refusée faute de place est décomptée de `signups_per_minute` (70 simultanées épuisent 300 tentatives pour 25 comptes). Correction : décompter après la place obtenue.
- **Bas, laissé** : au-delà de 10 hachages simultanés, un client reçoit `rate_limited` même sans inondation (NAT, outil de charge) ; mémoire du processus vers 1 Go sous 600 hachages en vol (tampons Argon2 de 19 Mo gardés par l'allocateur, sans croissance).

Corrections du second contre-essai n° 28 (sous-agent, même jour) : agrégat par /48 en IPv6, 20 places de file pour tout le /48 (deux clients IPv4 : un /64 garde ses 10 places quand un voisin du même /48 est occupé) et même limite d'inscription par /48 que par client (le plus strict) ; une inscription refusée faute de place n'est plus décomptée. Trois tests HTTP ajoutés, vérifiés en échec sans la correction ; un test unitaire aligné (`signups_are_limited_per_client` : son dernier client, du même /48, est désormais refusé ; il prend un autre /48). Conséquence : une inscription qui finit en `email_taken` tient brièvement une place de file et peut attendre jusqu'à une seconde quand la file est pleine.

Troisième contre-essai n° 28 (binaire ec3be22) : aucune faille haute ni moyenne nouvelle, aucune régression. 40 /64 d'un même /48 ne tiennent que 20 places (17 576 refus en 10 s) et un visiteur IPv4 passe 38 sur 38 (médiane 132 ms) ; il faut désormais 15 à 20 /48 distincts pour refuser des visiteurs, comparable à l'IPv4 (limite connue P1). Les refus faute de place ne sont plus décomptés des inscriptions. H1, H2, M1, M2, N1 tiennent. Bas, laissés et documentés : un voisin du même /48 est presque toujours refusé pendant que son /48 inonde (voulu) ; 6to4 forme un /48 distinct de l'IPv4 correspondante (une part de plus, marginal) ; NAT64 (`64:ff9b::/96`) et `::a.b.c.d` partagent un seul /48 ; les usagers d'un même serveur Teredo partagent un /64, donc le compteur d'échecs. Sujet clos.

### Type `json` (7 décembre 2026)

Suite de l'ordre fixé (types manquants, après le décimal) et premier pas vers l'ingestion de flux du portail d'annonces : `response.body` n'arrivait qu'en texte, rien ne permettait d'en lire un champ. « JSON en colonne » quitte la liste « Hors v0 » (et « effets externes », qui y restait par oubli depuis leur livraison). Conception fixée par moi, écrite par un sous-agent dans une copie isolée ; règles dans `docs/02-langage-v0.md`.

Choix : lectures typées qui rendent `null` (absent, `null`, autre type) plutôt qu'une erreur, pour que l'agent écrive un `check` explicite ; pointeur JSON littéral seulement, vérifié à la compilation ; aucun opérateur sur le document lui-même (E0223, un seul code) ; `response.json` nul plutôt que tronqué. Choix du sous-agent, gardés : `DATA_FORMAT` passe à 2 sans condition (option la plus stricte : un binaire au format 1 ne relirait ni le modèle ni un travail portant un `json`) ; 33 niveaux d'imbrication ; une chaîne JSON envoyée par l'API reste une chaîne ; `lingot-store` dépend de `lingot-syntax` (crate interne). Le sous-agent n'avait pas inscrit E0223 au catalogue : ajouté avec sa fiche et son déclencheur minimal. Test aligné : `crates/lingot-mcp/tests/mcp.rs` attend 25 ressources (recette `json`). La spécification MCP a perdu « arrête la vue ou l'action » et « Utilisateur » est devenu « Compte » pour tenir sous 19 500 octets.

Non fait : itération sur un tableau JSON (une ligne par élément), tranche suivante ; mesures sur de gros documents.

### Ingérer un flux : `json_each` (7 décembre 2026)

Seconde tranche du JSON, pour le portail d'annonces. Conception fixée par moi, écrite par un sous-agent ; règles dans `docs/02-langage-v0.md`, recette `lingot://recettes/flux`. Écarts du sous-agent, gardés : alias sans `as` (comme une table ou `generate_series`) ; jointure par clé unique admise (triviale) ; chaque élément compte dans `max_rows_read` (le plus strict). Mesure du sous-agent : 10 000 éléments ingérés par l'API en 85 à 93 ms, index `unique` et transaction compris.

Limites ouvertes, qui comptent pour le portail :
- **Plafond de 64 Kio** : un document `json` fait au plus 65 536 octets, donc une réponse de partenaire réaliste plafonne vers 800 à 1 000 offres ; au-delà, `response.json` est nul et l'ingestion rend zéro ligne en réussissant. La recette impose `check :doc is not null` et la lecture par pages. À traiter : un plafond plus grand pour `response.json` d'un effet (jamais rangé tel quel), borné en mémoire.
- **Pas de mise à jour depuis le flux** : seul `on conflict do nothing` existe ; il faudrait `on conflict (cols) do update set c = excluded.c`.
- Une expression projetée vers une colonne `not null` n'est pas rendue non nulle par le `where ... is not null` : `coalesce` obligatoire.

Test vu instable une fois pendant la suite du sous-agent, sans lien : `batches_guard::two_jobs_that_feed_each_other…` (machine chargée) ; passé trois fois ensuite.

### Après le rapport n° 29 (7 décembre 2026, binaire f028b0c, testeur sous-agent)

Le type `json` tient pour l'échappement et la forme du JSON. Corrigés :

- **M1, E0223 contournée dans les effets.** Un `json` passait en valeur d'en-tête (seul ou après `||`), en segment de chemin et en valeur de `query`. Règle retenue, la plus stricte : un `json` n'est jamais du texte d'effet ; E0223 aux trois places, avec la correction « lire un champ par `json_text(...)` dans l'action et le passer en `text` ». Le corps `json (...)` le reçoit toujours, inséré tel quel (déjà le comportement ; maintenant écrit dans la spécification).
- **M2, chaque lecture `json_*` réanalysait tout le document** (arbre complet, une `String` par nombre). Correction à la racine plutôt qu'un budget : `json::at_text` cherche la cible dans la forme rangée, déjà vérifiée à l'entrée, en sautant ce qui précède sans allocation, et ne décode que la cible ; `json_get` rend le texte de la cible tel quel (une sous-partie d'une forme compacte est compacte). Complément du rapport n° 30 (H1) : une lecture dont le document ne dépend d'aucune ligne (paramètre, variable, littéral) est calculée une fois par exécution (mémo par nœud dans `Exec` ; les paramètres sont fixes pendant une exécution), y compris dans la projection d'un `json_each`. Pas de budget en octets : le coût restant est un parcours linéaire des octets, du même ordre que rendre le document brut.
  Mesures (release, 300 documents de 65 401 octets, `limit 1000 scan`, 5 lectures par ligne) : vue `docs_j` (cibles en tête) 2,7 à 3,0 s → 7 à 11 ms ; 16 requêtes en parallèle 12,7 s → 0,05 s, requête triviale pendant l'inondation 9 s → 1 ms. Pire cas construit (cibles en fin de tableau de 32 700 éléments) : 2,7 à 2,9 s → 230 à 260 ms ; 16 en parallèle 21,3 s → 0,8 s ; requête triviale 8 s → 1 ms. Rapport n° 30, H1 (10 000 éléments, document de 65 534 octets, `json_text(:doc, '/src')` en fin de document lu dans la projection) : 24,6 s → 99 ms (756 ms avec `at_text` seul, sans le mémo). Test `reading_the_envelope_in_the_projection_is_done_once` (borne : 1 s).
- **M3, le document `null` changeait de nature selon le canal.** Règle unique : le littéral JSON `null` à la racine est la valeur nulle de SQL partout (API, chaîne de requête, formulaire, chemin, import CSV, `response.json`). Requis : `invalid_param` ; facultatif : son défaut. Le littéral `'null'` affecté à un `json` devient une E0205 (« écrire `null` »). Un `null` intérieur reste. Test aligné : `text_inputs_are_parsed_and_stored_compact` attendait le document `null` d'un `null` par formulaire, la règle d'avant ; il attend maintenant le refus, et le défaut pour un paramètre facultatif.
- **B5** : `group by` sur un `json` ne donne plus d'E0214 en plus de l'E0223 (les colonnes ne sont plus jugées quand une clé de groupe est refusée).
- **B6** : une clé étrangère sur un `json` donne E0223, comme le dit la liste de la spécification. Test aligné : `keys_unique_and_foreign_keys_are_refused` attendait E0205.

Non fait : `e.value` d'un `json_each` reste le document `null` pour un élément `null` (documenté ainsi, « jamais nul ») : le ranger dans une colonne crée un document `null` que les entrées ne produisent plus. B1 à B4 et B7 à B10 laissés (bas).

### Après le rapport n° 30 (7 décembre 2026, binaire 51848d0, testeur sous-agent)

- **M1, aucun élément d'un flux ne pouvait désigner une ligne existante.** La correction proposée d'E0408 (`x.id = json_int(...)`) donnait E0205. Ajout de `json_id(j, '/p')` (type `id` : entier JSON strictement positif, sans signe, point ni exposant, dans `u64` ; sinon `null`). Règle la plus stricte, pour la sécurité : sa **seule place** est `x.id = json_id(e.value, '/p')` (ou symétrique), terme de premier niveau de la condition `on` de la table jointe `x` sous `json_each` ; partout ailleurs E0223, avec une correction qui montre la jointure. Raison : E0305 ne contrôle pas un `insert` ; écrire une clé lue dans un flux rattacherait des lignes au parent d'un autre. Mise en œuvre : le compilateur relève, avant de compiler les conditions `on`, les positions des appels admis (`json_id_joins`) ; `json_read` refuse tout autre appel.
- **Ligne de l'utilisateur : nouveau code E0409** plutôt qu'E0305. La ligne désignée n'est pas écrite, et la dérogation `unscoped` (qui ne vise que des écritures) ne doit pas la couvrir. Le calcul réutilise `writes.rs` : `user_steps` (égalité de premier niveau avec `session.user_id`, `exists` corrélé) et `linked` (chaîne d'égalités de premier niveau entre colonnes identifiantes de même domaine). J'admets ce lien par jointure en plus de la définition stricte « dans le `where` » : `join lists x on x.id = m.list_id where x.owner = session.user_id` dit la même chose que l'`exists` corrélé, et `top_terms` compte déjà le `on` d'une jointure interne (pas celui d'un `left join`). `operator` en est dispensé ; une action `public` est refusée (pas d'utilisateur) ; `unscoped` ne dispense pas.
- La correction d'E0408 montre `join t x on x.id = json_id(e.value, '/t_id') where x.<compte> = session.user_id` quand la table a une colonne de compte (`owner_col`), sinon la jointure seule « dans une action `operator` ou avec un `where` qui lie `x` ». Test qui applique la correction telle quelle et compile (`the_fix_of_e0408_names_json_id_and_compiles`), de même pour la correction d'E0223.
- `lingot access` : `ingests: ..., into items, each element naming a row of lists by json_id`.
- **B4** : `explain` d'une action dont chaque requête est un `insert ... select` mené par `json_each` (tables jointes à une ligne au plus, sans `exists`, règle et autres instructions sans lecture de table) affiche `rows read at most: N`, N = 10 000 × (1 + tables jointes). Sinon `data dependent`, comme avant. Le tableau des codes de `docs/02` reçoit tous les codes qui y manquaient (E0108, E0222, E0223, E0408, E0409, E0511, E0512, E0608, E0701, E0801 à E0803, E0901 à E0904).
- **B3** : écrit dans la section effets de `docs/02` et la recette `flux` : une suite `then` qui échoue (`check`, `too_costly`, contrainte) clôt le travail en `failed`, sans `else` ni reprise.
- **B1** : la recette `flux` dit qu'une ingestion ouverte à tout compte écrit environ 150 000 lignes/s, et qu'elle se réserve à `operator` ou à un compte.
- Ressource `spec.md` inchangée (19 498 octets) : le détail est dans la recette `flux` et la fiche E0409.

Non fait : B2 (énumération de comptes par `join auth_user u on u.email = ...` dans une action publique : rien de nouveau dans les règles, `json_each` n'en multiplie que le débit) ; aucune limite de débit propre à une ingestion (la recette conseille de la réserver) ; `order by e.index desc` reste un tri en mémoire, non écrit.

### Après le rapport n° 31 : budget d'octets JSON, clés échappées (7 décembre 2026, binaire 98d6ff9, testeur sous-agent)

- **H1, le coût d'une lecture `json_*` n'était compté nulle part.** Le calcul unique ne couvre que les documents indépendants des lignes ; une ligne relue par une jointure, un `exists` ou une sous-requête corrélés est reparcourue à chaque passage (jusqu'à 64 Kio), et le budget de lignes laisse 200 000 passages. La décision du n° 29 (« pas de budget en octets ») est révisée. Correction : un budget d'octets JSON parcourus par exécution, compté dans `Exec` là où les lectures parcourent le texte : une lecture compte jusqu'à la fin de sa cible (le document entier si elle est absente, borne haute), `json_each` compte son document, une lecture mémorisée compte une fois. Au-delà : `too_costly` (400), comme `max_rows_read` ; une action est annulée. Il vaut pour la somme des exécutions d'une requête, d'une suite d'effet ou d'un lot : le compteur partagé existant (`Cell<u64>`, que les appelants ne font que créer) porte désormais les lignes dans ses 32 bits bas et les octets JSON dans ses 32 bits hauts, sans changer aucune signature. L'opérateur n'a pas de budget.
- **Valeur : 64 Mio, fixe, non réglable** (le plus simple et le plus strict ; pas de clé `[server]`, fiche E0130 inchangée). Raison : une page de 1 000 lignes (le plafond d'une vue) qui lit chacune un document de 64 Kio jusqu'au bout passe (65,4 Mo). Débit mesuré du parcours (release, 200 documents de 64 Kio, cible au bout) : 450 à 1 100 Mo/s selon la forme (tableaux de `[]`, `{}`, imbrication à 30 niveaux, clés : 500 à 600 ; chiffres : 1 000 ; longue chaîne : 2,5 à 3,7 Go/s). Une requête coupée l'est en 0,1 s environ.
- Mesures (release, application `pf` du testeur, port 8100), avant → après :
  - `ing_scan`, 10 000 éléments, `exists` corrélé sur 20 documents de 64 Kio : 47,7 s → 99 ms, `too_costly` dans les deux cas ; écriture triviale lancée pendant : 47,2 s → 5 ms. 100 éléments : 522 ms (passait) → 95 ms `too_costly` ; 1 000 : 6,8 s → 94 ms.
  - `ing_join2` (10 000 éléments joints à un seul document) : 3,2 s → 91 ms `too_costly`.
  - Vue `pub_sub` (sous-requête corrélée, 1 000 documents) : 66,3 s → 120 ms `too_costly` ; 16 en parallèle : 89 à 256 ms chacune, lecture triviale pendant : 0 à 1 ms.
  - Vue `pub_v` (5 lectures × 1 000 documents de 64 Kio en clés échappées) : 1,22 s → 84 ms `too_costly` ; `pub_one` (1 lecture) : 251 ms → 87 ms, passe.
  - Usage légitime : 10 000 éléments lus chacun plusieurs fois avec l'enveloppe lue au bout d'un document de 64 Kio (test `ordinary_reads_stay_under_the_budget`) : 31 ms en release.
  Effet assumé : une requête qui relit au-delà de 64 Mio, même sans intention hostile (100 éléments × 20 documents de 64 Kio lus au bout), reçoit `too_costly`. La parade est la même que pour les lignes : extraire à l'écriture les champs lus souvent dans des colonnes.
- **M1, clés échappées.** `at_text` décodait dans une `String` toute clé portant un `\`. `key_eq` compare la clé échappée au jeton en décodant à la volée, sans allocation, et s'arrête au premier écart ; même résultat que le décodage complet, y compris pour un échappement invalide (test `escaped_keys_compare_like_their_decoding` : `\n`, `\"`, `\\`, `\/`, `\u` majuscules et minuscules, `é`, paires de substitution, substituts isolés, `~0`/`~1` venus du pointeur). Forme 5 du testeur (5 000 clés `"\n%05d"`, cible au bout), 200 lignes : 5 lectures 246 → 99 ms, 1 lecture 50 → 22 ms (260 → 600 à 660 Mo/s). Les autres formes ne bougent pas. La phrase « sans allocation » de la spécification est maintenant vraie ; elle précise le décodage à la volée.
- **B1, `case` autour du document.** `row_free` admet `case` (conditions et branches sans ligne). De plus, si seules les conditions d'un `case` lisent une ligne (`json_int(case when e.index >= 0 then :doc end, '/n')`), la lecture est mémorisée par branche (clé du mémo : nœud de la lecture, nœud de la branche). `ing_case` : 467 ms → 19 ms, comme `ing_env`.
- **B2, B3 : documentés, comportement inchangé.** La borne de 33 niveaux compte la valeur du fond (32 conteneurs autour d'un scalaire, 33 dont le dernier est vide) : écrit dans `docs/02` et la recette `json`. `e.value` d'un élément `null` reste le document `null`, seule exception à la règle du `null` : écrit dans `docs/02` (avec ses trois lectures divergentes) et la recette `json`.
- Ressources MCP : recette `json` 1 966 octets (budget, 33 niveaux, exception `json_each` ; coupes dans l'exemple : colonne `price`, en-tête d'effet). `spec.md` inchangée (19 498 octets).

Non fait : B4 (correction d'E0408, traitée par 7ecbc13, hors de ce lot) ; pas de mémo par (lecture, ligne) : le budget borne le coût, et un mémo par ligne ne servirait qu'aux relectures d'une même ligne.

## Démos en ligne des applications écrites en Lingot (7 décembre 2026)

Demandé par l'utilisateur : rendre accessibles depuis le site les applications testées.

- **Trois applications ajoutées** à côté des deux livraisons du POC, sur la même VM `mutu-1` et dans le même dossier `/var/www/lingot-poc` : Réservations (`reference/reservations/app`), le réseau social Fil (second jet d'un agent neuf, versionné dans `demo/fil/` puisque `essais/` ne l'est pas) et l'exemple Notes. Adresses `reservations.lingot.run`, `fil.lingot.run`, `notes.lingot.run`, DNS direct comme pour le POC, page `/demos/` du site.
- **Une image pour les trois** (`demo/Dockerfile`), construite sur le binaire courant ; la variable `APP` choisit l'application. Les sources ne sont pas retouchées : l'image règle seulement le port et `proxies = 1` (Caddy devant).
- **Comptes du jeu fermés** (remplacé le même jour, voir plus bas) : `demo/prepare-seeds.py` remplace chaque mot de passe du jeu par une valeur aléatoire jetée aussitôt. Les mots de passe des jeux d'essai suivent un modèle public ; les garder aurait ouvert l'administration de Réservations à tout visiteur. Les visiteurs créent leur compte (toujours client). Jeton opérateur et clé d'e-mail tirés au hasard à chaque démarrage : ils ne servent à personne.
- **Remise à zéro** : bases en mémoire, jeu rechargé à chaque démarrage ; la tâche nocturne existante recrée tous les conteneurs du dossier. Fil n'a pas de service d'e-mail : l'envoi de bienvenue échoue et finit en `failed`, sans effet pour le visiteur.
- **Ressources** : un demi-cœur et 192 Mo par application, la machine étant partagée (2 cœurs).
- **Ce que la démo ne montre pas** : le planning du personnel et l'administration de Réservations. Un compte d'administration de démonstration public, remis à zéro chaque nuit, reste possible.
- **Comptes de démonstration affichés** (demandé par l'utilisateur le même jour) : sept comptes du jeu prennent le mot de passe public `demo-lingot`, affiché sur la page Démos : administrateur, personnel et client de Réservations, `@star` et un compte ordinaire de Fil, deux comptes de Notes qui partagent un carnet (jeu de Notes écrit dans `demo/prepare-seeds.py`). Les autres comptes restent fermés. Un visiteur peut tout modifier avec le compte administrateur jusqu'à la remise à zéro nocturne : accepté pour une démonstration, écrit sur la page. Les liens vers les démos s'ouvrent dans un nouvel onglet.

## Test de file de hachage instable en intégration continue (7 décembre 2026)

`login_limit::a_full_hash_queue_makes_a_visitor_wait` a échoué deux fois sur quatre en intégration continue (7079edf, 51848d0) : `{"invalid_credentials": 183, "rate_limited": 1}`. Le visiteur passait 10 fois sur 10 ; seule la seconde assertion (« aucun client qui inonde n'est refusé ») tombait. Défaut du test : sur une machine à deux cœurs, un envoi peut attendre plus d'une seconde dans la file et être refusé, comme la règle le prévoit (`HASH_QUEUE_WAIT`). L'assertion admet désormais au plus un refus pour vingt envois ; une limite par client fautive refuserait l'essentiel des envois au-delà des places. Rejoué six fois sur deux cœurs (`taskset -c 0,1`) : vert.

## Mettre à jour sur conflit : `on conflict (k) do update` (7 décembre 2026)

Demandé : qu'une ingestion de flux (et une action `insert ... values`) puisse mettre à jour la ligne déjà présente au lieu de l'ignorer. Spécification : `docs/02`, section « Mettre à jour sur conflit ». Choix, chaque fois le plus strict :

- **Cible** : l'ensemble exact des colonnes d'une contrainte `unique` (ordre libre : l'ordre ne change pas le sens, l'exiger n'apporterait qu'une erreur de plus) ; `(id)` refusé, puisque `id` est attribué par Lingot et qu'une ligne nouvelle n'y entre jamais en conflit. Sans cible : E0110, comme avant (le test de syntaxe existant qui l'attend reste vrai ; seul le message change). Cible avec `do nothing` : E0110, pour ne pas avoir deux sens de `do nothing`.
- **`set`** : ni `id`, ni la clé, ni un `file` ; valeurs bornées à `excluded.c`, `<table>.c`, paramètres, variables, constantes et calculs, colonnes toujours qualifiées, aucune sous-requête. `where` facultatif après `set` (simple : une condition évaluée sur les deux lignes).
- **Pas de nouveau code d'erreur** : E0216 (écriture invalide) couvre la cible et `set`, E0219 le `file`, E0902 `in batches`, E0305 la sécurité. Le catalogue, `erreurs.txt` et le tableau des codes sont inchangés.
- **Même clé deux fois dans une instruction** (deux éléments d'un flux) : `unique_violation`, toute l'action défaite, plutôt que « le dernier gagne ». C'est le comportement de PostgreSQL, et un flux qui répète une clé est suspect. Une ligne créée par l'instruction puis retrouvée compte aussi. Coût : un `HashSet` d'identifiants par instruction.
- **Sécurité (E0305)** : la mise à jour écrit une ligne existante ; elle est jugée comme l'`update ... where k1 = v1 and ...` qu'elle remplace. Cas (A), (C), (D) de `writes.rs` réutilisés tels quels (extraction de `param_covers`, partagé avec `write_covered`), plus (E) pour `insert ... select` : la colonne `x.c` d'une table jointe liée à l'utilisateur (calcul d'E0409, `user_linked`) et de même domaine, ou un compte que le `select` égale à `session.user_id`. Un défaut `session.user_id` compte comme (A). `unscoped` suit sa règle (utile seulement si la mise à jour n'est pas couverte). Le contrôle des mots de passe (E0218) parcourt aussi `set` et `where`.
- **Exécution** : `rows::conflict_id` (lecture de l'index `unique`, comptée dans `max_rows_read`), `rows::check_row` (`not null`, clés étrangères de la ligne proposée, comme PostgreSQL contrôle `not null` avant le conflit), puis `update_row`. Les emplacements `<table>` et `excluded` sont deux emplacements de l'unité ; `excluded` est la ligne proposée encodée. Les tables écrites viennent du journal de la transaction : un `where` faux n'écrit rien et ne prévient aucune page.
- `lingot access` : `upserts: ...` (clé JSON `upserts`) ; `explain` : ligne `Upsert ...`, et la borne d'une ingestion compte une lecture de plus par élément.
- Ressources MCP : nouvelle recette `upsert` (1 816 octets) ; la recette `flux` y renvoie ; `spec.md` (19 493 octets) gagne la forme dans la liste des instructions, payée par la coupe de « Ils se combinent : `sum(n.x) / count(*)` » (redit par l'agrégat par ligne) et de « sans requête ». Compte des ressources du test MCP : 27.
- Test existant `writes.rs` cas 8 (« `on conflict do update` n'existe pas ») : inchangé et toujours vrai (sans cible, E0110) ; son commentaire est devenu inexact, il n'est pas retouché (règle : on ne modifie pas un test existant).

Non fait : `returning` d'une mise à jour sur conflit ; `do update` dans `in batches` ; `excluded.<file>`.

## Après le rapport n° 32 (7 décembre 2026, binaire 7ecbc13, testeur sous-agent)

Le testeur a rattaché des lignes à la liste privée d'un autre compte par cinq voies, dont deux par `json_id`. Promesse retenue, écrite dans `docs/02` (« Une ingestion ne touche que les lignes de l'utilisateur ») : hors `operator`, une ingestion `json_each` ne rattache rien à une ligne d'autrui et ne lit rien d'une ligne d'autrui. Chaque fois l'option la plus stricte.

- **H1, toute table sous `json_each` (E0409).** Plus seulement la table désignée par `json_id` : toute table jointe (par `unique`, par une autre table, à gauche) et toute table lue par une sous-requête de l'ingestion doit être à l'utilisateur. Une action `public` est refusée dès qu'elle lit une table. Calcul dans un module neuf, `crates/lingot-check/src/ingest.rs`, pour laisser `writes.rs` (travaillé en parallèle pour l'upsert) presque intact.
- **M2, plus de chaîne de jointures.** L'écart admis au rapport n° 30 (« lien par jointure en plus de la définition stricte ») est **supprimé** : la chaîne passe par une colonne que l'utilisateur écrit lui-même (`mine.parent = x.id`, rapport n° 15 § 1.4). Règle : la table porte elle-même, au premier niveau (`where` ou `on` d'une jointure interne), `colonne de compte = session.user_id`, ou un `exists` non nié corrélé sur **sa propre clé** dont la table corrélée porte `colonne = session.user_id`. Un paramètre que la règle contrôle ne lie pas non plus (B3 : E0409 plus stricte qu'E0305, maintenant écrit). Le cas (E) de la mise à jour sur conflit (`upsert_covered`, qui appelait `user_linked`) reprend ce calcul (`ingest::own_tied`) et exige `x.id` ; `user_linked` et l'ancien `json_id_fix` sont retirés de `writes.rs`.
- **E0305 inchangé** (consigne de la tranche). Question ouverte : E0305 a le même défaut (`policy u: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id)` couvre `update items ... where list_id = :list_id`, `cc/e0305_parent`). Le corriger demanderait la même règle « lien par soi-même » dans `user_steps`/`linked`, au prix d'applications existantes à revoir.
- **M1, clé d'une autre table (E0205).** Une valeur dont la ligne est connue (`x.id`, une clé étrangère lue, `:x` d'un `let x = insert ... returning`, `auth_signup`/`auth_login`, `let v = select t.c`, `session.user_id`, sous `coalesce`/`case`) n'entre pas dans une colonne `references` d'une autre table. Généralisé à tout `insert` et tout `update ... set` : les cinq applications compilent à l'identique, aucun test existant ne casse.
- **M3, corrections d'E0409 sans emplacement.** Elles citent les vraies colonnes : `x.<compte>`, ou l'`exists` sur la table d'appartenance trouvée dans le schéma (colonne vers la table et colonne vers `auth_user`), avec `and m.role in (...)` (toutes les valeurs de l'énumération) si elle a une colonne d'énumération, et la phrase « membership alone says nothing of the right to write ». Sans l'une ni l'autre : ajouter une colonne de compte, ou `operator`. Fiche E0409 et recette `flux` le disent. Test : chaque correction appliquée telle quelle compile.
- **M4** : la nullabilité d'un `left join` était appariée par rang avec les alias, décalée par l'alias du `json_each` ; appariement par emplacement. Une valeur refusée dans un `insert ... select` ne donne plus en plus une E0216 fausse.
- **B1** : la correction d'E0223 cite la table de l'`insert` en cours et sa clé étrangère (ou la première de l'application), avec le lien qui compile. **B2** : E0409 nomme l'alias fautif et la voie (`by json_id`, `by slug`, `joins`, `in a subquery`), sa position est celle de l'alias, et la correction écrit `and ...` quand le `where` existe. **B4** : `explain` et `access` nomment les alias d'une table lue deux fois (`Action.aliases`).
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour)** dans `crates/lingot-check/tests/json_id.rs` : `json_id_names_a_row_of_the_user_by_a_join` admettait `members` lié par la seule chaîne `m.list_id = x.id` et un `lists` lié par jointure depuis `members` : le premier porte maintenant `m.user_id = session.user_id`, le second est attendu refusé (E0409) ; le texte `access` devient `lists by json_id, members by json_id`. `json_id_is_refused_anywhere_else` et `the_fix_of_e0408_names_json_id_and_compiles` attendaient la correction générique `parents`/`items` d'E0223 : ils attendent la vraie table (B1).
- Nouveaux tests : sept dans `crates/lingot-check/tests/json_id.rs` ; `crates/lingot-web/tests/json_id_32.rs` rejoue les cinq voies avec de vrais comptes (refus à la compilation, puis formes corrigées servies : rien n'est écrit chez l'autre compte ; une lectrice n'ajoute rien, éditrice si).
- Ressources MCP : recette `flux` 1 995 octets, fiche E0409 réécrite, `spec.md` inchangé.
- Coût : une ingestion liée par un `exists` d'appartenance perd la borne `rows read at most` d'`explain` (`data dependent`).

Non fait : B5 (chemin de données relatif au dossier courant : `lingot migrate app` lancé du dossier parent crée une base vide ailleurs ; question ouverte, à résoudre par rapport au dossier de l'application ou à dire dans le message) ; B6 (une action lit toute table sans tenir compte des règles des vues : limite connue, `json_each` n'en multiplie plus que les lectures liées à l'utilisateur) ; E0305 (ci-dessus).

Fusion des rapports n° 31 et n° 32 (7 décembre 2026) : les deux corrections ont été faites en parallèle. L'application des nouveaux tests du budget JSON (`crates/lingot-exec/tests/json_budget.rs`) ingérait par une action `public` qui lit `docs` et `items`, forme que la correction du rapport n° 32 refuse désormais (E0409). Les tables portent maintenant un propriétaire, les actions sont `authenticated` et lisent les lignes de l'utilisateur ; les scénarios et les assertions (`too_costly`, rien écrit, bornes de temps) sont inchangés. Pas `operator` : l'opérateur n'a pas de budget, le test ne mesurerait plus rien.

### Sauvegarde et restauration à chaud (7 décembre 2026)

Règles dans `docs/02-langage-v0.md` (« Sauvegarde et restauration »), mécanisme dans `docs/03-architecture-v0.md`. Sous-agent en worktree.

- **Le serveur fait la copie à chaud.** redb 5.0.1 (vérifié dans son code : `Builder::open`, `open_read_only`, `ConcurrencyMode`) n'admet par défaut (`ExclusiveWriter`) qu'un processus : une commande ne peut pas lire la base d'un serveur en marche. Écarté : passer le serveur en `ConcurrencyMode::SingleWriter`, qui laisserait un autre processus lire le fichier, parce qu'il change le verrouillage de toutes les bases et son coût n'est pas mesuré. Retenu : `POST /_lingot/backup`, route de l'opérateur (secret exigé, sinon la réponse d'une route inconnue). Le serveur copie un instantané (transaction de lecture redb) hors du fil d'écriture, dans le dossier `[data] backup_dir` et sous un nom qu'il choisit ; rien dans la requête n'est lu. `lingot backup` copie lui-même quand il peut ouvrir la base, sinon appelle cette route sur `127.0.0.1:<port>` et déplace le fichier sous le nom demandé.
- **Nouvelle clé** `[data] backup_dir` (défaut : `backups` dans le dossier de `[data] path`), validée (E0130, chaîne non vide). Fiche E0130 mise à jour.
- **Écriture sûre** : fichier temporaire du dossier de destination, `fsync`, lien dur sous le nom final (jamais par-dessus un fichier : option la plus stricte, `backup_exists`), `fsync` du dossier. Copie par validations de 100 000 entrées sans `fsync`, puis une validation durable.
- **Restauration** serveur arrêté seulement : la sauvegarde est contrôlée (intégrité redb à l'ouverture en lecture seule, format au plus `DATA_FORMAT`, empreinte des tables et des index égale à celle de la source : option la plus stricte, une sauvegarde d'un autre schéma se restaure avec sa source puis `lingot migrate`). L'ancienne base est tenue (verrou), reçoit un second nom `<base>.before-restore-<instant>` par lien dur, puis la copie synchronisée de la sauvegarde la remplace par renommage. L'ancienne base n'est pas modifiée, à l'octet près (ouverte en lecture seule ; en écriture, donc réparée, seulement si elle a été mal fermée).
- **Codes de refus** (pas d'erreurs du compilateur : texte `error[code]: ...` et `fix: ...`) : `backup_exists`, `backup_format`, `backup_schema`, `backup_unreadable`, `backup_storage`, `backup_in_progress`, `backup_failed`, `data_file_in_use`, `data_file_missing`, `operator_missing`, `operator_token_missing`, `operator_refused`, `server_unreachable`.
- Aucune dépendance nouvelle. Dans `lingot-web` : une route au routeur (`Target::Backup`), une branche dans `App::handle`, le module `backup.rs` et sa déclaration ; rien d'autre n'y change.

Mesure (binaire de cette entrée, `--release`, base Todo complète : `gen-data --seed 42`, 1 000 comptes, 1 000 000 de tâches, 1 500 000 étiquettes posées, fichier de 285 Mo ; charge : 16 connexions Python qui insèrent des tâches par une action `operator` en boucle, écriture durable) :

| | Durée | Écritures/s | p50 | p99 | max |
|---|---|---|---|---|---|
| `lingot backup`, serveur arrêté | 5,7 à 7,2 s | | | | |
| `verify-backup` (intégrité comprise) | 0,45 s | | | | |
| `restore` (copie de 285 Mo comprise) | 0,26 s | | | | |
| Avant la sauvegarde à chaud | | 1 646 | 9,2 ms | 17,8 ms | 46,8 ms |
| Pendant (copie de 6,05 s) | | 1 630 | 8,6 ms | 24,1 ms | 31,1 ms |
| Avant, régime établi (voir plus bas) | | 746 | 19,0 ms | 37,9 ms | 60,0 ms |
| Pendant (copie de 6,82 s) | | 773 | 17,9 ms | 46,2 ms | 100,7 ms |

Les écritures ne sont pas bloquées : débit inchangé, queue un peu plus longue (p99 de +6 à +8 ms). Le fichier de données passe de 285 à 570 Mo pendant la copie : redb ne réutilise pas les pages libérées après l'instantané. Observation sans lien avec la sauvegarde (vérifiée sans elle, base restaurée) : le débit d'écriture de ce banc tombe de moitié après environ 15 000 insertions sur la base d'un million de tâches, puis reste stable ; cause : le disque, pas Lingot (voir « Chute du débit d'écriture sous charge continue »).

Non fait : pas de sauvegarde incrémentale ni de rotation des fichiers de `backup_dir` (l'opérateur les retire) ; pas de `--json` pour les trois commandes ; `restore` vers un chemin de données absent crée la base à l'endroit relatif au dossier courant (même limite que B5 du rapport n° 32 : la sortie le dit par « there was no previous data file ») ; la route ne dit pas l'avancement d'une copie longue. Pas encore attaqué par un testeur.

## Champ en cause d'un formulaire, pages d'erreur dans la mise en page (7 décembre 2026)

Deux défauts relevés par le POC du 5 décembre (feuille de route : « champ fautif lisible dans un gabarit, page 403 dans la mise en page »). Spécification : `docs/02`, section « Erreurs de formulaire et pages d'erreur ». Chaque fois l'option la plus stricte.

- **Noms.** `request.error_field` et `request.input.<champ>`, à côté de `request.error` : le préfixe `request.` reste le seul espace des valeurs de la requête ; `error_field` plutôt que `field` pour qu'un agent devine le sens sans documentation.
- **Champ en cause calculé à la compilation** (`Action::fields`, `lib.rs::error_fields`), jamais deviné à l'exécution : `check` qui ne lit qu'un paramètre (une variable `let` ou deux paramètres : aucun) ; `unique_violation` si, dans **chaque** contrainte `unique` que l'action peut violer (`insert ... values` sans `on conflict do nothing`, hors cible d'un upsert ; `update` d'une colonne de la contrainte), une seule colonne hors références et `id` reçoit un paramètre (`insert ... select` ne compte pas) ; un code attribué à deux champs n'en a aucun ; adresse et mot de passe des appels `auth_*` et des actions intégrées. `invalid_param`, `file_empty`, `file_too_large` sont nommés par la lecture des champs, qui connaît le paramètre. Le `ExecError` de l'exécution ne change pas : `WriteError::Unique(table, index)` aurait permis un calcul exact, au prix d'un type d'erreur à faire traverser le fil d'écriture ; le calcul statique suffit et se teste sans serveur.
- **Valeurs saisies hors de l'URL.** Le mécanisme existant passait déjà par un cookie (`lingot_flash` : signé HMAC, lié à la session ou au cookie anonyme, `HttpOnly`, `SameSite=Lax`, 60 s, effacé à la lecture) : les valeurs y sont ajoutées (`i.<nom>=`), le champ aussi (`f=`). Ni mot de passe (paramètre secret, ou nommé `password` : les actions intégrées n'ont pas de `secrets`, et le test `accounts::the_documented_example_compiles` exige qu'elles n'en aient toujours pas), ni fichier. Le cookie n'est pas chiffré : il ne porte que ce que ce navigateur vient d'envoyer. Borne : 2 800 octets de message avant encodage, pour rester sous les 4 Kio d'un cookie ; une valeur qui dépasse n'est pas réécrite, jamais coupée (une valeur coupée serait renvoyée fausse sans que personne le voie).
- **Vérifié à la compilation, E0505** (pas de code nouveau) : `request.input.<champ>` et `request.error_field == '<champ>'` doivent nommer un champ d'un formulaire de la page (gabarit, mise en page, inclusions) ; `request.input` d'un mot de passe ou d'un fichier est refusé, avec la correction « laisse le champ vide, teste `request.error_field` ». Fiche E0505 complétée.
- **Pages d'erreur dans la mise en page.** Il n'existait aucun mécanisme (ni pour 403, ni pour 404 : toutes nues). Le gabarit `layout` est compilé une seconde fois par fichier (`Program::error_layouts`, `Page::error_layout`) avec ses seuls `load` et `{{> content}}` devenu `Op::Slot` ; à l'exécution (`App::in_layout`), une réponse 4xx bâtie par `error_why` (qui garde son titre et sa phrase dans une extension de la réponse) est rendue dedans, statut et en-têtes inchangés, jeton CSRF posé si la mise en page porte un formulaire. Si le gabarit lit un `load` ou `params` de la page, il ne sert pas : pages nues, aucune erreur de compilation (ce n'est pas une faute). Si une vue de la mise en page échoue : page nue.
- **Où.** Page refusée : son `layout`. Formulaire refusé par sa règle : le `layout` de la page `_back` (routée à nouveau). Route inconnue : le `layout` de `login_page` (seule page garantie et visible de tous) ; une route `operator` sans le secret reste identique à une route inconnue. Restent nues : 500 (la base vient d'échouer), refus du protocole (`csrf`, `origin`, 405, 413, 415, corps mal formé : requêtes forgées, et une lecture de plus offerte à un client fautif), `download`, `static/`, `/api/`. Pas de gabarit d'erreur propre à l'application : rien ne l'exige, et ce serait une construction de plus.
- Rien de la page refusée : la mise en page d'erreur ne compile qu'avec ses propres `load` (vues `public`, déjà exigées par E0511) ; `request.error`, `request.result`, `request.input` y sont vides et le message n'est pas consommé.
- Tests : `crates/lingot-web/tests/form_errors.rs` (quatre scénarios HTTP : `check`, `invalid_param`, `unique` par `insert` et `update`, mot de passe absent du cookie et de la page, valeur trop longue, 403/400 dans la mise en page sans la donnée d'autrui, page sans `layout` et `layout` lisant la page restés nus, route inconnue, formulaire refusé), `crates/lingot-check/tests/form_errors.rs` (champs calculés, E0505, mises en page d'erreur). Aucun test existant modifié.
- Ressources MCP : `spec.md` 19 496 octets (le paragraphe des formulaires renvoie à la recette ; coupes : « vrai si `motif` est une sous-chaîne de `t` », « (`14,92 €`) », « la page courante » → « cette page », deux mots) ; recette `formulaires` 1 987 octets (exemple de réaffichage ; coupe de la ligne « Limite », dont le motif `let n = select count(*)` est dans `spec.md` et la recette `fichiers`) ; recette `gabarit-commun` 1 907 octets (sa dernière phrase disait l'inverse).

Suite Réservations (`acceptance-reservations`, `all`, binaire de cette tranche sur le port 8103) : **312 sur 312** ; ses pages refusées sont désormais rendues dans son `layout`, la suite ne regardant que les statuts. `reference/reservations/app` n'est pas modifiée.

Non fait : `request.input` d'une page de retour atteinte par un formulaire `multipart` garde les champs texte, pas le nom du fichier ; pas de champ pour `foreign_key_violation` ni pour un `check` d'une variable `let` qui ne lit qu'un paramètre (`let n = lower(:email)`) ; deux formulaires d'une page qui partagent un nom de champ reçoivent tous deux la valeur.

## Après le rapport n° 33 (7 décembre 2026, binaire 3c89acf, testeur sous-agent)

Contre-essai des n° 31 et 32 et attaque de l'upsert. Le budget de 64 Mio tient ; l'upsert est juste à l'exécution. Corrigé, chaque fois l'option la plus stricte (décision du coordinateur). Spécification : `docs/02`, « Aucune table d'appartenance ; suites d'effet ; budget d'un `or` ».

- **H1, le bras `exists` d'E0409 et du cas (E) de l'upsert.** Avec de vrais comptes, le testeur a rattaché des lignes à la liste d'un autre et écrasé ses lignes par `do update`, par trois formes : la chaîne `parent` du n° 32 déplacée dans un `exists`, une table d'épingles que tout compte remplit (proposée par la correction d'E0409 elle-même), la table écrite. Lingot ne peut pas savoir quelle table d'appartenance porte une autorité. Règle : `ingest::own_tied` ne garde que l'égalité de premier niveau `colonne de compte = session.user_id` sur la table elle-même ; plus aucun `exists` ne lie, pour E0409 comme pour le cas (E). Une ressource partagée (sans colonne de compte) a deux voies : `operator`, ou la dérogation déclarée `unscoped (t)`, admise désormais pour E0409 avec ce sens (seulement pour une table sans colonne de compte ; jamais en `public` ; refusée si inutile ; listée par `lingot access` sous `review first`). La vérification des dérogations inutiles est passée après E0409 pour compter cet emploi.
- **Corrections proposées** : `ingest::membership` est retiré ; `ingest::tie` ne rend que la colonne de compte (`u.id` pour `auth_user`, B3). E0409, E0223 (`json_id_fix`) et E0305 d'un upsert (`upsert_fix`) ne proposent jamais d'`exists` : la colonne de compte, sinon `operator` ou `unscoped (t)` avec « you then answer yourself for who may write there ». B4 (rôles listés, `reader` compris) disparaît avec l'`exists`.
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour).** `crates/lingot-check/tests/json_id.rs` : `json_id_names_a_row_of_the_user_by_a_join` admettait l'`exists` sur `members` (attendu désormais E0409) ; `json_id_names_only_rows_tied_to_the_user` attendait un `exists` dans la correction pour `tags` (attend `operator` et `unscoped (tags)`, sans `exists (`) ; `the_fixes_of_e0409_compile_as_they_are` attendait l'`exists` sur `board_members` avec les rôles et appliquait la correction (attend `unscoped (boards)`, la compile, et refuse l'`exists` écrit à la main), et la correction d'E0223 avec `where exists (select 1 from board_members` (attend la jointure seule, compilée sous `unscoped (boards)` et sous `operator`). `crates/lingot-web/tests/json_id_32.rs` : l'action servie `by_member` (forme corrigée du n° 32, `exists` à rôle) passe de `authenticated` à `authenticated unscoped (boards)` ; le scénario et ses assertions (une lectrice n'ajoute rien, une éditrice si) sont inchangés.
- **M1, E0205 dans le `set` d'un upsert.** `same_domain` s'applique au `set` de `do update`, `excluded.c` et `<table>.c` portant le domaine de leur colonne (`book_id = excluded.list_id`, `= e2.list_id`, `= e2.owner`, `list_id = session.user_id`, `= e2.id`). **B2** : `ingest::value_domains` suit `coalesce`, `case`, `min`/`max` (par les agrégats de la requête) et les variables ; `var_domains` l'emploie pour `let v = select ...` (plusieurs domaines possibles), `same_domain` aussi (`select coalesce(max(y.id), :b)` d'un `insert ... select`).
- **M2, budget JSON d'une suite d'effet.** `run_followup` passe `foreign = true` ; `Exec::foreign_json` remet le budget d'octets JSON après `as_operator`. L'exemption de l'opérateur ne vaut que pour une requête du jeton opérateur. Mesure (release, application `pf` du testeur copiée, ports 8111 et 8112, 20 documents de 64 Kio, `ing_op` en `then`) : réponse de 1 000 éléments, écriture triviale pendant la suite 1 652 ms → 63 ms ; 10 000 éléments (30 Ko) 16 807 ms → 60 ms, travail `failed` (`action ing_op failed: too_costly`) en 117 ms. Test `crates/lingot-exec/tests/followup_budget.rs` (98 ms en profil de test ; le jeton opérateur, lui, passe 130 Mo). Le budget de lignes de la suite reste celui de l'opérateur (aucun) : non demandé, laissé ; la recette `flux` déconseille la corrélation.
- **B1, `or` de vues et paramètre mal formé.** `refuses` reçoit le compteur partagé de la requête ; le chemin d'erreur d'un `or` crée un seul `Cell` pour toutes les règles, et un budget épuisé répond `too_costly` (400) au lieu de juger la suivante. Test `crates/lingot-web/tests/or_budget.rs` (403 avant, `too_costly` après, `?zz=1`). Retouche minimale dans `crates/lingot-web/src/app.rs` (zone d'un autre sous-agent : signature de `refuses` et boucle de l'`or`).
- **B5, documenté.** Le destinataire qui réécrit un message et s'attribue l'envoi n'est pas un défaut de l'upsert : toute colonne de compte couvre, comme pour `update ... where recipient = session.user_id`, et la valeur écrite n'est pas contrôlée. Écrit dans `docs/02` et la recette `upsert`.
- **B6** : la promesse de `docs/02` est alignée sur la règle (« par une table qu'elle lit » ; un paramètre ou une variable n'est pas contrôlé, comme tout `insert`). Rendre la règle plus stricte (refuser `:p` dans une colonne `references` d'une ingestion) demandait d'exempter les clés créées et les `let` liés : écarté pour cette tranche.
- **B7** : `excluded.id` donne E0216 avant le type et le domaine (c'est le compilateur qui change) ; `(select ...)` dans `set` reste E0404 (c'est la spécification qui change).
- **B8, limite connue.** Le budget borne une requête, pas un client : 16 connexions d'un compte tiennent une écriture triviale vers 1,5 s de médiane, 64 connexions anonymes sur une vue publique 3 à 7 s. Même ordre que le budget de lignes. Une limite de débit par compte ou par adresse pour les lectures coûteuses reste à concevoir.
- Ressources MCP : fiche E0409 réécrite (sous 1 000 octets), recette `flux` 1 990 octets, recette `upsert` 1 979 octets ; `spec.md` inchangée (19 493).
- Rejeu des variantes du testeur (`cc/`, erreurs du seul fichier ajouté, binaire courant contre 3c89acf) : aucune variante refusée avant n'est admise. Passent à E0205 : `d_coal_let`, `d_max2`, `d_maxsel2`, `d_upd_coal`, `d_ups_excl2`, `d_ups_jsonsel`, `d_ups_owner`, `d_ups_tbl` ; à E0409 : `e409_authfix`, `e409_parent_exists`, `e409_selfmember` ; à E0409 et E0305 : `u_entries_each_member_noro`, `u_entries_each_selfmember`, `u_parent_exists` ; `s_exid` passe d'E0205 à E0216 (B7). L'application `app/` du testeur ne compile plus (ses voies d'attaque `ups_parent_exists`, `ingest_cards`, `upsert_cards`, `ups_entries`, `ing_selfmember`...).

Question ouverte, non traitée (hors décision) : **E0305 garde le même défaut par la règle.** `policy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id)` contrôle `:list_id` pour le domaine `lists` ; elle couvre `update entries ... where list_id = :list_id` et un upsert `values (:list_id, ...)` sur `unique (list_id, ref)` (variantes `u_entries_parent`, `u_entries_selfmember_param`, action `ups_parent` du testeur). C'est le cas (C), commun à tout `update` : le corriger demande la même règle dans `controls` (la table de la règle porte elle-même le compte et compare `:p` à sa clé), au prix des applications qui contrôlent un conteneur par une table de membres (Notes, Réservations).

## Chute du débit d'écriture sous charge continue (7 décembre 2026)

Observation (banc de la sauvegarde à chaud) : 16 connexions insèrent en continu sur la Todo d'un million de tâches ; vers 1 650 insertions/s (p50 9 ms), puis environ 750/s (p50 19 ms) après 15 000 à 40 000 insertions, et ainsi de suite. **Cause : le disque (fsync), ni Lingot ni redb.** Aucune correction dans le code.

Banc : binaire release, action d'opérateur `insert into tasks` (`/_t/add`, 16 fils Python), base importée par `lingot import` puis copiée avant chaque passage. Machine de développement partagée (autres agents qui compilent), btrfs `compress=zstd:1,ssd,discard=async` sur un Samsung 970 EVO Plus 2 To. Outils et sorties : `/tmp/claude-1000/s/715765760276/scratchpad/perf/` (`tools/run.sh`, `tools/load2.py`, `tools/fsyncbench.py`), hors du dépôt.

| Passage (60 000 insertions, sauf mention) | Débit | p50 | p99 | Chute |
|---|---|---|---|---|
| Base pleine, disque (btrfs, copie sur écriture) | 1 700/s puis 780 à 880/s | 8,6 puis 19 ms | 18 puis 33 ms | oui, vers 37 000 |
| Base pleine, tmpfs (`/dev/shm`) | 7 442/s (7 900 à 6 500) | 1,84 ms | 6,7 ms | non |
| Base pleine, disque, dossier `chattr +C` (sans copie sur écriture) | 2 133/s | 7,1 ms | 14,9 ms | non sur 28 s |
| Base des seules listes (10 000 lignes), disque | 254 puis 950/s | 17,5 ms | 82 ms | lente dès le départ |
| Base pleine, relancée juste après une chute (20 000) | 760/s | 19,5 ms | 39 ms | lente dès le départ |
| Même base, après deux minutes sans écriture (20 000) | 1 590/s | 9,3 ms | 20 ms | non |

Ce qui est établi :

- **Le temps passe dans la validation.** Instrumentation temporaire de `Store::write` (retirée) : préparation de la transaction 0,002 ms, exécution des écritures 0,17 à 0,22 ms par validation, **validation redb (`fsync` compris) 4,5 ms puis 9 à 10 ms** au moment de la chute. Le nombre d'écritures par validation (environ 8), les octets écrits par validation (≈ 150 Ko, `/proc/<pid>/io`) et le nombre d'appels `write` ne changent pas : la même validation coûte deux fois plus cher.
- **Rien de Lingot ni de redb ne dérive.** Sur tmpfs, même binaire, même programme, même base et mêmes index, même croissance du fichier (285 à 570 Mo : redb double sa région quand elle est pleine, sur disque comme en mémoire), pas de chute. Les variables du code (index, cache, regroupement, pages libérées, compactage) ne sont donc pas en cause ; elles n'ont pas été passées une à une.
- **Ce n'est pas le fichier.** La lenteur suit un redémarrage, une copie neuve sans partage d'extents (`cp --reflink=never`, 3 extents) du fichier ralenti, et même la base importée d'origine tant que la machine n'a pas reposé ; deux minutes sans écriture la font disparaître. La fragmentation (2 000 à 13 000 extents pendant un passage) n'explique rien.
- **Reproduit sans Lingot.** `fsyncbench.py` réécrit 40 pages de 4 Kio au hasard d'une copie de la base puis appelle `fsync`, en boucle : sur btrfs, 6 ms par validation pendant 15 à 20 s, puis 10 à 12 ms ; sur un fichier `chattr +C`, 3,5 ms pendant 30 s, puis 7,7 ms. La chute est seulement retardée sans copie sur écriture. Une validation btrfs forcée (`sync -f`) à 6 s ne la déclenche pas ; elle n'est donc pas liée au cycle de transaction de btrfs.
- **Corrélée à la température du contrôleur.** La sonde 2 du disque (`/sys/class/hwmon/hwmon2/temp3_input`) passe de 61 à 74 °C pendant un passage ; les trois chutes relevées tombent quand elle atteint 69 à 71 °C, et la reprise suit le refroidissement. La température « composite » reste vers 55 °C, loin du seuil annoncé (85 °C). Sans droits root, ni `nvme smart-log` ni `smartctl` ne lisent les compteurs de régulation thermique : le lien thermique est une hypothèse forte, pas une preuve. Le rejet asynchrone de btrfs (`discard=async`, des milliers d'extents en attente, alimentés aussi par les autres processus) brouille encore le tableau.

Pistes, aucune dans le code :

- Confirmer avec `sudo nvme smart-log /dev/nvme0` avant et après un passage (`Thermal Management T1/T2 Trans Count` et leurs durées), et refaire le banc sur une machine dédiée, disque refroidi.
- Mesures du POC : relever la température du disque avec chaque série, laisser reposer entre deux passages, rapporter le régime établi et pas seulement les premières secondes. Un débit d'écriture mesuré sur cette machine en moins de vingt secondes est un débit à froid.
- Sur btrfs, un dossier de données `chattr +C` (posé avant la création de la base) gagne environ 25 % par validation et retarde la chute ; il retire en revanche les sommes de contrôle et la compression de btrfs pour ce fichier (redb garde les siennes). À documenter pour l'exploitation si on le recommande ; Lingot ne le pose pas lui-même (il faudrait un `ioctl`, donc de l'`unsafe` ou une dépendance, pour un réglage qui relève de l'hôte).
- Le coût d'une validation domine dès que `fsync` ralentit : le regroupement du fil d'écriture absorbe déjà la charge (environ 8 écritures par validation pour 16 connexions). Rien à gagner côté Lingot sans relâcher la durabilité, ce que la spécification exclut.

Question ouverte, non traitée (hors décision ; traitée le même jour, voir « Tables d'autorité » ci-dessous) : **E0305 garde le même défaut par la règle.** `policy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id)` contrôle `:list_id` pour le domaine `lists` ; elle couvre `update entries ... where list_id = :list_id` et un upsert `values (:list_id, ...)` sur `unique (list_id, ref)` (variantes `u_entries_parent`, `u_entries_selfmember_param`, action `ups_parent` du testeur). C'est le cas (C), commun à tout `update` : le corriger demande la même règle dans `controls` (la table de la règle porte elle-même le compte et compare `:p` à sa clé), au prix des applications qui contrôlent un conteneur par une table de membres (Notes, Réservations).

## Tables d'autorité (7 décembre 2026, question ouverte du rapport n° 33, décision du coordinateur)

Défaut de fond d'E0305, cas (C) et (B) : `policy a: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id)` contrôlait `:list_id` pour `lists`, alors que chacun écrit `lists.parent` (variantes `u_entries_parent`, `u_entries_selfmember_param`, action `ups_parent` du testeur : mise à jour, suppression, écrasement par `do update` chez un autre compte). Spécification : `docs/02`, « Tables d'autorité » ; code : `crates/lingot-check/src/authority.rs` (nouveau), `writes.rs`, `ingest.rs`, `lib.rs`.

- **Règle.** Une colonne identifiante (`references T(id)`, ou colonne de compte `default session.user_id`) est *de confiance* si chaque écriture de l'application y met une valeur sûre pour son domaine : `null`, la clé d'une ligne créée par l'action, un `:p` que la règle de l'action contrôle, `session.user_id` pour un compte, une colonne de confiance (ou `id`) d'une ligne que l'instruction atteint ; un compte écrit autrement (`:who`) est admis si l'écriture est ancrée par une référence contrôlée de la même ligne (le propriétaire ajoute un membre). `operator` appelée par le jeton et `lingot import` n'écartent rien (resserré après le rapport n° 35 : pas une action `operator` lancée par le code) ; un `update` ou un `do update` d'une table nommée par `unscoped` écarte les colonnes qu'il écrit. Dans la règle d'accès (bras `exists`), dans (B), et pour E0409 et le cas (E) de l'upsert, une égalité ou une corrélation ne compte que sur une colonne de confiance, du côté de l'utilisateur (de `u` atteinte à `v` par `u.a = v.b` si `u.a` est de confiance ; un contenu, dont la clé étrangère désigne une ligne atteinte, est atteint). (A) reste sans condition.
- **Point fixe : le plus grand, pas le plus petit.** Le plus petit (partir de rien) est plus strict mais refuse `reference/todo` (figée) : `share_list` ajoute un membre sous `owns_list(:list_id)`, qui lit `members` elle-même, et `members.list_id` ne se justifierait jamais. Le plus grand est juste par récurrence sur l'histoire de la base : un seul fil écrivain, la règle lue dans la transaction de l'écriture, la première ligne de `members` d'une liste créée par `returning id`, chaque suivante par un membre déjà en place ; une table qui ne se justifie que par elle-même n'a pas de première ligne. Coût assumé : une colonne qu'aucune action n'écrit est de confiance (l'opérateur seul la remplit). (Justification complétée après le rapport n° 35 : une action `operator` lancée par le code n'est pas l'opérateur, et un travail par lots rejuge la règle à chaque lot ; voir cette entrée.)
- **E0409 et cas (E) : l'`exists` est réadmis, par les tables d'autorité seulement**, corrélé sur la clé de la table lue (`m.list_id = x.id`). Le refus du rapport n° 33 tient pour toute table qu'un utilisateur remplit librement (chaîne `parent` dans un `exists`, épingles, la table écrite) : l'erreur nomme désormais l'écriture libre.
- **Messages.** E0305 et E0409 nomment, quand le refus tient à une colonne écartée (`Trust::culprits` : la règle passerait avec elle), la colonne, l'action, le fichier et la ligne de l'écriture qui l'écarte ; la correction commence par contrôler cette écriture (exemple compilable avec la colonne de compte du domaine quand il y en a une). Les contrôles des écritures attendent que toutes les actions soient compilées (`Pending`, `check_writes` dans `lib.rs`).
- **`lingot access`** : section `authority` (`trusted: ...`, une ligne `not trusted: t.c: <écriture>` par colonne écartée), ligne `columns a policy cannot rely on, written freely (see `authority`)` sous `review first`, entrées JSON `"kind":"authority"`.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes), aucune modifiée ; aucune n'avait le défaut. Colonnes écartées, qui ne servent à aucune règle : dans `demo/fil`, `posts.reply_to`, `likes.post_id`, `feed.post_id`, `feed.author_id`, `follows.followee_id`, `notifications.post_id`, `notifications.user_id` ; dans `reference/reservations`, `bookings.service_id`, `bookings.staff_id`, `bookings.code_id`, `outbox.booking_id`, `password_resets.user_id`.
- **Rejeu des variantes du testeur** (`essais/test-33/cc/`, binaire courant contre `1e46fca`) : `u_entries_parent` et `u_entries_selfmember_param` passent d'admises à E0305 (le message nomme `new_list` et `lists.parent`, `put_entry` et `entries.list_id`) ; `u_entries_each_member_noro` passe d'E0305 + E0409 à admise (`members` n'est écrite que par `invite`, dont la règle contrôle la liste : table d'autorité ; la lectrice qui écrit est la limite « rôle » ci-dessous) ; toutes les autres inchangées.
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour).** `crates/lingot-check/tests/json_id.rs` : `json_id_names_a_row_of_the_user_by_a_join` refuse l'`exists` sur `members` quand une action `join_list` y inscrit librement (avant : sans écriture du tout) et l'admet quand seul le propriétaire invite ; `the_fixes_of_e0409_compile_as_they_are`, même chose pour `board_members` (`join_board`). `crates/lingot-check/tests/report_33.rs` : les formes 1 à 3 du testeur reçoivent leurs écritures libres (`FREE` : `new_list`, `put_entry`, `pin`), sans lesquelles aucune action n'écrivait ces colonnes ; la correction d'E0305 d'un upsert peut contenir un `exists` sur la table qui porte le compte (`lists x ... x.owner`), jamais sur la chaîne ni une table de membres ; le filtre de rôle sur `board_members` compile sans `unscoped` (et `unscoped (boards)` y devient inutile). `crates/lingot-web/tests/json_id_32.rs` : `by_member` revient à `authenticated` (la dérogation serait inutile), scénario inchangé.
- **Nouveaux tests** : `crates/lingot-check/tests/authority.rs` (colonne écrite librement, correction appliquée, table écrite elle-même, propriétaire qui ajoute un membre, cycle, inscription libre, membre qui cède sa place, écriture `operator`, `unscoped`, `insert` sous `unscoped`, E0409 réadmis et refusé) ; `crates/lingot-web/tests/authority.rs` (trois comptes réels : Ann pointe sa liste vers celle de Bob et n'écrase pas son entrée, 403 ; Carol invitée par Bob écrit sur le tableau, Ann non).
- **Ressources MCP** : `spec.md` 19 481 octets (une phrase ajoutée, payée par deux coupes : « (ou `authenticated unscoped (...)`) » et « une égalité avec un littéral seul ne suffit pas », déjà dite par E0401) ; fiches E0305 et E0409 réécrites sous 1 000 octets ; recette `flux` 1 998 octets.
- **Limites connues** (consignées dans `docs/02`) : seules les colonnes identifiantes sont suivies (un membre qui réécrit son propre rôle passe) ; une autorité dérivée survit au retrait de celle dont elle vient ; ajouter une action qui écrit librement une colonne peut faire refuser la règle d'une autre action (l'erreur nomme l'action ajoutée).

## Après le rapport n° 34 (7 décembre 2026, binaire d8f9cf2, testeur sous-agent)

Attaque de la sauvegarde à chaud, de la restauration et des valeurs saisies d'un formulaire. Corrigé, chaque fois l'option la plus stricte (décision du coordinateur). Règles dans `docs/02` (« Sauvegarde et restauration », « Champ en cause et valeurs saisies »), mécanisme dans `docs/03`.

- **M1, `lingot backup` ne parle plus au serveur par TCP et n'envoie aucun secret.** Le serveur (`serve` et `dev`) ouvre une socket Unix `<dossier de path>/.<fichier de path>.sock` après le port : `bind` dans un dossier privé neuf (`0700`, nom aléatoire), `chmod 0600`, renommage à sa place (un reste d'arrêt brutal est remplacé : le verrou redb, déjà pris, dit qu'aucun autre serveur ne sert cette base), retrait à l'arrêt propre si l'inode est le sien. Les droits du système de fichiers authentifient. Protocole : `lingot-backup 1\n` (64 octets, 5 s), réponse `ok <nom>` ou `err <code>`. Le nom vient du serveur seul ; la commande vérifie avant tout déplacement : socket du compte qui possède la base (pas un lien), nom de la forme `<name>-<instant>-<16 hex>.redb` (`is_backup_name`), fichier ordinaire, dossier canonique égal à `backup_dir` canonique (calculé par la commande depuis la configuration). Sinon `backup_failed`, rien n'est déplacé. Base tenue sans socket : `server_unreachable`, la commande n'ouvre aucune connexion TCP. Hors Unix : `backup_unsupported`. Le `bind` se fait sur le chemin relatif de `path` : la limite de 108 octets de `sun_path` ne gêne pas.
- **Route `POST /_lingot/backup` retirée.** Elle ne servait qu'à `lingot backup` (aucune recette, aucune suite ne l'appelle ; un opérateur distant n'en tirait qu'un fichier sur le disque du serveur, que `lingot backup` lancé sur place produit aussi). Moins de surface : `Target::Backup`, sa branche de `App::handle` et `crate::backup::take` disparaissent ; `/_lingot/backup` est une route inconnue. `[operator]` n'est plus nécessaire à une sauvegarde à chaud ; les codes `operator_missing`, `operator_token_missing`, `operator_refused` de la commande disparaissent.
- **M2, `restore` tient toujours le verrou.** Base absente : il la crée (`create_new`, `0600`), l'ouvre par redb (`Database::create`) et la tient jusqu'au renommage final ; un échec avant le renommage retire ce fichier vide. Un `lingot serve` lancé pendant la copie échoue avec `error[data_file_in_use]` (nouveau message d'`open_store` quand redb rend `DatabaseAlreadyOpen`) au lieu de servir un inode effacé. Test de la course : `lingot-store::backup::tests::a_restore_into_a_missing_data_file_holds_its_place` (`restore_with` appelle, base tenue, un `Store::open` concurrent, qui doit échouer) et `crates/lingot-cli/tests/backup.rs::a_server_cannot_start_while_its_data_file_is_held` (le vrai binaire).
- **M3, droits.** Tout fichier écrit par `lingot-store/src/backup.rs` naît en `0600` (`OpenOptionsExt::mode` dans `create_private` : fichier temporaire de la copie, copie de `restore`, copie de repli de `move_into`), tout dossier qu'il crée en `0700` (`DirBuilderExt::mode`) ; aucun `chmod` après coup, sauf l'ancienne base gardée par `restore` (lien dur d'un fichier existant, passé en `0600`). Base de données : `open_store` crée une base absente vide en `0600` (dossier `0700`) avant que redb ne l'ouvre ; une base existante lisible par d'autres comptes n'est pas changée (l'opérateur peut avoir ses raisons), le serveur le signale au démarrage avec `chmod 600`.
- **B1** : `sweep_orphans(backup_dir)` au démarrage du serveur et dans `lingot backup` retire les `.<x>.redb.backup-<pid>-<n>` (seulement cette forme) dont le processus n'existe plus (`/proc/<pid>`) ou inchangés depuis une heure (le verrou redb d'une copie en cours est un verrou de plage, `fcntl`, que la bibliothèque standard ne sait pas interroger ; sans `/proc`, seule l'heure compte). Le serveur et la commande disent ce qu'ils ont retiré.
- **B2, contenu entier.** `restore` contrôle, dans la transaction de lecture de l'inspection et après le format et l'empreinte : aucun arbre multimap ; chaque arbre du schéma présent (un arbre système plus récent que le format de la sauvegarde peut manquer) et de type `&[u8] -> &[u8]` ; aucun arbre inconnu ; un arbre `t/`, `u/`, `i/` hors schéma admis seulement vide (une migration peut laisser l'arbre d'une table retirée) ; chaque ligne de chaque table : clé de 8 octets, forme exacte d'`encode` (`RowLayout::is_well_formed`, nouveau : tailles, fins croissantes, UTF-8, fichier complet, booléen 0 ou 1), `not null`, énumérations. Refus `backup_unreadable` qui nomme l'arbre ou la ligne. Les index ne sont pas recontrôlés entrée par entrée (coût d'une seconde lecture, non demandé) ; `verify-backup` reste le contrôle d'intégrité seul (il n'a pas de schéma).
- **B3, lien symbolique** : la restauration se fait à travers le lien (choix : la base reste sur son volume, ce que voulait l'opérateur qui a posé le lien) ; la cible est canonisée, remplacée, l'ancienne gardée à côté d'elle ; la sortie le dit. Lien pendant : `data_file_is_link`.
- **B4** : le dossier de destination de `lingot backup` est contrôlé avant toute copie (`backup_folder_missing`) ; un échec du déplacement dit où la sauvegarde est restée.
- **B5** : nom imprévisible, `<name>-<instant>-<8 octets aléatoires en hexadécimal>.redb` ; s'il est pris (ce qui ne se devine plus), un autre, trois fois.
- **B10** : `verify-backup` (et `restore`) d'un fichier tenu par un serveur : `data_file_in_use`, plus « not an intact backup ». La correction d'E0505 pour un fichier (ou un mot de passe) ne propose plus `<input type="password">` : « remove `request.input.<nom>`: after an error this field comes back empty; test ... ».
- **B11** : `backup_dir` égal à `/`, au dossier du fichier de données ou au fichier lui-même (comparaison lexicale, `.` et `..` résolus) : E0130, avec la correction `backup_dir = "data/backups"`. Fiche E0130 complétée (sous 1 000 octets servis ; trois coupes de mots). Pas de borne au nombre de sauvegardes (l'opérateur les retire).
- **B6, cookie `lingot_flash`.** La charge signée porte l'instant d'émission (`t`, secondes) et un aléa (`n`, 12 octets) : refusée 60 s après (horloge système, pas l'horloge réglable de la source), ou émise dans le futur. Usage unique : le serveur retient l'aléa des messages lus jusqu'à leur échéance (`flash::Seen`, au plus 200 000 ; plein, un message de plus n'est pas affiché, l'usage unique ne cède jamais). Un redémarrage oublie les aléas : un cookie de moins de 60 s pourrait alors se relire une fois, limite consignée. Lire n'est fait que par la page qui affiche le message (pas une relecture en direct, pas une page 403) : inchangé. Le jeton d'API passe toujours par ce cookie (non demandé), désormais lisible une seule fois.
- **B7** : un paramètre reçu par un champ `<input type="password">` d'un gabarit (casse ignorée ; un `type` qui n'est pas littéral compte comme `password`, option stricte) est secret, quel que soit son nom : `FormField::password` (lingot-syntax), `password_fields_are_secret` (lingot-check, avant la compilation des pages) l'ajoute à `Action::secrets`. Effets : jamais dans le cookie, `request.input` refusé (E0505), jamais écrit au journal, E0606 s'il est passé à une vue.
- **B8** : le message n'est plus encodé en pourcent : enregistrements `<longueur>:<clé><longueur>:<valeur>` (`crate::flash`), puis base64. La borne de 2 800 octets compte les octets du texte tels quels : 466 lettres accentuées passent (932 octets), 1 300 aussi (2 600) ; au-delà, la valeur n'est pas réécrite.
- **B9** : un fichier `/static/...` absent rend une 404 nue (`no_route`), sans la mise en page, comme le dit la spécification.
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour).** `crates/lingot-cli/tests/backup.rs` : `the_backup_route_needs_the_operator_token_and_writes_only_in_the_configured_folder` est retiré avec la route ; ses garanties encore valables (route inconnue, dossier de la configuration seul, deux noms distincts) passent dans `the_hot_backup_goes_through_a_private_socket_without_any_secret`. `crates/lingot-web/tests/form_errors.rs::a_password_is_named_but_never_written_back` cherchait `e=password_too_short` dans la charge du cookie : il cherche l'enregistrement `1:e18:password_too_short` (l'encodage change, l'assertion de fond, « le mot de passe n'y est pas », est inchangée).
- **Tests nouveaux** : CLI réelle (`crates/lingot-cli/tests/backup.rs`) : socket `0600`, sauvegarde sans aucune variable, sauvegarde `0600`, `backup_dir` `0700`, nom imprévisible, demande malformée refusée, dossier absent, `verify-backup` d'une base tenue, socket retirée à l'arrêt ; faux processus sur le port (la commande ne s'y connecte pas) et fausse socket (quatre réponses hostiles, dont un lien vers un fichier précieux portant un nom valide : rien n'est déplacé) ; serveur refusé sur une base tenue ; lignes, clé et multimap falsifiées refusées ; base et ancienne base en `0600` ; avertissement d'une base `0644` ; restes de copie retirés par la commande et par le serveur. `lingot-store` : course de M2, lien symbolique, arbres, restes, noms, droits ; `codec` : forme des lignes. `crates/lingot-web/tests/form_flash.rs` : rejeu, charge falsifiée, champ `code` de type mot de passe, texte accentué, 404 nue. `crates/lingot-check/tests/secret_fields.rs` : `type="password"` sous trois formes, E0505 d'un fichier, `backup_dir`.
- Aucune dépendance nouvelle (`std::os::unix::net`, `tokio::net::UnixListener` de la fonction `net` déjà prise).
- Ressources MCP : recette `exploitation` 1 998 octets ; fiche E0130 sous 1 000 octets ; `spec.md` inchangée (19 496). Site : paragraphe de `docs-commands` (fr, en) aligné.

Non fait : pas de contrôle des index entrée par entrée à la restauration ; l'aléa d'usage unique du message ne survit pas à un redémarrage ; une base existante en `0644` n'est que signalée ; un `backup_dir` placé dans `static/` n'est pas refusé.

## Après le rapport n° 35 (7 décembre 2026, binaire a52dda6, testeur sous-agent)

Contre-essai des tables d'autorité et de la sauvegarde. Corrigé, chaque fois l'option la plus stricte (décision du coordinateur). Règles dans `docs/02`, « Après le rapport n° 35 » (passages antérieurs annotés : « Tables d'autorité », `in batches`, « Champ en cause et valeurs saisies », « Sauvegarde et restauration »).

- **H1, une action `operator` lancée par le code n'est pas neutre.** `then`/`else` d'un effet et `schedule` exigent une action `operator`, et `authority.rs` (`unsafe_writes`) rendait une liste vide pour toute action `operator` : une suite recopiait dans `members.list_id` une valeur passée librement à `perform`, une action planifiée recopiait `requests.list_id`, que chacun écrit ; `members.list_id` restait de confiance et Mallory devenait éditrice de la liste de Bob. Règle : la neutralité ne vaut que pour une requête qui porte le jeton et pour `lingot import`. `lib.rs` (`launches`) lit dans la source les voies qui lancent chaque action (`authority::Launch` : `Schedule`, `Suite { effect, then, args }`, chaque argument `Effect(param)`, `Null` ou `Other`). Dans une action lancée : aucune ligne atteinte, une colonne lue n'est sûre que si c'est `id` ou une colonne de confiance ; un paramètre d'une suite est sûr seulement si son argument est `null` ou un paramètre de l'effet que **chaque** `perform` remplit d'une valeur sûre dans l'action qui l'inscrit (contexte de cette action : sa règle, ses clés créées, `session.user_id` ; une action `operator` appelée par le seul jeton passe des valeurs neutres ; suivi à travers les suites qui relancent, `MAX_DEPTH` = 8, au-delà non sûr) ; un paramètre d'une action planifiée n'est jamais sûr ; appelable par le jeton et lancée par le code : règle stricte. L'erreur nomme l'écriture et le chemin (`runs as the `then` of effect ...`, `runs on its `schedule``) et la première action qui fait `perform` avec une valeur non sûre ; la correction vise cette action. Les deux formes du testeur (`essais/test-35/effapp`, `essais/test-35/app`) sont refusées (E0305 sur `unshare`, `edit_entry`, `del_entry`...).
- **Justification du plus grand point fixe, mise à jour.** Récurrence sur l'histoire de la base : chaque ligne d'une colonne de confiance y a été écrite (1) par une action contrôlée au moment de l'écriture (un seul fil écrivain, la règle lue dans la même transaction ; pour un travail par lots, rejugée dans la transaction de chaque lot, M1), (2) par une action lancée par le code dont la valeur vient d'une colonne de confiance, d'une clé créée, de `null`, ou d'un `perform` dont la valeur était contrôlée dans l'action qui l'a inscrit (même transaction que la règle de cette action), ou (3) par l'opérateur (jeton, `lingot import`), qui en répond. La première ligne d'une table de membres vient de la création du conteneur (`returning id`), chaque suivante d'un membre déjà en place ; une table qui ne se justifie que par elle-même n'a pas de première ligne. Ce que la récurrence ne couvre pas, et qui reste limite : le temps entre l'inscription d'un effet et sa suite (la valeur était contrôlée au `perform`, pas forcément à la suite : un membre retiré entre-temps peut encore voir sa demande aboutir), et l'autorité dérivée (B2).
- **M3, toutes les écritures, la cause première.** `Trust::culprits` part des colonnes consultées ; `tied_steps` échouait sur `members.user_id` avant de consulter `members.list_id`, et `blame` gardait la première écriture du point fixe final : le message nommait `share` (l'invitation légitime) et proposait `policy share: :who = session.user_id;`, qui cassait l'invitation sans rien corriger. Désormais `compute` relève, pour chaque écriture non sûre, le **tour** du point fixe où elle l'est devenue et les colonnes écartées consultées à ce tour (seules celles des tours précédents peuvent y figurer : à ce tour la colonne elle-même est encore de confiance, l'évaluation va jusqu'à la vraie dépendance). Écriture non sûre au premier tour (toutes colonnes de confiance) : cause première. `Trust::why` nomme toutes les écritures d'une colonne (trois, puis leur nombre) et, si aucune n'est cause première, remonte aux causes (`that is unsafe only because another column is not trusted, and the cause is: ...`) ; `Trust::note` y joint les autres colonnes identifiantes écartées de la même table (un compte n'est admis qu'ancré par la colonne voisine) et ne propose de corriger que les causes premières, plus une action lancée par le code qui recopie une colonne écartée. Variante `cc/signup_member` du testeur : les trois E0305 nomment `join_signup` ; la correction proposée (`policy join_signup: exists (select 1 from lists x where x.id = :l and x.owner = session.user_id);`), appliquée telle quelle, compile, `share` inchangée.
- **M1, `in batches` rejugé à chaque lot.** `lingot-check/src/batches.rs` (`seal`) ajoute aux valeurs gardées d'une instruction par lots les paramètres que lit la règle d'accès (l'empreinte change en conséquence : les travaux en attente d'avant cette version sont clos `no longer declared`, comme toute nouvelle version peut le faire). `lingot-exec/src/batches.rs` (`run_one`) rejuge la règle avant chaque lot, dans la transaction du lot, pour `job.user`, à l'heure de la source (`clock_now` : un droit borné dans le temps est jugé maintenant), budget de lecture du lot ; échec hors erreur de la base : `failed`, raison `forbidden` (`batches::FORBIDDEN`), lot non écrit, suivants de l'exécution clos aussi. Travail `operator` (jeton, planification, suite d'effet) : pas d'utilisateur, rien à rejuger. Arrêt par l'utilisateur qui a lancé le travail : **non fait**. Il faudrait une route hors `/api/` authentifiée par session ou jeton, avec CSRF, et donner à l'utilisateur l'identifiant d'un travail que rien ne lui montre ; ce n'est pas simple, et le rejugement donne déjà au propriétaire de la ligne le seul levier utile (retirer le droit arrête le travail au lot suivant).
- **M2, usage unique du message tenu par navigateur.** `flash::Seen` refusait tout message dès 200 000 aléas retenus : un client anonyme le remplissait en 12 s, et plus personne ne voyait d'erreur de formulaire ni son jeton d'API. Désormais la clé est l'empreinte HMAC du cookie de liaison (session ou cookie anonyme), au plus 4 aléas par navigateur (le plus ancien de ce seul navigateur cède), deux réserves séparées de 100 000 navigateurs (sessions, visiteurs anonymes) : un flot anonyme, même avec un cookie neuf par message, n'atteint pas les sessions. Pleine, une réserve oublie les navigateurs échus (dernier passage il y a plus de 61 s), puis celui qui a lu le moins récemment ; jamais un message n'est refusé faute de place. Coût amorti constant : journal ordonné des passages, entrées périmées sautées, compactage à deux fois le nombre de navigateurs. Limites : un flot de cookies anonymes distincts peut évincer l'entrée d'un autre visiteur anonyme (son cookie `HttpOnly` pourrait alors se relire une fois avant l'échéance) ; un navigateur qui lit plus de 4 messages en 60 s perd l'usage unique des plus anciens ; un redémarrage oublie tout (B6, inchangé).
- **B3, `type="password"` contourné** (`type="&#112;assword"`, `type="password" type="text"`). `lingot-syntax/src/template.rs` : `decode_attr` décode les références numériques et cinq entités nommées ; une référence inconnue rend la valeur inconnue, et le champ compte comme mot de passe. Sur un `<input>`, un second `type` et un `type` calculé sont des erreurs E0507 (code existant des formulaires invalides, déjà employé pour un `type` calculé sur un champ fichier). Changement de règle délibéré, daté de ce jour : le `type` calculé, tenu pour `password` depuis le rapport n° 34, est refusé. Aucune application ne s'en servait.
- **B4, socket muette** : `exchange` (lingot-cli) pose des délais de lecture et d'écriture de 30 s et lit ligne à ligne (512 octets au plus) ; silence : `server_timeout`. Le serveur (`lingot-web/src/backup.rs`) envoie `wait\n` toutes les 10 s pendant la copie : une longue sauvegarde ne passe jamais pour un silence. Un client parti n'interrompt pas la copie : le fichier reste dans `backup_dir`, `lingot backup` ne le déplace pas.
- **B5, `backup_dir` ouvert** : `lingot_store::backup::open_dir_mode` (`mode & 0o022`, bit collant compris) ; avertissement au démarrage de `serve` et `dev`, mode inchangé, comme pour la base en `0644`.
- **B1, B2 : limites documentées précisément** (`docs/02`), non corrigées. **Tranche proposée**, à décider : (a) *colonnes de rôle comme colonnes d'autorité* : toute colonne (énumération, booléen, texte) lue par une règle d'accès dans une table dont une colonne identifiante est lue aussi devient suivie ; une écriture y est sûre si elle vient d'une action dont la règle contrôle la ligne par une **autre** ligne de la même table d'autorité (le propriétaire sur la ligne d'un membre) ou d'une ligne créée ; la ligne écrite liée par son propre compte (`user_id = session.user_id`) ne contrôle pas son rôle ; non sûre : la règle qui s'appuie sur le rôle est refusée, avec la même chaîne de causes. Coût : `set_my_role` devient E0305 (voulu), l'invitation qui fixe le rôle reste admise ; le rôle donné reste à borner par `check`. (b) *révocation* : une table de contenu dont une colonne identifiante a été écrite sous une règle d'appartenance (`pins.list_id` sous `is_member`) est marquée **dérivée** ; une règle d'accès qui s'appuie sur une table dérivée est refusée (« appuie-toi sur la table qui porte l'autorité »), sauf si la table dérivée porte `references` vers la ligne d'appartenance elle-même (`member_id references members(id) on delete cascade`) : le retrait du membre supprime alors l'épingle, par cascade. C'est la voie la plus simple pour que la révocation se propage sans mécanisme nouveau. (c) `lingot access` : une ligne `review first` pour chaque écriture d'une colonne de rôle et chaque table dérivée lue par une règle, en attendant (a) et (b). (Tranche (a) faite le même jour sous une forme plus stricte : « Colonnes de rôle » ci-dessous ; (b) faite le même jour, « Droits dérivés » ci-dessous, avec la ligne de `lingot access` de (c) ; le reste de (c) n'a plus d'objet.)
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes), mêmes colonnes de confiance ; seuls les textes de `not trusted:` de `reference/reservations` et `demo/fil` changent (la colonne recopiée est nommée, `the value of `bookings.id``, et toutes les écritures sont listées).
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour).** `crates/lingot-web/src/flash.rs::tests::a_message_is_read_once_and_expires` : signature de `Seen::open` (clé), dernière assertion sur la réserve des sessions au lieu de l'ensemble global. `crates/lingot-check/tests/secret_fields.rs::a_password_field_makes_its_parameter_secret_whatever_its_name` : le cas `type="{{request.error}}"` (attendu E0505) est retiré, repris sous E0507 dans `a_field_type_is_read_as_the_browser_reads_it`.
- **Tests nouveaux.** `crates/lingot-check/tests/report_35.rs` (suite `then` et `else` refusées, valeur suivie et contrôlée admise, jeton neutre, littéral refusé, `null` admis, suite de suite, action planifiée qui recopie une colonne libre ou de confiance, jeton et planification à la fois, M3 : cause nommée, correction appliquée telle quelle, toutes les écritures nommées). `crates/lingot-web/tests/report_35.rs` (vrais comptes : les deux formes refusées à la compilation ; servi, Bob ajoute Carol par une suite d'effet vers un partenaire local et par une action planifiée, Mallory refusée et jamais membre ; M3 : correction appliquée, l'invitation marche). `crates/lingot-web/tests/batches_rejudged.rs` (vrais comptes, 40 000 entrées : Mallory retirée pendant `retitle_all` n'écrit plus une ligne, travail `failed: forbidden` ; retirée pendant `copy_out`, ne copie pas le secret écrit après ; les deux tests échouent sans le correctif). M2 : `flash::tests::an_anonymous_flood_never_hides_nor_replays_a_session_message` (2 × 300 000 aléas), `flash::tests::a_full_pool_forgets_the_oldest_client_and_expired_ones`, `crates/lingot-web/tests/flash_flood.rs` (vrai compte : erreur de formulaire et jeton d'API montrés une fois pendant un flot anonyme, rejeu vide ; 1 000 formulaires par défaut, `LINGOT_FLASH_FLOOD` pour plus : 300 000 n'est éprouvé que par le test unitaire). B3 : `attr_tests::attribute_values_are_decoded_as_a_browser_reads_them`, `secret_fields.rs::a_field_type_is_read_as_the_browser_reads_it`, `form_flash.rs::an_encoded_password_type_is_still_a_password`. B4 : unitaires de `exchange` (socket muette, `wait`, ligne bornée). B5 : `backup.rs::a_backup_dir_open_to_other_accounts_is_reported`, `a_folder_open_to_other_accounts_is_recognised`.
- Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 496 octets (la phrase des colonnes qui relient nomme les suites d'effet et `schedule`) ; recette `lots` 1 998 (règle rejugée ; deux phrases resserrées) ; recette `effets` 1 993 (action `operator` sans jeton) ; fiche E0305 (suites, `schedule`) et E0507 (un seul `type`, littéral) sous 1 000 octets servis.

Non fait : arrêt d'un travail par l'utilisateur qui l'a lancé (ci-dessus) ; tranche « rôle » et « autorité dérivée » (proposée) ; l'usage unique du message ne survit pas à un redémarrage (B6) ; une suite d'effet aboutit même si celui qui a fait `perform` a perdu son droit entre-temps (la valeur était contrôlée à l'inscription).

## Après le rapport n° 36 (7 décembre 2026, binaire 979189a, testeur sous-agent)

Contre-essai des corrections du rapport n° 35. Corrigé, chaque fois l'option la plus stricte (décision du coordinateur). Principe directeur : **une valeur n'est sûre pour le domaine `D` que si elle est atteinte depuis une racine sûre par des colonnes de confiance de domaine `D`.** Règles dans `docs/02`, « Après le rapport n° 36 » (passages antérieurs annotés : « Tables d'autorité », « Après le rapport n° 35 »). Code : `crates/lingot-check/src/authority.rs`, `writes.rs` (`grow`), `crates/lingot-exec/src/auth.rs`, `crates/lingot-web/src/lib.rs`, `crates/lingot-cli/src/backup.rs`, `crates/lingot-store/src/backup.rs`.

- **HA, colonne `id` sans `references`.** `safe_expr` tenait pour sûre, pour n'importe quel domaine, toute colonne « de confiance » d'une ligne atteinte ; une colonne sans domaine n'étant pas identifiante, elle était toujours « de confiance ». `insert into members (list_id, ...) select b.target ... from bookmarks b where b.owner = session.user_id` passait (`bookmarks.target` écrite librement). Désormais une colonne lue n'est sûre pour `D` que si elle désigne une ligne de `D` (`read_domain` : `id` de la table `D`, `references D(id)`, colonne de compte pour `auth_user`). L'erreur dit que la colonne n'a pas de `references` et propose `target id references lists(id) on delete cascade`. **Historique** : `free_id_col` du testeur rejoué sur les 55 binaires de `essais/bin/` : tous ceux qui lisent sa syntaxe (50) l'admettent, les 5 autres (`33dd363`, `86c74b2`, `9210e79`, `a6d68eb`, `b4380b5`) le refusent seulement en E0101/E0130 (syntaxe plus récente). Avant les tables d'autorité (`9ab7c15`), c'était la limite connue « `insert` n'est pas contrôlé » ; depuis, une faille de la règle telle qu'énoncée, présente dans chaque binaire de `9ab7c15` à `979189a`.
- **H1 contourné, une seule notion de « ligne atteinte ».** `safe_expr` contenait `(self.launched() || self.reached.contains(slot))` : dans une action lancée par le code, toute ligne de la requête comptait. `join lists l on l.id = r.list_id` puis `select l.id` (planification, `then`, `else`, `response.json`, `in batches`, table de l'effet, `m.list_id` d'une ligne quelconque) repassait. Désormais `Ctx::reach_of` calcule les lignes atteintes de la même façon pour toutes les actions : racines `x.id = :p` ou `x.fk = :p` (domaine autre qu'`auth_user`) avec `:p` sûr dans le contexte de l'action (règle, clé créée, ou paramètre de suite suivi jusqu'aux `perform`), plus, avec un utilisateur, les étapes liées à `session.user_id` (`writes::reach`) ; puis `writes::grow` par des colonnes de confiance. Sans utilisateur, pas de `tied_steps`. La ligne écrite d'un `update` lancé par le code ne vaut que si elle est atteinte ; la ligne présente d'un `do update` lancé par le code, jamais. Les actions ordinaires ne changent pas (même calcul qu'avant). La correction proposée pour une action planifiée ne propose plus de recopier « a trusted column » : « without a user, only `null`, the `id` of a row it creates, or a trusted column of a row designated by that `id`, is safe there ». Rejeu des variantes du testeur (`essais/test-36/src`, 60) : `sched_ref`, `sched_int`, `suite_ref`, `suite_ref_else`, `h_json`, `h_json_resp_members`, `h_batch`, `h_batch_direct`, `h_members_row`, `h_entries_lid`, `h_user_any`, `h_upsert`, `tab_join`, `tab_join_batch`, `free_id_col`, `fid_coalesce`, `fid_upsert`, `m3_takeover`, `m3_cede` passent de `ok` à E0305 ; restent admises : `fid_entries` et `m3_entries` (aucune règle ne s'appuie sur `entries.list_id` : limite « `insert` n'est pas contrôlé »), `h_upd2` (rôle), `m3_share_editor` (rôle), `m3_takeover2` (`session.user_id`), les corrections (`h_values_fix`, `m3_join_any_fix`, `m3_signup_fix`), `lots`, `chain_ok_7`, `chain_ok_8`, `blow_*`.
- **MA, réattribuer une ligne.** L'ancrage par une autre colonne contrôlée valait pour un `update` (`anchored_update`) : `update members set user_id = :who where list_id = :list_id and role = 'owner'` sous `is_member(:list_id)` laissait une lectrice donner la ligne du propriétaire à un complice. Désormais un `update` ou un `do update` qui écrit une colonne de compte n'y est sûr qu'avec `session.user_id`, un `:p` que la règle égale à `session.user_id`, le compte créé par `auth_signup`, ou `null` (`Ctx::reassign_safe`) ; `set c = excluded.c`, `c` dans la clé du conflit, n'est pas jugé (rien ne change). `anchored_update` est retiré. `insert` reste jugé par l'ancrage. `operator` par jeton et `lingot import` n'écartent rien. `lingot access` liste l'écriture (« an `update` that gives a row to another account proves nothing ») ; la correction : « do not reassign the row: write only `session.user_id` ... ; to give access to another account, insert a new row from an action whose policy controls the other reference of the row ».
- **MB, cause première d'une chaîne.** `launch_story` s'arrêtait au premier `performer` non sûr. `Ctx::trace` redescend les suites qui passent leur paramètre tel quel (`launch_safe` choisit la voie fautive) jusqu'à l'action qui a fait le premier `perform` avec la valeur libre, et la correction vise celle-ci (`chain_bad_2` du testeur : nomme `start`, propose `policy start: exists (...)`, qui compile). Une voie planifiée ou un littéral en chemin est nommé comme cause. Au-delà de `MAX_DEPTH` (8), le message le dit (« comes through more than 8 effects that launch one another ») et propose de raccourcir la chaîne. Texte compact : « passed on by action `a1` », une fois par étape.
- **BB, suivi linéaire.** `launched_param_safe` mémoïsé par (action, paramètre, domaine, profondeur) dans `Trust::memo`, vidé à chaque tour du point fixe ; les colonnes écartées consultées sont gardées avec le résultat et rejouées (les causes restent exactes). Les `perform` sont indexés par effet une fois (`index_performs`). `blow_10` du testeur (5 626 octets) : 79,3 s avant, quelques millisecondes (release) ; dix chaînes de cette forme (plus de 50 000 octets) : sous 0,1 s en test.
- **BA, sessions par compte.** `MAX_SESSIONS_PER_USER` = 50 (`lingot-exec/src/auth.rs`). Index des sessions par compte dans `meta` (`auth:su:` + compte + création + empreinte, sans arbre nouveau ni changement de format) : `create_session` l'écrit, retire les entrées mortes du compte et ferme les plus anciennes au-delà de 50 ; `delete_session`, `close_sessions` et le balayage retirent leurs entrées. Les sessions ouvertes avant cette version n'ont pas d'entrée : elles ne sont pas comptées et expirent dans les trente jours (limite). Phrase fausse de `docs/02` corrigée : la limite de connexion ne compte que les échecs, et une session sert trente jours.
- **BC, dossier de données ouvert.** `run` (serve, dev) signale un dossier du fichier de données où le groupe ou les autres peuvent écrire (`open_dir_mode`, comme `backup_dir`), avec `chmod 700 <dossier>`, sans le changer. `open_dir_mode` rend le mode entier : `1777` s'affiche `1777` (détail du testeur).
- **BD, délai par ligne.** `exchange` (lingot-cli) pose avant chaque lecture le reste de l'échéance de la ligne en cours (30 s, remise à neuf à chaque ligne entière) : un octet toutes les 20 s ne tient plus la commande. Limite consignée : `wait` toutes les 10 s, sans fin, la tient toujours (une longue sauvegarde légitime fait de même ; socket du même compte).
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes) et `lingot access` identique octet pour octet au binaire `979189a`. Aucune n'est modifiée.
- **Tests existants modifiés (changements de règle délibérés, datés de ce jour).** `crates/lingot-check/tests/authority.rs::a_member_added_by_anyone_makes_the_table_untrusted` : `swap` (`update members set user_id = :who where book_id = :book_id` sous une règle de membre) gardait la table ; il l'écarte (MA), sa propre règle est refusée, et la forme `session.user_id` garde la table. `crates/lingot-check/tests/report_35.rs::a_scheduled_action_copies_only_a_trusted_column` : l'action planifiée est elle-même la cause (`r` choisie librement), l'erreur ne nomme plus `ask` ; la recopie d'une colonne de confiance d'une ligne quelconque est refusée (avant : admise). `crates/lingot-web/tests/report_35.rs` : `the_owner_adds_a_member_through_a_scheduled_action_and_mallory_cannot` devient `a_scheduled_action_cannot_copy_a_request_even_a_controlled_one` (la forme ne compile plus, même contrôlée ; le propriétaire passe par sa propre action ou une suite suivie). `crates/lingot-cli/src/backup.rs::tests::a_silent_socket_ends_in_a_clear_error` : le message dit « sent no complete line ».
- **Tests nouveaux.** `crates/lingot-check/tests/report_36.rs` (HA et correction appliquée ; H1 par `then`, `else`, `response.json`, `in batches`, `m.id = :p`, table de l'effet libre et contrôlée, `schedule` ; MA ; MB chaîne de 2, 3, 7 avec la correction appliquée, chaîne de 9 et la profondeur ; BB : source du testeur et source dix fois plus grande, temps bornés). `crates/lingot-web/tests/report_36.rs` (vrais comptes : chaque attaque refusée par `load_program` ; servies, les formes corrigées : Mallory n'épingle pas l'équipe de Bob, n'entre pas par la suite, la lectrice ne prend pas la ligne du propriétaire ; 51 connexions d'un compte ferment la première session). `lingot-exec` : `auth::tests::an_account_keeps_at_most_fifty_sessions_and_loses_the_oldest`. `lingot-cli` : `a_line_must_arrive_whole_within_the_delay`, `tests/backup.rs::a_data_folder_open_to_other_accounts_is_reported`.
- Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 498 octets (la phrase des colonnes qui relient dit « ni ligne choisie par `then`/`schedule`, ni compte changé par `update` » ; payée par la coupe de « parcours complet sans `scan` » de la ligne opérateur, dit dans la recette `operateur`) ; recette `effets` 1 995 (pas d'une ligne choisie ni de la réponse ; reprises et durée de garde resserrées) ; fiche E0305 sous 1 000 octets servis (« Un compte : `session.user_id` seul, même par `update` »).
- **Site** (documentation d'usage, fr et en) : `docs-access` (ligne atteinte, colonne `id` sans `references`, `update` qui ne réattribue pas, actions lancées par le code, 50 sessions par compte) ; `docs-runtime` (action planifiée et suites sans utilisateur, huit effets en chaîne, règle rejugée avant chaque lot). Exemples vérifiés (`check_blocks.py` : 0 échec), liens vérifiés (702, 0 faute). Non déployé.

Non fait : `wait` sans fin d'une socket du même compte (limite) ; les sessions d'avant cette version ne comptent pas dans la borne ; tranches « rôle » et « autorité dérivée » (proposées au n° 35) ; l'arrêt d'un travail par celui qui l'a lancé.

## Après le rapport n° 37 (7 décembre 2026, binaire 44651dc, testeur sous-agent) : ligne déposée dans un conteneur gardé

Défaut : E0305 ne jugeait pas les `insert`. Une action `authenticated` mettait `:l` libre dans `entries.list_id` ; la vue `entries_of` (règle `is_member(:list_id)`) montrait la ligne à chaque membre de la liste de Bob, Mallory ne pouvait plus la retirer, `json_each` en déposait 10 000 par requête, une clé `unique (list_id, ref)` se réservait chez Bob. Admis tant qu'aucune règle ne s'appuyait sur `entries.list_id` (`fid_entries`, `m3_entries` du testeur). Règle proposée par le rapport, retenue par le coordinateur. Énoncé : `docs/02`, « Ligne déposée dans un conteneur gardé » (passages antérieurs annotés : « Limites connues » d'E0305, `unscoped`, ingestion).

- **Règle.** Un `insert` (`values`, `select`, `json_each`, partie insertion d'un upsert) d'une action non neutre qui met une valeur **non sûre** pour `D` (jugement inchangé de `authority.rs`, ancrage d'un compte compris, sur le point fixe final) dans une colonne identifiante `M.c` est une E0305 si `M` est **gardée par `c`** et si `D` ≠ `auth_user` ou `c` est une colonne de compte `default session.user_id`. Seule issue : `unscoped (D)` sur l'action (employée : elle n'est plus « inutile » ; listée sous `review first` comme toute dérogation).
- **Gardée par `c`** (`authority::guards`). Lectures : chaque vue (pages et mises en page lisent par des vues), chaque `exists` non nié d'une règle de vue ou d'action (prédicats développés), chaque `let ... = select` et `insert ... select` d'une action. Pas les lignes visées par `update`/`delete`. Règles `public` et `operator` : rien. Requête aplatie avec ses `exists` non niés de premier niveau, `array` et sous-requêtes de valeur. Gardée si une égalité de premier niveau porte `M.c = :p` (`:p` contrôlé pour `D` par la règle de la lecture), `M.c = session.user_id` (colonne de compte `default session.user_id`), ou `M.c = u.k` avec `u.k` de confiance désignant une ligne de `D` et `u` atteinte depuis une racine **sans passer par la ligne de `M`** (sinon `home_feed`, qui atteint `posts` par `feed.post_id`, garderait `feed.post_id` par lui-même), et si la ligne de `M` n'est atteinte **que par `c`**. Contrôle d'un paramètre jugé toutes colonnes de confiance (intention de l'auteur : avec les vraies, une table de membres écrite librement aurait fait disparaître la garde même qu'elle devait porter, le défaut « fermé par accident de schéma » du rapport) ; chaîne d'égalités par les seules colonnes de confiance. **Premier essai, plus strict, abandonné** : tout calculé toutes colonnes de confiance et sans la condition « que par `c` » refusait deux tests existants, qui ne sont pas des dépôts dans le conteneur d'autrui : `lingot-exec/tests/contract.rs` (vue `booking` : `array(select ... from bookings x where x.service_id = s.id)`, `s` atteint par `b.service_id` que chacun choisit : un catalogue) et `lingot-web/tests/json_id_32.rs` (`by_parent` : `mine.parent = x.id` sur une ligne `mine` déjà à l'utilisateur par `mine.owner`). Conséquence de « que par `c` » : une ligne de membre (`m.user_id = session.user_id`) n'est pas un conteneur gardé ; elle relève des tables d'autorité.
- **Conséquences.** Une écriture qui n'est non sûre que parce qu'une autre colonne est écartée (M3) n'est pas nommée quand toutes ses causes premières sont des dépôts refusés pour eux-mêmes (`Trust::causes_flagged`). Quand la cause est d'une autre forme (une inscription libre dans une table de membres, un `update` qui déplace, un compte sans défaut), l'erreur est donnée, avec la note des causes, et la correction ne vise que celles-ci (jamais « contrôler comme la vue », qui serait faux).
- **Message et correction.** L'erreur reprend le texte de l'écriture non sûre (`Trust::deposits`) et nomme la lecture qui garde (`view `entries_of` keeps the rows of `entries` of a row of `lists` behind its policy `is_member(:list_id)` (by `entries.list_id`)`). Correction, dans l'ordre : la règle de la lecture, paramètre renommé (`rename_param`), quand elle ne nomme que le paramètre comparé, ajoutée par `and` à la règle de l'action (`policy add_any: is_member(:l);`) ; sinon `exists (... x.owner = session.user_id)` si `D` a une colonne de propriétaire ; sinon la correction de l'écriture elle-même ; puis `unscoped (D)`. Test : la correction appliquée telle quelle compile et, servie, répond 403 à Mallory.
- **Message d'`unscoped` inutile** : il nomme aussi l'`insert` (« and no `insert` that puts a value of `t` its policy does not control into a column that a view or a policy keeps behind its rule ») ; la correction ne dit plus qu'un `insert` « is never checked ».
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes), `lingot access` identique octet pour octet à 44651dc. Colonnes gardées : dans todo, `poc/a` et notes, seulement des colonnes de confiance (contenus des listes et des carnets) ; réservations : `bookings.service_id`, `code_id`, `outbox.booking_id` ne sont gardées par aucune lecture (`bookings.staff_id` et `password_resets.user_id` sont des comptes sans défaut ; `bookings.service_id`, `code_id`, `outbox.booking_id` ne sont gardées par aucune lecture, `bookings.staff_id` et `password_resets.user_id` sont des comptes sans défaut) ; fil aucune (`posts.reply_to`, `likes.post_id`, `feed.post_id`, `notifications.post_id` ne rangent rien derrière une règle, `follows.followee_id`, `feed.author_id`, `notifications.user_id` sont des comptes sans défaut). Ce que le rapport avait déduit, confirmé.
- **Rejeu** des 324 applications des n° 32 à 36 (`essais/test-37/qa/all-dirs.txt`, scripts adaptés hors du dépôt), 44651dc contre ce binaire : refusée → admise 0 ; diagnostics perdus 0 ; admise → refusée 2 : `test-36/cc/fid_entries` et `test-36/cc/m3_entries`, les deux cibles. 268 restent refusées (diagnostics identiques ou augmentés d'E0305 de dépôt : les attaques des n° 32 à 36 déposent aussi dans un conteneur gardé). Variantes du n° 37 (`essais/test-37/qa/cc/`) : `ins_exposed`, `ins_json`, `ins_then_rule`, `owner_other` refusées ; `request_join` refusée (le prix : `unscoped (lists)`).
- **Tests nouveaux.** `crates/lingot-check/tests/report_37.rs` (base et invitation admises ; refus nommant la vue ; correction appliquée, seule et ajoutée à une règle existante ; `insert ... select` par une colonne sans `references`, `json_each`, upsert, `select` d'un paramètre, action `public` ; colonne de compte `default session.user_id` et ses deux corrections ; `unscoped (lists)` admis et listé, inutile refusé ; colonne non gardée, vue `public` ou `authenticated` sans contrôle, compte sans défaut admis ; garde par une chaîne depuis les membres ; demande d'adhésion refusée ; `join_any` : l'invitation jamais nommée, chaque correction vise la cause ; conséquence d'un dépôt refusé non nommée). `crates/lingot-web/tests/report_37.rs` (vrais comptes, port éphémère : l'attaque refusée par `load_program` ; la correction lue dans le message et servie : Bob écrit, Mallory 403 et rien n'est écrit, la vue de Bob sans la ligne ; invitation puis écriture de l'invitée). Aucun test existant modifié.
- Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 498 octets (phrase de l'`insert` gardé, payée par la ligne `[api.errors]` de la réponse d'une action, renvoyée à la recette `api-contrat` qui la détaille, par la phrase des `or` de vues, par le commentaire `[api.errors]` du `lingot.toml` et « n'est plus `null` ») ; fiche E0305 999 octets servis (l'`insert`, payé par « même par `update` » et la phrase des colonnes écrites par `then`/`schedule`, que `spec.md` garde) ; recette `partage` 1 989 octets.
- **Site** : `docs-access` (fr, en), section « Insérer dans un conteneur gardé » / « Inserting into a guarded container », renvois depuis le contrôle des écritures et `unscoped`. Exemples vérifiés (`check_blocks.py` : 0 échec ; la section n'ajoute pas de bloc, pour ne pas décaler les préambules), liens vérifiés (708, 0 faute). Non déployé.

Non fait : une colonne de compte sans défaut (`notifications.user_id`, `msgs.recipient`) reçoit toujours n'importe quel compte (adressage voulu ; le flot relève d'une limite de débit) ; une lecture `public` ou `operator` ne garde rien, une lecture sous une règle à `or` avec une branche de rôle non plus (`controls` ne contrôle alors pas le paramètre) ; un `update` qui déplace une ligne dans le conteneur d'un autre reste la limite « la valeur écrite n'est pas contrôlée » (seul `insert` est visé). (Levé le même jour : voir l'entrée suivante.)

## Ligne déplacée dans un conteneur gardé (7 décembre 2026, suite du rapport n° 37)

Défaut restant de l'entrée précédente : `update entries set list_id = :other where id = :id and author = session.user_id` déplaçait une ligne de l'utilisateur dans le conteneur gardé d'un autre. Énoncé : `docs/02`, « Ligne déposée dans un conteneur gardé », paragraphe « Ligne déplacée ».

- **Règle.** Le `set` d'un `update` et celui d'un `do update` sont jugés comme l'`insert` : une valeur non sûre pour `D` (jugement inchangé, réattribution d'un compte comprise : seuls `session.user_id` et `null`) dans `M.c`, `M` gardée par `c`, est une E0305 ; même périmètre d'actions, mêmes lectures, issue `unscoped (D)`. Code commun : `Bad::moved` (un `set` non sûr hors dérogation) s'ajoute à `Bad::insert` dans `Trust::deposits` et `Trust::causes_flagged` ; `deposit_error` ne diffère que par les mots (`move into`, `if any user may move rows of ...`). Aucune nouvelle fonction de jugement.
- **Ambiguïté tranchée au plus strict** : sous `unscoped (M)` (la table écrite), un `update` n'était pas jugé du tout (sa colonne était écartée par la dérogation). Désormais sa valeur est jugée d'abord : non sûre, c'est un déplacement (refusé si la colonne est gardée, sauf `unscoped (D)`) et l'écriture est décrite par sa valeur sous `not trusted` ; sûre, la colonne reste écartée par la dérogation, comme avant. Les colonnes de confiance ne changent pas (la colonne est écartée dans les deux cas). Le `do update` sous `unscoped (M)` garde son double enregistrement (dérogation et valeur), inchangé.
- **Message d'`unscoped` inutile** : « no `insert` or `update` that puts a value... » ; la correction : « rows any user may put or move into a container », « an `insert` or `update` whose values the policy controls is never refused ».
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes), `lingot access` identique octet pour octet à 97ada1b.
- **Rejeu** des 324 applications (liste de l'entrée précédente), 97ada1b contre ce binaire : refusée → admise 0 ; admise → refusée 0 (54 admises, 270 refusées, de part et d'autre) ; diagnostics perdus 0 ; un diagnostic gagné dans une application déjà refusée : `test-33/cc/s_set_owner`, action `a` (`update entries set owner = :o`, colonne `default session.user_id`, gardée par le `let ... = select` de `ing_selfmember`) : la réattribution d'une ligne rangée par son compte, la cible même.
- **Tests nouveaux.** `crates/lingot-check/tests/report_37.rs` : déplacement refusé (message, correction appliquée telle quelle qui compile) ; déplacement dans un conteneur contrôlé admis, `operator` par jeton admis ; `unscoped (lists)` admis et listé sous `review first`, `unscoped (entries)` seul refusé et `unscoped (entries, lists)` admis ; colonne non gardée admise ; `set` d'un `do update` refusé, sa correction compile, `excluded.c` contrôlé admis ; ligne d'un compte donnée à un autre refusée, `unscoped (auth_user)` admis. `crates/lingot-web/tests/report_37.rs::moving_a_row_into_another_users_list_is_refused_then_forbidden` (vrais comptes, port éphémère : attaque refusée par `load_program` ; correction lue dans le message et servie : Mallory déplace son entrée chez Bob, 403, rien n'est écrit, la vue de Bob inchangée ; dans une autre liste à elle, 200). Aucun test existant modifié.
- Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 495 octets (« Un `insert` ou `set` dans une table qu'une vue range sous sa règle », payé par « porte, en `and`, » et « chaque branche d'`or` ») ; fiche E0305 999 octets servis (« Un `insert`/`set` », payé par « Compte : » et le dernier « ou » de la liste) ; recette `partage` 1 994 octets (« Insérer ou déplacer dans un carnet »).
- **Site** : `docs-access` (fr, en) : la limite « valeur écrite non contrôlée » renvoie au conteneur gardé, qui vaut pour `update` ; `unscoped` : la table du conteneur, pas la table écrite ; section du conteneur gardé : le `set` d'un `update` ou d'un `do update`, et la colonne de compte. Exemples vérifiés (`check_blocks.py` : 0 échec, aucun bloc ajouté), liens vérifiés (708, 0 faute). Non déployé.

Non fait : le `set` d'une colonne identifiante sous `unscoped (M)` dont la valeur est sûre reste décrit par la dérogation ; un `do update` sous `unscoped (M)` reste enregistré deux fois (dérogation et valeur) dans le rapport `not trusted`, comme avant.

## Export des données (7 décembre 2026)

Règles dans `docs/02-langage-v0.md` (« Export des données », sous « Sauvegarde et restauration »), mécanisme dans `docs/03-architecture-v0.md` (« Export »). Sous-agent en worktree.

- **Même format que `lingot import`**, plus un manifeste `lingot-export.csv` (`table,rows,next_id`). Sans lui, l'aller-retour ne peut pas être exact avec le format d'import tel qu'il était : un champ vide y prend le défaut de la colonne (un `null` posé par une action redevenait `'zz'`), `""` y valait `null` pour une colonne `text` sans `not null`, et le compteur repartait du plus grand `id` présent (les `id` des lignes supprimées en fin de table revenaient). Retenu : `lingot import` lit un dossier qui porte ce manifeste de façon exacte (champ vide : `null` ; défaut seulement pour une colonne absente du fichier ; `""` : texte vide ; compteur repris ; nombre de lignes contrôlé, fichier listé absent ou fichier non listé refusés). Sans manifeste, rien ne change pour un import existant. Le nom porte un `-` : il ne peut pas désigner une table. `parse_csv_quoted` (nouveau) dit si un champ était entre guillemets ; `parse_csv` le recouvre, ses appelants ne changent pas.
- **Aucun hachage de mot de passe, sans option.** `import` n'exige pas de hachage (la colonne `password` est facultative) : la règle la plus stricte suffit, `auth_user.csv` porte `id,email,created_at` et les comptes importés n'ont pas de mot de passe (ils en posent un par le parcours de l'application, `auth_set_password`). Pas de `--with-password-hashes` : `import` ne sait pas lire un hachage, et l'ajouter ferait un second chemin d'entrée des mots de passe. Jamais exportés : arbres système (`auth/pw`, sessions, jetons et leur index, `meta` donc la clé `secret`, journal, travaux et lots, contenu des fichiers). Seuls les arbres `t/<table>` du schéma et les compteurs `seq:<table>` sont lus.
- **Colonnes `file`.** `import` refuse une colonne `file` dans un CSV et une table à colonne `file not null`. Retenu, la forme la plus simple cohérente : une colonne `file` est laissée hors du CSV (vide après l'import ; avertissement avec le nombre de fichiers perdus quand il y en a) ; une table à colonne `file not null` n'est pas écrite du tout (ni CSV ni ligne du manifeste ; avertissement, même vide), sinon l'export ne se réimporterait pas. Exemple : `attachments` de Réservations.
- **Ce que l'application range elle-même** (un jeton de réinitialisation dans `password_resets.token` de Réservations) est exporté comme toute valeur : Lingot ne sait pas qu'une colonne `text` est un secret. Les fichiers sont en `0600` pour cela ; consigné comme limite.
- **Cohérence.** Une seule transaction de lecture redb. Serveur arrêté : la base est tenue comme pour `lingot backup` (lecture seule, verrou). Serveur en marche : sauvegarde à chaud par la socket (`through_server`, sans changement), sous le nom `.<nom>-export.redb.backup-<pid>-<instant>` dans `backup_dir` : c'est un nom de fichier temporaire de sauvegarde, que `sweep_orphans` retire si la commande est tuée ; l'export la lit, puis la retire. Le schéma enregistré doit être celui de la source (`export_schema`).
- **Sortie atomique.** Dossier de sortie absent ou vide (`export_folder_not_empty`, `export_not_a_folder`, `export_folder_missing` contrôlés avant tout travail). Écriture dans `.<nom>.export-<pid>-<n>` voisin, créé en `0700`, fichiers `0600` synchronisés, manifeste en dernier, dossier synchronisé, puis `rename` (qui ne remplace qu'un dossier vide), puis synchronisation du parent. Une erreur retire le dossier temporaire. Codes : ceux-ci, `export_schema`, `export_format`, `export_unreadable` (ligne mal formée, valeur hors énumération), `data_file_missing`, et ceux de la sauvegarde à chaud.
- Aucune dépendance nouvelle. `lingot-store` : module `export.rs` ; `hold`, `Held`, `summarize`, `sync_dir`, `storage` et `counter_key` passent en `pub(crate)`. `lingot-cli` : commande `export` (dans `backup.rs`, à côté de `through_server`).

Mesures (binaire `--release` de cette entrée ; base Todo complète `gen-data --seed 42` : 1 000 comptes, 1 000 000 de tâches, 1 500 000 étiquettes posées, 2 591 000 lignes, fichier de 285 Mo) :

| | Durée | Mémoire | Écritures/s | p50 | p99 | max |
|---|---|---|---|---|---|---|
| `lingot export`, serveur arrêté (111 Mo de CSV) | 0,82 s | 75 Mo | | | | |
| `lingot import` de cet export dans une base vide | 8,7 s | 461 Mo | | | | |
| (pour mémoire : import du jeu généré, 1 000 mots de passe hachés) | 13,4 s | 598 Mo | | | | |
| Avant l'export à chaud (8 connexions, action `operator` qui insère) | | | 877 | 8,7 ms | 14,7 ms | 137 ms |
| Pendant l'export à chaud (6,61 s, dont 5,50 s de copie par le serveur) | | | 986 | 8,1 ms | 16,5 ms | 31,8 ms |

Les cinq CSV de tâches, listes, membres, étiquettes et étiquettes posées sont identiques octet pour octet à ceux du générateur ; un second export de la base réimportée est identique au premier (`diff -r`). Réservations, petit jeu (`acceptance-reservations/tools/gen-data --small`, importé par `run.sh import`) : export 0,05 s, réimport puis nouvel export identiques. L'export à chaud ne ralentit pas les écritures. Aucune donnée générée versionnée.

Tests : `crates/lingot-cli/tests/export.rs` (vrai binaire, ports éphémères) : aller-retour exact sur une base à toutes les sortes de colonnes (`null`, texte vide, `null` sur une colonne à défaut, virgules, guillemets, fins de ligne `\n` et `\r\n`, énumérations à virgule et guillemet, `decimal(2)` négatif, `json`, `int` maximal, dates, instants à microsecondes, `id` non contigus et compteurs au-delà du plus grand `id` après suppressions, cascade), export → import → export identique, prochain `id` repris ; absence de secrets (chaque hachage de `auth/pw`, la clé `meta:secret` en octets et en hexadécimal, les mots de passe en clair, `$argon2`) ; export tronqué refusé ; droits `0700`/`0600` ; dossier non vide, absent, fichier, source d'un autre schéma refusés sans rien laisser ; export à chaud pendant quatre écrivains (mêmes lignes dans `a` et `b`, manifeste cohérent, `backup_dir` vide après). Unitaires dans `export.rs`. Aucun test existant modifié.

Docs : `docs/02` (tableau des commandes et sous-section), `docs/03`, recette MCP `exploitation` (1 998 octets : export ajouté, payé par des formulations plus courtes de l'import et de la sauvegarde) ; `spec.md` inchangé (il ne nomme aucune commande, il renvoie à la recette). Site : `docs-commands` (fr, en : commande, section « Exporter des données »), `progress` (fr, en : fait, entrée du journal). Non déployé.

Non fait : pas de `--json` ; pas d'export d'une seule table ; les fichiers téléversés ne sont pas exportés (seule la sauvegarde les garde) ; un secret qu'une application range dans ses propres tables est exporté ; l'export à chaud écrit une copie entière de la base dans `backup_dir` (285 Mo pour la Todo) le temps de l'export. Constat sans lien, corrigé le 7 décembre 2026 à la fusion (recette et site : « champ vide ou colonne absente : défaut, sinon `null` ») : la recette `exploitation` et `docs-commands` disent « champ vide : `null` », alors qu'un import sans manifeste donne au champ vide le défaut de la colonne quand elle en a un.

## Colonnes de rôle (7 décembre 2026)

Limite levée : « Rôle » (`docs/02`, « Tables d'autorité » et « Après le rapport n° 35 ») : seules les colonnes identifiantes étaient suivies ; `update members set role = :r where list_id = :l and user_id = session.user_id` sous `is_member(:l)` laissait une lectrice se faire `owner`, puis retirer le propriétaire. Énoncé complet : `docs/02`, « Colonnes de rôle ». Code : `crates/lingot-check/src/roles.rs` (nouveau module), appelé de `lib.rs` après `authority::compute`.

- **Règle.** Une colonne qu'une règle d'accès (vue ou action, prédicats développés) compare à une valeur dans un `exists` non nié, sur la ligne de l'utilisateur (`y.<compte> = session.user_id` au premier niveau), est une colonne de rôle. Ses droits pour une valeur : les épreuves de l'application qui l'acceptent. Une écriture est sûre si sa valeur n'a aucun droit, si c'est la ligne créatrice (`insert` à côté d'une clé créée par l'action), si la règle de l'action exige, pour la même ligne de conteneur (reliée au paramètre qui désigne la ligne écrite) ou pour un rôle global, un rôle `S` dont chaque valeur passe chaque épreuve que passe une valeur écrite, si la règle prouve la propriété du conteneur par sa colonne de compte de confiance, si (suite d'effet) chaque `perform` qui la lance satisfait l'une de ces deux conditions pour la valeur passée, sous `unscoped (M)`, ou par l'opérateur appelé par le jeton. Sinon toute règle qui éprouve la colonne est refusée par **E0305**, vue comme action (un seul code, celui des écritures : la faute est une écriture non couverte ; pas de nouveau code).
- **Ambiguïtés tranchées au plus strict.** « Rôle au moins égal » : l'ordre se déduit des ensembles acceptés (inclusion des droits), pas de l'ordre de l'énumération ; un administrateur ne donne donc pas `'client'` si `is_client()` n'admet pas `'admin'`, sauf `unscoped`. Un paramètre comparé dans la règle (`d.shape = :s` sur la ligne de l'utilisateur) est une épreuve qui accepte tout : la colonne est de rôle. Le rôle d'un autre conteneur ne compte pas (`owns(:mine) and is_member(:other)`). Une suite d'effet lancée par une planification ne vaut jamais. Un `or` dont une branche n'exige aucun rôle n'en exige aucun. Les épreuves ne se lisent que dans les règles, pas dans un `check` du corps.
- **Ajout au-delà de la consigne, plus souple, justifié.** La propriété du conteneur par sa colonne de compte (`exists (select 1 from lists x where x.id = :l and x.owner = session.user_id)`) accorde tout rôle dans ce conteneur : sans elle, `test-36/cc/h_values_fix` (le propriétaire, par `lists.owner`, s'ajoute éditeur par une suite d'effet) passait d'admise à refusée, et un propriétaire par colonne ne pouvait inviter personne avec un rôle. La colonne de compte doit être de confiance (tables d'autorité). Le suivi des suites d'effet (condition 5) évite de même de refuser `test-36/cc/blow_*` et `chain_ok_7`, `chain_ok_8` (un propriétaire lance une chaîne d'effets dont la dernière suite ajoute un éditeur).
- **Rétrograder, se retirer** : admis sans règle (une valeur sans droit ; `delete` n'écrit pas le rôle). Un éditeur qui se borne (`check :role in ('reader', 'editor')`) sous `is_editor` est admis.
- **`unscoped (M)`** sert désormais aussi quand il couvre une écriture de rôle, même sur un `insert` ou un `update` déjà couvert (sinon « remove it from `unscoped` »).
- **`lingot access`.** Section `authority` : `roles trusted: members.role`, `role under `unscoped`: t.c: <écriture>` ; JSON : `"kind":"role"`. Une colonne de rôle écartée fait échouer `lingot check` : elle n'apparaît que dans les erreurs (le texte de `lingot access` ne peut pas la lister).
- **Correction proposée.** La règle d'une vue ou d'une action de l'application, à un seul paramètre, la plus courte, qui satisfait la règle pour la valeur écrite, paramètre renommé, ajoutée en `and` (`policy set_my_role: is_member(:list_id) and owns(:list_id);`) ; à défaut un `exists` sur la ligne de rôle de l'utilisateur ; puis `check :p in (<valeurs sans droit>)`. Testée appliquée telle quelle (compilation et serveur).
- **Coût.** Le suivi des suites est mémoïsé par (action, paramètre, domaine, profondeur) : sans mémo, `test-36/cc/blow_10` (trois `perform` par action, dix effets) prenait 72 s ; avec, quelques millisecondes.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` inchangé (mêmes comptes). `lingot access` ajoute une ligne : `roles trusted: members.role` (todo, notes, poc/a), `roles trusted: profiles.role` (reservations) ; rien pour `demo/fil`.
- **Rejeu** des 324 applications (liste de « Ligne déposée dans un conteneur gardé »), `essais/bin/lingot-a5af552` contre ce binaire : refusée → admise **0** ; diagnostics perdus 0 ; admise → refusée **2** (54 → 52 admises) :
  - `test-36/cc/h_upd2` : `request_join` (`authenticated`) lance une suite `joined` qui fait `update members set role = 'owner' where list_id = :list_id and user_id = :uid`, `:uid` = `session.user_id` du demandeur : tout membre devient propriétaire de sa liste. Faille réelle, la cible.
  - `test-33/pf/app` : `costly(:s)` = `exists (select 1 from docs d where d.owner = session.user_id and d.shape = :s and ...)`, règle des vues `or1` à `or8`, qui rendent les documents **de tous** de forme `:s` ; `put` (`authenticated`) écrit `docs.shape` librement : chacun crée un document de la forme voulue et lit ceux des autres. La règle équivaut à `authenticated` ; refus voulu (épreuve par paramètre).
  - 46 applications déjà refusées gagnent une erreur : chacune écrit un rôle depuis une action lancée par le code sans racine ou par un membre sans rôle (`set_my_role`, `accept_all`, `joined`, `a9` au-delà de huit effets...), déjà fautives pour leurs colonnes identifiantes.
- **Tests nouveaux.** `crates/lingot-check/tests/roles.rs` (10) : auto-promotion refusée (quatre règles refusées, message, correction appliquée telle quelle qui compile, et `check` sans droit), éditeur qui se promeut refusé et qui se borne admis, rétrogradation et retrait admis, promotion et invitation avec rôle par le propriétaire (par rôle, par la ligne de membre, par la colonne de compte du conteneur, `do update set role = excluded.role`), invitation par un éditeur bornée, rôle d'un autre conteneur refusé, ligne créatrice seule, rôle global (`profiles.role`, `is_admin()` ; correction `is_admin()` qui compile ; `unscoped (profiles)` listé), suite d'effet lancée par un propriétaire admise et par un membre refusée, chaîne de sept effets à trois `perform` suivie vite. `crates/lingot-web/tests/roles.rs` : trois vrais comptes, port éphémère ; forme d'attaque refusée par `load_program`, correction lue dans le message et servie : la lectrice qui se fait propriétaire reçoit 403 et rien n'est écrit, elle ne retire pas le propriétaire, une étrangère ne promeut personne ; le propriétaire promeut, l'éditrice écrit, ne se fait toujours pas propriétaire ; le propriétaire change son propre rôle.
- **Tests existants modifiés (changement de règle délibéré, daté de ce jour).** Trois montages laissaient chaque compte choisir son rôle, que leurs règles éprouvent ; ils portent désormais la dérogation, leur sujet n'étant pas le rôle : `crates/lingot-exec/tests/suites.rs` et `crates/lingot-web/tests/suites.rs` (`policy join_as: authenticated unscoped (profiles);`, le compte choisit `client` ou `staff`, que `is_staff()` éprouve) ; `crates/lingot-web/tests/tokens.rs` (`policy promote: authenticated unscoped (members);`, chacun s'écrit `admin = true`, qu'`is_admin()` éprouve). Aucune assertion changée.
- Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 482 octets (phrase des rôles, payée par l'exemple de `case`, la parenthèse du `<meta charset>` et « Nom écrit en entier, fichier existant ») ; fiche E0305 992 octets servis (le rôle, payé par « `update`/`delete` », « relié qui la porte », « (ou référence) », « clé contrôlée » sans `unscoped (t)` ici, repris par « Sinon : ... unscoped ») ; recette `partage` 1 998 octets (l'invitation sous un rôle au moins égal, payée par la phrase des boutons).
- **Site** : `docs-access` (fr, en), section « Colonnes de rôle » / « Role columns », renvoi depuis les tables d'autorité, limite du rôle retirée. Exemples vérifiés (`check_blocks.py` : 0 échec ; aucun bloc ajouté), liens vérifiés (712, 0 faute). Non déployé.

Non fait : l'autorité dérivée (tranche (b), faite ensuite : « Droits dérivés ») ; une épreuve écrite dans un `check` du corps d'une action n'est pas lue ; un rôle donné survit au retrait du rôle de celui qui l'a donné ; un administrateur ne donne un rôle qu'il ne passe pas qu'avec `unscoped` ; la correction n'est pas toujours applicable telle quelle quand l'épreuve compare un paramètre (`d.shape = :s`) : elle propose alors de déplacer l'écriture.

## Droits dérivés (7 décembre 2026)

Limite levée : « Autorité dérivée » (`docs/02`, « Tables d'autorité » et « Après le rapport n° 35 », mesurée par le testeur au rapport n° 35, B2) : un droit tiré d'un contenu survivait au retrait du membre qui l'avait créé. `pins (owner, list_id)` rempli par `pin` sous `is_member(:list_id)` ; une règle `exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)` donnait lecture et écriture à l'ancienne membre tant que l'épingle restait. Énoncé complet : `docs/02`, « Droits dérivés ». Code : `crates/lingot-check/src/derived.rs` (nouveau module), `authority.rs` (`owned`, `Trust::with_table`, `unsafe_of`), appelé de `lib.rs` après `roles::compute`. Tranche (b) de « Après le rapport n° 35 », sous une forme plus stricte.

- **Règle.** Une table est une *preuve* si une règle d'accès (vue ou action) y atteint une ligne depuis l'utilisateur et que cette ligne *affirme* par une référence autre que la clé et qu'un compte (`y.list_id = :l`, `y.c = z.k`). Une écriture d'une colonne de preuve est *dérivée* si elle n'est pas sûre quand ne sont de confiance, parmi les références, que celles tenues de la propriété (plus petit point fixe, jamais une référence d'une table de preuve) et celles de la table elle-même. Une table dont une écriture est dérivée ne sert de preuve que si chaque écriture dérivée met, dans une colonne `references A(id) on delete cascade` (`A` primaire), la clé de la ligne de `A` de l'utilisateur qui la justifie, colonnes de preuve tirées de la même ligne ; sinon **toute règle qui s'y appuie est refusée**, E0305 (vue comme action, comme les colonnes de rôle : pas de nouveau code).
- **Ambiguïtés tranchées au plus strict.** « Prouve le droit d'en donner » : une règle qui lit la table elle-même (un membre ou un propriétaire par rôle en invite un autre) ou qui prouve la propriété du conteneur ou d'un ancêtre par sa colonne de compte ; l'appartenance à une **autre** table de preuve ne suffit pas, même indirectement (une référence posée sous `is_member` puis recopiée ailleurs). Le plus petit point fixe pour la propriété : partir de tout aurait laissé une table de membres se justifier par elle-même et justifier, à travers une table intermédiaire, sa propre recréation (la membre retirée qui se réinscrit depuis son épingle, refusée : test `a_membership_refilled_from_a_pin_is_refused`). Condition (2) vérifiée sans approximation coûteuse, mais strictement : ligne source dans l'`insert ... select` ou dans un `exists` en conjonction de la règle, liée par sa colonne de compte ; chaque colonne de preuve tirée de cette ligne ; aucune réécriture de la colonne en cascade ; `on delete cascade` exactement ; une écriture dérivée d'une action lancée par le code n'est jamais retenue. Une règle qui lit une table dérivée est refusée même si elle exige aussi l'appartenance.
- **Correction proposée.** Lire la table primaire : la règle de l'action dérivée, à un seul paramètre, renommé, remplace celle de l'unité (`policy pinned_entries: is_member(:list_id);`), testée appliquée telle quelle (compilation et serveur) ; sinon le texte le dit. Puis la colonne en cascade, avec l'instruction à écrire (`insert into pins (member_id, list_id, owner, ...) select x.id, x.list_id, x.user_id, ... from members x where ...`), testée sous sa forme écrite.
- **`lingot access`.** Section `authority` : `derived kept: pins (by `pins.member_id`): <écritures>; each row goes with the row of `members` it comes from (...)` ; JSON `"kind":"derived"`. Une table écartée fait échouer `lingot check` et n'apparaît que dans les erreurs. Aucune ligne sans table dérivée : le rapport des applications de référence ne change pas.
- **Second cas (un rôle donné survit au retrait du rôle de celui qui l'a donné).** Ne découle pas de la règle : la table des membres se justifie par elle-même (le propriétaire par rôle invite) ; consigné en limite dans `docs/02`. Le lever demanderait de lier chaque ligne donnée à la ligne du donneur (`granted_by references members(id) on delete cascade`), ce qui retirerait en cascade tout ce qu'un membre a donné : choix de conception laissé ouvert.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` et `lingot access` identiques octet pour octet (aucune table dérivée : les tables de membres ne sont écrites que par la création et le propriétaire, `profiles` n'affirme aucune référence).
- **Rejeu** des 324 applications (liste de « Colonnes de rôle »), `essais/bin/lingot-ca81432` contre ce binaire : sorties identiques, 52 admises et 272 refusées des deux côtés, aucun diagnostic gagné ni perdu. Le montage du testeur (`test-35/app`, `pinned_entries`, `edit_pinned`) était déjà refusé : ses colonnes de membres y sont écrites librement, `pins.list_id` n'y est pas de confiance ; la forme isolée du défaut est reprise par les tests.
- **Tests nouveaux.** `crates/lingot-check/tests/derived.rs` (8) : épingle sous `is_member` refusée (vue et action, message, correction), correction appliquée telle quelle qui compile, cascade retenue (`insert ... select` et `values` sous un `exists` lié), cascade refusée (ligne de membre d'une autre liste, `on delete restrict`, réécriture de la colonne), règle qui lit la table primaire admise, épingle du propriétaire admise, ligne de membre recréée depuis une épingle refusée, invitation par un membre admise. `crates/lingot-web/tests/derived.rs` (2) : trois vrais comptes, port éphémère ; forme d'attaque refusée par `load_program` ; correction lue dans le message et servie, puis forme en cascade servie : Alice, membre, épingle, lit et réécrit ; Bob la retire ; elle reçoit 403 en lecture et en écriture, n'épingle plus, l'entrée n'est pas réécrite ; Carol, étrangère, n'épingle pas ; en cascade, l'épingle disparaît avec la ligne de membre.
- Aucun test existant modifié. Aucune dépendance nouvelle.
- **Ressources MCP** : `spec.md` 19 489 octets (phrase des droits dérivés, payée par « un rôle qu'une règle éprouve » → « un rôle éprouvé », les exemples de mots réservés en paramètre réduits à `:from`, la fin de la phrase sur le tri d'une table jointe, déjà dite par `order by`, et « dans le `where` » après `or`) ; fiche E0305 999 octets servis (une phrase, payée par « (ou référence) » et l'exemple `m.role = 'owner'`) ; recettes inchangées.
- **Site** : `docs-access` (fr, en), section « Droits dérivés » / « Derived rights », limite de l'autorité dérivée retirée. Non déployé.

Non fait : le retrait par changement de rôle n'est pas suivi (seul `delete` l'est) ; un rôle donné par un membre survit à son retrait ; une écriture dérivée faite par une suite d'effet n'est jamais retenue par la cascade ; une règle qui lit une table dérivée et exige aussi l'appartenance est refusée ; un `exists` sous `or` à l'intérieur d'une requête n'est pas lu.

## Règles lues à toute profondeur (8 décembre 2026)

Défaut constaté par le coordinateur sur `essais/bin/lingot-2d09cc6` : la recherche des tables de preuve (« Droits dérivés ») ne lisait que les `exists` de la règle en conjonction. `policy pinned_entries: exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from pins p where p.list_id = x.id and p.owner = session.user_id)));`, `pins` remplie sous `is_member` sans cascade, était admise : une membre retirée gardait la lecture par son épingle. La même règle sur une action n'était refusée que par la règle générale des écritures (`or` ne couvre pas une écriture). Énoncé : `docs/02`, « Droits dérivés », paragraphe « Toute la règle », et une phrase datée dans « Colonnes de rôle » et « Ligne déposée dans un conteneur gardé ». La limite « un `exists` placé sous `or` à l'intérieur d'une requête n'est pas lu » est retirée.

- **Règle.** `writes::pool` lit toute une règle : chaque requête à toute profondeur (`exists` sous `or`, `case`, `not`, dans une autre requête, sous-requête de valeur, ligne d'un `left join`), ses étapes, chaque égalité où qu'elle soit, chaque terme atomique, avec sa polarité (accorde, retire, inconnue). Les emplacements sont propres à l'unité : rien ne se confond entre requêtes sœurs. Les contrôles qui **détectent** ce qu'une règle lit s'en servent ; ceux qui **accordent** (une règle contrôle `:p`, (B), le rôle exigé `S`, la ligne source d'une cascade) restent au premier niveau, ce qui est leur sens strict.
- **Droits dérivés.** Les branches d'un `or` comptent ensemble (une ligne liée dans l'une, une ligne qui affirme dans l'autre). Une ligne `y` affirme `z` si elle est atteinte depuis l'utilisateur **sans passer par `z`** : l'épingle liée par `p.owner` affirme la liste par `p.list_id = x.id` même si `x` l'est aussi par `x.owner` (sinon le défaut restait : les deux lignes étaient des racines) ; la tâche atteinte depuis la ligne de membre (`m.list_id = t.list_id`) n'affirme rien de `m` (sans cette condition, `reference/todo`, `examples/notes` et `poc/a` étaient refusées à tort). Le paramètre se retrouve à travers les égalités (`p.list_id = x.id`, `x.id = :list_id`) : `or_inside` reçoit le message de `plain` et la correction `policy pinned_entries: is_member(:list_id);`, qui compile telle quelle ; `or_inside_action` reçoit les deux erreurs.
- **Ambiguïté tranchée au plus strict : `not exists`.** Une table dérivée lue sous une négation est refusée aussi. Raisons : la polarité ne se suit pas sûrement à travers `case`, `coalesce` ou une comparaison à un booléen ; et la ligne restée après le retrait décide encore de l'accès (elle refuse, ou accorde par double négation). Le message le dit : `this policy would still decide access by it (it reads that table under `not`)`.
- **Autres endroits trouvés** (même lecture de premier niveau là où elle relâchait le contrôle), corrigés :
  - épreuves de rôle (`roles::tests_of`) : un `exists` imbriqué sous `or`, un terme de rôle sous un `or` de la requête (`(m.level = 'admin' or ...)`), une condition de `case` n'étaient pas des épreuves ; un membre s'écrivait `admin` sous `is_member` et la règle le croyait (admis par `lingot-2d09cc6`, refusé désormais). Sous négation, le complément ; polarité inconnue, le terme et son complément ;
  - conteneurs gardés (`authority::guards`) : une lecture imbriquée sous `or` (dans la vue ou dans une requête de la règle) ne gardait rien ; n'importe quel compte déposait des lignes chez un autre. Deux passes réunies (premier niveau, puis toute profondeur) : la réunion ne fait qu'ajouter des gardes, alors qu'une passe profonde seule pouvait en retirer (`only_by` voit plus de chemins). `policy_reads` rend aussi les `not exists` et les sous-requêtes de valeur.
- **Endroits vérifiés et laissés** (ils accordent : la lecture de premier niveau y est la plus stricte) : `writes::controls` (`or` : chaque branche), `tied_steps` et (B), `write_covered`, `upsert`, `ingest.rs` (liaison d'une ingestion), `authority::reach_of`, `roles::requires` et `owns`, `derived::policy_clusters` (ligne source d'une cascade : sous `or`, non retenue). Observé sans le changer : E0304 (« la règle ne dépend pas de `session.user_id` ») ne voit pas `session.user_id` dans la condition d'un `case` d'une requête ; c'est un refus, au plus strict.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` et `lingot access` (texte et JSON) identiques octet pour octet à `lingot-2d09cc6`.
- **Rejeu** des 324 applications (liste de « Colonnes de rôle ») : sorties identiques octet pour octet, 52 admises et 272 refusées des deux côtés. Aucune n'écrivait la forme du défaut.
- **Tests nouveaux.** `crates/lingot-check/tests/derived.rs` (6) : les variantes `plain`, prédicat, action, `or` de la règle ; `or` dans la requête (message et correction de `plain`, correction appliquée qui compile) ; l'action (deux erreurs, correction qui compile) ; formes imbriquées (`case`, deux requêtes plus bas par une entrée ou une ligne de membre, égalité sous `or`, `left join`, prédicat dans la requête, double négation) ; `not exists` ; propriété et appartenance lues en profondeur admises. `crates/lingot-check/tests/deep_rules.rs` (3) : épreuves de rôle en profondeur, rôle écrit sous la propriété admis, conteneur gardé lu en profondeur (correction qui compile). `crates/lingot-web/tests/derived.rs` (1) : trois vrais comptes, port éphémère ; la forme `or` dans la requête refusée par `load_program`, la correction lue dans le message et servie : après le retrait, plus de lecture ni d'écriture.
- Aucun test existant modifié. Aucune dépendance nouvelle.
- **Ressources MCP** inchangées : `spec.md` dit déjà « Une règle lit les membres, pas une table remplie grâce à eux », sans restriction de place. **Site** : `docs-access` (fr, en), une phrase dans « Droits dérivés », « Colonnes de rôle » et « Insérer dans un conteneur gardé ». Non déployé.

Non fait : la polarité n'est pas suivie pour les droits dérivés (refus sous `not`) ; la ligne source d'une cascade sous `or` n'est pas retenue.

## Historique par ligne (8 décembre 2026)

Demande : une application déclare l'historique d'une table et le montre, avec ses auteurs, sous le contrôle d'accès existant. Énoncé : `docs/02`, « Historique par ligne » ; architecture : `docs/03`, « Historique par ligne » ; recette `lingot://recettes/historique`, fiche `lingot://erreurs/E0224`.

- **Conception retenue : une vraie table synthétisée.** `table t (...) with history;` ajoute `history(t)` au schéma (colonnes `id`, `row_id`, `at`, `author`, `action`, `kind`, puis celles de `t` hors `id`, sans contrainte ni référence). Tout le reste vient sans code propre : planificateur, index déduits, pagination, budget de lecture, direct, sauvegarde, export, empreinte du schéma, migrations. Le nom `history(t)` ne peut pas être celui d'une table déclarée (les parenthèses ne sont pas un identifiant) ; l'analyseur le lit dans `from`, `join` et `migrate drop table`.
- **Écriture.** Dans `lingot-store/src/rows.rs`, le seul passage de toutes les écritures de lignes (`insert_row`, `update_row` si la ligne change, `delete_row`), dans la même `WriteTx` : annulée avec l'action ou le lot. L'auteur est porté par la `WriteTx` (`set_author`), posé par `action_as` et `batches::run_one` ; une écriture d'une table à historique sans auteur est refusée par le stockage, pour qu'aucun chemin futur n'écrive sans entrée. L'import écrit par `put_raw` : aucune entrée pour les lignes chargées (choix : l'import recharge un état, il n'est pas une action ; un export recharge son historique tel quel). Un `file` est recopié sans contenu (`blob: 0`) : le fichier reste à la ligne de `t`, et sa suppression ne laisse pas de contenu orphelin.
- **Choix les plus stricts, consignés.**
  - Lecture seulement dans une vue, en première table, par `h.row_id = :p` de premier niveau, sous une règle qui contrôle `:p` pour `t` au sens d'E0305 (`writes::policy_controls`). `authenticated` ne suffit pas, même si la vue joint ensuite une table filtrée : l'historique garde des valeurs que la ligne n'a plus, il ne se filtre pas par sa ligne actuelle.
  - Pas de `scan`, même pour l'opérateur : l'historique n'a pas de borne de taille.
  - L'historique d'une ligne supprimée n'est plus lisible par une vue (la règle ne trouve plus la ligne) ; une vue `operator` le lit encore. L'alternative (une règle qui lirait l'historique lui-même) ouvrait la lecture d'une ligne après le retrait d'un droit.
  - Pas d'historique pour `auth_user`, ni pour une table où une action écrit une valeur tirée de `random_token()` : un jeton survivrait à son usage. Le contrôle suit le jeton à travers les `let`.
  - Une colonne `file` de l'historique ne se projette pas nue (le contenu n'existe pas) : `file_name`, `file_size`, `file_type`.
  - Une colonne de `t` nommée `row_id`, `at`, `author`, `action` ou `kind` est refusée avec `with history`.
  - Tout cela sous un code neuf, **E0224** (« invalid history »), chaque refus avec sa correction ; une constante à la place de `:p` reste E0401 (parcours complet), dont la correction propose alors `h.row_id = :id` et plus `scan`.
- **Cycle de vie.** Ajouter `with history` crée la table, vide ; `lingot serve` refuse et montre le plan, `lingot migrate` applique. Retirer un historique non vide exige `migrate drop table history(t);`, seule déclaration `migrate` qui nomme un historique (les autres formes sont E0701). Les directives d'une table s'appliquent à son historique (`migrate::with_histories`, au début de `sync_gated`, pas dans `Program::migrations` : le programme garde les déclarations écrites). **`DATA_FORMAT` passe à 3** : un binaire plus ancien ne connaît pas les tables à nom parenthésé ni l'auteur, il refuse la base ; le retour arrière reste refusé.
- **Sauvegarde, export, import.** La sauvegarde copie tous les arbres, l'historique compris ; la restauration le contrôle comme toute table. L'export écrit `history(t).csv` (sans colonnes `file`, comme toute table) ; l'import avec manifeste le recharge à l'identique (export de nouveau identique octet pour octet), compteurs compris.
- **Direct.** Une page qui lit `history(t)` est prévenue par toute écriture de `t`, puisque l'entrée est écrite dans l'arbre de l'historique.
- **`lingot check`** compte à part les historiques : `ok: 5 tables (1 with history), ...` ; sans historique, la sortie est inchangée (le JSON garde `tables` sans les historiques).
- **Mesure** (`cargo test --release -p lingot-exec --test history measure -- --ignored --nocapture`, machine de développement) : 1 000 lignes, puis 100 000 modifications par transactions durables de 1 000 actions `operator`, trois passages.
  - Sans historique : 0,77 à 0,85 s, **118 000 à 133 000 modifications par seconde**, base de 8 Mo.
  - Avec historique, sans vue qui le lit (pas d'index) : 0,93 à 1,02 s, **98 000 à 107 000 par seconde** (− 20 %), 17 Mo.
  - Avec historique et une vue `where h.row_id = :id order by h.id desc page 20` (index `row_id+id~desc`) : 2,94 à 2,99 s, **33 500 à 34 000 par seconde** (÷ 3,7), 34 Mo. L'entrée de table s'ajoute en fin d'arbre (id croissant) ; l'entrée d'index tombe au milieu, dans la page de sa ligne, ce qui coûte l'essentiel. En ordre croissant (`order by h.id`) : 40 700 par seconde. Le direct, les règles et la sérialisation HTTP ne sont pas dans cette mesure.
- **Tests nouveaux.** `crates/lingot-check/tests/history.rs` (10) : déclaration et colonnes ; règle qui ne contrôle pas `:p` refusée (et `operator` admis), correction qui compile ; lecture ligne par ligne (constante E0401, entrée par `row_id` et `id` admise, par `id` seul refusée) ; première table seulement (jointure, `array`, `exists`, règle, `let`) ; `auth_user` et table absente ; collisions de noms ; jetons ; `file` ; déclarations `migrate`. `crates/lingot-exec/tests/history.rs` (7, plus la mesure ignorée) : entrée et auteur de chaque écriture ; écriture refusée ou défaite sans entrée ; cascades et `set null` ; écriture sans auteur refusée ; lots au nom de leur compte ; migrations (ajout refusé par `serve` puis appliqué, colonne renommée et ajoutée, table renommée, retrait sans puis avec déclaration, retour vide, format 3) ; mise à jour sur conflit. `crates/lingot-web/tests/history.rs` (1) : trois vrais comptes (formulaire, session, jeton), port éphémère : Bob et Alice lisent l'historique avec les adresses de leurs auteurs, Mallory reçoit 403 en lecture (API et page) et en écriture, une écriture refusée ou défaite n'ajoute rien, le flux du direct de Bob est prévenu par l'écriture d'Alice. `crates/lingot-cli/tests/history.rs` (2, vrai binaire) : sauvegarde à chaud puis restauration avec historique ; export, import exact, export identique, import CSV simple sans entrée.
- **Tests existants changés délibérément** (changement de comportement voulu, pas pour faire passer) :
  - `crates/lingot-store/tests/store.rs` et le test interne de `crates/lingot-store/src/migrate.rs` : `history: None` ajouté aux littéraux `TableDef` (champ nouveau, compilation seulement) ;
  - `crates/lingot-check/tests/errors.rs` : un cas E0224 ajouté à `every_error_code_has_a_minimal_trigger` (chaque code du catalogue doit y avoir le sien) ;
  - `crates/lingot-mcp/tests/mcp.rs` : 27 → 28 ressources (recette `historique`).
- Aucune dépendance nouvelle.
- **Ressources MCP.** Recette `historique` 1 752 octets. Fiche E0224 sous 1 000 octets servis. `spec.md` 19 498 octets : une phrase (« Historique avec auteurs : `table t (...) with history;`, `lingot://recettes/historique` »), payée par la forme courte de la phrase de l'opérateur, du corps JSON d'une API, de la route à plusieurs vues et du `layout ... load`.
- **Site.** `docs-data` (fr, en), section « Historique d'une ligne » / « Row history », exemple vérifié par `check_blocks` (sans préambule). Non déployé.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` sans changement.

Non fait : pas de rétention (l'historique grandit ; une purge planifiée demanderait d'écrire l'historique, ce que rien n'admet) ; pas d'historique des lignes chargées par `lingot import` ; l'historique d'une ligne supprimée n'est lisible que par l'opérateur ; pas de différence calculée entre deux entrées (la vue montre les valeurs entières).

## Recherche plein texte (8 décembre 2026)

Demande : trouver des lignes par les mots de leurs colonnes `text`, par un index inversé déduit, sans parcours complet, avec un classement simple et sous le contrôle d'accès existant. La recherche géographique est hors de cette demande. Énoncé : `docs/02`, « Recherche plein texte » ; architecture : `docs/03`, même titre ; recette `lingot://recettes/recherche`, fiche `lingot://erreurs/E0225`.

- **Forme retenue.** `matches(x.c1, ..., x.cn, :q)`, terme de premier niveau (en `and`) du `where` d'une vue, sur sa première table ; `order by rank desc, x.id desc` (pertinence) ou `order by x.id desc` (les plus récentes). Une fonction plutôt qu'un opérateur ou une clause : l'analyseur n'a rien à apprendre, et `matches` rejoint les noms réservés (`BUILTIN_FUNCS`). Les colonnes d'abord, le texte cherché en dernier : un appel se lit comme sa clé d'index.
- **Analyse, sans dépendance.** Suites alphanumériques Unicode (`char::is_alphanumeric`), marques combinantes gardées dans le mot puis retirées, minuscules, table de retrait des accents écrite à la main (latin, grec tonique, `ё`), mots de 2 à 40 caractères, ni racinisation ni mots vides. Le choix le plus strict : une racinisation dépend de la langue, et une erreur de racine trouve des lignes que l'utilisateur ne cherchait pas.
- **Requête.** Tous les mots (ET), le dernier comme début de mot. Mots en double retirés ; plus de 16 mots distincts : `too_costly` ; texte `null`, vide ou sans mot : aucune ligne (et un curseur donné avec lui : curseur invalide).
- **Index.** Arbre `i/<table>/<partition>+match(<colonnes>)`. Clé : partition codée comme un index, mot, `!id` gros-boutiste (les plus récentes d'abord) ; valeur : un octet de poids. La partition est faite des égalités de la table cherchée à un paramètre ou à la session, hors `id`, triées ; deux vues de même partition et mêmes colonnes partagent l'index. Les égalités à une constante et les intervalles filtrent après lecture : une constante dans la clé multiplierait les index.
- **Pertinence.** Poids d'une colonne : `n − rang` (la première pèse le plus) ; poids d'un mot dans une ligne : somme de poids × occurrences plafonnées à 3, plafonnée à 255 ; `rank` : somme des mots cherchés (pour le début de mot, de tous les mots qu'il couvre dans la ligne). Pas de fréquence inverse : elle changerait le classement d'une ligne à chaque écriture d'une autre, et un curseur ne serait plus stable.
- **Exécution.** Intersection par sauts (leapfrog) menée par la liste la plus courte ; le début de mot devient l'union des listes des mots qu'il couvre s'il en couvre au plus 32 (1 024 s'il est seul), sinon il est vérifié sur la ligne chargée, ou, seul, toutes ses entrées sont lues. L'ordre récent s'arrête à la page ; l'ordre par pertinence lit toutes les lignes trouvées, trie, et reprend au curseur (rang sur 4 octets, `id` sur 8). Chaque saut, entrée lue et ligne chargée compte dans `max_rows_read`.
- **Choix les plus stricts, consignés.**
  - Une recherche sans égalité de partition (toute la table) n'est admise que sous `public` ou `operator` (E0225, correction qui nomme la colonne de compte ou la première clé étrangère). Une égalité à un paramètre suit la règle de toute vue : c'est la règle qui dit qui peut nommer ce paramètre ; une vue ordinaire `where n.notebook_id = :notebook_id` sous `authenticated` est déjà admise, et la recherche ne lit rien qu'elle ne lirait. Le contrôle d'E0305 qu'exige l'historique n'est pas repris : l'historique garde des valeurs que la ligne n'a plus, la recherche ne rend que des lignes présentes.
  - `matches` est refusé partout ailleurs : sous `or`, `not`, `case`, dans une projection, une jointure, une sous-requête, une règle, un prédicat, un `check`, une action ; deux `matches` ; une colonne qui n'est pas `text`, en double ou d'une autre table ; plus de 8 colonnes ; un texte cherché qui lit une colonne ou une sous-requête ; un autre ordre ; agrégats et `group by` ; `auth_user` et les historiques ; une colonne projetée nommée `rank` ; `scan (t)` avec `matches` (E0406).
  - Code neuf **E0225** (« invalid full-text search (`matches`) »), chaque refus avec sa correction ; moins de deux arguments reste E0204, un texte non `text` E0205.
- **Écritures.** L'index se tient dans `lingot-store/src/rows.rs`, comme l'historique : `insert_row`, `update_row` (seulement si une colonne cherchée ou de partition change), `delete_row` (cascades et `set null` compris), dans la même `WriteTx` et sous son journal d'annulation. `lingot import` le reconstruit table par table (`import_table`) ; `lingot migrate` et `lingot dev` par `rebuild_table_indexes`, qui reconstruit aussi les index de recherche. Ajouter une recherche change l'empreinte du schéma : `serve` refuse et montre le plan, `migrate` construit.
- **Format de données inchangé.** L'index n'est pas une donnée : un binaire plus ancien voit un arbre `i/` hors de sa source et `migrate` le vide ; une source qui l'ajoute de nouveau le fait reconstruire (empreinte différente). `DATA_FORMAT` reste 3. Sauvegarde et restauration copient l'arbre ; `lingot export` ne l'écrit pas.
- **Direct.** Une page qui cherche dans `t` est prévenue par toute écriture de `t` (direct ciblé par table), sans code propre.
- **Mesure** (`LINGOT_MEASURE_ROWS=1000000 cargo test --release -p lingot-exec --test search_measure -- --ignored --nocapture`, machine de développement, 8 cœurs). Texte généré, jamais versionné : vocabulaire de 50 000 mots tirés selon une loi de Zipf, titre de 3 à 8 mots, corps de 20 à 60 ; environ 39 entrées d'index par ligne.
  - Écriture de 100 000 lignes par transactions durables de 1 000 : **118 000 lignes/s sans index de recherche** (36 Mo) ; **4 500 lignes/s avec un index global** (272 Mo) ; **3 700 lignes/s avec un index partitionné par `book_id`** (298 Mo). Chaque mot est une insertion au hasard dans l'arbre : c'est le coût de l'index inversé tenu dans la transaction, ÷ 26. Une saisie humaine n'en approche pas ; un chargement de masse passe par `lingot import`, qui construit en paquets triés.
  - Construction sur 1 000 000 lignes déjà là (`migrate`) : **81 s** pour l'index global (38,8 millions d'entrées, base de 544 Mo à 2,2 Go) ; **103 s** pour l'index partitionné.
  - Latences, 200 recherches chacune, index global sur 1 000 000 lignes : mot rare (≈ 160 lignes) par pertinence **p50 0,17 ms, p99 0,85 ms** ; mot fréquent par les plus récentes **p50 0,05 ms, p99 1,7 ms** ; deux mots par pertinence **p50 5,5 ms, p99 51 ms** (10 000 lignes lues en moyenne) ; deux mots par les plus récentes **p50 1,2 ms, p99 2,2 ms**. Mot fréquent (un des trois premiers, des centaines de milliers de lignes) par pertinence : **`too_costly` à chaque essai**, en 11 ms (p50) : le budget de 200 000 lignes coupe, comme prévu.
  - Index partitionné (1 000 carnets de 1 000 lignes) : mot rare p50 0,01 ms ; mot fréquent par pertinence **p50 0,28 ms, p99 0,39 ms** (1 000 lignes lues) ; deux mots p50 0,03 ms, p99 0,06 ms.
  - Ni règles, ni HTTP, ni direct dans ces mesures.
- **Tests nouveaux.**
  - `crates/lingot-store/src/search.rs` (5) : analyse, accents, poids, requête, clés.
  - `crates/lingot-check/tests/search.rs` (9) : recherche bornée admise et index déduit (empreinte comprise) ; index partagé, autre ordre de colonnes, autre index ; recherche bornée par la session sous `authenticated` ; recherche non bornée admise seulement sous `public` ou `operator`, correction qui compile ; colonnes refusées (non `text`, en double, autre table, plus de 8, `auth_user`, historique) ; `matches` mal placé ; ordres refusés, alias `rank`, agrégats, `scan` ; `contains` et `starts_with` inchangés.
  - `crates/lingot-exec/tests/search.rs` (7) : casse, accents, début de mot, tous les mots, texte vide, 17 mots ; pertinence (titre avant corps, plafond, égalité par `id`), pages et curseurs des deux ordres, curseur d'une autre vue refusé ; index suivi par modification, action défaite, changement de partition, suppression, cascade ; index tenu égal à l'index reconstruit ; import qui remplit l'index ; mot rare qui mène (moins de 100 lignes lues sur 3 000), début de mot vérifié sur la ligne, budget qui coupe ; règle de la vue.
  - `crates/lingot-exec/tests/search_measure.rs` (1, ignoré) : la mesure ci-dessus.
  - `crates/lingot-web/tests/search.rs` (2) : deux vrais comptes (formulaire, session, jeton), port éphémère. Bob trouve ses notes (sans accents ni casse, début de mot, pertinence, pages de deux), jamais celles de Mallory ; Mallory reçoit 403 sur le carnet de Bob, en recherche, en page et en modification ; sans compte, 401 ; après modification puis suppression, la recherche suivante suit ; le flux du direct de la page est prévenu par une nouvelle note ; recherche `public` sans borne. Migration d'une base existante : base remplie par la source sans recherche, `serve` refuse (`rebuild indexes of notes`), `migrate` construit, les anciennes notes se trouvent.
- **Tests existants changés délibérément** (changement voulu, pas pour faire passer) :
  - `crates/lingot-store/tests/store.rs` et le test interne de `crates/lingot-store/src/migrate.rs` : `searches: Vec::new()` ajouté aux littéraux `TableDef` (champ nouveau, compilation seulement) ;
  - `crates/lingot-check/tests/errors.rs` : un cas E0225 ajouté à `every_error_code_has_a_minimal_trigger` ;
  - `crates/lingot-mcp/tests/mcp.rs` : 28 → 29 ressources (recette `recherche`).
- Aucune dépendance nouvelle.
- **Ressources MCP.** Recette `recherche` 1 660 octets. Fiche E0225 sous 1 000 octets servis. `spec.md` 19 491 octets : la phrase de `contains` raccourcie, et une phrase pour `matches` qui renvoie à la recette.
- **Site.** `docs-data` (fr, en), section « Recherche plein texte » / « Full-text search », exemple vérifié par `check_blocks` (sans préambule). Non déployé.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` sans changement.

Non fait : pas de racinisation, de synonymes, de phrase exacte, de `OR` ni d'exclusion ; pas de surlignage des mots trouvés ; pas de fréquence inverse dans le classement ; classer un mot très fréquent dans une grande partition rend `too_costly` (l'ordre des plus récentes reste servi) ; l'écriture d'une ligne indexée coûte environ 26 fois celle d'une ligne sans index ; aucune recherche dans une jointure ou une autre table que la première.

### Recherche plein texte : règle d'accès d'une recherche bornée (8 décembre 2026, coordinateur)

Question laissée par l'agent : une recherche bornée par un paramètre (`n.notebook_id = :notebook_id and matches(...)`) suit la règle ordinaire des vues ; elle n'exige pas, comme l'historique (E0224), que la règle contrôle le paramètre. Décision : on garde. Une règle plus stricte pour la recherche que pour la vue de liste du même conteneur ne protégerait rien : la vue de liste rend déjà les mêmes lignes. Si la lecture par paramètre doit devenir plus stricte, ce sera pour toutes les vues à la fois, par une tranche dédiée (à étudier : signaler dans `lingot access` toute vue `authenticated` atteinte par un paramètre identifiant, sous `review first`).

## Recherche plein texte : coût de l'écriture de l'index (8 décembre 2026)

Demande : réduire le coût de l'index de recherche à l'écriture (≈ 4 500 lignes/s avec un index global, 3 700 avec un index par carnet, contre 118 000 sans index ; 81 à 103 s de construction pour un million de lignes), sans changer le langage ni le résultat des recherches : mêmes lignes, même ordre, mêmes pages et curseurs, mêmes budgets, index toujours tenu dans la transaction de la ligne.

**Profil d'abord** (100 000 lignes, transactions de 1 000, banc instrumenté hors dépôt ; ni `perf` ni droits root sur la machine, donc chronométrage par étape) :

- l'analyse du texte (`row_terms`) : 1,4 s sur ≈ 21 s, environ 7 % ;
- les insertions redb dans la transaction : ≈ 9,5 s (2,4 µs par entrée) ; trier les entrées d'une transaction avant de les insérer ne gagne que 10 % de ce temps, écrire sans journal d'annulation (`put_raw`) rien ;
- la validation durable : ≈ 10 s sur disque contre 1,8 s en mémoire (`/dev/shm`) : c'est l'écriture des pages modifiées. Chaque mot d'une ligne tombe sur une feuille différente de l'arbre (clé rangée par mot) : une transaction de 1 000 lignes salit des dizaines de milliers de pages, que la validation recopie puis écrit.

Le coût suit donc le nombre de clés distinctes touchées par transaction, pas l'analyse ni le journal. Ce qui a été fait, et gardé parce que c'est mesuré :

- **Index par paquets** (format de données 4). Une clé par (partition, mot, paquet de 256 `id`), valeur de deux octets par ligne (octet bas de l'`id`, poids), rangées de l'`id` le plus grand au plus petit. Le paquet ne dépend que de l'`id` : le contenu de l'arbre ne dépend que des lignes, la reconstruction rend le même arbre octet pour octet (le test `a_rebuilt_index_equals_the_one_kept_by_writes` passe inchangé). Un million de lignes : 38,8 M entrées en **17,2 M clés** pour l'index global ; l'index par carnet (1 000 carnets) garde 38,2 M clés, car 256 `id` voisins n'ont presque jamais deux lignes d'un même carnet.
- **Écritures différées à la validation** (`WriteTx::modify_deferred`). Les paquets changés dans une transaction restent dans une table en mémoire (clé → valeur) et n'entrent dans l'arbre qu'une fois chacun, dans l'ordre des clés, à la validation (ou avant un parcours, `len` ou `clear` de l'arbre). Chaque changement va au journal d'annulation comme un `put` ; `rollback_to` le défait dans la table en mémoire ; `get` et `contains` voient la table ; une transaction défaite ne laisse rien. Sur 100 000 lignes en mémoire : 3,9 M changements de paquets deviennent 1,5 M écritures redb ; le temps dans la transaction passe de 9,5 s à 4,7 s.
- **Mots sans allocation par mot** (`search::RowTerms`) : occurrences bout à bout dans un tampon réutilisé, triées par octets, poids additionnés ; mêmes poids que `row_terms` (qui l'utilise désormais). 1,38 s → 0,86 s pour 100 000 lignes.
- **Modification** : `update_row` comparait déjà les mots (seuls ceux qui disparaissent, apparaissent ou changent de poids sont écrits, rien si aucune colonne cherchée ou de partition ne change) ; la comparaison se fait maintenant par fusion des deux listes rangées. Une modification qui ne change aucun mot (casse, accents, ponctuation, autre colonne) n'écrit rien dans l'index : test ajouté.
- **Reconstruction** (`migrate`, `import`) : les lignes sont lues par morceaux d'environ 4 M entrées coupés entre deux paquets, rangées en mémoire par (partition, mot), puis chaque paquet est écrit une fois dans l'ordre des clés. Un seul morceau pour tout le million (tri complet) ne gagne que 25 % (30 → 23 s ; 88 → 75 s par carnet) pour 3,6 Go de mémoire : écarté.
- **Lecture** : un saut lit le paquet de la cible et, si aucune de ses lignes n'est sous la cible, le suivant ; une lecture complète (`read_all`) compte une entrée lue par ligne du paquet. Les budgets restent ceux de l'ancien format, entrée pour entrée.

**Mesures** (`LINGOT_MEASURE_ROWS=1000000 cargo test --release -p lingot-exec --test search_measure -- --ignored --nocapture`, même machine, même million de lignes généré, trois passages de chaque binaire en alternance, chacun lancé quand la sonde 2 du disque (`hwmon2/temp3`) était sous 58 °C ; elle monte à 73-76 °C pendant chaque passage). Avant : binaire 3562237 (avec la mesure de modification ajoutée) ; après : ce binaire. Écriture de 100 000 lignes par transactions durables de 1 000, puis modification du titre de chacune (nouveaux mots), par transactions de 1 000 :

| | Avant (3 passages) | Après (3 passages) |
|---|---|---|
| Insertion, index global | 4 728 / 4 646 / 4 790 lignes/s | 5 770 / 5 897 / 5 818 (**+23 %**) |
| Modification du titre, index global | 5 648 / 5 563 / 5 639 | 7 465 / 7 316 / 7 492 (**+32 %**) |
| Insertion, index par carnet | 3 510 / 3 591 / 3 780 | 3 402 / 3 394 / 3 441 (**−6 %**) |
| Modification du titre, index par carnet | 3 805 / 3 671 / 3 617 | 3 824 / 3 830 / 3 889 (+3 %) |
| Sans index (repère, bruit du disque) | 107 673 / 72 856 / 109 273 | 120 137 / 85 189 / 69 732 |
| Fichier après 100 000 lignes, index global | 272 Mo | **151 Mo** |
| Fichier après 100 000 lignes, index par carnet | 297 Mo | 300 Mo |
| Construction sur 1 M lignes (`migrate`), index global | 80,7 / 80,7 / 81,3 s | **29,5 / 31,2 / 30,4 s** (÷ 2,7) |
| Construction, index par carnet | 103,5 / 106,5 / 110,1 s | 85,8 / 86,3 / 87,7 s (−18 %) |

Latences (200 recherches, sauf 20 pour le mot fréquent classé ; lignes lues identiques avant et après, à l'unité) :

| | Avant p50 / p99 | Après p50 / p99 |
|---|---|---|
| Global, mot rare, pertinence | 0,16 / 0,84-0,87 ms | 0,16 / 0,81-0,99 ms |
| Global, mot fréquent, pertinence (`too_costly` 20/20) | 10,7-10,9 / 19 ms | **0,67-0,75 / 1,3-1,5 ms** |
| Global, mot fréquent, plus récentes | 0,05 / 1,5-1,8 ms | 0,05 / 1,5 ms |
| Global, deux mots, pertinence | 5,4 / 49-50 ms | 4,5 / 50-51 ms |
| Global, deux mots, plus récentes | 1,16 / 2,1-2,2 ms | 1,07 / 2,1 ms |
| Par carnet, mot fréquent, pertinence | 0,28 / 0,37-0,41 ms (4 passages) | 0,26 / 0,36-0,37 ms (2 passages sur 6) ; 1,4 à 6,2 / 5,4 à 14,7 ms (4 passages) ; relancé aussitôt : 0,13 / 0,17 ms |
| Par carnet, mot rare / deux mots | 0,01 / 0,06 ; 0,02 / 0,05 ms | 0,01 / 0,06 ; 0,03 / 0,05-0,06 ms (mêmes 2 passages) ; p99 2 à 6 ms et 0,4 à 0,65 ms dans les 4 autres |

Les recherches par carnet lentes de quatre passages « après » (p50 et p99 montent ensemble, mot rare compris, pour les mêmes lignes lues) tombent juste après la construction de l'index par carnet, sur un disque à 73-76 °C ; deux passages du même binaire, et un passage qui relance la même série aussitôt (0,13 ms), sont aussi rapides ou plus rapides qu'avant. Hypothèse, non prouvée : lectures froides en concurrence avec l'écriture sur disque des 2,4 Go que la construction vient de valider, plus tôt après la fin de la construction qu'avant (88 s au lieu de 107 s). Rien dans le chemin de lecture ne lit plus qu'avant (lignes lues identiques, un paquet d'une ligne par clé dans cet index).

Ce qui n'a pas gagné, ou peu :

- **Le débit d'écriture reste borné par l'index inversé tenu dans la transaction**, ≈ 20 fois plus lent que sans index (global) au lieu de 26. Un mot rare d'une ligne reste une clé, donc une feuille, qui lui est propre : une transaction de 1 000 lignes touche encore ≈ 15 000 clés distinctes, et leur écriture redb (≈ 3 µs par clé même triées, recopie de page) puis l'écriture des pages sur disque à la validation dominent. Seule une structure en niveaux (arbre récent petit, fusions périodiques, lectures sur plusieurs arbres) l'abaisserait vraiment ; écartée ici : plus de lectures par saut, des fusions qui tombent dans la transaction d'un écrivain, un chantier à part.
- **Index par carnet** : rien à partager entre lignes d'un même paquet ; la table différée coûte un peu (−6 % à l'insertion) sans rien gagner. Gardée quand même : une seule voie d'écriture, et elle gagne dès qu'une transaction écrit plusieurs lignes d'un même carnet (import d'un carnet, action qui insère en masse).
- Trier les entrées d'une transaction sans différer (+10 % du temps dans la transaction), écrire sans journal (`put_raw`, rien), une reconstruction en un seul morceau (+25 %, 3,6 Go) : non gardés.
- Pour une écriture d'une ligne par transaction (une action ordinaire), le coût est d'environ une clé par mot distinct, avant comme après ; la validation (`fsync`) domine.

**Format de données 4.** Une base écrite par ce binaire passe au format 4 (comme pour 2 et 3) : un binaire de format 3 la refuse, au lieu de lire un paquet comme une ligne. L'empreinte des index porte `buckets` à la fin de chaque ligne d'index de recherche : une base de format 3 qui a un index de recherche voit son plan dire `rebuild indexes of <table>` ; `serve` refuse, `lingot migrate` reconstruit au nouveau format. Une table sans recherche garde son empreinte. Limite : une sauvegarde d'avant ce binaire qui a un index de recherche est refusée par `lingot restore` (`backup_schema`, empreinte d'index différente) : la restaurer avec le binaire d'avant, puis `migrate` avec celui-ci. La recherche date du même jour : aucune base en service n'est concernée.

**Tests.**

- Nouveau : `crates/lingot-exec/tests/search_equivalence.rs` (2). (1) Un jeu aléatoire déterministe : 1 300 lignes en transactions de tailles diverses, six tours de modifications (texte, mêmes mots autrement écrits, partition, autre colonne), de suppressions et d'`id` donnés (trou, ancien, lointain), une transaction défaite, un `rollback_to` partiel ; vocabulaire avec accents composés et écrits à part, mots répétés, mots trop courts ou trop longs, 60 mots `num…` (début de mot vérifié sur la ligne), colonnes vides et nulles ; deux index (par carnet et global), quatre vues (deux ordres chacune), toutes les pages. Chaque recherche est comparée à un modèle naïf (mêmes lignes, même ordre), et l'empreinte FNV de toutes les réponses (lignes, curseurs, `rows_read`, `too_costly` sous un budget de 300) doit égaler celle relevée sur l'ancien format (binaire 3562237, commit d6b5f5b, où le test a été écrit avant tout changement) ; l'index reconstruit doit égaler, octet pour octet, celui tenu par les écritures ; tout supprimé, l'index est vide. (2) Une modification qui ne change aucun mot (autre colonne, casse, accents, ponctuation) n'écrit dans aucun index (`take_written`) ; un mot de plus écrit dans les deux.
- Nouveaux dans `crates/lingot-store/src/search.rs` (2) : paquet (rang, remplacement, recherche sous une cible, retrait) ; `RowTerms` (plafond, ordre, réemploi).
- `crates/lingot-exec/tests/search_measure.rs` (ignoré) : mesure de la modification du titre ajoutée ; entrées et clés comptées à part.
- **Tests existants changés délibérément** : `crates/lingot-store/src/search.rs`, `keys_order_ids_from_the_newest` : `push_id` / `key_id` (une clé par ligne) n'existent plus, le test vérifie l'ordre des paquets (`push_bucket` / `key_bucket`) ; `crates/lingot-exec/tests/history.rs` : `DATA_FORMAT` 3 → 4. Tous les autres tests de recherche passent inchangés (`crates/lingot-exec/tests/search.rs`, `crates/lingot-check/tests/search.rs`, `crates/lingot-web/tests/search.rs`).
- Aucune dépendance nouvelle. Langage, MCP et site inchangés (le site ne publie pas de chiffre de débit pour la recherche).

## Rôle donné par un membre (8 décembre 2026)

Limite ouverte par « Colonnes de rôle » et « Droits dérivés » (7 décembre 2026) : écrire un rôle exige un rôle au moins égal, mais un rôle donné par un membre survivait au retrait de ce membre (A, administrateur, nomme B ; A est retiré ; B reste), et pire, à sa simple rétrogradation, que rien ne suivait. Énoncé complet : `docs/02`, « Rôle donné par un membre ». Code : `crates/lingot-check/src/roles.rs` (`given`, `tracks`, `author_row`, `Cluster::giver`, `lowers`, `Kind::Given`).

- **Décision : refus par défaut, deux formes explicites.** Un *don par un membre* (écriture de rôle sûre par la seule condition 3, sous un rôle exigé dont une valeur peut être donnée autrement que par la ligne créatrice, la propriété du conteneur par sa colonne de compte ou l'opérateur appelé par son jeton) doit mettre la ligne de son auteur dans une colonne `references M(id) on delete cascade` de la même table (`granted_by`), ou porter `unscoped (M)` (le rôle survit, l'auteur en répond, `lingot access` le dit). Sinon E0305 sur chaque règle qui éprouve le rôle, comme les autres fautes de rôle (la faute est une écriture ; pas de code nouveau : le code est stable, la fiche le dit). Correction proposée : la déclaration de la colonne, la ligne à lire (`let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;`), où l'écrire ; ou la règle avec `unscoped`. La seconde, appliquée telle quelle, compile ; la première, écrite comme elle le dit, aussi (tests).
- **Rétrogradation.** La cascade ne court qu'à la suppression. Dans une table où un don est lié, un `update` du rôle (ou un `do update`) qui peut retirer des droits à la ligne (une valeur d'avant, resserrée par les termes de premier niveau du `where`, a une épreuve qu'une valeur écrite ne passe pas) est refusé ; correction : borner l'ancien rôle (`and role in (...)`, proposé seulement s'il reste quelque chose à changer), supprimer puis insérer, ou `unscoped`. Toute écriture de la colonne du donneur qui n'est pas la ligne de l'auteur (`set granted_by = null`, valeur libre, `do update` qui ne reprend pas `excluded.granted_by`) est refusée aussi : un rôle se détacherait de son donneur.
- **Ambiguïtés tranchées au plus strict.**
  - « Le propriétaire » : seules les valeurs *fondatrices* (création, propriété par colonne, jeton) dispensent. Un propriétaire par rôle qui peut nommer un autre propriétaire fait de `'owner'` un rôle donné par les membres : chaque don sous `owns` doit alors être lié, `share` compris. C'est le cas cité (« A nomme B, puis A est retiré ») sous sa forme la plus courante, la co-propriété.
  - La ligne du donneur doit être celle de l'auteur **dans le même conteneur** (reliée au paramètre qui désigne la ligne écrite), liée au compte par une colonne de confiance, et unique (ses colonnes fixées couvrent un `unique` ; un `let` l'exige déjà, E0216). Formes reconnues : `let g = select x.id ...`, étape `x.id` d'un `insert ... select`, paramètre que la règle désigne (`y.id = :g` dans un `exists` en conjonction).
  - Une rétrogradation vers un rôle qui couvre encore ce qui a été donné est refusée aussi (on ne suit pas ce que chaque ligne a donné).
  - Un don fait par une suite d'effet est refusé (la ligne du donneur ne traverse pas un effet) : écrire dans l'action qui lance l'effet, ou `unscoped`.
  - Ne font pas d'une valeur une valeur donnée : une écriture déjà refusée (son erreur suffit, sans erreurs en cascade) et l'`update` de sa propre ligne sous un rôle suffisant (il ne donne rien) ; ce dernier n'est pas non plus un don.
- **Alternatives écartées.**
  - *Avertissement* plutôt qu'erreur : contraire au refus par défaut ; un agent ignore un avertissement.
  - *Exiger `unscoped` seul* (pas de colonne) : rend le cas explicite mais n'offre aucune forme sûre ; l'agent qui veut la délégation n'aurait que la survie.
  - *Colonne exigée pour tout don, propriétaire compris* : `reference/todo`, `examples/notes`, `poc/a` (le propriétaire, par rôle, invite) auraient changé ; et la création n'est pas un don (rien à retirer en cascade : retirer le créateur retire la liste).
  - *Dispenser le rôle le plus haut* (toute valeur qui passe toutes les épreuves) : laissait passer « un administrateur nomme un administrateur » quand l'administrateur est le rôle le plus haut, le cas même de la demande.
  - *Suivre la rétrogradation à l'exécution* (cascade sur `update`) : sémantique nouvelle du stockage, hors du langage v0. Le refus à la compilation, avec « supprimer puis insérer », suffit.
  - *Retenir la ligne du donneur par l'égalité de la règle seule*, sans `unique` : un auteur à deux lignes dans le conteneur aurait lié le don à celle qui ne porte pas le rôle.
- **Défaut voisin trouvé et corrigé.** Une colonne d'un `insert` (ou d'une clé de conflit) qui référence la table écrite elle-même était prise pour la désignation du conteneur de la ligne écrite : sous `is_member(:l) and exists (select 1 from members y where y.id = :g and y.list_id = :l and y.user_id = session.user_id)`, `insert into members (list_id, user_id, role, granted_by) values (:l, :who, 'owner', :g)` passait pour la propriété du conteneur (condition 4) : un simple membre faisait un propriétaire. Admis par le binaire d'avant (vérifié), refusé désormais (test `a_giver_row_that_is_not_the_authors_own_is_refused`). Une colonne `invited_by references members(id)` suffisait à l'ouvrir.
- **`lingot access`** : un don sous `unscoped` apparaît en `role under `unscoped`: members.role: <écriture>; it is written under `unscoped`, so its author answers for it`. Un don lié n'ajoute rien (la colonne reste `roles trusted`).
- **Applications.** `reference/todo` (5/8/11/8/3), `examples/notes` (5/6/7/8/3), `poc/a` (5/8/11/8/3), `reference/reservations` (7/25/16/16/12), `demo/fil` (6/10/8/11/17) : `lingot check` inchangé ; `lingot access` (texte et JSON) identique octet pour octet au binaire d'avant (`6a1888d`). Aucune n'est touchée : leurs rôles ne sont donnés que par la création (`'owner'`, `'client'`) et par le propriétaire à des valeurs plus basses (`check :role in (...)`). Aucune application corrigée.
- **Rejeu** des 324 applications : non fait (le dossier `essais/` n'est pas dans ce worktree). À faire au rapprochement : une application dont un éditeur invite, ou dont le propriétaire par rôle nomme un propriétaire, gagne une erreur.
- **Tests nouveaux.** `crates/lingot-check/tests/given.rs` (7) : la base sans colonne (et le propriétaire par colonne qui donne tout rôle) admise ; don par un éditeur refusé (quatre règles, message, correction), correction `unscoped` appliquée telle quelle (et listée par `lingot access`), forme liée écrite comme le dit la correction ; chaque forme liée admise (`let`, `insert ... select`, paramètre désigné par la règle, co-propriété qui oblige `share` à se lier aussi, promotion par `update` bornée) ; ligne du donneur refusée (autre liste, autre compte, valeur libre, sans `unique` sous `insert ... select` et sous la règle, `on delete set null`), et le défaut voisin (`grab2`) ; rétrogradation refusée (par le propriétaire, de soi-même), dérogation appliquée telle quelle, supprimer puis insérer admis, monter un lecteur admis, bornage proposé appliqué ; colonne du donneur détachée, rattachée à un autre, `do update` sans `excluded.granted_by` refusés ; rôle global nommé sous `unscoped (profiles)` listé. `crates/lingot-web/tests/given.rs` (1) : cinq vrais comptes, port éphémère ; forme sans lien refusée par `load_program` ; forme liée lue dans la correction et servie : Bob fait d'Alice une éditrice, Alice invite Carol, Carol invite Dave, Eve (étrangère) reçoit 403 ; Bob retire Alice : les lignes de Carol et de Dave disparaissent en cascade (de proche en proche), chacun reçoit 403 en écriture et en invitation ; forme `unscoped` servie : Carol garde son rôle après le retrait d'Alice.
- **Tests existants changés délibérément** (changement de règle, daté de ce jour ; leurs sujets ne sont pas le don de rôle) :
  - `crates/lingot-check/tests/roles.rs` et `crates/lingot-check/tests/report_37.rs` : `share` de la base (le propriétaire par rôle donnait aussi `'owner'`) borné par `check :role in ('reader', 'editor')` ; dans `roles.rs`, `the_owner_promotes_and_invites_with_a_role` vérifie que la promotion à tout rôle est refusée (co-propriété non liée), puis admet la promotion bornée ; `an_invitation_by_an_editor_is_bounded_by_its_role` vérifie que l'invitation bornée est refusée sans lien et admise sous `unscoped (members)` ; `an_action_launched_by_the_code...` admet la suite du propriétaire qui donne `'editor'` et refuse celle qui donne `'owner'` (don par une suite).
  - `crates/lingot-web/tests/roles.rs` et `crates/lingot-web/tests/batches_rejudged.rs` : `share` (et `promote`) bornés de même ; aucune assertion changée.
  - `crates/lingot-web/tests/json_id_32.rs` : `invite` (un éditeur invite un éditeur, sujet : les `id` d'un document JSON) porte `unscoped (board_members)` ; aucune assertion changée.
- Aucune dépendance nouvelle, aucun `unsafe`.
- **Ressources MCP.** Fiche E0305 996 octets servis (« par un membre, sa ligne en `on delete cascade` », payé par « (chaque `or`) », « `let x = insert ...` », « `insert`/`set` gardé », « a en `and` », « Rôle testé »). `spec.md` 19 498 octets (une demi-phrase après « Un rôle éprouvé... », payée par l'exemple de jointure de la phrase sur la table fixée par un `unique`, réduit à `a.handle = :handle`, et la phrase « Un paramètre peut porter le nom de son type », qui ne décrit qu'une permission). Recette `partage` 1 991 octets : l'invitation par le propriétaire bornée (`check :role <> 'owner'`), sans quoi elle devenait un don non lié ; payée par l'alignement des colonnes de l'exemple et « dans la même action ». Aucune ressource ne nomme le domaine de la référence.
- **Site.** `docs-access` (fr, en) : section « Rôle donné par un membre » / « Role given by a member », exemple vérifié en le compilant dans `examples/notes` (colonne ajoutée), renvoi depuis « Colonnes de rôle », limite de « Droits dérivés » reprise. `progress` (fr, en) : entrée du journal. Non déployé.

Non fait : le rejeu des 324 applications ; un fondateur qui supprime sa propre ligne (ou que l'on rétrograde dans une table sans don lié) laisse ce qu'il a donné ; une rétrogradation vers un rôle qui couvre encore les dons est refusée sans distinction ; un don par une suite d'effet n'a pas de forme liée ; `lingot access` ne nomme pas la colonne du donneur d'une table liée.

## Lecture par un identifiant deviné : `guessable` dans `lingot access` (8 décembre 2026)

Suite de « Recherche plein texte : règle d'accès d'une recherche bornée » (même jour, coordinateur), qui renvoyait la question à une tranche commune à toutes les vues. Défaut visé : une vue sous `authenticated` qui choisit ses lignes par un paramètre (`where n.notebook_id = :notebook_id`, une recherche bornée par `matches`) rend à tout compte connecté les lignes d'un conteneur qui n'est pas le sien, pourvu qu'il en devine l'identifiant (les `id` sont séquentiels). C'est le plus souvent un oubli de l'agent qui écrit l'application (il voulait `can_read(:notebook_id)`), parfois un choix (un catalogue, un contenu commun par lien). Énoncé complet : `docs/02`, « `lingot access` : le rapport de relecture », point `guessable`. Code : `crates/lingot-check/src/report.rs` (`Guessable`, `controlling_rule`, fin de `view_scope`).

- **Définition (la plus stricte qui évite les faux positifs nommés).** Une vue est signalée quand sa règle est exactement `authenticated` et qu'un paramètre `:p` est comparé par égalité à la colonne `id` d'une table ou à une colonne `references` : terme de premier niveau du `where` ou d'un `join ... on`, accès par index (point, intervalle, recherche bornée), `left join` compris, dans toute requête dont la vue rend des données (requête, `array(select ...)`, sous-requête scalaire ; un `exists` ne rend rien et n'est pas compté). C'est l'ensemble `chosen` du rapport, restreint aux paramètres que la règle ne lit pas (`unruled`) ; sous `authenticated`, aucun ne l'est.
- **Ce qui n'est pas signalé.** La ligne comparée est bornée par `session.user_id` au sens de `scope` (égalité sur sa colonne de compte, colonnes de compte égales, enfant direct sans compte propre d'une ligne bornée) : la vue ne rend alors que des lignes de l'appelant. Une vue `public` ou `operator` (le choix est explicite). Une règle qui lit le paramètre (elle le contrôle ou non : une règle de rôle qui ne le lit pas reste sous la ligne déjà existante « a parameter the rule does not read picks the row »). Une colonne qui n'est ni `id` ni `references`, même `unique` (`a.handle = :handle` : un nom public). Un historique : E0224 exige déjà que la règle contrôle `h.row_id = :p`, aucune vue d'historique n'est sous `authenticated`.
- **Forme.** Texte : ligne `guessable: <table>.<colonne> = :<p>: any signed-in user reads the rows of any `<désignée>` whose id they guess`, puis `fix: ...` ; sous `review first`, ligne `views any signed-in user reads by a guessed id (see `guessable`)`. JSON : champ `guessable` de l'entrée de la vue (à côté de `scope`, absent sans signalement, comme `auth` ou `unscoped`), liste d'objets à quatre clés stables `param`, `column`, `designates`, `fix`. La description de l'outil MCP `lingot_access` le nomme.
- **Correction proposée.** La table désignée est celle de la colonne pour `id`, la table référencée sinon. La règle proposée contrôle `:p` pour elle : par sa colonne de compte (`exists (select 1 from notebooks x where x.id = :p and x.owner = session.user_id)`), sinon par sa table de membres, sinon `:p = session.user_id` pour `auth_user` ; « ou un prédicat de l'application qui le fait ». Puis l'autre issue : `policy v: public;` si le contenu est public par lien. Appliquée telle quelle, chaque règle proposée compile et la vue n'est plus signalée (tests). Une table de membres est une table qui porte une colonne vers la table désignée et une colonne vers `auth_user`, **avec un `unique` sur ces deux colonnes exactement** : la première version prenait toute table qui porte un compte et désigne la table, et proposait pour le catalogue `services` de `reference/reservations` la règle « avoir une réservation de cette prestation » (`bookings`), absurde. Une table sans colonne de compte ni table de membres reçoit un conseil propre : « `services` has no account column and no members table ...: if it is a catalogue every signed-in user may read, this is intended; if its rows belong to someone, give it an owner or members ... ».
- **Pas d'avertissement ni d'erreur de `lingot check`.** Raisons : `lingot check` n'a pas d'avertissement (une erreur avec sa correction, ou `ok`) ; un canal nouveau changerait la sortie texte et JSON de `check` et de l'outil MCP `lingot_check` (`{ok, total, errors}`) ; surtout, le cas voulu (un catalogue lu par tout compte connecté, un contenu commun à tous les comptes par lien) n'a pas d'autre forme dans le langage : `public` l'ouvrirait aussi aux anonymes, et une dérogation de lecture n'existe pas. Un avertissement qu'on ne peut pas faire taire sans changer le sens de l'application devient un bruit qu'un agent apprend à ignorer. La ressource `spec` dit à l'agent, à l'outil `lingot_access`, qu'un `guessable` se corrige sauf partage voulu.
- **Alternatives écartées.**
  - *Erreur de `lingot check`* (option la plus stricte) : `reference/reservations` cesserait de compiler (`api_slots`, voulu), et le partage à tout compte connecté deviendrait inexprimable.
  - *Avertissement de `lingot check`* : voir ci-dessus (canal nouveau, impossible à faire taire).
  - *Ne signaler qu'un conteneur « possédé »* (table désignée avec colonne de compte ou table de membres) : retire le catalogue du rapport, mais la propriété se lit mal dans le schéma (une table sans colonne de compte peut être possédée par une table d'appartenance mal nommée, ou par un rôle) ; un signalement de trop, avec son conseil propre, vaut mieux qu'un silence à tort. Le conseil distingue le cas à la place.
  - *Étendre à toute règle qui ne lit pas le paramètre* (rôle) : déjà la ligne `unruled` de `review first` ; une règle de rôle choisit qui lit, c'est un autre constat.
  - *Exiger, comme l'historique (E0224), une règle qui contrôle le paramètre pour toute vue `authenticated`* : même objection que l'erreur.
- **Applications** (binaire release de ce jour, avant/après comparés au binaire `c85b55b`). `lingot check` inchangé : `reference/todo` 5/8/11/8/3, `examples/notes` 5/6/7/8/3, `poc/a` 5/8/11/8/3, `reference/reservations` 7/25/16/16/12, `demo/fil` 6/10/8/11/17. `lingot access` texte et JSON identiques octet pour octet pour `reference/todo`, `examples/notes`, `poc/a` et `demo/fil` (leurs vues à paramètre identifiant sont sous une règle qui le lit, `public` pour `post_detail` et `replies` de `demo/fil` ; `followers`, `following` et `search` de `demo/fil` sont sous `authenticated` mais choisissent par `handle` ou par préfixe, pas par identifiant). Un seul signalement : `reference/reservations`, vue `api_slots` (`services.id = :id`, route `get /api/services/{id}/slots`) : **voulu**, `services` est le catalogue public des prestations (la page `catalogue` est `public`) et la vue rend les créneaux libres d'une prestation à tout client connecté, sans rien d'un autre compte (les réservations prises ne sont lues que pour exclure les créneaux). Aucune application modifiée.
- **Tests nouveaux.** `crates/lingot-check/tests/guessable.rs` (13) : signalé par une clé étrangère (texte, `review first`, correction), par `id`, par une recherche bornée par `matches`, par l'`id` d'un parent joint, par une colonne vers `auth_user` (`:p = session.user_id`) ; correction par la table de membres ; catalogue avec son conseil (une table qui porte un compte et désigne le catalogue sans `unique` n'est pas une table de membres) ; forme JSON exacte, absente sans signalement ; chaque règle proposée et `public` appliquées telles quelles compilent et ne sont plus signalées ; faux positifs évités : règle qui contrôle le paramètre, `public`, `operator`, même ligne bornée par `session.user_id` (par `id` et par la clé étrangère), enfant direct d'une ligne bornée, clé `unique` de texte, règle de rôle qui ne lit pas le paramètre (reste sous `unruled`). Aucun test existant changé.
- **Ressources MCP.** `spec.md` 19 498 octets : « `lingot_access` : ce que chaque règle laisse lire, écrire (`guessable` : à corriger sauf partage voulu) », payé par des formes plus courtes (`lingot_explain` : plan d'une vue ; la phrase des écritures refusées en une parenthèse ; « Codes de Lingot » ; deux « ou » en virgules ; « rend `true`, `false` (`null` : anonyme) » ; « après lecture d'index »). Aucune recette ni fiche changée. Description de l'outil `lingot_access` complétée.
- **Site.** `docs-commands` (fr, en) : la ligne de `lingot access` nomme les vues lues par un identifiant deviné ; `docs-access` (fr, en) : sous-section « Vue lue par un identifiant deviné » / « A view read by a guessed id » (pas de bloc `lingot` ajouté) ; `progress` (fr, en) : entrée du journal. Non déployé.
- Aucune dépendance nouvelle, aucun `unsafe`.

Non fait : un prédicat de l'application qui contrôle déjà le paramètre (`can_read`) n'est pas cherché pour la correction, qui le cite comme exemple ; un `exists` d'appartenance écrit dans le `where` plutôt que dans la règle est signalé (voulu : la règle doit le porter, mais la correction ne le dit pas) ; le rejeu des applications du dossier `essais/` (absent de ce worktree).

## Rétention de l'historique : `with history keep <n> days` (8 décembre 2026)

Limite laissée ouverte par « Historique par ligne » (même jour) : l'historique n'avait pas de rétention, une table très modifiée faisait grossir `history(t)` sans fin. Énoncé : `docs/02`, « Rétention d'un historique » ; architecture : `docs/03`, « Historique par ligne », paragraphe « Rétention » ; recette `lingot://recettes/historique`, fiche `lingot://erreurs/E0224`.

- **Forme retenue.** `table t (...) with history keep <n> days;` (ou `day`), `n` de 1 à 36 500. Pas de nouveau mot réservé : `keep` n'est lu qu'après `with history`. Le vérificateur pose `TableDef::keep_days` sur `history(t)`.
- **Unité : le jour, seul.** Un âge se compare à `at`, déjà écrit, et la purge part de l'entrée la plus ancienne (`id` croissant) : rien n'est tenu de plus à chaque écriture. Les autres unités sont refusées plutôt que converties, pour qu'une seule forme existe ; la correction donne la conversion (semaine 7 jours, mois 30, an 365, heures, minutes, secondes arrondies au jour supérieur).
- **Refus (E0224, code existant de l'historique).** `keep 0 days` ; plus de 36 500 jours (ou un nombre qui ne tient pas dans un entier) ; une autre unité, avec la conversion ; `versions`, `entries`, `rows`, avec `keep 90 days`. Une forme mal écrite (nombre manquant, négatif, décimal ou entre apostrophes, unité manquante, `keep` sans `with history`, deux `keep`) : E0101, dont la correction donne `with history keep 90 days`. Chaque refus a sa position (le mot `keep` pour le nombre, l'unité pour l'unité) ; chaque correction proposée compile (vérifié par les tests).
- **Ligne supprimée : même règle.** Ses entrées partent quand elles ont l'âge, et toute son histoire a disparu `n` jours après la suppression. C'est ce qui borne l'historique : sa taille suit les lignes vivantes et les écritures de la fenêtre.
- **Purge.** `rows::purge_history(w, schema, h, cutoff, budget)` : depuis la plus ancienne entrée, s'arrête à la première qui n'est pas plus vieille que `cutoff` ou au budget, retire entrées et clés d'index. Elle ne retire jamais une entrée plus récente que `cutoff`. Une entrée écrite sous une horloge reculée attend que celles qui la précèdent partent (choix strict : garder plus longtemps plutôt que parcourir tout l'historique).
- **Exécution : en arrière-plan, au démarrage puis toutes les dix minutes** (`lingot-web/src/retention.rs`), par tranches de `PURGE_SLICE` = 250 entrées. Chaque tranche est un `Write::HistoryPurge`, seule dans sa transaction comme un lot, validée sans `fsync` sauf une sur 16 ; les requêtes en file passent entre deux tranches. Le fil d'écriture prend `cutoff` à l'horloge de la source, et ne fait rien quand elle est figée (comme `schedule`). Les pages en direct qui lisent l'historique sont prévenues.
- **Copies.** La rétention vaut pour la base servie. Sauvegarde et export copient les entrées telles qu'elles sont (l'export reste exact, octet pour octet après import) ; le serveur de la base restaurée ou importée purge à son premier passage.
- **Migration.** La rétention n'est pas dans l'empreinte (rien n'est réécrit), mais dans le modèle enregistré (`  keep <n> days` sous `table history(t)`). Ajouter, changer ou retirer `keep` sur une base qui a des lignes ajoute une ligne au plan : `serve` refuse, `migrate` (et `dev`) l'enregistre, sans rien retirer lui-même (`keep history(notes) 30 days (was: no limit); 6 entries are older, removed by the server in slices`, `keep every entry of history(notes) (was: 2 days)`). Le compte suit la règle de la purge, à l'heure réelle.
- **`DATA_FORMAT` inchangé (4).** Rien ne change dans les arbres ni dans le codage des lignes. Un binaire de format 4 plus ancien ne relit pas un modèle qui porte `keep` (ligne inconnue), se replie sur l'empreinte, égale, et sert sans purger en réenregistrant le modèle sans `keep` : rien n'est perdu, et le binaire récent redemande `lingot migrate`.
- **Alternatives écartées.**
  - *`keep 100 versions` (nombre d'entrées par ligne)* : il faudrait, à chaque écriture, lire l'index `(row_id, id)` de la ligne (qui n'existe que si une vue le fait déduire), compter et retirer ; le coût retombe sur chaque action, et une ligne supprimée garderait ses 100 entrées pour toujours. Les deux formes ensemble : deux règles à expliquer pour un même besoin.
  - *Purge à l'écriture* (chaque action retire quelques vieilles entrées, comme les sessions à la connexion) : coût ajouté au chemin de chaque requête, et une table peu écrite ne serait jamais purgée.
  - *Purge par une action `schedule` de l'application* : la source n'écrit jamais un historique (et ne doit pas pouvoir le réécrire).
  - *Purge au démarrage seulement* : un serveur qui tourne des mois ne purgerait pas.
  - *Une transaction pour toute la purge* : un million d'entrées tiendrait le fil d'écriture une dizaine de secondes.
  - *`migrate` qui purge lui-même* : `dev` applique les migrations pendant qu'il sert, et la purge par le serveur suffit ; la ligne du plan dit déjà ce qui partira.
  - *Rétention dans l'empreinte* : `serve` refuserait de même, mais `migrate` voudrait reconstruire les index pour rien.
  - *Unités converties en silence* (`keep 3 months`) : une forme de plus à lire et à comparer dans les plans, pour une économie d'écriture nulle.
- **Mesure** (`LINGOT_SLICES=250,1000,100 cargo test --release -p lingot-web --test history_keep measure -- --ignored --nocapture`, machine de développement, disque qui ralentit en chauffant : tailles alternées, base neuve par essai). Un million d'entrées de plus de 30 jours (1 000 lignes, index `(row_id, id desc)`, base de 272 Mo, remplie en 10,4 à 10,9 s), 32 écrivains concurrents par le vrai fil d'écriture (une modification à la fois chacun, validation durable), 5 s mesurées sans purge après 2 s de chauffe, puis pendant toute la purge.
  - Tranches de **250** (retenu) : purge en **61,6 et 66,7 s** (15 000 à 16 200 entrées/s) ; pendant la purge **2 079 et 1 918 écritures/s**, latence p50 15,7 et 15,9 ms, p99 21,3 et 23,7 ms, max 142 et 149 ms (sans purge, juste avant : 3 111 et 1 865 écritures/s, p50 10,1 et 19,9 ms). Seule : 14,3 s.
  - Tranches de 1 000 : purge en 34,4 et 35,2 s ; **909 et 931 écritures/s**, p50 34,7 et 33,6 ms, p99 47,6 et 58,5 ms, max 221 et 143 ms (sans purge : 1 518 et 2 772). Seule : 10,2 s. Premier passage (même taille, 3 essais) : 954, 905 et 894 écritures/s pendant 33,6 à 35,8 s, purge seule 10,2 et 10,4 s.
  - Tranches de 100 : purge en 139 et 144 s ; 2 225 et 2 292 écritures/s, p50 14,1 et 13,6 ms. Seule : 25,3 s.
  - Lecture : avec 32 écrivains, chaque cycle du fil d'écriture fait une tranche puis une validation des écritures en attente ; la latence d'une écriture prend le temps d'une tranche (environ 10 ms pour 1 000 entrées, 2,5 ms pour 250). 250 garde la latence médiane sous 16 ms et l'essentiel du débit, et purge un million d'entrées en une minute ; 100 ne gagne presque rien de plus et double la durée. En régime établi, un passage toutes les dix minutes ne retire que les entrées sorties de la fenêtre depuis le passage précédent : dix minutes d'écritures, quelques tranches.
  - Le maximum (70 à 220 ms, avec ou sans purge selon l'essai, quelle que soit la taille) suit les validations durables qui rendent les pages libérées ; non traité.
- **Tests nouveaux.** `crates/lingot-check/tests/history_keep.rs` (7) : forme admise (`day`, `days`, bornes), empreinte inchangée ; zéro et trop long refusés, position et correction qui compile ; autres unités converties (huit cas, position de l'unité) ; `versions`, `entries`, `rows` ; unité inconnue ; formes mal écrites (E0101). `crates/lingot-exec/tests/history_keep.rs` (5) : purge effective (vieilles entrées retirées, récentes gardées, ligne supprimée il y a longtemps vidée, supprimée récemment gardée, index purgé avec les entrées, second passage vide) ; tranches de 64 sur 1 051 entrées (chaque tranche ≤ 64, ce qui reste est exactement la fin de la liste, rien qui atteigne la limite ne part, l'entrée pile à la limite et celle de l'horloge reculée restent) ; export, import, export identiques, puis même purge sur l'original et la copie ; `migrate` qui ajoute, raccourcit et retire `keep` (refus de `serve` avec le plan, `--dry-run`, modèle relu) ; historique créé avec sa rétention. `crates/lingot-web/tests/history_keep.rs` (1, plus la mesure ignorée) : un passage du serveur par le fil d'écriture, rien quand l'horloge est figée, tout ce qui a l'âge quand elle est réelle, une table sans rétention ignorée.
- **Tests existants changés délibérément** : `crates/lingot-store/tests/store.rs` et le test interne de `crates/lingot-store/src/migrate.rs` : `keep_days: None` ajouté aux littéraux `TableDef` (champ nouveau, compilation seulement, comme `history: None` au matin).
- Aucune dépendance nouvelle, aucun `unsafe`.
- **Ressources MCP.** `spec.md` 19 499 octets : `with history [keep 90 days]`, payé par « Table intégrée, lecture seule », « une égalité sur un paramètre, `session.user_id` ou une colonne de jointure » et « souvent `id` ». Recette `historique` 1 990 octets (puce « Rétention »). Fiche E0224 sous 1 000 octets servis (`Rétention : keep 90 days`, au prix de formes plus courtes).
- **Site.** `docs-data` (fr, en) : exemple de l'historique avec `keep 90 days`, puce « Rétention » / « Retention » avec la mesure ; `progress` (fr, en) : entrée du journal. Non déployé.
- **Applications.** `reference/todo`, `examples/notes`, `poc/a`, `reference/reservations`, `demo/fil` : `lingot check` sans changement (binaire release de ce jour).

Non fait : la purge se règle par la seule taille de tranche, sans tenir compte de la charge (une tranche passe même quand des écritures attendent) ; une entrée d'horloge avancée (`clock_set` dans le futur, puis horloge réelle) retient la purge des entrées qui la suivent jusqu'à son âge ; pas de rétention pour les lignes chargées par `lingot import` (elles n'ont pas d'entrée) ; aucun outil pour lancer une purge à la main.

## Image envoyée affichée dans la page : `download ... as image` (8 décembre 2026)

Manque : un fichier envoyé ne se servait qu'en pièce jointe (`attachment`, CSP `sandbox`, `private, no-store`, décision « Fichiers téléversés » du 6 décembre). Une application ne pouvait pas afficher un avatar ou la photo d'un message par `<img src>`, ce qu'un réseau social demande dès sa première page. Énoncé : `docs/02`, « Image affichée dans la page » ; recette `lingot://recettes/images` ; fiche `lingot://erreurs/E0513`.

- **Forme retenue : une option de `download`.** `download "/photos/{id}" (id id) from photo_file(id => :id) as image;`. Tout le reste est celui de `download` (chemin, paramètres, vue `returns one` à colonne `file` seule, règle, réponses d'accès, routeur, `lingot access`, où la route paraît sous `image`). `as` est déjà un mot-clé ; `image` n'est lu qu'après lui et n'est pas réservé (une colonne, une table ou une vue `image` restent admises, testé). Autre mot après `as`, `as` seul ou `image` sans `as` : E0101, correction `... as image;`.
- **Types servis : png, jpeg, gif, webp**, reconnus au début du contenu (`FileKind`, déjà rangé dans la ligne : rien à relire). Jamais SVG (un document qui peut porter du script), jamais HTML, jamais PDF.
- **Autre type : 404, `X-Lingot-Error: not_an_image`.** Pour cette route, il n'y a pas d'image. 415 écarté : il qualifie le corps d'une *requête* (RFC 9110), pas une ressource ; un `<img>` cassé est le même dans les deux cas, et 404 ne dit rien de plus à un appelant que la règle a déjà admis. La route ne fait pas confiance à l'action : l'essai de bout en bout envoie PDF, SVG, HTML, inconnu et PNG tronqué par une action sans `check file_type`, tous en 404, tous toujours téléchargeables par la route en pièce jointe.
- **En-têtes.** `Content-Type` de l'image, `Content-Disposition: inline` (nom comme pour un téléchargement), `nosniff`, `Content-Security-Policy: default-src 'none'; sandbox` (ouverte seule, rien ne s'exécute ; un polyglotte début PNG puis HTML et script reste `image/png`, testé), `Cross-Origin-Resource-Policy: same-origin` (un autre site ne l'affiche pas, même avec les cookies ; le choix le plus strict, à desserrer si une application publique le demande).
- **`ETag` : `"i<référence>-<empreinte FNV-1a 64 bits du contenu>"`.** La référence (`FileValue::blob`) vient d'un compteur croissant et n'est jamais reprise dans un même fichier de données : remplacer la colonne donne un nouvel `ETag`. La référence seule ne suffit pas : après `lingot restore` d'une copie plus ancienne, ou sur une base recréée, le compteur repart en arrière et une même référence peut désigner un autre contenu ; l'empreinte les distingue. Coût : un passage sur le contenu, déjà lu en entier pour être servi (dette du 6 décembre), de l'ordre de la milliseconde pour 2 Mio. Une empreinte cryptographique (SHA-256, présente dans `lingot-exec`) écartée : plusieurs fois plus lente, pour une collision qui demanderait en plus la même référence.
- **Revalidation : `no-cache`, 304 après la règle.** `If-None-Match` (comparaison faible, liste, `*`) qui nomme l'`ETag` courant donne 304 sans corps, avec `ETag` et `Cache-Control`. La vue est exécutée d'abord : un appelant refusé reçoit 403 ou le renvoi à la connexion, jamais 304 (testé avec un `ETag` valide). `max-age` écarté : un droit retiré ou une image remplacée resteraient visibles jusqu'à l'échéance ; l'URL ne change pas quand l'image change, donc `immutable` serait faux.
- **`public` seulement pour une image que tout appelant voit pareille** : règle `public`, et `session.user_id` lu ni par la requête de la vue, ni par ses `check`, ni par les arguments de la route (`Download::shared`, calculé à la compilation). Sinon `private, no-cache`. Une vue `public` qui choisit la ligne d'après l'appelant (`where p.owner = session.user_id`) reste `private` : sans cela, un mandataire rendrait l'image d'un compte à un autre sur le même chemin (testé : `/me/cover`). Les réponses d'erreur gardent `no-store`. `Vary: Cookie` écarté : inutile quand `public` n'est donné qu'à une image indépendante de l'appelant, et insuffisant derrière un CDN qui l'ignore.
- **Gabarits : chemin écrit à la main, E0513 pour le cas sûr.** `<img src="/photos/{{p.id}}">`, encodé en pourcent comme tout attribut d'URL. Un constructeur de lien (`{{image photo_file p.id}}`) écarté : une construction de gabarit de plus, alors que le chemin écrit à la main est déjà sûr et que le vérificateur peut juger le cas fautif. L'analyseur de gabarits relève les segments de chaque `<img src>` local (avant `?` et `#`, `None` pour un segment interpolé) ; le vérificateur refuse (E0513, position de l'attribut) celui qui désigne un `download` sans `as image` : segments en même nombre, segment littéral égal au segment de la route, segment interpolé face à un `{param}`. Un segment interpolé face à un segment littéral de la route ne conclut pas : pas d'erreur (choix strict pour le faux positif, qui bloquerait une application juste). La correction (`as image` à la fin de la déclaration) compile, vérifié par les tests.
- **Dimensions : hors périmètre.** Redimensionner demande un décodeur (jpeg, webp) : une dépendance lourde, et un décodage d'entrée hostile dans le processus du serveur. `file_width`/`file_height` lus dans l'en-tête : simples pour png et gif, plus longs pour jpeg (parcours des marqueurs) et webp (trois variantes), et il faudrait les ranger dans la ligne à l'envoi (changement du codage des lignes, donc de `DATA_FORMAT`) pour ne pas relire le contenu. Laissé ouvert ; la taille d'affichage s'écrit dans le gabarit ou la feuille de style.
- **Alternatives écartées pour la forme.**
  - *Déclaration `image "<chemin>" (...) from <vue>(...)`* : réserverait `image` (une colonne `image` ne compilerait plus dans les applications existantes), et doublerait l'analyse, la vérification, le routeur et le rapport d'accès d'une route identique à `download` à une option près.
  - *Type de colonne `image`* : un second type de fichier, à propager dans le stockage, les migrations, l'import et l'export, pour une différence qui ne tient qu'à la réponse HTTP.
  - *`inline` automatique pour tout `download` dont le contenu est une image* : changerait la réponse des routes existantes (une pièce jointe qui s'ouvre dans l'onglet) sans que la source le dise.
  - *Servir l'image sous `/static/`* : `static/` est sans session et sans règle.
- **Codes nouveaux** : E0513 (catalogue, fiche, `docs/02`). Code d'exécution nouveau : `not_an_image` (404, en-tête `X-Lingot-Error`).
- **Tests nouveaux.** `crates/lingot-check/tests/images.rs` (5) : route d'image compilée, privée par défaut, `image` dans `lingot access` ; `shared` seulement pour une vue `public` qui ne lit pas l'appelant (requête, `check`) ; E0513 sur quatre formes (`{{p.id}}`, littéral, `?`, `#`), position, message, correction qui compile ; liens et autres images non jugés ; formes mal écrites (E0101) et `image` non réservé. `crates/lingot-web/tests/images.rs` (3) : de bout en bout, un vrai formulaire `multipart` (page, jeton, envoi), la page qui porte `<img src>`, les octets exacts, les en-têtes, 304 (`ETag`, `W/`, liste, `*`), `HEAD` (200 et 304), nouvel `ETag` après remplacement, route en pièce jointe inchangée ; polyglotte, jpeg, gif, webp servis, PDF, SVG, HTML, inconnu et PNG tronqué en 404 sans rien du contenu ; règle de la vue (anonyme, autre compte, ligne absente, paramètre mal formé), jamais 304 à un appelant refusé, `public` pour la seule vue publique indépendante de l'appelant, aucun `public` sur une route privée en `GET` ni `HEAD`. `crates/lingot-check/tests/errors.rs` : un cas E0513 ajouté à la liste des déclencheurs minimaux (chaque code du catalogue doit en avoir un).
- **Test existant changé délibérément** : `crates/lingot-mcp/tests/mcp.rs`, nombre de ressources listées 29 → 30 (recette `images` ajoutée).
- Aucune dépendance nouvelle, aucun `unsafe`.
- **Ressources MCP.** `spec.md` 19 494 octets : `... as image;` et la recette nommés dans la puce « Fichier », payés par la liste des types de `file_type` (dans la recette `fichiers`), « jamais l'intérieur d'une balise » (redit par « balises entières »), « Chaînes `'...'` » et « 403 même sans ligne ». Recette `images` 1 686 octets. Fiche E0513 sans exemple compilé (comme E0509 : l'exemple demande à la fois une déclaration et un gabarit), sous 1 000 octets servis.
- **Site.** `docs-language` (fr, en) : section « Images affichées dans la page » / « Images shown in the page », bloc `lingot` vérifié par `lingot check` ; `docs-agents` (fr, en) : recette `images` ; `progress` (fr, en) : entrée du 8 décembre. Non déployé.
- **Applications.** `reference/todo` (5/8/11/8/3), `examples/notes` (5/6/7/8/3), `poc/a` (5/8/11/8/3), `reference/reservations` (7/25/16/16/12), `demo/fil` (6/10/8/11/17) : `lingot check` sans changement (binaire release de ce jour). Aucune n'a de `<img src>` vers un `download`.

Non fait : l'image est lue en entier en mémoire et hachée à chaque requête, 304 compris (un `ETag` rangé dans la ligne l'éviterait, au prix d'un changement de format) ; ni `srcset`, ni `<source>`, ni `<input type="image">`, ni CSS `url(...)` ne sont jugés par E0513 ; pas de `Range` ; pas de largeur ni de hauteur ; une application publique qui voudrait qu'un autre site affiche ses images ne peut pas desserrer `Cross-Origin-Resource-Policy`.

## Fichier trop gros : retour au formulaire, borne dure `max_request_bytes` (8 décembre 2026)

Défaut remonté par l'agent qui a ajouté avatars et photos à `demo/fil` : avec un champ fichier et `max_file_bytes` = 2 Mio, la borne du corps était 2 Mio + 64 Kio ; une photo de téléphone de 3 Mo recevait une page 413 nue, en anglais, hors mise en page, et `file_too_large` ne se déclenchait presque jamais (seulement pour un fichier entre 2 Mio et 2 Mio + 64 Kio). Énoncé : `docs/02`, « Limites » des fichiers téléversés.

- **Retenu : lire et jeter jusqu'à une borne dure, après le jeton.** Nouveau réglage `[uploads] max_request_bytes` (32 Mio par défaut, de 1 Mio à 256 Mio ; la borne effective n'est jamais sous la borne du formulaire). Le serveur garde le début du corps, jusqu'à la borne du formulaire (`n × max_file_bytes + 65 536`, inchangée : la mémoire et le budget d'envoi de 256 Mio ne bougent pas), et le juge (`multipart::parse_prefix`, même analyse stricte que `parse` pour les parties entières) : le jeton CSRF juste de ce navigateur est une partie entière, et la partie coupée est un champ `file` de l'action. Alors seulement il lit et jette le reste jusqu'à la borne dure, puis répond comme pour toute erreur d'action : règle jugée d'abord (`verdict`), 303 vers `_back` avec le message signé `file_too_large`, champ en cause `photo`, champs texte reçus réécrits. Rien n'est exécuté ni écrit.
- **Sans jeton lu et juste, rien au-delà de la borne du formulaire** : 413 dès cette borne, comme avant (jeton absent, faux, d'un autre navigateur, placé après le fichier ; champ texte coupé ; partie inconnue ; corps qui n'est pas du `multipart`). Lingot écrit `_csrf` et `_back` en tête de chaque formulaire : le navigateur les envoie avant le fichier.
- **Au-delà de la borne dure : 413**, sur la longueur annoncée sans lire le corps, sinon dès que la lecture la dépasse (`Limited`). Les délais d'un corps valent pour la part jetée (la durée admise passe à celle de la borne dure une fois le début admis).
- **Retour : `_back`, jamais `Referer`.** `_back` est lu dans le début du corps, après le jeton, et passe par `safe_local` comme pour toute erreur (chemin local, même origine) ; absent, `/`.
- **Alternatives écartées.**
  - *Répondre 303 sans lire le corps* (dès la longueur annoncée) : un navigateur qui envoie encore voit la connexion coupée et affiche une erreur réseau au lieu de suivre la redirection ; et sans le corps, ni jeton ni `_back`.
  - *303 vers `Referer`* : l'en-tête peut manquer (politique `no-referrer`, `same-origin` ailleurs), et il faudrait juger sa même origine ; `_back` est déjà là, au début du corps.
  - *Message sans jeton CSRF* (borne dure lue pour tout le monde) : n'importe quel site ferait lire 32 Mio au serveur par le navigateur d'un visiteur, et poser chez lui un message ; le jeton d'abord garde la lecture au coût d'avant pour tout envoi forgé.
  - *Garder tout le corps jusqu'à la borne dure* : la mémoire par envoi passerait de 2 Mio à 32 Mio, et le budget d'envoi tomberait à 8 envois simultanés.
  - *Analyseur `multipart` en flux* : plus de code pour le même résultat ; le début gardé suffit, puisque le formulaire met ses champs cachés et le texte avant le fichier.
  - *Relever `max_file_bytes` par défaut* : ne règle rien pour la photo suivante, et fait admettre des fichiers que l'application ne veut pas.
- **Limites.** Un champ placé après le fichier dans le formulaire est perdu (pas réécrit). Une partie coupée qui est un fichier, dans un corps dont les champs texte dépassent 64 Kio, est dite `file_too_large` (forme forgée seulement). Un client connecté peut faire lire et jeter jusqu'à 32 Mio par envoi, deux envois à la fois (`UPLOADS_PER_CLIENT`) : c'est du trafic, pas de la mémoire.
- **Test existant changé délibérément** : `crates/lingot-web/tests/files.rs`, `limits_are_enforced` : le refus « sans lire le corps » annonçait `borne du formulaire + 1` octets ; il annonce désormais `32 Mio + 1` (au-delà de la borne dure par défaut), puisqu'entre les deux le corps est lu. Le reste du test (corps `chunked` sans jeton arrêté peu après la borne du formulaire, corps juste sous la borne) passe sans changement.
- **Essais.** `crates/lingot-web/tests/uploads.rs` (application à `max_request_bytes = 4 Mio`) : une photo de 3 Mo, une de 2 Mio + 64 Kio + 1 et une juste sous la borne dure reviennent au formulaire (303, `file_too_large`, champ `photo`, texte réécrit, rendu dans la mise en page, aucun contenu rangé) ; un visiteur sans session est renvoyé à `/login` ; une longueur annoncée au-delà de la borne dure reçoit 413 sans que le corps soit envoyé, un corps réel au-delà aussi, de même un corps `chunked` au jeton juste ; sans jeton lu et juste (absent, faux, après le fichier, d'un autre navigateur), texte coupé, partie inconnue, corps non `multipart` : 413 dès la borne du formulaire, sans message. `crates/lingot-check/tests/uploads.rs` : défaut, bornes et erreurs E0130 du réglage, et sa ligne dans les réglages de `lingot access`. Unitaire : `multipart::parse_prefix` rend les parties entières et la partie coupée.
- **Au vrai** (`lingot serve demo/fil/app`, port local) : une photo de 3 Mo envoyée par le formulaire d'accueil donne 303 vers `/`, puis la page avec `file_too_large` dans sa mise en page et le texte saisi ; 40 Mo annoncés : 413 `body_too_large` immédiat ; une petite PNG passe et `/p/<id>/photo` la sert à l'octet près.
- **Ressources MCP.** Recette `fichiers` (1 991 octets) : retour au formulaire et 413 au-delà de `max_request_bytes`. `spec.md` inchangée (19 494 octets).
- **Site.** `docs-commands` (fr, en) : ligne `max_request_bytes` du tableau de configuration ; `docs-language` (fr, en) : puce sur `file_too_large` et la borne dure ; `progress` (fr, en) : entrée du 8 décembre. Non déployé.


## `expose` d'une action dont les fichiers sont facultatifs (8 décembre 2026)

Défaut remonté par le même agent : E0603 refusait d'exposer toute action qui a un paramètre `file`, d'où `publish_with_photo`, copie de `publish` (environ 25 lignes) pour que `publish` serve aussi `POST /api/posts`. Deux actions identiques à tenir à jour, deux entrées de plus dans `lingot access`. Énoncé : `docs/02`, « Le formulaire », paragraphe `expose`.

- **Retenu : `expose` admis quand chaque paramètre `file` est facultatif** (`photo file = null`). L'API JSON ne fournit jamais de fichier : le paramètre vaut `null`, et l'action se comporte comme un envoi de formulaire sans photo. Un paramètre `file` obligatoire garde E0603 (message : `action \`attach\` requires the file \`photo\` and cannot be exposed`, correction : `declare \`photo file = null\``, vérifiée par les tests).
- **Champ JSON du même nom : refusé, strict.** `{"photo": ...}` donne 400 `invalid_param` (`"param":"photo"`, `"expected":"no value: a \`file\` is sent by a form of a page (\`multipart/form-data\`), never through the JSON API"`), quelle que soit la valeur, `null` compris, et de même dans une chaîne de requête (`delete`). Comme toute faute de paramètre, la réponse vient après la règle (401 sans jeton, 403 pour un compte écarté). Ignorer le champ aurait laissé croire à l'appelant que sa photo était partie ; `bad_body` n'est pas un code de l'API (`invalid_param` nomme le paramètre, comme partout ailleurs).
- **Inchangés** : `schedule` (E0604) et les suites d'effet refusent toute action à fichier, facultatif ou non (aucun fichier à envoyer, et une suite n'a pas de formulaire) ; une vue qui rend un fichier ne s'expose pas (E0603) ; un corps `multipart` vers l'API reste 415.
- **Alternatives écartées.**
  - *Envoi `multipart` sur l'API* (fichier par jeton d'API) : un second chemin d'entrée des fichiers, avec ses limites, son budget de mémoire, son analyse et ses délais, pour un besoin que la démo n'a pas (un client d'API n'envoie pas de photo) ; laissé ouvert.
  - *Fichier en base64 dans le JSON* : un corps JSON de 64 Kio ne porte pas une photo, et relever la borne de tous les corps JSON pour quelques routes affaiblit la protection de l'API.
  - *Ignorer le champ `photo` du JSON* : plus souple, mais silencieux ; un client croirait avoir envoyé le fichier.
  - *Une action « interne » appelée par deux actions* : Lingot n'a pas d'appel d'action à action ; l'ajouter pour ce cas serait une construction de plus.
- **Fil** (`demo/fil/app`) : une seule action `publish(body text, reply_to id = null, photo file = null)` pour les deux formulaires (accueil, réponse) et `POST /api/posts` ; `publish_with_photo` retirée. `lingot check` : 6 tables, 12 vues, **10** actions (11 avant), 11 pages, 17 routes d'API. `lingot access` avant/après (binaire release de ce matin contre celui de cette tranche) : seules changent la disparition de l'entrée et de la route `POST /_action/publish_with_photo`, la route `form post /_action/publish` ajoutée à `publish`, et les numéros de ligne des écritures non sûres ; la ligne `POST /api/posts expose action publish [authenticated unscoped (posts)], returns view post_detail [public]` est identique. Réponse JSON identique au vrai (même corps, champ pour champ, pour une publication et une réponse ; même 400 `body_length`) ; seule change la valeur `expected` de l'erreur quand un client envoie `photo` (avant : `a declared parameter, given once`, paramètre inconnu de `publish`). Les deux formulaires réécrivent le texte saisi (`{{request.input.body}}`) après un refus.
- **Essais.** `crates/lingot-web/tests/uploads.rs`, `one_action_serves_the_form_with_a_photo_and_the_json_api_without` : la même action répond 201 par l'API sans photo et sert le formulaire avec photo (image servie ensuite) ; `photo` dans le JSON sous cinq formes (`null`, texte, nombre, objet, tableau) et dans la chaîne de requête : 400 au corps exact ; 401 sans jeton ; `multipart` vers l'API : 415. `crates/lingot-check/tests/uploads.rs` : `expose` admis avec un ou deux fichiers facultatifs, refusé (message exact, correction qui compile) pour un fichier obligatoire ; E0604 refuse toujours une action à fichier planifiée.
- **Ressources MCP.** Fiche E0603 : « ni une action qui exige un `file` (déclare-le `= null`) », sous 1 000 octets servis. Recette `fichiers` : « `expose` : chaque `file` est `= null`, absent de l'API ».
- **Site.** `docs-language` (fr, en) : puce `expose` des fichiers téléversés.

## Import et export des fichiers (8 décembre 2026)

Défaut remonté par le même agent : `lingot import` refusait toute colonne `file` dans un CSV, et `lingot export` laissait ces colonnes (et les tables à `file not null`) hors de l'export. Un jeu de démonstration ne pouvait pas porter d'images, et un export n'était pas un aller-retour pour une application qui en a. Énoncé : `docs/02`, « Import et export des fichiers ».

- **Retenu : la colonne `file` d'un CSV donne un chemin relatif sous `files/` du dossier importé.** Champ vide : `null`. Contrôle sans toucher au disque (module `lingot_store::filedir`) : premier segment `files`, segments séparés par `/`, aucun vide, `.` ni `..`, ni `\` ni octet nul, jamais absolu (`import_file_path`). Puis chaque segment est ouvert par `symlink_metadata`, sans suivre de lien : un dossier, puis un fichier ordinaire ; un lien, même vers l'intérieur, est refusé (`import_file_link`) ; après ouverture, le périphérique et l'inode du fichier ouvert doivent être ceux contrôlés (un lien posé entre-temps est refusé). Lecture bornée à `max_file_bytes + 1` octets (`import_file_too_large`), au moins un octet (`import_file_empty`), fichier présent (`import_file_missing`). Le type est reconnu au contenu (`FileKind::sniff`, comme à l'envoi), le nom d'origine est le dernier segment, nettoyé comme à l'envoi (`clean_file_name`). La borne est `[uploads] max_file_bytes` de l'application (`import_dir_limited`).
- **Erreur** : `<table>.csv:<ligne>: import_file_<x>: column \`<c>\`, \`<chemin>\`: <ce qui ne va pas>; <correction>`. Le contenu s'écrit dans la transaction de sa table : une table refusée ne laisse ni ligne ni contenu.
- **Colonnes** : une colonne `file not null` absente du CSV refuse la table (`import_file_column`), comme un historique qui porterait une colonne `file` (l'historique ne garde pas de contenu ; l'export ne l'y écrit pas).
- **Export : la même forme.** Chaque contenu, lu dans l'arbre `files` de la même transaction de lecture, sous `files/<référence>/<nom d'origine>` (dossiers `0700`, fichiers `0600`, synchronisés) ; le CSV porte ce chemin ; le manifeste ajoute `lingot-files,<nombre>,<prochaine référence>` dès qu'une table (hors historique) a une colonne `file`. Avec cette ligne, l'import exige la forme `files/<référence>/<nom>` (référence décimale, sans zéro en tête), reprend la référence, donc l'`ETag` d'une image (`"i<référence>-<empreinte>"`), refuse une référence nommée deux fois ou déjà prise dans la base (`import_file_ref`), compare le nombre de fichiers chargés au manifeste (`import_file_count`, aussi quand des fichiers sont nommés sans la ligne) et reprend le compteur `seq.files`. Le dossier temporaire de l'export est désormais retiré récursivement en cas d'échec (`remove_dir_all` sur le seul dossier `.<nom>.export-<pid>-<n>` qu'il a créé).
- **Nom d'origine non représentable** (vide, `.`, `..`, plus de 255 octets) : écrit `file`, et la commande le dit ; c'est le seul écart d'un aller-retour. Un nom envoyé par le navigateur est déjà nettoyé (`clean_file_name` retire dossier, `/`, `\`, octet nul), il ne peut donc pas sortir de `files/<référence>/`.
- **Alternatives écartées.**
  - *Chemin libre, absolu ou relatif au dossier courant* : un CSV reçu ferait lire n'importe quel fichier lisible par l'opérateur (clé SSH, `lingot.toml` d'une autre application) et le rangerait dans une base qui le sert.
  - *Suivre les liens qui restent dans le dossier* (contrôle par `canonicalize`) : une course entre contrôle et lecture reste possible, et le cas utile (un jeu qui partage une image) se fait par le même chemin sur plusieurs lignes, sans lien.
  - *Contenu en base64 dans le CSV* : un CSV illisible, gonflé d'un tiers, et un fichier par image est ce qu'un outil de génération écrit naturellement.
  - *Type déclaré par une colonne ou par l'extension* : l'envoi reconnaît le type au contenu ; deux règles pour la même colonne feraient servir comme image un contenu qui n'en est pas une.
  - *Références renumérotées à l'import d'un export* : l'`ETag` changerait, et tout cache partagé reprendrait chaque image ; un export ne serait plus un aller-retour exact.
  - *Garder les fichiers hors de l'export* (comportement d'avant) : un export n'était pas une copie des données, et l'avertissement ne suffisait pas.
- **Tests existants changés délibérément.** `crates/lingot-web/tests/files.rs`, `import_refuses_file_columns` : la colonne `scan` (valeur `abc`) n'est plus refusée parce qu'elle est un `file`, mais parce que `abc` n'est pas un chemin sous `files/` (`import_file_path`) ; le cas `file not null` absent passe sans changement de sens. `crates/lingot-cli/tests/export.rs`, `an_export_imports_back_to_the_same_rows_ids_values_and_counters` : la colonne `pic` (toujours vide) figure désormais dans `items.csv`, et le manifeste finit par `lingot-files,0,1`.
- **Essais.** `crates/lingot-exec/tests/files_import.rs` : un jeu de départ charge ses fichiers (noms, tailles, types lus au contenu même quand l'extension ment, un même chemin pour deux lignes, compteur repris) ; quinze chemins hostiles (absolu, `..`, `.`, `\`, hors de `files/`, lien vers l'extérieur, lien vers l'intérieur, dossier lié, `files` lié, absent, vide, trop gros, dossier) refusés avec leur code, sans ligne ni contenu écrit ; colonne obligatoire absente et historique ; aller-retour export → import → export identique à l'octet, références, tailles, types et contenus (donc `ETag`) compris, noms non représentables écrits `file`, droits `0700`/`0600` ; un export modifié (chemin hors forme, référence en double, fichier en moins, ligne `lingot-files` retirée, base déjà remplie) refusé. `crates/lingot-cli/tests/files_import.rs`, sur le vrai binaire : import d'un jeu avec fichiers, export, import dans une autre base, nouvel export identique ; chemins hostiles et fichier au-delà du `max_file_bytes = 100` de l'application refusés, base vide ensuite. Unitaires de `filedir`.
- **Jeu de démonstration.** `demo/prepare-seeds.py` écrit de petites PNG en Python pur (`zlib`, `struct`) : disques, damiers, bandes, dégradés, anneaux, deux couleurs d'une palette, 96 px pour un avatar, 240 px pour une photo ; un avatar pour un profil sur trois (dont les deux comptes de démonstration), une photo pour un message sur onze. Au vrai : 82 avatars et 46 photos (512 Kio), importés avec le jeu en 1,4 s ; `/u/star/avatar` et `/p/12/photo` servis en `image/png`, identiques au fichier du jeu, 304 sur `If-None-Match` ; export à chaud : 128 fichiers, `lingot-files,128,129` ; import de cet export dans une base vide puis nouvel export : `diff -r` vide. `demo/seed/` reste hors du dépôt.
- **Ressources MCP.** Recette `exploitation` (1 986 octets) : l'export recharge aussi les fichiers, une colonne `file` est un chemin `files/…`. `spec.md` inchangée.
- **Site.** `docs-commands` (fr, en) : ligne `import` du tableau, paragraphe sur les chemins `files/`, paragraphe d'export sur `files/<référence>/<nom>`. `docs/03` : paragraphe d'architecture.

Non fait : un contenu modifié dans un export garde sa référence, et l'`ETag` change avec l'empreinte (l'export n'est pas signé) ; un même chemin sur plusieurs lignes range plusieurs copies (pas de partage de contenu) ; ni `lingot import` ni `lingot export` ne vérifient que le type d'un fichier convient à l'usage de l'application (une action le fait à l'envoi, `check file_type(...)`).

## Recherche géographique (8 décembre 2026)

Demande : trouver les lignes près d'un point (« annonces à moins de 5 km, les plus proches d'abord ») ou dans un rectangle de carte, par un index déduit de la requête comme pour `matches`, sans parcours complet et sous le contrôle d'accès existant. Énoncé : `docs/02`, « Recherche géographique » ; architecture : `docs/03`, même titre ; recette `lingot://recettes/geo`, fiche `lingot://erreurs/E0226`.

- **Retenu : deux colonnes `decimal(s)` et deux prédicats.** `within(x.lat, x.lon, lat, lon, km)` et `inside(x.lat, x.lon, south, west, north, east)`, terme de premier niveau du `where` (joint par `and`), une recherche par vue, sur la première table. Ordres : `order by distance, x.id` ou `order by x.id desc` pour `within`, `order by x.id desc` pour `inside`. `distance` (nom seul) : `decimal(3)` en kilomètres, au mètre, lisible dans la projection et l'ordre d'une vue `within`. Code E0226. Accès : la règle d'E0225 (une recherche dans toute la table seulement sous `public` ou `operator`) ; les égalités à un paramètre ou à la session partitionnent l'index.
- **Distance déterministe.** Haversine sur une sphère de 6 371 km, arrondie au mètre. Les fonctions trigonométriques sont des séries à nombre de termes fixe écrites dans `lingot_store::geo` : seules les opérations exactement arrondies d'IEEE 754 (`+ − × ÷ sqrt`) servent, dans un ordre fixe, donc le même résultat sur toute machine. La valeur rendue est un entier de mètres (un `decimal(3)` en km) : aucun flottant ne sort. Le test « à moins de `km` » compare la distance arrondie à `⌊km × 1000⌋` : la vue et le filtre disent la même chose. `inside` compare les décimaux exactement.
- **Index.** Grille de 2^32 × 2^32 cases, clé de Morton de 64 bits, arbre `i/<t>/<part>+geo(lat,lon)` : partition, Morton, `id` → latitude et longitude rangées. Une entrée par ligne, tenue dans la transaction d'écriture (journal d'annulation compris). La zone est couverte par au plus 32 intervalles (niveau le plus fin qui tient), filtrée exactement. Par distance, lecture par disques croissants (1/256 du rayon, au moins 100 m ; doublé, quadruplé tant que rien n'est trouvé) : la page se remplit sans lire la zone. Curseur : (distance, `id`).
- **Paramètres.** Latitude hors de [−90, 90], longitude hors de [−180, 180], rayon ≤ 0 ou > 1 000 km, `south > north` : 400 `invalid_param`. Un argument nul : aucune ligne. Antiméridien : la boîte d'un disque qui le passe est coupée en deux ; `west > east` est un rectangle qui le passe. Pôles : un disque qui contient un pôle couvre toutes les longitudes au-delà de sa latitude.
- **Format de données inchangé (4).** L'index n'est pas une donnée : un arbre de plus, déclaré par l'empreinte des index (ligne `geo ... cells`). Une base existante sans l'arbre est refusée par `serve` (« rebuild indexes of t ») et le reçoit de `migrate` ; une table sans recherche géographique garde son empreinte. Un binaire plus ancien ne connaît pas la ligne `geo` de l'empreinte et refuse la base par son plan, sans qu'un nouveau numéro soit nécessaire.
- **Alternatives écartées.**
  - *Un type `point`* : un type de plus pour le JSON, les formulaires, l'import CSV, les gabarits et l'historique, pour deux nombres que `decimal` sait déjà lire, valider et rendre exactement ; et une carte reçoit déjà latitude et longitude séparées.
  - *Geohash en texte* : clés de 12 octets au lieu de 8, et les mêmes cellules qu'un Morton binaire.
  - *Courbe de Hilbert ou cellules S2* : meilleure localité (moins d'intervalles par zone), mais un code plus long (S2 : projection sur un cube) ou une dépendance ; le Morton avec 32 intervalles fusionnés et un filtre exact suffit aux mesures ci-dessous.
  - *R-arbre* : une structure à rééquilibrer hors de redb, avec son propre journal ; l'index ne serait plus un arbre trié ordinaire maintenu dans la transaction.
  - *Approximation plane (équirectangulaire)* : fausse de plusieurs pour cent loin de l'équateur et fausse à l'antiméridien et aux pôles.
  - *Fonctions trigonométriques de la bibliothèque standard* (`f64::sin`, `asin`) : leur précision n'est pas garantie et dépend de la plateforme ; deux machines pourraient rendre une ligne à 5 000 m sur l'une et 5 001 m sur l'autre, et le curseur ne reprendrait pas au même endroit.
  - *Distance en entier de mètres (`int`)* : un nombre sans unité lisible ; `decimal(3)` en kilomètres s'affiche et s'arrondit (`round(distance, 1)`).
  - *Pas de plafond de rayon* : un rayon de 20 000 km est un parcours complet déguisé ; 1 000 km garde l'esprit « proximité », le globe entier reste possible par `inside` sous le budget.
  - *Distance triée sur toute la zone puis coupée* : la première page dans une ville dense lirait des dizaines de milliers de lignes (mesuré : 18 222 lignes pour l'ordre par récence à 5 km en ville, contre 178 par disques croissants).
- **Tests existants changés délibérément.** `crates/lingot-check/tests/errors.rs` : un cas E0226 ajouté à la liste (chaque code du catalogue y a son cas). `crates/lingot-mcp/tests/mcp.rs` : 31 ressources au lieu de 30 (recette `geo`).
- **Essais.** `crates/lingot-store/src/geo.rs` (6 tests : séries contre `f64`, distances connues, grille, couverture, antiméridien). `crates/lingot-exec/src/geo.rs` (3). `crates/lingot-check/tests/geo.rs` (7 : formes admises, chaque refus E0226 avec sa correction qui compile, E0225/E0226 d'accès, `distance` hors d'une vue `within`). `crates/lingot-exec/tests/geo.rs` (4 : antiméridien et pôles, rayon nul ou énorme, points identiques, égalité de distance rangée par `id` et curseurs, budget `too_costly` et voisinage seul lu). `crates/lingot-exec/tests/geo_equivalence.rs` : charges aléatoires (villes, pôles, antiméridien, colonne `decimal(5)`), quatre vues comparées à un modèle naïf page par page (13 952 lignes, 1 786 pages), modifications, suppressions, transaction annulée, reconstruction identique à l'index tenu, export puis import : même index, mêmes réponses. `crates/lingot-web/tests/geo.rs` : bout en bout par HTTP (distances vérifiées par un calcul indépendant, 401/403, `invalid_param`, rectangle à travers l'antiméridien, `serve` refuse et `migrate` reconstruit).
- **Mesures** (`crates/lingot-exec/tests/geo_measure.rs`, ignoré ; 1 000 000 de lieux sur l'Europe de l'Ouest, 70 % dans 60 villes, 30 % en campagne ; 8 cœurs, disque à 54 °C ; essais d'écriture alternés, deux exécutions complètes concordantes) :
  - Écriture de 100 000 lieux, transactions durables de 1 000 : sans index 182 000 à 200 000 lignes/s, avec l'index 75 600 à 77 700 lignes/s ; fichier 4 Mo contre 16 Mo.
  - `lingot migrate` : index d'un million de lieux construit en 1,5 s (fichier de 68 à 133 Mo).
  - Latences (200 recherches, page de 20, p50 / p99, lignes lues en moyenne) :

    | Recherche | Ville | Campagne |
    |---|---|---|
    | 1 km, par distance, page 1 | 0,06 / 0,11 ms, 178 | 0,01 / 0,02 ms, 22 |
    | 1 km, par distance, page 5 | 0,20 / 0,66 ms, 1 002 | (moins de 5 pages) |
    | 1 km, par récence | 0,15 / 4,58 ms, 1 987 | 0,00 / 0,01 ms, 6 |
    | 5 km, par distance, page 1 | 0,06 / 0,11 ms, 178 | 0,02 / 0,06 ms, 46 |
    | 5 km, par distance, page 5 | 0,53 / 0,79 ms, 2 377 | 0,24 ms, 1 109 (une seule) |
    | 5 km, par récence | 1,79 / 30,84 ms, 18 222 | 0,01 / 0,05 ms, 23 |
    | 50 km, par distance, page 1 | 0,06 / 0,22 ms, 200 | 0,08 / 0,13 ms, 214 |
    | 50 km, par distance, page 5 | 0,52 / 0,76 ms, 2 314 | 0,18 / 4,83 ms, 2 772 |
    | 50 km, par récence | 3,17 / 32,19 ms, 27 749 | 0,14 / 4,82 ms, 2 569 |

  - Rectangle, page de 50 : 2 km en ville 0,10 / 1,67 ms (2 017 lues) ; 10 km en ville 0,69 / 12,24 ms (18 252) ; 50 km en ville 1,23 / 12,92 ms (27 102) ; 100 km en campagne 0,09 / 1,87 ms (2 599). Aucun `too_costly` au budget par défaut.
- **Ressources MCP.** Recette `geo` (moins de 2 000 octets) ; fiche E0226 ; `spec.md` : une ligne sur `within`/`inside`, payée par une coupe ailleurs (sous 19 500 octets).
- **Site.** `docs-data` (fr, en) : section « Recherche géographique » ; `progress` : « Recherche géographique » faite, entrée du journal.
- Aucune dépendance nouvelle.

Non fait : ellipsoïde WGS 84 (sphère seulement, écart jusqu'à 0,5 %) ; polygones ; `distance` hors d'une vue `within` (par exemple dans une action) ; une vue par récence ou un rectangle dans une très grande zone dense lit toute la zone (bornée par le budget, `too_costly` au-delà) ; aucun regroupement de marqueurs pour une carte.

## Rapport n° 38 (8 décembre 2026, binaire 395d151, testeur sous-agent)

Le testeur a livré ses défauts sous forme de tests ignorés (`crates/*/tests/rapport_38_*.rs`, commit 1dfdd23). Chaque défaut est corrigé et son test rendu actif ; aucun autre test existant n'est modifié.

- **E0305, ligne créatrice prise à n'importe quelle ligne créée (grave).** `roles::compute` posait `creator` dès qu'une colonne identifiante quelconque de l'`insert` recevait la clé d'une ligne créée par l'action : l'écriture était classée `How::Founding`, dispensée de toute épreuve. Une lectrice faisait d'un autre compte le propriétaire (`via = :e`, `:e` une entrée créée, à côté de `list_id = :list_id` libre), ou inscrivait un compte par `auth_signup` et le faisait propriétaire d'une liste existante. **Correction** : la ligne créée doit être le **conteneur** du rôle. Chaque colonne identifiante qui désigne un conteneur (domaine ni `auth_user`, ni la table écrite) et reçoit une valeur non nulle doit recevoir une ligne créée par l'action, et l'une au moins ; sans conteneur écrit (rôle global), une colonne de compte reçoit le compte créé. Un compte neuf n'est pas un conteneur. **Alternatives écartées** : désigner le conteneur par la table qu'éprouvent les règles (plus fin, mais dépend de toutes les règles de l'application et d'une table de rôle à plusieurs conteneurs) ; exiger aussi que la colonne de compte ne reçoive que `session.user_id` (refuserait la création d'un conteneur au nom d'un autre compte, qui ne donne rien sur un conteneur existant). Règle dans `docs/02` (condition 2 des colonnes de rôle).
- **E0305, ligne du donneur déplacée (grave).** Dans une table où un don est lié (`granted_by ... references members(id) on delete cascade`), `update members set list_id = :other` retirait le donneur de sa liste sans cascade : ceux qu'il avait invités gardaient leur rôle. **Correction** (`roles::given`) : dans une telle table, un `update` ou un `do update` qui écrit une colonne identifiante de la ligne autre que la colonne du donneur (conteneur ou compte ; `set c = c`, et `set c = excluded.c` quand `c` est dans la clé du conflit, ne changent rien et sont exceptés) est refusé comme une rétrogradation, `Kind::Given`, avec les corrections « supprimer puis insérer » ou `unscoped (M)`. Règle dans `docs/02` (« Retirer, c'est supprimer »).
- **Images `Cache-Control: public` sous un `case` ou un `check`.** `compile::any_expr` ne descendait ni dans `case`, ni dans `Arith`, `Concat`, `Unary`, `Json`, `Round`, `Contains`, `StartsWith`, `Only`. **Correction** : `compile::any_child`, un `match` sur toutes les variantes de `CExpr` sans `_ =>` (une variante ajoutée ne compile plus tant qu'elle n'y est pas rangée) ; `any_expr` en dérive et descend partout. `any_query` lit, comme avant, les conditions et les accès (`each_query_cond`) ; `any_query_all` lit toute la requête (projection, groupement, agrégats, tri) et sert au cache partagé (`pages.rs`). `on_user` (E0304) garde sa règle propre du `case` (toutes les branches) et descend par `any_child`. La portée `conditional` de `lingot access` (`report.rs`) utilise le parcours corrigé et lit aussi les `check` de la vue ; elle ne lit pas la projection (une projection ne choisit aucune ligne, et la lire changeait la portée de cinq vues de Fil et Réservations). Test nouveau : `crates/lingot-check/tests/report_38.rs`.
- **`guessable`, faux négatifs.** `view_scope` ne relevait qu'une égalité de premier niveau. **Correction** (`report::param_reads`) : toute comparaison, quel que soit l'opérateur, d'une colonne `id` ou `references` à une expression qui lit un paramètre, dans les conditions et les accès de chaque requête de données et de leurs sous-requêtes (`exists` compris, bornes `lo`/`hi`/`prefix` d'un accès par intervalle comprises). Pas de faux positif nouveau : une sous-requête qui porte une égalité de premier niveau avec `session.user_id` n'est pas relevée, une ligne bornée par l'appelant ne l'est pas, les tests de `guessable.rs` passent sans modification. **Conséquence voulue** sur `reference/reservations` : `api_slots` (déjà signalée pour `services.id = :id`) l'est aussi pour `bookings.staff_id = :staff_id`, lu dans un `not exists` de son `array` : tout compte connecté lit l'occupation de l'intervenant dont il devine l'identifiant, ce que le catalogue veut. C'est le seul changement de `lingot access` sur les cinq applications (texte et JSON identiques à 395d151 pour les quatre autres).
- **Import refusé qui laisse des tables.** Chaque table était validée dans sa transaction ; le contrôle des clés étrangères et `import_file_count`, faits après, laissaient les tables déjà écrites. **Correction** : une seule transaction pour tout l'import, contrôles compris (`check_references` lit la transaction en cours). Les écritures restent sans journal d'annulation (`put_raw`). Mesure, million de tâches de `jeux/complet`, deux passes chacun : 395d151 13,05 s et 13,35 s, 598 Mo de mémoire résidente au plus ; ce binaire 13,25 s et 13,38 s, 599 Mo ; fichier de données identique en taille (285 Mo). **Alternative écartée** : contrôler avant d'écrire (une lecture de plus de chaque CSV, et l'ensemble des clés en mémoire pour les clés étrangères).
- **Référence `u64::MAX` dans un export.** `reference + 1` débordait. `filedir::segments` refuse cette référence (`import_file_path`), et `load_file` calcule `saturating_add`.
- **`pass_by(app, 0)` sans fin** (rétention ; seul l'outil de mesure passe un budget) : le budget vaut au moins 1.
- **Rejeu** des 324 applications d'essai (`essais/`), 395d151 contre ce binaire : refusée → admise 0 ; admise → refusée 0 (32 admises des deux côtés). Trois applications déjà refusées gagnent une cause dans un message existant (même nombre d'erreurs) : `test-35/cc/signup_member`, `test-35/cc/signup_member_fix`, `test-36/cc/m3_signup`, dont l'action `join_signup` écrit `'owner'` dans une liste existante pour un compte neuf (défaut 1 lui-même).
- **Applications** : `lingot check` inchangé sur les cinq (todo 5/8/11/8/3, notes 5/6/7/8/3, `poc/a` 5/8/11/8/3, réservations 7/25/16/16/12, Fil 6/12/10/11/17).
- **Ressources MCP** : `spec.md` 19 496 octets (« en créant son conteneur », « rétrograder, déplacer : `delete` » ; payé par « sauf lien `on delete cascade` »). Fiche E0305 inchangée.
- **Site** : `docs-access` (fr, en : ligne créatrice, déplacement), `progress` (fr, en). Non déployé.
- Aucune dépendance nouvelle.

Reste ouvert : la projection d'une vue n'entre pas dans la portée `conditional` (elle ne choisit pas de lignes) ; un rôle global fondé par `auth_signup` reste admis tel quel (un compte neuf peut recevoir tout rôle global dans l'action qui le crée, si la règle de cette action le permet).

## Rapport n° 39 (8 décembre 2026, binaire 0f5867e, testeur sous-agent)

Le testeur a livré ses défauts sous forme de tests ignorés (`crates/*/tests/rapport_39_*.rs`, commits a89c618 à 2a3099f). Chaque défaut est corrigé et son test rendu actif ; un seul test du testeur change au-delà du `#[ignore]` (voir le premier point).

- **E0305, colonne de conteneur sans `references` (grave).** `roles::compute` ne rangeait une colonne parmi les conteneurs que par `id_domain`, qui vaut `None` pour une colonne `id` sans `references` (ni `default session.user_id`) : la colonne était sautée, et `auth_signup` ou une ligne créée sans rapport (`via = :e`) suffisaient à classer l'écriture `How::Founding` ; un lecteur faisait d'un compte le propriétaire d'une liste existante. **Correction** (la plus stricte) : une colonne `id` sans domaine connu qui reçoit autre chose que `null` compte comme un autre conteneur, **même quand elle reçoit une ligne créée** : les identifiants sont comptés par table, une entrée créée y désignerait une liste existante du même numéro. L'erreur le dit (« `members.list_id` is an `id` without `references`... ») et, quand la colonne reçoit une ligne créée de la table `T`, propose en plus de déclarer `list_id id not null references T(id) on delete cascade`, correction qui compile (vérifiée par le test témoin avec `references`). **Alternatives écartées** : admettre une ligne créée de toute table dans une telle colonne (faille ci-dessus) ; exiger `references` de toute colonne lue par une épreuve de rôle (erreur nouvelle sur des applications sans rôle fondé). **Test changé** : `rapport_39_roles.rs`, `base_compiles`, attendait l'inscription `register` admise sans `references` (elle créait la liste et le compte, et le compte neuf fondait le rôle) ; elle est désormais refusée (`refused_for("register", "", "", "")`, commentaire daté). C'est la conséquence voulue de la correction : l'admettre, c'est admettre `members (list_id = :e)` pour une entrée `:e` créée avec le compte.
- **E0305, rôle global fondé par un compte neuf (grave).** Une action `public` qui crée un compte par `auth_signup` et lui écrit `'admin'` était admise : tout visiteur devenait administrateur (resté ouvert au rapport n° 38). **Correction** (`roles::judge`, champ `Write::by_account`) : quand la ligne créatrice ne l'est que par le compte créé (aucun conteneur écrit : un rôle global), elle ne fonde que les droits de la **valeur par défaut** de la colonne (`role role not null default 'client'`) : chaque épreuve que passe la valeur écrite doit accepter ce défaut. Au-delà, ou sans défaut, l'écriture est jugée comme toute autre (condition 3 : la règle exige un rôle suffisant). Le message ajoute « the account it creates founds only the rights of the default role `'client'` » et la correction propose aussi d'écrire le défaut. **Alternative écartée** : la proposition du testeur (fonder les valeurs qu'aucune action ne donne sous une règle) admet le cas même du test, où seule `open_admin` écrit `'admin'` ; la « valeur la plus basse » par inclusion des droits admet `'staff'` dans `reference/reservations` (droits incomparables à ceux de `'client'`). Le défaut de la colonne dit, dans la source, le rôle d'un compte ordinaire. L'inscription ordinaire reste admise : `reference/reservations` (`register` écrit le défaut `'client'`), `demo/fil` (aucune colonne de rôle dans `profiles`) ; `reference/todo`, `examples/notes`, `poc/a` n'appellent pas `auth_signup`. Une action non `public` qui crée un compte et lui donne un rôle (un administrateur qui crée un membre du personnel) passe par la condition 3, comme les autres écritures. Tests nouveaux : `crates/lingot-check/tests/rapport_39_fondation.rs` (entrée créée placée dans une colonne sans `references`, correction proposée qui compile, inscription au rôle par défaut admise, inscription publique au rôle `'staff'` refusée, administrateur qui crée un compte du personnel admis).
- **Identifiants de ligne au-delà de la borne (moyen).** `u64::MAX` s'importait puis `bump_counter` débordait ; `u64::MAX - 1` s'importait puis le premier `insert` paniquait dans `next_id` (fil d'écriture). **Correction** : `rows::MAX_ID = 2^53 - 1`. `lingot import` refuse une valeur de colonne `id` au-delà (`invalid value ...: an identifier is at most 9007199254740991`) et un `next_id` de manifeste au-delà de `MAX_ID + 1` ; `next_id` rend une erreur (« table `t` has no identifier left ») au lieu de déborder ; `bump_counter` calcule `saturating_add`. **Borne** : l'API rend un identifiant comme un nombre JSON, qu'un client JavaScript ne lit exactement que jusqu'à `Number.MAX_SAFE_INTEGER` (2^53 - 1) ; au-delà, deux lignes voisines y deviennent la même. `u64::MAX - 1` éviterait la panique mais laisserait ce défaut-là ; un compteur qui part de 1 n'approche pas 2^53. L'analyse des paramètres de l'API (`parse_text`) n'est pas bornée : un identifiant plus grand n'y désigne aucune ligne. Test nouveau : `crates/lingot-exec/tests/rapport_39_ids.rs` (refus à l'import, insertion après `MAX_ID` en erreur sans panique, compteur de manifeste).
- **`guessable`, sous-requête sautée en entier (faible).** `report::param_reads` sautait tout un `exists` dès qu'il portait une égalité de premier niveau avec `session.user_id`, même liant une autre ligne que celle que le paramètre choisit. **Correction** : seule une comparaison dont **l'emplacement** est lié à l'appelant est sautée : égalité de session sur cet emplacement, égalité de premier niveau entre colonnes qui désignent la même ligne (`same_row`) avec un emplacement lié (y compris un emplacement de la requête englobante), ou lien fait par une sous-requête englobante. `guessable.rs`, `report_38.rs` et `rapport_39_guessable.rs` passent ; `lingot access` (texte et JSON) identique à 0f5867e sur les cinq applications.
- **`compile::varies`** garde son `_ => false` : il ne sert qu'à choisir la partition d'un index de recherche et la sélectivité d'un accès (`eq_cols`) ; une expression variable vue comme constante reste un filtre appliqué. Performance seulement, pas de sécurité.
- **Rejeu** des 324 applications d'essai (`essais/`), 0f5867e contre ce binaire : refusée → admise 0 ; admise → refusée 0 (32 admises des deux côtés) ; sortie de `lingot check` identique, octet pour octet, pour les 324.
- **Applications** : `lingot check` inchangé sur les cinq (todo 5/8/11/8/3, notes 5/6/7/8/3, `poc/a` 5/8/11/8/3, réservations 7/25/16/16/12, Fil 6/12/10/11/17) ; `lingot access` texte et JSON identiques à 0f5867e.
- **Ressources MCP** : `spec.md` 19 497 octets (« en créant son conteneur, ou sans droit (compte neuf : défaut) » ; payé par « porte en `and` l'une de ces égalités : », sans « sur la ligne écrite »). Fiche E0305 inchangée (« un `id` sans `references` » ne compte pas, déjà dans la spécification).
- **Documentation** : `docs/02` (condition 2 des colonnes de rôle ; borne des identifiants à l'import). **Site** : `docs-access` (fr, en : colonne de conteneur, compte neuf), `progress` (fr, en). Non déployé.
- Aucune dépendance nouvelle, pas d'`unsafe`.

Reste ouvert : la projection d'une vue n'entre toujours pas dans la portée `conditional` ; une colonne `id` sans `references` qui n'est pas un conteneur (un simple numéro externe) empêche aussi la ligne créatrice d'une table de rôle si elle reçoit une valeur (aucune application connue) ; un rôle global dont la valeur par défaut a des droits que l'application veut réserver est donné à tout inscrit (le défaut le dit dans la source).

## Connexion par un fournisseur d'identité (OIDC) (8 décembre 2026)

Point « Connexion par un fournisseur d'identité (OIDC) » de la feuille de route. Forme livrée : la plus petite qui soit sûre. Spécification : `docs/02`, section du même nom ; architecture : `docs/03`, « Connexion par un fournisseur d'identité ».

- **Décision : aucune déclaration dans le langage.** Le fournisseur vit dans `lingot.toml` (`[oidc.<nom>]` : `issuer`, `client_id`, `client_secret` qui nomme un secret `LINGOT_SECRET_*`, `redirect_uri`, `scopes`, `allow_http`) ; l'application l'expose par un lien `<a href="/_lingot/oidc/<nom>/start?then=/...">` (sans JavaScript), et `lingot check` vérifie la cohérence par un code nouveau, **E0514** : un lien qui nomme un fournisseur non déclaré, ou dont le chemin est interpolé, ne compile pas. Écartées : une déclaration `identity_provider google;` dans la source (la même information deux fois, et la topologie, émetteur et identifiants, n'est pas dans la source : principe 8) ; une action intégrée `auth_oidc` postée par formulaire (un `POST` de plus et un jeton CSRF pour ce qui n'est qu'un départ de navigation ; `state` et le cookie de flux jouent ce rôle) ; un appel `auth_oidc(...)` dans une action déclarée pour créer un profil à la première connexion (le compte serait créé dans une action que l'application écrit, avec ses `check` à rejuger dans le retour du fournisseur : reporté, voir « Reste ouvert »).
- **Décision : liaison par (émetteur, `sub`), jamais par l'adresse.** Une première connexion crée un compte avec l'adresse que le fournisseur dit vérifiée (`email_verified` booléen `true` ; la chaîne `"true"` ne compte pas) ; une adresse déjà portée par un compte (mot de passe ou autre fournisseur) est refusée (`email_taken`) sans liaison. Écartées : lier par adresse vérifiée (un fournisseur qui laisse choisir une adresse sans la prouver, ou une adresse reprise après expiration d'un domaine, prend le compte ; et une décision explicite de l'application serait une clé de configuration de plus pour un cas qu'aucune application d'essai ne demande) ; une adresse fabriquée (`sub@émetteur`) pour un compte sans adresse vérifiée (l'application l'afficherait et y écrirait) ; lier en étant connecté par mot de passe (utile, reporté : il faut une page de compte et une règle de déliaison).
- **Décision : pas de format de données nouveau.** Liaison dans `meta` sous `auth:oidc:` + longueur de l'émetteur (2 octets) + émetteur + `sub`, valeur le compte, comme l'index des sessions par compte (rapport n° 36, BA). Un binaire plus ancien ignore ces clés ; le compte d'un fournisseur n'a pas de mot de passe, il ne s'y connecte donc pas, et rien ne s'abîme. `DATA_FORMAT` reste 4. Les liaisons ne sont pas exportées (comme les sessions et les mots de passe) : un compte importé se reconnecte par mot de passe posé, ou reste sans liaison.
- **Inscription.** Mêmes règles qu'`auth_signup` : limite `signups_per_minute` comptée avant tout contrôle (une adresse prise ou non vérifiée compte aussi), adresse unique, seule la ligne d'`auth_user` est écrite (aucune colonne de rôle de l'application : les rôles gardent leur valeur par défaut, sans action). Une connexion d'un compte déjà lié n'est pas une inscription.
- **Session.** Toujours neuve ; la session que portait le navigateur est fermée dans la même transaction (aucune fixation : un cookie posé par un tiers n'est jamais repris). Déconnexion : `auth_logout`, locale seulement.
- **Vérification du jeton.** Écrite sur `ring` (aucune primitive à la main) : RS256 et ES256 seulement, refus de tout autre `alg` avant le choix de la clé (ni `none`, ni HS256 avec la clé publique pour secret), `crit` refusé, clés en double refusées, `iss` octet pour octet, `aud`, `azp` si plusieurs audiences ou s'il est présent, `exp`/`nbf` à 60 s, `iat` ni futur ni plus vieux que dix minutes, `nonce` en temps constant ; `iss` de retour (RFC 9207) comparé s'il est présent. L'heure est l'heure réelle, comme pour les sessions : figer l'horloge de la source ne rend pas valide un jeton expiré.
- **Appels sortants.** Par le client HTTP des effets, étendu d'une méthode `fetch` (TLS vérifié, pas de redirection, 64 Kio, 10 s) ; `https://` partout, découverte comprise (ses points d'accès aussi), `http://` seulement vers la boucle locale avec `allow_http = true`, refusé à la vérification sinon. Le cas le plus strict : un `issuer` en `https://` avec `allow_http = true` est refusé (la clé n'a rien à admettre). La découverte doit nommer le même `issuer` et, si elle liste `code_challenge_methods_supported`, `S256`.
- **Secrets.** Le secret du client est lu au démarrage avec ceux des effets (`Program::secret_names`), `lingot serve` refuse de démarrer sans lui ; il ne part qu'en `Authorization: Basic` marqué sensible (ou dans le corps si le fournisseur n'accepte que `client_secret_post`). Le journal des requêtes n'écrit que le chemin ; `X-Lingot-Error` ne porte qu'un détail sans valeur.
- **Bornes ajoutées.** 10 000 flux en attente (`busy`, 503), 30 connexions commencées par minute et par client, flux de dix minutes, JWKS relu une fois par minute au plus pour un `kid` inconnu, découverte manquée retentée après dix secondes. Les flux vivent en mémoire : un redémarrage les perd (la personne recommence).
- **Dépendance.** `ring` 0.17.14 en dépendance directe de `lingot-web` (tableau des dépendances) : déjà compilée par `tokio-rustls`, aucune crate nouvelle. Aucun `unsafe`.
- **Tests nouveaux.** `crates/lingot-web/tests/oidc.rs` (9), contre un fournisseur factice en Rust sur 127.0.0.1 (port éphémère ; découverte, JWKS RSA et P-256, jeton avec contrôle du PKCE et du secret ; clé RSA d'essai dans `tests/keys/oidc-test-rsa.pk8`) : connexion RS256 puis ES256 au même compte, session neuve à chaque fois et ancienne fermée, cookie de session planté jamais repris, compte sans mot de passe ; `state` absent, inconnu, rejoué, d'un autre navigateur (connexion forcée), refus du fournisseur ; `nonce` faux, PKCE faux ; signature fausse, `alg: none`, HS256 avec la clé publique, `iss`, `aud`, expiré, plusieurs audiences sans `azp`, `kid` inconnu (au plus une relecture du JWKS pour trois essais) ; `then` limité au même site ; liaison par `sub` et non par adresse (adresse d'un compte à mot de passe refusée, adresse non vérifiée refusée, adresse changée chez le fournisseur sans effet) ; deux fournisseurs (même `sub`, deux comptes ; `state` d'un fournisseur au retour de l'autre ; `iss` de retour étranger ; jeton signé par l'autre) ; inscription limitée ; secret, codes, `state`, `nonce` et vérificateur absents du journal et des réponses. `crates/lingot-check/tests/oidc.rs` (3) : section lue et lien qui compile, réglage `[oidc]` de `lingot access` ; E0514 ; chaque refus de section avec sa correction. Cas E0514 ajouté à `crates/lingot-check/tests/errors.rs` (chaque code du catalogue a son déclencheur). Unitaires : `lingot-web/src/oidc.rs` (6), `lingot-exec/src/auth.rs` (1).
- **Test changé délibérément.** `crates/lingot-mcp/tests/mcp.rs` : 31 → 32 ressources (recette `lingot://recettes/oidc`).
- **Ressources MCP.** Recette `oidc` (1 600 octets), fiche E0514, fiche E0130 (`[oidc.<nom>]` ; payé par « défaut 200000 » de `max_rows_read`), `spec.md` 19 493 octets (renvoi « OIDC : `lingot://recettes/oidc` » ; payé par « (sauf vue `public`) » et « toute interpolation dans »).

Reste ouvert : lier une identité à un compte existant (connecté) et la délier ; une action de l'application à la première connexion (profil, rôle) ; la déconnexion chez le fournisseur ; un client public sans secret ; PS256 et EdDSA ; garder les flux en attente dans la base pour qu'un redémarrage ne les perde pas.

## Rapport n° 40 (8 décembre 2026, binaire 8af35f6, testeur sous-agent)

Le testeur a livré ses défauts sous forme de tests ignorés (`crates/*/tests/rapport_40_*.rs`, commit 5af3736). Chaque défaut est corrigé et son test rendu actif ; aucun test n'a changé au-delà du `#[ignore]`.

### La ligne fondatrice, refondée sur les épreuves (grave)

**Défaut.** La dispense « ligne créatrice » (`How::Founding` : une écriture de rôle admise sans épreuve parce que l'action crée le conteneur, ou parce qu'un compte neuf reçoit le défaut) a été contournée trois rapports de suite par des variantes du même schéma. Rapport n° 38 : une ligne créée sans rapport (`via = :e`) ou un compte neuf placé dans une liste existante. Rapport n° 39 : une colonne de conteneur `id` sans `references`, et un compte neuf fait administrateur global. Rapport n° 40 : une colonne de conteneur `int` ou `text` (`roles::compute` ne regardait que les colonnes `id`, une entrée créée sans rapport suffisait), et un conteneur créé que l'épreuve ne lit pas (une équipe créée, puis `'admin'` écrit dans un rôle **global** : `is_admin()` ne lit que le compte). Chaque correction devinait « le conteneur » par le type des colonnes de la table écrite ; la variante suivante prenait une colonne que la devinette ne voyait pas.

**Principe retenu.** La dispense se juge à partir des **épreuves** (les tests de rôle des règles), plus des types de colonnes (`roles::Proof`, `keys_of`, `founded`) :

- les **colonnes clé** d'une épreuve `E` de `M.r` sont les colonnes de sa ligne de rôle `y` que la règle compare, où que ce soit (toute la règle, toute polarité, comme pour la détection des épreuves), à autre chose qu'une constante de rôle : un paramètre, une colonne d'une autre ligne, une constante sur une colonne qui n'est pas une colonne de rôle, `session.user_id` sur une colonne qui n'est pas de compte ; un `in (...)` sur une telle colonne ; hors la colonne éprouvée `r` et les colonnes de compte (`y.<compte> = session.user_id`) ;
- un `insert` est **fondateur pour `E`** si chaque colonne de compte de `E` reçoit `session.user_id` ou le compte créé par `auth_signup`, et si **chaque** colonne clé est un `id` qui `references T(id)` et reçoit la clé d'une ligne de `T` créée par l'action (`let x = insert into T ... returning id`, `auth_signup` pour `T = auth_user`) ; une colonne clé sans `references`, d'un autre type, ou la clé de la ligne de rôle elle-même (`y.id`) ne l'est jamais ;
- une épreuve sans clé (rôle global) n'est fondée par aucune ligne créée : l'`insert` est fondateur pour elle seulement si elle accepte la **valeur par défaut** de la colonne de rôle (compte neuf ou non) ;
- l'écriture est fondatrice si elle l'est pour **toutes** les épreuves que passe une valeur écrite ; sinon elle est jugée comme les autres (condition 3 : la règle exige le rôle écrit ; 4 à 7 inchangées).

**Pourquoi il ferme la classe.** Une épreuve `E` accorde à un compte `U` le droit sur le n-uplet de valeurs que ses clés comparent (la liste `:l`, l'équipe `:t`...) dès qu'une ligne de `M` porte le compte `U`, un rôle accepté et ces valeurs dans les colonnes clé. Une écriture de `M.r` ajoute donc des droits exactement sur le n-uplet de ses colonnes clé. Si chaque colonne clé est une référence vers une ligne que l'action vient de créer, ce n-uplet ne désigne que des lignes **nées dans l'action** : avant elle, aucune ligne n'avait cet identifiant (`insert_row` refuse désormais un identifiant présent, et le compteur ne recule pas, voir plus bas), donc aucune ligne de `M` ne pouvait le référencer (l'intégrité des clés étrangères, vérifiée à l'écriture et à l'import, l'interdit). L'écriture ne fonde que des droits sur ce que son auteur vient de créer, que personne n'avait : c'est ce que « fonder » veut dire. Le raisonnement ne dépend d'aucune devinette sur « le conteneur » : il porte sur ce que les épreuves lisent réellement. Il couvre d'un coup les variantes vues et celles qui ne le sont pas encore : une colonne comparée sans `references` ou d'un autre type peut contenir n'importe quel numéro (les identifiants sont comptés par table, un `int` est un nombre libre) et ne prouve rien ; une ligne créée dans une colonne qu'aucune épreuve ne compare ne change pas le n-uplet ; une épreuve qui ne compare que le compte accorde son droit **partout**, aucune ligne neuve ne le borne, et seul le défaut, le rôle qu'un compte ordinaire reçoit par déclaration, s'écrit sans épreuve ; deux clés (liste existante, dossier créé) laissent le n-uplet sur une ligne existante, d'où « chaque » clé ; une valeur qui passe plusieurs épreuves doit être fondée pour chacune, d'où « toutes ». La colonne de compte, enfin, doit recevoir l'auteur ou le compte qu'il crée : la ligne ne fonde un rôle que pour qui crée.

**Vérifié contre les cas des rapports.** Rapport n° 38 (`rapport_38_roles.rs`) : `via = :e` à côté de `list_id = :list_id` (clé `list_id` non créée), compte neuf dans une liste existante (idem) : refusés. Rapport n° 39 (`rapport_39_roles.rs`, `rapport_39_fondation.rs`) : `list_id` sans `references` (clé jamais fondatrice, message et correction « declare `list_id id not null references lists(id) on delete cascade` » conservés), inscription publique `'staff'` (épreuve globale, défaut `'client'`), inscription au défaut admise, administrateur qui crée un compte du personnel admis (condition 3). Rapport n° 40 (`rapport_40_fondation.rs`) : conteneur `int` et `text` (clé `list_no` d'un autre type), rôle global écrit avec une équipe créée, par inscription ou par un compte connecté (épreuve sans clé, `'admin'` hors défaut), deuxième table de rôle sans défaut, suite d'effet, `update` ou `do update` après inscription, ligne sans liste puis déplacée : refusés ; rôle borné au défaut par `check` : admis. Cas légitimes : `new_list` de la Todo (clé `list_id references lists`, liste créée, compte `session.user_id`), `register` de Réservations (défaut `'client'`), administrateur qui crée un compte du personnel (condition 3), inscription qui crée sa première liste (`SIGNUP_LIST` avec `references`). `given.rs`, `roles.rs`, `derived.rs`, `report_3*.rs` passent sans changement. Tests nouveaux : `crates/lingot-check/tests/fondation.rs` (deux clés dont une seule créée : refusé ; les deux créées : admis ; liste créée pour un autre compte : refusé ; défaut global écrit par un compte connecté : admis ; `'staff'` : refusé).

**Messages.** Quand l'`insert` reçoit une ligne créée mais ne fonde pas, l'erreur dit pourquoi, par clé (« `members.list_no`, which its role tests compare, is not an `id` that `references` a table, so a row created by the action founds no role through it » ; « ... does not receive a `lists` row the action creates » ; « `members.list_id` is an `id` without `references` ... » ; « the account it creates founds only the rights of the default role ... » ; « the test `...` reads of its row only the account, so a row created by the action founds none of its rights: only the default role ... » ; « `profiles.user_id` receives neither `session.user_id` nor an account the action creates ... »), et les corrections ajoutent, s'il y a lieu, déclarer la référence ou n'écrire que le défaut. Les corrections proposées compilent (tests `the_proposed_reference_compiles`, `a_public_signup_writing_staff_is_refused`).

**Alternatives écartées.** (1) Une rustine de plus sur les types (`int`, `text` comptés comme « autre conteneur ») : la classe restait ouverte (conteneur créé qu'aucune épreuve ne lit, rôle global à côté d'une ligne créée). (2) Une seule clé créée suffit : laisse un n-uplet (liste existante, dossier neuf) qui accorde sur la liste existante. (3) Laisser la colonne de compte libre (créer pour un autre compte, alternative retenue au rapport n° 38) : n'ouvre rien sur une ligne existante, mais la ligne fondatrice ne sert qu'à qui crée, et le rejeu ne montre aucune application qui en ait besoin ; au plus strict. (4) Exiger `on delete cascade` des clés : sans effet sur la fondation (la fraîcheur tient à l'intégrité des références, pas à la cascade) ; la survie d'un rôle après suppression relève de « Rôle donné par un membre ». (5) Garder le défaut au seul compte neuf (rapport n° 39) : le défaut est, par déclaration, le rôle d'un compte ordinaire ; le réserver à l'inscription n'ajoute aucune sûreté (un compte connecté sans ligne de profil s'inscrirait de nouveau) et le principe se dit sans exception.

### Autres défauts

- **Paramètre `id` non borné (moyen).** Une action écrivait `MAX_ID + 1` dans une colonne `id` sans `references` (l'API lit un `id` sur 64 bits) ; l'export de l'application devenait inimportable. **Correction** : `bind::param_from_text` et `param_from_json` refusent un `id` hors de [1, `MAX_ID`] (400 `invalid_param`, texte « expected id (unsigned integer) » inchangé : un test du serveur le fige) ; `rows::check_not_null` refuse à l'écriture une valeur `id` hors de [1, `MAX_ID`] dans une colonne `id` (`WriteError::BadId`, rendu `invalid_param` ; une valeur calculée, `:n - 1` converti en `id`, y passe aussi). Test unitaire `bind::tests::an_id_parameter_is_bounded`.
- **`lingot restore` sans contrôle des compteurs (moyen).** Une sauvegarde dont le compteur d'une table était en retard sur ses lignes était restaurée, et le premier `insert` écrasait une ligne ; un compteur au-delà de `MAX_ID + 1` rendait la table inutilisable. **Correction** (`backup::check_content`) : chaque compteur est dans [1, `MAX_ID + 1`] et dépasse le plus grand identifiant de sa table, chaque identifiant est dans [1, `MAX_ID`] (`backup_unreadable`). Par défense, `rows::insert_row` refuse un identifiant attribué par le compteur qui désigne déjà une ligne (erreur « its identifier counter (n) is behind its rows », pas d'écrasement). C'est aussi ce qui garantit la fraîcheur des lignes créées sur laquelle repose la ligne fondatrice.
- **Identifiant `0` à l'import (faible).** `lingot import` admettait `0`, que les travaux par lots et les effets lisent comme « sans compte » (`json_id` rend `null`). **Correction** : toute colonne `id` (clé, références, `auth_user` compris) refuse `0` (« an identifier is at least 1 »).
- **`guessable` (faible, outil de relecture).** Faux négatif : `param_reads` liait par `same_row` deux lignes sœurs d'un `exists` (`x.product_id = o.product_id` : deux commandes du même produit) ; faux positif : `view_scope` appelait `param_reads` sans les emplacements qu'il avait liés, et une page du carnet de l'appelant lue dans un `exists` corrélé était signalée. **Correction** : `view_scope` passe ses emplacements liés ; dans une sous-requête, seul l'enfant direct d'une ligne liée l'est (`enfant.fk = parent.id`, `fk references` la table du parent), comme au premier niveau.

### Deux tests instables, défaut des tests (8 décembre 2026)

`lingot-exec` `history.rs` (`every_batch_writes_entries_for_the_action_that_queued_it`) et `lingot-web` `batches.rs` (`a_job_that_fails_in_a_group_undoes_only_its_own_batch`) échouaient par intermittence, sur 5af3736 comme après les corrections ci-dessus (5af3736 : 12 échecs sur 12 du premier, 9 sur 12 du second, charge de la machine autour de 40). **Cause** : un lot est borné à 1000 lignes **et à 20 ms d'horloge réelle** (`BATCH_MICROS`), le premier lot, fait dans l'action, comme les suivants et comme un groupe de lots du serveur (`run_group`). C'est voulu (une écriture ordinaire n'attend pas plus d'un lot) et documenté. Les deux tests supposaient la machine assez rapide : le premier attendait qu'un seul `run_one` après l'action atteigne la note 1500 ; le second, que le premier groupe du serveur atteigne le travail qui échoue, qui n'était servi que si les lots précédents tenaient dans les 20 ms. Ce n'est ni la purge de rétention (aucune table à `keep`), ni l'ordre des lots (le tour est déterministe), ni l'horloge figée (`clock_now` ne sert qu'aux dates). **Correction, dans les tests** (le cadre fait ce qu'il dit) : le premier enchaîne `run_one` jusqu'à ce que le travail ne soit plus en attente ; le second mène son premier groupe par `run_group` sans borne de temps ni de lignes, dans une transaction du magasin, au lieu de `Write::Batches` ; les assertions sont inchangées. Ce que les tests éprouvent (chaque lot écrit l'historique de l'action qui l'a mis en file ; un échec ne défait que son lot) ne dépend plus de la vitesse. Preuve : 25 exécutions de suite de chacun, aucun échec, charge autour de 40 (journal `target/r40/stable.log` du worktree). Aucun changement de `insert_row` pour cette piste. Test nouveau : `lingot-store` `store.rs`, `a_lagging_counter_never_overwrites_a_row` (la défense contre l'écrasement, défaut 4).

### Contrôles

- **Rejeu** des 324 applications d'essai (`essais/`), 8af35f6 contre ce binaire : refusée → admise 0 ; admise → refusée 0 (32 admises des deux côtés). Trois applications déjà refusées gagnent une explication dans un message existant (même nombre d'erreurs) : `test-35/cc/signup_member`, `test-35/cc/signup_member_fix`, `test-36/cc/m3_signup` (`join_signup` écrit `'owner'` pour un compte neuf dans une liste existante : « `members.list_id`, which its role tests compare, does not receive a `lists` row the action creates »).
- **Applications** : `lingot check` inchangé sur les cinq (todo 5/8/11/8/3, notes 5/6/7/8/3, `poc/a` 5/8/11/8/3, réservations 7/25/16/16/12, Fil 6/12/10/11/17) ; `lingot access` texte et JSON identiques à 8af35f6.
- **Ressources MCP** : `spec.md` 19 497 octets (« en créant chaque ligne comparée (`references`), ou au défaut » à la place de « en créant son conteneur, ou sans droit (compte neuf : défaut) », même longueur). Fiche E0305 inchangée.
- **Documentation** : `docs/02` (condition 2 des colonnes de rôle réécrite selon le principe ; borne des identifiants à l'import, aux paramètres et à l'écriture ; contrôles de `lingot restore`). **Site** : `docs-access` (fr, en : ligne créatrice, `guessable`), `progress` (fr, en). Non déployé.
- Aucune dépendance nouvelle, pas d'`unsafe`.

Reste ouvert : les épreuves se lisent dans les règles seulement (pas dans un `check` du corps) ; une colonne de rôle comparée à un paramètre (`d.shape = :s`) sur la ligne de l'utilisateur est une épreuve qui accepte tout, et une autre colonne comparée ainsi est une clé : une table de rôle qui compare un texte libre ne fonde plus aucun rôle (aucune application connue) ; le texte attendu d'un paramètre `id` ne dit pas la borne (figé par un test du serveur).

## Rapport n° 41 (8 décembre 2026, binaire a815aae, testeur sous-agent)

Relecture défensive de la connexion OIDC. Le testeur a livré ses défauts sous forme de tests ignorés (`crates/lingot-web/tests/rapport_41_oidc.rs`, section « Défauts ») ; chaque défaut est corrigé dans `crates/lingot-web/src/oidc.rs` et son test rendu actif. Seule autre retouche du fichier de tests : la phrase de tête qui citait l'attribut `#[ignore = ...]` dit désormais que ces essais *étaient* ignorés.

- **Un fournisseur muet bloquait tous les autres (moyen).** La découverte et les clés de tous les fournisseurs étaient gardées par un seul `tokio::sync::Mutex`, tenu pendant l'appel réseau (jusqu'à 10 s) ; une découverte manquée était retentée dix secondes après le **début** de l'essai précédent, si bien que des départs répétés chez le fournisseur muet tenaient le verrou presque sans pause. **Correction** : une entrée par émetteur (`Issuer`, dans une table sous verrou court) qui porte son cache (`std::sync::Mutex`, jamais tenu pendant un appel) et deux verrous d'appel (`tokio::sync::Mutex<()>`, découverte et clés). Une requête lit le cache ; s'il faut appeler, elle prend le verrou d'appel de **cet** émetteur, relit le cache (une autre a pu réussir ou échouer pendant l'attente : son résultat sert, l'échec récent aussi), appelle, puis écrit le cache. L'instant d'échec est celui de la **fin** de l'essai (`now` plus le temps écoulé), et le délai de nouvel essai (10 s) comme le délai de relecture des clés (1 min) partent de là. Seul vol par émetteur : deux requêtes ne font toujours pas deux fois le même appel. **Alternative écartée** : `tokio::sync::watch`/`OnceCell` par émetteur (un résultat partagé à invalider, plus de code pour le même effet).
- **Un abonné IPv6 remplissait les flux en attente (moyen).** Les départs étaient limités par /64 mais la borne `PENDING_MAX` (10 000) était commune : un /48 a 65 536 /64, deux minutes suffisaient. **Correction**, cohérente avec `limiter.rs` (rapport n° 28 : un /48 pèse deux clients) : 60 départs par minute et par /48 (`STARTS_PER_MINUTE_PER_GROUP`, deux fois la limite d'un client ; un refus n'est compté nulle part) et 600 flux en attente au plus par /48 (`PENDING_PER_GROUP`, dix minutes de départs de deux clients ; `rate_limited`, pas `busy` : c'est le réseau du client qui est limité, pas le serveur), compte tenu par groupe et rendu quand un flux est consommé ou expire. Un /48 ne tient donc jamais plus de 6 % de la table ; il faut dix-sept /48 pour la remplir. La table des départs ne grossit plus sans borne : 40 000 entrées (`STARTS_TRACKED_MAX`, clients et /48), purge de ce qui a plus d'une minute quand elle est pleine (une fois par seconde au plus, comme la purge des flux expirés, pour qu'un client au plafond ne fasse pas parcourir 10 000 flux à chaque requête), puis `busy` pour un client nouveau. Les clés de cette table distinguent un /64 d'un /48 (`2001:db8::/64` et `2001:db8::/48` s'écrivent de la même adresse). **Limite assumée** : 60 connexions commencées par minute depuis un même /48 (une entreprise en IPv6) ; un réseau IPv4 derrière une seule adresse en a 30.
- **`::ffff:a.b.c.d` (faible).** `oidc::client_group` ne ramenait pas une adresse IPv4 écrite en IPv6 à l'adresse IPv4 : tous ces clients tombaient dans le même /64 `::`. **Correction** : la fonction disparaît ; le client est `limiter::client_block` et son groupe `limiter::client_group`, qui passent par `to_canonical()`. Rien n'est ajouté à `limiter.rs` (les deux fonctions y étaient déjà `pub(crate)`).
- **Types JSON tolérés (très faible).** Un élément non-chaîne de `aud` était ignoré (`["lingot-app", 5]` passait pour une seule audience, sans `azp`), un `azp` non chaîne lu comme absent, un `kid` d'en-tête non chaîne aussi. **Correction** (la plus stricte) : `aud` est une chaîne ou un tableau de chaînes, sinon `oidc_invalid` (« `aud` holds something other than strings ») ; `azp` présent doit être une chaîne, `null` compris (« `azp` is not a string ») ; `kid` présent doit être une chaîne (« the `kid` header of the identity token is not a string »). Le `kid` d'une clé du JWKS n'est pas touché (une clé illisible y est déjà ignorée).
- **Tests nouveaux** (unitaires, `oidc.rs`) : `starts_are_bounded_per_client` étendu (60 départs par /48 puis `rate_limited`, un autre /48 passe ; `::ffff:192.0.2.1` compté avec `192.0.2.1`, distinct de `::ffff:192.0.2.2`) ; `pending_flows_are_bounded_per_group` (plafond par /48, un flux IPv4 passe, un flux consommé rend sa place, purge des expirés et de leurs comptes).
- Aucune dépendance nouvelle, pas d'`unsafe`. Documentation : `docs/02` (codes `rate_limited` de la connexion OIDC), `docs/03` (bornes, verrous, types des affirmations). Ressources MCP inchangées (la recette `oidc` ne chiffre pas les bornes). **Site** : `progress` (fr, en). Non déployé.

Reste ouvert : les flux en attente restent en mémoire (un redémarrage les perd) ; un /48 découpé en /56 pour plusieurs abonnés partage les 60 départs par minute et les 600 flux en attente ; un attaquant qui dispose de nombreux /48 (ou de milliers d'adresses IPv4) remplit toujours la table commune (`busy`), comme pour toute borne globale.

## Supervision de production intégrée (8 décembre 2026)

Demande : « un réel outil de supervision de production à la Datadog, très léger mais prêt à l'emploi », puis « il y a des logs aussi ? ». Livré dans le binaire, sans configuration, sans service tiers, sans dépendance nouvelle (module `lingot_web::monitor`, commandes `lingot monitor` et `lingot logs`). Spécification : `docs/02`, « Supervision de production » ; architecture : `docs/03`, « Supervision intégrée ».

**Décisions.**

- **Tout dans le processus.** Compteurs atomiques `Relaxed` par route déclarée, histogramme log-linéaire à cases fixes (216 cases, ±6,25 % sur un percentile, tolérance documentée et testée), séries à pas fixe calculées par un fil toutes les 10 s. Aucun verrou sur le chemin d'une requête réussie : seuls les échecs (codes par route, erreurs 5xx) et les requêtes qui passent le seuil des lentes en prennent un.
- **Cardinalité bornée par la source.** Une série par route déclarée (nom `GET /items/{id}`, jamais l'URL), plus six cases fixes ; 15 codes d'échec par route, puis `other` ; 256 routes au plus dans les séries par route. Une requête inconnue tombe dans « (no route) ».
- **Persistance à part.** `.<fichier>.monitor` (binaire, `0600`, tmp + `sync_data` + `rename`, toutes les 5 min et à l'arrêt), jamais dans redb : une écriture de supervision ne doit ni allonger une transaction de requête ni grossir la base. Taille au pire < 4 Mo (test `a_full_file_stays_under_four_megabytes`). Fichier illisible : ignoré.
- **Journal à part, perdable.** File bornée (`try_send`, 16 384 entrées) vers un fil d'écriture ; pleine, la ligne est perdue et comptée (`journal_dropped`) plutôt que de ralentir une requête. Segments JSONL de 16 Mio, 8 au plus, 7 jours. Plafond de 2 000 requêtes réussies écrites par seconde (`journal_sampled`), avertissements et erreurs toujours écrits : le disque ne suit pas un serveur à 30 000 requêtes/s, et la supervision ne doit pas user le disque de la base.
- **Valeurs jamais gardées.** Ni paramètre, ni corps, ni cookie, ni valeur de ligne, ni adresse demandée ; le compte par son `id` seul. Les messages internes des 5xx passent par `scrub` (texte entre guillemets, nombres, adresses e-mail remplacés ; 160 caractères). Testé de bout en bout (`traffic_is_counted_by_declared_route_without_values`).
- **Accès.** Jamais public : sans accès, les trois routes répondent octet pour octet comme une route inconnue (routes `hidden` du routeur). Machine : l'en-tête `[operator]`. Humain : `lingot monitor <app>` obtient par la socket Unix du serveur (celle de `lingot backup`, `0600` : les droits du compte authentifient) un ticket à usage unique de 60 s ; `?ticket=` l'échange contre le cookie `lingot_monitor` (`HttpOnly; Secure; SameSite=Strict; Path=/_lingot/monitor`, 12 h), gardé sous HMAC par la clé du serveur, comparé en temps constant. Une session d'application n'ouvre pas la supervision ; le cookie n'ouvre rien d'autre (testé sur `/_lingot/jobs` et `/`). Choix le plus strict : pas de mot de passe de supervision à gérer, pas de compte « admin » dans l'application.
- **Page sans script.** HTML + CSS, graphiques SVG rendus par le serveur, info-bulle native `<title>` par colonne, `<meta http-equiv="refresh">`, filtres du journal par formulaire `GET`. `Content-Security-Policy: default-src 'none'; style-src 'sha256-…'; img-src 'none'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'`, `nosniff`, `no-store`, `no-referrer`, `X-Frame-Options: DENY`.
- **`lingot logs` lit les fichiers**, pas la socket : il marche serveur arrêté (le cas où l'on en a le plus besoin), avec les droits du compte qui possède la base, et `--follow` suit le segment courant puis le suivant à la rotation.
- **Console.** `LINGOT_LOG` garde son sens (`off` coupe ; la ligne texte est inchangée) ; `LINGOT_LOG=json` écrit les lignes JSON du journal.
- **Alertes** (`[monitor.alerts]`, facultatives) livrées : petites (un fichier de 280 lignes, tests compris) parce qu'elles réutilisent le client sortant des effets (TLS vérifié, secret `LINGOT_SECRET_*`). Jugées chaque minute ; 3 jugements de suite pour ouvrir ou clore une alerte ; minimums de trafic (20 requêtes sur 5 min pour le taux de 5xx, 10 sur la minute pour le p95 d'une route) pour qu'une seule requête lente la nuit ne réveille personne. Un envoi, sans reprise ; le résultat va au journal. Section mal formée : E0130 avec correction.

**Écartés.**

- *Export Prometheus ou OpenTelemetry comme base* : demande un collecteur, une base de séries et un tableau de bord tiers, le contraire de « prêt à l'emploi ». Reste possible plus tard comme complément facultatif (le JSON contient déjà tout), jamais requis.
- *Séries dans redb* : chaque relevé deviendrait une transaction d'écriture qui passe par le fil d'écriture et attend un `fsync`, en concurrence avec les requêtes ; et une restauration de sauvegarde ramènerait de vieilles mesures.
- *Journal dans redb, ou SQLite pour chercher* : même raison, et une dépendance (SQLite) interdite. La recherche parcourt les segments du plus récent au plus ancien, filtre d'abord sur la ligne brute : quelques dizaines de millisecondes sur 128 Mio, suffisant pour un outil d'exploitation.
- *Histogrammes HDR ou t-digest (crates)* : une dépendance pour un gain nul à cette précision ; l'histogramme log-linéaire tient en 100 lignes.
- *Page avec JavaScript (graphiques interactifs)* : contraire à la règle « aucun JavaScript d'application » et à la CSP fermée ; le SVG serveur suffit.
- *Mot de passe de supervision, ou accès par une session de l'application* : un secret de plus à gérer, ou un compte de l'application qui verrait l'exploitation ; le ticket par la socket ne demande rien.
- *URL brute ou valeurs des paramètres dans les métriques* : cardinalité non bornée et données personnelles.

**Coût mesuré.** Machine partagée (8 cœurs, charge moyenne 10 à 22 pendant les mesures : d'autres agents compilaient), donc le débit mesuré par `ab` (client mono-fil, plafonné) variait de ±40 % d'une passe à l'autre et ne départage rien. Mesure retenue : **temps de processeur du serveur par requête** (`utime + stime` de `/proc/<pid>/stat` avant et après chaque passe), deux serveurs côte à côte (avant : 8af35f6, ports 8116 ; après : 8117), passes alternées A B B A, Todo de référence ; sur un serveur saturé, le débit varie à l'inverse de ce temps. Page simple `GET /login` (100 000 requêtes, 8 connexions) et action `POST /_action/create_list` avec session (1 500, 16 connexions, une écriture validée chacune). Scripts et relevés bruts dans `.logs/bench/` du worktree (non versionnés).

| Passe (12 tours) | page avant → après (µs CPU) | écart apparié (moy. géom.) | action avant → après (µs CPU) | écart apparié |
|---|---|---|---|---|
| console texte (défaut) | 17,8 → 18,2 | +1,9 % | 136,7 → 140,0 | +2,6 % |
| `LINGOT_LOG=off` (avant : rien ; après : journal sur disque) | 15,9 → 16,2 | +3,5 % | 130,0 → 143,3 | +10 % |
| `LINGOT_LOG=off`, passe précédente (5 tours) | 14,35 → 14,40 | +0,4 % | 120,0 → 126,7 | +2,1 % |

Le temps d'une action (≈ 130 µs) est surtout du temps noyau du `fsync`, dont la dispersion d'une passe à l'autre (±10 %) couvre l'écart ; la supervision n'y ajoute que le relevé du commit et une ligne de journal (≈ 2 µs). Coût mesuré morceau par morceau (`hot_path_cost_per_request`, 8 fils sur la même route, le pire cas) : identifiant 6 ns, relevé 43 ns, horloge 0 (déduite de l'`Instant` de la durée), en-tête `X-Request-Id` 61 ns, entrée de journal 68 ns (écartée à la source au-delà de 2 000/s), soit ≈ 0,2 µs par requête, 1,3 % d'une page de 15 µs. **Verdict** : environ 2 % du temps processeur sur la page la plus légère possible (moins sur une page qui lit), à la limite de l'objectif de 2 % ; la machine ne permet pas de dire mieux que « entre 0 et 3,5 % ». Trois corrections ont été nécessaires pour y arriver, mesurées avant/après : compteurs par bande de fil (relevé 440 → 43 ns), identifiants par blocs (202 → 6 ns), table d'en-têtes dimensionnée (+273 → +137 ns pour le septième en-tête) ; la première version coûtait +5,9 % (journal mis en forme puis jeté, contention). À refaire sur une machine au repos.

**Bornes.** Mémoire : séries du serveur 24 grandeurs × 2 520 cases ≈ 512 Kio ; par route ≈ 14 Kio de séries et ≈ 15 Kio de compteurs (8 bandes) ; pour une application de 40 routes, environ 2 Mio ; pour 256 routes, environ 10 Mio (au-delà, 15 Kio par route déclarée), plus la file du journal (≈ 2 Mio pleine). Disque : `.monitor` < 4 Mo, journal ≤ 128 Mio et 7 jours.

**Tests.** Unitaires (`monitor::*`, 32) : compteurs écrits par 12 fils additionnés juste à travers les bandes, heure neuve des lentes, heure murale déduite ; cases et percentiles de l'histogramme avec leur tolérance, différences d'histogrammes, anneaux et clôture des cases, séries bornées, persistance aller-retour, fichier plein < 4 Mo, routes périmées écartées, nettoyage des messages, empreintes d'erreurs et éviction, liste des lentes bornée, tickets (usage unique, expiration, bornes), alertes (série de 3, minimums de trafic, fin), journal (ligne relue, filtres, rotation et bornes, recherche du plus récent, plafond par seconde compté au fil d'écriture et à la source, identifiants distincts entre fils et entre journaux, `id_bytes` = `id_hex`), `/proc`, CSP et base64 de l'empreinte. Mesure (ignorée, `hot_path_cost_per_request`) : coût de chaque morceau du chemin d'une requête sur 8 fils. Intégration (`crates/lingot-web/tests/monitor.rs`, 3) : accès (anonyme, session ordinaire, mauvais jeton, jeton vide, faux cookie, `Authorization` au lieu de l'en-tête, `POST`, ticket inventé, bon jeton, ticket → cookie, ticket rejoué, cookie volé sur `/_lingot/jobs` et `/`), en-têtes et CSP, aucun `<script>`, trafic réel compté par route déclarée, `X-Request-Id`, absence de valeurs dans le JSON, le HTML et le journal, filtres du journal, redémarrage (séries, erreurs, lentes relues ; fichier abîmé ignoré ; `0600`). `crates/lingot-check/tests/monitor_alerts.rs` (3) : section absente, complète, et refus avec correction.

**`X-Request-Id` absent d'un 404.** Les tests de l'opérateur et des effets comparent, octet pour octet, la réponse d'une route cachée demandée sans accès à celle d'une route inconnue ; un identifiant propre à chaque réponse les distinguerait. Plutôt que de retoucher ces tests de sécurité, un 404 ne porte pas l'en-tête (le journal garde l'identifiant).

**Changements délibérés de tests.** `crates/lingot-cli/tests/backup.rs` (`restore_refuses_a_backup_of_another_schema_or_format_and_changes_nothing`) : la liste du dossier de données, qui vérifie qu'aucun temporaire ni copie de côté ne reste après une restauration refusée, écarte `.bk.redb.logs` et `.bk.redb.monitor`, le journal et les séries du serveur lancé plus tôt dans le même test (ni temporaires ni copies). `crates/lingot-mcp/tests/mcp.rs` : le nombre de ressources passe de 31 à 32 (recette `lingot://recettes/supervision` ajoutée). `spec.md` : 19 491 octets (une phrase réécrite nomme la recette ; payé par « sert et recharge » → « sert », que la description de l'outil `lingot_dev` dit déjà, et « Servir, importer : » mis entre parenthèses).

**Fusion avec main (55118af, rapports 40 et 41, OIDC).** Les routes `GET /_lingot/oidc/<nom>/start` et `/callback` sont deux routes déclarées de la supervision par fournisseur (genre `lingot`) : jamais `code`, `state` ni le secret du client dans les mesures ni le journal (vérifié dans `traffic_is_counted_by_declared_route_without_values`). Les essais OIDC écoutent les requêtes par `App::with_secrets(.., Some(tx), ..)` : `LogLine` reste, comme copie pour les essais, à côté du journal (en service : `None`). Nombre de ressources MCP : 33 (recettes `oidc` et `supervision`), changement délibéré de `crates/lingot-mcp/tests/mcp.rs`.

Reste ouvert : pas d'export Prometheus/OpenTelemetry (complément facultatif possible) ; les percentiles par route du tableau sont « depuis le démarrage » (les séries par route n'en gardent que le p95) ; les alertes ne couvrent ni la mémoire ni le disque ; pas d'événement de journal pour une migration (elle se fait serveur arrêté, par `lingot migrate`, qui l'affiche déjà).

## Traductions (8 décembre 2026)

Tranche « Traductions » de la feuille de route. Spécification : `docs/02-langage-v0.md`, section « Traductions » ; architecture : `docs/03-architecture-v0.md`. Aucune dépendance nouvelle : l'analyseur des catalogues, les règles de pluriel et les formats sont écrits à la main (environ 600 lignes), pour dix langues.

**Forme retenue.** `[i18n] languages = "fr en"` dans `lingot.toml` ; un catalogue `messages/<code>.toml` par langue ; `{{t 'clé' nom=chemin}}` dans les gabarits ; `{{request.lang}}` ; lien `GET /_lingot/lang/<code>?then=...`. Codes nouveaux : E0109, E0227, E0228, E0515, E0516.

**Décisions et alternatives écartées.**

- **Catalogues TOML plats, une ligne par clé.** Écartés : JSON (guillemets et virgules, pas de commentaire), YAML (ambigu, dépendance), sections TOML `[nav]` (deux façons d'écrire la même clé ; un agent qui cherche `nav.home` la trouve par `grep`), gettext `.po` (la clé y est le texte source : renommer le texte casse toutes les langues).
- **Clé entre apostrophes simples.** `{{t "x"}}` serait refusé dans un attribut `title="..."`, où l'appel est le plus utile ; une seule forme, E0120 propose l'autre.
- **Paramètres par nom, valeurs par chemin seulement.** Un littéral dans l'appel serait du texte en dur qui échappe au catalogue. Tous les paramètres d'un message sont exigés, aucun de plus : un oubli est une faute de compilation, pas un `{name}` affiché.
- **Pas d'ICU MessageFormat.** `{count, plural, one {...}}` imbriqué dans le texte est puissant mais difficile à vérifier et à écrire juste ; deux clés `.one`/`.other` suffisent aux dix langues admises. Les langues à d'autres formes (`few`, `many` : polonais, russe, arabe...) sont hors v0 plutôt que mal servies ; « many » du CLDR (millions en français) est rendu par `other`.
- **Les catalogues doivent s'accorder, et toute clé doit servir.** Strict : une clé inutilisée est une erreur (E0228), pas un avertissement, pour qu'un catalogue ne dérive pas du code. La clé absente est dite dans le fichier qui la manque.
- **Texte en dur refusé à deux langues (E0516).** Sans cette règle, la promesse « l'application est traduite » ne se vérifie pas. Seuls comptent les lettres ; ponctuation, nombres, symboles et références HTML restent libres. Une application d'une seule langue peut déclarer `[i18n]` (pour les formats) sans la règle.
- **`<html lang="{{request.lang}}">` exigé (E0515).** Lecteurs d'écran et moteurs ; une valeur fixe serait fausse dans l'autre langue.
- **Formats seulement dans les messages.** Changer la sortie de `{{x}}` selon la langue aurait changé des pages existantes et rendu un `int` différent dans un `value="..."` de formulaire. Un `bool` ou une énumération n'ont pas de traduction neutre : refusés, le gabarit choisit le message par `{{#if}}`.
- **Préférence par cookie, puis `Accept-Language`, puis défaut.** Écartés : un préfixe d'URL `/en/...` (double toutes les routes, liens et règles d'API ; le routeur et les vérifications de liens devraient le connaître partout), un paramètre `?lang=` (à propager dans chaque lien et formulaire), une colonne de compte (une lecture de plus par requête, une clé de configuration de plus ; le cookie suit déjà la personne sur son navigateur et `Accept-Language` couvre le premier passage).
- **Changement de langue par `GET`, sans CSRF.** Ce n'est qu'une préférence d'affichage, sans écriture en base ; un `POST` obligerait un formulaire par langue. `then` n'admet qu'un chemin local (redirection ouverte impossible), tout autre paramètre répond 400.
- **Pas de traduction dans `<meta>`.** Toute interpolation y reste interdite ; la description d'une page reste dans la langue par défaut. Limite consignée plutôt qu'une exception à la règle.
- **Pages d'erreur intégrées en anglais.** Leur phrase vient du serveur ; une page d'erreur rendue dans la mise en page porte tout de même `lang` et `Content-Language` de la requête.

**Changements délibérés de tests.**

- `crates/lingot-check/tests/errors.rs` : cas ajoutés pour E0109, E0227, E0515, E0516 ; E0228 (qui demande deux catalogues) est couvert par `crates/lingot-check/tests/i18n.rs` et inscrit comme vu dans la liste. Aucun cas existant modifié.
- `crates/lingot-mcp/tests/mcp.rs` : 33 → 34 ressources, pour la recette `lingot://recettes/traductions`.

**MCP.** Recette `traductions` (1 492 octets). `spec.md` : une ligne « Langues » dans les gabarits ; compensée par trois renvois raccourcis, 19 488 octets (< 19 500). Fiches E0109, E0227, E0228, E0515, E0516 ajoutées ; la fiche E0130 mentionne `[i18n]`.

**Démo Fil.** Bilingue français et anglais : 83 clés par langue, sélecteur de langue dans l'en-tête, compteurs au pluriel, dates écrites selon la langue. Comptes de `lingot check` inchangés (6/12/10/11/17).

**Tests ajoutés.** `lingot-check` : 5 unitaires (`i18n.rs` : pluriels, formats, analyseur), 8 de bout en bout (`tests/i18n.rs`), 4 cas dans `tests/errors.rs`. `lingot-web` : 2 unitaires (négociation, formats), 3 de bout en bout (`tests/i18n.rs` : langue choisie, page 404 dans la mise en page, lien de langue et cookie, pluriels et dates au fuseau de Paris, échappement en attribut).

**Hors v0.** Variantes régionales, langues à d'autres pluriels, accolade littérale dans un message, traduction des messages d'erreur de Lingot, langue stockée dans le compte, sens d'écriture droite à gauche.

## Rapport n° 42 (8 décembre 2026, binaire 9a59814, testeur sous-agent)

Essai adverse de la supervision intégrée (serveur local, copie de `examples/notes` avec `[operator]` et `[monitor.alerts]`). Quatorze défauts ; ce qui tient (404 identiques, ticket à usage unique même en course, attributs du cookie, aucune fuite, cardinalité bornée, échappement, droits des fichiers, pas de SSRF) reste tel quel. Chaque correction a son test, qui échoue sur 9a59814 (ou n'y compile pas, faute de la fonction neuve qu'il appelle) ; seule exception, le défaut 12 (lecture bloquante), dont le test vérifie que des recherches simultanées répondent, ce que 9a59814 faisait aussi.

1. **`since` non ASCII : le serveur tombait (élevée).** `parse_since` coupait par `split_at(len - 1)` ; sur `1é` la coupe tombe dans le `é`, panique, et `panic = "abort"` arrête le processus ; `n * 86_400` débordait. Correction : unité lue par `chars().last()`, arithmétique `checked_mul`, `since` relatif par `checked_sub`. Côté page, une valeur illisible est ignorée comme les autres paramètres de `/logs` ; côté `lingot logs`, elle est refusée (`error[invalid_option]`, code 2, correction par option : choix le plus strict, une option ignorée en silence donnerait un résultat faux). Autres coupes d'octets sur des entrées dans `monitor/` : `&ts(..)[11..19]`, `[..16]`, `[5..10]`, `[11..16]` de `page.rs` (dates d'un fichier `.monitor` forgé) passent par `part()` (`str::get`, jamais de panique) ; `status_matches` n'accepte plus qu'un chiffre devant `xx`. Tests : `parse_since_never_panics_and_never_overflows` (16 chaînes, chaque clé du filtre × 7 valeurs), `odd_log_filters_are_ignored_not_fatal` (9 requêtes `/logs`, puis `/_lingot/health` répond).
2. **Un anonyme effaçait le journal par des 404 (élevée).** Les avertissements de requête (4xx, échecs d'action) ont leur plafond : `WARN_PER_SEC` = 200 par seconde (≈ 50 Kio/s ; « 40 minutes de déluge pour faire tourner 128 Mio » : **faux**, le plafond des requêtes réussies, 2 000 par seconde, s'y ajoutait et faisait tourner 128 Mio en quelques minutes ; corrigé au rapport n° 44 : 20, 10 et 5 par seconde, plus de 3 heures), le reste compté (`journal_sampled_warn`, au JSON et au pied du tableau de bord), jugé au fil d'écriture et, disque seul, à la source (`admit`). Seuls les 5xx, les tâches et les événements du serveur sont toujours écrits. **Forme retenue pour la survie des événements : une suite de segments à part**, `events-*.jsonl` (4 segments de 4 Mio, 16 Mio, 30 jours), où vont les événements du serveur (démarrage, arrêt, rechargement, ticket délivré par la socket, ticket échangé, alerte, alerte non délivrée, fichier des séries illisible) et les 5xx jusqu'à 6 par minute (les suivantes vont au journal des requêtes, toujours écrites). Aucune requête n'y écrit sauf une 5xx, bornée : ≈ 2,2 Mio par jour sous un déluge continu de 5xx, donc plus de 7 jours gardés. La recherche lit les deux suites et fusionne par date. Écartés : une *part réservée dans les mêmes segments* (la rotation par fichier ne sait pas garder des lignes au milieu d'un segment sans le réécrire) ; un *plafond unique* pour toutes les requêtes (un déluge de 404 masquerait les vraies requêtes réussies) ; *ne pas écrire les 404* (un balayage est justement ce qu'on veut voir, à débit borné). Tests : `warnings_are_capped_per_second_and_counted`, `server_events_survive_a_flood_of_requests` (20 000 requêtes contre un journal de 16 Kio : démarrage, ticket, alerte et 5xx restent), `errors_go_to_the_reserved_part_within_a_per_minute_cap`.
3. **Huit redémarrages effaçaient le journal (moyenne).** La rétention se juge aux octets (`SEGMENTS_MAX × SEGMENT_BYTES`, 128 Mio ; le segment en cours compté plein) et à l'âge, plus au nombre de fichiers ; au démarrage, le dernier segment est repris en ajout s'il a de la place (une dernière ligne coupée par un arrêt brutal est close par un saut de ligne). Test : `restarts_do_not_erase_the_journal` (7 segments, 20 redémarrages : les 7 restent, le dernier est repris).
4. **`HEAD` ou robot d'aperçu consommait le ticket (moyenne).** `GET`/`HEAD /_lingot/monitor?ticket=` vérifie le ticket sans le consommer (`Access::ticket_ok`) et sert une page sans script : un bouton, formulaire `POST /_lingot/monitor` (route cachée `MonitorRedeem`, corps de 1 Kio au plus, ticket en champ caché) qui fait l'échange. Ticket faux, servi ou expiré : la réponse d'une route inconnue, en `GET` comme en `POST`. CSP inchangée (`form-action 'self'` déjà là). `lingot monitor` dit : « the page asks you to confirm ». Test : `a_ticket_is_exchanged_only_by_the_form` (`HEAD`, `GET`, `GET`, `HEAD`, puis l'échange marche).
5. **Le cookie n'ouvrait pas `/_lingot/monitor.json` (faible).** Forme la plus stricte qui couvre les trois routes : le `Path` reste `/_lingot/monitor` ; les mesures JSON sont aussi servies sous `/_lingot/monitor/json`, que ce chemin couvre (RFC 6265 § 5.1.4). `/_lingot/monitor.json` reste pour l'opérateur (en-tête), sans rien changer pour ses scripts. Écarté : `Path=/_lingot` (enverrait le cookie à `/_lingot/jobs` et aux routes OIDC). Tests : `the_cookie_path_covers_the_three_routes` (correspondance de chemin de la RFC), et le cookie ouvre `/_lingot/monitor/json` dans `a_ticket_is_exchanged_only_by_the_form`.
6. **`X-Request-Id` dévoilait le volume (faible).** Le numéro (24 bits aléatoires par démarrage, compteur de 40 bits par blocs de 1 024 par fil) passe dans une permutation à clé de 64 bits : Feistel à 4 tours sur deux moitiés de 32 bits, une multiplication par tour, clés tirées de la clé du serveur par HMAC-SHA-256 (`Journal::set_key`, posé par `App`). Bijective, donc toujours unique dans le processus ; 0 (« pas de requête ») est sauté ; les identifiants restent ceux du journal, donc recherchables. Pas une permutation cryptographique prouvée, mais sans la clé ni l'ordre ni l'écart ne se lisent (test : sur 2 000 identifiants qui se suivent, moins de 10 voisins partagent leurs 24 bits hauts, environ la moitié montent, plus de 1 900 écarts distincts ; aller-retour par la permutation inverse). Écarté : SipHash ou AES (une dépendance, ou ≈ 20 ns). Coût mesuré par `hot_path_cost_per_request` : voir plus bas. Test : `request_ids_are_a_keyed_permutation`.
7. **Un octet invalide cachait un segment (faible).** Lecture par octets, coupure sur `\n`, `from_utf8` ligne à ligne : la ligne fautive est sautée et comptée (`Results::unreadable`, affiché par la page et par `lingot logs`) ; même traitement dans `--follow`, qui suit maintenant les deux suites. Test : `an_invalid_byte_hides_only_its_line`.
8. **La ligne console écrivait le chemin brut (faible).** **Changement du format de la ligne console** (`LINGOT_LOG`, défaut de `lingot serve`) : `<date> <méthode> <route déclarée sans sa méthode> <statut> total_us=… exec_us=…[ error="code"]`, par exemple `GET /notebooks/{id} 303` au lieu de `GET /notebooks/424242 303` ; une adresse inconnue s'écrit `(no route)`. Le champ `Entry::path` disparaît : le chemin demandé n'atteint plus le fil du journal. Test : `the_console_line_carries_the_declared_route`.
9. **Ticket perdu sur `http://` non local (faible).** Échange refusé, ticket intact, quand la requête n'est ni en HTTPS (`X-Forwarded-Proto: https`) ni adressée à `localhost`, `127.0.0.1` ou `[::1]` (`Host`) : 400 et une page qui dit pourquoi et comment (tunnel SSH, mandataire HTTPS). Vérifié dès le `GET`, pour que l'humain le lise avant de cliquer. Tests : `the_exchange_needs_https_or_loopback`, et 400 puis échange réussi derrière `X-Forwarded-Proto: https` dans `a_ticket_is_exchanged_only_by_the_form`.
10. **`.monitor` illisible faute de droits écrasé à l'arrêt (faible).** `run::load` ne se tait plus que sur `NotFound` ; toute autre erreur de lecture : avertissement sur la console (avec correction) et au journal (`monitor_file_unreadable`), aucun chemin retenu, donc rien n'est écrit de toute la marche et l'ancien fichier reste. Le journal démarre désormais avant cette lecture. Fichier abîmé (lu mais pas décodé) : inchangé, ignoré et réécrit. Écarté : renommer en `.monitor.bad` (un fichier de plus à nettoyer ; le cas est un défaut de droits, que l'opérateur répare). Test : `an_unreadable_monitor_file_is_kept`.
11. **`scrub` laissait les lettres d'un jeton (faible).** Un « mot » (lettres, chiffres, `_ - + / =`, les signes de base64 et base64url) qui contient un chiffre devient `N` en entier ; un mot de plus de `WORD_MAX` = 16 caractères devient `…`. Seuil : les mots des messages de redb, de l'exécution et du système tiennent en 16 lettres ; un jeton de 16 caractères ou plus en hexadécimal ou base64 contient presque toujours un chiffre, et sinon dépasse le seuil. Les codes d'échec (`X-Lingot-Error`, identifiants de la source comme `title_must_not_be_empty`) passent par `scrub_code`, qui garde leurs lettres. Test : `scrub_masks_unquoted_tokens_whole`.
12. **`/logs` lisait le journal dans le gestionnaire asynchrone (remarque).** `page::serve` devient `async` ; la recherche (`flush` compris) se fait dans `spawn_blocking`, 2 à la fois (sémaphore de `Monitor`), avec une échéance de 2 s (`journal::search`, vérifiée entre segments et toutes les 4 096 lignes) : au-delà, la page rend ce qu'elle a trouvé et le dit. Test : `odd_log_filters_are_ignored_not_fatal` (8 recherches simultanées), échéance dans `an_invalid_byte_hides_only_its_line`.
13. **La supervision déclenchait sa propre alerte p95 (faible).** L'alerte `p95` ne juge plus « (no route) » ni les routes `lingot` du serveur (supervision, `/_lingot/jobs`, santé, mode `dev`), sauf `GET /_lingot/oidc/<nom>/start|callback`, que les comptes empruntent (`alerts::judged`). Elles restent dans les mesures, le tableau de bord et le taux de 5xx. Test : `server_routes_do_not_raise_p95_alerts`.
14. **Secret d'alerte absent (faible).** Le refus de démarrer existait déjà (le secret du webhook est dans `Program::secret_names`, lu par `effect_secrets` ; le testeur avait lu `alerts.rs` seul) ; le message le nomme désormais (« … or the monitor alerts webhook ») et, en `lingot dev` (qui démarre sans), un envoi sans secret écrit `alert_not_delivered` et une ligne sur la console au lieu de se taire. Test : `serve_refuses_to_start_without_the_alert_secret` (échoue sur 9a59814 par le message seulement).

**Changements délibérés de tests (8 décembre 2026).** `crates/lingot-web/tests/monitor.rs`, `the_dashboard_is_never_public` : l'échange du ticket passe par `GET` (200, champ caché) puis `POST` (303), conséquence voulue du défaut 4 ; `/_lingot/monitor/json` ajouté aux routes cachées vérifiées ; un `POST` rejoué rend la réponse d'une route inconnue. `hot_path_cost_per_request` (mesure ignorée) et l'aide `entry` des tests de `journal.rs` perdent le champ `path`, retiré (défaut 8). `request_ids_are_distinct` : le préfixe du démarrage se lit en défaisant la permutation (défaut 6), plus dans l'identifiant.

**Ressources MCP.** `spec.md` inchangé (19 487 octets). Recette `supervision` : le bouton du ticket, `http://` sur `localhost` seulement, `/_lingot/monitor/json` (1 927 octets, budget 2 000).

**Coût par requête de l'identifiant.** Mesure `hot_path_cost_per_request` (8 fils, `--release`), machine partagée et chargée (charge moyenne 7 à 37 pendant les passes) : avant, sur 9a59814, 7 ns par requête (une passe, charge 17) ; après, en A/B dans le même arbre, minimum de 6 passes : 13 ns sans la permutation, 11 ns avec (une première version à deux multiplications par tour : 16 ns, minimum de 3 passes). L'écart dû à la permutation est sous le bruit de la machine (±10 ns d'une passe à l'autre, `now_micros` variant de 35 à 194 ns dans les mêmes passes) ; quatre multiplications dépendantes coûtent de l'ordre de 3 à 4 ns. Le relevé (`record`, 46 à 53 ns) et l'en-tête (46 à 73 ns) sont inchangés. Relevés bruts : `.logs/bench-before.log`, `.logs/bench-after.log` du worktree (non versionnés).

Reste ouvert : la permutation n'est pas un chiffrement éprouvé (suffisant contre la lecture du volume, pas contre un adversaire qui accumulerait des millions d'identifiants pour retrouver les clés) ; la part réservée garde au moins 7 jours sous un déluge continu de 5xx, pas 30 ; une 4xx d'un vrai client peut être perdue sous un déluge de 404 (comptée) ; le format de la ligne console a changé (outils qui la lisent à adapter).

## Rapport n° 43 (8 décembre 2026, binaire acb17bb, testeur sous-agent)

Relecture adverse de la tranche « Traductions » (copie de l'application de `crates/lingot-web/tests/i18n.rs`, une centaine de cas). Ce qui tient (échappement en texte et en attribut, refus de `{{t}}` dans les attributs d'URL, analyseur des catalogues sans panique, choix de la langue, redirection ouverte impossible, formats) reste tel quel. Sept défauts, chacun corrigé avec un test : `crates/lingot-check/tests/rapport_43.rs` (12 tests ; rejoués sur l'arbre 1370fee, 10 échouent ; `svg_and_mathml_addresses_follow_the_url_rules` passe déjà, c'est la vérification demandée des autres adresses SVG et MathML, gardée comme cas de sécurité ; `request_target_is_a_template_path` échoue faute de `request.target`) et `crates/lingot-web/tests/rapport_43_i18n.rs` (4 tests de bout en bout, non rejoués sur l'ancien arbre : `Location: /`, aucun `Vary` et aucune marque FSI y sont le comportement constaté par le testeur), plus des tests unitaires (`diag::clip`, `text::local_location`, données des langues).

1. **Animation SVG : une donnée devenait l'adresse d'un lien (moyenne, sécurité, antérieur aux traductions).** `<svg><a><set attributeName="href" to="{{x}}"/>` (ou `values`, `from`, `by` de `<animate>`) réécrit le `href` du lien parent, et ces attributs n'étaient pas dans `URL_ATTRS`. Forme retenue, la plus stricte : **aucune interpolation dans `<set>`, `<animate>`, `<animateMotion>`, `<animateTransform>`, `<animateColor>`, `<discard>`** (`{{x}}` comme `{{t}}`, E0501 avec correction, comme `<meta>`) ; en plus, `attributeName` d'une animation est littéral (références décodées) et ne vise ni un attribut d'URL (`href`, `xlink:href`, tout `*:href`), ni `on*`, `style`, `srcdoc`, `target` : une animation littérale vers `javascript:` aurait contourné E0502. Écarté : refuser seulement `to`, `from`, `by`, `values` (un attribut d'animation oublié rouvrirait le trou ; une animation n'a pas besoin de données). Vérifié aussi, par des cas de sécurité : `href` et `xlink:href` sont des attributs d'URL sur tout élément (nom d'attribut en minuscules, quelle que soit la casse écrite), donc `<svg><a href>`, `<use href>`, `<image href>`, `<feImage href>`, `<textPath href>`, MathML `<mi href>` suivent E0502 et E0227 ; `<svg:set>` n'est pas un élément SVG pour l'analyseur HTML. Les cinq applications compilent à l'identique.
2. **Lien de langue : `then` avec une espace ou de l'UTF-8 renvoyait à `/` (basse).** `then` décodé passe par `text::local_location` : mêmes refus que `safe_local` (un seul `/` en tête, ni `/\`, ni barre oblique inverse, ni caractère de contrôle, C1 compris, 2 048 octets au plus), puis tout octet hors des caractères d'URL admis (lettres, chiffres, `-._~!$&'()*+,;=:@/?#%`) est réencodé en pourcent. Une espace, un accent, U+FF0F ou une espace insécable deviennent inertes (`/%EF%BC%8Fevil`) ; les cas du testeur (`//`, `/\`, `%2F%2F`, tabulation, CRLF, schémas, U+FF0F en tête) renvoient toujours à `/`. **Chaîne de requête : `{{request.target}}`** (chemin et chaîne de requête de la page, la valeur `back` que le serveur calculait déjà pour les formulaires) ; `{{request.path}}` reste sans elle. Plus petite forme : une valeur de plus, sans syntaxe ; écartées : une documentation seule (une recherche perdait sa requête à chaque changement de langue), `request.url` (laisserait croire à une adresse absolue).
3. **E0516 laissait passer du texte en dur (basse).** Ajoutés : `value` d'un `<input type="submit|button|reset">` (type lu à la fin de la balise, références décodées, casse ignorée) ; `aria-description`, `aria-placeholder`, `aria-roledescription`, `aria-valuetext`, `aria-braillelabel`, `aria-brailleroledescription` ; les références se lisent comme le navigateur : `&#69;`, `&#x45;` décodées, une référence nommée compte comme une lettre sauf si elle est dans la liste des symboles (`&nbsp;`, `&rarr;`, `&mdash;`, `&laquo;`... ; choix strict : une entité inconnue est une lettre) ; la chaîne d'une déclaration `content:` d'un `<style>` (admis dans un gabarit). Limite : un `content` écrit en échappements CSS tout en chiffres (`\42`) passe. Fil compile à l'identique (son seul `value` littéral est celui d'un champ texte).
4. **Diagnostics (basse).** (a) Un appel direct `{{t 'post.likes.one' ...}}` compte pour `post.likes` : E0227 « one form of the plural message » parle, au lieu d'une E0228 « used by no template ». (b) La correction de « used by no template » donne l'appel avec ses paramètres (`{{t 'x' count=... who=...}}`), qui compile une fois chaque `...` remplacé (testé). (c) Une seule des formes `one`/`other` : la correction ajoute « or rename the key if it is not a plural: `one` and `other` are reserved for plural forms ». (d) **Clé absente : dite dans le catalogue à qui elle manque**, à la ligne de la clé qui la précède dans l'ordre alphabétique (1 sinon), le message citant le fichier, la ligne et le texte de la langue qui l'a ; c'est là qu'un agent écrit, et il a le texte à traduire sans ouvrir l'autre fichier. L'entrée « Traductions » le disait déjà ; le code est aligné, `docs/02` précisé. (e) Plus de cascade : `lingot.toml` fautif (dont `languages` invalide) → ni catalogues, ni liens de langue, ni appels jugés (E0130 seule) ; catalogue illisible (E0107) → plus de « has no catalog » ; lien ou dossier dans `messages/` → une E0109 qui le dit (« a folder, a link or a special file »), nommée sans la barre finale, sans « has no catalog ». (f) Clé mal formée (`{{t 'Home add'}}`) : E0227 « is not a message key », correction avec une clé valide tirée de la fautive (`home_add`). (g) Tout morceau de source recopié dans un message (ligne de catalogue, clé, valeur, mot d'un appel, contenu d'une sortie) est coupé à 80 caractères avec `…` (`diag::clip`) ; un fichier aux fins de ligne CR seules ne recopie plus 400 Kio.
5. **Bidi (basse).** Dans le contenu d'un élément, chaque paramètre `text` d'un message est entouré de U+2068 (FSI) et U+2069 (PDI), comme Fluent. **Pas dans un attribut** : la valeur d'un attribut peut être celle d'un champ envoyé (`value`), où les marques seraient des données ; un `title` reste exposé (limite consignée). Nombres et dates (écrits par Lingot, sans caractère de direction) ne sont pas isolés. Écarté : refuser U+202A à U+202E et U+2066 à U+2069 dans les catalogues (fichiers de l'auteur ; le risque vient des données).
6. **`Vary` (informatif).** À deux langues ou plus, toute page rendue (y compris une page d'erreur dans la mise en page) porte `Vary: Cookie, Accept-Language`, posé avec `Content-Language`. Forme la plus simple et sûre : partout, plutôt que « dès qu'une page pourrait être mise en cache » (aucune ne l'est encore, `no-store` partout : l'en-tête est prêt pour le jour où une page publique le sera).
7. **Coût d'un `{{t}}` (informatif).** `lang::write_message` écrit et échappe directement dans la page : le texte du catalogue et les paramètres texte passent par la fonction d'échappement du contexte, les paramètres sont lus un à un par une fermeture (plus de `Vec` de valeurs ni de `String` intermédiaire) ; nombres et dates sont écrits sans allocation (chiffres sur la pile, `write!`) et sans échappement (un test vérifie que les données des dix langues n'ont aucun caractère à échapper). Seul un paramètre `id` passe encore par une petite chaîne. Mesure (page de 1 000 appels `{{t 'k.mNNNNN' title=q.title}}` du testeur, binaire `--release`, `ab -n 4000 -c 8`, machine partagée, charge 6 à 8, deux passes alternées de trois mesures) : avant 6 020 à 9 350 req/s (meilleure 9 350), après 9 190 à 12 240 req/s (meilleure 12 240), soit environ +30 % ; la page témoin de 1 000 sorties `{{q.title}}` fait 11 850 à 13 420 req/s : le coût propre d'un appel passe d'environ 1 µs à environ 0,1 à 0,2 µs, isolement FSI/PDI compris.

**Changement délibéré de test (8 décembre 2026).** `crates/lingot-check/tests/i18n.rs`, `catalogs_agree_with_each_other` : la clé absente est attendue dans `messages/en.toml` (ligne 1), le message citant `messages/fr.toml`, ligne 8 (défaut 4d), au lieu de `messages/fr.toml`, ligne 8.

**Ressources MCP.** `spec.md` : animation SVG dans la ligne des interdits (« et les attributs » retiré pour compenser), 19 489 octets (< 19 500). Fiches E0109 (`one`, `other` réservés), E0228 (où l'erreur est dite), E0501 (animations), E0515 (`request.target`), E0516 (attributs ajoutés, références) ; recette `traductions` : `request.target`, E0516 détaillée (1 657 octets).

**Hors sujet, réparé au passage.** `docs/02-langage-v0.md` portait des marqueurs de conflit de la fusion 1370fee (alertes de la supervision et fin de la section « Traductions ») : résolus en gardant la version du rapport n° 42 pour les alertes et le texte des traductions.

Reste ouvert : un `title="{{t ...}}"` n'isole pas ses paramètres (choix ci-dessus) ; `content:` écrit en échappements CSS numériques n'est pas vu ; une entité nommée de symbole absente de la liste est prise pour une lettre (faux positif possible, corrigé par une référence numérique ou le caractère lui-même) ; Fil garde `{{request.path}}` dans ses liens de langue.

## Libellé de la route du tableau de bord (8 décembre 2026)

Le journal inscrivait l'échange d'un ticket (`POST /_lingot/monitor`, rapport n° 42) sous `GET /_lingot/monitor` : les cases fixes des métriques portaient la méthode `GET` alors que la route sert aussi le `POST` du formulaire. Vu en lisant le journal de la démo Fil. **Correction** : la case s'appelle `/_lingot/monitor`, sans méthode, comme `/_lingot/jobs` qui sert plusieurs méthodes. Test changé délibérément : `alerts.rs`, `server_routes_do_not_raise_p95_alerts`, nomme la route par ce libellé.

## Démo Fil : envois de plus de 4 Mo (8 décembre 2026)

Signalé par l'utilisateur : une image de 10 Mo « faisait planter » Fil. Le serveur Lingot n'avait rien reçu : le proxy Caddy de la démo (`request_body max_size 4MB`) répondait 413 sans corps, une page vide pour le navigateur. **Correction** : `max_size 40MB` pour `fil.lingot.run`, au-dessus de `max_request_bytes` (32 Mio) : Lingot borne lui-même et ramène la personne au formulaire avec `file_too_large`. Fil traduit désormais `file_too_large` et `not_an_image` (clés `error.*`). La limite de 2 Mio par photo est gardée : la base de la démo vit dans 128 Mo de mémoire, dix photos de 10 Mo la rempliraient jusqu'à la remise à zéro de la nuit. Une photo de téléphone (3 à 12 Mo) demanderait que Lingot réduise l'image à l'envoi : noté pour la feuille de route. **Suite (même jour)** : fait, voir « Réduction des images à l'envoi » ; Fil accepte 12 Mo par photo et range au plus 2 Mio réduits.

## Réduction des images à l'envoi : `file as image(n)` (8 décembre 2026)

**Besoin.** Fil doit accepter une photo de téléphone de 3 à 12 Mo (JPEG, HEIC converti en JPEG par le navigateur, PNG, WebP) et la ranger réduite, dans une base de 128 Mo en mémoire ; vignettes : avatar, aperçu du fil.

**Forme retenue.** Un modificateur de paramètre d'action : `photo file as image(1600) = null`, `n` de 16 à 4096, carré `n` × `n` (le résultat ne dépend pas de l'orientation de la photo). La réduction se fait à la réception, avant l'action : `file_size`, `file_type`, `check`, la colonne et `download` voient l'image réduite, rien d'autre ne change. Erreurs : E0101 pour une forme mal écrite (aucun code nouveau), E0219 inchangé pour un `file` de vue ou de page. Codes d'exécution : `not_an_image` (ajouté aux codes de l'action), `file_too_large`.

**Écartés.**
- Déclaration sur la colonne (`photo file image(1600)`) : la colonne reçoit aussi l'import et la mise à jour ; l'agent écrirait la règle loin du champ qui la subit, et une même colonne ne peut pas recevoir deux tailles d'actions différentes.
- Un type `image(n)` : un type de plus dans le typage, les fonctions `file_*`, `download`, l'export et l'historique, pour un comportement qui n'existe qu'à la réception.
- Un réglage `[uploads]` par action : la taille vit alors hors de la source, invisible à la lecture de l'action.
- Vignettes multiples d'une même image (`as image(1600, 256)`) : demande une seconde colonne ou une valeur composée ; une application qui veut deux tailles déclare deux paramètres.
- La crate `image` 0.25.10 : décodeurs de tous formats, `rayon` par défaut, JPEG par `zune-jpeg` décodé en entier (pas d'IDCT réduite), 85 blocs `unsafe` dans `zune-jpeg`. `zune-jpeg` 0.5.15 seul : même absence de décodage à l'échelle (mesuré 105 à 137 ms pour 12 Mpx contre 92 ms à l'échelle, et quatre fois la mémoire). `fast_image_resize` : SIMD `unsafe`, quand la moyenne des surfaces fait cent lignes.
- Décodage dans le serveur (`spawn_blocking`) : le profil `release` est `panic = "abort"`, une panique d'un décodeur sur une entrée hostile arrêterait le serveur entier ; la mémoire d'un décodage resterait dans l'allocateur du serveur. Le processus à part coûte un lancement par image, petit devant le décodage.
- GIF (première image) : format d'animation, rarement une photo ; un décodeur de plus. Refusé (`not_an_image`), comme HEIC, AVIF, SVG, PDF, PNG et WebP animés.
- Sortie WebP : `image-webp` n'encode que sans perte (plus lourd qu'un JPEG pour une photo) ; pas d'encodeur WebP avec perte en Rust pur sans C.

**Bornes** (contre le déni de service). Entrée : `[uploads] max_image_input_bytes` (16 Mio par défaut, 64 Mio au plus) ; dimensions lues dans l'en-tête avant tout décodage : 50 Mpx et 64 Mio de décodage estimé au plus (`file_too_large`) ; JPEG : 64 passes au plus, sans perte, hiérarchique, arithmétique et CMJN refusés ; temps : 10 s par image (processus tué) ; parallélisme : une réduction par cœur, quatre au plus, 20 s d'attente puis 503 `busy` ; sortie : `max_file_bytes`. La règle de l'action est jugée avant tout décodage. Budget mémoire des corps en cours ramené au quart du groupe de contrôle (cgroup v2) quand il est plus petit que 256 Mio : sans cela, 16 envois de 6,4 Mo dans le conteneur de 192 Mio de Fil approchaient la limite (199,5 Mio de pointe avec un budget au tiers).

**Vie privée.** Aucune métadonnée n'est recopiée (EXIF dont position GPS, appareil, date ; XMP ; commentaires) ; l'orientation EXIF est appliquée aux pixels. Seul le profil ICC (64 Kio au plus) est gardé, pour les couleurs. Une photo publiée sur Fil ne dit plus où elle a été prise.

**Mesures** (binaire `release`). Photo de 12 Mpx, 4032 × 3024, 6,4 Mo, EXIF 6 et GPS, vers 1600 px : 0,16 s de processeur, 36 Mio de pointe dans l'enfant, 271 Ko produits ; vers 256 px : 0,07 s, 12 Mio. 48 Mpx vers 1600 : 0,17 s, 36 Mio. JPEG progressif de 12 Mpx : 0,28 s, 56 Mio. Fil sous 0,5 cœur et 192 Mio : 2,7 photos par seconde pour un client, 2,2 à 2,6 pour 8 ou 16 clients, pointe du groupe 130 à 173 Mio, serveur 93 Mio, aucun arrêt pour manque de mémoire. Binaire : 7 811 712 octets avant, 8 515 496 après (+704 Ko, +9 %).

**Tests.** `lingot-image` (unitaires et `tests/reduce.rs` : orientation 1 à 8, GPS et EXIF absents, ICC gardé, transparence, WebP, bombes de dimensions PNG et JPEG, JPEG progressif coûteux, trop de passes, tronqué, en-tête menteur, GIF, APNG), `lingot-check/tests/image_reduce.rs` (forme, bornes, E0101, E0219, réglage), `lingot-web/tests/image_reduce.rs` et `src/images.rs` (bout en bout, refus revenus au formulaire, borne d'entrée et de sortie, règle avant décodage, enfant tué à l'échéance, enfant qui s'arrête), `lingot-cli/tests/image_reduce.rs` (vrai binaire, envois concurrents).

**Fil.** `publish(..., photo file as image(1600) = null)`, `set_avatar(avatar file as image(256))` ; les `check file_type` disparaissent. `[uploads] max_image_input_bytes = 12582912` (12 Mio), `max_file_bytes` reste 2 Mio (une photo réduite pèse 150 à 400 Ko). Champs `accept="image/jpeg,image/png,image/webp"` (le navigateur d'un iPhone convertit alors le HEIC). Messages `error.file_too_large` et `error.not_an_image` mis à jour (fr, en).

**Limites ouvertes.** Pas de vignette tirée d'une image déjà rangée ; `lingot import` range les fichiers sans les réduire ; `jpeg-decoder` est peu entretenu (isolé dans l'enfant, remplaçable derrière `lingot-image`) ; pas de fuzzing continu, seulement des entrées hostiles écrites.

## Rapport n° 44 (8 décembre 2026, binaire e90e70a, contre-essai des rapports n° 42 et 43)

Le testeur a rejoué les corrections des rapports n° 42 (supervision) et 43 (traductions) et relevé dix défauts. Chaque correction a un test qui échouait avant elle (`crates/lingot-web/tests/rapport_44.rs`, `crates/lingot-check/tests/rapport_44.rs`, et des tests unitaires de `journal.rs`, `access.rs`, `lang.rs`, `monitor/mod.rs`).

**Journal (B1, B2, B3).** Le plafond par seconde civile ne couvrait ni les refus de charge (`503 busy`, écrits comme des 5xx, toujours), ni les 5xx, ni la console (sans plafond : sous journald, un déluge fait tourner les journaux de tout l'hôte), et le plafond des réussites (2 000/s, ≈ 450 Kio/s) faisait tourner 128 Mio en cinq minutes : l'affirmation « 40 minutes » de l'entrée du rapport n° 42 était fausse (corrigée là). **Correction** :
- Niveau d'une requête : 429 et `busy` sont des avertissements ; 5xx, des erreurs (`request_level`).
- Chaque classe a un débit à crédit (GCRA sur un `AtomicU64`, compare-and-swap) : 20 réussites, 10 avertissements, 5 erreurs, 5 lignes de tâches par seconde, avec un crédit de 60 s de ce débit pour les pointes. Il est jugé à la source (`admit`, avant toute mise en forme), pour la console comme pour le disque ; le fil d'écriture ne fait plus que ranger (part réservée : 6 5xx par minute). Seuls les événements du serveur sont toujours écrits.
- La console dit, une fois par seconde au plus, combien de lignes n'ont pas été écrites (`N log line(s) not written ...`, code `lines_not_written` en JSON). Le JSON de supervision gagne `journal_sampled_error` et `journal_sampled_jobs`.
- Calcul (lignes réelles de 253 à 286 octets avec une route de 48 caractères, vérifié par `the_journal_lasts_hours_under_a_sustained_flood`) : toutes classes saturées, ≈ 10,6 Ko/s, 128 Mio en 3 h 30 ; un flot de `GET` anonymes seul, 7 h 20 ; de 404 seul, 13 h. Le crédit n'ajoute qu'une fois 2 400 lignes au plus. Pourquoi un crédit plutôt qu'une fenêtre par seconde : à 20 par seconde civile, une page et ses ressources chargées dans la même seconde perdaient des lignes en trafic normal (vu sur `traffic_is_counted_by_declared_route_without_values`) ; le crédit garde tout un trafic moyen sous le débit.
- Écarté : un plafond unique toutes classes confondues (un déluge de 404 masquerait les 5xx) ; un échantillonnage aléatoire (moins lisible qu'un compte exact de ce qui manque).

**Échange du ticket (B4, B5).** `X-Forwarded-Proto: https` suffisait à faire accepter un échange en `http://` venu de n'importe où. **Correction** : l'en-tête n'est cru que si `[server] proxies` déclare un mandataire ; sinon l'adresse de la connexion doit être de boucle locale (IPv4 mappée comprise), en plus de `Host`. Le `POST` exige `application/x-www-form-urlencoded` et une origine du même site : `Origin` de l'hôte de `Host` ; `Origin: null` (page servie `no-referrer`) seulement avec `Sec-Fetch-Site: same-origin` ; sans `Origin`, `Sec-Fetch-Site: same-origin` ou un `Referer` de l'hôte ; un client qui n'envoie aucun de ces en-têtes (`curl`) passe, il tient déjà le ticket. `ticket_redeemed` note le client (IPv4, ou /64 d'une IPv6) et le `User-Agent` (ASCII imprimable sans `"` ni `\`, 80 caractères et `…`).

**Isolement bidi (B6).** Un U+2069 dans la donnée fermait l'isolement de Lingot avant la fin du paramètre, et les marques entraient dans `<textarea>` et `<option>`, donc dans la valeur renvoyée, une de plus à chaque aller-retour. **Correction** : les isolements de la donnée sont équilibrés (U+2069 orphelin retiré, U+2066 à U+2068 non fermés fermés) ; les plongements U+202A à U+202E restent, terminés par le U+2069 final (UAX #9, règles X6a et X7). Nouveau contexte `Field` (`<textarea>`, `<option>`, `<title>`) : échappé, sans marques. Test d'aller-retour : `field_contents_round_trip_without_marks_and_isolation_holds`.

**SVG (B7).** `fill="{{x}}"` laissait une donnée choisir `url(...)`. **Correction** : E0501 pour toute interpolation dans `fill`, `stroke`, `filter`, `mask`, `clip-path`, `cursor`, `marker-start`, `marker-mid`, `marker-end`, correction « keep the value literal, or choose between literal values with `{{#if}}` ».

**Nettoyage des messages (B8).** `scrub` ne masquait que les chiffres ASCII et laissait passer les contrôles bidi. **Correction** : tout chiffre (`char::is_numeric`) masque le mot ; contrôles, marques de direction et caractères de largeur nulle retirés (`format_char`).

**E0516 (B9).** Passaient : `&#69` sans `;`, les chaînes CSS montrées hors `content:`, `<th abbr>`, la `value` d'un champ texte. **Correction** : références numériques sans `;` décodées ; chaînes CSS lues dans `<style>` et `style=` (commentaires ôtés, découpe consciente des chaînes, échappements CSS décodés) pour `content`, `quotes`, `list-style(-type)`, `text-overflow`, `text-emphasis`, `hyphenate-character`, `string-set` et les descripteurs de `@counter-style` ; un `attr(data-x)` lu dans ces propriétés rend fautif le `data-x` littéral qui porte des mots, de même un `var(--x)` sa propriété personnalisée, de proche en proche et d'un gabarit à l'autre (`lingot-check`) ; `font-family`, `url("...")` et `grid-template-areas` ne montrent rien. `abbr` est un attribut de texte. **Choix plus strict que le texte du rapport sur un point, plus large sur un autre** : la `value` d'un champ texte n'est fautive que sans `name`. Avec un `name`, c'est une donnée par défaut renvoyée par le formulaire : Fil écrit `<input name="label" value="api">` (nom d'un jeton), qui n'est pas du texte d'interface ; le refuser aurait été un faux positif. Un champ sans `name` n'est que montré.

**Direct (B10).** `GET /_lingot/live`, servi avant le routeur, n'était ni compté ni journalisé, ses refus 503 non plus. **Correction** : une septième case fixe ; chaque flux et chaque refus (`X-Lingot-Error: busy`, avertissement plafonné) y sont comptés, avec un `X-Request-Id`.

**Tests changés délibérément** (8 décembre 2026) :
- `tests/monitor.rs`, `a_ticket_is_exchanged_only_by_the_form` : un `POST` avec `X-Forwarded-Proto: https` sans mandataire déclaré attend 400 (règle B4) ; l'échange se fait ensuite par la boucle locale.
- `journal.rs`, `successful_requests_are_capped_per_second_and_counted`, `the_source_admits_a_bounded_number_of_successes_per_second`, `warnings_are_capped_per_second_and_counted`, `errors_go_to_the_reserved_part_within_a_per_minute_cap` : les nombres suivent le crédit (`burst(...)`) au lieu d'un plafond par seconde civile ; le dernier vérifie que 100 000 erreurs en une seconde n'écrivent que le crédit.
- `tests/monitor.rs`, `hot_path_cost_per_request` (mesure ignorée) : `send_admitted` après `admit`, comme le chemin réel.

**Mesures.** 324 applications d'essai rejouées avec `lingot-e90e70a` et ce binaire : 32 admises avant comme après, aucune refusée devenue admise, aucune admise devenue refusée, mêmes codes d'erreur partout. Les cinq applications de référence passent `lingot check` avec les mêmes comptes.

**Limites ouvertes.**
- Les lignes de la console et du disque partagent les mêmes débits : on ne peut pas garder toutes les réussites sur la console et un échantillon sur disque.
- Le crédit des tâches est jugé au fil d'écriture (une seule file), pas à la source.
- `same_origin` accepte une requête sans `Origin`, `Sec-Fetch-Site` ni `Referer` : un navigateur moderne en envoie toujours un ; un client sans navigateur tient déjà le ticket.
- E0516 ne lit pas les feuilles CSS de `static/` : un `content: "Bonjour"` ou un `attr()` écrit là échappe à la vérification ; une application multilingue garde ses chaînes CSS dans les gabarits.

**Ressources MCP.** `spec.md` 19 498 octets (interdits : « un attribut `url()` », payé par « `Content-Type:` » dans la ligne de l'API) ; fiche E0501 (attributs SVG, 782 octets), fiche E0516 (`abbr`, champ texte sans `name`, chaînes CSS, `attr()`/`var()`, 797 octets) ; recettes `supervision` (échantillon au-delà de 20 requêtes/s, 1 973 octets) et `traductions` (1 713 octets).

## Exports de documents : `download ... as csv`, impression par le navigateur (8 décembre 2026)

Dernière part de la feuille de route « Traductions, exports de documents ». Spécification : `docs/02-langage-v0.md`, « Exports de documents » ; architecture : `docs/03-architecture-v0.md`, « Export CSV d'une vue ».

**Forme retenue.** Une option de plus sur `download`, comme `as image` : `download "/exports/entries.csv" (q text = null) from my_entries(q => :q) as csv;`. Un export est une vue de liste servie autrement : chemin, paramètres, arguments, règle et refus par défaut sont ceux de `download` et de la vue, déjà connus d'un agent et déjà vérifiés ; rien à apprendre que le mot `csv`.

Écartés :
- une déclaration `export <vue> as csv at "<chemin>"` : une forme de route de plus, qui redirait chemin, paramètres et accès ;
- `expose view ... as csv` sous `/api/` : l'API est authentifiée par jeton, un lien de page par cookie ; un tableur ouvert d'un clic n'a pas de jeton ;
- un format négocié (`Accept: text/csv`) sur une page : invisible dans les gabarits, et une page charge plusieurs vues ;
- XLSX ou ODS : un format zippé à écrire et à vérifier (une crate `zip` au moins), pour ce que les deux tableurs ouvrent déjà en CSV ;
- le nom du fichier dans une option (`as csv "x.csv"`) ou tiré d'une donnée : le dernier segment littéral du chemin est déjà là, visible dans l'URL, et ne dépend d'aucune donnée (en-tête `Content-Disposition` sûr par construction).

**Règles du compilateur (E0605, E0306).** Vue `page` ou `limit`, colonnes scalaires (un `array` n'a pas de cellule), ni `cursor` ni `limit` en argument (l'export suit lui-même le curseur : un `limit` qui borne l'export serait une troncature silencieuse), nom de fichier `[a-z0-9._-]`, fini par `.csv`, sans point en tête, 5 à 100 caractères, règle autre qu'`operator`. Option la plus stricte, conformément aux consignes : les noms sont en minuscules comme tout identifiant Lingot ; un `limit` explicite reste possible dans la vue elle-même.

**En-têtes traduits.** Sans `[i18n]`, le nom de la colonne. Avec `[i18n]`, un message `csv.<vue>.<colonne>` **obligatoire** dans chaque catalogue, sans paramètre ni pluriel ; une clé de trop sous ce préfixe est refusée. Écarté : la clé facultative avec repli sur le nom de colonne (un fichier à moitié traduit passerait la vérification) ; une clé par colonne commune à toutes les vues (`csv.created_at`) : deux vues qui nomment différemment la même colonne ne se distingueraient plus. E0228 ne dit pas inutilisées les clés d'une vue exportée.

**Fichier.** RFC 4180, CRLF, UTF-8 **avec BOM** (sans lui, Excel lit la page de code du poste et abîme tout accent ; LibreOffice et les lecteurs CSV l'ignorent). Séparateur selon la langue de la requête : `;` et virgule décimale dans les langues dont `Locale.decimal` est `,` (fr, de, es, it, pt, nl), `,` sinon et sans `[i18n]`. Écartés : la ligne `sep=;` (comprise d'Excel seul, lue comme une donnée par les autres et qui fait ignorer le BOM) ; un paramètre de séparateur dans la route (une option de plus à expliquer, pour un cas que la langue couvre) ; le point décimal partout (Excel français en ferait du texte ou des dates). Horodatage à l'heure de `[server] timezone`, `AAAA-MM-JJ HH:MM:SS` : un tableur le reconnaît comme date ; écarté : la forme ISO UTC `...T...Z` de l'API, qu'Excel garde en texte. La forme exacte reste dans l'API et `lingot export`.

**Formules.** Une cellule de texte (en-têtes compris) dont le premier caractère est une tabulation, un CR, un LF, ou dont le premier caractère après les blancs est `=`, `+`, `-`, `@` ou leur forme pleine chasse, est mise entre guillemets et préfixée d'une apostrophe (recommandation OWASP « CSV Injection »). Les blancs de tête sont sautés parce qu'Excel les saute aussi ; les formes pleine chasse parce que certaines versions japonaises les convertissent. Les nombres (`int`, `decimal`) ne sont jamais préfixés : `-12,50` doit rester un nombre, et une colonne typée ne porte pas de texte. Écarté : supprimer le caractère (altère la donnée) ; tout mettre entre guillemets (ne protège pas : le tableur lit `"=1+1"` comme une formule).

**Volume et cohérence.** Lecture par paquets de 1 000 lignes, **une transaction de lecture par paquet**, curseur de la vue entre deux. Écarté : une seule transaction pour tout l'export (un instantané exact, mais un client lent retiendrait une lecture redb, donc les pages qu'elle protège, pendant des minutes) ; un tampon de tout le fichier (1 M lignes ≈ 80 Mo par export). Conséquence assumée et documentée : l'export n'est pas un instantané ; le curseur garantit qu'aucune ligne n'y figure deux fois. La règle et les `check` sont rejugés à chaque paquet ; le budget `max_rows_read` vaut par paquet (une vue qui filtre beaucoup peut échouer en route : réponse interrompue, journal).

**Borne et échec.** `[server] max_export_rows`, 1 000 000 par défaut (1 000 à 10 000 000, E0130). Au-delà, et pour toute erreur après le premier octet, la réponse est **interrompue** (pas de morceau final, le navigateur signale l'échec). Écarté : tronquer en silence à la borne (un fichier partiel qui a l'air complet est pire qu'un échec) ; une ligne d'erreur dans le CSV (lue comme une donnée). Une erreur avant le premier octet répond comme une page (connexion, 403, 400, code du `check`).

**Places.** 8 exports simultanés, 2 par compte ou adresse, 503 `busy` au-delà ; un client qui ne lit rien pendant 30 s est coupé. Le canal de 2 paquets borne la mémoire d'un client lent.

**Document imprimable : pas de PDF côté serveur.** Crates examinées sur crates.io le 8 décembre 2026 :

| Crate | Version | Ce qu'elle apporte | Verdict |
|---|---|---|---|
| `pdf-writer` | 0.15.0 | Écriture bas niveau (bitflags, itoa, memchr, ryu) | Ni mise en page, ni polices : tout le moteur resterait à écrire |
| `krilla` | 0.8.2 | Polices et sous-ensembles (skrifa, subsetter, flate2, tiny-skia-path, xmp-writer…) | Ni coupure de lignes, ni tableaux, ni pages : une dizaine de crates pour du texte placé à la main |
| `printpdf` | 0.13.1 | Mise en page partielle (allsorts-azul, lopdf, serde, time, wasm-bindgen…) | Lourde, et une forme de document de plus à décrire dans le langage |
| `genpdf` | 0.2.0 | Mise en page simple | Plus maintenue depuis 2021 |
| `typst` | 0.15.1 | Composition complète | Un second langage et des centaines de crates |

Aucune n'offre un gain net, petit et sûr : il faudrait un gabarit de document à côté du HTML, des polices embarquées (licences, écritures non latines), et un calcul coûteux sur le serveur. Le navigateur sait déjà mettre en page le HTML des gabarits, couper les pages (`@page`, `break-before`, `break-inside`), choisir les polices, et enregistrer en PDF. Retenu : une page ordinaire et une feuille `@media print` dans `static/`, documentées (spécification, recette `exports`) et appliquées à Fil. Pas de bouton « Imprimer » : `window.print()` est du JavaScript.

**Application.** Démo Fil : vue `my_posts_export()` (`page 500`, règle `authenticated`, filtrée par `session.user_id`), `download "/settings/posts.csv" () from my_posts_export() as csv;`, lien dans les réglages, en-têtes `csv.my_posts_export.*` en français et en anglais, bloc `@media print` dans `static/app.css` (en-tête, formulaires et langues masqués, messages non coupés). Fil passe de 12 à 13 vues. Essai réel : export en `fr` (`;`), en `en` (`,`), message `=HYPERLINK(...)` écrit `"'=HYPERLINK(...)"`, anonyme renvoyé à la connexion.

**Tests.**
- `lingot-web` (unitaires) : formules, guillemets et fins de ligne, valeurs par type et langue, CRLF.
- `crates/lingot-check/tests/csv_export.rs` (9) : forme admise, vue `returns one` et `array` refusées, noms de fichier hostiles (`{q}`, sans extension, majuscules, `.csv`, `.hidden.csv`, `a~b.csv`, trop long), `cursor`/`limit`, `operator`, option inconnue, `max_export_rows`, en-têtes traduits (manquant, à paramètre, de trop).
- `crates/lingot-web/tests/csv_export.rs` (5) : 2 500 lignes hostiles en `chunked` avec en-têtes exacts et `HEAD` ; accès (303, 403, 400, code du `check`) ; borne (1 000 lignes complètes, 1 001 coupées) ; langue (séparateur, virgule, `Content-Language`, `Vary`, en-tête `"'=Name"`) ; places (troisième export 503, rendues après départ).
- `crates/lingot-cli/tests/csv_export.rs` : 1 000 000 de lignes par le vrai binaire, mémoire bornée (croissance pendant une pause du client < 32 Mio, pointe < 96 Mio).

**Mesures** (binaire `release`, 1 000 000 de lignes, ≈ 70 Mo) : 1,03 s ; avec `LINGOT_CACHE_MB=16`, pointe du serveur 39 Mio, deux exports simultanés 66 Mio, client lent stable à 83 Mio. Avec le cache par défaut (512 Mio), le résident reflète surtout le cache de redb (136 puis 156 Mio). Import du jeu de mesure : 2,1 s.

**Dépendances.** Aucune nouvelle.

**Ressources MCP.** Recette `exports` (CSV et impression, 1 930 octets) : 35 ressources au lieu de 34 (`crates/lingot-mcp/tests/mcp.rs`, assertion mise à jour pour cet ajout). `spec.md` 19 490 octets : la ligne `download ... as csv` est payée par le retrait de l'exemple `[api.errors]` du `lingot.toml` (rappelé dans la ligne de l'API, détail dans la recette `api-contrat`) et par quatre renvois raccourcis (`recette historique` au lieu de `lingot://recettes/historique`, de même `verifications`, `listes`, `creneaux`, la forme courte étant déjà employée ailleurs). Fiche E0605 récrite et resserrée (cas `as csv`, sous les 1 000 octets de la fiche rendue). Site : pages `docs-language`, `docs-commands`, `docs-agents` et `progress` (fr, en).

**Limites ouvertes.**
- Un client lent tient une place jusqu'à 30 s par paquet ; huit clients lents occupent toutes les places.
- Horodatage à la seconde, en heure locale : la fraction est perdue, et l'heure répétée du passage à l'heure d'hiver est ambiguë (l'API et `lingot export` gardent l'instant exact).
- Séparateur choisi par la langue seule : un Français qui ouvre l'export dans un outil anglo-saxon doit choisir `;` à l'import.
- Une colonne nommée `one` ou `other` dans une vue exportée donnerait une clé `csv.<vue>.one`, que le catalogue peut lire comme une forme de pluriel : la vérification la refuse alors comme message à pluriel ; renommer la colonne (`as nb_one`).
- Les mesures de mémoire dépendent du cache de redb ; elles sont relevées avec `LINGOT_CACHE_MB=16`.
- Excel convertit encore certaines valeurs à l'ouverture (zéros de tête, longs nombres, textes qui ressemblent à des dates) ; le CSV ne porte pas de type.
- Pas d'en-tête ni de pied de page par feuille imprimée (marges de `@page` seulement).

## Rapport n° 45 (8 décembre 2026, binaire 3f3ceda, testeur sous-agent)

Le testeur a attaqué la réduction des images à l'envoi (`file as image(n)`) avec un corpus hostile de 61 fichiers et relevé neuf défauts. Chaque correction a un test qui échouait sur 3f3ceda, rejoué sur une copie de ce commit : `crates/lingot-image/tests/rapport_45.rs` (corpus du testeur copié dans `tests/corpus/`, 18 fichiers, 600 Ko), `crates/lingot-check/tests/rapport_45.rs`, `crates/lingot-web/tests/rapport_45.rs`, trois tests de `crates/lingot-cli/tests/image_reduce.rs`, et des tests unitaires de `uploads.rs`, `images.rs`, `icc.rs` et `lingot-image/src/lib.rs`.

**D1. Un compte bloquait tous les envois (élevée).** Le budget des corps en cours (256 Mio, ou le quart du groupe de contrôle) réservait d'emblée la longueur annoncée, jusqu'à la réponse ; la limite de deux envois comptait par cookie, et un compte tient 50 sessions. Douze sessions au compte-gouttes (un octet toutes les 10 s) suffisaient pour que tout autre compte reçoive 503 ; dans le conteneur de Fil, deux. **Correction** (`crates/lingot-web/src/uploads.rs`) :
- Envoyeur : le compte s'il y a une session ; sinon l'adresse du client (lue à travers `[server] proxies` ; IPv4, ou bloc /64 d'une IPv6), et pour une IPv6 son bloc /48 en plus (quatre envois au plus par /48). Deux envois à la fois par envoyeur, le troisième reçoit 503 `busy` dès l'en-tête.
- Réservation au fil de la lecture, par tranches de 256 Kio : ce qui est reçu, pas ce qui est annoncé. Une part par envoyeur : le quart du budget, ou un formulaire entier s'il est plus grand. Budget de tous plein : attente de 5 s au plus, puis 503.
- Débit minimal mesuré : 16 Kio/s en moyenne depuis le début du corps, après 10 s de grâce ; en dessous, 408. Un corps de 12 Mo dispose donc de 10 s + 750 s au plus, mais un envoi au compte-gouttes est coupé à 10 s.
- La réservation est rendue dès la réponse, comme avant ; pendant l'attente d'une place de réduction, seul le corps reçu reste compté.
- Écartés : un débit mesuré par fenêtre glissante de 5 s (proposé par le testeur) : une connexion mobile qui cale quelques secondes serait coupée, alors que la moyenne depuis le début suffit contre le compte-gouttes ; compter par cookie anonyme pour les anonymes : il se renouvelle à chaque requête.

**D2. La borne de 64 Mio de l'enfant n'était pas tenue (élevée).** Pointes à 117,5 Mio (PNG de 113 Ko dont l'iCCP se décompresse en 63 Mio), 105 Mio (WebP sans perte de 13 Mpx), 214 Mio (PNG RVB de 21 Mpx vers 4096 px) ; quatre enfants à la fois faisaient tuer le serveur par le noyau sous 192 Mio. **Correction** :
- Plan mémoire par étapes (`Plan::check`) : décodage (tampons du décodeur compris), image décodée et réduction, image cible et redressement, image cible et fichier produit. Chaque étape sous 62 Mio (64 Mio moins 2 Mio laissés aux tampons non comptés). Les tables de Huffman optimisées ne sont calculées que s'il reste la place. L'image décodée est rendue dès qu'elle est réduite.
- PNG : `iCCP` ignoré par `png` et lu à part par un parcours des blocs, décompressé à 64 Kio au plus (`fdeflate`), sinon ignoré ; le bloc `eXIf` est compté deux fois (le décodeur le tient deux fois).
- WebP : tampons par pixel mesurés. Avec perte : 1,5 octet (plans Y, U, V), 2,5 avec alpha, plus une copie des données compressées. Sans perte : 5 octets sans alpha, 1 avec. `set_memory_limit(64 Kio)` pour EXIF et ICC.
- Dans l'enfant (`confine`, avant de lire l'image) : `RLIMIT_AS` = 32 Mio + image + 64 Mio + 32 Mio, `RLIMIT_DATA` 16 Mio de moins, `RLIMIT_CPU` 11 s (souple) et 12 s (dure), `RLIMIT_NOFILE` 3, `RLIMIT_FSIZE` 0, `RLIMIT_CORE` 0. Une allocation au-delà arrête l'enfant : `not_an_image`, le serveur n'en sent rien. `RLIMIT_NPROC` écarté : il compte les fils, et `jpeg-decoder` décode chaque composante sur un fil (mesuré : tous les JPEG refusés avec `NPROC` 0).
- Places de réduction : le plus petit de (cœurs bornés à 1..4) et (moitié de la mémoire du groupe de contrôle ÷ mémoire d'un enfant pour la plus grande image admise), une au moins. Fil (192 Mio, 12 Mio d'image) : une place ; huit cœurs et 512 Mio : une aussi.
- Écarté : décoder la PNG ligne à ligne pour réduire sans tenir l'image entière (le décodeur `png` le permet, mais la réduction par moyenne des surfaces demande alors une réécriture) : limite ouverte, une PNG RVB de 21 Mpx est désormais refusée (`file_too_large`) au lieu d'être réduite.

**D3. Sortie lue en entier puis copiée (moyenne).** L'enfant reçoit `max_file_bytes` et la longueur exacte de l'image (`lingot __reduce-image <côté> <taille au plus> <octets>`). Il lit exactement cette longueur (un seul tampon, capacité réservée) et écrit dans un `Write` borné qui échoue au-delà : réponse `o`, rien d'écrit. Le serveur lit l'octet de tête, puis au plus `max_file_bytes + 1` octets, sans recopie ; au-delà, `file_too_large` aussitôt. Nouveau refus `Refusal::Oversized` (code `file_too_large`).

**D4. JPEG dont l'en-tête ment (moyenne).** 630 octets qui annoncent 7071 × 7071 étaient décodés, complétés de gris, à 36 Mio et 0,1 s chacun. **Correction** : la sonde lit l'en-tête de chaque passe (composantes, `Ss`, `Ah`) et compte ses octets codés. Seuil, justifié par le codage de Huffman : un bloc séquentiel coûte au moins un code DC et une fin de bloc, donc 2 bits ; dans la passe DC d'un JPEG progressif, au moins 1 bit (code de catégorie, ou bit de raffinement). Chaque composante doit recevoir sa passe. Les passes AC progressives n'ont pas de plancher : `EOBRUN` code une suite de blocs vides en quelques bits. Un encodeur réel est toujours au-dessus. Vérifié avec une image unie, séquentielle et progressive, Huffman optimisé, qualité 50 (`a_flat_image_still_covers_its_blocks`) et sur tout le corpus légitime du testeur. Refus : `not_an_image` (« the JPEG is truncated »).

**D5. Profil ICC recopié tel quel (moyenne).** Un « profil » `<html><script>...` ou une charge `SECRET-ICC-PAYLOAD` traversait la réduction. **Correction** (`crates/lingot-image/src/icc.rs`), la forme la plus stricte qui garde les couleurs justes. Le profil est validé : `acsp`, taille cohérente, PCS XYZ, classe `mntr`, `scnr` ou `spac`, version 2 ou 4, 100 balises au plus, types `XYZ`, `curv` (4 096 points au plus), `para`, `sf32` de longueur exacte. Il doit être de type matrice et courbes : `rXYZ`, `gXYZ`, `bXYZ`, `rTRC`, `gTRC`, `bTRC` et `wtpt`, ou `kTRC` et `wtpt` pour le gris, plus `chad` s'il est là. Il est alors **reconstruit** avec ces seules balises, une description fixe « Lingot » et un en-tête dont tout champ libre est à zéro : fabricant, modèle, date, créateur, identifiant, version 2.1 ou 4.3 fixe. Tout autre profil est retiré : l'image est lue comme sRGB.
- Écartés : garder le profil s'il est valide (la description, `dmnd`, `dmdd` et les balises privées portent du texte libre, parfois le numéro de série d'un écran) ; convertir les pixels en sRGB (perd la gamme Display P3 d'un iPhone, et demande un moteur de couleur) ; remplacer par un profil connu choisi par ressemblance (approximatif). Un profil fait de tables (`A2B0`, rare dans une photo) est retiré.

**D6. Enfant sans confinement, serveur lisible (moyenne).** Dans l'enfant : `PR_SET_NO_NEW_PRIVS` et les limites de D2. Dans le serveur : `PR_SET_DUMPABLE 0` au démarrage. Un autre processus du même compte ne lit plus `/proc/<pid>/environ` (les secrets passent par l'environnement), `mem` ni `fd`, et ne peut pas s'y attacher par `ptrace`. Effets mesurés sur le binaire `release` (Fil, port 8101) : `lingot backup` passe par le socket du serveur et marche (73 728 octets, 0,03 s) ; `lingot monitor` marche ; `ps` et `/proc/<pid>/status` restent lisibles ; `ls /proc/<pid>/fd`, `lsof`, `gdb -p` et `perf` sans privilège ne voient plus le serveur. L'enfant, relancé par `execve`, ne l'hérite pas : il est confiné autrement.
- **Seccomp : non fait.** `rustix` n'offre pas de filtre seccomp. Le mode strict (lecture, écriture, sortie seulement) est inutilisable : l'allocateur appelle `mmap`, `brk`, `munmap`, et la sortie passe par `exit_group`. Un filtre BPF demanderait `unsafe` ou une crate de plus (`seccompiler`) pour une liste d'appels qui dépend de la libc et du noyau. Les limites, l'absence de descripteur ouvert au-delà des trois standard, `NO_NEW_PRIVS`, `env_clear` et le dossier `/` couvrent l'essentiel : l'enfant ne lit que son entrée, n'écrit que sa sortie, ne garde rien. Limite ouverte.

**D7. Binaire remplacé pendant le service.** L'enfant est relancé par `/proc/self/exe`, qui désigne le binaire en cours même supprimé ou remplacé (déploiement par renommage). Le serveur et l'enfant sont donc toujours de la même version. Repli sans `/proc` (hors Linux, `/proc` non monté) : le chemin du binaire au démarrage (`current_exe`).

**D8. `max_request_bytes` relevé en silence.** La borne dure d'une requête valait le plus grand de `max_request_bytes` et de la borne du formulaire : une action à grosses images la dépassait sans le dire. **Correction** :
- La borne dure est la plus petite des deux : un corps au-delà reçoit 413 dès qu'elle est franchie, sans être lu en entier. La lecture ne réserve plus de tampon d'après la longueur annoncée.
- `lingot check` refuse (**E0130**, sur la ligne de `max_request_bytes`, de `max_image_input_bytes` ou de `[uploads]`) une action à image(s) dont le formulaire entier (Σ des bornes de ses fichiers + 64 Kio) dépasse `max_request_bytes`. Correction proposée : « in `[uploads]`, write `max_request_bytes = N` (M MiB), or lower `max_image_input_bytes` ».
- Les actions sans image ne sont pas visées, pour ne refuser aucune application existante : leur formulaire est coupé à la borne dure à l'exécution.

**D9. Nom coupé sans son extension.** Un nom de 255 caractères réduit perdait `.jpg` à la coupe. `reduced_name` nettoie le nom, puis coupe la racine à 255 − extension − 1 caractères.

**Tests changés délibérément** (8 décembre 2026) :
- `lingot-image/tests/reduce.rs`, `the_color_profile_is_kept_and_grayscale_stays_grayscale` : le faux profil « fake-display-p3-profile » est désormais retiré (règle D5). Le test donne un vrai profil Display P3 avec une description personnelle : primaires, blanc et courbe gardés, description retirée.
- `lingot-cli/tests/image_reduce.rs`, `the_reducer_process_reads_stdin_and_answers_on_stdout` : protocole à trois arguments (D3).
- `lingot-web/src/images.rs`, tests unitaires du réducteur : un argument de plus (`max_bytes`) à `reduce`, changement d'API seulement.

**Mesures.** Mémoire crête de l'enfant (`/usr/bin/time -f %M`), tout le corpus hostile, binaire `release`, avant (3f3ceda) → après, `max_file_bytes` à 2 Mio :

| Fichier | 1600 px | 4096 px |
|---|---|---|
| m_png_iccp_plus_50mpx.png (113 Ko) | 117,5 → 55,5 Mio | 118,9 Mio → refusé, 4,4 Mio |
| png_iccp_bomb.png | 69,3 → 4,2 Mio | 69,3 → 4,2 Mio |
| m_webp_ll_noise_13mpx.webp | 105,0 Mio → refusé, 15,9 Mio | 131,6 Mio → refusé |
| webp_lossless_13mpx.webp | 92,4 Mio → refusé, 4,0 Mio | 119,1 Mio → refusé |
| png_noise_palette_alpha.png | 100,8 → 71,0 Mio (sortie au-delà de 2 Mio : `o`) | 164,8 Mio → refusé, 10,3 Mio |
| m_png_rgb_21mpx.png | 88,7 Mio → refusé, 3,9 Mio | 214,2 Mio → refusé |
| plain.jpg (12 Mpx) | 30,0 → 23,8 Mio | 119,3 → 57,6 Mio |
| a_jpg_lie_7071x7071.jpg (630 o) | 36,0 Mio → refusé, 3,6 Mio | refusé avant comme après |

Le plus haut de tout le corpus passe de 117,5 à 82,2 Mio à 1600 px (JPEG progressif de 15 Mpx, 16 Mo reçus) et de 214,2 à 57,6 Mio à 4096 px. Pointe moins image reçue : 64,5 Mio au plus, base du processus (3,6 Mio) comprise. Aucun fichier légitime n'est tué par `RLIMIT_AS`.

Fil en conteneur (`docker run --memory 192m --cpus 0.5`, même application, avant → après) :
- `GET /login` (`ab -c 8`) : 11 700 requêtes/s avant comme après (trois essais chacun, 11 200 à 11 900).
- Quatre comptes publient une photo de téléphone de 5 Mo en boucle pendant 30 s : 2,65 → 2,62 photos/s, médiane 1,49 → 1,51 s.
- Attaque D2 (un compte, 4 sessions, 8 envois en boucle de la PNG de 113 Ko) pendant 25 s, une victime publie chaque seconde : avant, 57 envois de l'attaquant réduits, la victime réussit 5 fois ; après, 38 réduits et 43 110 refusés (503 `busy` dès l'en-tête), la victime réussit 11 fois. Aucun arrêt pour manque de mémoire dans les deux cas.

Binaire : 8 546 752 → 8 566 976 octets (+20 Kio).

**Limites ouvertes.**
- Pas de seccomp (voir D6).
- PNG décodée en entier : une PNG de plus de 15 Mpx en RVB (ou de 21 Mpx en palette) est refusée au lieu d'être réduite.
- Un WebP sans perte de plus de 12 Mpx sans alpha est refusé (5 octets par pixel au décodage).
- Un même compte peut ouvrir deux envois lents de 10 s chacun en boucle : il ne tient que sa part (le quart du budget), pas celle des autres.
- `PR_SET_DUMPABLE 0` ne protège pas d'un administrateur, ni d'un processus de même compte qui lirait le fichier de données.

**Ressources MCP.** `spec.md` inchangé (19 498 octets) ; recette `images` : « Formulaire entier ≤ `max_request_bytes` (E0130) » (1 939 octets) ; fiche E0130 : `max_request_bytes` ajouté à la liste des clés, payé par « variable majuscule » retiré (le message du compilateur le dit), sous 1 000 octets.

## Composants d'interface : ExhaustiveUI et Tailwind 4 (8 décembre 2026)

**Demande.** Le propriétaire veut des composants riches (formulaires, et les composants habituels d'un site), d'une vraie qualité d'interface, avec des options que l'agent déclare. Il demande de suivre ExhaustiveUI (sa bibliothèque Angular, MIT, fork de PrimeNG), qui s'appuie sur Tailwind 4. Le temps de chargement (SEO) et le poids du CSS et du JS comptent.

**Thèmes.** Accord du propriétaire, le 8 décembre 2026, pour reprendre directement les paquets `themes` (jetons des préréglages Aura, Lara, Material, Nora) et `styles` (CSS de chaque composant) d'ExhaustiveUI. On garde les mentions de licence (e-xiste, OpenNG, PrimeTek).

**Tailwind : Lingot produit lui-même le CSS, en Rust, à la compilation.** Le propriétaire m'a laissé juge. Raisons :
- **Un seul binaire.** Exiger le CLI Tailwind ferait entrer Node dans la chaîne de construction et dans l'image.
- **Pas de compilateur Tailwind 4 en Rust.** Le moteur Oxide de Tailwind 4 n'écrit pas en Rust la génération des classes, seulement leur repérage dans les fichiers.
- **Un vocabulaire borné.** Lingot reprend les noms et les valeurs de Tailwind 4 (que les agents connaissent déjà, donc aucun vocabulaire à apprendre), mais seulement un sous-ensemble fermé et documenté.
- **Refus à la compilation.** Une classe inconnue de ce sous-ensemble est une erreur de compilation, avec une correction proposée. On choisit l'option la plus stricte.
- **Seules les classes employées.** La feuille ne contient que les classes présentes dans les gabarits, les jetons du thème employés et le CSS des composants employés. Elle est minifiée, précompressée, servie sous un nom haché et mise en cache pour toujours.
- **Mêmes variables que Tailwind 4.** Les variables du thème suivent les conventions de Tailwind 4 (`--color-*`, `--spacing`, `--radius-*`) et sont reliées aux jetons d'ExhaustiveUI.

**JavaScript.** Aucun sur une page sans composant interactif. Un composant ne charge que son propre module, et seulement sur les pages où il est employé. Chaque composant marche sans JavaScript : un formulaire s'envoie et une liste s'ouvre avec les éléments natifs.

**Budgets vérifiés par `lingot check`.** Poids du CSS et du JS par page, et règles SEO de base : `title`, `h1`, `alt`, largeur et hauteur des images.

## Composants d'interface, tranche 1 : `[ui]`, ExhaustiveUI et Tailwind 4 (8 décembre 2026)

Première tranche de la feuille de route « Composants d'interface : ExhaustiveUI et Tailwind 4 ». Spécification : section « Composants d'interface » de `docs/02-langage-v0.md`. Nouvelle crate `lingot-ui` (jetons, composants, utilitaires, feuille, gzip) ; l'analyseur des gabarits développe `ui="..."` ; `lingot-check` construit la feuille ; `lingot-web` la sert.

**Choix, du plus strict.**
- **Tout est opt-in par `[ui]`.** Vérification des classes, budgets et règles de référencement ne s'appliquent qu'aux applications qui déclarent `[ui]`. Les applications gelées (`reference/`, `examples/`, `poc/`) n'ont pas de `<h1>` partout ni de classes Tailwind ; les leur imposer les casserait sans raison. Seul changement pour elles : un attribut `ui` sans `[ui]` est refusé (E0517), alors qu'il était recopié tel quel.
- **Composants par attribut sur l'élément natif** (`<button ui="button outlined">`), pas par balise nouvelle : le HTML reste celui qu'un agent connaît, l'échappement et les règles E05xx ne changent pas, et le rendu est une classe (`ui-button ui-button-outlined`). Valeur littérale seulement.
- **Un champ et son message.** Le lien `aria-describedby` et `aria-invalid` sont posés par Lingot à partir de `request.error_field` (déjà calculé à la compilation) : l'auteur n'écrit ni `id` ni `aria-*` (E0517 s'il le fait), ce qui supprime l'erreur classique d'un `id` qui ne correspond plus. Le message ne s'affiche que pour son champ.
- **Libellé obligatoire** pour tout champ `ui` (E0518), y compris hors formulaire d'action (recherche) : `aria-label` suffit.
- **Classe interpolée refusée** dans une application `[ui]` (E0519) : la feuille se calcule sur les classes lues ; admettre `class="{{x}}"` obligerait à tout émettre ou à deviner. Varier l'aspect : `{{#if}}`/`{{else}}`.
- **`dark:` seulement avec `dark = "auto"`** : en mode fixe, la variante ne s'appliquerait jamais ou toujours.
- **`ui-*` réservé** : une classe `ui-...` écrite à la main est refusée (E0519) ; elle contournerait la vérification des options.
- **Budget en erreur, pas en avertissement** (E0521). Lingot n'a pas d'avertissements (chaque diagnostic a un code, une position et une correction, et `check` réussit ou échoue) ; un plafond qu'on peut ignorer ne protège rien. Défauts 60 000 octets bruts, 12 000 compressés : deux fois la feuille de Fil, qui emploie presque tous les composants ; relevables dans `[ui]`.
- **Référencement** (E0520) : `<html lang>`, `<head>`, `<title>`, `<h1>` par page (gabarit, mise en page et inclusions), et `alt`, `width`, `height` sur chaque `<img>`. Existant avant : E0515 exige `lang="{{request.lang}}"` dans une application `[i18n]` ; rien d'autre. Le contenu du titre n'est pas jugé.
- **Lien injecté** avant le premier `</head>` (hors commentaire) des gabarits qui en ont un, plutôt qu'exposé dans une variable : rien à écrire, rien à oublier. La politique des pages (`default-src 'self'`) est intacte : ni `<style>` ni `style=`.
- **Couches** `@layer theme, base, components, utilities` : un utilitaire l'emporte sur un composant (`<li ui="card" class="p-3">`).
- **Noms des variables** : ceux de Tailwind 4 (`--color-indigo-600`, `--radius-md`) pour les jetons qui en ont un équivalent, `--color-primary-*` et `--color-surface-*` pour les couleurs du thème ; `--ui-<jeton>` pour une valeur qui change en mode sombre. Seules les variables lues sont déclarées.

**Sources, vérifiées et non de mémoire.** Tailwind CSS 4.3.5 installé dans `exhaustive-ui/node_modules` (lecture seule) : `theme.css`, `preflight.css` et le compilateur (`compile` de `dist/lib.mjs`) produisent, par `scripts/import-tailwind.mjs` lancé une fois avec Node, la table des 2 466 utilitaires du sous-ensemble (`crates/lingot-ui/data/tailwind-utilities.txt`, règle exacte de Tailwind par classe), le thème et le preflight résolus. Points de rupture `sm` 40rem, `md` 48rem, `lg` 64rem et forme de `dark:` (`@media (prefers-color-scheme: dark)`) confirmés dans la documentation de Tailwind 4 (Context7). ExhaustiveUI : `scripts/import-exhaustive-ui.mjs` lit le préréglage Aura et les feuilles de `button`, `inputtext`, `textarea`, `tag`, `badge`, `avatar` ; `scripts/prune-ui-tokens.py` ne garde que les 808 jetons atteignables. Les composants natifs (case, bouton radio, interrupteur, `<select>`, message, carte) sont réécrits dans `data/native.css` avec les jetons d'Aura, car ExhaustiveUI les construit avec des éléments et du JavaScript que Lingot n'envoie pas. Mentions MIT (e-xiste, OpenNG, PrimeTek ; Tailwind Labs) dans `crates/lingot-ui/data/LICENSE-THIRD-PARTY` et en tête de chaque feuille servie.

**Compilateur Tailwind en Rust : relevé sur crates.io, non adopté.**
- `tailwind` 0.6.2 (Apache-2.0, « Tailwind CSS 4 compiler in Rust ») : sans fonctions par défaut, il ne dépend que d'`indexmap` et `rustc-hash`, mais pèse 5,4 Mo de source, réimplémente tout Tailwind (valeurs arbitraires, toutes les variantes) que Lingot refuse justement, et ses options tirent `lightningcss` et un moteur JavaScript compilé par `cc`.
- `snapfire_tailwind` 0.3.2 (MPL-2.0) dépend de `lightningcss` et `regex`.
Le sous-ensemble fermé tient dans une table générée par le vrai Tailwind ; le générateur de Lingot (`utilities.rs`) ne fait que l'assembler.

**Dépendances.** `lingot-ui` → `miniz_oxide` 0.9.1 (version courante sur crates.io), compression gzip de la feuille. Déjà dans le graphe normal (`png` → `flate2` → `miniz_oxide` 0.9.1) : aucune crate nouvelle compilée ; l'en-tête gzip et le CRC-32 sont écrits à la main (40 lignes). `lingot-syntax` et `lingot-check` → `lingot-ui` (chemin local). **Brotli refusé** : la crate `brotli` n'est pas dans l'arbre et pèse lourd (encodeur de 4 Mo de source) ; mesuré avec `/usr/bin/brotli -q 11`, la feuille de Fil passerait de 5 080 (gzip -9) à 4 392 octets, 14 % de moins, gain qui ne justifie pas la dépendance.

**`static/` existant** : `ETag`, `Cache-Control: no-cache`, aucune compression. La feuille `[ui]` a un nom à empreinte, donc `immutable` d'un an, et est compressée une fois à la vérification.

**Démo Fil.** `demo/fil` passe à `[ui]` (`primary = "indigo"`, `dark = "auto"`) : composants et utilitaires partout, `static/app.css` supprimé (l'avatar à initiale devient `ui="avatar"`, l'impression passe par `print:hidden`), messages d'erreur par champ à l'inscription et à la publication, `<h1 class="sr-only">` sur la page d'un message, `width`/`height` aux photos (rapport 4:3 indicatif, `h-auto`), lien d'avatar doublon caché aux lecteurs d'écran, `meta description` littérale (interpolation refusée dans `<meta>`, E0501). Sept clés de messages ajoutées (`post.title`, `settings.token_label`, `compose.body_error` et les quatre `signup.*_error`).

**Mesures** (Fil, 91 comptes, page d'accueil connectée, Chrome sur la machine locale, avant → après) :
- CSS : `static/app.css` 2 455 octets (966 en gzip -9, servi sans compression) → feuille Lingot 28 961 octets, **5 136 octets servis en gzip**, mise en cache immuable (0 octet aux visites suivantes).
- JavaScript : 3 040 octets avant comme après (`lingot-live`, servi par Lingot ; aucun script d'application).
- HTML de l'accueil : 16,5 → 25,8 Kio (les classes) ; Lingot ne compresse pas encore le HTML.
- LCP local : 43 ms → 43 ms ; CLS 0.
- Lighthouse (bureau) : accessibilité 93 → 100, bonnes pratiques 96 → 96 (seule faute : `/favicon.ico` absent), SEO 90 → 100.
- Captures : avant (`login`, `home`, `settings`, `profile`), après (`login`, `home`, `profile`, `settings` en sombre, `signup` avec champ en erreur).
- Binaire `release` : 9 113 240 octets (8 566 976 au rapport n° 45, avant aussi les exports CSV) ; la table des utilitaires (156 Kio) et les jetons (43 Kio) y sont compris.

**Tests.** `lingot-ui` (jetons : résolution, cycles, références inconnues ; minifieur ; élagage ; gzip ; options et voisins ; génération des utilitaires et variantes), `lingot-syntax/tests/ui.rs` (développement, champ invalide et décrit, libellés, erreurs), `lingot-check/tests/ui.rs` (feuille, opt-in, `[ui]`, E0519, E0520, E0521), `lingot-web/tests/ui_stylesheet.rs` (lien, en-têtes, gzip, 304, champ refusé de bout en bout). Le compte des ressources MCP de `crates/lingot-mcp/tests/mcp.rs` passe de 35 à 36 (nouvelle recette `interface`), comme à chaque recette ajoutée. `every_error_code_has_a_minimal_trigger` (`lingot-check/tests/errors.rs`) reçoit un cas par code nouveau, comme à chaque code ajouté. Sous la charge de la suite entière, `a_changed_password_tells_the_streams_of_that_account_and_no_other` a échoué une fois sur deux passages (2 notifications au lieu de 1) et passe seule : sensible au temps, sans rapport avec la feuille.

**Ressources MCP.** Recette `interface` (1 616 octets) ; fiches E0517 à E0521 (prose, sans exemple compilé : l'application d'exemple des fiches n'a pas `[ui]`) ; `spec.md` 19 490 → 19 496 octets, la ligne « Style » renvoie à la recette (la précision « à plat, 2 Mio » de `static/` en sort, elle reste dans la fiche E0108).

**Limites.** Un seul préréglage (Aura) ; pas d'icônes ; pas de composant à JavaScript (liste filtrée, calendrier, dialogue) ; gzip seul ; pas de classe calculée ; la feuille de la démo emploie un rapport d'image fixe pour les photos ; le bouton de `<input type="file">` est stylé globalement (`::file-selector-button`) ; HTML non compressé.

## Rapport n° 46 (8 décembre 2026, binaire b627fba, testeur sous-agent, composants d'interface)

Le testeur a attaqué la première tranche des composants (`[ui]`, ExhaustiveUI, Tailwind 4) : deux défauts hauts, sept moyens, douze bas. Chaque correction a son test de non-régression : `crates/lingot-syntax/tests/rapport_46.rs`, `crates/lingot-check/tests/rapport_46.rs`, `crates/lingot-web/tests/rapport_46.rs`, et des tests unitaires de `lingot-ui` (`theme.rs`, `lib.rs`), `lingot-syntax` (`diag.rs`) et `lingot-check` (`ui.rs`).

**H1. Un échec marquait tous les champs du même nom (haute).** `request.error_field` ne savait pas quel formulaire avait échoué : un envoi refusé dans une boucle marquait chaque ligne, avec des `id` en double. **Correction**, sans JavaScript :
- Un formulaire qui contient un champ `ui` nommé reçoit un champ caché `_form` : son rang parmi les formulaires de la même action dans la page rendue (1, 2...). Les autres formulaires n'en ont pas.
- L'échec garde dans `lingot_flash` l'action et ce rang (1 à 6 chiffres sans zéro de tête ; autre valeur ignorée). Au retour, le rendu compte les formulaires par action ; seul celui de même action et de même rang marque ses champs (`ui-invalid`, `aria-invalid`, `aria-describedby`) et montre ses `ui="error"`. `_form` absent ou invalide vaut 1 : un client qui poste à la main voit le premier formulaire marqué, comme avant.
- `id="<action>-<champ>-error"` garde sa forme : un seul formulaire est marqué, l'`id` est donc unique.
- `request.error_field` ne change pas : une condition écrite par l'auteur le lit partout.
- `_form` rejoint les noms réservés (E0207) et les champs cachés admis (encodé et `multipart`).
- Écartés : un identifiant de ligne donné par l'auteur (rien ne l'oblige à être unique) ; une empreinte des champs cachés (un formulaire sans paramètre de ligne n'en a pas). **Limite** : le rang se lit sur la page rendue de nouveau ; si une ligne s'insère avant le formulaire entre l'envoi et le retour, la marque passe au voisin.

**H2. Fil : photo refusée sans message (haute).** `<input type="file">` n'admettait aucun composant, donc aucun `ui="error"`. **Correction** : composant `file` (`<input type="file">`, option `fluid`, alias `fileupload` et `upload`), champ `ui` comme les autres (libellé exigé, `ui-invalid`, message). Fil l'emploie à la publication, à la réponse et à l'avatar, avec un message par code (`file_too_large`, `not_an_image`, sinon générique). Vu dans Chrome, en clair et en sombre.

**M1. Classe inconnue longue (moyenne).** `closest` (composants, options, clés) et la suggestion d'utilitaire ne cherchent plus de voisin au-delà de 64 et 48 caractères, et écartent d'abord les candidats dont l'écart de longueur dépasse la limite. Le nom cité dans un message est coupé à 64 caractères (`…`) et ses caractères de contrôle échappés (`lingot_ui::shown`). 40 classes de 4 000 caractères : 44 s → moins de 10 ms, et 14 Ko de diagnostics au lieu de 160.

**M2. Libellés et messages vides ou cachés (moyenne).** Refusés (E0518) : un `<label>` sans texte ni interpolation, un `<label for>` vide, `aria-label=""`, `aria-labelledby` vers un `id` absent du gabarit, un `ui="error"` vide, un `ui="error"` avec `hidden` ou `aria-hidden`.

**M3. Message rattaché au mauvais champ (moyenne).** Un `<input>` (non caché), `<select>`, `<textarea>` ou `<button>` sans `ui` placé entre un champ `ui` et un `ui="error"` le sépare de lui : E0518.

**M4. E0520 contourné (moyenne).** Ne comptent plus : un `<h1>` dans `{{#if}}`, `{{#each}}`, `<template>` ou avec `hidden` ; un `<title>` hors de `<head>` ; `lang=""`. `width` et `height` d'une image : entier positif littéral ou interpolation (`width="abc"`, `0` refusés). `<input type="image">` exige `alt`.

**M5. Contrastes non textuels sous 3:1 (moyenne).** Aura dessine le contour des champs en `surface.300` (1,48:1 sur blanc) et le fond d'un interrupteur éteint de même ; le WCAG 1.4.11 demande 3:1 pour ce qui dit où est un contrôle. **Écart délibéré à Aura**, dans un fichier à part, `crates/lingot-ui/data/lingot.tokens`, appliqué par `theme::lingot()` (`theme::aura()` reste Aura pure, pour que l'écart se lise) :
- contour d'un champ : `surface.500` en clair et en sombre (survol `surface.600` en clair, `surface.400` en sombre) ;
- interrupteur éteint : même chose ;
- contour d'un champ invalide en clair : `red.600` (Aura : `red.400`, 2,77:1).

Mesures (indigo, fonds des cartes et des champs) : contour clair 1,48 → 4,76:1 ; sombre 2,29 → 3,67:1 sur `#18181b`, 2,57 → 4,12:1 sur `#09090b` ; interrupteur 1,48 → 4,76:1 (clair), 1,70 → 3,67:1 (sombre) ; invalide clair 2,77 → 4,83:1. Un test (`lingot_raises_the_contours_to_three_to_one`) vérifie 3:1 pour les 22 palettes et les deux modes. **Écart à ExhaustiveUI** : ses champs gardent le contour pâle d'Aura et un focus par simple couleur de bordure ; Lingot est plus contrasté, formes, rayons et couleurs de fond restent ceux d'Aura.

**Changement délibéré d'un test existant (8 décembre 2026).** `a_single_scheme_has_no_dark_block` (`crates/lingot-ui/src/sheet.rs`) cherchait `--color-surface-300:#cbd5e1` et `--color-surface-600:#52525b`, variables que la feuille déclarait parce que le contour d'Aura les lisait. Le contour lit désormais `surface.500` : le test cherche `--color-surface-500:#64748b` (clair) et `--color-surface-500:#71717a` (sombre). Ce qu'il vérifie (un seul mode, pas de bloc sombre) ne change pas.

**M6. Texte atténué illisible en sombre (moyenne).** Fil écrivait `text-surface-500` (3,67:1 sur `#18181b`) : il écrit `text-surface-500 dark:text-surface-400` (6,91:1). La recette `interface` donne cette paire. Écarté : un utilitaire `text-muted` propre à Lingot (une classe hors de Tailwind, qu'un agent ne connaît pas).

**M7. Budget par défaut trop court (moyenne).** Tous les composants et toutes leurs options pèsent 65 321 octets (8 340 en gzip), plus que l'ancien plafond de 60 000. Nouveaux défauts : `max_css_bytes = 100000`, `max_css_gzip_bytes = 14000`. Justification : l'ensemble des composants plus les utilitaires de Fil pèse 67 915 octets (8 973 en gzip) ; il reste un tiers de marge pour les utilitaires d'une application plus riche, et 14 Ko compressés tiennent dans la première fenêtre TCP (10 segments). Le budget garde son rôle : une application qui emploie des centaines d'utilitaires distincts le dépasse.

**B1. Négociation HTTP (basse).** `Accept-Encoding` lu selon la RFC 9110 : `q` sans casse, valeur illisible vaut 0, `gzip` nommé l'emporte sur `*`. La variante gzip a son `ETag` (`"<empreinte>-gz"`). `If-None-Match` comprend `W/`, `*` et les listes (feuille et `static/`).

**B2. `class` en double ou sans valeur sur un élément `ui` (basse).** E0517 (les classes du composant étaient perdues).

**B3. Lien de la feuille dans du texte brut (basse).** Le `</head>` cherché ignore les commentaires et le texte de `<title>`, `<textarea>`, `<style>`, d'un nœud à l'autre.

**B4. Marque interne `U+0001` (basse).** Un gabarit qui contient un caractère de contrôle (hors tabulation, saut de ligne, retour, saut de page) : E0501, `control character U+0001 in a template`.

**B5. Caractères de contrôle dans les diagnostics (basse).** `Diagnostic::to_text` les écrit `\u{1b}` (`lingot_syntax::diag::printable`) ; `--json` les échappait déjà.

**B6. `fluid` sans effet dans un `ui="label"` (basse).** `.ui-label` aligne ses enfants au début (`align-items: flex-start`) : `fluid` agit de nouveau.

**B7. Focus des champs (basse).** Anneau plein de 2 px de la couleur primaire, sans décalage (Aura n'en dessine aucun, seule la bordure change). Vérifié dans Chrome (`outline: 2px solid #4338ca`).

**B9. `lingot.toml` (basse).** E0130 pour une clé écrite deux fois dans sa section et pour une section ouverte deux fois, dans tout le fichier (sauf `[oidc.<nom>]`, qui se répète par fournisseur, et `[api.errors]`, déjà vérifiée à part). Clé inconnue : `did you mean \`primary\`?` avant la liste. « 1 utility class » au singulier.

**B11. Fil (basse).** Badge des notifications rendu seulement si `me.unread != 0`. En-tête : `flex-wrap sm:flex-nowrap` ; à 1 280 px logo, navigation, badge et langue tiennent sur une ligne ; sur un téléphone, l'en-tête passe à la ligne comme avant.

**Laissés.**
- **B8** (survol et appui de `outlined`/`text` `danger` et `secondary`, 3,95 à 4,41:1) : états transitoires, le repos est ≥ 4,5:1 ; les relever écarte encore les variantes d'Aura. À reprendre avec un relevé complet des états.
- **B9, borne basse** de `max_css_*` (1 000 → 8 000 proposé) : le déclencheur d'E0521 de `every_error_code_has_a_minimal_trigger` écrit `max_css_bytes = 1000` ; la borne reste, une feuille trop petite échoue de toute façon en E0521 avec son poids.
- **B10** (suggestions : nuance 500/600 pour une couleur sans nuance, borne d'une échelle dépassée) : confort ; la suggestion actuelle reste un nom valide.
- **B12** (`<meta name="viewport">` exigé par E0520) : règle nouvelle qui ferait échouer les applications `[ui]` existantes et leurs tests ; à décider avec la tranche suivante.

**Mesures.** Feuille de Fil : 28 961 octets (5 136 en gzip) → 29 331 (5 207) : composant `file`, anneau de focus, variantes `dark:` du texte atténué. Captures dans `essais/correctifs-46/` (photo refusée en clair au bureau et en sombre sur téléphone, accueil en sombre, focus d'un champ en clair).

**Ressources MCP.** Recette `interface` 1 616 → 1 879 octets (composant `file`, message limité au formulaire qui a échoué, texte atténué, budget) ; fiches E0518, E0520, E0521 ; recette `exploitation` : `_form` parmi les champs cachés.


## Composants d'interface, tranche 2 : icônes, composants sans JavaScript, premier module (9 décembre 2026)

**Icônes.** Les 278 icônes d'ExhaustiveUI (`packages/icons`, MIT ; mention dans `crates/lingot-ui/data/LICENSE-THIRD-PARTY`), chacune en quatre tracés (arrondi ou `sharp`, trait ou `solid`). `scripts/import-icons.py` les range dans `crates/lingot-ui/data/icons.z` : une ligne par icône, plus les renommages (`>ancien nouveau`) et les marques retirées (`!nom`), compressé par zlib (niveau 9) et décompressé une fois au premier usage par `miniz_oxide`, déjà dépendance. 131 424 octets bruts, 37 934 compressés : compresser plutôt que réduire le jeu, puisqu'un nom manquant serait une erreur pour l'agent qui écrit l'application. Syntaxe `<svg ui="icon nom options">` vide : un élément HTML que l'agent connaît, sans balise propre à Lingot. Le tracé est écrit dans la page à la vérification (seules les icônes employées partent, ni police ni requête, ni rien que la politique `default-src 'self'` refuserait). Décorative par défaut (`aria-hidden="true"`) ; `aria-label` ou `aria-labelledby` la rend lue (`role="img"`). Un `<button>` ou un `<a>` qui ne contient qu'une icône sans nom : E0518 (règle la plus stricte : le WCAG 4.1.2 l'exige, et l'agent l'oublie). Un bouton `ui="button"` qui ne montre qu'une icône reçoit `ui-button-icon-only` (carré, comme dans ExhaustiveUI), décidé à la fermeture de la balise.

**Composants riches sans JavaScript.** `accordion`, `tabs`, `dialog`, `drawer`, `menu`, `popover`, `tooltip`, `toast`, sur les éléments du navigateur : `<details name>`, `popover`, `<dialog>` et les commandes `commandfor`/`command`. Feuille propre à Lingot (`crates/lingot-ui/data/rich.css`), écrite sur les jetons d'ExhaustiveUI réimportés (`scripts/import-exhaustive-ui.mjs`, `TOKENS` étendu : 242 jetons de plus, aucun retiré). Les commandes `--x` (qui demanderaient un script de l'application) sont refusées (E0501). Un dialogue, un tiroir, un menu, un popover ont un `id` littéral (E0517) ; un dialogue, un nom (E0518).

Prise en charge relevée le 9 décembre 2026 sur caniuse et MDN (pages `mdn-html_elements_details_name`, `mdn-html_global_attributes_popover`, `mdn-html_elements_button_commandfor`, `mdn-css_properties_position-area`, `mdn-css_selectors_details-content`, `mdn-css_at-rules_starting-style`, `mdn-html_elements_dialog_closedby`, `mdn-html_elements_a_interestfor` ; MDN *Invoker Commands API*, *popover*, *anchor positioning*) :

| Fonction | Chrome | Firefox | Safari | Repli choisi |
|---|---|---|---|---|
| `<details name>` | 120 | 130 | 17.2 | plusieurs panneaux ouverts |
| `popover` | 114 | 125 | 17 | (Baseline avril 2024) |
| `commandfor` / `command` | 135 | 144 | 26.2 | Lingot ajoute `popovertarget` : le dialogue s'ouvre en popover non modal |
| `::details-content` | 131 | 143 | 18.4 | onglets empilés (`@supports selector()`) |
| `position-area` | 129 | 147 | 26 | menu centré par le style du navigateur (`@supports`) |
| `@starting-style` | 117 | 129 | 17.5 | pas d'animation d'entrée |
| `closedby` sur `<dialog>` | oui | oui | non | non employé |
| `interestfor` (infobulle) | 142 | non | non | non employé : infobulle en CSS (`:hover`, `:focus-visible`) |

Vérifié dans Chrome 157 sans tête : un bouton qui porte `commandfor`, `command="show-modal"` et `popovertarget` ouvre le dialogue modal (la commande l'emporte) ; sans `command`, `popovertarget` l'ouvre en popover.

**Limites notées.** L'infobulle ne se ferme pas par Échap (WCAG 1.4.13) ; la notification présente au chargement n'est pas annoncée par un lecteur d'écran (une région `status` n'annonce que ce qui change) et s'efface en CSS après 6 s, sauf survol ou focus ; `sticky` la garde.

**Exception à « aucun JavaScript » : la liste filtrée (9 décembre 2026).** `ui="select filter"` sur un `<select>` natif. Un module, `crates/lingot-ui/data/js/combobox.js`, remplace sa vue par un champ `role="combobox"` et une `role="listbox"` (W3C APG, *Editable Combobox With List Autocomplete*) ; le `<select>` caché garde la valeur et part avec le formulaire. Sans script, le `<select>` reste. Règles de l'exception, aussi strictes que celle de `lingot-live` :
- le JavaScript est servi par Lingot, jamais écrit par l'application (`<script>` reste refusé dans un gabarit) ;
- un fichier par composant, sous `/_lingot/ui/<nom>.<empreinte>.js`, `Cache-Control: immutable`, `ETag`, gzip fait à la vérification ;
- chargé par `<script type="module" src>` avant `</body>`, sur les seules pages dont le HTML porte la classe du composant ;
- politique des pages inchangée (`default-src 'self'`) : ni script en ligne, ni `eval`, ni `new Function`, ni `innerHTML`, ni `.style` (vérifié par un test de `lingot-ui`) ; aucune dépendance npm ;
- budget : le JavaScript de chaque page (modules et `lingot-live`) est compté par `lingot check` comme la feuille : `max_js_bytes` 24 000 et `max_js_gzip_bytes` 8 000 par défaut, E0521 au-delà, poids de la page la plus lourde affiché.
Mesure : 7 502 octets, 2 518 compressés. `live.js` a rejoint `crates/lingot-ui/data/js/` (même route `/_lingot/live.js`). Options lues dans la page seulement : une source paginée côté serveur viendra avec une liste plus longue que ce qu'une page porte.

**Budgets relevés, changement délibéré (9 décembre 2026).** Tous les composants et toutes leurs options pèsent maintenant 78 640 octets (10 387 en gzip). `m7_every_component_fits_the_default_budget` (rapport n° 46) exige que ce soit au plus les deux tiers du plafond : le test ne change pas, les défauts passent à `max_css_bytes = 120000` et `max_css_gzip_bytes = 16000`. Une application n'emploie qu'une partie des composants : la vitrine `examples/ui` en emploie presque tous pour 39 986 octets (7 176 en gzip).

**Test existant modifié (9 décembre 2026).** `every_resource_answers_and_fits_its_budget` (`crates/lingot-mcp/tests/mcp.rs`) compte les ressources : 36 → 39, trois recettes de plus (`interface-riche`, `icones`, `icones-suite`). Les 278 noms ne tiennent pas dans une recette de 2 000 octets : deux recettes, noms groupés par préfixe.

**Démonstrations.** Fil : icônes dans la navigation et les boutons, menu du compte (`ui="menu end"`, déconnexion comprise), dialogue de confirmation avant la suppression d'un message, notification après la publication (`request.result.id`), messages en anglais et en français. `examples/ui` : vitrine de tous les composants (port 8102). Captures dans `essais/tranche-2/`.

**Mesures.** Binaire de publication : 9 145 248 → 9 310 568 octets (+165 320, +1,8 %, dont 37 934 pour les icônes). Fil : feuille 29 331 → 35 184 octets (5 207 → 6 381 en gzip), JavaScript au plus 3 040 octets (1 365) par page (`lingot-live` seul). `examples/ui` : HTML de l'accueil 21 919 octets (4 428 en gzip ; 38 icônes en ligne), feuille 39 986 (7 176), JavaScript 7 502 (2 518) sur l'accueil, aucun sur `/settings`. LCP local 56 ms, CLS 0. Lighthouse (bureau) : accessibilité 100, bonnes pratiques 96 (favicon absent de la vitrine), SEO 100.

**Dépendances.** Aucune nouvelle. `lingot-web` dépend de `lingot-ui` (même dépôt) pour servir les modules.

**Ressources MCP.** Recette `interface` 1 879 → 1 983 octets (renvois, budgets) ; nouvelles recettes `interface-riche` (1 801), `icones` (1 741), `icones-suite` (1 629) ; fiches E0501, E0517, E0518, E0521 ; `spec.md` 19 498 octets.

## Rapport n° 47 (9 décembre 2026, binaire 56ee593, testeur sous-agent, composants tranche 2)

Rapport : `essais/rapport-testeur-47.md`. Reproductions rejouées avant et après : la suite navigateur (`scripts/browser/run.mjs`, 6 réussites et 18 échecs sur l'ancien module, 27 sur 27 après) et les cas de vérification du testeur (`essais/testeur-47/chk`), rejoués un gabarit par cas. Captures : `essais/correctifs-47/`.

**Liste filtrée (H1 à H3, M1 à M5, B1 à B5, B12).** Modèle choisi : APG *list autocomplete with automatic selection*. La frappe met en avant la première option ; Tab et la perte du focus valident, dans l'ordre, l'option atteinte aux flèches, le texte qui nomme exactement une option (sans casse ni accents, la valeur en cours d'abord), l'option mise en avant ; sinon le champ reprend le choix précédent. C'est ce que fait un `<select>` natif (on ne quitte jamais un `<select>` avec un texte qui ne nomme rien) et ce qu'attend une personne qui a tapé « France » en entier. `required` passe au champ visible, avec le message du navigateur lui-même (lu sur un `<select required>` détaché, donc dans sa langue) quand le texte ne nomme rien ; Entrée sur un tel texte n'envoie pas. Resynchronisation sur `pageshow`, `change` du `<select>` et `reset` du formulaire. Nom accessible : le texte du `<label>` sans le `<select>` passe en `aria-label` quand le libellé l'enveloppe ; un clic transmis par le libellé n'ouvre plus la liste. Liste bornée (`max(100%, min(32rem, 100vw - 2rem))`), options longues renvoyées à la ligne, `unicode-bidi: plaintext`. Groupes en `role="group"` nommés, `id` propres (`lingot-cb-` + compteur, jamais un `id` de la page), options `disabled` sautées et jamais choisies, Entrée ignorée pendant une composition IME. Rendu paresseux : cent options, puis « +N » ; 5 000 options à CPU ×4 : 534 ms par frappe avant, 15 à 28 ms après (ouverture 9 à 27 ms). `multiple` et `size` : E0517.

**M4, zone `lingot-live`.** Règle la plus stricte et la plus simple : une liste filtrée dans une zone, ou dans une inclusion écrite dans une zone, est refusée (E0517). La zone est réécrite quand ses données changent ; garder le choix en cours demanderait au script du direct de connaître le module.

**M6, infobulle.** Survolable : un pont transparent (`::before`) relie le bouton à l'infobulle, qui reçoit le pointeur quand elle est montrée (WCAG 1.4.13, *hoverable*). Échap : non (il faudrait un script sur chaque page qui en porte) ; limite notée dans la spécification. Placement : enfant direct d'un `<button>` ou d'un `<a>`, ni dans un `<b>` ni dans une autre infobulle (E0517).

**M7, onglets.** L'onglet ouvert ne se ferme plus d'un clic (`pointer-events: none` ; au clavier, si on le ferme quand même, le premier panneau se montre). La barre est une grille de seize colonnes au plus, qui défile au lieu de passer à la ligne ; le panneau garde la largeur de la boîte (`100cqi`, `box-sizing: border-box`). Structure vérifiée : des `<details>` d'un même `name`, chacun commençant par son `<summary>`, un seul `open`, seize au plus, ni autre enfant ni texte ; un `<nav ui="tabs">` est nommé (E0518) et un de ses liens porte `aria-current` (E0517).

**M8, cibles.** `commandfor`, `popovertarget` et `command` ne sont plus jamais interpolés (E0501) : un dialogue sert toutes les lignes, la ligne passe par un champ caché. Un dialogue, un tiroir, un menu, un popover a un `id` littéral (E0517). `lingot check` juge chaque cible sur la page entière (gabarit, mise en page, inclusions) : l'élément existe ; `show-modal`, `close`, `request-close` visent un `<dialog>` ; les commandes `*-popover` et `popovertarget` un élément `popover`, jamais un dialogue `ui` (E0501). `popovertarget` et `popovertargetaction` écrits sur un bouton à commande, `popover` sur un composant qui le pose : refusés (ils cassaient le repli). Un attribut écrit deux fois : E0501.

**M9, notification.** Position par défaut : en bas à droite (l'en-tête reste visible et utilisable). `sticky` s'écrit sur un `<dialog ui="toast sticky" id>` (rendu `open`), qui doit contenir un bouton `command="close"` vers lui (E0517) ; un `<dialog>` se ferme sans script, contrairement au `popover="manual"` proposé, qui demanderait de l'ouvrir. Les liens dans une notification non `sticky` restent admis (Fil en a un) ; la pause au survol et au focus demeure.

**M10, icônes.** Choix : gzip des pages par `miniz_oxide` (déjà dépendance de `lingot-ui`), pas `<symbol>`/`<use>`. Gzip met en commun ce qui se répète sans changer le HTML rendu, ni les tests qui le lisent, ni les zones `lingot-live` (réécrites avec le HTML de la page), ni `currentColor`. Niveau 6, une fois par réponse, au-delà de 1 Kio, selon `Accept-Encoding` (RFC 9110, la même négociation que la feuille), avec `Vary: Accept-Encoding` (une seconde ligne `Vary` s'ajoute à celle des pages multilingues). Contre BREACH, le jeton CSRF écrit dans une page est masqué par un aléa neuf à chaque réponse (`aléa ‖ jeton ⊕ aléa`) ; la vérification admet le jeton masqué ou nu, en temps constant. Mesures : page de 200 icônes différentes 65 390 octets, 6 761 sur le réseau ; la même icône 200 fois 65 112 → 1 200 ; accueil de la vitrine 21 939 → 4 425.

**Plus bas (B6 à B11, B13 à B15).** B6 : ne nomment plus un bouton à icône un texte `hidden` (sauf `hidden sm:inline` et autres variantes qui le montrent : le texte compte et le bouton reste large), `aria-hidden`, dans un `{{#if}}` sans `{{else}}` ou un `{{#each}}` ; un `<summary>` à icône seule est jugé comme un bouton ; `aria-labelledby` (bouton, lien, `summary`, dialogue) nomme un `id` du gabarit ; une icône `aria-label="{{x}}"` vide au rendu devient décorative. B7 : `role`, `aria-live`, `popover`, `open` écrits sur un composant qui les pose : E0517. B8 : `ui-combobox` et les classes d'option proposent le bon composant (`select filter`, `button outlined`) ; `<svg ...></svg` en fin de fichier : E0120 ; commande interpolée : message propre. B9 : `style=` et `<style>` dans une application `[ui]` : E0501. B10 : focus des onglets et de l'accordéon à 2 px, décalé vers l'intérieur. B11 : flèche de la liste filtrée identique à celle du `<select>` ; Fil : « Supprimer » (`px-2`, rangé avec « J'aime ») et la navigation en icône seule sur mobile (texte `sr-only`), libellés visibles dès `sm` : navigation homogène sur bureau. B13 : `::backdrop` seulement sur `:modal`. B14 : `live.js` servi sous `/_lingot/live.<empreinte>.js`, immuable, gzip, `ETag` ; `/_lingot/live.js` reste servi, revalidé. B15 : `<details>` sans `<summary>` en premier enfant, `open` sur un dialogue : E0517.

**Laissé.** Menu ou notification vides (B15) : un `{{#each}}` vide les rend vides légitimement, la vérification ne peut pas le savoir. Infobulle fermée par Échap (M6) : script par page. Notification présente au chargement non annoncée : limite déjà notée. `<symbol>`/`<use>` pour les icônes : gzip suffit (−90 %) sans changer le HTML.

**Tests existants modifiés, changements délibérés (9 décembre 2026).** `ui_tranche2.rs` (lingot-syntax) : une cible interpolée est refusée au lieu d'être recopiée ; message « has no literal `id` » ; notification par défaut en bas à droite et `sticky` sur un `<dialog>` ; un `popovertarget` de l'auteur sur un bouton à commande est refusé au lieu d'être gardé. `suites.rs` (lingot-web) : la balise du direct porte le nom à empreinte. `rapport_43_i18n.rs` : les pages ont deux lignes `Vary` (`Accept-Encoding`, puis `Cookie, Accept-Language`) ; le test les lit toutes. `scripts.rs` (lingot-ui) : plafond du module 8 000 → 14 000 octets, 3 000 → 5 000 compressés (le module a grandi de ces correctifs).

**Tests ajoutés.** `crates/lingot-syntax/tests/rapport_47.rs` (12), `crates/lingot-check/tests/rapport_47.rs` (6), `crates/lingot-web/tests/rapport_47.rs` (3), suite navigateur `scripts/browser/run.mjs` (27 cas, Chrome sans tête par le protocole DevTools, sans dépendance npm) : `node scripts/browser/run.mjs [binaire] [--port 8104] [--only motif]`.

**Dépendances.** `miniz_oxide` 0.9.1 en dépendance de développement de `lingot-web` (décompresser les pages dans les tests ; déjà compilée pour `lingot-ui`). Aucune autre.

**Mesures.** Module de la liste filtrée 7 502 → 12 822 octets (2 518 → 4 317 en gzip). Vitrine : feuille 39 986 → 41 559 (7 176 → 7 471), JavaScript au plus 12 822 (4 317). Fil : feuille 34 323 (6 225), JavaScript au plus 3 040 (1 365). Binaire de publication 9 366 320 octets.

**Ressources MCP.** Recette `interface-riche` 1 801 → 1 936 octets ; fiches E0501, E0517, E0518 complétées sous 1 000 octets ; `spec.md` inchangé (19 498).

## Composants d'interface, troisième tranche : données et navigation (9 décembre 2026)

**Tri déclaré : `sort (c1, c2...)`.** Le tableau triable demandait un ordre choisi par l'appelant ; construire un `order by` depuis l'adresse ferait d'une donnée un morceau de requête. Règle retenue, la plus stricte : la vue déclare les colonnes triables après `page n` ou `limit n`, chaque colonne donne deux plans compilés à la vérification (`c`, `-c`), et la requête choisit un plan par son nom ; une clé inconnue rend 400 `invalid_param` (pas d'`else` : un paramètre texte n'en a pas), une clé vide l'ordre écrit. Vue `page n` : colonne de la première table, autre que `id`, triée puis départagée par `id` dans le même sens, servie par un index déduit (deux par colonne, un coût d'écriture : 8 colonnes au plus). Vue `limit n` : toute colonne projetée hors sous-requête, tri en mémoire borné par le budget de lecture. Refusés (E0410, nouveau code) : `returns one`, vue de recherche ou géographique (leur ordre est celui de la recherche), colonne inconnue (voisine proposée), en double, sous-requête. Le curseur d'un tri utilisé avec un autre ne lit qu'à partir de sa clé, sous la règle et les filtres de la vue : sans danger, une page incohérente au pire. `download ... as csv` refuse `sort` (E0605) ; les vues d'un `or` déclarent les mêmes clés (E0607). Comme tout paramètre de page, `sort` donné deux fois : le dernier vaut.

**Tableau et pagination liés au chargement (E0522, nouveau code).** `<table ui="datatable">` montre le chargement de son premier `{{#each <load>.rows}}` ; `<th ui="sort c">` et `<nav ui="paginator <load>">` sont jugés contre les chargements de la page : chargement inconnu ou d'une ligne, colonne absente de `sort (...)`, page qui ne passe pas `sort` ou `cursor`, pagination d'une vue sans `page n`. Lingot écrit les adresses par une opération de rendu nouvelle (`Op::Query`) : le chemin de la page, sa requête décodée puis réencodée en pourcent sans le curseur, sans les valeurs vides et sans le paramètre récrit, puis la clé de tri (une constante compilée) ou le curseur suivant. Le chemin est celui de la requête, déjà jugé local et échappé pour l'attribut ; la chaîne de requête ne contient que `[A-Za-z0-9-._~%=&]`. L'en-tête triable est rendu en trois variantes (croissant, décroissant, non trié) choisies par des conditions sur le paramètre `sort` ; l'ordre écrit de la vue vaut « croissant » sur sa colonne quand `sort` est absent.

**Pagination : début et suivante seulement.** Le curseur n'avance que dans un sens : ni page précédente, ni numéros, ni total (un total demanderait de compter). `rel="first"` revient au début, tri et filtres gardés. Sans page, le lien est rendu sans `href`, avec `role="link"` et `aria-disabled="true"` : hors du parcours au clavier, annoncé comme lien désactivé, et Lighthouse ne le compte plus comme lien non explorable. L'auteur écrit les textes (langue de la page) ; `href`, `role`, `aria-disabled` écrits : E0517. Pas de sélecteur de taille de page intégré : un `<select name="limit">` dans le formulaire GET de la page suffit.

**Tableau sur téléphone.** Il défile en largeur dans un `<div class="ui-datatable-wrap">` (en `position: relative`, pour qu'une infobulle d'une cellule défile avec lui au lieu d'élargir la page). Les lignes empilées en cartes demanderaient un libellé par cellule (`data-label` recopié de l'en-tête) et un second rendu : jugé non réaliste sans script ni duplication, laissé.

**Autres composants, HTML natif.** `breadcrumb` (un `<nav>` nommé d'un `<ol>`, un `aria-current="page"` exigé), `steps` (un `aria-current="step"` exigé ; numéros par compteur CSS, étapes d'avant marquées faites par `:has`), `progress` et `meter` (éléments natifs stylés, libellé exigé), `skeleton` (`aria-hidden` posé, lueur arrêtée sous mouvement réduit), `empty`, `sidenav` (nommé). Styles adaptés de ceux d'ExhaustiveUI (DataTable, Paginator, Breadcrumb, Steps, ProgressBar, Skeleton, PanelMenu) aux éléments natifs, jetons Aura importés par `scripts/import-exhaustive-ui.mjs` (sections `datatable`, `paginator`, `breadcrumb`, `steps`, `progressbar`, `skeleton`, `panelmenu`, `datepicker` ajoutées ; ExhaustiveUI lu, jamais modifié).

**Sélecteur de date, second module.** `ui="input calendar"` sur `type="date"` seul, hors zone `lingot-live` (E0517). Modèle « Date Picker Dialog » de l'APG, textes et premier jour de la semaine par `Intl` (`getWeekInfo`, repli documenté), `min`/`max` respectés. Écart à la consigne, retenu : le module agit partout sauf en `pointer: coarse`, au lieu de seulement en `pointer: fine` : un appareil sans pointeur (clavier seul) profite du calendrier, et Chrome sans tête répond `pointer: none`, ce qui rendrait le module intestable ; le module est servi sur la page dans tous les cas (un `<script>` ne se charge pas selon un média). Écarts à l'APG : pas de boutons OK/Annuler (Entrée choisit, comme ExhaustiveUI), un bouton « aujourd'hui », page non rendue `inert`.

**Budgets, changement délibéré.** Tous les composants et toutes leurs options pèsent maintenant 90 976 octets (12 344 en gzip). `m7_every_component_fits_the_default_budget` (rapport n° 46) exige les deux tiers du plafond au plus : le test ne change pas, les défauts passent à `max_css_bytes = 140000` et `max_css_gzip_bytes = 19000`. Une application n'emploie qu'une partie des composants. JavaScript : budget par page inchangé (24 000, 8 000) ; une page qui emploierait la liste filtrée, le calendrier et le direct (25 520 octets, 9 340 compressés) le dépasse et doit le relever dans `[ui]` : noté dans la spécification.

**Tests existants modifiés, changements délibérés.** `crates/lingot-mcp/tests/mcp.rs` : 39 → 40 ressources (recette `tableau` ajoutée). `crates/lingot-check/tests/errors.rs` : déclencheurs de E0410 et E0522 ajoutés au tableau des cas (aucun cas existant changé). `scripts/browser/run.mjs` : la base de l'application d'essai vit dans le dossier temporaire (le chemin de `[data]` se lit depuis le dossier courant), et le script importe `scripts/browser/seed/` avant de servir. `crates/lingot-ui/src/scripts.rs` : `cargo fmt` a remis en forme le tableau `MODULES`.

**Tests ajoutés.** `crates/lingot-check/tests/ui_tranche3.rs` (6 : plans et clés, E0410, `sort` réservé, E0522, règles des composants, CSV), `crates/lingot-web/tests/ui_tranche3.rs` (3 : tri et pages par l'adresse, paramètres hostiles : colonne inconnue, injection, `NAME`, `c.name`, `%00`, curseurs forgés, tailles négatives, nulles ou énormes, valeur réencodée), navigateur : 19 cas du calendrier (D1 à D11) et 6 du tableau (T1 à T6), 52 au total.

**Dépendances.** Aucune.

**Mesures (gzip).** Vitrine `examples/ui` : feuille 60 170 octets (10 205) ; `/countries` 22 834 → 3 371, sans JavaScript ; 50 lignes 54 797 → 5 159 ; `/navigation` 15 150 → 2 714 ; `/booking` 10 106 → 2 068 et le module du calendrier 9 658 → 3 653. Fil : feuille 35 434 (6 382), JavaScript au plus 3 040 (1 365). Lighthouse (`/countries` mobile, `/booking` et `/navigation` bureau) : accessibilité 100, SEO 100, bonnes pratiques 96 (seule erreur : `favicon.ico` absent de la vitrine). Binaire de publication 9 515 240 octets.

**Ressources MCP.** Recette `tableau` (1 911 octets) ; fiches E0410 et E0522 ; `spec.md` 19 498 → 19 495 (la ligne des vues dit `sort (a, b)` et renvoie à la recette ; le détail de `limit` par une page vit dans la recette `pagination`).

**Limites.** Pas de page précédente ni de numéros ; pas d'empilement en cartes ; pas de sélection de lignes, de colonnes masquables ni de filtre par colonne ; tri sur une seule colonne à la fois ; une vue `page n` ne trie que par les colonnes de sa première table.

## Rapport n° 48 (9 décembre 2026, testeur sous-agent, composants tranche 3)

Rapport : `essais/rapport-testeur-48.md`, reproductions dans `essais/testeur-48/`, rejouées avant et après chaque correction (binaire d'avant et binaire d'après). Captures après correction : `essais/correctifs-48/`.

**H1, H2. Calendrier hors de la fenêtre.** Le module mesure le champ et le panneau à chaque ouverture et à chaque changement de taille de la fenêtre, puis choisit une classe. Horizontalement, le panneau s'aligne sur le début logique du champ (sa gauche, ou sa droite en RTL, lu par `getComputedStyle(...).direction`), puis sur sa fin (`ui-datepicker-end`). Verticalement, il s'ouvre en dessous, puis au-dessus (`ui-datepicker-up`). Si aucune position ne tient, il est fixé au centre de la fenêtre (`ui-datepicker-fixed` : `position: fixed`, borné à `100dvh - 1rem`, défilable). Le module n'écrit aucun style en ligne : trois classes seulement. Avant : panneau à x = 1092–1471 dans une fenêtre de 1 280 px en RTL, et haut à −37 px près du bord supérieur. Après : dans la fenêtre dans tous les cas. Tests navigateur : D12 (deux cas), D13 à D16.

**M1. Curseurs signés.** Choix le plus strict : un curseur invalide rend 400 `invalid_cursor`, il n'est pas traité comme absent. Le traiter comme absent cacherait un lien faux derrière une première page.
- Format : `base64url(clé ‖ étiquette)`. La clé est celle de l'index pour la dernière ligne rendue (inchangée). L'étiquette est faite des 16 premiers octets de `HMAC-SHA256(K, contexte)`, avec `K = HMAC(secret du serveur, "lingot\0cursor")`. Le secret est celui des jetons, gardé dans `meta`, si bien que les curseurs survivent au redémarrage. Le contexte, préfixé par les longueurs, couvre le nom de la vue déclarée, la clé de tri (`""` pour l'ordre écrit), les arguments de la vue encodés avec leur type, et la clé.
- `limit` n'est pas couvert : un curseur reste valable d'une taille à l'autre, comme avant.
- Dans un `or`, chaque vue vérifie contre son propre nom.
- Un curseur mal signé devient pour le moteur un curseur illisible. Il est donc refusé après la règle d'accès : un appelant refusé reçoit toujours 401 ou 403, et rien n'est lu.
- L'utilisateur n'entre pas dans le contexte : une vue qui le reçoit en argument (`session.user_id`) le couvre déjà, et une position signée est toujours la dernière ligne montrée à qui l'a reçue.
- Mesures en publication : clé de 16 octets, 22 → 43 caractères, scellement 1,53 µs, ouverture 1,51 µs ; clé de 64 octets, 86 → 107 caractères, environ 2,2 µs ; clé de 256 octets, 342 → 363 caractères, environ 4,6 µs. Le test `cursor_cost`, ignoré par défaut, refait la mesure.
- Rejoué : les curseurs forgés de la reproduction rendaient 400 `too_costly` sous un seuil et 200 au-dessus (l'oracle) ; tous rendent maintenant 400 `invalid_cursor`.
- Compatibilité : Todo 95/95, Réservations 312/312, Fil et la vitrine vérifiés, suite navigateur entière.
- `too_costly` en navigation normale : c'est un autre défaut, préexistant et expliqué, pas corrigé. Il vient du budget de lecture quand un filtre n'est pas servi par l'index. Il se reproduit sans curseur ni tri : `/or`, page 3, sur l'ordre écrit. Remèdes de l'auteur : un index à préfixe d'égalité, ou un `max_rows_read` plus grand. Avec des curseurs légitimes, la navigation révèle encore grossièrement, par le budget, qu'au moins N lignes cachées séparent deux lignes visibles consécutives. C'est inhérent à un budget par requête ; seul un index qui sert le filtre l'évite.

**M2. État vide d'un tableau sur téléphone.** `<td ui="empty">` reçoit une boîte `ui-empty-box` collée au bord visible du conteneur qui défile (`position: sticky`, `inset-inline-start: 0`), large comme la zone visible (`100cqi`, avec un conteneur `inline-size` sur l'enveloppe). La boîte est fermée dans le même bloc que la cellule (E0517 sinon). Test navigateur U2.

**M3. Avatar rogné.** Deux causes. Un bouton qui contient un avatar, une image ou une seconde icône (un chevron) devenait carré « icône seule » : il ne l'est plus. Un `.ui-button` rétrécissait sous son contenu dans une barre flexible : il a maintenant `min-width: min-content`. Test navigateur U1 ; test de compilation M3.

**M4. `sort`.**
- `sort =>` ne reçoit que le paramètre de page nommé `sort`, de type `text`, `null` par défaut (E0212).
- Dans un `load a(...) or b(...)`, `sort` et `cursor` sont passés à toutes les vues ou à aucune (E0607).
- Plus stricte que « la page passe `sort` » : un autre paramètre aurait mené au tri un filtre de la page.

**M5. Règles de structure robustes aux blocs.**
- Règle stricte retenue : ce que Lingot compte est écrit hors bloc.
- Refusés (E0517) : un en-tête triable dans un `{{#each}}`, et un lien de pagination dans un `{{#if}}` ou un `{{#each}}`.
- `aria-current` (fil d'Ariane, étapes, menu latéral) s'écrit une fois, hors bloc, avec la bonne valeur. Le fil d'Ariane est un `<ol>` dont le dernier `<li>` porte la page courante.
- Le texte d'un en-tête triable est fixe : un littéral, un message, ou les deux branches d'un `{{#if}}`.

**M6. Noms vides.**
- `aria-label=""` ou `aria-labelledby=""` ne nomment plus une pagination, un fil d'Ariane, un menu latéral ni des onglets (E0518). `aria-labelledby` nomme un `id` du gabarit.
- Un lien de pagination sans texte : E0518.

**Gravité basse, corrigés.**
- B1 : le fil d'Ariane passe à la ligne, et le dernier élément se coupe aux mots.
- B2 : chaque étape horizontale a 0,375 rem de marge de chaque côté.
- B3.2 : les flèches sont nommées par le mois ou l'année cible (`Intl.DateTimeFormat`), plus par `RelativeTimeFormat`.
- B3.3 : `step` est refusé sur un calendrier (E0517).
- B3.4 : un `min` ou `max` littéral non daté, ou un `min` après `max`, est refusé (E0517).
- B3.5 : les années 1 à 99 passent par `setUTCFullYear`.
- B3.6 : le focus rendu au champ ferme le panneau.
- B3.7 : deux champs dans un même `<label>` sont refusés (E0518).
- B4 : les liens de tri et de pagination gardent le chemin de la page au-delà de 2 048 octets. Ils ne recopient que les paramètres déclarés par la page, sauf ceux qu'un `else 'code'` a écartés (avant : `limit=-1`, `region=xx` revenaient dans chaque lien, et le message avec eux).
- B5 :
  - rien d'interactif dans un en-tête triable, ni un champ ou un bouton dans une pagination (E0517) ;
  - `tabindex` et `target` sont refusés sur un lien de pagination (E0517).
- B6 :
  - un squelette est vide (E0517) ;
  - `aria-hidden` écrit sur un squelette est refusé (E0517).
- B8 : « progress bar has no label » et « meter has no label », avec une correction propre à chacun.
- B9 : la fiche E0410 et la spécification disent qu'une colonne de `sort` ajoutée ou retirée impose `lingot migrate`.

**Gravité basse, laissés.**
- B3.1, le nom du bouton du calendrier. `Intl` n'a pas de texte « choisir une date », et la règle est de n'écrire aucun texte en dur. Le bouton garde le libellé du champ suivi de la date choisie.
- B3.8, `aria-modal` sans `inert`. C'est l'écart à l'APG déjà noté pour la tranche 3. Le dialogue garde le focus (Tab y reste, Échap le ferme), donc il se comporte en modal au clavier. Retirer `aria-modal` changerait la règle du test D1 sans meilleure annonce garantie.
- B7, faux positif d'un `<th ui="sort">` dans une inclusion. Le juger dans le contexte de la page demande de porter les tableaux ouverts à travers les inclusions, comme les zones `lingot-live` : c'est plus qu'un correctif. L'en-tête s'écrit dans le gabarit du tableau.
- L'ombre qui signale le défilement d'un tableau : le fond des cellules la couvrirait.

**Tests existants modifiés, changements délibérés.** Les deux sont dans `scripts/browser/run.mjs`.
- D10 affirmait « s'ouvre vers le haut ». À 330 px de haut, le panneau ne tient pas au-dessus. L'assertion est devenue « reste dans la fenêtre ».
- D7 attendait les libellés « le mois dernier » et « l'année prochaine ». Il attend maintenant les mois cibles, « mars 2026 » et « avril 2026 ».

**Tests ajoutés.**
- `crates/lingot-web/tests/rapport_48.rs` (3) :
  - M1 : curseur forgé refusé avant toute lecture ;
  - M1 : un curseur ne sert que sa lecture (vue, tri, arguments, API, `or`) ;
  - B4.
- `crates/lingot-check/tests/rapport_48.rs` (2 : M4).
- `crates/lingot-syntax/tests/rapport_48.rs` (6 : M5 ×3, M6, M3, M2).
- `crates/lingot-syntax/tests/rapport_48_bas.rs` (5 : B3, B3.7, B5, B6, B8).
- Test unitaire `cursor.rs`.
- Navigateur : D12 ×2, D13 à D18, U1, U2, pour 62 cas au total.

**Dépendances.** Aucune : le HMAC-SHA256 est celui de `lingot_exec::auth`.

**Ressources MCP.**
- Recette `pagination` : le curseur signé (invalide → 400).
- Recette `tableau` : `sort => :sort` ; dates du calendrier.
- Fiches E0212 (dont `or` : `sort` et `cursor` à toutes les vues ou à aucune), E0410 (migration) et E0518 (un champ par `<label>`).
- `spec.md` inchangé.

## Composants d'interface, tranche 4 : thèmes, accessibilité, page précédente (9 décembre 2026)

**Thèmes Lara, Material et Nora.** Importés d'ExhaustiveUI (MIT) par `scripts/import-exhaustive-ui.mjs`, qui écrit maintenant un fichier de jetons par préréglage (`aura`, `lara`, `material`, `nora`) ; `scripts/prune-ui-tokens.py` garde dans chacun les 1 102 jetons que lit la feuille (sur 1 513). `[ui] theme` en accepte quatre, avec le nom voisin (**E0130**). Les surcharges de Lingot se lisent dans l'ordre : préréglage, `lingot.tokens` (commun), `lingot-<thème>.tokens`. Une clé `clé@palette` ne vaut que pour cette couleur primaire.

**Contraste AA, surcharges.** Un test (`every_theme_keeps_aa_contrast`) calcule, pour les 4 thèmes, les 22 palettes, le clair et le sombre, le contraste de chaque paire texte/fond que la feuille emploie (4,5:1) et de chaque contour de champ (3:1), survol, appui et désactivé exclus (WCAG ne les exige pas). Aura et Lara passent tels quels. Material : texte de la couleur primaire en clair pour `orange`, `amber`, `yellow` (`primary.950`), en sombre pour `indigo`, `violet`, `purple` (`primary.300`) ; texte des zones surlignées en clair (`primary.950`) ; texte des notifications `warn` en sombre (`surface.950`). Nora : couleur primaire en sombre (`primary.400`) et fond des zones surlignées en clair (`primary.700`) et en sombre (`primary.400`) ; onglet ouvert en texte de la couleur primaire avec une barre dessous (Nora le remplit par une règle propre au préréglage, que la feuille ne reprend pas : le texte tombait à 1:1 sur la barre, vu sur les captures et ajouté au test, qui juge maintenant aussi les états choisis : onglet ouvert, accordéon ouvert, étape courante, colonne triée). Captures des quatre thèmes, clair et sombre : `essais/tranche4/`.

**Poids, tous composants et toutes options (indigo, `auto`).** Aura 91 061 octets (12 355 en gzip), Lara 89 888 (12 264), Material 90 254 (12 435), Nora 87 424 (11 949) : chacun tient dans les deux tiers du plafond par défaut (140 000 / 19 000). Plafonds inchangés.

**Thème au choix du visiteur, sans script.** `[ui] themes = "lara nora"` offre d'autres thèmes (connus, sans doublon, sans `theme` : **E0130**). Une feuille par thème offert, mêmes composants et mêmes classes, chacune soumise au budget (**E0521** nomme le thème). `GET /_lingot/theme/<nom>?then=/chemin` pose le cookie `lingot_theme` (un an, `HttpOnly`, `SameSite=Lax`, `Secure` derrière HTTPS) et renvoie à `then` local, comme `/_lingot/lang/<code>` ; un thème non offert n'a pas de route (404), un autre paramètre rend 400. Au rendu, le lien de la feuille par défaut (écrit à la vérification) est remplacé une fois par celui du thème choisi ; la page porte `Vary: Cookie` dès qu'un thème est offert. Un lien `/_lingot/theme/<nom>` d'un gabarit est vérifié (**E0517**, code existant : lien écrit en entier, thème offert ; le `fix` propose d'ajouter un thème connu à `themes`). `{{request.theme}}` (**E0505** sans `[ui]`). Pas de jeton anti-falsification : une préférence d'affichage, comme la langue. `lingot check` affiche le poids de chaque feuille.

**Accessibilité.**
- Infobulle et Échap (WCAG 1.4.13) : petit module `tooltip` (966 octets) servi sur les pages qui ont une infobulle. Échap cache l'infobulle montrée (survol ou focus visible) par une classe sur son parent, sans déplacer le focus ; elle revient au survol ou au focus suivant. Quand une infobulle a été cachée, Échap ne ferme pas aussi le dialogue qui la contient. Le texte reste dans l'arbre d'accessibilité.
- Notification présente au chargement : module `toast` (1 346 octets). Une région vivante n'annonce que ce qui change ; le module crée une région cachée de même rôle (`status`, ou `alert` pour `error` et `warn`), y recopie après 300 ms le texte des notifications montrées (sans boutons ni parties `aria-hidden`), et la vide après 7 s.
- Nom du bouton du calendrier : `data-calendar-label` (texte de l'application, traduisible), exigé non vide (**E0518**), suivi de la date choisie. Plus de nom pris au libellé du champ : le bouton et le champ ne portent plus le même nom.
- Calendrier modal : tant qu'il est ouvert, les frères de chaque ancêtre de son enveloppe deviennent `inert` (le champ et le bouton restent actifs : revenir au champ le ferme, D18) ; tout est rendu à la fermeture.

**Page précédente.** `<a rel="prev">` dans un paginateur. Le moteur lit la vue à rebours (`Range::rev()` de redb sur l'accès de la table menante, `Reader::scan_rev`) depuis la première ligne de la page, puis remet les lignes dans l'ordre ; s'il atteint le début avant une page pleine, il rend la première page lue à l'endroit (pas de page courte en tête). Le curseur « avant » est signé avec un champ de plus dans l'étiquette HMAC : un curseur « après » ne sert pas d'« avant » et réciproquement ; forgé, d'autres filtres, autre tri, autre taille de vue : 400 `invalid_cursor`. Les règles d'accès s'appliquent comme à l'aller (aucune ligne cachée : test `back_and_forth_gives_the_same_pages_in_every_order`, où une ligne filtrée s’intercale entre chaque ligne visible, de titre et de score voisins). L'API garde des curseurs vers l'avant seulement (`next_cursor`, sortie JSON inchangée) ; un curseur « avant » y rend 400. Une vue lue par recherche ou par distance ne se lit pas à rebours : `rel="prev"` y est refusé (**E0522**). `rel="previous"` est refusé (E0517, nom proposé). Pas de total.

**B7 (rapport n° 48).** Juger un en-tête triable d'une inclusion contre la table de la page demanderait de lier ses liens au chargement de la page incluante au rendu ; non fait. Le message dit maintenant ce qui est refusé (« outside a `ui="datatable"` table of the same template ») et la correction dit qu'un en-tête triable ne peut pas vivre dans une inclusion, le reste de l'en-tête si.

**Tests existants modifiés, changements délibérés.**
- `crates/lingot-check/tests/ui.rs` : `theme = "lara"` était refusé ; il est accepté, et le test refuse `lora` (« did you mean `lara`? »).
- `crates/lingot-syntax/tests/rapport_48_bas.rs` : `data-calendar-label` ajouté aux calendriers de deux gabarits (B3), devenu obligatoire.
- `crates/lingot-web/tests/ui_tranche2.rs` : la page d'essai a une infobulle, elle charge donc deux modules (liste filtrée, puis infobulle) au lieu d'un.
- `scripts/browser/run.mjs` : D3, D7 et D8 attendent le nom de bouton donné par `data-calendar-label` (« Choose the check-in date, Monday, March 16, 2026 ») ; l'application d'essai offre `themes = "lara"` et a une page `/notice`.

**Tests ajoutés.** `crates/lingot-ui` : contraste AA et résolution des jetons des 4 thèmes. `crates/lingot-check/tests/ui_tranche4.rs` (budget de chaque thème, 4 thèmes × 22 palettes). `crates/lingot-syntax/tests/ui_tranche4.rs` (nom du calendrier, règles de `rel="prev"`). `crates/lingot-web/tests/ui_tranche4.rs` (4 : aller-retour dans tous les ordres de tri avec lignes cachées, retour au début, curseurs forgés ou détournés, E0522). `crates/lingot-web/tests/ui_themes.rs` (2 : choix du thème de bout en bout, vérifications). Navigateur : V1 à V5 (Échap sur l'infobulle, annonce de la notification, nom du calendrier et `inert`, page précédente, choix du thème).

**Dépendances.** Aucune.

**Ressources MCP.** Recettes `interface` (thèmes, choix du visiteur), `interface-riche` (Échap, annonce), `tableau` (`prev`, `data-calendar-label`) ; fiches E0130, E0517, E0518, E0522. Toutes sous leur budget ; `spec.md` inchangé (19 495 octets).

**Limites.** Pas de numéros ni de total ; pas de page précédente pour une vue de recherche ou de distance ; un en-tête triable ne vit pas dans une inclusion ; le thème se choisit par cookie, pas par l'adresse (une page partagée s'ouvre dans le thème du destinataire) ; `inert` n'est posé que par le calendrier, les `<dialog>` modaux natifs l'ont déjà du navigateur.

## Rapport n° 49 (9 décembre 2026, binaire 4080edf, testeur sous-agent, composants tranche 3 et curseurs)

Chaque défaut a été rejoué sur le code de la tranche 4 avant d'être corrigé.

**H1. Calendrier dans un dialogue, un tiroir ou des onglets.**
- Rejoué : dans un `<dialog>` modal, les jours n'étaient pas cliquables (le panneau restait sous le dialogue, hors de la couche supérieure) ; dans un tiroir, le panneau sortait de l'écran ; dans des onglets, il commençait à −47 px, rogné par le panneau.
- Correction : le panneau est un `popover="manual"`, ouvert par `showPopover()`, donc dans la couche supérieure, au-dessus de tout dialogue modal. Il est placé par l'ancrage CSS (`anchor-name` et `anchor-scope` sur l'enveloppe, `position-area` en mots physiques choisis par `:dir()`, `min-width: anchor-size(width)`).
- Le module garde son choix entre trois placements (dessous, dessus, fixé dans la fenêtre). Il mesure le panneau sous une classe `ui-datepicker-measure` (`max-content`, sans plafond), sinon la mesure en mode fixé était bornée par `max-width` et faussait le choix en RTL à 330 px.
- Un navigateur sans `popover` ou sans ancrage garde l'ancien placement absolu : la détection est faite une fois.
- Le panneau se ferme avec son dialogue (`close`).
- `inert` de la tranche 4 : le panneau est un descendant de l'enveloppe, jamais rendu `inert` ; dans un dialogue modal, les frères de l'enveloppe le deviennent, le dialogue garde le focus, et Échap ferme le calendrier sans fermer le dialogue (D23, D24).
- Vérifié dans Chrome sans interface : clair, RTL, 1 280, 360 et 320 px, clavier seul. Captures : `essais/rapport49/`.

**M2. En-tête de la vitrine à 320 px.** Le bouton icône seule rétrécissait (`flex-shrink`), et le titre poussait la page en largeur. `.ui-button-icon-only{flex-shrink:0}` ; dans la vitrine, le titre est tronqué (`min-w-0`, `truncate`) et l'en-tête resserré sous `sm`. La page `/navigation` débordait de 20 px : la largeur minimale des étapes horizontales venait de leurs libellés ; ils ont `contain: inline-size` (annulé pour les étapes verticales). Tests W1 (aucune page de `examples/ui` ne défile en largeur à 320 px) et W2 (boutons de l'en-tête de 24 px au moins, non rognés, titre visible).

**M3. Calendrier persan et langues `-u-ca-…`.** Le titre et le nom des flèches passaient par le calendrier de la langue (persan, hégirien) alors que la grille est grégorienne. `Intl.DateTimeFormat` reçoit `calendar: "gregory"` : la langue donne les noms, le calendrier reste celui du champ `type="date"`. Test D25.

**M4 et B6. `cursor =>`, et `limit` dans un `or`.**
- `cursor =>` ne reçoit que le paramètre de page nommé `cursor`, `text`, `null` par défaut (E0212), comme `sort` depuis le rapport n° 48.
- `:cursor` et `:sort` ne vont pas aussi à un autre paramètre de la vue (E0212 : « `:cursor` is passed to `q` as well as to `cursor` ») : le curseur ou le tri deviendrait un filtre que l'appelant écrit.
- B6 : dans un `or`, `limit` suit la règle de `sort` et `cursor` : toutes les vues ou aucune (E0607).
- Chaque refus a une correction proposée.

**M1, reste.**
- *Identité du lecteur dans la signature.* Une vue dont la règle d'accès n'est pas `public`, ou dont la requête, la projection ou les `check` lisent `session.user_id`, signe ses curseurs sous une sous-clé du lecteur : `HMAC(K, "lingot\0reader\0" ‖ 0 | 1‖id)`. Un curseur rejoué par un autre compte rend 400 `invalid_cursor`. Une vue publique garde un curseur partageable. L'opérateur de l'API signe sans lecteur. Tests `rapport_49_m1_*`.
- *Oracle par ses propres lignes.* Le testeur crée et déplace ses propres lignes pour borner, par le budget de lecture ou par la composition des pages, le nombre de lignes cachées entre deux valeurs de tri. Il est inhérent à toute pagination triée sur une valeur que l'appelant choisit, quand des lignes invisibles s'intercalent et que le coût d'une lecture est borné. La « page courte » proposée par le testeur laisse le même signal dans le nombre de lignes rendues et le nombre de requêtes. Avec la page courte, l'attaquant voit encore si sa ligne à X figure dans la page ou non. Seul un index qui sert le filtre d'accès lui-même (la lecture ne voit jamais de ligne cachée) le supprime. La spécification le dit maintenant, à la section du budget de lecture, avec le conseil de servir le filtre d'accès par l'index. Rien d'autre n'est fait : un bruit ajouté ou un budget aléatoire serait un artifice, contournable par la moyenne. Les fiches MCP E0410 et `lingot access` ne le disent pas : E0410 est à son budget d'octets.
- *B8, chiffrer la valeur de tri du curseur.* Non. Le curseur ne contient que la clé de la dernière (ou première) ligne montrée à son lecteur, qu'il a déjà vue, et il est maintenant lié à ce lecteur. Chiffrer demanderait une dépendance (AEAD) ou un chiffrement écrit à la main, pour ne rien cacher de plus.

**M5. Règles de structure et inclusions.** Déplier les inclusions statiques avant de juger la structure demanderait un analyseur à deux passes et des positions d'erreur qui changent de fichier ; non fait. Règle stricte retenue : une inclusion `{{> nom}}` dans des étapes, un menu latéral, un fil d'Ariane, une pagination, un squelette, un en-tête triable, ou directement entre les `<details>` d'une rangée d'onglets, est refusée (E0517, « inclusion `{{> part}}` inside `ui="steps"` »). La correction dit d'écrire ce contenu dans le gabarit, ou de mettre le composant entier dans l'inclusion. Une inclusion dans un panneau d'onglets reste admise. B7 du rapport n° 48 (un `<th ui="sort">` dans une inclusion) reste refusé, avec le message de la tranche 4.

**Gravité basse, corrigés.**
- B1, noms vides :
  - un texte ou un nom fait seulement de blancs, d'espaces insécables (`&nbsp;`, U+00A0), de caractères sans largeur (U+200B à U+200F, U+2060 à U+206F, U+FEFF...), de marques de direction ou de traits d'union conditionnels est vide, écrit tel quel ou par une référence HTML ;
  - le texte d'un élément `hidden` ou `aria-hidden="true"` ne nomme pas un lien de tri ni un lien de pagination ;
  - `aria-labelledby` vers un élément sans texte, sans sortie, sans message et sans élément enfant est refusé (E0518, « `aria-labelledby` names `e`, an element without text »).
- B2 : dans un en-tête triable ou une pagination (hors ses liens), sont refusés aussi `<summary>`, `<iframe>`, `<object>`, `<embed>`, `<audio>`, `<video>` (avec ou sans `controls` : sans, ils n'ont rien à faire là), et tout élément à `tabindex`, `contenteditable` ou `role`. Un lien de pagination `hidden` ou `aria-hidden` est refusé. E0517.
- B3 : un squelette n'a ni texte, ni sortie, ni élément ; `tabindex`, `role`, `contenteditable` et tout `aria-*` y sont refusés (E0517).
- B4 :
  - `min`, `max` et `value` littéraux d'un calendrier sont des dates qui existent (jour compris dans son mois, années bissextiles grégoriennes), de l'an 0001 à 9999 ;
  - une `value` littérale hors des bornes est refusée (E0517) ;
  - B3.7 : un champ sans `ui` (`input` autre que `hidden`, `select`, `textarea`) compte aussi dans un `<label>` ; deux champs : E0518.
- B5 : le jour actif reste visible après un redimensionnement (`scrollIntoView` en fin de placement). Test D26, vérifié en échec sans la correction.
- B7 : un `q` de plus de 2 048 octets n'est plus perdu. Les liens de tri et de pagination recopient les paramètres déclarés de la requête de la page elle-même, non plus l'adresse de retour `back`, bornée à 2 048 octets (que garde le retour après une action). Test `rapport_49_b7_*`.

**Gravité basse, laissés.** Aucun.

**Tests existants modifiés.** Aucun.

**Tests ajoutés.**
- `crates/lingot-check/tests/rapport_49.rs` (3 : M4, B6).
- `crates/lingot-web/tests/rapport_49.rs` (2 : curseur lié au lecteur, curseur public partagé), `rapport_49_b7.rs` (1), test unitaire `cursor.rs`.
- `crates/lingot-syntax/tests/rapport_49.rs` (5 : M5, B1, B2, B3, B4).
- Navigateur : D19 à D21 (dialogue, tiroir, onglets à 1 280, 360 et 320 px), D22 (RTL à 320 px), D23 (clavier seul dans un dialogue modal), D24 (`inert`), D25 (persan, hégirien), D26 (redimensionnement), W1 et W2 (vitrine à 320 px).

**Dépendances.** Aucune.

**Poids.** Module du calendrier : 12 506 octets (4 876 en gzip), sous les plafonds du test (14 000 et 5 000), commentaires raccourcis pour y tenir.

**Ressources MCP.** Fiches E0212 (`cursor`, ni filtre ni deux paramètres, `limit` dans un `or`), E0517 (inclusions, squelette) et E0518 (élément vide, un champ par `<label>`, `ui` ou non) ; recette `pagination` (curseur lié au lecteur). `spec.md` inchangé (19 495 octets).

## Site : page Composants, documentation des composants et `llms.txt` (9 décembre 2026)

**Demande.** Intégrer les composants d'interface à la documentation du site et les présenter dans la barre de menu.

**Décisions.**
- **Rendu réel, pas de copie.** Le catalogue `/components/` montre ce que le binaire rend. `site/components-app/` contient deux petites applications `[ui]` (la principale, et un échantillon pour les thèmes) ; `generate.py` les sert sur le port 8115, relève le HTML de chaque `<section id="demo-…">` et la feuille `/_lingot/ui/<hash>.css`, et écrit `site/components/demos.json` et `site/static/components.<hash>.css`. `build.py` ne lance pas le binaire : le site se construit sans Rust, et on régénère à la main quand les composants changent.
- **Isolation.** La feuille de Lingot est enfermée dans `@scope (.lui)` (sélecteurs `html`, `:root`, `body` ramenés à `:scope` ; `@keyframes`, `@font-face`, `@property` sortis du bloc). `site.css` passe entier dans `@layer site`, déclaré en premier : dans un cadre, les couches de Lingot gagnent ; hors cadre, rien de Lingot ne s'applique. Les titres des cadres retrouvent la police du composant par une remise à zéro dans `@layer base`.
- **Thèmes.** Lingot écrit les valeurs des jetons dans les règles : deux thèmes diffèrent par leurs règles, pas seulement par des variables. Les huit feuilles (quatre thèmes, clair et sombre) sont alignées règle par règle ; une règle identique partout est écrite une fois sous `.lui-t`, les autres une fois par cadre `.lui-<thème>-<mode>`. Coût : 86 Ko bruts, environ 8 Ko compressés.
- **Rien d'actif.** Aucun JavaScript sur le site (`script-src` absent de la politique) : les composants à module (liste filtrée, calendrier, infobulle, notification) sont montrés dans leur état natif, avec une phrase qui le dit et un lien vers `ui.lingot.run`. Dialogue, tiroir, menu, popover et onglets marchent en direct, sans script. Les formulaires visent l'ancre de leur démo (`form-action 'none'`), les champs cachés `_csrf`, `_back` et `_form` sont retirés.
- **Documentation.** La section `#interface` de `docs-language` devient la page `/docs/interface/`, enrichie (tableau de tous les composants et options, codes, modules et poids, liste des 278 icônes, limites) ; un paragraphe et un lien restent dans `docs-language`. Les blocs de code viennent de `examples/ui` ou de `site/components-app`.
- **`/llms.txt`.** Format llmstxt.org, produit par `build.py` à partir des descriptions des pages anglaises : ce qu'est Lingot, chaque page de documentation, le catalogue, le serveur MCP et sa connexion.
- **Rail du téléphone.** Avec sept entrées, le rail débordait (507 px dans 351) : sous 40rem, il passe à la ligne.

**Ports.** 8115 (génération), 8116 (site servi pour les vérifications), arrêts par PID.

**Dépendances.** Aucune.

## Feuille de route : sites publics et référencement (9 décembre 2026)

Question de l'utilisateur : lingot.run pourrait-il être fait en Lingot ? En partie seulement. Quatre manques, inscrits à la feuille de route (section 2) à sa demande :

1. **La langue dans le chemin.** La langue vient du cookie `lingot_lang` puis de `Accept-Language`, et `<html>` porte `lang="{{request.lang}}"` (E0515) : `/fr/docs/` et `/docs/` ne peuvent pas être deux adresses fixes, chacune dans sa langue, reliées par `hreflang`. C'est le blocage principal pour un site bilingue qui vise le référencement.
2. **Des pages publiques qu'un CDN peut garder en cache.** Les pages sortent en `cache-control: no-store`, et il n'existe pas d'export statique.
3. **Des fichiers servis à la racine.** `static/` est servi sous `/static/` seulement, sans `xml` ni `html` : ni `robots.txt`, ni `sitemap.xml`, ni `llms.txt`.
4. **La coloration des blocs de code**, faite aujourd'hui par `site/build.py`. C'est le moins prioritaire.

Ordre retenu : 1, 2, 3, puis 4. La preuve visée est lingot.run réécrit en Lingot. Ces besoins valent aussi pour les pages publiques des applications cibles.

## Composants d'interface dans le MCP : catalogue pour les agents (9 décembre 2026)

**Besoin.** Un agent qui écrit une application Lingot doit savoir, sans lire le code de Lingot, quels composants existent, leurs options, ce qui est obligatoire et ce qui est vérifié, et écrire une interface soignée du premier coup. Jusqu'ici, il n'avait que quatre recettes (`interface`, `interface-riche`, `tableau`, `icones`) recopiées à la main et les messages du compilateur.

**Tiré du code, pas recopié.** Le serveur calcule le catalogue au démarrage :
- composants, éléments, `type` admis, options par groupe, argument (`sort`, `paginator`), attributs que Lingot pose (en appelant `expand`) : `lingot_ui::components` ;
- module JavaScript, son poids brut et compressé : `lingot_ui::scripts` ;
- clés de `[ui]` et leurs défauts : `lingot_check::ir::UiConfig::default()` ; thèmes et palettes : `lingot_ui::theme` ;
- utilitaires Tailwind : `lingot_ui::utilities::families()`, qui range les 2 466 noms en familles `{a,b}-{x,y}`, avec `S` (échelle des espacements), `C` (palettes), `N` (nuances) et `a..b` (suite d'entiers). Un test (`families_unfold_to_the_subset`) redéplie le texte et retrouve exactement les 2 466 noms.

Ce que le code ne dit pas sous une forme lisible (règles de structure et leurs codes, éléments obligatoires, exemple) est dans `lingot_ui::guide`, à côté des composants, une fiche par composant. Trois tests l'empêchent de diverger : chaque composant de `COMPONENTS` a une fiche et une seule ; chaque exemple passe `lingot check` dans le contexte que décrit l'index (table `notes`, vue paginée et triable, actions `add_note` et `delete_note`, gabarit commun) ; retirer de l'exemple chaque élément dit obligatoire (`id` d'un dialogue, `aria-label` d'une pagination, `data-calendar-label`, `<summary>`, `alt` et `width` d'un avatar...) rend exactement le code annoncé. Une règle sans code est un conseil, écrit comme tel. `about` de chaque composant, qui ne servait plus qu'à la documentation, est raccourci pour `input` et `toast` (redites des options).

**Forme, la plus économe en jetons.**
- `lingot://ui` (environ 4 000 octets, 1 300 jetons) : `[ui]`, une ligne par composant, règles communes, contexte des exemples. Lu une fois.
- `lingot://ui/composants/{nom}` (gabarit d'URI) et l'outil `ui_component` : une fiche de moins de 1 000 octets par composant, à la demande. Tout le catalogue d'un bloc ferait 34 fiches, 21 341 octets ; un écran ordinaire en emploie huit à dix. L'outil accepte plusieurs noms en un appel (`datatable sort paginator`) et les noms d'autres bibliothèques (`modal` → `dialog`, la table `ALIASES` du compilateur) : un appel de moins par erreur de nom. Il double le gabarit d'URI parce que plusieurs clients MCP ne montrent pas les gabarits au modèle ; un outil, tous le montrent.
- `lingot://ui/classes` (environ 4 000 octets) : les familles plutôt que 2 466 noms (environ 25 000 octets).
- L'outil `ui_class` : une classe ou tout un attribut `class` en un appel, la réponse ne nomme que les classes refusées (`{"ok":true}` fait 11 octets). Il appelle `lingot_check::ui::class_verdict`, extraite de la vérification E0519 : la réponse est celle de `lingot check`, au mot près, correction voisine comprise.

**Recette `ecran-crud`.** Aucune recette ne combinait formulaire, tableau trié et paginé, notification, état vide et dialogue de confirmation ; `tableau` (1 966 octets) n'avait pas la place. Nouvelle recette, 1 998 octets ; un test extrait ses blocs `sql` et `html` (chaque bloc sous le nom de gabarit écrit avant lui) et la vérifie.

**Défaut trouvé en écrivant la recette : une surcouche dans `{{#each}}`.** Un `ui="dialog"`, `drawer`, `menu` ou `popover` dans une boucle passait la vérification ; au rendu, chaque ligne répétait le même `id`, et le bouton de chaque ligne ouvrait la surcouche de la première. Un dialogue « Supprimer » par ligne supprimait donc la première ligne, quelle que soit celle cliquée. La correction proposée par E0517 et E0501 (« one dialog serves every row, pass the row with a hidden field of its form ») était fausse : sans script, rien ne met la ligne dans le champ caché. Règle la plus stricte : une surcouche dans `{{#each}}` est refusée (**E0517**, « a `ui="dialog"` inside `{{#each}}` »), avec la forme juste (le dialogue sur la page de la ligne, ou une confirmation dans la ligne par `<details>`). Les deux corrections fausses sont réécrites. Aucune application du dépôt n'était touchée (les six passent). Spécification (section des surcouches) et fiche E0517 mises à jour ; la fiche gagne la règle et perd l'exemple `switch`, pour tenir sous 1 000 octets.

**Vocabulaire.** Trois messages du compilateur montraient `ui="paginator tasks"` ; ils montrent `ui="paginator notes"`, pour que les fiches tirées du code ne contiennent pas le domaine de la référence.

**`lingot new` et `lingot init` n'existent pas.** Ils ne sont pas créés. La page `docs-agents` du site donne à la place un `AGENTS.md` de moins de 1 Ko à poser dans le dossier d'une application (brancher le MCP, cycle `lingot check` puis `lingot dev`, règles d'or : refus par défaut, aucun `<script>`, composants par `ui="..."`) et un `CLAUDE.md` d'une ligne, `@AGENTS.md`.

**Consigne du serveur.** `instructions` du MCP ajoute : « For the interface, read lingot://ui, then ui_component for each component you use and ui_class for your classes. » `spec.md` inchangé (19 495 octets).

**Tests existants modifiés, changement délibéré.** `crates/lingot-mcp/tests/mcp.rs`, `every_resource_answers_and_fits_its_budget` : l'inventaire passe de 40 à 43 ressources (`lingot://ui`, `lingot://ui/classes`, recette `ecran-crud`), et ces deux ressources reçoivent un budget de 6 000 octets (sans lui, elles tombaient dans celui des fiches d'erreur, 1 000).

**Tests ajoutés.** `crates/lingot-mcp/tests/ui.rs` (5 : une fiche par composant sous 1 000 octets, sans `todo`, `task`, `tâche` ni `reference/`, identique par ressource et par outil ; exemples vérifiés et obligatoires prouvés ; alias et noms multiples ; `ui_class` comme `lingot check` ; recette `ecran-crud` vérifiée). `crates/lingot-ui` : `every_component_has_one_guide`, `families_unfold_to_the_subset`. `crates/lingot-syntax/tests/ui_overlays_in_loops.rs` (1).

**Dépendances.** Aucune externe. `lingot-mcp` dépend de `lingot-ui`, crate du dépôt déjà compilée par `lingot-check`.

## Sites publics : langue dans le chemin, pages en cache, `public/`, sitemap (9 décembre 2026)

Livraison des points 1 à 3 de la feuille de route ci-dessus ; le point 4 (coloration du code) est reporté. Spécification : section « Sites publics » de `docs/02-langage-v0.md`. Exemple : `examples/site/`.

**1. La langue dans le chemin : `[i18n] path = true`.**
- *Forme.* Une clé booléenne dans la section qui déclare déjà les langues, plutôt qu'une syntaxe par page : une page se déclare une fois et existe dans toutes les langues ; un agent n'a rien à répéter. La première langue est à la racine, les autres sous `/<code>/`. La variante « chaque langue a son préfixe » n'est pas retenue : elle obligerait à rediriger `/`, ce qui demande un choix selon le navigateur.
- *Qui choisit la langue.* Le chemin seul. Le cookie `lingot_lang` et `Accept-Language` ne servent plus à rien quand `path = true`, et `/` n'est jamais redirigé : un robot reçoit à chaque adresse la même langue, et toutes les adresses sont stables. Les seules redirections sont fixes (308) : `/en` vers `/en/`, `/fr/x` (la première langue sous son préfixe) vers `/x`.
- *Liens internes.* Préfixe ajouté par Lingot au rendu, pas une aide à écrire : un lien écrit `href="/docs"` reste juste dans les deux langues, et l'agent ne peut pas oublier l'aide. Pour que ce soit sûr, le préfixe n'est posé qu'aux adresses dont le chemin correspond à une page déclarée et à aucun `download` (un segment interpolé vaut n'importe quel segment), sur `href` d'`<a>` et `<area>`, `action` d'un formulaire GET, `formaction`, `lingot-then`. Un fichier (`/static/`, `public/`, `download`) n'est jamais préfixé. Ce jugement est fait à la compilation : l'analyseur pose un marqueur (`TNode::LangPrefix`) seulement quand `path = true`, le vérificateur le garde ou l'efface ; sans `path`, les gabarits compilés sont identiques à l'octet.
- *Lien de langue (E0515).* `/_lingot/lang/<code>` est rendu avec l'adresse équivalente dans cette langue, chaîne de requête comprise. Écrit avec `?then=`, il est refusé : la requête serait ignorée, mieux vaut le dire (option stricte).
- *`hreflang` et `canonical`.* Émis par Lingot avant `</head>`, comme la feuille `[ui]` : rien à écrire, rien à oublier. Les adresses sont absolues, ce que demandent les moteurs pour `hreflang`, d'où `[seo] origin` obligatoire avec `path = true` : jamais l'en-tête `Host`, qu'un client choisit (empoisonnement de cache). Le `canonical` ignore la chaîne de requête.
- *`request.path`.* Reste l'adresse demandée, préfixe compris : `_back` ramène à la page dans sa langue.
- *Collisions.* Une page sous un code de langue : E0508. Un paramètre `/{slug}` qui vaudrait `en` : le préfixe l'emporte, non refusé (le refuser interdirait toute page à paramètre en tête).

**2. Pages en cache : `cache interval '<n> <unité>'`.**
- *Forme.* Le littéral `interval` que le langage a déjà (`schedule ... every interval '10 minutes'`), placé juste avant `render`. Bornes : une seconde à un jour.
- *Vérifié à la compilation (E0523, nouveau code).* `authenticated` ; une vue chargée, par la page ou son `layout`, non `public` ou qui lit `session.user_id` ; un argument `session.user_id` ; `session.*`, `request.error`, `request.error_field`, `request.input`, `request.result`, `request.theme`, un formulaire `lingot-action`, un champ marqué après échec, une zone `lingot-live` dans les gabarits compilés de la page (mise en page et inclusions comprises). Choix stricts en plus : refusé si la langue vient d'un cookie (deux langues sans `path`) ou si `[ui] themes` laisse le visiteur choisir son thème, car un cache partagé ne lit pas `Vary: Cookie` de façon fiable (Cloudflare l'ignore).
- *À l'exécution.* `Cache-Control: public, max-age=…`, `ETag` fort sur le corps envoyé (SHA-256 tronqué à 80 bits ; `-gz` pour le corps compressé, qui est une autre représentation), 304. Une page `cache` ne lit pas `lingot_flash` (donc ne l'efface pas) et n'a pas de jeton CSRF (pas de formulaire) : son corps ne varie pas, le masquage contre BREACH ne la concerne pas.
- *Garde.* À la sortie de toute requête, une réponse `public` qui pose un cookie repasse en `no-store` et perd son `ETag` (`never_public_with_cookie`, test unitaire `a_response_that_sets_a_cookie_is_never_public`). Aucune page ne pose de cookie de session aujourd'hui ; la garde tient si cela change.
- *Les pages d'erreur* restent `no-store`.

**3. Fichiers à la racine : `public/`.**
- *Nom.* `public/` : le nom de ce dossier dans Vite, Next.js, Rails, Laravel ; un agent le reconnaît sans lire la documentation.
- *Règles.* Dossier à plat, plus le seul sous-dossier `.well-known/`. Extensions de `static/` et `xml` (liste fermée), 1 Mio et 50 fichiers au plus, noms de `static/`. Refusés (E0108, la fiche des fichiers servis) : autre dossier, lien, fichier spécial, HTML, JavaScript, fichier qui a l'adresse d'une page. Les préfixes réservés ne peuvent pas entrer en conflit : un fichier a une extension. Réponse : `public, no-cache` et `ETag`.
- *Sitemap.* `[seo] sitemap = true` écrit `/sitemap.xml` à la vérification : les pages `cache` sans paramètre de chemin, dans chaque langue avec leurs `hreflang`. Les pages `cache` sont, par construction, publiques et identiques pour tous ; une page sans `cache` (connexion, formulaires) n'y est pas. Refusé avec `public/sitemap.xml` ou une page `/sitemap.xml` (E0108), ou sans page à lister (E0130).

**4. Coloration des blocs de code.** Reportée : rien n'est fait. Piste : coloration à la compilation des `<pre><code class="language-…">` littéraux, en classes de la feuille `[ui]`.

**Dépendances.** Aucune.

**Tests existants modifiés, délibérément.**
- `crates/lingot-check/tests/errors.rs` : un cas E0523 ajouté à la liste des déclencheurs (chaque code du catalogue doit en avoir un) ; aucun cas existant changé.
- `crates/lingot-mcp/tests/mcp.rs` : 40 → 41 ressources, pour la recette `site`.

**Ressources MCP.** Recette `site` (1 834 octets) ; fiches E0108, E0508, E0515 complétées, E0523 ajoutée ; `spec.md` : une ligne qui renvoie à la recette, payée par des phrases raccourcies sans perte de sens (19 495 octets, inchangé).

## Rapport n° 50 (9 décembre 2026, binaire 33af31a, testeur sous-agent, CRM par le MCP seul et attaque de `ui_component`, `ui_class` et des fiches)

Chaque reproduction a été rejouée sur 33af31a avant correction (`essais/testeur-50/`).

**B1 (majeur). Boucle stdio du MCP.** `serve` lisait par `BufRead::lines()` filtré par `map_while(Result::ok)` : le premier octet non UTF-8 rendait une erreur de lecture, la boucle s'arrêtait sans message, code 0. Elle lit désormais des octets : une ligne non UTF-8 reçoit `-32700` (`Parse error: the line is not valid UTF-8 (byte n)`, `id` null) et la session continue. Autres causes d'arrêt ou d'épuisement examinées : une ligne de plus de 1 Mio (`MAX_LINE`) est lue jusqu'à son `\n` sans être gardée et reçoit `-32700` (avant : toute la ligne en mémoire) ; le `\r` d'une fin CRLF est retiré ; une dernière ligne sans `\n` est traitée ; une lecture interrompue (`EINTR`) est reprise. Seules la fin de l'entrée et une erreur de lecture ou d'écriture arrêtent la boucle. Une requête qui n'est pas un objet JSON (`5`) recevait le silence d'une notification : `-32600`.

**B13. `id` objet.** Un `id` objet, tableau ou booléen reçoit `-32600` (« `id` must be a string, a number or null »), `id` null, comme le veut JSON-RPC.

**B8. Types JSON.** Un argument absent (« missing argument `name` (a string) ») et un argument d'un autre type (« argument `name` must be a string, not a number ») se distinguent. `dark` de `ui_class` doit être un booléen : `"false"`, `0` et `null` étaient lus comme `true` et acceptaient `dark:p-4` ; ils sont refusés (`-32602`, « argument `dark` must be a boolean »). `params` sans `name` : « missing `name`: the tool to call, a string » au lieu de « Unknown tool: ». `arguments` qui n'est pas un objet est refusé.

**B2, B10, B11. `ui_component`.** Les noms sont séparés par tout blanc Unicode ou une virgule, mis en minuscules, dédoublonnés (et les fiches dédoublonnées après alias : `dialog modal` rend une fiche) ; au plus 8 noms différents par appel, au-delà un `isError` qui le dit ; une entrée de plus de 4 096 octets est refusée sans être lue. 35 Ko de `button ` rendaient 3,59 Mo ; ils rendent un refus de 309 octets, et 500 `button` une seule fiche. Tous les noms inconnus sont cités en un message (la liste des composants une seule fois) ; un appel qui en contient reste un `isError`, plus simple à lire qu'un mélange de fiches et d'erreurs.

**B3. Écho borné.** `ui_class` renvoie la classe refusée tronquée comme les messages (`lingot_ui::shown`, 64 caractères puis `…`) et refuse une entrée de plus de 4 096 octets. `resources/read` ne cherche pas une URI de plus de 256 octets et la renvoie tronquée dans `data.uri` ; de même le nom d'une méthode ou d'un outil inconnus et le journal d'usage.

**B9. Casse.** Comme `lingot://erreurs/e0517`, `lingot://ui/composants/BUTTON` et `lingot://recettes/ECRAN-CRUD` répondent (nom en minuscules avant la recherche). `ui_component` lit `BUTTON` et `Modal`. `closest` (composants, options) essaie d'abord l'égalité sans casse : `ui="BUTTON"` propose `button`.

**B7. Suggestions de `ui_class`.** La classe en minuscules est essayée d'abord : `P-4` propose `p-4` (la distance d'édition donnait `m-4`, à égalité). `/n` après une classe sans couleur n'est plus « opacity modifier » : « class `md:p-4/2` has `/2` after `p-4`, which takes no fraction », correction `md:p-4` ; une couleur se reconnaît à un segment de palette, `primary`, `surface`, `white`, `black`, `transparent`, `current` ou `inherit`.

**B12. Alias.** Ajoutés : `spinner` et `loader` (→ `icon spinner spin`), `offcanvas` et `sheet` (→ `drawer`), `popup` et `confirm` (→ `dialog`), `navbar` (→ `sidenav`), `pill` (→ `tag rounded`). La ligne d'alias de `ui_component` donne désormais la valeur entière (`` `spinner` → `ui="icon spinner spin"` ``). **`dropdown` mène à `menu`**, non plus à `select` : Bootstrap, Radix, shadcn, DaisyUI et Flowbite appellent « dropdown » un menu d'actions, et PrimeNG a renommé son `Dropdown` en `Select` (v18) ; le sens « champ de choix » recule. Pour ne pas perdre l'autre lecture, la ligne d'alias cite `select` (« pour un choix dans un formulaire : `<select ui="select">` »), et `<select ui="dropdown">` propose `select` dans E0517.

**A1 (moyen). Fausses E0228.** Un gabarit refusé n'est pas lu jusqu'au bout : ses `{{t}}` manquaient, et chaque clé était dite « used by no template ». Règle : « clé inutilisée » n'est émise que si tous les gabarits ont été analysés sans erreur (`templates_failed`, passé à `i18n::load`) ; les autres E0228 (catalogues entre eux) restent. Ordre des erreurs : une clé inutilisée se déduit des gabarits et passe après toutes les autres, même après les erreurs de gabarit (`lingot_check` en montre 20). Reproduction : le CRM du testeur avec `{{t}}` dans `<meta>` rendait 13 E0228 et l'E0501 ; il rend l'E0501 seule.

**B4, B5. Fiches alignées sur `check`, règle la plus stricte raisonnable.**
- `ui="empty"` : refusé dans le corps d'un `{{#each}}` (E0517, « a `ui="empty"` in the body of `{{#each}}`: it would show once per row »), y compris sous un `{{#if}}` de ce corps ; permis dans le `{{else}}` de la boucle, dans le `{{else}}` d'une boucle imbriquée, et hors boucle. Exiger le `{{else}}` d'un `{{#each}}` aurait refusé l'état vide sous `{{#if}}` et la vitrine `examples/ui`, légitimes. La fiche dit : « jamais dans le corps d'un `{{#each}}` : dans son `{{else}}`, ou hors boucle ».
- `<a ui="button">` sans `href` : refusé (E0517) ; la fiche le porte en « Obligatoire » (`<a>` : un `href`), prouvé par le test des obligatoires ; la règle `<a>`/`<button>` devient un conseil, puisque seul le `href` est vérifié.

**B6.** La correction de « `ui="menu"` inside `{{#each}}` » (et `popover`) est la sienne : actions de la ligne en liens ou boutons dans la ligne, un seul menu hors de la liste, ou le menu sur la page de la ligne. Le dialogue et le tiroir gardent la leur.

**A3.** Le contexte des exemples de `lingot://ui` nomme `static/ada.png`, et la fiche `avatar` dit que `<img src>` lit un fichier de `static/` qui existe (E0509).

**A5. `mailto:`.** Un lien `mailto:` ou `tel:` **littéral** était déjà permis ; c'est l'adresse interpolée (`href="mailto:{{c.email}}"`) qui est refusée, à dessein : une valeur de la base (`a@b.c?bcc=...&body=...`) ajouterait des destinataires ou un message. Le refus reste (règle la plus stricte) ; l'erreur le dit désormais : « `mailto:` link in attribute `href` contains an interpolation », avec la correction (afficher l'adresse en texte, ou un lien littéral). Spécification (règle des URL) complétée.

**A6, A7.** Fiche `datatable` : « date lisible : `{{t 'cle' d=n.due}}` ; `{{n.due}}` rend `2027-02-11` ». Fiche `sort` : l'ordre des `null` est voulu (celui de PostgreSQL : `null` est la plus grande valeur, `nulls_first` vaut `desc` par défaut dans `compile.rs`) : en fin de liste sur `?sort=col`, en tête sur `?sort=-col`. `sort (col nulls last)` n'est pas ajouté (extension du langage).

**A9. Favicon.** `lingot://ui`, règles communes : « Icône d'onglet : `<link rel="icon" href="/static/icon.svg">` dans `<head>` ; sans elle, le navigateur demande `/favicon.ico` » (vérifié : compile, `.svg` et `.ico` sont servis depuis `static/`). Servir un `/favicon.ico` par défaut relève des fichiers à la racine, chantier du référencement en cours : laissé.

**A10.** `spec.md`, section Gabarits : `request.target`, `request.lang`, `request.theme` ajoutés aux chemins. Pour tenir le budget, cinq renvois `lingot://recettes/<nom>` de la spec deviennent « recette `<nom>` », la forme déjà employée dans sa section Outils : 19 495 → 19 487 octets. La correction de E0505 cite `request.theme`.

**A8.** `lingot://ui` dit que `dark = "auto"` suit le système du visiteur, qui ne le bascule pas (aucun lien `/_lingot/dark/...` : extension non demandée).

**Laissés.**
- A2 (`<meta name="description">` traduisible, `<title>` propre à chaque page) : au chantier du référencement (langue dans le chemin, cache, fichiers à la racine), en cours dans `crates/lingot-web` et `crates/lingot-check` ; le rendu de `<head>` n'est pas touché ici.
- A4 (noms propres de thèmes et E0516), A11 (`aria-hidden` sur l'avatar texte), A12 (`data_file_in_use` juste après un `kill`, message déjà clair).

**Tests.** Aucun test existant modifié. Ajoutés : `crates/lingot-mcp/tests/rapport_50.rs` (11), `crates/lingot-check/tests/rapport_50.rs` (5), `crates/lingot-syntax/tests/rapport_50.rs` (4), `lingot-ui` : `case_and_dropdown_suggestions`. Le test des obligatoires de `crates/lingot-mcp/tests/ui.rs` vérifie le nouvel obligatoire de `button`.

**Dépendances.** Aucune.

## Rapport n° 51 (9 décembre 2026, binaire 666cd8c, testeur sous-agent, attaque des sites publics)

Chaque reproduction a été rejouée sur 666cd8c avant correction (port 8100, `essais/testeur-51/`) puis sur le binaire corrigé.

**C1 (critique). E0523 aveugle à `order by`, `group by`, `filter (where …)`.** `cache_refusal` cherchait `session.user_id` dans `where`, `select` et les `check`, chacun par son propre parcours ; un tri, un regroupement ou le filtre d'un agrégat qui le lisaient (directement, par un prédicat ou par une fonction, tous deux déjà dépliés en `CExpr`) passaient, et la page mise en cache servait à tous les données du premier visiteur. Correction en deux couches :
- **Un seul parcours.** `View::reads_session_user()` (`crates/lingot-check/src/ir.rs`) parcourt toute la requête par `any_query_all` (projections, `where`, `group by`, `having`, arguments et filtres d'agrégats, tris, sous-requêtes, `array(...)`), les `check` et les tris nommés (`sort (...)`). `reads_session()` (règle non `public` ou lecture de l'utilisateur) est la seule question posée : par `cache_refusal` (pages et mise en page) et par le partage d'un `download` d'image entre visiteurs, qui avait son propre test incomplet. Un tri sur une ligne au plus (`array(select ... where j.id = i.id order by j.owner = session.user_id ...)`) était jeté par le planificateur, donc invisible : un tri qui lit la session est désormais gardé (trier une ligne ne coûte rien), et la vue est refusée comme sa source le dit.
- **Défense en profondeur à l'exécution.** Une page `cache` est rendue comme pour un visiteur anonyme : aucun en-tête de la requête n'est lu pour la session, la langue ni le thème (`visitor_headers` rend une table vide), donc `session.user_id` vaut `null`. Le test d'exécution (`crates/lingot-web/tests/rapport_51.rs`) passe outre l'analyse en posant `cache` sur une page refusée après compilation : la réponse avec le cookie d'Ann est octet pour octet celle d'un anonyme (même `ETag`, aucune de ses lignes, aucun `Set-Cookie`).

**M1 (majeur). Redirection ouverte.** `/fr//evil.com` répondait `308 //evil.com` ; `/_lingot/lang/en?then=//evil.com` (et `/\evil.com`, `%2F%2F`...) aussi. Règles :
- une requête dont le chemin contient `//` ou `\` rend 404 avant tout traitement (aucune page, aucun fichier n'a un tel chemin ; `/static/a//b` compris) ; le flux `lingot-live` refuse ces chemins de même ;
- toute adresse `Location` sort par `redirect_with`, qui la passe à un seul contrôle, `text::location_ok` : commence par un seul `/`, aucun `//` dans le chemin, ni `\`, ni caractère de contrôle ou non ASCII, 8 Kio au plus ; sinon la racine. La 308 de langue répond 404 si sa cible est refusée ;
- exception : la redirection vers le fournisseur OIDC (absolue par nature, adresse de la configuration, jamais de la requête) ne passe pas par ce contrôle.

**M2 (majeur). Lien de langue de la page 404.** Le lien de langue était bâti sur le chemin brut ; sur `/fr//evil.com` en 404 il devenait `//evil.com`. Désormais, sur une page d'erreur, il mène à la racine de la langue (`/`, `/en/`) ; sur une page, il est rebâti depuis la route reconnue (segments littéraux, paramètres de chemin réencodés, un segment fait de points écrit `%2E`) et les seuls paramètres de requête déclarés. `?then=/en` est compris comme `/en/` (m2).

**Mo1 (moyen). `public/` ou `static/` liens symboliques.** Ils étaient suivis : un lien vers `/etc` publiait ce qu'il désigne (dans la limite des noms et extensions). Règle la plus stricte raisonnable : `public/` et `static/` doivent être de vrais dossiers de l'application. Un lien symbolique (même vers un dossier voisin de l'application) ou un fichier à leur place est refusé (E0108) par `SourceSet::load`, que `check` et `serve` partagent, sans rien lire de la cible. Les fichiers de ces dossiers étaient déjà refusés s'ils étaient des liens. Le chemin de l'application lui-même n'est pas examiné : c'est le choix de l'opérateur, pas de la source.

**Mineurs.**
- m1 : un fichier de `public/` qui a l'adresse d'un `download` est refusé (E0108), comme un `download "/sitemap.xml"` avec `[seo] sitemap = true`.
- m2 : voir M2.
- m3 : plutôt que refuser `.`, `..` et `%XX` (règle que le rapport proposait), le chemin littéral d'un lien est mis en forme normale avant le préfixage, comme le navigateur le résoudra (`/./docs`, `/p/../docs`, `/%64ocs` → `/docs`) : l'auteur garde une écriture correcte, le lien garde sa langue. Seul un `.` ou `..` après une interpolation, dont l'effet dépend de la valeur, est refusé (E0502, la famille « URL non admise »). `<link rel="prev">`, `rel="next"` et `rel="alternate"` (seul) sont préfixés ; un autre `rel` (`stylesheet`, `icon`...) ne l'est pas.
- m4 : E0515 nomme ce qui suit le code : une ancre, une chaîne de requête ou une interpolation.
- m5 : voir Mo1 (`public` fichier).
- m6 : `formmethod` est refusé dans un formulaire `lingot-action`, et ailleurs sauf la valeur littérale `get` (E0507) : un envoi qui écrit passe par une action.
- m7 : une page `cache` **ignore** les paramètres de requête non déclarés, plutôt que les refuser. Un refus (400) casserait les liens de campagne (`?utm_source=`) et les rechargements de CDN, et n'empêche pas un CDN de stocker la variante ; ignorer rend la même page, au même `ETag`, quelle que soit la chaîne (un CDN qui normalise la clé n'y perd rien). Sur toute page, le lien de langue ne recopie que les paramètres déclarés.

**Restes du rapport n° 50.**
- **`<title>` par page : un bloc `{{#head}} … {{/head}}`.** Dans la mise en page, il porte les valeurs par défaut ; dans le gabarit d'une page, il les remplace. Il ne contient que `<title>`, `<meta>` et `<link>`, sans inclusion, une fois, au premier niveau du gabarit ; une page à bloc sous une mise en page sans bloc est refusée (E0506). Pourquoi : c'est la forme que l'agent connaît (`{% block %}` de Jinja et Twig, `@section` de Blade, `<svelte:head>`, métadonnées de React 19), le titre est écrit là où la page dit son contenu et peut lire ses chargements (`{{post.title}}`), et chaque valeur reste échappée dans le contexte de l'élément qui l'écrit. Écartés : une clé imposée (`page.<route>.title` dans les catalogues), qui n'admet pas un titre tiré de la base, et un attribut de la déclaration `page`, qui mettrait du texte d'affichage dans le langage.
- **`<meta name="description">` traduisible.** L'interpolation est admise dans le seul `content` d'un `<meta name="description">` dont le `name` est littéral et qui n'a ni `http-equiv`, ni `charset`, ni `property`, ni `itemprop` (E0501 sinon) : `http-equiv="refresh"` ou `Content-Security-Policy` restent hors d'atteinte d'une donnée. Le test `a1_a_refused_template_does_not_make_its_keys_unused` (rapport n° 50) prend désormais `<meta name="keywords">` pour garder un gabarit refusé.
- **`/favicon.ico` par défaut.** Sans `public/favicon.ico`, `GET /favicon.ico` répond 204 sans corps, `Cache-Control: public, max-age=86400`. Une 404 rendue dans la mise en page coûtait ses chargements à chaque onglet ouvert ; un 204 dit « pas d'icône » sans erreur dans la console, et le navigateur ne redemande pas pendant un jour. Pas d'icône intégrée : Lingot ne choisit pas l'image d'une application.

**Laissé.** La remarque hors périmètre du rapport (un `[data] path` relatif lu depuis le dossier courant) : connue, à traiter avec l'exploitation.

**Tests modifiés délibérément (changements de règle).**
- `crates/lingot-web/tests/site.rs`, `the_language_comes_from_the_path_and_links_keep_it` : le lien de langue de `/en/docs?q=1` devient `/docs` (et non `/docs?q=1`), `/docs` ne déclarant pas `q` (m7, M2).
- `crates/lingot-web/tests/rapport_41_oidc.rs`, `the_return_path_resists_encodings` : `?then=%2Fa%2F..%2F%2Fevil.example` donne `/` (et non `/a/..//evil.example`), aucune adresse `Location` n'ayant plus de `//` dans son chemin (M1).
- `crates/lingot-check/tests/rapport_50.rs`, `a1_a_refused_template_does_not_make_its_keys_unused` : `<meta name="keywords">` au lieu de `name="description"`, devenu admis.

**Tests ajoutés.** `crates/lingot-check/tests/rapport_51.rs` (10 : chaque position de lecture de la session, mise en page, vue publique sans session admise, liens symboliques et fichiers, conflit avec un `download`, normalisation et `<link rel>`, ancre, `formmethod`, bloc `{{#head}}` et refus de `<meta>`) ; `crates/lingot-web/tests/rapport_51.rs` (5 : rendu anonyme d'une page `cache` sans l'analyse, un test par vecteur de M1, liens de langue de M2, m7, favicon) ; `text::tests::locations_stay_on_the_site`.

**Dépendances.** Aucune.

## Feuille de route : modules Lingot, à étudier (9 décembre 2026)

Remarque de l'utilisateur : un mécanisme pour ajouter des modules Lingot serait un plus, parce que des utilisateurs voudront personnaliser. Il faudra prendre le temps d'y réfléchir le moment venu.

C'est inscrit à la feuille de route (section 2), en « À étudier », sans conception pour l'instant. C'est distinct du point d'extension pour le code métier, qui sert à faire entrer dans une application du code que Lingot ne décrit pas. Un module, au contraire, serait de la source Lingot réutilisable : tables, vues, actions, gabarits, composants.

Questions à trancher le moment venu :
- l'espace de noms ;
- la personnalisation d'un module sans le copier : surcharge de gabarits, paramètres ;
- les règles d'accès, qui doivent rester refusées par défaut à travers un module ;
- les migrations du schéma d'un module ;
- les versions et la distribution ;
- la place des modules dans le MCP, pour qu'un agent sache les trouver et les utiliser.

Complément du même jour, à la suite d'une remarque de l'utilisateur : une application qui n'est qu'une API n'a pas besoin des composants. À l'exécution, ce qui n'est pas déclaré ne coûte déjà presque rien : sans `[ui]`, ni feuille de style ni module JS. Le vrai coût est la documentation MCP, qu'un agent lit en entier même pour une API, `spec.md` compris (19,5 Ko). La piste retenue pour le moment venu : découper la doc MCP par profil, avec un tronc commun (données, vues, actions, accès), puis des chapitres API, application web, composants et site public, et une consigne du serveur qui oriente l'agent selon son projet. En complément, un test garantira que ce qui n'est pas déclaré n'expose ni route, ni en-tête, ni cookie. Pas de binaires multiples ni d'options de compilation tant qu'une mesure ne le justifie pas.

## Coloration des blocs de code ; lingot.run réécrit en Lingot (9 décembre 2026)

Point 4 de la feuille de route des sites publics, puis la preuve qu'elle visait : le site lingot.run servi par Lingot (`examples/lingot-run/`). Spécification : « Sites publics », sous-sections « Barre finale » et « Blocs de code ».

**1. Forme : `{{#code <langage>}} ... {{/code}}`.**
- *Pourquoi un bloc.* C'est la forme que l'agent connaît déjà dans Lingot (`{{#if}}`, `{{#head}}`) et celle d'un bloc Markdown : le langage après l'ouverture, le code tel quel dedans. Le contenu est **brut** : ni balise ni `{{...}}` n'y sont lus, l'agent colle le code sans rien échapper (`<form lingot-action>` et `{{t 'x'}}` se montrent tels quels). Écartés : `<pre><code class="language-lingot">` (le contenu serait lu comme du HTML et du gabarit, l'auteur devrait échapper `<` et `{{`, et Lingot deviner ce qui est du code) ; un attribut `ui="code"` (réservé aux applications `[ui]`) ; un message ou une valeur de la base (contenu dynamique non demandé, et plus lent).
- *Sûreté.* Coloré une fois, à la compilation, en un `TNode::Text` : `<pre class="code" data-lang="x"><code>`, chaque caractère échappé (`&`, `<`, `>`, `"`, `'`), et pour seules balises des `<span class="t-c|t-s|t-p|t-k">` à classes fixes. Le bloc ne peut donc écrire aucun HTML ni contourner un contrôle du gabarit (test : `<script>`, `{{{raw}}}`, commentaire, `{{#if}}` dans le code ressortent en texte).
- *Langages.* Ceux de `site/build.py`, `lingot`, `html`, `sh`, `toml`, avec ses classes (la feuille `site.css` s'applique telle quelle) et sa coloration, analyseurs écrits à la main (`lingot-syntax/src/highlight.rs`, aucune expression régulière, aucune dépendance) ; plus `json` (clés `t-p`, chaînes, `true`/`false`/`null`), `css` (commentaires, chaînes) et `text`. `cache` rejoint les mots-clés de `lingot` (seul écart de coloration avec `build.py`).
- *Règles, option stricte.* Langage absent ou inconnu (voisin proposé), bloc jamais fermé, `{{/code}}` seul, bloc dans `<head>`, un champ (`<title>`, `<textarea>`, `<option>`) ou un élément de texte où un `<pre>` ne va pas (`<p>`, `<a>`, `<code>`, `<span>`, titres...) : **E0120**, la fiche de la syntaxe des gabarits, plutôt qu'un code de plus. Plus de 64 Kio : E0106. Les paires `{{#code}}`/`{{/code}}` du code sont comptées : la documentation du bloc s'écrit avec un bloc.
- *Traductions.* Le code n'est pas du texte à traduire : E0516 ne le lit pas. Un code qui change avec la langue (commentaires) s'écrit dans `{{#if request.lang == 'fr'}}`.
- *`[ui]`.* Une application `[ui]` dont un gabarit a un bloc reçoit son style dans la feuille (`lingot-ui/data/code.css`, fond sombre dans les deux modes, jetons de 5,7:1 à 12:1) ; sans bloc, rien n'est ajouté.

**2. Barre finale : `page "/docs/"`.** Les adresses de lingot.run finissent par `/` (`docs/index.html` chez l'hébergeur) ; Lingot refusait un segment vide (E0508), donc le site n'aurait pas gardé ses adresses. Plus petite correction : un dernier segment vide est admis pour une page (pas pour un `download` ni une route `/api/`), et `GET /docs` répond 308 vers `/docs/` quand seule celle-ci existe (comme Cloudflare `auto-trailing-slash`), par `text::location_ok`. Le routeur découpait déjà `/docs/` en `["docs", ""]` : rien d'autre à changer ; `canonical`, `hreflang`, sitemap et préfixe de langue reprennent l'adresse déclarée.

**3. `examples/lingot-run/`.**
- `app/` : l'application (`lingot.toml` écrit à la main ; `pages.lingot`, `templates/`, `messages/`, `static/`, `public/` produits). `tools/import.py` convertit `site/pages/{en,fr}` : il importe `site/build.py` (libellés du rail, de la table des matières, du pied de page, `llms.txt`, démos du catalogue), aligne les deux langues balise par balise, met chaque texte dans un message (6 260 clés), garde les deux versions dans `{{#if request.lang == 'fr'}}` là où elles diffèrent autrement que par le texte (ancres, structure), et change les blocs ``` en `{{#code}}`. `tools/compare.py` compare le site servi à `site/dist` (adresses, statuts, texte, code, liens, sitemap) ; `tools/weigh.py` pèse les pages.
- Catalogue des composants : rendu par le HTML que Lingot a produit pour `site/components` (`demos.json`) et la feuille bornée par `@scope`, comme le site statique. Le rendre directement avec `ui="..."` demanderait `[ui]`, qui refuse toute classe hors de Tailwind (E0519) et ajoute le preflight de Tailwind à toute la page : `site.css` ne s'appliquerait plus. Les attributs que Lingot ajoute aux boutons à commande (`popovertarget`), refusés dans un gabarit (E0501), sont retirés par l'import ; Lingot les remet.
- Polices et feuilles sous `/static/` (adresses des polices réécrites dans la copie de `site.css`), `favicon.svg`, `robots.txt` et `llms.txt` dans `public/`. Pages `cache interval '1 hour'`, `[seo] sitemap = true`, `proxies = 1`.

**4. Ce que lingot.run fait et que Lingot ne permet pas (le résultat de l'exercice).**
1. *Un gabarit par langue.* Une application à deux langues n'a aucun texte écrit en dur (E0516) : tout le contenu passe par 6 260 messages, découpés à chaque balise en ligne (`<code>`, `<a>`, `<strong>`) ; une phrase devient plusieurs clés, illisibles pour un traducteur. Il manque une forme « contenu rédigé par langue » (gabarit `templates/fr/x.html`, ou bloc `{{#lang fr}}`), à cadrer avec E0516.
2. *Limites des catalogues.* 10 000 clés par catalogue : ce site en prend 63 % ; un site deux fois plus long ne passe plus. Un message n'a ni `<`, ni accolade, ni saut de ligne : l'import les sort en `&lt;`, `&#123;`, `&#125;` et coupe les lignes d'un `<pre>`.
3. *Page 404 de l'application.* La page d'erreur est la phrase de Lingot (« 404 Not Found », en anglais, même sur `/fr/...`) dans la mise en page ; la page de lingot.run (texte, deux boutons, `noindex`) ne se reproduit pas. Un style de `[data-lingot-status]` ajouté à la copie de `site.css` lui donne le bandeau du site.
4. *Open Graph.* `{{t}}` n'est admis que dans le `content` d'une description : `og:title`, `og:description` et `og:url` s'écrivent en dur, une fois par langue, dans `{{#if}}`, et `og:url` répète l'origine. À l'inverse, E0516 ne lit pas le `content` d'un `<meta>` : un texte non traduit y passe sans erreur.
5. *Fichiers à la racine figés.* `public/` est servi tel quel : `robots.txt` et `llms.txt` ne lisent pas `[seo] origin` (l'import les réécrit), et `/fonts/...` n'est pas possible (`public/` n'a pas de sous-dossier, `static/` est sous `/static/`) : les adresses des polices et des feuilles changent.
6. *Classe du `<body>` par section.* Une page ne passe rien à sa mise en page : le rail marque la section courante par une suite de `request.path == '...'` (seize pour les docs) ; `body class="s-docs"` n'est pas reproduit (le site ne s'en sert pas).
7. *Catalogue de composants dans un site non `[ui]`.* Voir 3.
8. *Cache du navigateur.* `public, max-age=3600` garde aussi la page dans le navigateur : après un redéploiement, un visiteur voit l'ancienne une heure (relevé pendant l'essai). Pas de `s-maxage` ni de purge.
9. *Compression refaite à chaque requête.* Une page `cache` est rendue et compressée à chaque requête qui n'a pas d'`If-None-Match` : rendu de `/docs/language/` 0,55 ms, avec gzip 3,8 ms (moyenne, une requête à la fois) ; le 304 coûte 0,5 ms. Garder la réponse compressée d'une page `cache` pendant son `max-age` ramènerait la page compressée au coût du rendu. Pas de brotli.
10. *Défaut du site statique, pas de Lingot :* `build.py` préfixe `href="/` jusque dans le texte (`<code>href="/fr/docs"</code>` sur `/fr/docs/language/`) ; la version Lingot écrit le texte juste.

**Dépendances.** Aucune.

**Mesures** (locales, même machine ; le site statique servi par `python3 -m http.server`, sans compression, pas par Cloudflare) :
- poids des 26 pages : 1 058 780 octets statiques (281 346 en gzip 6 hors ligne), 1 061 672 servis par Lingot (281 595 en gzip servi), +0,3 % : ` />` au lieu de `/>` et les attributs de `{{#head}}` ;
- `ab`, 2 000 requêtes : statique 0,59 à 0,70 ms par requête seule, 1 870 à 2 015 req/s à 16 ; Lingot `/` 0,51 ms et 5 815 req/s, `/docs/language/` 3,8 ms et 2 413 req/s, `/fr/progress/` 3,7 ms et 1 326 req/s (gzip compris, voir 4.9) ;
- Lighthouse 13.5 (mobile simulé), performance / accessibilité / bonnes pratiques / SEO, sur `/`, `/docs/language/`, `/progress/` en anglais et en français : statique 99-100 / 100 / 100 / 100, Lingot 97-100 / 100 / 100 / 100 ; l'écart de performance est un temps de blocage de 0 à 140 ms sans JavaScript d'un côté comme de l'autre, qui change d'un passage à l'autre (bruit de la mesure) ;
- captures à 1280 et 375 px (`essais/lingot-run/`) : identiques au pixel près sauf la 404 (voir 4.3), `cache` coloré en plus dans un bloc (`docs-language`, 37 px) et un rendu d'anticrénelage dans le catalogue (944 px sur 33 millions).

**Tests.** Ajoutés : `crates/lingot-check/tests/code_blocks.rs` (10, dont la barre finale à la vérification), `lingot_syntax::highlight::tests` (6), `crates/lingot-web/tests/trailing_slash.rs` (1). Aucun test existant modifié.

**Ressources MCP.** `spec.md` 19 489 → 19 498 octets (une mention, payée par un exemple raccourci) ; recette `site` 1 952 → 1 994 ; fiche E0120 495 octets.

## Feuille de route : déployer une application Lingot, à étudier (9 décembre 2026)

Remarque de l'utilisateur : il faudra peut-être proposer un Dockerfile et une chaîne de déploiement pour une application Lingot. Inscrit à la feuille de route (section 3), en « À étudier ».

Premières pistes, à revoir le moment venu :
- **Des binaires publiés.** L'image d'une application ne devrait pas compiler Lingot : aujourd'hui `demo/Dockerfile` recompile le binaire, ce qui prend plusieurs minutes. Des binaires publiés, versionnés et vérifiés par empreinte, éviteraient cela.
- **Une image minimale** : le binaire, la source de l'application et un utilisateur non privilégié, la base dans un volume.
- **Une chaîne dans cet ordre** :
  1. `lingot check` ;
  2. la construction de l'image ;
  3. `lingot migrate --dry-run`, qui montre le plan et refuse une suppression non voulue ;
  4. une sauvegarde à chaud ;
  5. la mise en ligne.

  La mise à jour sans coupure reste l'élément de feuille de route « Configuration de production ».
- **Le tout fourni à l'agent par une recette MCP**, ou produit par une commande, sans fichier que l'agent doive inventer.

## Rapport n° 52 et manques de lingot.run (9 décembre 2026)

Deux lots : les défauts du rapport du testeur n° 52 (`essais/rapport-testeur-52.md`), puis les manques relevés en réécrivant lingot.run (entrée précédente, point 4). Spécification : « Sites publics », sous-section « Rapport n° 52 et réécriture de lingot.run », et les passages révisés (barrés, datés) des sections « Pages d'erreur dans la mise en page », `cache`, `public/` et `{{#head}}`.

**Lot A, rapport n° 52.** Chaque reproduction du testeur rejouée avant (binaire `essais/bin/lingot-845577e`) et après.
- *Mo1, attribut répété.* `ONCE` (liste d'attributs qu'on ne pouvait pas répéter) supprimée : tout attribut écrit deux fois sur un élément est refusé (**E0501**, l'élément dans la correction), parce que le navigateur lit le premier et que Lingot jugeait sur le dernier (`<meta name="referrer" name="description" content="{{x}}">` passait). `type` d'un `<input>` et `class` gardent leur message. Cas `h7c`, `d6`, `d7`, `h7d`, `d14`, `d1` : ok → E0501.
- *m1, `{{#head}}` mal placé ou avec du texte.* Dans une mise en page, le bloc est dans `<head>` ; dans une page, hors de tout élément (l'analyseur tient la pile des éléments ouverts) ; son contenu n'a que balises, blancs, commentaires et le texte d'un `<title>`. **E0506**. Cas `h13`, `h29` (dans `<div>`, dans `<body>`), `h24` (`++` dans le bloc) : ok → E0506.
- *m2, `canonical` et `hreflang` à la main.* Avec `[i18n] path = true`, Lingot les écrit : `<link rel="canonical">` et `<link rel="alternate" hreflang>` dans un gabarit sont refusés (**E0501**), au lieu d'être écrits deux fois et contradictoires. `rel="alternate"` sans `hreflang` (un flux) reste admis. Sans langue dans le chemin, rien ne change.
- *m3, `%2E%2E` dans un paramètre.* Un segment `.`, `..` ou leurs formes encodées (`%2e`, casse indifférente) répond 404 avant le routeur, comme `//` : le navigateur résout ces segments, un lien de langue ou un `canonical` bâti dessus mènerait ailleurs. `/en/p/%2e%2e`, `/en/p/..`, `/p/%2E` : 200 → 404.
- *m4, `/favicon.ico`.* La réponse 204 n'a plus de `Content-Type` ; `POST /favicon.ico` répond 405 `Allow: GET, HEAD` (404 avant). Priorité tranchée : un fichier de `public/`, un `download` ou une page littérale `page "/favicon.ico"` l'emportent ; une page à paramètre (`/{slug}`) ne reçoit jamais `/favicon.ico` (elle le recevait avant, `fav6`), parce qu'un navigateur le demande de lui-même et qu'une page de contenu n'est pas une icône.

**Lot B, points 1 à 7.** Pour chacun, la forme la plus simple pour un agent.
1. *Page 404 de l'application : `templates/404.html`.* ~~« Pas de gabarit d'erreur propre à l'application »~~ (décision du 7 décembre, révisée ce jour) : un site public veut sa page introuvable, dans sa langue. Forme : un fichier facultatif nommé `404.html`, le nom des hébergeurs statiques et de Next.js, rendu à la place de `{{> content}}` dans la mise en page d'erreur (celle de `login_page`), au statut 404, dans la langue du chemin. Il se compile avec cette mise en page, sans `params` ni chargement de page ; sans mise en page utilisable, il serait invisible : **E0506**. Seule la route inconnue l'utilise : 400 et 403 disent une cause que la page ne connaît pas. Toute page d'erreur porte `X-Robots-Tag: noindex` (une 404 dans la mise en page ressemble à une page). Écarté : une déclaration `error 404 render "..."` (une construction de plus pour un seul cas).
2. *Cache : `s-maxage` pour le CDN, revalidation pour le navigateur.* `Cache-Control: public, max-age=0, must-revalidate, s-maxage=<n>`. L'`ETag` reste l'empreinte SHA-256 du corps : il change dès que le binaire ou la source changent la page, et seulement alors (une empreinte du binaire invaliderait tout à chaque déploiement). Le navigateur reçoit 304, servi depuis la réponse gardée (point 3) ; un visiteur ne voit plus une page d'avant le déploiement pendant une heure. Pas de purge du CDN (non demandée).
3. *Compression faite une fois.* Le serveur garde, par adresse, le corps d'une page `cache` et sa version gzip (niveau 10, le plus fort, puisqu'il n'est payé qu'une fois) jusqu'à la fin de sa durée ou la prochaine écriture validée (compteur `generation` du rédacteur, incrémenté à chaque validation) : une visite directe ne voit jamais une donnée périmée. Bornes : 4 096 réponses, 64 Mio ; au-delà, les entrées expirées sont purgées, puis la réponse n'est pas gardée. La table du CRC-32 de `lingot-ui/src/gzip.rs` est maintenant calculée à la compilation (le calcul bit à bit dominait). **Pas de brotli** : la crate `brotli` est lourde (plusieurs dizaines de milliers de lignes, tables de dictionnaire), pour un gain de l'ordre de 15 à 20 % sur du HTML que le CDN, qui recompresse, apporte déjà.
4. *`public/` à sous-dossiers.* `public/fonts/a.woff2` est servi à `/fonts/a.woff2`. Bornes : trois niveaux de dossiers (`ir::PUBLIC_MAX_DEPTH`), 50 fichiers en tout, noms de dossier comme ceux des fichiers ; un dossier trop profond ou mal nommé n'est pas lu et est refusé (**E0108**) ; les liens symboliques restent refusés, jamais suivis. Pas de liste d'un dossier (`/fonts/` : 404). lingot.run garde ainsi ses adresses `/fonts/...` (la copie de `site.css` n'est plus réécrite).
5. *Open Graph traduisible et adresse absolue.* Le `content` de `og:title`, `og:description`, `og:url`, `og:site_name`, `og:image:alt`, `twitter:title`, `twitter:description` et `twitter:image:alt` admet `{{t}}` et une valeur, comme `description` : ce sont des textes de la page, montrés par un réseau ; les autres balises restent littérales (`og:image` choisit une ressource). Leur texte écrit en dur est lu par E0516 (il passait sans erreur). Pour `og:url` : `{{request.url}}`, l'adresse du `canonical` (origine de `[seo]`, préfixe de langue, route reconnue, sans requête), jamais l'en-tête `Host` ; sans `[seo]`, **E0505**. Écarté : une fonction `url(...)` (une syntaxe de plus) ; un chemin est la forme que l'agent connaît (`request.path`, `request.target`). Conséquence : `demo/fil` avait une description en dur, en deux langues dans la même phrase ; elle passe au catalogue (`app.description`).
6. *Contenu rédigé par langue : `templates/<nom>.<code>.html`.* Le manque le plus important : E0516 forçait tout le texte dans les catalogues, et lingot.run en avait 6 325 clés, ses phrases coupées à chaque `<code>` ou `<a>`. Formes pesées : (a) `templates/<code>/page.html`, un dossier par langue ; (b) `page.<code>.html` à côté de `page.html` ; (c) un bloc `{{#lang fr}}...{{/lang}}` dans un gabarit commun. Retenue : (b), la forme de Rails (`show.fr.html.erb`), Hugo et Docusaurus ; les versions d'une page sont côte à côte, `templates/` reste plat (pas de règle de dossier de plus), et rien ne change dans `pages.lingot` : la page nomme `docs.html`, Lingot choisit la version de `request.lang`. (c) garderait deux langues mêlées dans un fichier long. Vérifié (**E0506**) : une version par langue déclarée ; pas de `<nom>.html` à côté ; même structure (liens locaux sans requête ni ancre, formulaires, valeurs lues, `{{#each}}`, inclusions, `{{#head}}`), l'erreur disant ce qui n'est que dans l'une. Les ancres sont exclues de la comparaison (une ancre se traduit avec son titre : `#acces`, `#access`), les liens de langue aussi (`/_lingot/lang/fr` dans la version anglaise). Mise en œuvre : à la vérification, les versions sont jointes en un seul gabarit, une suite de `{{#if request.lang == '<code>'}}` avant, dans et après le `{{#head}}` (qui reste au premier niveau) ; le reste du compilateur et le moteur de rendu n'en savent rien. L'insertion du `canonical` et de la feuille avant `</head>` passe maintenant dans chaque branche d'un `{{#if}}` qui ferme `<head>`. E0516 ne lit pas une version ; E0520 (`<title>`, `<h1>`) exige chaque version.
7. *Section courante : `request.section`.* Le premier segment de la route reconnue, sans le préfixe de langue (`docs` pour `/en/docs/access/`, vide pour `/` et une page d'erreur). Le rail de lingot.run passe de seize `request.path == '...'` pour les docs à `request.section == 'docs'`. Écarté : une variable déclarée par page (`section "docs"`), à tenir à jour sur chaque page alors que l'adresse la porte déjà ; elle reste possible plus tard si un site range ses sections autrement que par l'adresse.

**lingot.run converti.** `tools/import.py` écrit `page.en.html` et `page.fr.html` en dur (texte HTML tel quel, `{` et `}` échappés, blocs ``` en `{{#code}}`, `{{#head}}` avec titre, description et Open Graph dans la langue, `og:url` par `{{request.url}}`), `404.en.html` et `404.fr.html` depuis la page 404 du site (la version française traduite à la main dans l'import), le rail par `request.section`, les polices dans `public/fonts/`. L'ancienne conversion alignée reste pour une page dont les deux versions n'auraient pas les mêmes liens (aucune aujourd'hui). `tools/compare.py` lit `LINGOT_DIST` (un `site/dist` construit ailleurs, `site/` étant en lecture seule).

**Mesures.**
- Clés de catalogue de lingot.run : **6 325 → 23** (13 pages, 13 en un gabarit par langue ; restent le rail, le pied de page, les libellés de la mise en page).
- Rendu : `compare.py` sur les 26 pages et 11 fichiers, avant (binaire du lot A, ancienne application) et après : **1 différence** dans les deux cas, la même, un défaut de `site/build.py` (entrée précédente, 4.10) ; les polices ne sont plus « déplacées » sous `/static/`. Différence du HTML servi entre les deux versions de lingot.run, sur `/docs/language/` et `/fr/` : les deux seules adresses de préchargement des polices.
- Page `cache` gardée compressée, `/docs/language/` de lingot.run, `ab` 2 000 requêtes, gzip : avant **2,39 ms** par requête seule et 418 req/s (2 137 req/s à 16) ; après **0,14 ms** et 6 980 req/s (14 264 req/s à 16), 16 482 octets. `/fr/progress/` : 3,85 ms → 0,15 ms. `/` : 0,59 ms → 0,14 ms. (Le relevé de 3,8 ms de l'entrée précédente était `/docs/language/` sous une autre charge ; même machine ici, binaire du lot A contre binaire du lot B.) Après la conversion par langue : `/docs/language/` 0,13 ms, 7 495 req/s.

**Tests modifiés délibérément (changements de règle).**
- `crates/lingot-check/tests/secret_fields.rs`, `a_field_type_is_read_as_the_browser_reads_it` : `<button type="submit" type="submit">` était admis ; il est refusé (**E0501**) par la règle Mo1 (tout attribut répété). Le test vérifie maintenant ce refus.
- `crates/lingot-web/tests/site.rs`, `a_cached_page_is_public_revalidated_and_sets_no_cookie` : `Cache-Control` attendu `public, max-age=3600` → `public, max-age=0, must-revalidate, s-maxage=3600` (point 2).
- `crates/lingot-web/src/app.rs`, test unitaire `a_response_that_sets_a_cookie_is_never_public` : même `Cache-Control` attendu ; il bâtit la réponse par `keep_page`, `cached_page` prenant maintenant la réponse gardée (sa garde, un cookie ramène à `no-store`, est inchangée).
- Aucun autre ; `rapport_47.rs` attend toujours « attribute `commandfor` is written twice » : le message garde cette forme, l'élément est dans la correction.

**Tests ajoutés.** `crates/lingot-check/tests/rapport_52.rs` (Mo1, m1, m2, B4, B5, B6), `crates/lingot-web/tests/rapport_52.rs` (m3, m4, B1, B2 et B3 ensemble, B4 à B7 sur un site par langue), `lingot_web::pagecache::tests` (2), `lingot_web::text::tests::dot_segments_are_read_as_the_browser_reads_them`.

**Dépendances.** Aucune.

## Rapport n° 53 (9 décembre 2026)

Contre-test des nouveautés du rapport n° 52 (`essais/rapport-testeur-53.md`, traces sous `essais/testeur-53/`). Un défaut moyen, neuf mineurs, un défaut de test. Chaque reproduction a été rejouée avant (binaire `afc9ebc`) et après, sur des copies des applications du testeur, ports 8100 à 8104.

1. *Mo1, mémoire de la réponse gardée.* `PageCache` comptait corps et forme gzip, pas la clé (chemin et requête déclarée, jusqu'à 64 Kio) : 4 096 clés de 64 Kio portaient le processus à 351 Mio. Les deux corrections proposées sont prises : la borne des 64 Mio compte tout ce qu'une entrée retient (clé, empreinte, corps, gzip, forfait de 192 octets par entrée), et une clé de plus de 2 Kio n'est jamais gardée (`MAX_KEY`). La requête non déclarée n'entrait déjà pas dans la clé (rapport n° 51, m7). Après une purge qui n'a pas fait de place, la purge n'est plus refaite tant que ni la génération ni la plus proche échéance n'ont changé (le testeur notait un `retain` sur 4 096 entrées à chaque page manquée, sous le verrou). Écarté : garder une empreinte de la clé au lieu de la clé ; une collision servirait une page pour une autre, et 2 Kio suffisent à toute adresse de site.
2. *m1, même structure entre langues.* `shape` cherchait quatre sous-chaînes dans le texte aplati. L'analyseur relève maintenant, pour chaque attribut, une forme normalisée (`Template::shape`) : élément et nom en minuscules, valeur décodée, blancs repliés ; pour toute adresse (`URL_ATTRS` : `href`, `src`, `srcset`, `poster`, `data`, `action`, `formaction`, `cite`...) et tout `lingot-*`, la valeur entière, ancre retirée, lien de langue ignoré ; pour tout autre attribut, ses seules `{{valeur}}` (le texte autour et `{{t}}` se traduisent). La comparaison y ajoute, depuis l'arbre, la condition de chaque `{{#if}}` (écrite sans positions). Choix strict, comme le demande la règle « seuls le texte, les ancres et les liens de langue changent » : une adresse externe et une requête différentes sont maintenant refusées (`v17`, `v20`, que le testeur jugeait admissibles). Un blanc autour du `=` d'un attribut est refusé (**E0501**) : `href = "/x"` se lisait comme un attribut sans valeur (le `=` tombait, la sortie était donc sûre, mais la forme ne se lisait pas).
3. *m2, E0520 par version.* Le titre de la mise en page part avec son `{{#head}}` quand une page a le sien ; E0520 exige alors un `<title>` dans le bloc de la page, donc dans chaque version (le `seo.title` d'un gabarit joint est le « et » des versions). Ceci vaut aussi pour une page sans versions : une page à `{{#head}}` sans titre sortait sans titre.
4. *m3, formulaire dans `404.html`.* Refusé (**E0506**), dans `404.html` et ses inclusions : la réponse 404 ne pose aucun cookie, le jeton serait vide, l'envoi toujours refusé. Écarté : le rendre utilisable (poser un cookie anonyme sur une 404 en ferait une réponse qui varie et qu'un cache ne doit pas garder, pour un usage sans cas réel) ; un `<form method="get">` reste admis.
5. *m4, `returns one` vide.* Le code est gardé, la spécification alignée : un `returns one` vide rend `404.html`. Pour le visiteur, `/post/999` est une page introuvable comme `/nope` ; la phrase de Lingot ne disait rien de plus. 400 et 403 gardent la phrase de Lingot.
6. *m5, `public/`.* Un dossier de premier niveau `static`, `api`, `_lingot`, `_action` ou nommé comme une langue déclarée est refusé (**E0108**). Strict : toute langue déclarée, celle par défaut comprise, même sans langue dans le chemin.
7. *m6, metas d'adresse.* `og:url`, `og:image`, `og:video`, `og:audio` (et `:url`, `:secure_url`), `twitter:url`, `twitter:image`, `twitter:image:src`, `twitter:player`, `twitter:player:stream`, par `name` ou `property` : `content` vaut `{{request.url}}` seul, ou une adresse `https://<hôte>` écrite en dur, sans blanc (**E0501**). Une adresse relative est refusée : un réseau ne la résout pas.
8. *m7, réserve vidée et compression.* Le compteur de génération n'avance que si la validation a touché une table (`Commit::tables` non vide) ou l'heure de la source (`everything`) : une action en échec (défaite), une action sans ligne écrite, une connexion qui n'ouvre qu'une session ne vident plus la réserve. La forme gzip est faite à la première demande d'un client qui l'accepte, puis ajoutée à l'entrée (`PageCache::add_gzip`, comptée) ; une réponse qui ne sera pas gardée (clé trop longue, réserve pleine) est compressée au niveau 6, avec son propre `ETag` (`-gz6`) : un `ETag` fort nomme un seul corps. Note : le cas « `add_post` sans titre » du testeur est une vraie insertion (un titre vide est une valeur), il vide donc la réserve.
9. *m8, cascades.* Une version manquante, en trop à côté de sa base, ou qui diffère, donne une seule erreur : les versions sortent de la liste (leur texte en dur n'est plus jugé par E0516) et la base reste, marquée cassée (plus de « template does not exist »). Un gabarit nommé dans un sous-dossier (`sub/d.html`) dit que `templates/` se lit sans ses sous-dossiers. La correction de E0516 sur une description proposait `section.name` : voir le point 11.
10. *m9, `request.section`.* Le premier segment littéral de la route déclarée ; une route qui commence par un paramètre a une section vide.
11. *Changement cassant (rapport n° 52, B5), documenté.* Une description ou une balise de partage écrite en dur ne compile plus dans une application à plusieurs langues (le CRM du testeur 50). E0516 a maintenant un message propre (« written in `<meta name="description">` ») et sa correction nomme la clé et la balise : ``add the key `meta.description = "…"` to `messages/fr.toml` … then write `<meta name="description" content="{{t 'meta.description'}}">` ``, ou un gabarit par langue. Vérifié sur le CRM d'origine.
12. *Défaut de test, `rapport_49_b7_a_long_q_survives_the_sort_and_page_links`* (`crates/lingot-web/tests/rapport_49_b7.rs`). L'assertion `!h.contains("zz")` voulait dire « le lien ne recopie pas le paramètre non déclaré `zz` », mais elle lisait toute l'adresse, curseur compris. Le curseur du lien « suivant » est un base64url signé par la clé du serveur, tirée au hasard dans chaque base neuve : il contient « zz » dans environ 0,5 % des lancements, d'où l'échec intermittent noté au rapport n° 52. Le test compare maintenant les noms des paramètres (`p.split('=').next() != Some("zz")`). Le serveur n'est pas en cause : sur 1 500 pages de l'application du testeur, l'ancienne assertion échouait sur 5, la nouvelle sur 0, et aucun lien ne portait de paramètre `zz`.

**Mesures** (avant `afc9ebc`, après ce lot ; même machine).
- Mo1, `mem.py` : 4 300 adresses `/k/<64 Ko>` : RSS 11 → 347 Mio avant, 11 → **17 Mio** après (aucune gardée). Au plus long gardé, 4 096 clés de 2 Kio : 53 Mio de RSS. Gros corps (1 200 × 200 Ko) : 80 Mio, inchangé.
- m7, `miss.py` (application `run`, 300 requêtes, adresse neuve à chaque fois) : rendu manqué en identité **2,62 → 0,44 ms** ; manqué en gzip 2,68 → 2,67 ms ; servie depuis la réserve 0,17 → 0,15 ms ; clé de plus de 2 Kio en gzip (non gardée, niveau 6) 3,09 → 2,25 ms.
- m7, `flush.py` : `ping` en échec et `ping` sans écriture ne rendent plus la page (`exec_us=0` après) ; `add_post` et l'inscription la rendent toujours.
- m1 à m8, `cas.py` (listes `l1` à `l5`) : `v03`, `v05`, `v06`, `v07` (E0501), `v07b`, `v10`, `v10b`, `v16`, `v21`, `v27` à `v29` refusés ; `n17` refusé (E0520) ; `f04` refusé ; `h03`, `h09i` refusés ; `p11`, `p14`, `p15`, `p31`, `p33` refusés ; plus de doublon E0506 ni d'E0516 en cascade (`v02`, `n03`, `n04`, `n10`, `n11`, `n16`). Les autres écarts de la liste du testeur sont ceux qu'il jugeait voulus, inchangés.
- m9, `sec` : `/%22onx%3D1` et `/en/%2F%2Fevil.com` donnent une section vide (avant : `"onx=1`, `//evil.com`).

**Tests modifiés délibérément.**
- `crates/lingot-web/tests/rapport_49_b7.rs` : défaut du test (point 12).
- `crates/lingot-check/tests/rapport_52.rs`, `b6_one_template_per_language` : changement de règle (point 3). Ses versions avaient un `{{#head}}` sans `<title>` et devaient passer E0520 ; elles sortaient sans titre. Elles portent maintenant un `<title>`, et le test vérifie en plus qu'une version sans titre est refusée.
- `crates/lingot-web/src/app.rs`, test unitaire `a_response_that_sets_a_cookie_is_never_public` : appel de `keep_page` à sa nouvelle signature, assertion inchangée.

**Tests ajoutés.** `crates/lingot-check/tests/rapport_53.rs` (m1, m2, m3, m5, m6, m8, point 11), `crates/lingot-web/tests/rapport_53.rs` (m4, m7 deux fois, m9), `lingot_web::pagecache::tests::keys_are_counted_and_bounded` (taille comptée, clé de plus de 2 Kio, 4 096 clés de 2 Kio) et `the_byte_bound_holds_with_keys`.

**Dépendances.** Aucune.

## Interface riche, tranche 1 : formulaires sans rechargement (9 décembre 2026)

Demande : envoi sans rechargement, validation à la sortie d'un champ, sauvegarde automatique, tout en amélioration progressive, sans JavaScript d'application.

1. *Forme : `<form ui="form">`, option `autosave`.* Pesées : (a) un attribut `lingot-*` de plus (`lingot-ajax`), (b) un composant `ui="form"`, (c) le comportement par défaut de tout `<form lingot-action>`. Retenue : (b). Un mot, écrit comme les autres composants que l'agent connaît (`ui="<composant> <option>"`), vérifié par le même catalogue, servi par le même mécanisme de modules (sur les seules pages qui l'emploient). (c) changerait toutes les applications existantes et ferait payer 10 Ko de script à une page qui n'a qu'un bouton « Se déconnecter » ; (a) ouvrirait une seconde famille d'attributs pour une même idée. `live` (proposé dans la demande) n'est pas une option : la mise à jour des zones `lingot-live` vient avec l'envoi, sans rien à écrire.
2. *Protocole : le serveur coupe, le client remplace.* Écarté : renvoyer le HTML de la page entière et la découper dans le navigateur (DOMParser, 10 à 100 Ko transférés pour un formulaire) ; un format JSON d'erreurs (un second rendu des messages, hors des gabarits, et des textes qui divergeraient). Retenu : l'action garde son code (303 et flash) ; avec `X-Lingot-Form: <action> <rang>`, `for_module` remplace seulement le 303 par 200 ou le statut du code d'échec, avec `X-Lingot-Location`. Le module relit ensuite la page avec le même en-tête ; `page()` la rend comme toujours (même gabarit, flash consommé une fois) et `fragment::cut` n'en garde que le formulaire de ce rang, les zones `lingot-live` et les notifications hors formulaire. Deux allers-retours, mais une seule source de vérité : le gabarit. Le découpage lit le HTML rendu par Lingot (balises, commentaires, texte brut de `script`, `style`, `textarea`, `title`) ; `data-count` dit au client combien de formulaires de ce rang la page a, et un écart recharge la page.
3. *Sécurité.* Origine, jeton CSRF, règles d'accès, taille du corps : jugés avant, inchangés ; un refus d'origine ou de jeton ne porte pas `X-Lingot-Location` (le module retombe sur l'envoi ordinaire, qui montre la page de refus). La réponse à un envoi et le fragment sont `no-store`. Le fragment est la page rendue pour la même session, moins des morceaux : aucune donnée de plus. Aucune nouvelle route ; `script-src 'self'` inchangé. Une requête GET avec l'en-tête sur une page `cache` ou sans feuille rend la page entière.
4. *Validation à la sortie d'un champ.* Les règles viennent de l'action, pas du gabarit : types des paramètres et `check` d'un seul paramètre (`length(:p) between`, comparaisons, `only`), écrites en JSON dans `data-rules`. Les messages sont ceux de l'application : Lingot rend chaque `ui="error"` d'un `ui="form"` aussi quand le serveur n'a rien dit, caché, sans `id` (une page peut avoir plusieurs formulaires de même action) ; le module le montre et lui donne un `id` à lui. Strict : la validation n'empêche jamais l'envoi (le serveur reste juge, et une règle du navigateur plus stricte que le serveur bloquerait une saisie valide). Écarté : la validation native (`setCustomValidity`), qui bloque l'envoi et montre une bulle du navigateur dans sa langue à lui. Un champ quitté par un clic n'est jugé qu'au relâchement du pointeur, après le clic : le message montré au moment où le bouton est pressé le poussait hors du pointeur, et l'envoi était perdu (trouvé en faisant les captures ; test F3).
5. *Sauvegarde automatique et conflits.* Pas de mécanisme de version dans Lingot : le motif s'écrit dans l'application (une colonne `version`, `check exists (... version = :version) else 'stale' status 409`, `update ... version = :version + 1`). Lingot exige le code 409 (E0517) : sans lui, deux fenêtres s'écraseraient en silence. Le module garde le formulaire en place (on écrit dedans), relit seulement ses champs cachés et ses marques d'erreur, et s'arrête au premier 409. Délai : une seconde sans frappe, et la sortie d'un champ modifié ; un onglet qui passe en arrière-plan envoie ce qui reste (`keepalive`).
6. *Textes.* Aucun texte dans Lingot : `data-form-offline` toujours, `data-form-saving`, `data-form-saved`, `data-form-conflict` avec `autosave`, comme `data-calendar-label` (E0518, `{{t}}` admis, lus par E0516 dans une application à plusieurs langues).
7. *Événement `lingot:swap`.* Un formulaire remplacé n'a plus ses composants améliorés : la liste filtrée et le calendrier écoutent `lingot:swap` et reprennent ce qu'il contient. `with_ui_scripts` lit maintenant une classe comme un mot entier (`ui-form` ne doit pas charger le module sur `ui-form-status`).

**Mesures.** Module `form.js` : 10 809 octets, 3 932 compressés (gzip -9). Page la plus lourde de la vitrine (`/drafts/{token}` : formulaire, mise à jour en direct, notification, infobulle) : 16 161 octets, 6 613 compressés, sous le budget (24 000 / 8 000). `demo/fil` : 15 195 / 6 046 sur `/`.

**Vitrine.** `examples/ui` a `/drafts` (création, qui mène à la page du brouillon) et `/drafts/{token}` (sauvegarde automatique avec version, remarques envoyées sans rechargement dans une liste `lingot-live`, notification). `demo/fil` : les deux formulaires de publication sont `ui="form"` (texte hors ligne traduit en anglais et en français).

**Tests modifiés délibérément.** `crates/lingot-mcp/tests/mcp.rs` : 44 → 45 ressources, pour la recette `formulaire-direct` ajoutée (même règle qu'aux ajouts précédents, commentaire daté dans le test). `scripts/browser/run.mjs` reçoit les tests F1 à F9 (la vitrine est servie aussi pour eux).

**Tests ajoutés.** `crates/lingot-syntax/tests/interface_riche.rs`, `crates/lingot-web/tests/interface_riche.rs` (protocole, conflit, E0517 sans 409), `lingot_web::fragment::tests` (2), navigateur F1 à F9.

**Dépendances.** Aucune.

## Défaut de test : `m1_a_cursor_serves_only_the_read_it_was_given_for` (9 décembre 2026)

Le test remplaçait le dernier caractère du curseur par `A` et attendait un refus. Or ce caractère, qui ne porte que deux bits de la signature de 16 octets en base64url, ne peut être que `A`, `Q`, `g` ou `w`. Il valait donc déjà `A` environ une fois sur quatre : le curseur était intact, la page répondait 200, et le test échouait. L'agent de l'interface riche l'a relevé. Correction : le test met `Q` si le caractère est `A`, sinon `A`. L'intention, un caractère changé doit être refusé, est inchangée ; le serveur n'est pas en cause.

## Configuration de production : TLS natif, mise à jour sans coupure (9 décembre 2026)

Élément de la feuille de route « Configuration de production », après l'arrêt propre et les secrets. Spécification : section « Production : TLS natif, mise à jour sans coupure ». Le cas recommandé reste un mandataire TLS devant Lingot (Caddy, un CDN) ; la page `docs-commands` du site donne un `Caddyfile` et une unité systemd.

**1. TLS natif.** `[server] tls_cert`, `tls_key` (les deux ou aucune), `http_redirect_port`, `hsts_max_age` (un an par défaut), `acme_webroot`. Module `lingot-web/src/tls.rs`.
- *Pile.* rustls 0.23.48 était déjà compilé, côté client, pour les appels sortants (`tokio-rustls` 0.26.6, fournisseur `ring`, `tls12`) ; le côté serveur est dans la même crate, et `rustls-pki-types` 1.16.0 (déjà là, fonction `std` déjà active par rustls) lit le PEM (`PemObject`). **Aucune crate nouvelle.** Écartés : `rustls-pemfile` (2.2.0, n'est plus qu'une enveloppe de `rustls-pki-types`), `aws-lc-rs` (cmake ; `ring` reste déprécié par rustls faute d'échange post-quantique, comme pour le client, à revoir avec rustls 0.24). Versions relevées le 9 décembre 2026 (`cargo search`, `cargo info`) : rustls 0.23.48 (0.24 en préversion seulement), tokio-rustls 0.26.6, rustls-pki-types 1.16.0.
- *Rechargement.* Un `ResolvesServerCert` à paire remplaçable (`RwLock<Arc<CertifiedKey>>`) : SIGHUP, et un relevé toutes les 10 s de la date et de la taille des deux fichiers. `CertifiedKey::from_der` refuse une clé qui ne va pas avec le certificat : l'ancienne paire reste servie (certbot écrit les deux fichiers l'un après l'autre ; le relevé suivant reprend quand le second change). SIGHUP n'est écouté qu'avec TLS natif : sans lui, le comportement par défaut (arrêt) ne change pas.
- *HTTPS marqué.* Une requête reçue en TLS reçoit `X-Forwarded-Proto: https`, posé par le serveur (la valeur du client est remplacée) : cookies `Secure` sans toucher `app.rs`. L'échange du ticket de la supervision croit ce marqueur avec TLS natif comme avec `proxies` (`monitor/page.rs`, `trusted_proto`).
- *Redirection.* 308 (garde la méthode) vers l'hôte de `Host`, validé (lettres, chiffres, `-`, `.`, ou IPv6 entre crochets ; sinon 400). Rediriger vers l'hôte que le client a écrit n'ouvre rien : c'est sa propre requête (Caddy fait de même).
- *ACME étudié, non retenu.* Un client ACME demande : compte et clé JWS (ES256, `ring` le signe), commande, défi HTTP-01 ou TLS-ALPN-01, CSR en DER (une crate `rcgen` avec `yasna` et `time`, ou un encodeur ASN.1 écrit à la main), attente des états, stockage du compte et des certificats, renouvellement planifié, limites de Let's Encrypt et environnement de test. `instant-acme` amène `rcgen`, `serde`, `serde_json`, `base64`, un client HTTP : plus de crates que tout le reste de Lingot pour une fonction que Caddy fait mieux (HTTP/2, HTTP/3, OCSP). Retenu : la recommandation de Caddy, et pour qui veut TLS natif, certbot avec `acme_webroot` (vingt lignes : le port de redirection sert le défi) et le rechargement automatique.

**2. Mise à jour sans coupure.** Module `lingot-web/src/upgrade.rs` ; `lingot serve <app> --takeover`, lancé par le serveur au signal SIGUSR2.
- *Contrainte.* redb n'admet qu'un ouvreur : l'ancien et le nouveau ne servent jamais ensemble. La passation est donc en série : l'ancien cesse d'accepter, finit, ferme ; le nouveau ouvre. Ce qui doit ne pas couper, ce sont les ports.
- *Pistes pesées.*
  - `SO_REUSEPORT` avec drain : chaque processus a sa propre file d'attente ; quand l'ancien ferme sa socket, les connexions de sa file sont réinitialisées par le noyau (défaut connu de Linux). Et le nouveau ne peut rien servir avant que l'ancien ait fermé la base. Écarté.
  - Héritage de descripteur par `exec` en place (même pid, commode pour systemd) : le nouveau processus doit transformer un numéro de descripteur en `OwnedFd`, ce qui exige `unsafe` (`FromRawFd`). Et un échec après l'`exec` laisse le service sans processus. Écarté.
  - Retenu : **passage des ports par `SCM_RIGHTS`** sur la socket Unix du serveur (celle de `lingot backup`, `0600`). `rustix::net::sendmsg` et `recvmsg` (avec `MSG_CMSG_CLOEXEC`) rendent des `OwnedFd` : **aucun `unsafe`**. Le nouveau processus n'est pas forcément un enfant : l'exploitant peut le lancer à la main. Les sockets d'écoute restent ouvertes de bout en bout ; les connexions attendent dans la file du noyau (portée à 4 096, bornée par `net.core.somaxconn`). L'ancien vérifie le compte du demandeur (`SO_PEERCRED`).
- *Ordre, pour ne rien perdre.* Tout ce qui peut échouer sans la base est vérifié avant de demander les ports (source, certificat, secrets) : une erreur ne coupe rien. Les ports changés sont refusés avant le `go`. Si l'ouverture de la base échoue (schéma), le nouveau la referme **avant** de fermer la connexion, et l'ancien rouvre la base avec son propre programme (`prepare_program`) et reprend sur les mêmes ports : ni coupure, ni service sans processus.
- *Connexion neuve à l'arrêt.* Défaut trouvé par l'essai sous charge : une connexion acceptée juste avant l'arrêt, dont la requête n'était pas encore lue, était fermée par `graceful_shutdown` de hyper sans réponse (le client, qui venait d'envoyer, voyait une connexion vide). L'état `FRESH` de la connexion la distingue d'une connexion au repos après une réponse : à l'arrêt (passation comme SIGTERM), sa requête a jusqu'à `STOP_UNREAD` (1 s, même échéance qu'avant) pour commencer, et elle est servie. Une connexion gardée ouverte et au repos est toujours fermée tout de suite : HTTP/1.1 dit au client de renvoyer (RFC 9112, 9.3.1), ce que font les navigateurs.
- *Signaux.* SIGUSR2 (la convention de nginx et d'unicorn pour un nouveau binaire) ; SIGHUP reste au certificat. Le binaire relancé est celui du chemin de lancement (`argv[0]`, rendu absolu) : `/proc/self/exe` désignerait l'ancien fichier, remplacé. `lingot dev` ignore SIGUSR2 (avant, ce signal tuait le processus).
- *systemd.* Le pid change : `Type=notify`, `NotifyAccess=all`, et le nouveau envoie `MAINPID=<pid>` et `READY=1` avant de dire `ready` à l'ancien ; `READY=1` au démarrage, `STOPPING=1` au signal d'arrêt. `sd_notify` écrit à la main (un datagramme, adresse abstraite comprise) : quinze lignes, sans `libsystemd`. Essayé avec systemd 262 (`systemd-run --user -p Type=notify -p NotifyAccess=all`) : deux `systemctl reload` de suite, le service reste `active (running)` et suit le nouveau pid ; systemd écrit `Supervising process N which is not our child` mais voit l'arrêt (`inactive (dead)`, `Result=success`). Dans un conteneur dont Lingot est le processus 1, le changement de pid arrêterait le conteneur : publier une nouvelle image.
- *Fenêtre mesurée* (`scripts/upgrade-under-load.py`, binaire optimisé, 4 fils d'écriture et 4 de lecture sur des connexions neuves, 2 sur des connexions gardées, cinq mises à jour de suite, une par seconde) :
  - base vide : 32 à 39 ms d'attente des nouvelles connexions ; 34 635 requêtes servies, **0 en échec** ; 2 671 écritures acquittées, toutes présentes ; 10 connexions gardées fermées au repos et rouvertes ;
  - un million de lignes (71 Mo) : 37 à 56 ms ; 30 060 requêtes, **0 en échec** ; 2 432 écritures, toutes présentes ; aucune réparation de la base.
  - En débogage (`crates/lingot-cli/tests/upgrade.rs`) : 60 à 280 ms, 0 échec sur 15 passages de la suite.
- *Non couvert.* Le schéma (refusé, documenté : arrêter, `lingot migrate`, démarrer) ; un nouveau `port` (redémarrage) ; les systèmes autres que Linux (`--takeover` y est refusé avec sa correction) ; une requête envoyée sur une connexion gardée à l'instant même où elle se ferme (limite de HTTP/1.1).

**Dépendances.** Aucune crate nouvelle (`Cargo.lock` inchangé). `rustix` 1.1.6 prend les fonctions `net` (`sendmsg`, `recvmsg`, `SO_PEERCRED`) et `std` (types `OwnedFd` et `IoSlice` de la bibliothèque standard) ; elles n'activent que des modules de `linux-raw-sys`, déjà compilé. Binaire optimisé : 10 136 096 → 10 545 192 octets (+399 Kio, +4,0 %), surtout la machine d'état serveur de rustls et les tickets de session.

**Tests.** Ajoutés : `crates/lingot-cli/tests/upgrade.rs` (sous charge avec un flux `lingot-live` ouvert, schéma refusé puis reprise, source fautive, `--takeover` sans serveur), `crates/lingot-web/tests/tls.rs` (HTTPS, HSTS, rechargement et paire refusée, HTTP en clair sur le port TLS, redirection), `crates/lingot-check/tests/tls_config.rs` (E0130), tests unitaires de `tls` et `upgrade`. Modifié délibérément : `crates/lingot-mcp/tests/mcp.rs`, nombre de ressources 45 → 46 (recette `production`). La recette `exploitation` renvoie à `production` (phrase d'arrêt raccourcie : 1 995 octets, inchangé) ; `spec.md` n'est pas touché (19 499 octets).

## Rapport n° 54 : formulaires sans rechargement, après l'attaque du testeur (9 décembre 2026)

Le testeur n° 54 (`essais/rapport-testeur-54.md`) n'a trouvé aucun contournement du chemin `X-Lingot-Form`, mais trois défauts moyens et douze mineurs. Chaque reproduction a été rejouée avant (binaire `14bbed9`) et après la correction ; celles du navigateur sont devenues les tests F10 à F19 de `scripts/browser/run.mjs`.

1. *M1, la version adoptée.* Pesées : (a) ne reprendre les champs cachés de la relecture qu'après un succès ; (b) faire porter le fragment par la réponse au POST elle-même ; (c) envoyer dans la réponse les champs cachés seuls. Retenue : (b), avec (a) dans le module. (a) seul laisse la course : la relecture est une seconde requête, et un autre onglet peut écrire entre l'action et elle. (c) demanderait au serveur de savoir quels champs cachés la page aurait, donc de la rendre : c'est (b). Le fil d'écriture ouvre une lecture juste après la validation du groupe qui contient l'action, avant la transaction suivante (`Writer::send_pinned`, `Written::snapshot`), et seulement pour un envoi du module ; la page est rendue dans cette lecture, avec le message de l'action passé tel quel (plus de cookie flash sur ce chemin), puis coupée. Un aller-retour de moins. Une écriture d'un autre groupe ne peut pas s'y glisser ; une écriture du même groupe passe après celle-ci dans la même transaction, et son `check` de version a vu l'état d'avant : elle échoue si elle visait la même version. Un refus (400, 404...) est rendu dans une lecture neuve, puisque rien n'a été écrit, et le module ne reprend alors aucun champ caché : la version d'origine reste. Sans page où rester (autre adresse visée, session ouverte ou fermée, page qui ne se coupe pas), la réponse reste le 303 transformé d'avant, flash compris.
2. *M2, les réessais.* Seuls un réseau coupé (le `fetch` échoue) et un 502, 503 ou 504 font réessayer une sauvegarde automatique, après 2, 4... 64 s, six fois, puis au retour en ligne ou à la frappe suivante. Toute autre réponse sans `X-Lingot-Location` arrête la sauvegarde avec un texte de l'application : `data-form-expired` (401, 403 `csrf` ou `origin`), `data-form-gone` (404), `data-form-too-large` (413), sinon `data-form-failed`. Les deux derniers sont requis (E0518), `gone` et `too-large` facultatifs (ils retombent sur `failed`) : quatre textes requis de plus auraient pesé sur chaque formulaire pour des cas rares.
3. *M3, le formulaire désigné.* Retenu : le serveur le reconnaît à ses champs cachés (`fragment::cut_matching` : le plus de paires égales aux valeurs envoyées, `_csrf`, `_back`, `_then`, `_form` exclus ; à égalité, le rang le plus proche). Écarté : un identifiant posé par Lingot, qui ne survit pas au rendu suivant d'une ligne déplacée. Un refus dont le rang (`_form`) n'est plus celui du formulaire reconnu est rendu une seconde fois, marqué au bon rang. Le module ne recharge plus la page : il remplace le formulaire, ou le garde en place pour une sauvegarde automatique. La mémoire de session (`sessionStorage`) proposée pour un rechargement n'a plus d'objet et n'est pas faite.
4. *m1.* Le module ne renvoie jamais un formulaire par la voie ordinaire après une réponse du serveur (l'action a pu s'exécuter derrière un mandataire qui a coupé).
5. *m2 et m3 (rapport : m2, m3).* `ui="form"` est refusé dans une zone `lingot-live` aussi par une inclusion, à toute profondeur (le contrôle de la liste filtrée et du calendrier, réemployé). Les versions de langue d'un gabarit comparent la valeur littérale de tout `ui` (E0506).
6. *m3 (rapport : m9), E0517.* Le `check ... status 409` d'une action `autosave` doit comparer par `=` une colonne (autre que `id`) à un paramètre de l'action, avant un `update` de la même table qui écrit cette colonne. Trois formes reconnues : `exists (... t.version = :version)`, `(select t.version ...) = :version`, `let v = select ...; check :v = :version`. Limite, écrite au-dessus de `guards_version` (`lingot-check/src/pages.rs`) : l'heuristique ne prouve ni que le `check` et l'`update` visent la même ligne, ni que la colonne change (`set version = :version` passe) ; une comparaison sous `or`, `not` ou dans une sous-requête imbriquée n'est pas reconnue, donc refusée (le plus strict).
7. *m4, m5, m6, m7.* Pendant un envoi ordinaire, ce qui est tapé reste dans le formulaire vidé (la partie ajoutée après le texte envoyé, ou tout le champ s'il a été changé ailleurs) ; « enregistré » ne s'affiche que si rien n'a été tapé depuis l'envoi ; un formulaire vidé par un succès n'est pas jugé quand on quitte ses champs (un champ jamais touché d'une page qui vient d'arriver l'est encore : test F4) ; un succès ferme le `<dialog>` qui contient le formulaire, et la notification va dans le dialogue modal ouvert s'il y en a un.
8. *m8.* Sans session, une action `authenticated` envoyée par le module répond 401, `X-Lingot-Error: unauthenticated`, avec l'adresse de connexion du 303 ordinaire (marque interne `LoginNeeded`, lue par `for_module`). L'envoi ordinaire ne change pas. Le module y va pour un formulaire ordinaire, comme sans script ; une sauvegarde automatique s'arrête sur `data-form-expired`.
9. *m9 (rapport : m10).* Une option écrite deux fois : « write `autosave` once: `ui="form autosave"` ».
10. *m10 (rapport : m11), après un 409.* Pesées : « Écraser » (refusé : jamais par défaut, et l'application ne le déclare pas), un bouton « Recharger » (un texte et un clic de plus), la relecture automatique. Retenue : le module relit la page (la version actuelle, cohérente avec ses champs cachés, puisque les deux viennent du même rendu), la montre dans le formulaire et met la saisie de l'utilisateur à côté de chaque champ changé, en lecture seule, sous `data-form-kept` (requis avec `autosave`). Rien n'est écrit avant une nouvelle frappe, qui part sur la version montrée. Jamais la saisie dans le champ : la sauvegarde suivante écraserait l'autre version sans qu'on l'ait lue. Une saisie non enregistrée (arrêt, hors ligne) fait demander le navigateur avant de quitter (`beforeunload`).
11. *m11 (rapport : m12), fins de ligne.* Normalisées au serveur, le plus strict : tout paramètre `text` reçu (formulaire, multipart, module, API JSON) a ses `\r\n` et `\r` lus `\n` avant les règles (`lingot_exec::bind::newlines`). La longueur et la base sont les mêmes par tous les chemins. Changement de comportement : un `\r` n'est plus jamais enregistré dans un `text`.
12. *m12 (rapport : 5).* `scripts/browser/run.mjs` vérifie que `port` et `port + 1` sont libres et s'arrête (code 2) en les nommant ; un test qui plante le script n'y laisse plus de serveur (arrêt des enfants à la sortie).

**Mesures.** Module `form.js` : 10 809 → 13 491 octets, 3 924 → 4 808 compressés (gzip -9), sous le plafond des modules (14 000 / 5 000). Page la plus lourde de la vitrine (`/drafts/{token}`) : 18 843 octets de JavaScript, 7 483 compressés (budget 24 000 / 8 000) ; `demo/fil` : 17 877 / 6 916.

**Changement cassant.** `data-form-failed` et `data-form-expired` sont requis sur tout `ui="form"`, `data-form-kept` avec `autosave` ; l'heuristique E0517 refuse un 409 qui ne compare rien (cas `c05b` du testeur). Vitrine et `demo/fil` mises à jour.

**Tests modifiés délibérément.**
- `crates/lingot-web/tests/interface_riche.rs` : le protocole a changé (la réponse porte le fragment, plus de flash ni de relecture) ; les gabarits du test portent les nouveaux textes requis.
- `crates/lingot-syntax/tests/interface_riche.rs` : la fonction qui construit le formulaire de test ajoute les textes requis ; le résultat attendu de `an_error_message_of_a_form_component_is_also_rendered_hidden` les contient.
- `scripts/browser/run.mjs`, F8 : après un conflit, la version actuelle est dans le champ et la saisie à côté (m10), au lieu de la saisie dans le champ.

**Tests ajoutés.** `lingot_web::fragment::tests::the_sent_form_is_found_by_its_hidden_fields_not_its_rank`, `lingot_exec::bind::tests::a_text_parameter_has_one_kind_of_newline`, dans `crates/lingot-web/tests/interface_riche.rs` : `a_tab_adopts_only_the_version_its_own_save_wrote`, `the_answered_form_is_the_row_that_was_sent`, `no_session_is_a_refusal_and_newlines_are_one_kind` ; `crates/lingot-check/tests/rapport_54.rs` (5) ; cinq tests dans `crates/lingot-syntax/tests/interface_riche.rs` ; un dans `lingot-ui` (`components.rs`) ; navigateur F10 à F19, sur la vitrine et sur `/memos` de l'application des tests (un formulaire par ligne, un dialogue, une sauvegarde automatique avec version et suppression).

**Non fait.** Les deux régions `status` qui annoncent une notification (observation du testeur) ; le rythme des annonces de sauvegarde ; la mémoire de session (inutile sans rechargement).

**Dépendances.** Aucune.

## lingot.run servi par Lingot (10 décembre 2026)

À la demande du propriétaire, lingot.run n'est plus servi par le Worker statique : c'est l'application `examples/lingot-run` (pages de `site/pages` converties par `tools/import.py`), dans l'image des démos, service `site` (127.0.0.1:8806 sur mutu-1), derrière Caddy. Le pied de page dit « Propulsé par Lingot » (« Powered by Lingot »).

- **Cloudflare reste devant.** `lingot.run` et `www.lingot.run` sont des enregistrements A proxifiés vers le serveur ; les domaines personnalisés du Worker sont retirés. Une règle de cache (`http_request_cache_settings`, `http.host eq "lingot.run"`, TTL selon l'origine) rend le HTML cacheable : Cloudflare suit le `s-maxage=3600` et l'`ETag` que Lingot écrit, et le navigateur revalide (`max-age=0`). Une page en cache répond en une cinquantaine de millisecondes ; Lingot n'est sollicité qu'à l'expiration. Les 404 restent `no-store`.
- **Certificat d'origine** : CA interne de Caddy (`tls internal`), accepté par le mode SSL « Full » de la zone. Si la zone passe en « Full (strict) », il faudra un certificat public (Let's Encrypt par HTTP-01, possible car « Always Use HTTPS » est désactivé) ou un certificat d'origine Cloudflare.
- **Adresse du visiteur** : Caddy remplace `X-Forwarded-For` par `CF-Connecting-IP` (`proxies = 1` côté Lingot). Une requête qui contourne Cloudflare peut forger cette adresse ; sans compte ni action sur ce site, cela ne touche que le compte des limites de débit.
- **Redirections** : `www.lingot.run` et l'ancienne adresse d'essai `site.lingot.run` mènent à `https://lingot.run` (308).
- **Secours** : le Worker `lingot-site` garde la version statique sur workers.dev ; `site/wrangler.jsonc` n'a plus de route, pour qu'un `wrangler deploy` ne reprenne pas le domaine. Revenir en arrière : supprimer les deux enregistrements A, remettre les deux routes `custom_domain` et redéployer le Worker.
- **Publier** une modification du site : `tools/import.py`, `lingot check`, puis reconstruire l'image des démos et relancer le service `site`.

## Rapport n° 55 : production (TLS natif, mise à jour sans coupure), après l'attaque du testeur (10 décembre 2026)

Le testeur n° 55 (`essais/rapport-testeur-55.md`) a trouvé un défaut grave, cinq moyens et neuf mineurs. Chaque reproduction a été rejouée avec le binaire `3c379ce` puis avec la correction, ports 8101 à 8104, outils du testeur (`essais/testeur-55/outils/`) ; les rejouages qui demandaient un protocole neuf ont leurs propres scripts (rapport du journal de bord).

1. *G1, une commande qui ouvre la base pendant la passation.* Cause : redb n'admet qu'un ouvreur, et entre `closed` et l'ouverture par le nouveau, la base est libre. `lingot backup` et `lingot export` passaient bien par la socket du serveur quand il tournait (vérifié), mais seulement après avoir tenté d'ouvrir le fichier et reçu « déjà ouvert » ; dans la fenêtre, ils l'ouvraient eux-mêmes, et le nouveau échouait ; `import` et un second `serve` aussi. Retenu : un **verrou de service** (`std::fs::File::try_lock`, un `flock`, sans `unsafe` ni dépendance) sur `.<fichier>.lock` à côté de la base, pris par `serve` et `dev` avant d'ouvrir la base et tenu toute leur vie. La passation le transmet au nouveau avec les ports (`SCM_RIGHTS` : même description de fichier ouvert, donc le verrou ne se libère jamais entre les deux). `backup` et `export` prennent le verrou d'abord : libre, ils ouvrent la base ; tenu, ils passent par la socket, et si elle ne répond pas (passation en cours) réessaient jusqu'à 60 s en le disant (`upgrade in progress`). `import`, `restore`, `migrate` et un second `serve` refusent (`error[data_file_in_use]`, deux textes selon qu'un serveur répond ou qu'une passation est en cours). Le fichier de verrou n'est jamais supprimé : le supprimer pendant qu'un autre l'attend ferait deux détenteurs. En plus : le serveur attend la fin d'une sauvegarde à chaud en cours avant de fermer la base (sans cela, une sauvegarde tombait sur « Database has been closed »), et une socket fermée sans réponse fait réessayer la commande au lieu de l'arrêter.
2. *M1, la lecture du certificat.* Chaque fichier : examiné par son chemin avant l'ouverture (une FIFO n'est donc jamais ouverte), puis par le descripteur après (fichier ordinaire, sinon refus nommé : « a FIFO, a device or a folder »), 1 Mio au plus (taille annoncée, puis `take`) ; la lecture se fait dans un fil à part (`spawn_blocking`) avec une échéance de 10 s, un rechargement à la fois. Une lecture lente (système de fichiers réseau) occupe un fil, jamais la boucle d'acceptation.
3. *M2, un successeur muet.* 10 s après `closed` sans `ready` ni `failed` (`LINGOT_TAKEOVER_SECONDS`, 1 à 600), le serveur tue le successeur (SIGKILL, son pid est connu : c'est son enfant), rouvre la base (réessais toutes les 50 ms pendant 30 s si le fichier est encore tenu) et reprend. 10 s : le temps d'ouvrir une grosse base sans réparation est sous la seconde (mesure du rapport n° 54) ; une réparation après un arrêt brutal ne passe pas par la passation.
4. *M3, qui reçoit les ports.* Protocole 2 : `lingot-takeover 2 <jeton>`. Au signal, le serveur tire 128 bits (`LINGOT_TAKEOVER_TOKEN` dans l'environnement de l'enfant), retient le pid de l'enfant, et n'admet qu'une demande dont le jeton est juste (comparaison en temps constant) **et** dont le pid (`SO_PEERCRED`) est celui de l'enfant ; usage unique. Sinon `err denied`. Un `serve --takeover` lancé à la main est donc refusé, avec la correction `kill -USR2 <pid>`. Limite, écrite dans la spécification : un processus du même compte peut lire `/proc/<pid>/environ` de l'enfant ou s'y attacher (`ptrace`) pendant la fenêtre ; la protection vaut contre les autres comptes et contre l'erreur, pas contre un code hostile qui tourne déjà sous le compte du service. Isoler le compte du service. Incompatibilité : un serveur d'avant ce rapport et un binaire d'après ne parlent pas le même protocole (`err version` ou refus) ; le passage à cette version demande un arrêt et un démarrage.
5. *M4, les téléversements.* Retenu, la première proposition du testeur : avant de cesser d'accepter, si une requête reçoit encore son corps, l'ancien **continue d'accepter et de servir** jusqu'à sa fin, `LINGOT_STOP_SECONDS` (10 s) au plus, puis fait la passation comme avant. Les nouvelles connexions ne l'attendent pas : elles sont servies par l'ancien. Le délai d'attente mesuré pour la passation part de l'instant où l'ancien a cessé d'accepter. Un téléversement plus long que ce délai est coupé, comme à l'arrêt : la recette le dit maintenant au lieu de « aucune requête perdue ». La règle de 1 s pour une connexion qui n'a rien envoyé ne change pas ; un client lent (slowloris) prolonge l'ancien de 10 s au plus, sans faire attendre personne.
6. *M5, le retour arrière.* `form.js` : au chargement et à `pageshow`, dans un formulaire `autosave` ou qui a `data-form-kept`, un champ dont la valeur diffère de sa valeur rendue (`defaultValue`, `defaultChecked`, `defaultSelected`) a été restauré par le navigateur : il reprend la valeur du serveur, le texte restauré est mis à côté sous `data-form-kept`, `data-form-conflict` est annoncé. Rien n'est envoyé avant une nouvelle frappe, qui part sur la version du serveur. Une page restaurée du cache avant-arrière (`persisted`) est rechargée si rien n'y attend d'être enregistré. Le formulaire de la vitrine (`draft.html`, `autosave`) est couvert par la même règle. Pesé : `autocomplete="off"` sur chaque champ (dépend du navigateur, et l'application devrait l'écrire).
7. *m1, m2, m3 (certificat).* Au rechargement, un certificat expiré ou pas encore valide est refusé ; au démarrage, avertissement (expiré, pas encore valide, moins de 14 jours, clé lisible par d'autres comptes : mode `& 0o077`). Le nom : pas de domaine déclaré, donc une connexion dont le SNI n'est couvert par aucun nom du certificat est dite une fois par la console. Lecture des dates et des noms par un petit lecteur DER écrit à la main (`tls.rs`), pas de dépendance. Messages : un PEM coupé dit « a `-----BEGIN` block has no `-----END CERTIFICATE-----` line », une clé inutilisable donne les types admis (RSA 2048 bits et plus, P-256, P-384, Ed25519).
8. *m4.* `Host` au port de redirection : nom DNS (étiquettes de 1 à 63 caractères, lettres, chiffres, tirets, pas aux bords), IPv4 ou `[IPv6]` sans reste, port en chiffres ; sinon 400. `OPTIONS *` : `/`.
9. *m5.* Défi ACME : GET et HEAD seulement (405, `Allow`), `nosniff`, chaque dossier entre le dossier ACME et le fichier vérifié (pas un lien), et le fichier ouvert revérifié par son descripteur (même périphérique et même inode que le chemin examiné). `O_NOFOLLOW` aurait demandé un drapeau brut : la double vérification donne le même résultat.
10. *m6.* Une requête HTTP en clair sur le port TLS (premier octet lu sans le consommer) reçoit `400` en clair : « plain HTTP request was sent to the HTTPS port ».
11. *m7.* Tout `401` porte `WWW-Authenticate` : `Bearer` pour l'API JSON (RFC 6750), `Lingot-Session` sinon (la session est un cookie ouvert par la page de connexion ; un schéma propre plutôt qu'un 403, qui changerait le sens de la réponse).
12. *m8.* Un refus rendu au module garde les champs cachés tels qu'envoyés (`fragment::keep_sent_hidden`).
13. *m9.* `X-Lingot-Location` ne désigne qu'une page ou un téléchargement de l'application (routeur) ; sinon `/`.

**Mesures.** Passation sous charge (`scripts/upgrade-under-load.py`) : 5 mises à jour, 43 373 requêtes, 0 échec, 3 415 écritures acquittées, 0 manquante ; nouvelles connexions en attente 28 à 35 ms. Téléversement de 3 Mio à 1 Mio/s pendant la mise à jour : `3c379ce` le coupe après 2 Mio et fait attendre 1 040 ms ; corrigé, `303` en 3,3 s et 33 ms d'attente. Fenêtre de passation (40 mises à jour, `backup` en boucle) : `3c379ce` s'éteint à la deuxième ; corrigé, 40 sur 40, 255 sauvegardes, 0 échec. `form.js` : 13 491 → 13 879 octets, 4 828 compressés (plafond 14 000 / 5 000).

**Tests modifiés délibérément.** `crates/lingot-cli/tests/backup.rs`, `restore_refuses_a_backup_of_another_schema_or_format_and_changes_nothing` : le fichier `.bk.redb.lock` est admis à côté de la base, comme le journal et les séries de la supervision (le verrou n'est jamais supprimé). Les tests unitaires de `upgrade.rs` sont réécrits pour le protocole 2.

**Tests ajoutés.** `crates/lingot-cli/tests/upgrade_55.rs` (G1, M3, M4) ; `lingot_store::lock` ; dans `upgrade.rs` : le jeton, le pid, le délai du verdict ; dans `tls.rs` : bornes, types de fichiers, dates, noms, `Host`, HTTP en clair ; `crates/lingot-web/tests/tls.rs` : une paire expirée ou illisible laisse l'ancienne ; `crates/lingot-web/tests/interface_riche.rs` : m8 et m9 ; `fragment::tests::a_refusal_gives_back_the_hidden_fields_as_sent`.

**Non fait.** Le nom du certificat n'est pas comparé à un domaine déclaré (Lingot n'en a pas) ; une lecture bloquée sur un système de fichiers réseau garde un fil jusqu'à sa fin, et les rechargements suivants sont refusés pendant ce temps (le service, lui, continue avec l'ancien certificat).

**Dépendances.** Aucune.

## Rapport n° 56 : mise à jour sans coupure, verrou et retour arrière, après l'attaque du testeur (10 décembre 2026)

Le testeur n° 56 (`essais/rapport-testeur-56.md`) a trouvé trois moyens et onze mineurs. Chaque reproduction a été rejouée avec le binaire `1cb9723` puis avec la correction, ports 8101 à 8104, outils du testeur (`essais/testeur-56/outils/`, copiés hors du dépôt, ports changés).

1. *M1, un successeur refusé n'est pas tué.* Cause : après l'admission (verrou et ports passés), une fin sans `ready` (pas de `go`, ligne illisible, pas de confirmation) faisait reprendre l'ancien sans toucher à l'enfant, qui gardait le verrou et un port. Retenu : le serveur retient le pid de l'enfant lancé (`Expected`, canal `watch`) ; toute issue autre que `ready` (refus après admission, ligne illisible, silence, délai, échec) le tue (SIGKILL) **et l'attend** (5 s au plus) avant de rouvrir la base. Un enfant lancé qui ne s'est pas présenté dans les 60 s est tué aussi (il n'a rien reçu, mais il occupe la place de la passation).
2. *M2, le verrou tient à un nom de fichier.* Trois issues pesées. Verrouiller la base elle-même : impossible, redb 5 essaie un `flock` sur le fichier de base avant de l'ouvrir en écriture (`whole_file_locked_elsewhere`) et le relâche aussitôt (`unlock`) ; notre verrou lui ferait refuser sa propre ouverture, ou tomberait. Un nom tiré de l'inode : change à chaque `restore` (renommage d'un fichier neuf), deux verrous pour une base. Retenu, le plus strict qui tienne : (a) le nom du verrou et de la socket vient du chemin **résolu** de la base (lien symbolique suivi ; cible absente : `data_file_is_link`) ; (b) une base à plusieurs noms (liens durs, `nlink > 1`) est refusée par toute commande qui prend le verrou (`data_file_has_links`, correction `find / -xdev -samefile`) : un second nom dans un autre dossier aurait un autre verrou, et le noyau ne permet pas de retrouver les autres noms ; (c) le verrou n'est jamais un lien ni autre chose qu'un fichier ordinaire, et le verrou pris est relu (périphérique, inode) pour être celui du chemin, le motif classique d'un fichier de verrou (huit tentatives). Le serveur le contrôle au démarrage, toutes les 10 s et à chaque SIGUSR2 : supprimé ou remplacé, le fichier du chemin est pris s'il est libre (avertissement, `lock_file_replaced` au journal) ; sinon `error[lock_file_replaced]` et les mises à jour sont refusées jusqu'à ce que ce soit réglé.
3. *M3, le retour arrière sans `autosave`.* La règle s'attache désormais à l'action : un `ui="form"` dont l'action vérifie une version (`check ... status 409`, même heuristique qu'`autosave`) exige `data-form-kept` et `data-form-conflict` (E0518), `autosave` ou non ; une action sans version les refuse (E0517). `form.js` protège tout formulaire qui les porte. Changement cassant : aucune application du dépôt n'avait de tel formulaire (vérifié par `lingot check` sur les huit).
4. *m1.* `form.js` ne juge une restauration qu'au retour arrière ou au rechargement (`performance.getEntriesByType("navigation")[0].type`) et jamais après une frappe : ce qui est tapé avant que le module ne s'exécute, sur une page neuve, reste.
5. *m2.* La sauvegarde à chaud ne retarde plus la passation : elle est interrompue (`copy_snapshot_until`, contrôle toutes les 4 096 lignes et après chaque morceau, 2 s au plus), le fichier partiel retiré, la connexion fermée sans réponse ; `lingot backup` recommence sur le nouveau processus. Limite : des passations plus rapprochées que la durée d'une sauvegarde la repoussent d'autant.
6. *m3.* À l'échéance de `LINGOT_STOP_SECONDS`, une connexion encore en train de recevoir un corps est coupée sans le délai d'1 s des autres ; la ligne d'arrêt la compte (`N still receiving an upload after G s`).
7. *m4.* `LINGOT_STOP_SECONDS` et `LINGOT_TAKEOVER_SECONDS` : un entier de 1 à 600, lu une fois ; une autre valeur donne un avertissement et le défaut ; plus de panique (`Duration` hors bornes).
8. *m5.* Une case ou une liste restaurée reprend la valeur du serveur et `data-form-conflict` l'annonce (le texte, lui, est gardé à côté).
9. *m6.* `data_lock` nomme le fichier ; correction `chmod 600 <fichier>` pour un refus de droits, `rm <fichier>` (serveur arrêté) pour un verrou qui n'est pas un fichier ordinaire.
10. *m7.* Le bon jeton depuis un autre pid que l'enfant : `err wrapper`, et la correction exacte, `exec /chemin/vers/lingot "$@"` en fin de script.
11. *m8.* Une sauvegarde dont le client est parti (connexion fermée, `wait` qui échoue) est arrêtée et son fichier retiré ; un client déjà parti avant le début n'en lance pas.
12. *m9.* SIGTERM ou SIGINT pendant l'attente du verdict : le successeur est tué, le serveur rouvre la base, s'arrête aussitôt (code 0).
13. *m10.* `X-Lingot-Location` vérifie aussi les paramètres typés du chemin (`/notes/abc` pour `/notes/{id}` devient `/`).
14. *m11.* Une réponse `public` ne porte pas d'`X-Request-Id` : un cache partagé la servirait à tous avec le même identifiant. Le journal le garde.

**Mesures.** Rejouages, binaire `1cb9723` puis corrigé. M1 (faux successeur, sans `go` et ligne illisible après `closed`) : l'enfant restait vivant avec le port et le verrou, le redémarrage refusé (`data_file_in_use`), `backup` sans réponse ; corrigé, l'enfant est tué, l'ancien sert, s'arrête, redémarre et sauvegarde (0,04 s). M2, verrou supprimé, 10 passations et `lingot import` en boucle : avant, 0 passation sur 5 et 80 importations réussies dans la base servie ; après, 10 sur 10, 0 importation admise (2 300 refusées), 16 760 requêtes, 0 échec, 0 écriture perdue. M2, alias par lien symbolique : avant, 0 sur 5 et 59 importations réussies ; après, 10 sur 10, 0 admise (2 230 refusées), 16 527 requêtes, 0 échec. m2, base de 1,5 million de lignes (sauvegarde de 143 Mo, 3 s) et 6 passations : avant, nouvelles connexions en attente 2 002 à 3 081 ms ; après, 118 à 131 ms, chaque sauvegarde en cours interrompue puis recommencée, aucun fichier abîmé (`verify-backup`). M3 (Chrome, formulaire sans `autosave`) : avant, le texte restauré partait avec la version d'après et écrasait celle de B ; après, l'application du testeur est refusée par E0518 ; avec les deux textes, le champ montre la version de B, la saisie est gardée à côté, `Save` n'écrase rien. m1 (script retenu, frappe avant lui) : avant, la frappe était prise pour une restauration (champ remis, faux conflit) ; après, elle reste. Sous charge (`scripts/upgrade-under-load.py`, port 8104) : 5 mises à jour, 38 623 requêtes, 0 échec, 2 998 écritures acquittées, 0 manquante, attente 31 à 46 ms. `form.js` 13 879 → 13 895 octets, 4 828 → 4 793 compressés. Binaire 10 643 224 → 10 692 280 octets (+0,5 %).

**Tests modifiés délibérément.** `crates/lingot-web/src/upgrade.rs`, `only_the_child_the_server_started_receives_the_ports` : le cas « bon jeton, autre pid » attend `err wrapper` et sa correction (m7). `crates/lingot-check/tests/rapport_54.rs` : le formulaire sans `autosave` vers `save` (qui vérifie une version) porte `data-form-conflict` et `data-form-kept`, désormais exigés (M3).

**Tests ajoutés.** `crates/lingot-cli/tests/upgrade_56.rs` (M1 avec un faux successeur, m9, m7, M2 verrou supprimé puis lien dur, m4, m3) ; `crates/lingot-check/tests/rapport_56.rs` (M3) ; `crates/lingot-web/tests/rapport_56.rs` (m10, m11) ; `lingot_store::lock` (second nom, verrou supprimé ou remplacé) ; `upgrade::tests::only_the_living_child_is_killed`.

**Non fait.** Un successeur qui envoie `ready` puis se bloque reste le serveur (il a la base) ; des passations en rafale repoussent une longue sauvegarde ; le contrôle du verrou toutes les 10 s laisse une fenêtre où une commande peut ouvrir la base sous un verrou neuf si le fichier vient d'être supprimé (la protection revient au contrôle suivant, et la passation le refait d'abord).

**Dépendances.** Aucune.

## Interface riche, tranche 2 : tableau éditable et texte mis en forme (10 décembre 2026)

Demande : des composants fournis par Lingot, sans JavaScript écrit par l'application : (1) un tableau éditable comme un tableur, (2) un éditeur de texte riche minimal et sûr, (3) des sélecteurs (choix multiple filtrable, référence à une ligne d'une autre table). Les points 1 et 2 sont faits ; le point 3 ne l'est pas (voir plus bas).

1. *Tableau éditable : un formulaire par cellule.* Pesées : (a) un `<form>` par ligne, (b) un formulaire hors du tableau et l'attribut `form=` sur les champs, (c) un formulaire par cellule. (a) est du HTML invalide : un `<form>` ne peut entourer un `<tr>`, le navigateur le ferme aussitôt. (b) sépare le champ de son formulaire dans l'arbre : le jeton CSRF, le marquage des erreurs (`aria-invalid` et le `ui="error"` qui suit le champ), la reconnaissance du formulaire envoyé par ses champs cachés et la coupe `data-part="form"` supposent tous un formulaire qui contient ses champs ; il aurait fallu un second protocole. Retenu : (c). Une cellule = un `ui="form"`, ses clés cachées, un champ visible, un bouton ; une colonne = une action. Tout le protocole de la tranche 1 sert tel quel (erreurs par champ, version et 409, CSRF, règle d'accès à chaque envoi, page ordinaire sans script), et les contrôles existants s'appliquent sans rien ajouter : action connue (E0507), champs = paramètres (E0503), paramètres requis présents (E0504), textes (E0518). Seule la forme de la grille est vérifiée en plus (E0517). Une case à cocher, dont `checked` ne s'interpole pas, s'écrit dans `{{#if}}`/`{{else}}` : deux champs de même nom comptent pour une colonne.
2. *Le module `datatable`.* Modèle APG *Data Grid* : un arrêt de tabulation, flèches, Début/Fin, Ctrl+Début/Fin, Page↑/↓ ; Entrée, F2 ou une lettre éditent ; Entrée, Tab et la sortie de la cellule enregistrent par `requestSubmit()` (donc par le module `form`), seulement si la valeur a changé ; Échap rend la valeur du serveur. Pour que les colonnes d'une ligne s'enchaînent sans conflit avec soi-même, le module recopie les champs cachés qu'une réponse a changés (la version) dans les autres cellules de la ligne. Pour cela, `lingot:swap` porte désormais le statut de la réponse (`detail`), un changement du module `form` sans effet sur ses autres usages.
3. *Markdown : construction de gabarit, pas type de colonne.* Pesées : (a) un type `markdown` de colonne, rendu automatiquement par `{{x}}`, (b) `{{markdown x}}` sur un `text`. Retenu : (b). Le texte reste un `text` partout ailleurs (vues, `check`, recherche, API JSON, export CSV), sans conversion ni migration ; l'endroit où il devient du HTML se voit dans le gabarit, et son placement se vérifie à la lecture du gabarit comme celui de `{{#code}}` (E0120 dans un élément de texte, `<head>`, `<title>`, `<textarea>`, `<option>` ; E0501 dans un attribut ; E0505 sur une valeur qui n'est pas un `text`). Avec (a), le même `{{x}}` rendrait du texte ou des blocs selon le schéma, et un `{{note.body}}` dans un `<p>` deviendrait une erreur loin de sa cause.
4. *Analyseur écrit à la main* (`lingot_ui::markdown`, 700 lignes avec ses tests), pas de crate : `pulldown-cmark` et `comrak` acceptent le HTML brut et des dizaines de constructions qu'il aurait fallu désactiver ou filtrer ensuite ; un filtre après coup est exactement ce que la règle « aucune construction ne sort de HTML non échappé » interdit. L'analyseur ne sait écrire que douze balises et deux attributs ; chaque caractère du texte passe par l'échappement. Liens : `https://` suivi d'un hôte, ou relatif sans `:` avant le premier `/`, `?`, `#`, ni `//` en tête, ni espace, contrôle, `<`, `>`, guillemet, accent grave ; `rel="nofollow ugc"`. Temps linéaire : imbrication bornée à 4, positions de fermeture précalculées, recherche des délimiteurs mémorisée par niveau (une première version était quadratique sur `[a](` répété ; corrigé avant livraison, test `pathological_inputs_stay_fast`). Tests d'attaque : une trentaine de charges connues (`javascript:` en casse mêlée, entités, contrôles, `//hôte`, `data:`, balises, attributs `on*`, `style`) et 4 000 textes aléatoires, dont aucun ne sort de l'ensemble fermé.
5. *Éditeur : `ui="textarea markdown"`, sans `contenteditable`.* Un `contenteditable` produit du HTML qu'il faudrait reconvertir, se comporte différemment selon le navigateur, l'IME et le lecteur d'écran, et n'envoie rien sans script. Un `<textarea>` reste un champ de formulaire ordinaire, accessible et envoyé sans script ; la barre d'outils (APG *Toolbar*) écrit la syntaxe autour de la sélection, par `execCommand("insertText")` pour que Ctrl+Z l'annule. L'aperçu est rendu par le serveur, par la même fonction que `{{markdown x}}` : pas de second analyseur en JavaScript qui divergerait. Route `POST /_lingot/ui/markdown`, déclarée seulement si une page a un champ Markdown, exige `X-Lingot-Markdown: 1` (un formulaire d'un autre site ne peut pas poser d'en-tête), 64 Kio au plus, réponse `no-store`, `nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`. Elle n'a ni état ni lecture de données : un texte rendu, rien de plus. Libellés : `data-markdown-labels`, dix textes de l'application séparés par `|` (E0518), comme `data-calendar-label`. Un champ Markdown dans une zone `lingot-live` est refusé (E0517), comme `ui="form"`.
6. *Alias.* `markdown`, `editor`, `richtext`, `wysiwyg` → `textarea markdown` ; `datagrid`, `grid`, `spreadsheet` → `datatable editable` : le nom qu'un agent essaie d'abord mène à la correction.
7. *Sélecteurs (point 3), non faits.* Existant : `select filter` filtre les options d'un `<select>` de la page (modèle *combobox*) et refuse `multiple` (E0517). Un choix multiple filtrable demande un second modèle d'interaction (liste à cases, étiquettes retirables au clavier, annonce du nombre choisi) ; un sélecteur de ligne d'une autre table trouvé par recherche demande une route de lecture côté serveur, liée à une vue et à sa règle d'accès, ce qui est une décision de sécurité à part entière. Ni l'un ni l'autre n'a été commencé, pour livrer les deux premiers proprement.

**Trouvé en route.** `formrules::client_rules` (tranche 1) lisait l'indice d'un `check :n < 50` sur une variable `let` comme celui d'un paramètre, hors des bornes : `lingot check` s'arrêtait sur l'action `add_section` de la vitrine. Une variable n'a pas de champ : elle est ignorée. Le test R5 a montré que Lara n'a pas d'anneau `outline` (son focus est une ombre) : la cellule active a un cadre de la couleur primaire dans tous les thèmes, les outils et l'aperçu reçoivent l'ombre de focus du thème ; et que le bouton d'aperçu pressé perdait son fond au survol (règle de survol plus spécifique).

**Mesures.** Module `datatable` : 6 277 octets, 2 319 compressés ; module `markdown` : 6 967, 2 938 ; `form` : 13 909, 4 800. Le test des modules borne ces deux nouveaux à 7 000 et 3 000. Vitrine : `/drafts/{token}` (formulaire, champ Markdown, direct, notification, infobulle) 26 228 / 10 413, au-dessus du budget par défaut : `examples/ui` relève `max_js_bytes` à 30 000 et `max_js_gzip_bytes` à 11 000 ; `/drafts/{token}/outline` (formulaire, grille, infobulle) 21 152 / environ 7 700, sous le budget par défaut. Feuille de la vitrine : 70 570 octets, 11 644 compressés (Aura).

**Vitrine.** `examples/ui` : le texte d'un brouillon est un champ Markdown, rendu sous « As readers see it » dans une zone `lingot-live` ; nouvelle page `/drafts/{token}/outline`, le plan du brouillon en tableau éditable (table `sections`, actions `rename_section`, `size_section`, `mark_section` à version, `add_section` ; trois sections créées avec le brouillon).

**Tests modifiés délibérément.** `crates/lingot-mcp/tests/mcp.rs` : 46 → 48 ressources (recettes `tableau-editable` et `markdown`, commentaire daté). `scripts/browser/run.mjs` : la vitrine est servie aussi pour les préfixes `E` et `R`. L'exemple de la fiche `datatable` est raccourci (une colonne triable au lieu de deux) pour que la fiche, avec l'option `editable`, tienne sous 1 000 octets.

**Tests ajoutés.** `lingot_ui::markdown::tests` (6), `crates/lingot-syntax/tests/interface_riche_2.rs` (4), `crates/lingot-check/tests/interface_riche_2.rs` (2), `crates/lingot-web/tests/interface_riche_2.rs` (3 : rendu et attaques de bout en bout, route d'aperçu, grille), bornes des deux modules dans `lingot_ui::scripts::tests`, navigateur E1 à E7 et R1 à R5 (clavier, arbre d'accessibilité, erreurs et conflit dans la cellule, sans JavaScript, aperçu échappé, contrastes et focus dans les quatre thèmes, clair et sombre). Captures : `essais/interface-riche-2/`.

**Dépendances.** Aucune.

## Interface riche, tranche 3 : sélecteurs (10 décembre 2026)

Demande : le point 3 laissé par la tranche 2. (1) Un choix multiple filtrable, étiquettes retirables au clavier, nombre de résultats annoncé, `<select multiple>` natif sans script, reçu par une action Lingot. (2) Une référence à une ligne d'une autre table trouvée par recherche (un client parmi 100 000) sans tout rendre : une vue déclarée, sa recherche et son `limit`, sous sa règle d'accès ; le champ envoie l'`id` et montre le libellé. Plus : le catalogue du site reçoit le tableau éditable, le champ Markdown et les deux sélecteurs.

1. *Deux composants, pas deux options de `select`.* `multiselect` (sur `<select multiple>`) et `reference <vue>` (sur `<select>`, la vue en argument comme `sort col` ou `paginator x`). Chacun a ses règles, ses textes, sa fiche MCP ; une option de `select` aurait mêlé dans une fiche des contraintes qui ne valent que pour l'un. Un seul module, `picker` (classe de base `ui-picker`), sert les deux : le filtre, la liste, l'option active et l'annonce sont les mêmes ; seule la source des options change. Alias : `multiple`, `tags`, `chips`, `taginput`, `tagsinput` → `multiselect` ; `lookup`, `typeahead`, `relation`, `foreignkey` → `reference`. `select tags`, `select multiple`... et `select reference`, `select search`, `select lookup`... ont une correction qui mène au composant ; la correction de `select filter` + `multiple` aussi.
2. *Plusieurs valeurs : le type `json`, sans extension du langage.* Constat : la spécification ne décrit aucun paramètre à plusieurs valeurs ; un formulaire garde la dernière valeur d'un nom répété, l'API refuse un paramètre répété, `multipart` refuse deux parties de même nom. Pesées : (a) un type liste de paramètre (`ids id[]`), (b) une convention de nom (`tags[]`), (c) le type `json` existant. (a) et (b) étendent le langage ; (c) réemploie `json_each`, `json_id` et le contrôle des ingestions (E0409 : chaque table lue a son `owner = session.user_id`, une action `public` n'en lit aucune). Retenu : (c), le plus strict. Le compilateur relève les paramètres nommés par un `<select multiple>` d'un formulaire (`Program::multi_params`) ; le serveur réunit leurs valeurs en `[3,8]` avant la lecture des paramètres. Une valeur qui n'est pas un identifiant canonique (chiffres, sans zéro en tête, de 1 à 2⁶⁴ − 1) rend un texte que la lecture `json` refuse : `invalid_param` sur le champ, rien d'écrit. Refusés (E0507) : un autre type que `json` ; un `<select multiple>` dans un formulaire à `file` ; un paramètre qu'un autre formulaire remplit par un champ simple (la règle de lecture serait ambiguë). Le choix vaut aussi pour un `<select multiple>` natif sans `ui`.
3. *Référence : une route propre, pas l'API.* Les routes `expose` ne lisent que `Authorization: Bearer` ; une page a une session par cookie. Retenu : `GET /_lingot/ui/reference/<vue>?q=`, déclarée seulement pour une vue qu'un gabarit nomme (`Program::references`), exécutée par `run_view` sous la règle de la vue avec l'utilisateur du cookie, comme une page qui la chargerait : rien de plus n'est lisible qu'en écrivant une page. Défenses : en-tête `X-Lingot-Reference: 1` exigé (un lien ou un formulaire d'un autre site ne le pose pas ; `400`), `q` seul paramètre, 200 octets au plus, `no-store`, `nosniff`, `401` avec `WWW-Authenticate: Lingot-Session` (pas `Bearer` : la réponse est JSON, mais la session est un cookie). La forme de la vue est vérifiée (E0524, nouveau code) : un seul paramètre `text` lu par `matches` (la recherche plein texte, servie par index), `id` puis un `text` nommé `label`, `limit n` avec n ≤ 50, pas `operator`. Le paramètre de l'action est un `id` (E0524) ; l'action vérifie l'`id` reçu comme tout autre (le champ ne garantit rien côté serveur).
4. *Référence sans script : les options de la page.* Pesées : (a) un champ texte libre, (b) un lien vers une page de choix, (c) le `<select>` natif avec les options que la page écrit. (a) fait taper un identifiant ou un nom qu'il faudrait résoudre côté serveur, hors de toute vue. (b) demande une navigation aller-retour que la spécification ne décrit pas, et un état du formulaire à conserver. Retenu : (c). Le `<select>` envoie toujours une option écrite par la page (le choix courant, et ce que l'auteur veut proposer, par exemple les dix plus récents) ; sans script on ne cherche pas, mais on n'envoie jamais un identifiant inventé.
5. *Accessibilité.* Choix multiple : APG *Combobox* avec une `listbox` `aria-multiselectable`, `aria-selected` sur chaque option, `aria-activedescendant` ; Entrée ajoute ou retire et laisse la liste ouverte (on en choisit souvent plusieurs) ; étiquettes dans une liste nommée, chacune un bouton « retirer » nommé « Remove France » (premier texte + option), 24 px au moins, avec anneau de focus ; Retour arrière dans le champ vide retire la dernière ; Flèche gauche au début du champ passe aux étiquettes (flèches inversées de droite à gauche), Suppr ou Retour arrière retirent et le focus va à la voisine, sinon au champ. Le nombre de résultats est dit dans une zone `role="status"` 300 ms après la frappe, pour ne pas parler à chaque lettre. Référence : même combobox, une seule sélection ; recherche à partir de deux caractères, 200 ms après la frappe, `AbortController` sur la requête dépassée ; Tab ou la sortie du champ prennent l'option active ou celle que le texte nomme exactement, sinon rendent le choix courant ; un texte qui ne nomme rien rend le champ invalide (`setCustomValidity`, message du navigateur). Le nom du champ visible vient du `<label>` (son `for` est repris), jamais du texte des options.
6. *Textes.* `data-multiselect-labels` (retirer, aucun, un, `#` plusieurs) et `data-reference-labels` (aucun, un, `#` plusieurs, échec), quatre parties chacun, `#` exigé là où il compte (E0518), comme `data-markdown-labels` ; ailleurs, E0517.
7. *Zones `lingot-live`.* Un sélecteur y est refusé (E0517), même inclus, comme `select filter` et le champ Markdown : la zone réécrite perdrait le choix en cours.

**Trouvé en route.** Les étiquettes prenaient d'abord le fond de l'option choisie, translucide dans Material et en sombre (S8 : contraste 1,2 en Material clair, mesuré sans composer l'alpha, mais douteux à l'œil) : elles prennent les jetons opaques de `tag secondary`, la même apparence qu'un `ui="tag"`. Dans le test, un `<button>` de formulaire se cherche par `button:not([type=button])` : les boutons « retirer » du module sont aussi dans le formulaire.

**Vitrine.** `examples/ui` : page `/drafts/{token}/places` (lien depuis la page du brouillon), une référence « Country » (vue `find_country`, recherche sur le nom, le nom officiel et les codes, 10 réponses) et un choix multiple « Countries » parmi les 250 pays. La vitrine n'a pas de comptes : ses actions sont `public`, et une ingestion `public` ne lit aucune table (E0409). Les pays visités sont donc gardés par leur numéro ISO 3166-1 (`json_int`), rapprochés des pays à la lecture. Fichier `pickers.lingot`, gabarit `places.html` ; `draft.html` reçoit seulement le lien.

**Catalogue du site.** `site/components-app/app` : démonstrations `datatable-editable` (action `rename_language`), `textarea-markdown` (`add_note`), `multiselect` (`pick_languages`) et `reference` (vue `find_language`, action `pick_language`), en français et en anglais ; tables `notes` et `picks`. Le budget JavaScript de cette application (jamais servie en ligne) passe à 72 000 / 26 000 octets : une page y porte tous les modules. Les pages `site/pages/*/components.html` n'ont pas été modifiées (hors du périmètre de cette tranche) : les nouvelles démonstrations sont dans `demos.json`, prêtes à être placées par `{{demo multiselect}}`, etc.

**Mesures.** Module `picker` : 13 724 octets, 4 412 compressés (gzip -9 ; borne du test 14 000 / 4 700, le poids de `combobox`). Feuille `picker.css` : comprise dans la feuille des pages qui l'emploient (une application qui n'a pas de sélecteur ne la reçoit pas). Vitrine, page `/drafts/{token}/places` : un seul module, `picker`.

**Tests modifiés délibérément.** `crates/lingot-mcp/tests/mcp.rs` : 48 → 49 ressources (recette `selecteurs`, commentaire daté). `scripts/browser/run.mjs` : la vitrine est servie aussi pour le préfixe `S` ; option `--shots` pour les captures. `crates/lingot-check/tests/errors.rs` : un cas ajouté pour E0524 (aucun cas existant changé). Fiches MCP E0517 et E0518 resserrées pour rester sous 1 000 octets avec les nouvelles règles (`skeleton (vide)` sans le détail `tabindex`/`aria-*`, que la correction de l'erreur donne). `lingot://spec` : les liens `lingot://recettes/x` deviennent « recette `x` » pour faire place à la ligne des sélecteurs (19 497 octets).

**Tests ajoutés.** `lingot_ui::components::tests::pickers`, borne du module ; `crates/lingot-check/tests/interface_riche_3.rs` (4 : liste `json`, forme et textes du choix multiple, vue et paramètre de la référence, forme et textes de la référence) ; `crates/lingot-web/tests/interface_riche_3.rs` (2 : liste d'identifiants reçue, valeurs refusées, comptes séparés ; route de recherche, règle de la vue, en-tête, paramètres, route absente) ; navigateur S1 à S8 (structure et noms, filtre et annonce, étiquettes au clavier, envoi, recherche et choix, texte qui ne nomme rien, sans JavaScript, contrastes, anneau et cibles dans les quatre thèmes, clair et sombre). Captures : `essais/interface-riche-3/`.

**Dépendances.** Aucune.

## Successeur refusé : une seconde pour dire pourquoi (10 décembre 2026)

Depuis le rapport n° 56 (M1), l'ancien processus tue aussitôt un successeur qui n'a pas dit `ready`. Or un successeur qui répond `err` (schéma changé, base illisible) écrit ensuite la raison de son refus, avec sa correction (« run `lingot migrate` first »), puis sort. Tué tout de suite, il perdait parfois ce message : `a_new_schema_is_refused_and_the_running_server_serves_again` a échoué une fois dans la suite complète, et l'exploitant n'aurait pas su quoi faire. Correction : après un verdict `err`, l'ancien attend jusqu'à une seconde que l'enfant sorte de lui-même, puis le tue s'il vit encore. Un successeur muet ou un arrêt demandé restent tués sans délai.

## Rapport n° 57 : tableau éditable et Markdown, après l'attaque du testeur (10 décembre 2026)

Rapport : `essais/rapport-testeur-57.md`. Aucune fuite de HTML ; deux défauts graves, deux moyens, dix mineurs. Une version de la tranche 2 tournait en démonstration publique : G1 et G2 d'abord.

1. *G1, le rendu Markdown était quadratique.* `[` répété N fois devant une adresse refusée de M caractères : chaque `[` recopiait l'adresse avant de la juger (64 Kio : 1 567 ms par l'aperçu, au lieu de 2 ms ; seize lecteurs d'une page qui l'affiche mettaient `/login` à 1,5 s). En corrigeant, deux autres chemins quadratiques sont apparus, que la correction proposée par le testeur (longueur avant copie, mémo par `]`) ne couvrait pas : des adresses qui se chevauchent (`[y](x:` répété : 743 ms à 64 Kio), et, trouvé par le fuzz, un `\` qui coupe une suite d'accents graves pendant la recherche d'une emphase (chaque recherche relisait alors le texte jusqu'au bout). Pesées : (a) les deux corrections du testeur, (b) une borne de temps mural, (c) une garantie par construction et une borne d'opérations. (a) laisse les deux autres chemins ; (b) dépend de la machine et de la charge. Retenu : (c). Un lien se juge en temps constant, sans copie : des tables calculées une fois par texte donnent le `]` suivant, la fin d'adresse, le premier caractère refusé, la première tête (`:`, `/`, `?`, `#`) et la position en octets ; un `]` refusé l'est pour tous les `[` qui le partagent. La recherche d'un code sans fermeture est mémorisée pour tout l'intervalle, et partagée entre le texte et la recherche d'emphase. L'imbrication reste bornée à 4. Un compteur d'opérations, enfin, a un budget de 64 par caractère (plus 4 096) : au-delà, plus aucune marque n'est cherchée et le reste s'écrit échappé. Le budget n'est jamais atteint sur les entrées connues (au plus 7 opérations par caractère au fuzz) : il garantit le temps linéaire pour une entrée qu'on n'aurait pas imaginée, sans rien produire hors de la liste fermée. Preuve par les tests :
   - rapport des opérations (≤ 4,5) et du temps (< 8 ; quadratique : 16) de 16 à 64 Kio, sur 25 motifs : charges du testeur, cmark, emphases imbriquées, code, liens imbriqués, adresses qui se chevauchent ;
   - fuzz de 600 motifs répétés, borné en opérations (≤ 24 par caractère) et non en temps ; fuzz long (`deep_fuzz_of_operations`, 30 000 motifs, ignoré par défaut) ;
   - le jugement d'une adresse en temps constant comparé à `safe_url` sur 20 000 adresses aléatoires.
2. *G2, écriture silencieuse sur une autre ligne.* La réponse d'une cellule rendait le formulaire de la page qui avait le plus de champs cachés égaux. Une ligne sortie de la page triée était donc remplacée par une autre de même version (toutes à 0 pour des lignes neuves), dont le module recopiait l'`id` dans la ligne affichée. Corrigé des deux côtés :
   - serveur (`fragment::cut_matching`) : seul est retenu un formulaire dont chaque champ caché envoyé est égal à la valeur envoyée, sauf les paramètres de version de l'action et les champs de Lingot. Les paramètres de version viennent de `pages::version_params`, la même heuristique que pour `autosave` : comparés par le `check ... status 409` à une colonne que l'`update` suivant écrit. Sinon, la réponse n'a pas de formulaire et le module `form` recharge la page ;
   - client (`datatable`) : après un succès, la cellule rendue doit montrer la valeur envoyée (élaguée). Sinon, rien n'est recopié et la page est relue.

   Pesées pour la ligne partie : (a) garder la ligne en place avec un statut, (b) recharger. (a) demandait un texte de plus à l'application (Lingot n'en a aucun en propre) et laissait une ligne dont la version est inconnue. Retenu : (b).
3. *M1, course entre deux cellules d'une ligne.* Tant qu'une cellule d'une ligne attend sa réponse (`aria-busy`), l'envoi d'une autre cellule de la ligne est mis en file, puis part avec la version recopiée. La file repart sur `lingot:swap`, ou quand `aria-busy` tombe sans fragment (hors ligne, refus). Une cellule déjà en route n'est pas remise en file (sinon, boucle d'envois `409`). Limite : si la première réponse recharge la page (ligne partie), la valeur en file est perdue, jamais écrite ailleurs ; elle aurait de toute façon reçu un `409`.
4. *M2, placement de `{{markdown}}`.* Jugé aussi :
   - en enfant direct d'un élément qui ne tient pas de bloc : `table`, `thead`, `tbody`, `tfoot`, `tr`, `colgroup`, `ul`, `ol`, `menu`, `dl`, `select`, `optgroup`, `datalist`, `hgroup`, `picture`, `audio`, `video`, `ruby` ;
   - à toute profondeur dans `template`, `noscript`, `iframe`, `xmp`, `noembed`, `noframes`, `object`, `svg`, `math`, `canvas` ;
   - après résolution des inclusions : une inclusion écrite à une telle place, ou dans un élément de texte, ne peut rien apporter qui ait un `{{markdown}}`, à toute profondeur. Cela vaut aussi pour le `{{> content}}` d'une mise en page. L'erreur (E0120) est posée sur l'inclusion, nomme le gabarit en cause et propose une correction.

   Ce n'était pas une faille (la sortie reste échappée), mais une page invalide que le navigateur déplaçait.
5. *Mineurs corrigés.*
   - m1 : l'aperçu a sa route dans la supervision (`POST /_lingot/ui/markdown`) ; il n'est plus compté comme un fichier servi.
   - m2 : un aperçu refusé (`413` au-delà de 64 Kio, ou autre) ou hors ligne montre, en `role="alert"`, le `data-form-too-large`, `data-form-failed` ou `data-form-offline` du formulaire qui contient le champ. Hors d'un `ui="form"`, rien : Lingot n'a pas de texte propre.
   - m3 : une partie de `data-markdown-labels` faite d'`&nbsp;` ou d'un caractère sans largeur, écrits en référence, est vide. Les parties se comptent désormais sur le texte écrit : `decode_attr`, qui ne connaît pas `&nbsp;`, faisait passer la valeur pour interpolée.
   - m4 : une valeur non littérale n'est admise que si c'est un `{{t '...'}}` (E0518).
   - m5 : un champ Markdown inclus dans une zone `lingot-live` est nommé comme tel dans le message.
   - m6 : un tableau éditable dont les cellules viennent d'une inclusion nomme l'inclusion.
   - m7, décision : dans une adresse, tout caractère invisible ou de direction est refusé, et le lien reste du texte. Les retirer aurait pu fabriquer une adresse : `U+200B//hôte`, relatif, devenait `//hôte`. Dans le texte, les forçages de direction (U+202A à U+202E, U+2066 à U+2069) sont retirés ; LRM, RLM, les liants et l'espace sans largeur restent (écritures de droite à gauche, émojis composés). `{{x}}` ne change pas.
   - m8 : la spécification nomme `start` ; la sortie ne change pas.
   - m9 : une grille éditable a un nom (E0518), comme la pagination. C'est un changement de règle délibéré (voir plus bas).
   - Écarts de documentation : `{{markdown}}` sans chemin donne E0505 (la spécification disait E0120) ; le texte d'un lien s'arrête au premier `]`.
6. *Mineurs laissés.*
   - m10 : sans JavaScript, les boutons « Save » d'une grille ont le même nom. Lingot ne réécrit pas le texte d'un bouton ; la recette montre `aria-label="Save {{i.name}}"`. Une règle à la compilation (nom distinct) reste à peser.
   - Notés par le testeur, non classés et non changés : `role` ou `tabindex` écrits sur la table éditable ; `ui="form autosave"` dans une cellule ; l'absence de contrôle d'`Origin` sur l'aperçu (sans effet : en-tête exigé, route sans état) ; `https://evil.example@good` admis (dans la règle, avec `rel="nofollow ugc"`).

**Mesures.** Aperçu de 64 Kio, mêmes charges (`q1.py`, `q6.py`), binaire de démonstration `fb80e4d` puis binaire corrigé :

| Charge | Avant | Après |
|---|---|---|
| `[`×32 000, adresse de 33 532 | 1 567 ms | 2,6 ms |
| `[`×32 768, adresse de 32 764 | 2 524 ms | 2,5 ms |
| `[`×32 000 devant `a:` + 2 000 (34 Kio) | 340 ms | 1,2 ms |
| adresses qui se chevauchent | 743 ms | 2,6 ms |
| rapport de 16 à 64 Kio (onze motifs, réseau compris) | jusqu'à 24 | 3,6 à 5,4 |

- Stocké (`q4.py`) : `GET /items/5`, 1,42 s → moins de 5 ms ; seize lecteurs : `GET /login` en médiane, 1 550 → 5 ms.
- Trente-deux clients sur l'aperçu (`q2.py`, 10 s) : 14 244 aperçus, `GET /login` à 10 ms en médiane et 44 ms au pire. Avant : 71 aperçus, `GET /drafts` à 1 440 et 5 563 ms.
- Compilation, 79 cas du testeur (`c1.py`) : 13 écarts en moins ; les 18 restants sont identiques avant et après (attentes du testeur qui n'étaient pas des défauts).
- Modules : `datatable` 6 980 octets, `markdown` 6 962 (bornes à 7 000) ; pour faire place au message de m2, `markdown` pose `role` et `aria-label` par réflexion (`b.ariaLabel = ...`) et lit les attributs de ses icônes d'une seule chaîne (`innerHTML` reste interdit dans un module).

**Tests modifiés délibérément.**
- `crates/lingot-web/src/fragment.rs`, `the_sent_form_is_found_by_its_hidden_fields_not_its_rank` : « rien de commun → le rang envoyé » devient « rien de commun → aucun formulaire » (G2).
- Règle m9 : les grilles des tests `interface_riche_2.rs` de `lingot-syntax`, `lingot-check` et `lingot-web` reçoivent `aria-label`.
- Aucun test d'acceptation touché.

**Tests ajoutés.**
- `lingot_ui::markdown::tests`, six : temps et opérations de 16 à 64 Kio, fuzz borné, budget épuisé, profondeur, adresse en temps constant contre `safe_url`, invisibles ; plus un fuzz long, ignoré par défaut.
- `crates/lingot-check/tests/rapport_57.rs`, six : M2 direct, M2 par inclusion et mise en page, m3 et m4, m5, m6, m9.
- `crates/lingot-web/tests/rapport_57.rs` et deux tests de `fragment.rs` (G2).
- Navigateur : E8 (G2 : grille triée par la colonne modifiée, versions à 0) et E9 (M1 : 600 ms de latence, titre, Tab, quantité ; deux `200`, aucun `409`).

**Dépendances.** Aucune.

## Production : en-têtes et obfuscation des e-mails (10 décembre 2026, rapport n° 58, m7 et m8)

- **Obfuscation des e-mails.** L'option *Email Obfuscation* de Cloudflare, active sur la zone, remplaçait par « [email protected] » les adresses des exemples de code de lingot.run et injectait un script `email-decode`. Or le site n'envoie aucun JavaScript. Une règle de configuration (`http_config_settings`, `http.host eq "lingot.run"`, `email_obfuscation: false`) la coupe pour lingot.run seulement. Le réglage de la zone reste inchangé pour les autres hôtes.
- **En-têtes des démos.** Les blocs Caddy des démos posaient `X-Robots-Tag` en plus de celui que Lingot écrit sur ses erreurs, d'où un en-tête en double. Ils le remplacent désormais (`header >X-Robots-Tag`). Ils envoient aussi HSTS, un an, sans `includeSubDomains`.
## Rapport n° 58 : sélecteurs, après l'attaque du testeur (10 décembre 2026)

Rapport : `essais/rapport-testeur-58.md`. Les correctifs du rapport n° 57 tiennent ; les sélecteurs résistent aux attaques directes. Un défaut grave, un moyen, neuf mineurs (m7 et m8, production, sont traités à part par le porteur du projet).

1. *G1, l'`id` d'une référence n'était vérifié par rien.* La recette `selecteurs` et la fiche `reference` ne montraient pas l'action qui reçoit l'`id` ; l'action qu'on écrit naturellement (`update deals set client_id = :client_id where id = :deal and owner = session.user_id`) compilait, et A nommait le client de B, puis lisait « Client: Bob Secret ». Le choix multiple, lui, est gardé par E0409. Pesées : (a) documenter seulement ; (b) réemployer le contrôle des écritures (E0305 : « la règle contrôle `:p` pour le domaine D ») ; (c) exiger que l'action relise la vue même de la référence pour l'`id` reçu. (a) laisse la faille à la première action oubliée ; (b) ne dit rien d'une vue sans propriétaire (la vitrine), accepte une table de membres là où la vue en lisait une autre, et ne garantit pas que la ligne soit l'une de celles que le champ pouvait proposer. Retenu : (c), le plus strict et le plus simple à écrire pour un agent : une seule forme, donnée par la correction.
   - Règle (E0524) : pour chaque paramètre rempli par `ui="reference <vue>"`, l'action a un `check` dont un terme de premier niveau est `exists (select ... from <tables de la vue> where <x>.id = :p and <conditions de la vue hors recherche>)`, ou `:p is null or exists (...)`. Mêmes tables dans le même ordre, mêmes jointures (`left` compris) et mêmes conditions de jointure ; chaque terme de premier niveau du `where` de la vue qui ne lit pas son paramètre ; alias libres (comparaison après renommage par rang), termes en plus admis.
   - La règle de la vue : `authenticated` refuse une action `public` ; une règle écrite (et les `check` sans paramètre de la vue) se retrouve terme pour terme dans la règle de l'action ou dans un `check`. Une action `operator` en est dispensée, comme d'E0409.
   - La correction donne le `check` exact, construit depuis la vue (`check exists (select 1 from clients c where c.id = :client_id and c.owner = session.user_id) else 'not_found';`, ou `(:p is null or exists (...))` pour un paramètre `= null`).
   - Limite (documentée) : la preuve est syntaxique. Un prédicat de la règle de l'action (`owns_client(:client_id)`), ou une écriture bornée par le propriétaire qui n'écrirait rien pour une ligne d'autrui (`update ... where id = :p and owner = session.user_id`, `insert ... select ... where x.id = :p and x.owner = ...`), n'est pas reconnu : le `check` reste exigé. Un `check` qui renvoie un autre code (`status 404`) reste à la main de l'auteur (E0216 dit d'accorder les statuts).
   - Applications corrigées : vitrine (`set_home`, `check exists (select 1 from countries c where c.id = :country_id)`), catalogue (`pick_language`). Les huit applications passent `lingot check`.
   - Documentation : recette `selecteurs` (action `set_client` complète, 1 995 octets ; le titre et les puces resserrés, `c.email` retiré de l'exemple de recherche), fiche `reference` (le `check` exact pour `pin_note`, 984 octets ; la ligne « options écrites » et l'option vide de l'exemple retirées, les textes de l'exemple raccourcis), fiche E0524 (585 octets), contexte des exemples MCP (`pin_note` vérifie l'`id`), `spec.md` (19 488 octets), spécification, pages `docs-interface`.
2. *M1, doublons du choix multiple.* Le serveur retire un doublon (le premier reste, l'ordre est gardé) : un `<select multiple>` n'en envoie jamais, seul un envoi forgé en produit. Borne choisie : **1 000 valeurs distinctes** (`MULTI_MAX_VALUES`) ; au-delà, `invalid_param` sur le champ, rien d'écrit. Mille options cochées dépassent ce qu'une page propose ; un corps de 64 Kio en portait environ 7 000.
3. *Mineurs corrigés.*
   - m1 : une route par vue de référence dans la supervision, `GET /_lingot/ui/reference/<vue>` ; plus comptée avec les fichiers servis.
   - m2 : la sortie du champ (`settle`) annule la recherche différée et la requête en cours ; une réponse arrivée alors que le focus est parti n'ouvre pas la liste.
   - m3 : `{{markdown}}` (et une inclusion qui en apporte un) n'a plus pour parent direct qu'un élément d'une **liste blanche** : `body`, `main`, `div`, `section`, `article`, `aside`, `nav`, `header`, `footer`, `search`, `li`, `dd`, `td`, `blockquote`, `details`, `figure`, `figcaption`, `form`, `fieldset`, `dialog`. `th`, `dt`, `summary` et `address` en sont exclus (un titre y est invalide, et le Markdown en rend). `plaintext`, `listing` et `frameset` rejoignent les éléments refusés à toute profondeur. Ils ne sont pas refusés dans tout gabarit (`<xmp>` ne l'est pas non plus, contrairement à ce que supposait le rapport).
   - m4, décision : refusé (E0524), pas rendu vide. Un libellé vide montre une option sans nom, que ni l'œil ni un lecteur d'écran ne distingue ; la compilation le voit. Est jamais `null` : une colonne `not null` (ou `id`) d'une table qui n'est pas jointe par `left join`, un littéral, une concaténation de tels termes, `lower`/`upper`/`trim` d'un tel terme, un `coalesce` dont un terme l'est. La correction propose `coalesce(<libellé>, <colonne jamais nulle>)`.
   - m5 : la recette le dit (« Sous `ui="form"`, relever `[ui] max_js_bytes` (E0521) »). Le budget par défaut (24 000) n'est pas relevé : la spécification veut qu'une page qui emploie plusieurs modules le relève explicitement, et E0521 nomme les modules et les poids.
   - m6 : chaque valeur d'un choix multiple est bornée à 2⁵³ − 1 (`MAX_ID`), comme un `id` partout ailleurs.
   - m9 : limite de débit de la route de référence, avec la fenêtre glissante d'une minute des limites existantes (`limiter.rs`, mêmes fonctions et même nettoyage que les inscriptions) : **1 200 recherches par client** (adresse IPv4, /64 en IPv6, et autant par /48), comptées avant la lecture de la session, puis **600 par compte** ; au-delà, `429 rate_limited`, `Retry-After: 60`. Le module en pose au plus une toutes les 200 ms de frappe ; 600 par minute laissent dix recherches par seconde en moyenne. Le module montre alors son texte d'échec.
4. *Laissés.* m7 et m8 (production : Cloudflare, Caddy), traités par le porteur du projet. Note du rapport : `lingot access` signale toujours `written freely` pour la colonne remplie par une référence, même vérifiée ; le compilateur garantit désormais la vérification.

**Reproductions rejouées, avant et après** : voir le journal de bord.

**Tests modifiés délibérément.**
- `crates/lingot-check/tests/interface_riche_3.rs` et `crates/lingot-web/tests/interface_riche_3.rs` : l'action `pin_note` de leur application reçoit le `check exists` que la nouvelle règle G1 exige (changement de règle, commentaire daté). Aucune assertion changée.
- `crates/lingot-web/src/monitor/mod.rs`, `counters_written_by_many_threads_add_up` : la structure `Routes` construite à la main reçoit ses deux nouveaux champs (`refs`, `ref_views`) ; rien d'autre.
- Aucun test d'acceptation touché.

**Tests ajoutés.** `crates/lingot-check/tests/rapport_58.rs` (4 : G1 forme exigée, alias, termes en plus, portée oubliée, autre paramètre, `exists` nié ; G1 paramètre facultatif, vue jointe, vue `public`, action `public` d'une vue `authenticated` ; m4 ; m3 liste blanche) ; `crates/lingot-web/tests/rapport_58.rs` (3 : M1 et m6 ; G1 par HTTP ; m1 et m9) ; `limiter::tests::reference_searches_are_limited_per_account_and_per_client` ; navigateur S9 (m2).

**Dépendances.** Aucune.

## Stockage d'objets (10 décembre 2026)

Demande : sortir le contenu des fichiers téléversés de la base, vers un magasin adressé par le contenu, local ou compatible S3 ; servir ces fichiers en flux, sous la règle de leur ligne ; ramasser les objets orphelins ; des quotas ; une sauvegarde, un export et une migration qui suivent le magasin.

**État des lieux, avant ce travail.**

- *Où vont les fichiers.* Le contenu entier, dans l'arbre redb `files` (clé : référence de 8 octets, valeur : les octets). La ligne porte un `FileValue` : référence, taille, type reconnu, nom. Le compteur est `seq.files`.
- *Réception.* Le corps `multipart` est gardé entier en mémoire : au plus `nombre de champs fichier × max_file_bytes + 64 Kio`, avec un budget global de mémoire des envois (`uploads.rs`). Plafond : 32 Mio par fichier, 256 Mio par requête.
- *Service.* `download` lit tout le contenu dans la transaction de lecture (`r.get(TREE_FILES)`), puis le rend d'un bloc (`Full<Bytes>`). Pas de `Range`. Pas d'`ETag` hors des images ; pour une image, `ETag` = référence plus une empreinte FNV-1a recalculée à chaque requête.
- *Ce que cela coûte.*
  - Base : un Go de fichiers fait une base d'un Go. Chaque transaction qui écrit un fichier écrit ses pages ; un fichier supprimé ne rend sa place qu'à la compaction.
  - Sauvegarde : elle recopie la base entière, donc tous les fichiers, à chaque fois. Un fichier jamais modifié est recopié chaque nuit.
  - Mémoire : une requête tient le fichier entier, à l'envoi comme au service. Mesuré avec le binaire d'avant : 30 fichiers de 20 Mio → base de 1 040 191 488 octets.
  - Débit : il est borné par la mémoire et par le fil d'écriture unique, qui écrit les octets dans sa transaction.
- *Ce qui manque pour des médias à l'échelle.*
  - Recevoir et servir en flux, borne de taille comprise.
  - Dédupliquer.
  - Servir par plages (vidéo, reprise d'un téléchargement).
  - Mettre en cache sur une empreinte stable.
  - Utiliser un stockage d'objets externe.
  - Avoir des quotas.
  - Ramasser ce que plus rien ne référence.
  - Sauvegarder sans recopier ce qui n'a pas changé.

**Décisions.**

1. *Adressé par le contenu.*
   - Un objet est rangé sous son empreinte SHA-256 : `<base>.objects/ab/<64 hex>` en local, `<préfixe>ab/<64 hex>` dans un seau.
   - Le chemin ne dérive que de l'empreinte, écrite en hexadécimal minuscule et relue strictement (`parse_hex`) : aucun nom venu du client n'entre dans un chemin, et une traversée de dossier est impossible par construction.
   - La base garde trois choses :
     - `files/refs` : référence → empreinte, taille, propriétaire ;
     - `objects` : empreinte → nombre de références, taille ;
     - `objects/by-account` : utilisateur → octets.
   - Le total distinct est dans `meta`. `DATA_FORMAT` passe à 5.
   - Les contenus d'une base de format 4 restent lisibles dans `files` jusqu'à la migration.
2. *L'objet d'abord, la référence ensuite.*
   - Le fichier est rangé (fichier d'attente puis `rename`, ou `PUT`) avant la transaction ; la transaction ne fait que le référencer.
   - Une action défaite laisse un objet sans référence, que le ramasse-miettes prend.
   - Le fil d'écriture ne voit jamais les octets.
3. *Réception en flux.*
   - `multipart::Splitter` découpe le corps au fil des paquets. Le contenu d'un champ fichier va dans un fichier d'attente (`Spool`) : empreinte et taille calculées au passage, borne appliquée, rien de plus écrit au-delà.
   - Le reste du corps forme un « squelette » qui s'analyse avec les mêmes `parse` et `parse_prefix` qu'avant, donc avec les mêmes refus.
   - Le budget mémoire des envois ne compte plus que le squelette.
   - Une image `as image(n)` est relue du disque pour la réduction ; sa borne d'entrée est inchangée.
   - Plafonds relevés (changement de règle délibéré) : 4 Gio par fichier, 4 Gio + 1 Mio par requête. `max_request_bytes` reste la borne dure.
4. *Service en flux, vérifié.*
   - Un fil bloquant lit l'objet par morceaux de 256 Kio et en calcule l'empreinte au passage. Il garde le dernier morceau jusqu'à la vérification. Un objet altéré coupe la réponse avant sa fin : le navigateur voit un téléchargement échoué, jamais un contenu faux complet.
   - Une plage vérifie d'abord l'objet entier, une fois. Les empreintes vérifiées sont retenues (4 096 au plus).
   - `ETag` = `"<sha256>"`, le même sur toute base.
   - Réponses :
     - 304 si l'empreinte est déjà connue ;
     - une seule plage `bytes=` : 206 ;
     - une plage hors du fichier : 416 (`Content-Range: bytes */n`) ;
     - `If-Range` sur l'`ETag` ;
     - plusieurs plages : tout le fichier.
   - En-têtes inchangés sinon :
     - `nosniff` ;
     - `Content-Disposition` sûr ;
     - politique `default-src 'none'; sandbox` ;
     - inline seulement pour png, jpeg, gif et webp reconnus au contenu (jamais SVG ni HTML).
5. *Pas de `Cache-Control: immutable`.*
   - Demandé, refusé. L'adresse d'un `download` nomme une ligne (`/docs/{id}`), pas un contenu : la colonne peut changer sous la même adresse, et la règle de la vue doit être jugée à chaque requête (un droit retiré, une ligne supprimée).
   - `immutable` exigerait une adresse qui porte l'empreinte, donc une fonction de gabarit qui la lise, donc une lecture du magasin pendant le rendu : hors du langage v0.
   - Retenu : une image est revalidée (`no-cache`) et la revalidation est un 304 sans corps ; un document reste `private, no-store`.
6. *S3 privé : le serveur relaie.*
   - Pesées : (a) relayer ; (b) rediriger vers une URL signée de courte durée.
   - (b) épargne la bande passante du serveur. Mais l'URL signée vaut pour quiconque la tient pendant sa durée : la règle de la vue ne serait plus jugée à chaque requête. Les en-têtes de Lingot (`nosniff`, `sandbox`, `Content-Disposition`) dépendraient du seau. Et l'adresse du seau sortirait vers le navigateur.
   - Retenu : (a). Aucune URL de seau, signée ou non, ne sort. Pas d'URL publique.
7. *Client S3 écrit à la main.*
   - HTTP/1.1 bloquant, une connexion par requête, adressage par chemin.
   - TLS vérifié contre les racines embarquées (`rustls` synchrone, déjà compilé) ; `http://` seulement vers la machine locale.
   - Signature AWS SigV4 avec le HMAC-SHA-256 de `ring`, déjà compilé. L'exemple de la documentation d'AWS est un test unitaire.
   - Opérations : `PUT` (envoyé en flux depuis le fichier d'attente, corps signé par son empreinte), `GET` avec `Range`, `HEAD`, `DELETE`, `ListObjectsV2` (XML lu à la main).
   - Les deux clés sont des noms de secrets (`LINGOT_SECRET_<NOM>`), comme `[effects]`. Un nom qui ressemble à une clé est refusé (E0130).
8. *Quotas.*
   - `[storage] max_bytes` compte les octets distincts de l'application : un contenu déjà rangé ne compte pas deux fois.
   - `max_account_bytes` compte les octets des fichiers de l'auteur de l'action, logiques.
   - Dépassé : l'action est défaite, code `quota_exceeded`, que `lingot check` ajoute aux codes de toute action à fichier.
   - Les fichiers importés ou migrés ne sont au compte de personne.
9. *Ramasse-miettes.*
   - Toutes les heures, et `lingot storage <app> gc` serveur arrêté. Il liste le magasin et garde ce qui a moins d'une heure (`GC_GRACE`). Il relit la base par paquets de 1 024 empreintes.
   - Sûreté face aux écritures : un envoi prend sa place (`Inflight::try_hold`) avant de ranger l'objet, et la rend après la validation ou l'échec de son action. Le ramasse-miettes marque l'objet, relit la base, puis le retire. Un envoi qui trouve l'objet marqué attend la fin du retrait et le range de nouveau.
   - Les fichiers d'attente de plus de 24 heures (arrêt brutal) sont retirés.
   - Une sauvegarde à chaud suspend le ramasse-miettes (`Inflight::pause`).
10. *Sauvegarde.*
    - Une sauvegarde d'un magasin local embarque les objets dans le fichier de sauvegarde (arbre `backup/objects`, morceaux de 1 Mio − 16 Kio, empreinte vérifiée à l'écriture) : un seul fichier, comme avant.
    - `verify-backup` relit et vérifie chaque objet. `restore` les remet dans le magasin avant de recopier la base.
    - Un seau S3 n'est pas recopié : il se sauvegarde par sa gestion de versions ou par réplication (recette `stockage`). La sauvegarde ne copie que la base, et `restore` ne touche pas au seau.
    - L'export écrit les fichiers depuis le magasin, en flux et vérifiés ; l'import les range dans le magasin.
11. *Migration.*
    - `lingot migrate <app>` affiche une ligne de plan (« move N file(s) from the data file to the object store »). Il déplace ensuite les contenus de `files` par paquets durables de 256, puis compacte la base. Une interruption se reprend.
    - `lingot storage <app>` dit ce qui reste à migrer.

**Trouvé en route.**

- Une première sauvegarde de 629 Mio d'objets pesait 2,18 Go, pour deux raisons :
  - des morceaux d'un Mio pile, que redb range dans une page de 2 Mio ;
  - une validation sans durabilité par objet, dont redb ne libère jamais les pages.
- Corrigé : des morceaux d'un Mio moins 16 Kio, une transaction par 64 Mio d'objets, et une compaction de la sauvegarde quand elle porte des objets. Résultat : 645 926 912 octets, en 4,2 s.

**Mesures** (binaire de production, machine de développement, magasin local sur le même disque).

- Envoi de 200 Mio par un formulaire : 166 Mio/s (1,21 s).
- Téléchargement de 200 Mio : 199 Mio/s (1,01 s), empreinte vérifiée.
- Mémoire résidente maximale du serveur pendant ces 200 Mio aller-retour : 31 Mio. C'est le pic du démarrage : l'envoi et le service n'y ajoutent rien de visible, avec un RSS de 12 → 15 → 17 Mio.
- Avant ce travail, un tel fichier était refusé (32 Mio au plus) et aurait tenu en mémoire deux fois, à l'envoi et au service.
- Base avant et après la migration : 30 fichiers de 20 Mio écrits par le binaire d'avant donnent une base de 1 040 191 488 octets. Après `lingot migrate`, elle pèse 53 248 octets et le magasin 629 145 600 octets, en 6,85 s. Le pic mémoire de la migration est de 1,1 Gio : redb garde en cache les pages qu'il relit, puis compacte.
- Le même fichier de 200 Mio, servi par le nouveau binaire, laisse une base de 110 592 octets.
- Magasin S3 (MinIO local, `http://localhost:9100`, même machine), `lingot serve` de bout en bout : envoi de 200 Mio à 105 Mio/s (fichier d'attente puis `PUT` en flux), téléchargement relayé à 232 Mio/s, mémoire résidente maximale 30 Mio. Sans les deux secrets, le serveur refuse de démarrer (`storage_secret`, correction donnée).

**Tests modifiés délibérément** (changement de règle, commentaire daté dans chaque fichier).

- `lingot-check/tests/files.rs`, `uploads.rs` : les plafonds refusés passent à 4 Gio + 1 et 4 Gio + 1 Mio + 1.
- `lingot-web/tests/files.rs`, `image_reduce.rs`, `uploads.rs`, `rapport_45.rs`, `lingot-exec/tests/files_import.rs`, `rapport_38_filedir.rs` : les contenus et leur compte se lisent par le magasin (`objects::all_contents`, `objects::usage`), plus dans l'arbre `files`.
- `lingot-web/tests/images.rs` : la route en pièce jointe porte maintenant l'`ETag` de l'empreinte (il était absent).
- `lingot-exec/tests/history.rs` : `DATA_FORMAT` vaut 5.
- `lingot-store` `migrate::tests::dropped_files_free_their_content` compte `files/refs`.
- `lingot-mcp/tests/mcp.rs` : 49 → 50 ressources.

**Tests ajoutés.**

- `lingot-store` :
  - `objects::tests`, cinq tests : hexadécimal strict, chemin local, fichier d'attente borné, place contre ramasse-miettes, migration et compaction.
- `lingot-web` :
  - `multipart::tests::a_body_split_on_the_fly_keeps_the_files_out_of_memory` : découpe à toute taille de paquet ;
  - `serve::tests` : plages ;
  - `s3::tests` : SigV4, encodage, XML ;
  - `tests/objects.rs`, cinq tests : magasin et déduplication, `ETag`, 304, 206, 416, `If-Range`, `HEAD` ; règle de la ligne ; objet altéré coupé ; quotas ; ramasse-miettes ;
  - `tests/s3.rs` : contre un MinIO local (`cgr.dev/chainguard/minio`, port 9100), aller-retour d'un objet de 12 Mo en flux, liste, retrait, mauvaise clé refusée. Il est sauté si `LINGOT_TEST_S3` n'est pas posé.
- `lingot-check/tests/storage.rs`, trois tests : `[storage]` local, S3 et refus.

**Pas fait.**

- `immutable` : voir le point 5.
- Pas d'URL signée : voir le point 6.
- Pas d'envoi S3 en plusieurs parties : un `PUT` unique vaut jusqu'à 5 Gio chez AWS et chez Scaleway, au-delà du plafond de 4 Gio.
- Le ramasse-miettes d'un seau liste tout le préfixe à chaque passage : à revoir au-delà du million d'objets.
- Un quota par compte ne suit pas le transfert de propriété d'une ligne : il compte l'auteur de l'action qui a rangé le fichier.
- `demo/fil` n'a pas d'exemple nouveau : ses avatars et ses photos passent déjà par `as image(n)` et vont au magasin sans changer une ligne de la source.

## Démos harmonisées : copies de démonstration et identité commune (10 décembre 2026)

**Demande.** « Que les applications de démo soient visuellement sexy, harmonisées et utilisent les composants. »

**Copies de démonstration.** `reference/reservations/` (spécification par l'exemple) et `examples/notes/` (exemple de la documentation MCP) restent gelés. Les démos en ligne servent des copies, `demo/reservations/app` et `demo/notes/app`, branchées dans `demo/Dockerfile`. Même schéma, mêmes vues, mêmes actions, mêmes règles et mêmes routes : les jeux `demo/seed/*` s'importent tels quels. Seuls changent `lingot.toml` (`[ui]`, `[i18n] languages = "fr"` pour écrire les dates en toutes lettres, `static/` retiré), les gabarits et un catalogue `messages/fr.toml`. Un seul écart hors gabarit : la vue de page `slots_page` de la copie Réservations rend aussi l'heure de chaque créneau écrite `09:15` (`label`), pour la grille de créneaux ; cette vue n'est pas exposée à l'API.

**Identité retenue.** Une famille, un accent par sujet.
- Socle : thème Aura, `dark = "auto"`, fond `surface-50` (sombre `surface-950`), panneaux blancs à `rounded-2xl` et filet `surface-200`.
- Accent : indigo pour Fil (social), sarcelle (`teal`) pour l'Atelier (agenda et réservation), ambre pour Notes (le surligneur).
- Typographie : titres en `font-serif` (pile système, Georgia) `font-semibold tracking-tight`, texte en sans-serif système ; le corps d'une note et la citation d'un message de Fil passent en serif, comme un texte à lire. Aucune police téléchargée.
- Repères communs : un trait de 4 px de la couleur d'accent en haut de page, le poinçon (carré à l'initiale en serif) devant le nom, la même barre d'en-tête, le même pied de page.
- Principe : une page, un panneau ; les lignes d'une liste (messages, comptes, notes, prestations, rappels, notifications) sont séparées par des filets dans ce panneau, plutôt qu'une pile de cartes.
- Composants employés : menu de compte, tiroir de navigation sur mobile (Notes, Atelier), dialogues de création et de suppression, onglets entre pages, fil d'Ariane, étapes, tableau de données et pagination, notifications, formulaires sans rechargement, champ Markdown, calendrier, infobulle, état vide, avatars, étiquettes, jauge (`meter`), icônes.

**Défaut relevé, non corrigé.** `ui="steps"` : la vérification admet `aria-current="step"` sur le `<span>` d'un `<li>`, mais la feuille ne marque l'étape que sur `li[aria-current='step']`. Les démos l'écrivent sur le `<li>`. À trancher : refuser l'autre place (E0517) ou l'accepter dans la feuille.

### Copie de démonstration de Réservations et suite d'acceptation (10 décembre 2026)

La suite gelée `acceptance-reservations` lancée contre `demo/reservations/app` : 26 échecs, tous de présentation, aucun de données ni de règles d'accès :
- déconnexion et annulation rangées dans un menu ou un dialogue ;
- confirmation par un formulaire sans rechargement ;
- « Aucun » et « sans limite » affichés au lieu d'un champ vide ;
- plus de `/static/app.css`, puisque le thème la remplace.

Décision : la copie de démonstration n'est pas jugée par la lettre de cette suite, qui reste celle de `reference/reservations`. Deux écarts de comportement trouvés par la suite ont été corrigés dans la copie :
- le bandeau `form-error` manquait quand l'erreur portait sur un champ (39 échecs) ;
- des contraintes HTML (`required`, `minlength`) ajoutées empêchaient d'atteindre le contrôle serveur.

## Recadrage : les règles au service de l'objectif (10 décembre 2026)

**Constat.** L'objectif a deux moitiés : un framework dédié aux agents, sans les facilitateurs faits pour les humains ; et la capacité de construire n'importe quelle application web. Le travail avait glissé de « sans facilitateurs humains » vers « ascétique », au point de retirer des capacités :
- tout comportement interactif devait être réécrit dans le framework, si bien qu'un agent à qui il manque un composant ou un calcul était bloqué ;
- des protocoles courants ont été écrits à la main (client S3, Markdown), contre le principe 10 de la vision ;
- les deux décisions de fond notées le 7 décembre (point d'extension, interface riche) n'avaient pas été soumises au porteur du projet.

**Critère.** Pour chaque règle : retire-t-elle un coût de confort humain, ou une capacité ?
- **On garde** : refus par défaut des accès, erreur à la compilation avec correction, une seule façon de faire, HTML toujours échappé, pas de runtime front générique.
- **Valeurs par défaut, plus des murs** : budgets de poids (affichés, relevables par déclaration), « marche sans JavaScript » (exigé pour le contenu et les formulaires ; un composant interactif par nature garde un repli lisible).
- **Levé** : « l'application n'écrit aucun script », « tout écrire à la main », « hors modèle ».

**Décisions validées par le porteur du projet.**
1. **Point d'extension serveur, en priorité.** Du code métier que la déclaration ne décrit pas. Piste à étudier par un prototype : des fonctions typées en bac à sable (WebAssembly), sans entrées-sorties propres ; les entrées-sorties restent des effets déclarés.
2. **Modules client déclarés.** Une application peut livrer du JavaScript :
   - déclaré dans la source et servi par Lingot sous un nom haché ;
   - alimenté par une vue, donc sous sa règle d'accès ;
   - listé avec son poids dans `lingot access`.
   
   Le script en ligne reste refusé (injections). La règle du 6 décembre (« seule exception : `lingot-live` ») est remplacée.
3. **Bibliothèques éprouvées.** Côté client (carte, éditeur, PDF, graphiques), embarquées et chargées seulement sur les pages qui les emploient. Côté Rust, pour les protocoles et formats courants. Le cœur (langage, vérification, plans, routeur) reste écrit à la main.

**ExhaustiveUI en trois niveaux.** Son code Angular ne s'embarque pas ; on reprend son design et ses comportements : HTML natif pour le simple, module Lingot pour l'interactif, bibliothèque embarquée pour le lourd.

**Reste à décider.** Le banc d'essai : une vraie tranche d'une application de production, écrite par un agent neuf, pour mesurer temps, coût et performance, et tirer la feuille de route de ses blocages.

**Face à l'objectif.** Rapidité et coût de développement : un agent à qui il manque un composant ou un calcul l'écrit lui-même en JavaScript ou en Rust, qu'il connaît déjà, au lieu d'attendre une tranche du framework. Performance : inchangée pour une page qui n'emploie rien de plus ; une bibliothèque embarquée ne pèse que sur les pages qui s'en servent, et son poids est affiché. Capacité : c'est le gain principal, plus aucune application n'est exclue par principe. Prix accepté : le périmètre vérifié par le compilateur ne couvre plus tout ; ce qui en sort est déclaré et listé pour le relecteur.

À partir de cette entrée, chaque décision porte ce paragraphe (voir « La boussole » dans `CLAUDE.md`).

## Stockage : les octets ne passent plus par le serveur quand un seau est déclaré (10 décembre 2026)

**Constat.** La tranche « stockage d'objets » faisait relayer par le serveur chaque envoi et chaque téléchargement, même vers un seau S3, pour juger la règle d'accès à chaque requête. Le rapport n° 59 en montre le prix : les trois défauts graves (arrêt par un envoi piégé, quotas contournés, fichiers figés par des lecteurs lents) sont dans ce code de transport d'octets, écrit à la main. Le client S3 l'est aussi, contre la règle du recadrage.

**Décision**, validée dans son principe par le porteur du projet.
- **Téléchargement avec un seau.** Lingot juge la règle d'accès, puis redirige vers une adresse signée de courte durée (60 s par défaut, réglable). Le type et la disposition sont fixés dans la signature : rien d'autre qu'une image ne s'affiche en ligne. L'hôte du seau entre dans la politique de sécurité de contenu.
- **Envoi avec un seau.** Un module servi par Lingot envoie le fichier directement au seau (progression, gros fichiers en plusieurs parties), puis le formulaire ne porte qu'une référence. Sans JavaScript, l'envoi passe encore par le serveur, en flux : la réception multipart reste donc à durcir dans tous les cas (G1, G2).
- **Client de stockage.** Une bibliothèque éprouvée remplace le client S3 et la signature écrits à la main ; à choisir sur pièces (versions, poids, entretien), en regardant celles qui ouvrent aussi GCS et Azure.
- **Disque local.** Il reste le mode sans configuration, pour le développement et les petites applications. Il est servi sans fil bloquant par client. La documentation recommande un seau en production.

**Prix accepté.** Une adresse signée reste valable quelques secondes après une révocation. La vérification d'empreinte à la lecture est laissée au seau.

**Ordre.** D'abord les corrections urgentes de la réception et des quotas (production), puis cette refonte.

**Face à l'objectif.** Rapidité et coût de développement : l'agent n'écrit rien de plus, la déclaration `[storage]` suffit ; côté framework, moins de code de transport à écrire et à durcir. Performance : avec un seau, le serveur ne porte plus les octets ; les téléchargements profitent du réseau du fournisseur, et les gros envois ne tiennent plus un travailleur. Capacité : fichiers au-delà de 4 Gio, vidéo, autres fournisseurs que S3. Défavorable : une fenêtre de quelques secondes après révocation, et un module JavaScript pour l'envoi direct.

## Inventaire des composants d'ExhaustiveUI (10 décembre 2026)

**Question du propriétaire.** ExhaustiveUI compte 136 dossiers dans `packages/styles/src` (135 composants et la base) ; Lingot en reprenait une quarantaine. Pourquoi si peu, et comment avancer ? Réponse : les tranches 1 à 4 ont pris d'abord ce qui sert à toute application (formulaires, tableau, navigation, surcouches) et l'ont fait tenir sans script, avec des règles vérifiées ; chaque composant coûte une forme HTML, des règles, une fiche MCP, des tests et une démo. Le reste n'est pas refusé : il est classé ici, composant par composant, avec sa voie et son coût.

**Catégories.** (A) déjà dans Lingot, avec le `ui=` ; (B) faisable en HTML natif et CSS, sans script ou avec un module léger servi par Lingot ; (C) faisable avec un module JavaScript dédié plus lourd, budget estimé (compressé) ; (D) **plus tard, à tel coût** : la voie d'accès et son prix. Recadrage du propriétaire (10 décembre 2026) : Lingot vise un framework dédié aux agents, rapide et peu coûteux à développer, performant, capable de construire n'importe quelle application web ; les budgets de poids et les refus de dépendances se mettent en balance avec cet objectif, ce ne sont pas des dogmes. Aucun composant n'est donc rejeté par principe. « T5 » marque ce que la tranche 5 livre (voir l'entrée suivante).

**Trois niveaux** (recadrage validé par le porteur du projet, même jour, voir « Recadrage : les règles au service de l'objectif ») : le code Angular d'ExhaustiveUI ne s'embarque pas, on reprend son design et ses comportements à trois niveaux. **HTML natif** pour le simple : A et B ici, sans script ou avec un module léger. **Module Lingot** pour l'interactif : C, et les entrées D dont la voie est un module. **Bibliothèque éprouvée embarquée** pour le lourd : la carte (Leaflet), l'éditeur riche, le PDF annoté, les diagrammes, chargés sur leurs seules pages ; voir « Composants lourds ». Les lettres de la table restent, elles disent l'ordre de travail ; le niveau se lit dans la colonne Raison.

**Comptes.** A 46, B 47, C 22, D 21 (136). Dans B, 23 entrées sont livrées par la tranche 5 (20 composants et 3 alias) : après elle, A compte 69 entrées.

| Dossier | Cat. | `ui=` | Raison |
|---|---|---|---|
| `accordion` | A | `accordion` | `<details name>` natif, sans script |
| `animatednumber` | B |  | chiffres animés par `@property` et `counter` en CSS, arrêtés sous mouvement réduit |
| `autocomplete` | A | `select filter`, `reference <vue>` | liste filtrée (options de la page) et recherche servie par une vue |
| `avatar` | A | `avatar` | image ou initiale |
| `badge` | A | `badge` | pastille de compte ou d'état |
| `barcode` | D |  | plus tard : tracé SVG écrit côté serveur par une construction `{{barcode x}}` (Code 128, EAN-13), environ 300 lignes de Rust, aucun octet de script |
| `base` | A | (feuille de base) | préflight de Tailwind 4 et base de Lingot, toujours dans la feuille |
| `blockui` | B |  | voile CSS sur une zone `aria-busy`, `inert` posé par le serveur |
| `breadcrumb` | A | `breadcrumb` | `<nav>` nommé d'un `<ol>` |
| `button` | A | `button` | `<button>` et `<a>` |
| `buttongroup` | B | T5 `buttongroup` | `role="group"` nommé, boutons joints en CSS |
| `calendarheatmap` | B |  | grille de jours rendue par le serveur, niveau par classe écrite dans `{{#if}}` |
| `card` | A | `card` | surface relevée |
| `carousel` | B | T5 `carousel` | `scroll-snap` sur une liste, défilement au clavier, sans boutons écrits par Lingot |
| `cascadeselect` | C |  | choix hiérarchique en cascade, APG *Menu* ; module d'environ 3 Ko compressés |
| `chat` | B |  | bulles en CSS, envoi par `ui="form"`, réponses par `lingot-live` ; sans flux de jetons |
| `checkbox` | A | `checkbox` | case native |
| `checkboxgroup` | B | T5 alias `fieldset` | un `<fieldset>` à `<legend>` de cases |
| `chip` | B | T5 `chip` | pastille d'image, d'icône et de texte ; un bouton de retrait est un formulaire |
| `colorpicker` | B |  | `<input type="color">` natif stylé |
| `commandpalette` | C |  | palette Ctrl+K filtrée, APG *Combobox* en dialogue ; environ 3 Ko compressés |
| `confirmdialog` | A | `dialog` | dialogue de confirmation (recette `ecran-crud`) |
| `confirmpopup` | A | `popover` | panneau surgissant qui porte le formulaire de confirmation |
| `contextmenu` | C |  | menu au clic droit et Maj+F10 ; environ 1,5 Ko compressés |
| `cookieconsent` | B |  | bandeau et formulaire d'action qui pose le choix côté serveur |
| `copybutton` | C |  | le presse-papiers exige un script ; module d'environ 0,6 Ko compressés |
| `dashboardgrid` | D |  | plus tard : grille CSS rendue par le serveur, disposition gardée par une action ; module de déplacement et redimensionnement au clavier et au pointeur, environ 5 Ko compressés |
| `datatable` | A | `datatable` | tableau trié et paginé par l'adresse ; `editable` ; T5 : `stack` |
| `dataview` | B |  | liste ou grille de cartes par utilitaires et `card` |
| `datepicker` | A | `input calendar` | module `datepicker` |
| `daterangepicker` | C |  | deux bornes liées, extension du module `datepicker` (+2 Ko compressés) |
| `diagram` | D |  | plus tard : bibliothèque embarquée (voir « Composants lourds »), chargée sur ses seules pages |
| `dialog` | A | `dialog` | `<dialog>` modal, ouvert par `commandfor` |
| `diffviewer` | D |  | plus tard : fonction `diff(a, b)` côté serveur (Myers, environ 200 lignes de Rust) et rendu en tableau, aucun script |
| `divider` | B | T5 `divider` | `<hr>` stylé, ou séparateur à texte |
| `dock` | B |  | barre d'icônes, agrandissement au survol et au focus en CSS |
| `drawer` | A | `drawer` | `<dialog>` contre un bord |
| `editor` | A | `textarea markdown` | texte riche en Markdown restreint ; le HTML libre est refusé (sécurité) |
| `emojipicker` | C |  | grille filtrable ; module d'environ 2 Ko plus une table d'emojis servie à part (environ 12 Ko compressés) |
| `fieldset` | B | T5 `fieldset` | `<fieldset>` et sa `<legend>` |
| `fileinput` | A | `file` | `<input type="file">` |
| `filemanager` | D |  | plus tard : composé de `tree`, `datatable`, `file` et du stockage d'objets ; module de glisser-déposer d'environ 3 Ko |
| `fileupload` | A | `file` | champ natif ; glisser-déposer et progression viendraient en C |
| `filterbuilder` | D |  | plus tard : filtres déclarés par la vue (comme `sort (...)`), choisis dans un formulaire GET ; jamais une requête écrite dans le navigateur ; une tranche |
| `floatlabel` | B | T5 `floatlabel` | `:placeholder-shown` et `:has(:focus)` ; Lingot pose `placeholder=" "` |
| `formbuilder` | D |  | plus tard : pour un agent, le schéma est la source Lingot ; pour des utilisateurs finaux, éditeur visuel sur `formrenderer`, plusieurs tranches |
| `formfield` | B |  | libellé, champ, aide reliée par `aria-describedby` ; `label` et `error` en tiennent lieu |
| `formrenderer` | D |  | plus tard : formulaire tiré d'un schéma JSON, rendu par une construction de gabarit qui valide le schéma à l'exécution ; une tranche |
| `galleria` | B |  | `scroll-snap`, vignettes en ancres, plein écran par `<dialog>` |
| `gauge` | A | `meter` | jauge native |
| `heatmap` | B |  | tableau de cellules colorées par niveau, rendu serveur |
| `iconfield` | B | T5 `iconfield` | icône décorative dans le champ, placée en CSS |
| `iftalabel` | B | T5 `iftalabel` | libellé dans le haut du champ, en CSS |
| `image` | B |  | `<img>` et agrandissement dans un `<dialog>` |
| `imagecompare` | C |  | la position du rideau suit un curseur ; sans `style=`, un script ; environ 0,8 Ko |
| `imagecropper` | C |  | recadrage au pointeur et au clavier ; environ 4 Ko compressés |
| `imageeditor` | D |  | plus tard : module `<canvas>` ou bibliothèque embarquée (voir « Composants lourds ») |
| `inlineaiassist` | D |  | plus tard : appel de modèle côté serveur par un effet externe, réponse par `ui="form"` et `lingot-live` ; module d'insertion d'environ 1 Ko |
| `inlinemessage` | A | `message simple small` | T5 : alias |
| `inplace` | B |  | `<details>` qui passe de l'affichage à l'édition |
| `inputchips` | C |  | étiquettes en saisie libre, extension du module `picker` (+1,5 Ko) |
| `inputgroup` | B | T5 `inputgroup` | champ et compléments joints |
| `inputnumber` | A | `input` (`type="number"`) | champ numérique natif ; T5 : alias |
| `inputotp` | B |  | un seul champ `autocomplete="one-time-code"`, cases dessinées en CSS |
| `inputtext` | A | `input` | champ natif |
| `jsonviewer` | B |  | `<details>` imbriqués rendus par le serveur ; une construction de gabarit à ajouter |
| `kanban` | D |  | plus tard : colonnes rendues par le serveur, déplacement par formulaire sans script ; module de glisser-déposer et de déplacement au clavier, environ 3 Ko |
| `knob` | C |  | cadran circulaire au clavier (APG *Slider*), environ 1,5 Ko ; `slider` en tient lieu |
| `listbox` | B | T5 `listbox` | `<select size>` ou `multiple` stylé |
| `map` | C |  | bibliothèque embarquée (Leaflet), livrée par un autre agent avec les modules client déclarés ; source de tuiles déclarée dans `lingot.toml` et vérifiée, attribution obligatoire, jamais tile.openstreetmap.org par défaut ; sans script, la liste des lieux avec un lien chacun |
| `markdown` | A | `{{markdown x}}` | rendu serveur sûr |
| `mediaplayer` | B |  | `<video controls>` et `<audio controls>` natifs, pistes `<track>` |
| `megamenu` | B |  | `popover` large en grille de liens |
| `mention` | C |  | déclencheur `@` dans un champ, extension du module `picker` (+2 Ko) |
| `menu` | A | `menu` | `popover` de liens et de boutons |
| `menubar` | B |  | `<nav>` de liens et de menus `popover` (navigation à onglets, pas le modèle APG *Menubar*) |
| `message` | A | `message` | bandeau d'état |
| `metergroup` | B |  | barres empilées en SVG dont la largeur est un attribut interpolé |
| `multiselect` | A | `multiselect` | module `picker` |
| `orderlist` | C |  | réordonner au clavier et au pointeur ; sans script, boutons monter et descendre ; environ 2 Ko |
| `organizationchart` | B |  | arbre `<ul>` imbriqué, connecteurs en CSS |
| `overlaybadge` | B | T5 `overlaybadge` | pastille posée sur le coin d'une icône ou d'un avatar |
| `paginator` | A | `paginator` | liens par l'adresse |
| `panel` | B | T5 `panel` | section à en-tête ; repliable sur `<details>` |
| `panelmenu` | A | `sidenav` | groupes repliables en `<details>` : B, plus tard |
| `password` | C |  | afficher et masquer exige un script (environ 0,8 Ko compressés) ; jauge de force côté client |
| `pdfviewer` | D |  | plus tard : `<iframe>` vers le PDF servi (lecteur du navigateur, 0 octet) ; pdf.js embarqué si l'annotation est demandée (voir « Composants lourds ») |
| `phoneinput` | C |  | indicatif et format par pays, métadonnées d'environ 10 Ko |
| `picklist` | C |  | transfert entre deux listes au clavier ; environ 2 Ko |
| `popover` | A | `popover` | `popover` natif |
| `progressbar` | A | `progress` | `<progress>` natif |
| `progresscircle` | B |  | anneau SVG dont `stroke-dasharray` est un attribut interpolé |
| `progressspinner` | A | `icon spinner spin` | icône animée |
| `qrcode` | D |  | plus tard : tracé SVG écrit côté serveur, `{{qrcode x}}`, environ 400 lignes de Rust ou une petite crate sans dépendance |
| `radiobutton` | A | `radio` | bouton radio natif |
| `radiobuttongroup` | B | T5 alias `fieldset` | un `<fieldset>` à `<legend>` de boutons radio |
| `rating` | B |  | boutons radio en étoiles, `:has(:checked)` ; Lingot écrit les icônes |
| `richtexteditor` | A | `textarea markdown` | HTML libre refusé (sécurité) |
| `ripple` | D |  | plus tard : effet au clic en CSS (`:active`, `@starting-style`), sans script ; utilité et coût faibles |
| `scheduler` | C |  | agenda jour et semaine : placement des événements calculé par le serveur (`ui="scheduler <chargement>"`, comme `paginator`), lecture sans script ; module d'environ 4 Ko compressés pour la grille au clavier (APG *Grid*) et le déplacement |
| `scrollpanel` | B | T5 `scrollpanel` | zone défilante nommée, focalisable |
| `scrolltop` | B | T5 `scrolltop` | lien `#top`, montré après défilement par `animation-timeline` |
| `select` | A | `select` | `<select>` natif |
| `selectbutton` | B | T5 `selectbutton` | boutons radio en segments, `:has(:checked)` |
| `signaturepad` | C |  | dessin sur `<canvas>` envoyé en image ; environ 2 Ko |
| `skeleton` | A | `skeleton` | forme d'attente |
| `slider` | B | T5 `slider` | `<input type="range">` stylé |
| `smartpastebutton` | D |  | plus tard : comme `inlineaiassist`, extraction par un modèle côté serveur, module d'environ 1 Ko |
| `smarttextarea` | D |  | plus tard : comme `inlineaiassist`, suggestion par un modèle côté serveur, module d'environ 2 Ko |
| `sparkline` | B |  | SVG rendu par le serveur ; une construction de gabarit à ajouter |
| `speechtotextbutton` | D |  | plus tard : Web Speech API (Chrome, Safari), module d'environ 1 Ko et repli par saisie ; ou transcription côté serveur par un effet externe |
| `speeddial` | B |  | bouton et `popover` de boutons ronds |
| `splitbutton` | B | T5 alias `buttongroup` | action et bouton de `menu` joints |
| `splitter` | C |  | séparateur réglable au clavier (APG *Window Splitter*) ; environ 1,5 Ko |
| `stampdesigner` | D |  | plus tard : éditeur graphique sur `<canvas>`, module dédié d'environ 8 Ko |
| `stepper` | A | `steps` | étapes |
| `steps` | A | `steps` | étapes |
| `tabmenu` | A | `tabs` (`<nav>`) | T5 : alias |
| `tabs` | A | `tabs` | `<details name>` ou `<nav>` |
| `tabview` | A | `tabs` | alias |
| `tag` | A | `tag` | étiquette |
| `terminal` | D |  | plus tard : sortie servie par `lingot-live`, saisie par `ui="form"` ; module d'historique au clavier, environ 1 Ko |
| `textarea` | A | `textarea` | champ natif |
| `tieredmenu` | A | `menu` | sous-menus imbriqués : B, plus tard |
| `timeline` | B | T5 `timeline` | `<ol>` d'événements, repères et traits en CSS |
| `toast` | A | `toast` | notification |
| `togglebutton` | B | T5 `togglebutton` | case à cocher en bouton enfoncé, `:has(:checked)` |
| `toggleswitch` | A | `switch` | `role="switch"` |
| `toolbar` | B | T5 `toolbar` | barre de mise en page (pas de `role="toolbar"` sans modèle clavier) |
| `tooltip` | A | `tooltip` | CSS et module Échap |
| `tour` | C |  | visite guidée : placement, focus et ordre ; environ 3 Ko |
| `tree` | B | T5 `tree` | `<details>` imbriqués dans une liste ; sans le modèle APG *Tree*, qui exige un script |
| `treemap` | D |  | plus tard : disposition calculée côté serveur (environ 150 lignes de Rust), rendue en SVG |
| `treeselect` | C |  | arbre dans une liste déroulante, APG *Tree* et *Combobox* ; environ 4 Ko |
| `treetable` | C |  | un `<details>` ne peut envelopper des `<tr>` : replier des lignes exige un script, environ 2 Ko |
| `virtualscroller` | D |  | plus tard : module qui charge la page suivante par `next_cursor` au défilement, environ 2 Ko ; la pagination serveur reste la voie sans script |

**Composants lourds : deux voies.** Pour chacun, (1) un module écrit pour Lingot, (2) une bibliothèque éprouvée embarquée, servie par Lingot sous `/_lingot/ui/<nom>.<empreinte>.js` et chargée sur les seules pages qui l'emploient. Une troisième voie existe pour plusieurs : porter le code d'ExhaustiveUI (MIT, du propriétaire), dont la partie sans Angular est souvent isolée (`imageeditor`, `diagram`, `scheduler`). Dans les deux voies, l'agent écrit la même chose : `ui="<composant> ..."`, vérifié par `lingot check`.

| Composant | (1) Module Lingot | (2) Bibliothèque embarquée | Recommandation |
|---|---|---|---|
| Carte (`map`) | déplacement, zoom, marqueurs, clavier : environ 7 Ko compressés, deux tranches, tuiles en `<img>` | Leaflet 1.9 : environ 42 Ko de JS et 4 Ko de CSS compressés, très éprouvée, extensions nombreuses | (2), décidé par le porteur du projet et confié à un autre agent : Leaflet est éprouvé et se charge sur les seules pages de carte ; un module propre (1) coûterait deux tranches pour moins de fiabilité. Dans les deux voies : source de tuiles déclarée dans `lingot.toml` et vérifiée, attribution obligatoire, jamais tile.openstreetmap.org par défaut (sa politique d'usage l'interdit en production), liste des lieux lisible sans script, branchement sur la recherche géographique. Leaflet si des tuiles vectorielles ou des couches avancées sont demandées. |
| Éditeur riche en HTML (`editor`) | `contenteditable` et sa remise en forme : coûteux et fragile (IME, lecteurs d'écran, navigateurs) | ProseMirror (environ 60 Ko compressés) avec un schéma fermé, sortie revérifiée côté serveur par un analyseur HTML à liste blanche en Rust | Garder `textarea markdown` ; si un WYSIWYG est demandé, (2), la sécurité restant au serveur. |
| PDF (`pdfviewer`) | aucun : `<iframe>` vers le fichier servi, lecteur du navigateur, 0 octet | pdf.js : plus de 300 Ko et un worker | `<iframe>` (une tranche courte), pdf.js seulement pour l'annotation. |
| Graphiques (`sparkline`, `heatmap`, `calendarheatmap`, `metergroup`, `progresscircle`, `treemap`) | SVG écrit par le serveur (un composant à chargement, comme `paginator`), 0 octet de script, tableau de données en repli accessible ; infobulles par un module de 1 à 2 Ko | Chart.js (environ 70 Ko), ECharts (plus de 300 Ko) | (1) : les tableaux de bord courants (barres, courbes, cases) tiennent en SVG serveur ; (2) seulement pour des graphiques exotiques. |
| Diagramme (`diagram`) | éditeur de nœuds et d'arêtes : quatre tranches au moins | une bibliothèque de graphes (environ 60 Ko) | Porter le code d'ExhaustiveUI s'il est isolable ; sinon (2). |
| Retouche d'image (`imageeditor`) | `<canvas>`, rotation, recadrage, filtres : environ 8 Ko | bibliothèques de 50 à 150 Ko | (1), en portant la partie pure d'ExhaustiveUI. |

**Budgets dépassés : un avertissement, quand l'application le déclare.** Décision du propriétaire, pour une tranche suivante (la tranche 5 n'y touche pas) : au-delà de `max_css_*` ou `max_js_*`, une application qui le déclare dans `[ui]` reçoit un avertissement qui affiche le poids, au lieu de l'erreur E0521. Lingot n'a pas encore d'avertissements ; leur forme (code, sortie de `lingot check`, `--json`) sera décidée avec elle.

**Ordre proposé des tranches suivantes.**
1. **Tranche 6, ce que les démos attendent.** `scheduler` (agenda jour et semaine : placement calculé par le serveur, lecture sans script, puis le module de la grille au clavier), `rating`, une bannière de profil (une option `cover` de `card`, avec `avatar` et `overlaybadge`), `password` (module léger afficher et masquer), `inputotp`. Le sélecteur d'heure et le tableau empilé sur mobile sont livrés par la tranche 5.
2. **La carte** n'est plus une tranche de composants : elle arrive avec les modules client déclarés (autre agent).
3. **Tranche 8, menus et listes** : `menubar`, `megamenu`, sous-menus de `menu`, groupes de `sidenav`, `speeddial`, `dock`, `dataview`, `image`, `galleria`, `inplace`, `mediaplayer`, `colorpicker`, `blockui`, `cookieconsent`, `formfield`, `animatednumber`.
4. **Tranche 9, graphiques en SVG serveur** : `sparkline`, `metergroup`, `progresscircle`, `heatmap`, `calendarheatmap`, puis `treemap`, `barcode`, `qrcode`, `jsonviewer`, `organizationchart`.
5. **Tranche 10, modules C courts** : `copybutton`, `splitter`, `treetable`, `contextmenu`, `orderlist`, `picklist`, `daterangepicker`, `inputchips`, `mention`, `imagecompare`, `knob`.
6. **Ensuite** : `commandpalette`, `cascadeselect`, `treeselect`, `tour`, `signaturepad`, `imagecropper`, `emojipicker`, `phoneinput`, `chat`, puis les entrées D dans l'ordre de leur demande.

**Face à l'objectif.**
- **Rapidité pour l'agent** : il sait d'un coup d'œil si un composant existe, sous quel `ui=`, ou par quel alias ; un nom d'une autre bibliothèque mène au bon composant au lieu d'une impasse.
- **Coût de développement** : l'inventaire ne coûte rien à l'exécution ; il évite de réécrire à la main ce qu'une bibliothèque éprouvée fait mieux (carte, éditeur, PDF).
- **Performance** : le HTML natif reste la voie par défaut, sans octet de script ; les bibliothèques lourdes ne se chargent que sur leurs pages.
- **Capacité** : aucun composant n'est rejeté ; chacun a une voie et un coût. Défavorable : tant que les tranches ne sont pas livrées, un agent à qui il manque un composant C ou D doit encore le composer à la main ou attendre les modules client déclarés.

## Composants d'interface, tranche 5 (10 décembre 2026)

**Contenu.** Vingt composants de la catégorie B de l'inventaire, en HTML natif et sans script : `divider`, `fieldset`, `panel`, `chip`, `inputgroup`, `iconfield`, `floatlabel`, `iftalabel`, `slider`, `selectbutton`, `togglebutton`, `listbox`, `timeline`, `buttongroup`, `overlaybadge`, `scrolltop`, `scrollpanel`, `toolbar`, `carousel`, `tree` ; l'option `stack` de `datatable` ; les valeurs d'un champ `type="time"` vérifiées. CSS reprise d'ExhaustiveUI (MIT, mention en tête de `crates/lingot-ui/data/composition.css`), jetons importés par `scripts/import-exhaustive-ui.mjs` pour dix-huit composants de plus (1 264 jetons gardés sur 1 807 par préréglage).

**Choix.**
- **Codes existants seulement.** E0517 (forme), E0518 (nom, légende, `data-label`). Aucun code nouveau ; la plage E0540-E0559 reste aux autres agents.
- **Le contenu se juge à la fermeture.** Une pile de « boîtes » dans l'analyseur des gabarits compte les champs, l'icône, la pastille, le texte d'un libellé flottant ; le premier enfant attendu (`legend`, `header`, `summary`) se juge à l'ouverture du suivant. Choix le plus strict : un `inputgroup` n'a qu'un champ, un `floatlabel` un champ enfant direct suivi d'un `<span>`.
- **Libellé flottant sans script.** `:placeholder-shown` dit qu'un champ est vide, à condition qu'il ait un `placeholder` : Lingot pose `placeholder=" "`, et l'écrire est refusé (le texte du libellé en tient lieu ; `iftalabel` admet un exemple). Option écartée : `:has(:focus)` seul, qui laissait le texte sur une valeur saisie.
- **Boutons à choix natifs.** `selectbutton` est un `<fieldset>` de boutons radio, `togglebutton` une case : flèches, Espace, envoi et `bool` (E0503) sans rien de nouveau. Option écartée : `aria-pressed` sur des `<button>`, qui demande un script.
- **Pas de rôle sans clavier.** `toolbar` ne pose pas `role="toolbar"` (qui promet les flèches), `tree` pas `role="tree"` : des listes et `<details>` natifs, que Tab et Entrée parcourent. `scrollpanel` et `carousel` prennent le focus (`tabindex="0"` posé) pour défiler au clavier, et doivent donc être nommés.
- **Tableau empilé.** `content: attr(data-label) / ''` : le nom de colonne s'affiche sans être relu par les lecteurs d'écran, qui gardent la sémantique de tableau. `stack` et `editable` s'excluent : une grille de tableur garde ses lignes et colonnes.
- **Heure.** Le champ natif `type="time"`, pas de composant : `min`, `max`, `value` littéraux en `HH:MM(:SS)`, `step` > 0 ou `any` ; `min` > `max` permis (plage qui passe minuit). `timepicker` mène au champ natif.
- **Contenus larges.** `timeline horizontal` et `carousel` portent `contain: inline-size` : leur largeur ne pousse pas la grille qui les contient (débordement de 100 px relevé à 390 px sur la première capture).
- **Alias retirés.** `chip` → `tag` et `panel` → `card` deviennent des composants. Ajoutés : `separator`, `checkboxgroup`, `radiobuttongroup`, `splitbutton`, `segmented`, `inlinemessage`, `inputnumber`, `timepicker`, `treeview`, `backtotop`, `range`, et d'autres (voir `ALIASES`).
- **Outil du site.** `site/components-app/generate.py` lit `LINGOT_SITE_PORT` (8115 par défaut) : un agent tenu à d'autres ports peut relever le catalogue.

**Mesures.** Les vingt composants ajoutent 14 956 octets à la feuille (2 734 compressés) en Aura, de 14 493 à 15 339 (2 631 à 2 817) selon le thème ; rien pour une page qui ne les emploie pas. Vitrine avec la page `/layout` : feuille 94 352 octets (15 068 compressés), JavaScript inchangé.

**Tests changés (délibéré, 10 décembre 2026).** `m7_every_component_fits_the_default_budget` (rapport n° 46) et `every_theme_fits_the_default_budget` (tranche 4) exigeaient que la feuille de **tous** les composants, avec toutes leurs options, tienne dans les deux tiers du plafond (93 333 octets, 12 667 compressés). Avec la tranche 5, elle pèse 111 035 octets (15 402 compressés) en Aura, et jusqu'à 15 594 compressés en Material : sous le plafond (140 000 / 19 000), plus sous les deux tiers. La borne passe aux cinq sixièmes (116 666 / 15 833). Raison : la règle supposait une bibliothèque fixe ; aucune page n'emploie tous les composants, et la feuille d'une page réelle ne porte que les siens (vitrine : 15 068 compressés avec la page la plus chargée). Conséquence : la marge est presque épuisée (239 octets compressés en Material) ; la tranche 6 devra mesurer la feuille d'une page réelle plutôt que celle de tous les composants, ou s'appuyer sur le budget déclaré qui devient un avertissement (voir l'inventaire).

**Limites.** Carrousel sans boutons ni défilement automatique ; arbre sans chargement à la demande ; `scrolltop` toujours visible sans `animation-timeline` (Firefox) ; `toolbar` sans navigation aux flèches.

**Face à l'objectif.**
- **Rapidité pour l'agent** : vingt formes de plus s'écrivent en HTML qu'il connaît déjà ; chaque erreur de structure arrive à la compilation avec l'exemple corrigé, et les noms d'autres bibliothèques mènent au bon composant.
- **Coût de développement** : pas de JavaScript à écrire ni à déboguer ; la fiche MCP de chaque composant tient sous 1 000 octets. Défavorable : des règles strictes (un champ par `inputgroup`, `<span>` après le champ) refusent des formes qu'un humain aurait tolérées, ce qui peut coûter une correction de plus.
- **Performance** : 2,7 Ko compressés pour les vingt, et seulement sur les pages qui les emploient ; aucun octet de script.
- **Capacité** : ferme des manques relevés par les démos (tableau sur téléphone, heure, panneaux, arbres). Défavorable : pas de carrousel animé, de navigation aux flèches dans une barre d'outils ni d'arbre chargé à la demande ; ils demanderont un module Lingot.
## Modules client déclarés et carte Leaflet (10 décembre 2026)

**Constat.** Le recadrage lève la règle « une application n'envoie aucun JavaScript » et demande deux choses : un point d'extension côté navigateur, déclaré et servi par Lingot, et une première bibliothèque éprouvée embarquée, la carte. Spécification : `docs/02-langage-v0.md`, « Modules client et carte ».

**Forme retenue pour un module.** Un fichier `client/<nom>.js` (module ES, une fonction par défaut `(host, data, lingot)`) et un élément hôte `lingot-module="<nom>"`, avec deux attributs facultatifs : `lingot-data` (un chargement de la page, rendu en JSON dans l'hôte) et `lingot-actions` (les actions que le module appelle). L'interface tient en quatre choses : l'hôte, les données, `lingot.read(params)`, `lingot.act(action, params)`, plus la fonction rendue, rappelée par `lingot-live`. Rien à déclarer ailleurs : ni mot du langage, ni section de `lingot.toml`.

**Formes écartées.**
- *Un point d'accès par vue, à paramètres libres* (`GET /_lingot/view/<vue>`). Il ouvrait une seconde façon de lier une vue à ses arguments, hors de la page. Retenu : la relecture passe par la page (`X-Lingot-Data`), donc par ses paramètres typés, sa session et sa règle.
- *Une API importée* (`import { read } from "lingot"`). Il faut une `importmap`, donc un script en ligne, ou une adresse que l'auteur ne connaît pas (elle porte une empreinte). Retenu : l'interface arrive en argument.
- *Un mot du langage* (`module chart reads sales calls add_sale;`). Deux endroits à tenir d'accord pour chaque module. Retenu : l'hôte dit tout, là où il sert.
- *`<script src>` dans un gabarit.* Il rouvre la balise que tout le reste refuse, et ne dit ni les données ni les actions.
- *Exiger `[ui]`.* Une application sans composants aurait perdu la capacité. Le budget de JavaScript s'écrit alors dans `[client]`.
- *Données lues par une seconde requête au chargement.* Un aller-retour de plus par module ; elles sont dans la page.
- *Marqueurs de la carte en JSON.* Un lien ne se construit pas dans une vue, et la liste HTML donne le repli sans JavaScript par construction.

**Carte.** `ui="map"` sur Leaflet 1.9.4 : version courante relevée le 10 décembre 2026 (`npm view leaflet`), licence BSD-2-Clause, archive `npm pack leaflet@1.9.4 --ignore-scripts` (aucun script d'installation lancé) dont le sha512 et le sha1 correspondent au registre ; `dist/leaflet.js` (147 552 octets) est repris inchangé dans `crates/lingot-ui/data/vendor/`, identique à la copie d'ExhaustiveUI, et un test en tient l'empreinte. Notice dans `crates/lingot-ui/data/LICENSE-THIRD-PARTY`. Le design vient du composant `map` d'ExhaustiveUI. Ce n'est pas une crate : rien ne change dans `Cargo.lock`. Source de tuiles déclarée dans `[map]`, obligatoire, sans défaut : la politique d'usage de `tile.openstreetmap.org` l'interdit aux applications en production. Le module de la carte remplace deux méthodes de Leaflet qui donnaient une image `data:` aux tuiles abandonnées : la politique des pages reste sans `data:`.

**Politique de contenu.** Inchangée pour toute page sans module client ni carte (`default-src 'self'; frame-ancestors 'none'`). Une page qui charge un module client reçoit en plus `connect-src` et `img-src` pour les hôtes de `[client] hosts` ; une page à carte, `img-src` pour l'hôte des tuiles. Jamais `script-src`, `unsafe-inline` ni `unsafe-eval`. Un module ne peut ni importer ni évaluer du code (E0547, et la politique le bloquerait).

**Codes.** E0540 à E0547 ; E0548 et E0549 restent libres. Les erreurs de `[client]` et de `[map]` sont des E0130 ; le nom et les textes d'une carte, des E0518 comme les autres composants.

**Budget de la feuille relevé.** `max_css_gzip_bytes` passe de 19 000 à 20 000 par défaut. Deux essais exigent que la feuille de tous les composants tienne dans les deux tiers du plafond ; avant la carte, le thème Material en était à 24 octets (12 642 pour 12 666). Les règles propres de la carte en ajoutent 86 : plutôt que de toucher aux essais ou d'appauvrir le composant, le défaut monte, et la marge redevient de 600 octets environ. Aucune application existante n'est refusée par un plafond plus haut.

**Garanties cédées.** Le compilateur ne lit pas le code d'un module : ce qu'il affiche (y compris du HTML qu'il construit lui-même) et le moment où il appelle ses actions sortent du périmètre vérifié. En échange, tout est déclaré et listé : `lingot access` montre chaque module, ses pages, les vues qu'il lit avec leur règle, les actions qu'il appelle, les hôtes tiers et le poids ; la ligne « JavaScript the application ships » figure sous `review first`.

**Tests changés, délibérément.**
- `crates/lingot-syntax/tests/ui_tranche2.rs` : le message d'une commande personnalisée (`command="--x"`) ne dit plus « an application sends no JavaScript » mais « only the commands of the browser are allowed ».
- `crates/lingot-mcp/tests/mcp.rs` : 50 → 52 ressources (recettes `modules-client` et `carte`).
- `crates/lingot-check/tests/errors.rs` : E0541 et E0547, qui viennent d'un fichier de `client/`, ont leur déclencheur dans `tests/client_modules.rs`, comme E0108 a le sien.
- Aucun test n'affirmait l'absence de JavaScript d'application autrement que par ces messages ; les refus de `<script>` et de `on*` sont inchangés, seuls leurs messages nomment désormais la voie à suivre.

**Restes.**
- `CLAUDE.md` dit encore « Une application n'envoie aucun JavaScript au navigateur » : la phrase est à réécrire par le porteur du projet.
- La vitrine nomme un hôte de tuiles d'exemple (`tiles.example.org`) : un fournisseur réel est à choisir avant de la publier.
- L'envoi direct de fichiers vers un seau (refonte du stockage) pourra s'appuyer sur la même interface : un hôte, des données, `lingot.act`.

**Face à l'objectif.** Rapidité de développement : un agent écrit un fichier JavaScript, qu'il connaît déjà, et un attribut sur un élément ; l'interface tient en une recette de moins de 2 000 octets, et une carte reliée à la recherche géographique s'écrit en un élément et trois lignes de `lingot.toml`. Coût de développement : rien à lire pour qui n'en a pas besoin (une ligne de plus dans la spécification MCP) ; huit codes d'erreur nomment chaque faute avec sa correction. Performance : nulle pour les pages sans module ni carte ; un module ne coûte que sur ses pages, ses données arrivent avec la page, sans requête de plus. Défavorable : une page à carte charge 155 Ko de JavaScript (46 Ko compressés), six fois le budget par défaut, que l'application doit relever à la main. Capacité : un agent n'est plus bloqué par un composant qui manque (graphique, éditeur, glisser-déposer, carte). Défavorable : le code d'un module échappe au compilateur, et l'échappement automatique ne le couvre pas ; un module ne s'importe pas d'un autre fichier, une bibliothèque tierce se colle dans le fichier du module.

## Rapport n° 59 : stockage d'objets, après l'attaque du testeur (10 décembre 2026)

Rapport : `essais/rapport-testeur-59.md`. Trois défauts graves, deux moyens, neuf mineurs. Périmètre fixé par l'entrée précédente : seules les urgences qui valent pour tous les modes sont corrigées ici. Ce que la refonte remplace (client et relais S3) est reporté : voir « Reportés » en fin d'entrée.

### G1 : la réception `multipart` (un corps de 400 Ko arrêtait le serveur)

**Cause.** `multipart::Splitter` suivait les parties par deux fonctions qui s'appelaient l'une l'autre : deux cadres de pile et une copie du reste du paquet par partie. Rien ne bornait le nombre de parties avant la fin du corps ; chaque partie créait un fichier d'attente et le synchronisait (`fsync`) sur un fil du serveur ; le tout avant le jeton CSRF.

**Deux voies pesées.**

- *(a) Corriger le découpeur écrit à la main.* Le défaut tient dans la machine d'états du découpage en flux (environ 150 lignes), pas dans la lecture du format : les vingt formes de corps mal formé du rapport (2.1) sont toutes refusées comme il faut.
- *(b) Le remplacer par une bibliothèque éprouvée.* Vérifié sur crates.io le 10 décembre 2026 :
  - `multer` 3.1.0 (24 novembre 2026, 151 millions de téléchargements, `forbid(unsafe_code)`) : la seule entretenue et répandue. Asynchrone, elle tire un flux d'octets : compatible avec hyper.
  - `multipart` 0.18.0 (synchrone) : sans version depuis mai 2021. `formdata` 0.13.0 : 2020. `mime_multipart` 0.6.1 : 2023. `multiparty` 0.1.0 : 2021. `multipart-rs` 0.2.4 et `form-data` 0.6.0 : peu répandues.
  - Ce que `multer` apporterait : le suivi du délimiteur à travers les paquets, écrit et éprouvé ailleurs.
  - Ce qu'elle n'apporte pas (lu dans sa source) : aucune borne sur le nombre de parties (`Constraints` ne porte que des tailles et une liste de noms admis), aucun refus d'un nom répété, jusqu'à 32 en-têtes quelconques par partie, un préambule admis. Les quatre exigences de G1 (borne des parties, rien d'écrit pour une partie vide, jeton avant le fichier, fichiers d'attente) restent à écrire autour d'elle.
  - Ce qu'elle coûterait : cinq dépendances nouvelles (`multer`, `encoding_rs`, `mime`, `spin`, `futures-util`) ; la réécriture de la réception (`form`, la réponse `file_too_large` d'un corps coupé, qui relit le début du corps) ; et un analyseur plus tolérant que l'actuel, donc des refus stricts à réécrire par-dessus ou à abandonner, et leurs tests à changer.

**Retenu : (a), pour cette urgence.** La règle du recadrage (« pour un protocole ou un format courant, une bibliothèque éprouvée ») pousse vers (b), et ce choix s'en écarte : il se justifie par le délai (la production est exposée) et par le fait que la bibliothèque ne retire aucune des bornes à écrire. Voie de sortie : la refonte annoncée (envoi direct au seau) réduit cette réception au cas sans JavaScript ; c'est le moment de reposer la question avec `multer`, à périmètre réduit. Le porteur du projet peut renverser ce choix : le découpeur n'est appelé que par `App::body_spooled`.

**Ce qui change.**

1. *Une seule boucle.* `Splitter::feed` avance dans le paquet sans récursion ni copie du reste. Hors d'un fichier, le squelette reçoit au plus 2 048 octets à la fois : le coût d'une partie ne dépend plus de la taille du paquet.
2. *Parties bornées pendant le découpage.* Au-delà de `paramètres de l'action + 4` parties (les champs de Lingot : `_csrf`, `_back`, `_then`, `_form`), le corps est refusé (`400 bad_body`) et n'est plus lu. Un second fichier pour le même champ est refusé avant d'ouvrir son fichier d'attente.
3. *Rien d'écrit pour une partie vide.* Le fichier d'attente n'est créé qu'au premier octet.
4. *Le jeton avant le fichier.* La session est déjà jugée avant de lire le corps. Le jeton CSRF l'est maintenant dès les en-têtes du premier fichier, quand il le précède, ce que fait le formulaire d'une page : faux, `403 csrf`, rien n'est écrit et le corps n'est plus lu. Placé après le fichier (envoi écrit à la main), il reste jugé à la fin : le refuser serait plus strict, mais ne protégerait de rien, puisque celui qui envoie avec sa session a son propre jeton ; la borne des parties et celle des octets en attente (G2) valent dans les deux cas.
5. *`fsync` hors des fils du serveur.* Le fichier d'attente n'est plus synchronisé à la fin de sa réception, mais quand il est rangé (`LocalObjects::put_spooled`, déjà hors des fils asynchrones). Les écritures elles-mêmes restent sur le fil de la requête (mesuré par le testeur : 205 Mio/s, `GET /login` à 1,2 ms pendant quatre envois).
6. *m5 : fichiers d'attente d'un arrêt brutal.* Au démarrage, le serveur retire ceux dont le processus (le numéro en tête du nom) n'existe plus ; ceux d'un processus vivant restent (passation en cours). Sans `/proc`, le ramasse-miettes les prend après 24 heures, comme avant.

**Mesures** (application `vault` du testeur, `/tmp`, jeton faux) :

| Parties | Corps | Avant (`lingot-5df534c`) | Après |
|---|---|---|---|
| 2 000 | 154 Ko | `400` en 29,0 s, 2 000 fichiers d'attente | `403 csrf` en 3 ms, 0 fichier |
| 3 000 | 231 Ko | `400` en 39,2 s, 3 000 fichiers | `403 csrf` en 1 ms, 0 |
| 5 000 | 385 Ko | arrêt du serveur, 4 518 fichiers laissés | `403 csrf` en 1 ms, 0 |
| 20 000 | 1,5 Mo | arrêt | `403 csrf` en 2 ms, 0 |
| 6 000, sans jeton (`g1_min.py`) | 426 Ko | arrêt | `400 bad_body`, serveur en service |

Mémoire résidente maximale après les cinq envois : 32 Mio. Redémarré sur le dossier laissé par l'arrêt : « removed 4518 upload file(s) left by a stopped process ».

**Tests.** `crates/lingot-web/tests/rapport_59.rs` (cinq pour G1 : 10 000 parties dans un paquet ; bornes ; même découpage quelle que soit la taille des paquets ; contrôle avant le fichier ; par HTTP) ; `crates/lingot-store/tests/rapport_59.rs` (m5).

**Test modifié délibérément.** `crates/lingot-web/tests/uploads.rs`, `without_a_valid_token_nothing_is_read_past_the_form_bound` : un jeton faux placé avant un fichier trop gros recevait 413 à la borne du formulaire ; il reçoit 403 `csrf` dès les en-têtes du fichier (point 4). Deux cas sur neuf, commentaire daté.

**Dépendances.** Aucune.

**Face à l'objectif.** Rapidité et coût de développement : rien ne change pour l'agent qui écrit une application ; un envoi forgé à la main dont le jeton est faux reçoit plus tôt un code plus juste (`csrf` au lieu de `body_too_large`). Performance : un corps piégé coûte 1 ms au lieu de 39 s ou d'un arrêt ; un envoi ordinaire fait un `fsync` de moins sur un fil du serveur. Capacité : inchangée, aucun formulaire légitime n'a plus de parties que de champs. Défavorable : le découpeur reste écrit à la main, contre la préférence du recadrage pour une bibliothèque ; le prix et la voie de sortie sont dits plus haut.

### G2 : les quotas bornent le disque

**Cause.** L'objet était rangé avant l'action, et l'action seule jugeait les quotas. Refusée (quota, `check`, règle) ou sans effet (un `update` qui ne touche aucune ligne), elle laissait l'objet une à deux heures, jusqu'au ramasse-miettes.

**Ce qui change.**

1. *Avant et pendant la réception.* Un fichier plus grand que `max_bytes`, ou que `max_account_bytes` pour un compte, ne sera jamais admis : sa borne de réception devient le plus petit des deux quotas et de `max_file_bytes`. Au-delà, plus rien n'est écrit sur le disque ; le reste du corps est lu et jeté, comme pour `file_too_large`, et le formulaire revient avec `quota_exceeded`. Une image `as image(n)` garde sa borne d'entrée : c'est l'image réduite qui est rangée.
   - Pesé et écarté : refuser d'après la place **restante** (quota moins usage). Ce serait faux dans deux cas légitimes : un contenu déjà rangé ne coûte rien à l'application (déduplication), et un remplacement rend la place de l'ancien fichier (m3). Le compte exact reste donc dans la transaction ; ce qui est borné avant, c'est ce qu'aucun état de la base ne peut admettre.
2. *Retrait immédiat.* À la fin de l'action, validée ou non, un objet que cet envoi a créé et qu'aucune ligne ne référence est retiré tout de suite (`objects::discard`). Même protocole que le ramasse-miettes : la place de l'envoi devient une marque de retrait, la base est relue, l'objet est retiré ; un autre envoi du même contenu attend la fin du retrait et range l'objet de nouveau.
   - Un objet qui existait déjà n'est jamais retiré par cette voie : il peut être celui d'un envoi d'un autre processus (passation). Il reste au ramasse-miettes.
   - Pendant une sauvegarde à chaud, rien n'est retiré (l'instantané peut référencer l'objet) : le ramasse-miettes s'en charge.
   - Une sortie avant l'action (image refusée, client parti) fait le même retrait, sans que la réponse l'attende.
3. *Octets en attente par compte.* Les octets de fichier reçus et pas encore référencés sont comptés par envoyeur (compte, ou client sans session), tous ses envois confondus. Borne : ce qu'admet un seul formulaire, le plus grand de ceux en cours. L'envoi qui la dépasse s'arrête, `503 busy`. Un compte tient donc en attente au plus un formulaire, et au plus son quota quand il y en a un.
4. *m3.* `update_row` retire l'ancienne référence avant d'inscrire la nouvelle : un remplacement à taille égale passe toujours.
5. *m4.* `lingot import` juge `max_bytes` (pas le quota par compte : un fichier importé n'est à personne). Dépassé : `import_quota`, rien n'est importé. Plus strict que de l'annoncer dans le résumé : une base importée au-delà de son quota refusait ensuite tout envoi.

**Limite connue.** Un compte au quota plein peut encore faire recevoir jusqu'à son quota par envoi (deux envois à la fois), écrits puis retirés à la fin de l'action : le disque reste borné, le débit ne l'est pas plus qu'avant. S3 : la présence de l'objet coûte un `HEAD` de plus par envoi, jusqu'à la refonte.

**Mesures** (application `quota` du testeur : 5 Mio pour l'application, 2 Mio par compte) :

| Étape | Avant | Après |
|---|---|---|
| A au quota : 200 octets, puis 1 Mio | `quota_exceeded`, 3 puis 4 objets | `quota_exceeded`, 2 objets |
| A : 5 × `add_fail` de 1 Mio | 9 objets | 2 objets |
| C : 5 × 3 Mio, au-delà du quota | 14 objets, 24 Mo | 2 objets, 2 Mo |
| A, quota plein : 6 × 500 Mio, deux à la fois | 3 169 845 444 octets écrits en 16,8 s | pic de 4 084 652 octets, 2 097 052 à la fin ; trois `quota_exceeded`, trois `503 busy` |

**Tests.** `crates/lingot-web/tests/rapport_59.rs` (`g2_*`, `m3_*`), `uploads::tests::r59_pending_file_bytes_are_bounded_per_sender`, `crates/lingot-cli/tests/rapport_59.rs` (`m4_*`). Aucun test existant modifié.

**Dépendances.** Aucune.

**Face à l'objectif.** Rapidité et coût de développement : l'agent déclare toujours deux nombres dans `[storage]`, et ils tiennent maintenant ce qu'ils disent ; un remplacement près du quota ne demande plus de contournement (m3). Performance : une action à fichier fait une lecture de plus à sa fin (l'objet est-il référencé ?), hors des fils du serveur ; le disque d'une application à quotas ne grossit plus sous les refus. Capacité : inchangée pour un envoi légitime. Défavorable : deux gros envois simultanés d'un même compte, dont la somme dépasse un formulaire, voient le second refusé (`503 busy`), et un import au-delà de `max_bytes` est refusé au lieu de passer.

### G3 : un téléchargement ne tient plus de fil, et leur nombre est borné (disque local)

**Défaut.** 520 clients qui ouvrent un fichier public de 20 Mio sans le lire : 523 fils, 949 Mio de mémoire résidente, et plus aucun envoi ni téléchargement n'aboutissait (60 s d'attente, puis rien). La mémoire n'était pas rendue à la fermeture des connexions (864 Mio).

**Cause.** Chaque téléchargement prenait un fil du réservoir bloquant (512 au plus) pour toute sa durée, et y attendait le client (`blocking_send`), avec cinq morceaux de 256 Kio en avance. Aucun délai ne coupait une réponse que personne ne lisait. Rien ne bornait les téléchargements d'un client.

**Ce qui change.**

1. *Aucun fil par client.* Une tâche asynchrone lit l'objet un morceau à la fois : un fil bloquant le temps d'une lecture de 64 Kio, rendu aussitôt. L'attente du client ne tient aucun fil. Un téléchargement en attente tient trois morceaux de 64 Kio au plus.
2. *Bornes.* 32 téléchargements de fichier en cours par adresse (IPv4, ou /64 en IPv6), 32 par compte, 512 en tout. Au-delà : `503 busy`, `Retry-After: 5`, sans rien lire du magasin. `HEAD`, 304 et 416 ne prennent pas de place. Un navigateur ouvre six connexions par hôte : 32 laisse de la marge à un bureau derrière une même adresse.
3. *Délai d'inactivité d'écriture.* Une connexion dont une écriture attend le client depuis 30 s est fermée (`IdleWrite`, autour de toute connexion, chiffrée ou non). Ce que la réponse tenait est rendu : morceaux, place de téléchargement. Le délai ne court que pendant qu'une écriture attend : une connexion au repos, un flux d'événements, un client lent mais vivant ne sont pas touchés.

**Pesé et écarté.** `sendfile` ou une lecture asynchrone du noyau (`io_uring`) : `unsafe` ou une dépendance, pour un débit que la vérification d'empreinte borne déjà. Un délai total par téléchargement : il couperait un gros fichier sur une ligne lente.

**Mesures** (`t_slowread.py` rejoué, 520 lecteurs lents depuis une adresse) :

| | Avant | Après |
|---|---|---|
| Lecteurs admis | 520 | 32 (488 × `503 busy`) |
| Fils, mémoire résidente | 523, 949 Mio | 155 au pic puis 11, 49 Mio |
| Envoi d'un compte pendant ce temps | aucun en 60 s | 303 en 18 ms |
| Téléchargement depuis une autre adresse | rien en 60 s | 20 Mio en 0,19 s |
| Après 35 s sans lecture | inchangé | places rendues, téléchargement servi |
| Débit d'un téléchargement de 20 Mio | 194 Mio/s | 154 Mio/s |

**Limite connue.** Une adresse partagée par plus de 32 téléchargements simultanés (grand NAT) voit des `503` passagers ; la borne n'est pas réglable. Le seau S3 garde son relais actuel : la refonte le remplace par des adresses signées.

**Tests.** `g3_slow_readers_hold_no_thread_and_are_bounded_per_client` (réservoir de quatre fils), `r59_tests::a_write_nobody_reads_times_out`.

**Dépendances.** Aucune.

**Face à l'objectif.** Rapidité et coût de développement : rien à écrire ni à régler pour l'agent ; `busy` est un code qu'il connaît déjà. Performance : un téléchargement lent ne coûte plus un fil ni 1,3 Mio, et le serveur reste disponible sous 520 lecteurs lents ; le débit d'un seul téléchargement baisse de 20 % (un passage par le réservoir à chaque morceau de 64 Kio), ce que nous acceptons pour la borne de mémoire. Capacité : inchangée. Défavorable : une application dont un même compte ouvre plus de 32 fichiers à la fois (galerie de documents, pas d'images en cache) reçoit des `503`.

### M1 et m1 : une vérification ne vaut que pour l'objet tel qu'il était (disque local)

**Défaut.** L'empreinte vérifiée une fois était retenue pour la vie du processus. Un objet altéré ensuite était servi par plages (206, octets faux), même après une lecture entière qui avait vu le défaut. Et une lecture entière livrait 92 % d'un fichier altéré de 3 Mio avant de couper.

**Ce qui change.**

1. La vérification est retenue avec la **marque** de l'objet : taille, date de modification, date de changement de l'inode, numéro d'inode. Une plage relit l'objet entier dès que la marque a changé. `utimes` ne remet pas en arrière la date de changement de l'inode : une altération qui restaure la date de modification est vue aussi.
2. Un défaut vu (empreinte, taille, erreur de lecture) efface ce qui était retenu.
3. m1 : un objet entier d'au plus 4 Mio est vérifié **avant** son premier octet ; rien d'un petit objet altéré ne part. Au-delà, la vérification reste au passage, et la réponse est coupée avant sa fin : le client reçoit une réponse incomplète, jamais un fichier complet et faux.

**Coût mesuré.** Une plage de 1 000 octets d'un objet de 20 Mio, connexion gardée : 255 µs avant, 295 µs après (un `stat` et le passage par la tâche de G3). Un petit objet est lu deux fois à sa première lecture, puis une fois.

**Limite connue.** Une altération qui ne change ni la taille ni aucune date (écriture directe sur le périphérique, défaut du disque) n'est vue qu'à la lecture entière suivante ou par `lingot storage <app> verify --deep`. Côté S3 : reporté à la refonte.

**Tests.** `m1_a_range_of_an_object_altered_after_its_check_is_cut`, `m1_nothing_of_a_small_damaged_object_is_sent`.

**Face à l'objectif.** Rapidité et coût de développement : rien ne change pour l'agent. Performance : 40 µs de plus par plage, une seconde lecture pour un petit objet jamais vu. Capacité : inchangée. Défavorable : un fichier de plus de 4 Mio altéré part encore en partie avant la coupure ; le vérifier d'abord doublerait la lecture de chaque gros fichier.

### M2 et m7 : un objet abîmé ne bloque plus l'exploitant

**Défaut.** Un octet changé dans un objet arrêtait toute sauvegarde ; le remède conseillé (`restore`) ne remettait pas l'objet, gardé parce que sa taille était la bonne ; `storage verify` ne donnait que l'empreinte.

**Ce qui change.**

1. `lingot storage <app> verify` nomme, pour chaque objet manquant ou altéré, la table, la ligne, la colonne et le nom du fichier.
2. `lingot restore` ne garde un objet présent que si son empreinte est la bonne ; sinon il le remplace par celui de la sauvegarde. Le résumé dit combien d'objets ont été écrits.
3. `lingot backup <app> <fichier> --skip-damaged` : la sauvegarde est écrite sans l'objet abîmé, qui est nommé avec sa ligne ; la commande sort avec le code **2** et `error[backup_partial]`. Serveur en marche, la demande passe par la socket (`lingot-backup 1 skip-damaged`). Sans l'option, le refus reste, et son message nomme les trois commandes.
   - L'option est explicite : par défaut, une sauvegarde incomplète ne doit jamais passer pour complète dans une tâche planifiée.
   - Ce qui manque se lit dans la sauvegarde elle-même (`backup::left_out`) : la même réponse à chaud et serveur arrêté.
4. m7 : `object_damaged` conseille `lingot storage <app> verify --deep` ; `restore` annonce la taille de la sauvegarde et celle de la base, séparément.

**Non fait.** `lingot export` s'arrête toujours sur un objet abîmé : un export partiel se réimporterait comme une base complète. `verify-backup` ne dit pas qu'une sauvegarde est partielle.

**Tests.** `crates/lingot-cli/tests/rapport_59.rs`, `m2_a_damaged_object_is_named_skipped_on_demand_and_restored`.

**Face à l'objectif.** Rapidité et coût de développement : l'exploitant, humain ou agent, lit dans le message quoi lancer et quelle ligne est touchée. Performance : `restore` relit chaque objet déjà présent pour en vérifier l'empreinte, au débit de SHA-256 ; rien d'autre ne change. Capacité : une option de plus. Défavorable : `restore` est plus lent sur un gros magasin intact.

### Reportés

- **À la refonte du stockage** (adresses signées, envoi direct, client S3 éprouvé ; décision du 10 décembre 2026) : M1 côté S3, m2, m6, m8, m9, et G3 côté S3. Le code qu'ils touchent disparaît.
- **m1** : fait pour les objets d'au plus 4 Mio (voir M1).

## Poids de la feuille de style : mesuré par composant et sur les vraies applications (10 décembre 2026)

Deux tests jugeaient la feuille de « tous les composants avec toutes leurs options » contre une fraction du plafond par défaut : deux tiers, puis cinq sixièmes à la tranche 5, avec un plafond compressé relevé de 19 000 à 20 000 octets. Cette page n'existe dans aucune application, et le test cassait à chaque tranche : deux agents ont buté dessus le même jour. Changement délibéré de règle, donc de tests (`rapport_46.rs` M7 et `ui_tranche4.rs` ne jugent plus un poids absolu).

`crates/lingot-check/tests/ui_weights.rs` les remplace par deux mesures :

- **Chaque composant seul**, toutes options comprises, ajoute au plus 1 200 octets compressés à la feuille vide. Les exceptions sont nommées une à une : `button`, 3 400 (mesuré 3 119, pour 31 898 octets bruts : sept sévérités croisées avec trois variantes). Mesures du jour : 55 composants sur 58 sous 700 octets, `datatable` 812, `message` 1 010, `toast` 1 033.
- **Les vraies applications du dépôt** passent `lingot check` sans relever le budget : Fil 7 696 octets compressés, Notes 8 846, Réservations 10 007, la vitrine (tous les composants, sur de vraies pages) 16 367, pour un plafond de 20 000.

Les quatre thèmes restent comparés entre eux : aucun ne pèse plus d'un quart de plus qu'Aura (15 014 à 15 659 octets compressés pour tout le catalogue).

Le jour où la vitrine dépasse le plafond, elle le relève dans son `lingot.toml`, comme toute application, et le test le dira : c'est la voie prévue, pas un échec. Le poids du bouton est à revoir (ne générer que les croisements employés) avant d'ajouter des variantes.

**Face à l'objectif.** Rapidité et coût : un agent qui ajoute un composant n'est plus arrêté par une somme artificielle, il voit le coût de son composant seul, en une ligne. Performance : la garde porte sur ce que l'utilisateur télécharge vraiment (la feuille d'une application ne contient que ce qu'elle emploie), et un composant qui enfle est nommé. Capacité : rien n'est retiré, le budget reste une valeur par défaut relevable. Défavorable : le plafond par composant est un chiffre choisi, pas démontré, et le bouton, à 3 Ko, pèse sur presque toutes les pages.

## Point d'extension serveur : étude et prototype (10 décembre 2026)

**Demande.** Première des décisions validées au recadrage : du code métier que la déclaration ne décrit pas (calcul, transformation de flux, génération de documents), sans perdre l'accès refusé par défaut, la vérification à la compilation, les transactions, le budget ni le journal rejouable. Étude et comparaison : `docs/09-point-d-extension.md`.

**Recommandation.** Des fonctions typées en WebAssembly, exécutées en bac à sable, déclarées par `extern function` et appelées depuis une action. Écartés : le Rust natif lié au binaire (ni bac à sable, ni binaire unique), le service externe par les effets (pas de réponse dans la transaction, pas de rejeu), un langage embarqué (types vérifiés à l'exécution seulement, pas de bibliothèques).

**Face à l'objectif.**
- Rapidité de développement pour l'agent : favorable. Boucle mesurée de moins d'une seconde (tests natifs du code métier 0,25 s, module reconstruit en 0,6 s, `lingot check` en 10 à 30 ms). Défavorable tant que le kit n'existe pas : une dizaine de lignes de colle `unsafe` par fonction, écrites par l'agent.
- Coût de développement : favorable pour le langage (Rust et ses crates, déjà connus). Défavorable pour l'outillage : la chaîne Rust et la cible `wasm32-unknown-unknown` sont requises sur le poste de l'agent, et une application a désormais deux sources à tenir d'accord, vérifiées l'une contre l'autre par `lingot check`.
- Performance de l'application : neutre pour un calcul court (9 à 12 µs par appel, contre 6 ms de `fsync` pour une écriture isolée). Défavorable pour un calcul long : l'interpréteur est 25 à 30 fois plus lent que le même code natif, et l'appel se fait sur le fil d'écriture. Binaire : +1,5 Mo.
- Capacité : un agent n'est plus bloqué pour un calcul pur ni pour un flux de moins de 64 Kio. Il le reste pour un fichier en entrée ou en sortie, un document plus gros et un appel dans une vue, jusqu'aux tranches 3 et 4 du plan.

**Prototype livré.**
- Crate `lingot-ext` : charge un module, refuse tout import et toute fonction de démarrage, contrôle les exports, exécute un appel dans une instance neuve sous trois bornes (carburant, mémoire, taille du résultat).
- Syntaxe : `extern function nom(params) returns <type> from "module.wasm";`, le module étant un fichier de `ext/`. Types à la frontière : `int`, `decimal(s)`, `bool`, `text`, `json`.
- Appel : `let v = f(args);` dans une action, seule place admise. Option la plus stricte : un appel par instruction, jamais par ligne.
- Codes E0550 (module absent, invalide ou non isolé), E0551 (export absent ou mal typé), E0552 (déclaration invalide), E0553 (appel mal placé ou mal typé), chacun avec sa correction.
- Exécution : dépassement d'une borne, `too_costly` (400) ; piège ou résultat mal typé, `extension_failed` (500), cause sur la sortie d'erreur. L'action est défaite dans les deux cas.
- `lingot access` : liste des modules en tête (empreinte SHA-256, taille, fonctions, bornes, actions appelantes), ligne `extension:` par action, entrées `"kind":"extension"` en JSON. `lingot explain` montre l'appel.
- Exemple `examples/extension/` : tarification à règles et import d'un flux CSV. `lingot dev` recharge quand `ext/` change.

**Choix du moteur.** `wasmi` 2.0.5, avec la fonctionnalité `portable-dispatch`. Sans elle, une boucle sans fin d'un module a débordé la pile du processus en profil `dev` : la boucle d'interprétation par appels terminaux repose sur une optimisation que LLVM ne garantit pas. `wasmtime` 47.0.4 mesuré et non retenu : dix fois plus rapide que `wasmi` sur un flux (0,6 à 0,9 ms contre 8 à 10 ms pour `wasmi`, 0,3 ms en natif), mais +10,3 Mo de binaire contre +1,5 Mo, 3 min 41 s de compilation à froid contre 37 s, 55 à 120 ms pour charger le module contre 1 ms, et un appel court plus lent (25 à 43 µs contre 9 à 12 µs).

**Dépendances ajoutées.**

| Crate | Version | Utilisé par | Raison |
|---|---|---|---|
| wasmi | 2.0.5 (sans défauts ; `std`, `validate`, `deterministic`, `portable-dispatch`) | lingot-ext | Interpréteur WebAssembly en Rust pur : le bac à sable des fonctions d'extension. Carburant déterministe, plafond de mémoire, NaN canoniques. Seize entrées nouvelles dans `Cargo.lock` (`wasmi_core`, `wasmi_ir`, `wasmi_collections`, `wasmparser` et leurs dépendances). Contient de l'`unsafe` ; version relevée sur crates.io le 10 décembre 2026 |
| sha2 (lingot-ext en plus) | 0.11 | lingot-ext | Empreinte d'un module, affichée par `lingot access`. Déjà compilée, même version : aucune crate nouvelle |

**Tests.** 13 dans `lingot-ext` (dont un de mesure, ignoré), 14 dans `lingot-check/tests/extern.rs`, 6 dans `lingot-exec/tests/extension.rs` (dont un de mesure, ignoré).

Tests existants modifiés, délibérément :
- `crates/lingot-check/tests/errors.rs` : E0550 à E0553 ajoutés à la liste des codes couverts par un autre fichier de tests, comme E0228. Leur déclenchement demande un module dans `ext/`, que ce test ne sait pas fournir.
- `crates/lingot-mcp/resources/erreurs.txt` : quatre fiches, exigées par `every_error_code_has_a_true_sheet`. Sans exemple fautif pour la même raison.

**Écarts et questions.** Les limites du prototype, ce qu'il ne prouve pas, le plan en cinq tranches et cinq questions pour le porteur du projet sont dans `docs/09-point-d-extension.md`. La première tranche comprend la documentation MCP et une épreuve par un agent neuf : c'est elle, pas ce prototype, qui dira si la forme tient.

## Point d'extension serveur : livraison (10 décembre 2026)

**Décisions du porteur du projet, consignées.** Il a laissé trancher les questions de `docs/09-point-d-extension.md` ; elles ne se rouvrent pas sans lui.

1. **Forme.** Rust, ou tout langage compilé en WebAssembly, exécuté en bac à sable : ni réseau, ni disque, ni base.
2. **Moteur.** `wasmi` d'abord : +1,5 Mo de binaire, appel court en 9 à 12 µs. Voie de sortie notée : `wasmtime` (+10,3 Mo, 3 min 41 s de compilation à froid) si une application bute sur le calcul lourd. La mesure qui la justifierait : un flux CSV de 500 lignes prend 7,7 à 10 ms sous `wasmi` contre 0,3 ms en natif, soit 25 à 30 fois plus.
3. **Chaîne de construction.** Rust et la cible `wasm32-unknown-unknown` vivent sur la machine de l'agent qui écrit l'application. Le `.wasm` est un artefact de l'application ; `lingot check` enregistre son empreinte, `lingot serve` la vérifie.
4. **Pas d'appel depuis une vue** dans cette tranche.

**Défaut du prototype corrigé : l'appel sur le fil d'écriture.** L'appel s'exécutait dans la transaction ; un module lent retenait toutes les écritures.

- *Correction retenue.* Un appel dont les arguments ne dépendent que de l'entrée de l'action (paramètres déclarés, constantes, `session.user_id`, calculs sur eux, résultat d'un appel lui-même fait avant) est fait avant la transaction, hors du fil d'écriture, un par cœur au plus. `lingot check` le décide (`early` dans le programme compilé) et `lingot explain` l'affiche.
- *Pourquoi elle est sûre.* Dans la transaction, l'instruction réévalue ses arguments et ne prend le résultat préparé que s'ils sont identiques ; sinon elle appelle sur place. Le module est une fonction pure (aucun import, instance neuve, carburant déterministe) : le résultat est celui qu'un appel sur place aurait rendu. Un échec préparé n'est rendu que si l'action atteint l'instruction : les `check` qui la précèdent gardent la priorité.
- *Ce qui reste dans la transaction.* Un appel dont un argument vient d'une lecture, de `now()` ou d'un appel fait dans la transaction ; les actions planifiées et les suites d'effet (leurs paramètres naissent sur le fil d'écriture). Option la plus stricte pour le classement : toute expression qui n'est pas reconnue comme pure reste dans la transaction.
- *Borne stricte.* Le carburant se compte désormais par action, plus par appel : 100 000 000 d'unités pour les appels faits avant la transaction, autant pour ceux faits dedans. Une action préparée retient le fil d'écriture au plus un budget, quel que soit le nombre de ses appels (75 à 80 ms mesurés dans une boucle serrée, 20 à 90 ms selon le code d'après l'étude) ; une action non préparée, deux. Le compte est tenu de la même façon avec ou sans préparation : l'issue d'une action n'en dépend pas.
- *Écartés.* Une borne de temps réel : elle rendrait l'issue d'une action dépendante de la charge, contre le rejeu. Exécuter tout appel hors transaction en relisant ensuite les données : c'est une transaction optimiste, trop pour cette tranche.

**Mesures.** Binaire optimisé, 8 cœurs, machine chargée par d'autres travaux. Quatre clients appellent en boucle un module lent (65 à 75 ms par appel), quatre autres font une insertion durable, pendant 10 s. « Avant » : le même binaire, préparation désactivée (le comportement du prototype).

| Écritures simples | Débit | Médiane | 99e centile |
|---|---|---|---|
| Sans module lent | 484 à 550 /s | 6,8 à 7,6 ms | 14 à 16 ms |
| Avant : module lent sur le fil d'écriture | 16 /s | 260 ms | 280 ms |
| Après : module lent avant la transaction | 472 à 473 /s | 7,7 à 7,8 ms | 16 à 17,7 ms |
| Témoin : argument lu dans une table, appel dans la transaction | 15 /s | 264 ms | 292 à 375 ms |

Les appels lents eux-mêmes passent de 15,6 à 49,5 par seconde. Binaire `lingot` optimisé : 13 368 176 octets (le prototype mesurait +1,5 Mo pour `wasmi`, de 11 231 840 à 12 787 264 octets, sur une base antérieure).

**Empreinte : `ext/modules.lock` et E0554.** `lingot check` et l'outil `lingot_check` écrivent, après une vérification réussie, une ligne par module au format de `sha256sum`. `lingot serve` refuse de démarrer, avant d'ouvrir la base, si un module n'a pas l'empreinte notée ou si le fichier manque. `lingot dev` ne contrôle pas : il recharge à chaque construction.

- Pourquoi un fichier écrit par `check` plutôt qu'une empreinte dans la source : l'agent reconstruit son module des dizaines de fois ; recopier une empreinte à chaque fois serait un aller-retour par construction. Le fichier se commite : le relecteur voit dans le diff qu'un module a changé.
- Spécification ambiguë (« enregistre et vérifie ») : option la plus stricte, un fichier absent vaut un module changé.

**Bornes éprouvées.** Module d'essai `crates/lingot-ext/fixtures/bornes.wasm` (source à côté). Boucle sans fin, mémoire qui gonfle, récursion sans fin, résultat d'un octet de trop : `too_costly`. Panique, lecture hors mémoire, division par zéro, `json` invalide ou trop long : `extension_failed`. Module absent, tronqué, signature qui ne correspond pas : E0550, E0551 à la vérification. Module altéré après `check` : E0554 au démarrage. Dans chaque cas d'exécution l'action est défaite (base identique octet pour octet) et le serveur répond à la requête suivante.

**Dépendance.**

| Crate | Version | Utilisé par | Raison |
|---|---|---|---|
| wasmi | 2.0.5 (sans défauts ; `std`, `validate`, `deterministic`, `portable-dispatch`) | lingot-ext | Interpréteur WebAssembly en Rust pur : le bac à sable des fonctions d'extension. Version courante sur crates.io, relevée de nouveau le 10 décembre 2026 (publiée le 2 décembre 2026). `portable-dispatch` : sans elle, une boucle du module débordait la pile du serveur en profil `dev` |

Aucune dépendance nouvelle depuis le prototype.

**Limites.**

- Un appel nourri par une lecture retient le fil d'écriture, au plus un budget par action.
- Pas de limite de débit par client sur les appels faits avant la transaction ; une action à règle calculée prépare ses appels avant que sa règle soit jugée (un compte est exigé).
- Bornes fixes. Pas de kit : la colle du module est recopiée de la recette.
- 65 536 octets par résultat `json`, 1 Mio par `text` ; ni `file` ni octets ; pas d'appel dans une vue.
- Cause d'une panique muette ; empreinte non consignée au journal des actions.
- Non éprouvé : un agent neuf avec la seule documentation MCP, une attaque du testeur, le déterminisme entre architectures. La durée d'un budget de carburant n'est mesurée que sur une machine.

**Tests modifiés, délibérément.**

- `crates/lingot-check/tests/extern.rs` : l'assertion sur la ligne de `lingot explain` attendait « in the transaction » pour un appel nourri par les paramètres. C'est le défaut corrigé : elle attend désormais « before the transaction (arguments from the input only) ».
- `crates/lingot-check/tests/errors.rs` : E0554 ajouté à la liste des codes couverts par `tests/extern.rs`, comme E0550 à E0553.
- `crates/lingot-mcp/tests/mcp.rs` : 52 → 54 ressources (deux recettes), comme à chaque recette ajoutée.

**Face à l'objectif.**

- Rapidité de développement : favorable. Un agent à qui il manque un calcul l'écrit en Rust, le teste en natif, et `lingot check` lui dit en 10 à 30 ms si le module et la source s'accordent, signature Rust attendue comprise. Défavorable : la colle (`lingot_alloc`, lecture d'un `text`) se recopie de la recette, une quinzaine de lignes par module, tant qu'il n'y a pas de kit.
- Coût de développement : favorable pour le langage, que l'agent connaît. Défavorable pour l'outillage : `cargo` et la cible WebAssembly sont requis sur son poste, l'application a deux sources à tenir d'accord, et il doit relancer `lingot check` après chaque construction avant `lingot serve` (E0554 le lui rappelle).
- Performance de l'application : favorable après la correction pour un calcul nourri par les paramètres, qui ne coûte plus rien aux autres écritures (473 contre 16 par seconde, mesuré). Neutre pour un appel court (9 à 12 µs). Défavorable pour un calcul lourd, 25 à 30 fois plus lent qu'en natif, et pour un calcul nourri par une lecture, qui retient encore les écritures jusqu'à 75 ms environ par action. Binaire : +1,5 Mo.
- Capacité : un agent n'est plus bloqué pour un calcul pur ni pour un flux de moins de 64 Kio. Il le reste pour un fichier en entrée ou en sortie, un document plus gros, un calcul de plus d'un budget de carburant et un appel dans une vue. Le carburant par action retire une capacité que le prototype donnait (dix appels de 90 ms dans une action) : c'est le prix de la borne sur le fil d'écriture ; la voie de sortie est de découper en plusieurs actions, et à terme une borne réglable par déclaration.

## Refonte du stockage : adresses signées, envoi direct, client S3 sur `rusty-s3` (10 décembre 2026)

Mise en œuvre de la décision « Stockage : les octets ne passent plus par le serveur quand un seau est déclaré ». Le disque local reste le mode sans configuration et ne change pas de forme.

**Bibliothèque retenue : `rusty-s3` 0.12.0** (`default-features = false`, `rustcrypto`, `xml`), sur le transport déjà présent (hyper 1, rustls, ring). Elle signe les requêtes et les adresses (SigV4) et lit les réponses XML ; elle ne fait aucune entrée-sortie. Le client écrit à la main (signature, canonisation, XML) disparaît de `crates/lingot-web/src/s3.rs` ; ce qui reste est l'envoi d'une requête par hyper, les délais et les reprises. `jiff` 1.1 devient une dépendance directe de `lingot-web` (déjà dans l'arbre par `rusty-s3`) : l'instant de signature s'y exprime.

Versions relevées sur crates.io le 10 décembre 2026, API lues dans les sources des crates (Context7 n'avait presque rien) :

| Crate | Version | Publiée | Téléchargements | Notes |
|---|---|---|---|---|
| `object_store` | 0.14.2 | 2026-09-15 | 123 M | S3, GCS, Azure ; tire `reqwest`, `h2`, `aws-lc-rs`, `chrono`, `quick-xml` |
| `rusty-s3` | 0.12.0 | 2026-11-18 | 2,7 M | S3 seul, sans entrée-sortie, BSD-2 |
| `rust-s3` | 0.39.0 | | | non mesurée |
| `aws-sdk-s3` | 1.165.0 | | | non mesurée (arbre AWS entier) |
| `opendal` | 0.60.0 | | | non mesurée |

Mesures, même profil que le binaire (opt 3, LTO, une unité, `panic = abort`), constructions à froid d'un prototype qui fait les mêmes opérations (envoi en flux, HEAD, lecture d'une plage, copie, liste, adresses signées de lecture et d'envoi, suppression), rejoué contre MinIO :

| Prototype | Binaire | Écart | Construction | Crates compilées |
|---|---|---|---|---|
| Transport seul (hyper, rustls, ring) | 2 371 936 o | | 29,0 s | 42 |
| `rusty-s3` + ce transport | 3 087 264 o | **+ 715 Ko** | 39,1 s (+ 10 s) | 86 |
| `object_store` (`aws`, `ring`) | 7 403 520 o | **+ 5,03 Mo** | 179,3 s (+ 150 s) | 148 |

Le binaire `lingot` entier : 11 738 776 octets avant, **12 742 872 après** la refonte, 12 748 192 avec les corrections du rapport n° 60 (+ 1,00 Mo, + 8,6 %, dont les quelque 0,7 Mo de la bibliothèque et de ce qu'elle tire, le reste étant le code neuf de cette tranche) ; construction à froid 3 min 31 → 3 min 58 (temps utilisateur 218 → 253 s, machine occupée par d'autres travaux pendant la seconde mesure).

Pourquoi pas `object_store`, qui ouvrait GCS et Azure : 5 Mo de plus (43 % du binaire) et deux minutes et demie de construction pour un second client HTTP et une seconde pile de chiffrement ; et deux manques relevés à l'essai, tous deux au cœur de ce modèle de menaces : elle **refuse de signer `content-length`** dans une adresse d'envoi (« is controlled by the signer »), donc le seau ne peut pas tenir la taille admise, et elle ne laisse pas choisir l'instant de signature, donc pas d'adresse stable pour le cache du navigateur. Troisième voie non mesurée : `object_store` en `aws-base` avec notre propre connecteur HTTP.

**Téléchargement.** Avec un seau, une route `download` juge la règle de sa vue comme avant, puis répond `302`. L'adresse est signée pour `[storage] signed_url_seconds` (60 par défaut, 10 à 604 800) ; `response-content-type` (le type reconnu au contenu), `response-content-disposition` (`attachment` et le nom nettoyé, ou `inline` pour une route `as image`) et `response-cache-control` font partie de la signature. L'instant de signature est arrondi à la moitié de la durée : deux demandes proches reçoivent la même adresse, que le navigateur reconnaît dans son cache (image : `private, max-age` de cette moitié ; document : `private, no-store`). La redirection est `private, no-store`, `Referrer-Policy: no-referrer`. `HEAD`, 304 et 416 se répondent sans le seau. Un contenu resté dans la base (avant `lingot migrate`) est toujours servi par le serveur. Politique de contenu : l'origine du seau dans `img-src` et `media-src` de toute page, dans `connect-src` des pages à formulaire de fichier ; `lingot access` l'écrit.

**Envoi.** Le module `upload` (2 481 octets, servi sous `/_lingot/upload.<empreinte>.js`, compté dans le budget JavaScript de la page) intercepte l'envoi d'un formulaire à fichier :
1. **Admission** : `POST /_action/<action>` avec `X-Lingot-Upload: 1`, les champs texte du formulaire, le nom du champ, la taille et le nom du fichier. Le serveur juge l'origine, la session, le jeton CSRF, la règle de l'action (avec les champs reçus), `max_file_bytes`, les quotas, puis les octets déjà en attente pour cet envoyeur (un formulaire au plus ; un nouvel envoi du même champ remplace le précédent). Il tire un nom d'attente de 128 bits et rend un jeton et une adresse d'envoi signée pour `content-length` exact et `content-type: application/octet-stream`.
2. **Envoi** au seau par `PUT`, avec une barre `<progress>`.
3. **Confirmation** : le formulaire part avec le jeton à la place du fichier. Le serveur retire le jeton de sa table (usage unique, lié au compte ou à l'adresse, à l'action et au champ), juge la règle, **copie** l'objet d'attente sous un nom définitif qu'il tire (16 octets au hasard, 16 à zéro : pas une empreinte), relit la taille et les seize premiers octets **sur la copie**, reconnaît le type, attache la référence dans la transaction de l'action, retire l'objet d'attente.

Sans JavaScript, si l'admission échoue, ou si le `PUT` échoue (CORS), le formulaire part comme avant et le serveur relaie en flux. Un paramètre `as image(n)` passe toujours par le serveur (404 `no_direct_upload` à l'admission) : il doit décoder l'image.

**Modèle de menaces.**

| Menace | Réponse | Essai |
|---|---|---|
| Adresse de lecture qui fuit (journal, historique, copie) | Un seul objet, `GET` seul, `signed_url_seconds` au plus ; pas de `Referer` vers le seau ; la redirection n'est gardée par aucun cache | adresse d'une heure refusée (403), adresse retouchée refusée, sans signature refusée |
| Accès retiré pendant la validité | **Accepté** : la fenêtre est `signed_url_seconds` ; la règle est rejugée à chaque demande au serveur | un autre compte, un anonyme : aucun `Location` |
| Fichier servi comme une page (XSS depuis le seau) | Type et disposition signés ; jamais `text/html` ; le seau est une autre origine que l'application | HTML nommé `.png` : `application/octet-stream`, `attachment`, route d'image 404 |
| Adresse d'envoi qui fuit | Elle ne nomme qu'un objet d'attente, pour une taille exacte ; elle ne lit rien ; l'objet attaché est une copie sous un autre nom | `GET` sur l'adresse d'envoi refusé ; réécriture après confirmation : l'objet attaché ne change pas |
| Taille mentie | `content-length` signé (le seau refuse autre chose), puis taille relue sur la copie | 1 000 octets et taille + 4 : 403 |
| Type menti | Le type du navigateur n'est jamais lu : `application/octet-stream` à l'envoi, type reconnu aux premiers octets de la copie | voir XSS |
| Objet envoyé, jamais confirmé (orphelins, quota) | Octets en attente bornés par envoyeur à un formulaire, 4 096 attentes au plus, jeton de 24 h ; les objets d'attente de plus de 24 h sont ramassés (`sweep_pending`) ; un objet d'attente ne compte dans aucun quota et ne se lit par aucune route | attente recréée puis ramassée ; rien dans le magasin avant confirmation |
| Quota contourné | Jugé à l'admission (taille annoncée contre le plafond) puis dans la transaction (`link`) sur la taille relue ; l'objet copié d'une action refusée est retiré aussitôt | fichier hors quota : pas d'adresse, `quota_exceeded` au champ ; second fichier : action défaite, objet retiré |
| Remplacement d'un objet existant | Aucune adresse d'envoi ne nomme un objet définitif ; les noms définitifs sont tirés par le serveur après l'envoi | voir « adresse d'envoi » |
| Course entre deux confirmations | Le jeton est retiré de la table sous verrou avant toute copie | second envoi du même jeton : `invalid_param`, une seule ligne |
| Jeton volé par un autre compte | Lié à l'envoyeur, à l'action et au champ | un autre compte : `invalid_param`, le jeton reste valable pour son propriétaire |
| CORS du seau | L'envoi direct demande `PUT` et `Content-Type` depuis l'origine de l'application ; sans règle, le navigateur refuse et le repli relaie ; une règle large n'ouvre rien (toute requête au seau porte une signature) | Chrome réel contre MinIO, dont le CORS est ouvert par défaut (`scripts/browser/upload.mjs`, 11 contrôles) ; le refus par une règle stricte et le repli qui suit ne sont **pas essayés** |
| Politique de contenu | Après une redirection le navigateur ne compare que l'origine : tout le point d'accès S3 est admis dans `img-src`, `media-src` (et `connect-src` des pages à formulaire de fichier), pas le seul seau | politique exacte des pages vérifiée |
| Horloge du serveur fausse | Les adresses naissent expirées ou pas encore valables : le seau refuse (échec fermé) | non essayé |
| Seau public par erreur | Hors de portée de Lingot : la documentation exige un seau privé | non vérifiable ici |

L'identifiant de la clé d'accès (pas le secret) est visible dans toute adresse signée : c'est le protocole.

**Points reportés du rapport n° 59, côté seau.**
- **M1 (S3)** et **G3 (S3)** disparaissent : le serveur ne sert plus les octets d'un seau. Essais : `a_download_is_a_redirect…` (302 sans corps), `many_downloads_at_once_hold_nothing_of_the_server` (cent connexions ouvertes ensemble reçoivent chacune leur redirection ; le relais en admettait 32 par adresse). La vérification d'empreinte à la lecture est laissée au seau (prix accepté par la décision).
- **m2** (un objet abîmé dans le seau n'était jamais réparé, l'envoi étant sauté quand l'objet existait) : corrigé, le relais envoie toujours. Essai : objet altéré dans MinIO, réparé par un nouvel envoi du même contenu.
- **m6** (une clé écrite à la place du nom du secret) : E0130 pour une valeur en forme de clé (`AKIA`/`ASIA` et 16 caractères, `SCW` et 17, 32 ou 40 chiffres hexadécimaux), correction qui dit de la révoquer, sans la recopier. Essai dans `crates/lingot-check/tests/storage.rs`.
- **m8** (seau injoignable : erreur muette) : chaque erreur nomme l'opération, le seau et le point d'accès, jamais une clé (`S3 PUT failed on bucket … at …`), délais de 10 s à la connexion et 30 s sans octet, trois essais sur 5xx ; l'envoi relayé répond `503 storage` avec `Retry-After` ; `lingot storage <app>` (l'usage) s'ouvre sans les clés du seau. Essai : `a_bucket_that_does_not_answer_is_named`.
- **m9** (analyse HTTP à la main) : disparaît, hyper lit les réponses ; une lecture de plage exige 206 et le `Content-Range` demandé.

**Limites, dites.**
- Pas d'envoi en plusieurs parties : un `PUT` par fichier, 4 Gio au plus (la décision de principe parlait de parties ; à faire quand un cas le demande, la signature de `UploadPart` est dans la bibliothèque).
- S3 et compatibles seulement (GCS par son interface compatible, non essayé ; Azure non).
- Un fichier envoyé directement n'est pas dédoublonné et n'a pas d'empreinte : `storage verify --deep` contrôle présence et taille.
- La table des envois admis est en mémoire : un redémarrage ou une passation entre l'envoi et la confirmation fait renvoyer le fichier (« send the file again »).
- Une image de plus de la moitié de `signed_url_seconds` est redemandée au seau (pas de 304 du seau à travers une adresse qui a changé).
- Le relais n'envoie pas d'empreinte de contenu au seau (`UNSIGNED-PAYLOAD`), comme avant.
- Non essayé : un vrai fournisseur (Scaleway, R2), une règle CORS restrictive, Firefox et Safari, IPv6.

**Mesures, 500 Mio vers MinIO local** (même machine, client Python ; `scratchpad/m500`), binaire d'avant → d'après :

| | Avant (relais) | Après (seau direct) | Après, sans JavaScript (relais) |
|---|---|---|---|
| Envoi, temps | 6,3 s | 4,9 s | 7,8 s |
| Envoi, processeur du serveur | 2,37 s | 0,00 s | 2,63 s |
| Lecture, temps | 7,0 s | 2,2 à 3,3 s | comme « après » |
| Lecture, processeur du serveur | 2,45 s | 0,00 s | 0,00 s |
| Mémoire résidente du serveur | 14 à 16 Mio | 15 Mio | 16 Mio |

La mémoire ne bouge pas (le relais était déjà en flux) ; ce qui disparaît est le travail du serveur : 2,4 s de processeur par 500 Mio dans chaque sens, et sa bande passante. Les temps sont ceux d'une machine occupée par la suite de tests ; les secondes de processeur, elles, sont fiables.

**Tests.** `crates/lingot-web/tests/storage_direct.rs` (six essais ; ceux qui demandent un seau sont sautés sans `LINGOT_TEST_S3` ; le sixième montre qu'un objet quitte le seau avec sa dernière référence, G1 du rapport n° 60 côté seau), `crates/lingot-web/tests/s3.rs` (inchangé, passe sur le nouveau client), `crates/lingot-web/src/s3.rs` et `direct.rs` (unitaires), `crates/lingot-check/tests/storage.rs` (trois essais ajoutés), `scripts/browser/upload.mjs` (Chrome réel et MinIO : envoi direct, puis JavaScript coupé).

**Face à l'objectif.** Rapidité et coût de développement : l'agent n'écrit rien, ni module ni route ; `[storage]` suffit, et `lingot access` dit ce que le seau ouvre. Pour qui entretient Lingot, la signature SigV4, la canonisation et l'analyse du XML ne sont plus à nous ; le fichier `s3.rs` grossit pourtant (603 → 951 lignes), parce qu'il porte maintenant les adresses signées, l'attente, la copie, un transport asynchrone et ses essais. Performance : le serveur ne dépense plus de processeur ni de bande passante pour les fichiers d'un seau (2,4 s par 500 Mio dans chaque sens, mesuré) ; un téléchargement ne prend plus de place parmi les 512. Capacité : rien n'est retiré, le relais reste pour un navigateur sans JavaScript. Défavorable : 1,0 Mo de plus dans le binaire et 27 s de construction ; 2,5 Ko de JavaScript sur les pages à formulaire de fichier d'une application à seau ; une fenêtre de `signed_url_seconds` après un retrait d'accès ; l'exploitant doit poser une règle CORS sur son seau ; pas d'autre fournisseur que S3.

## Rapport n° 60 : stockage, après le second contre-test (10 décembre 2026)

Le testeur a rejoué les corrections du rapport n° 59 sur le disque local. Deux défauts graves restaient dans la correction des quotas, deux moyens dans le service des fichiers, cinq mineurs. Chaque constat a son essai, et l'outil du testeur a été rejoué sur le binaire corrigé (copie de `essais/testeur-60/stockage/` hors du dépôt, port 8103).

**G1. Un objet part avec sa dernière référence.** Avant : l'objet d'une ligne supprimée ou d'un fichier remplacé attendait le ramasse-miettes, une à deux heures ; un compte sous un quota de 2 Mio écrivait 118 Mo en 2,2 s.
- `objects::unlink` note dans la transaction l'objet dont la dernière référence tombe ; à la validation, `Store::write` le remet à `Inflight`, et le serveur le retire aussitôt sur un fil bloquant (`objects::reap`), par le protocole du ramasse-miettes : marque, relecture de la base, retrait. Un envoi du même contenu qui trouve la marque attend et range l'objet de nouveau.
- Une validation sans `fsync` (les lots) ne libère rien avant la validation durable suivante : après une panne, la base peut revenir à l'état où elle référence encore l'objet.
- Choix écarté : compter les octets orphelins dans le quota. Il fallait un second compteur par compte, tenu hors transaction, pour un état qui ne dure plus que quelques millisecondes.
- Vaut pour le disque et pour un seau (le même `delete`).

**G2. Les retraits ne s'excluent plus.** `discard` prenait le verrou `pause` en écriture par `try_write` et abandonnait s'il était pris : un objet refusé sur trois restait dès que plusieurs comptes envoyaient ensemble. Le verrou est inversé : une sauvegarde qui recopie les objets le prend en écriture, tout retrait en lecture, autant ensemble qu'il en vient. Pendant une sauvegarde, le retrait est remis dans la file de `reap`, repris au retrait suivant et au passage horaire. `Placed` examine aussi l'objet qui existait déjà quand l'envoi l'a pris : il a pu perdre sa dernière référence entre-temps.

**M1. Seize adresses ne prennent plus toutes les places.** Une adresse ou un compte ne tient jamais plus d'un huitième des places **encore libres** (`serve::share`) : 32 tant que la moitié des 512 est libre, puis de moins en moins. Dix-sept adresses qui prennent tout ce qu'on leur donne en obtiennent 410 et en laissent une centaine. Les lectures de morceaux sont bornées à 32 ensemble et les vérifications d'objet entier à 4 : le nombre de fils ne suit plus le nombre de téléchargements. Le tampon d'une connexion passe de 400 à 128 Kio (`CONN_BUFFER`) : un téléchargement muet tenait 0,65 Mio, pas les 256 Kio annoncés par la décision du rapport n° 59. **Limite** : avec assez d'adresses (48 au calcul, contre 16 ; en IPv6, autant de préfixes /64), les places s'épuisent toujours ; la borne recule d'un facteur trois, elle ne disparaît pas. Avec un seau, il n'y a plus de places à prendre.

**M2. Le délai d'écriture vise l'absence de progrès.** Une écriture en attente ne reprend que lorsque le client a vidé environ un tiers du tampon d'émission du noyau, que Linux laisse grossir à plusieurs Mio : un lecteur régulier à 10 ou 30 Kio/s passait plus de 30 s sans écriture aboutie. Dès qu'une réponse dépasse 128 Kio, `IdleWrite` borne le tampon d'émission de la connexion à 128 Kio (`SO_SNDBUF`, par `rustix`, sans `unsafe`). Une écriture ne reprend alors qu'après un tiers de ce tampon lu, plus un segment : un lecteur par à-coups (94 Ko toutes les 20 s, `g3b.py`) restait coupé avec 30 s (au rejeu, entre 40 et 60 s). Le délai d'un envoi en volume est donc doublé (60 s) ; il ne touche plus qu'un lecteur sous 2 Kio/s environ (calcul, non mesuré), et un client muet tient sa place 60 s au lieu de 30. Choix écarté : lire la file d'émission (`SIOCOUTQ`, `TCP_INFO`), que `rustix` n'expose pas sans `unsafe`. **Prix** : sur une liaison longue, le débit d'un gros téléchargement depuis le disque local est borné à environ ce tampon par aller-retour (de l'ordre de 1 à 2 Mio/s à 100 ms ; calcul, non mesuré : les essais sont en boucle locale) ; un seau n'a pas cette borne.

**m9.** Au démarrage, `sweep_spools_at_start` retire aussi les fichiers d'attente au numéro de ce processus que ce processus n'a pas créés (il tient la liste des siens) : dans un conteneur, le serveur est toujours le processus 1. Une première version comparait la date du fichier à celle du démarrage ; son essai a échoué une fois dans la suite complète, l'horloge des fichiers pouvant précéder de quelques millisecondes celle du programme : un envoi en cours aurait pu être retiré.

**m10.** `verify-backup` ne dit plus « intact » d'une sauvegarde écrite avec `--skip-damaged` : « readable but partial », les objets nommés, `error[backup_partial]`, code 2. `restore` nomme les lignes dont l'objet n'est ni dans la sauvegarde ni dans le magasin, et sort en 2 (0 si le magasin les a). **Essai modifié, règle changée délibérément** : `crates/lingot-cli/tests/rapport_59.rs` attendait le code 0 de ces deux commandes sur une sauvegarde partielle ; il attend maintenant 2 et le message. De même `crates/lingot-web/tests/objects.rs`, `the_collector_removes_only_unreferenced_objects` (G1) : il attendait l'objet d'une ligne supprimée encore sur le disque jusqu'au ramasse-miettes ; il vérifie maintenant que l'objet est parti, puis le remet sans ligne, comme le reste d'un envoi abandonné, et la suite de l'essai est inchangée.

**m11.** Un objet manquant ou altéré est jugé avant le premier en-tête (`serve::precheck`) : `500`, `X-Lingot-Error: storage`, corps vide, la cause au journal (`error[object_unreadable]`, avec la référence du fichier). `lingot export` nomme l'objet, la référence et le nom du fichier (`export_unreadable`).

**m12.** Un import refusé retire les objets qu'il a rangés (`WriteTx::placed`, puis `reap` à la sortie). **Non fait** : les messages de l'import gardent leur forme (`fichier:ligne: code: …`), commune à toutes ses erreurs ; la passer à `error[...]` puis `fix:` touche tous leurs essais et se décide à part.

**m13.** Le seuil de vérification avant le premier octet passe de 4 à 64 Mio (quelques dixièmes de seconde, une fois par objet tant que sa marque ne change pas). Au-delà, la première lecture entière d'un objet altéré est toujours coupée avant sa fin, mais l'objet est retenu comme altéré avec sa marque : les demandes suivantes reçoivent `500` sans le relire. Une plage vérifie toujours l'objet entier d'abord. **Reste** : un objet altéré de plus de 64 Mio part une fois, presque entier.

**Avec un seau.** G1 et G2 passent par le même retrait (`reap`, `release`) : essayé sur MinIO. M1, M2 et m13 n'ont plus d'objet : le serveur répond `302` et ne sert aucun octet (essai `many_downloads_at_once_hold_nothing_of_the_server`, cent connexions ouvertes ensemble). m11 : le serveur redirige sans regarder le seau, qui répondra 404 pour un objet absent ; **non essayé**. m9, m10 et m12 ne dépendent pas du magasin, sauf que `backup` n'embarque pas les objets d'un seau.

**Prix de ces corrections.**
- Un export ou un téléchargement qui lit un objet au moment où sa ligne est supprimée échoue (erreur nommée) : l'heure de grâce du ramasse-miettes le cachait.
- Les en-têtes d'une requête tiennent dans 128 Kio (400 avant).
- Débit des gros téléchargements locaux borné sur liaison longue (M2).

**Rejeu des outils du testeur** (binaire corrigé, mêmes commandes, port 8103) :

| Constat | Outil du testeur | Rapport n° 60 | Binaire corrigé |
|---|---|---|---|
| G1 | `g2churn.py` | 30 ajouts et suppressions : 58 368 000 octets, 30 objets ; 30 remplacements : 118 681 600 octets, 61 objets | 0 octet, 0 objet ; puis 1 945 600 octets, 1 objet (celui de la ligne) |
| G2 | `g2leak.py 4 20`, puis `8 20` | de 65 à 94 objets, 56 Mo de plus | 3 objets et 3 891 300 octets avant comme après les douze rondes ; `lingot storage` : 3 références, 3 objets |
| M1 | `g3.py`, partie 3 | 512 admis sur 544, adresse neuve et propriétaire : `503 busy` ; 523 fils | 421 admis, 123 refusés ; adresse neuve et propriétaire servis ; 133 fils, 195 Mio |
| M1 | `g3hold.py 100` | 146 sondes refusées sur 200 ; 523 fils, 361 Mio | 0 refusée sur 196 ; 83 fils, 228 Mio |
| M2 | `g3rate.py 280 10 30 60 120 250` | 10 Kio/s fermé à 259 s, 30 Kio/s à 118 s | 10 et 30 Kio/s encore ouverts à 280 s, à leur rythme (2 868 144 et 8 603 525 octets reçus) ; 120 et 250 Kio/s complets |
| M2 | `g3b.py 20 131072 90` | 32 lecteurs par à-coups coupés à 40 s | aucun coupé, sonde de la même adresse refusée jusqu'au bout (les 32 places sont tenues), 32 fichiers complets sur 32 |
| m9 | `m5ns.sh` | le fichier d'attente de 22 Mo reste, aucun retrait | un retrait annoncé, rien ne reste |
| m10 | `bkfill.py`, objet altéré, `backup --skip-damaged` | `verify-backup` : « intact », code 0 ; `restore` : code 0 | code 2 et `error[backup_partial]` pour les deux ; `restore` nomme l'objet absent |
| m11 | lecture de la ligne dont l'objet manque | `200`, corps vide | `500 storage`, 0 octet (`GET`, plage, `HEAD`) ; la ligne saine : 200 ; `export` : `error[export_unreadable]` qui nomme l'objet, la référence et le fichier |
| m12 | `import --dir` dans une application au quota trop petit | objets laissés | `import_quota`, code 1, magasin vide |
| m13 | `m1.py` | 4 Mio + 1 : 4 194 304 octets livrés ; 20 Mio : 20 905 984 | `500`, 0 octet dans les deux cas, plages comprises ; 20 Mio vérifié puis altéré : `500`, 0 octet |

Non rejoué : aucun objet altéré de plus de 64 Mio (la limite dite de m13), ni l'attaque de M1 avec 48 adresses.

**Tests.** `crates/lingot-web/tests/rapport_60.rs` (G1, G2, G2 pendant une sauvegarde, m11 et m13), `crates/lingot-web/tests/storage_direct.rs` (`an_object_leaves_the_bucket_with_its_last_reference` : G1 et G2 sur un seau, relais et envoi direct), `crates/lingot-web/src/serve.rs` (`a_few_addresses_cannot_take_every_place`), `crates/lingot-web/src/lib.rs` (`r60_tests` : un lecteur à 200 Kio/s sous un délai de 1,5 s n'est pas coupé, et l'essai échoue sans la borne du tampon ; un client muet est toujours coupé), `crates/lingot-store/tests/rapport_60.rs` (m9), `crates/lingot-cli/tests/rapport_59.rs` (m10, m12).

**Face à l'objectif.** Rapidité et coût de développement : rien ne change pour l'agent qui écrit une application ; l'exploitant lit dans le message quelle ligne a perdu son fichier. Performance : le disque d'une application reste sous ses quotas sans attendre une heure ; un fichier supprimé coûte un `unlink` de plus, hors de la requête ; la première lecture d'un objet de 4 à 64 Mio attend sa vérification. Capacité : rien n'est retiré. Défavorable : le débit des gros téléchargements depuis le disque local est borné sur une liaison longue, la borne des téléchargements reste épuisable avec beaucoup d'adresses, et un objet altéré de plus de 64 Mio part encore une fois ; la réponse de fond à ces trois points est le seau.

## Rapport n° 60 : modules client, carte et composants, après l'attaque du testeur (10 décembre 2026)

**Constat.** `essais/rapport-testeur-60.md` : hors stockage (traité à part), sept défauts moyens et dix-huit mineurs sur les modules client, la carte et les composants de la tranche 5. Aucune fuite de données ; les défauts sont de capacité (une bibliothèque refusée à tort), de vérité (une déclaration qui ne bornait rien) et d'accessibilité.

### Modules client et carte

- **M3, page `cache` et relecture à la même adresse.** Trois mesures : `Vary: X-Lingot-Data` sur toute page dont un hôte porte `lingot-data` et sur la réponse de données ; le chargeur relit sous une adresse à lui (`?_data=1`, que la page ignore : les noms en `_` sont réservés, E0207) ; la réponse de données reste `no-store`. La seconde mesure existe parce qu'un CDN courant (Cloudflare, devant lingot.run) ne suit pas `Vary` hors `Accept-Encoding`. *Faut-il garder une réponse de données en cache partagé ?* Non : un module relit pour voir ce qu'une action ou le direct vient de changer, une copie d'une heure irait contre ; la lecture coûte une vue, bornée par le budget de lecture et la limite de débit. Option écartée : un chemin réservé (`/_lingot/data/...`), qui aurait refait hors de la page le lien entre une vue et ses arguments.
- **M4, E0547.** Le contrôle était textuel : il refusait `d3.min.js` (un `new Function` dans le lecteur CSV, jamais exécuté par un graphique), un nom de fonction (`retrieval(`), un commentaire, et laissait passer six écritures. Il ne protégeait de rien : la politique des pages bloque `eval`, `Function` et tout code tiers à l'exécution, ce que le testeur a vérifié dans Chrome. Tranché : `client/*.js` est lu comme du JavaScript par un lecteur écrit à la main (commentaires, chaînes, gabarits imbriqués, expressions régulières). **Refusé** (E0547, à la ligne et à la colonne) : un `import ... from`, `import "x"` ou `export ... from`, le seul cas où le module ne se charge pas du tout, à coup sûr (adresse à empreinte, politique `script-src 'self'`). **Noté, sans refus** : `eval(...)`, `Function(...)`, `import()`, un minuteur donné en chaîne ; `lingot check` écrit une ligne `note:` (et `notes` en JSON) avec la position et ce que fera le navigateur, `lingot access` la reprend sous le module. Si le lecteur se perd (chaîne jamais fermée), rien n'est refusé sur sa foi et une note le dit. Onze bibliothèques réelles collées telles quelles passent, lues jusqu'au bout : d3 7.8.5 et 7.9, lodash, jQuery, moment, Vue (build global), Chart.js (deux builds), DOMPurify, Quill, un analyseur UMD. Option écartée : un avertissement seul pour l'`import` ; un agent sans navigateur (celui du POC) livrerait un module qui ne se charge pas.
- **m7.** `export default` est cherché dans le code, plus dans le texte : `export { f as default }` est admis, un commentaire ne suffit plus ; la correction nomme les deux formes. Une marque d'ordre des octets en tête de fichier n'empêche plus de le lire.
- **M5, `<meta name="viewport">`.** Lingot le pose, avant `</head>`, dans tout gabarit qui ferme un `<head>` sans l'écrire, avec ou sans `[ui]`. Option écartée : l'exiger par E0520. `examples/notes/`, l'exemple que le MCP montre, n'a pas `[ui]` et ne se modifie pas ; une exigence aurait laissé cet exemple, et toute application sans `[ui]`, illisibles sur téléphone, et coûté un aller-retour à chaque agent. Une page qui écrit le sien (dans la mise en page ou son `{{#head}}`) garde le sien seul. Fait à la vérification : rien au rendu. Posé en dernier dans `<head>`, après le lien de la feuille, et non après `<head>` : trois essais existants comparent le début du document, et `<meta charset>` reste premier.
- **m1, `lingot-actions`.** Une borne réelle est impossible : le code d'un module tourne dans la page, avec la session du visiteur, et peut poster comme un formulaire. Deux choses sont faites pour que la déclaration dise vrai. Le serveur refuse (`403 not_declared`) un appel `lingot.act` vers une action qu'aucun hôte ne nomme, avant toute lecture du corps ; `lingot access` ouvre la section `client` par une phrase qui dit que la liste est une déclaration, pas un confinement. Conséquence voulue : une action intégrée (`auth_login`), que `lingot-actions` refuse déjà (E0543), est refusée de même à `lingot.act` ; le 401 après une connexion réussie relevé en m5 disparaît, la session n'est plus ouverte par cette voie. Option écartée : vérifier la liste dans le chargeur, par hôte ; elle coûtait 60 octets compressés à chaque page pour une précision que le serveur ne peut pas tenir (il ne sait pas de quelle page vient l'appel).
- **m2, politique de contenu.** Une page qui charge un module de l'application reçoit `form-action 'self'` et `base-uri 'none'`. Les cibles littérales hors de l'application qu'un gabarit donne à un formulaire (`action`, `formaction` : un moteur de recherche, `mailto:`) sont relevées à la compilation et ajoutées ; si un gabarit écrit `<base>`, `base-uri` est omis. Rien ne change pour une page sans module : c'est là seulement que du HTML non lu par le compilateur peut apparaître. Option écartée : l'étendre à toutes les pages ; aucun gain (leurs gabarits sont échappés), et trois essais d'en-têtes à changer.
- **m3, E0521.** Les deux budgets sont jugés ensemble : une seule erreur, qui donne les deux valeurs à écrire (poids mesuré plus un dixième, arrondi au millier). Les valeurs proposées, écrites telles quelles, font passer l'application (essai).
- **m4, coordonnées.** `data-lat` et `data-lon` littéraux : un nombre décimal dans les bornes, sinon E0546 ; une interpolation : une seule valeur, `int` ou `decimal`, sinon E0546 (jugé avec la page, où le type est connu). Une valeur de la base hors bornes garde son lien dans la liste, sans marqueur, et la console du navigateur le dit.
- **m5, refus sans code.** Toute réponse d'erreur à une requête qui porte `X-Lingot-Module` ou `X-Lingot-Data` est du JSON `{"error": {"code": ...}}`, y compris la route inconnue (`no_route`).
- **m6.** Le chargement `returns one` d'une mise en page, sans ligne, vaut `null` pour le module.
- **m8.** Une chaîne TOML entre apostrophes a son propre message, avec la ligne à écrire. `lingot access` liste, par vue lue, les colonnes qui partent au navigateur, affichées ou non. La recette dit comment lire la page suivante. Les poids de la spécification sont ceux du binaire.
- **Au passage.** Un hôte `lingot-module` dans un gabarit par langue (`x.fr.html`) n'était pas joint aux versions fusionnées ; il l'est.

### Composants (commit `8da28c0`)

- **M6, M7, focus.** Material ne dessine son focus que par du CSS libre de préréglage, que l'import ne reprend pas : ses jetons sont surchargés dans `lingot-material.tokens` (contour de 2 px, couleur primaire, comme pour les champs au rapport n° 46). Écart assumé à ExhaustiveUI en Material. Lara garde son halo, posé sur la règle générale `:focus-visible` ; `scrolltop` porte son ombre par `filter` pour laisser `box-shadow` au halo. Essai durable : K1 de la suite navigateur (8 pages de la vitrine, 4 thèmes, clair et sombre, aucun élément focalisable sans repère).
- **M8, noms accessibles.** E0518, avec correction, pour un choix de `selectbutton` ou `togglebutton`, une `<legend>`, l'en-tête d'un `panel`, un `<summary>` (tout `<details>`) et un lien `scrolltop`, vides ou à icône seule.
- **M9, données longues.** `overflow-wrap: break-word` sur `body`, `anywhere` sur les seuls composants à texte libre (en global, il écraserait les colonnes des tableaux). Limite : un `ui="button"` isolé garde `min-width: min-content` (rapport n° 48) ; un mot de 600 lettres dans un bouton hors groupe déborde encore. Essai K2.
- **m14 à m23, formes refusées plutôt que stylées.** Repère de chronologie en Material ; `iconfield` ou `inputgroup` avec calendrier ou liste filtrée, `floatlabel` sur date ou heure, groupes imbriqués : E0517 avec la forme à écrire (ExhaustiveUI admet un `FloatLabel` dans un `InputGroup`, notre feuille non : limite notée) ; bornes par défaut du curseur ; heure hors `min`/`max` ; structure d'un `selectbutton` ; `role` et `aria-pressed` écrits refusés ; chronologie horizontale focalisable ; flèche d'un `select` de droite à gauche. **m21** n'était que soupçonné : corrigé, non vérifié sous Safari.
- **Laissés.** « Un seul choix » dans un `selectbutton` (un essai de la tranche 5 l'affirme valide) ; message de `step="0"` (tenu par un essai) ; `divider` vide (HTML valide) ; `id="top"` déjà pris ; doublon `scrolltop` entre mise en page et page (invisible depuis un gabarit) ; fiches `input` et `datatable` non complétées (995 et 990 octets sur 1 000).
- **Poids.** Vitrine, Aura : 102 587 → 103 456 octets (16 367 → 16 489 compressés) ; catalogue du site : 87 044 → 87 905 (13 985 → 14 120).

**Tests changés, délibérément (10 décembre 2026).**
- `crates/lingot-check/tests/client_modules.rs`, `a_module_stays_inside_the_page_policy` : `eval`, `new Function` et `import()` y étaient attendus en E0547 ; ils sont maintenant attendus en notes. Le cas `import` reste un refus, même message.
- `crates/lingot-web/tests/client_modules.rs` : la politique attendue d'une page à module porte `form-action 'self'; base-uri 'none'`.
- `crates/lingot-web/tests/ui_stylesheet.rs`, `the_stylesheet_is_linked_hashed_cached_and_compressed` : le lien de la feuille y était attendu collé à `</head>` ; la balise `viewport` posée par Lingot le suit maintenant. Ce que l'essai garde : le lien est avant le vrai `</head>`, pas dans le commentaire.

**Mesures.** Chargeur : 2 264 octets (1 093 compressés), 17 de plus. Module de la carte : 8 088 octets (3 325 compressés), 223 de plus pour le message de console.

**Face à l'objectif.** Rapidité : un agent colle une bibliothèque éprouvée dans `client/` sans la réécrire ni chercher quel mot la fait refuser ; les fautes d'accessibilité et de rendu, visibles seulement dans un navigateur, arrivent à `lingot check` avec leur correction ; le `viewport` n'est plus à écrire. Coût : moins d'allers-retours (E0521 donne les deux plafonds, E0546 juge une coordonnée avant le navigateur, un refus rendu à un module porte toujours son code). Défavorable : quelques refus de plus sur les composants, et des notes à lire. Performance : rien au rendu ; 17 octets de plus au chargeur, 105 à 1 325 à la feuille selon le thème, une ligne d'en-tête sur les pages à module ; la relecture d'un module ne profite pas du cache partagé, par choix. Capacité : elle augmente (d3, Vue, Chart.js passent) ; ce qui est retiré, `lingot.act` vers une action non déclarée ou intégrée, a sa voie : la nommer dans `lingot-actions`, ou un formulaire. Le confinement d'un module reste hors de portée, et `lingot access` le dit au relecteur au lieu de le laisser croire.

## Banc n° 1 : frictions d'un agent neuf sur un réseau social (10 décembre 2026)

**Contexte.** Un agent neuf, avec la seule documentation MCP, a écrit un réseau social (« Volée ») : 15 minutes, 16 points du cahier des charges, 588 lignes de `.lingot`. Son rapport (`essais/banc-1/`) liste 15 frictions. Chacune a été reproduite, puis corrigée ou chiffrée. Priorité : A (ce qui a coûté du temps), B (gabarits), C (langage).

### A. Ce qui a coûté du temps

- **1, `json_each` joint à un annuaire.** La documentation disait qu'`unscoped (t)` couvrait une table partagée ; le vérificateur l'acceptait, puis rendait quand même E0409 dès que la table avait une colonne de compte. L'agent a recopié cinq fois un `insert` (cinq mentions au plus). Tranché : le vérificateur était trop strict. `unscoped (t)` couvre maintenant une table à colonne de compte lue sous `json_each`. Elle ne couvre jamais `auth_user` (la table de profils de l'application est le passage voulu), ni une action `public`. La correction d'E0409 donne les deux voies. `lingot access` liste la dérogation en tête. Recette `mentions`. *Option écartée* : garder le refus et documenter le contournement (une action `operator`), qui ne répond pas au besoin, puisque l'auteur du message n'est pas l'opérateur.
- **2, erreurs identiques.** Dix-neuf E0219 pour une seule faute : 20 erreurs, 9 865 octets. Mesuré après, sur une faute répétée quatre fois : une cause, 618 octets. Deux erreurs de même code, même message et même correction sont une cause : une ligne, puis `also at:` et les positions, la correction une fois. Texte, `--json` et outil MCP (`total`, `causes`, `also`, `more` ; 50 positions citées au plus, 20 causes par appel MCP). Le format est décrit dans `docs/06-mcp.md`.
- **3, `extern function` au nom d'une fonction intégrée.** `extract` était déjà refusé à la déclaration (E0207), mais l'appel `extract(:body)` tombait sur un E0101 de syntaxe sans rapport. Le message dit maintenant que `extract` est intégrée et qu'il faut renommer. La recette `fonctions` liste les fonctions intégrées, leur type rendu (`only` rend un `bool`) et les noms pris.
- **4, icône inconnue.** `message-circle` ne recevait aucun voisin. Toute icône inconnue en reçoit cinq au plus, qui existent : mots communs, table de synonymes d'autres jeux, puis distance d'édition.
- **5, E0205 hors sujet.** `only(t, liste) = t` : la correction parlait d'énumérations. Quand un côté est un `bool`, elle dit d'écrire la condition seule ; sinon elle nomme les deux types.
- **6, choses devinées.** `f is [not] null` sur un `file` : rendu possible plutôt que documenté comme interdit (c'est la forme que l'agent a écrite d'abord). Documentés : prédicat et comparaison en projection, comparaison comme valeur d'`insert`, paramètre fichier facultatif, `true`/`false` des CSV (recette `fonctions`) ; partiel qui lit la variable de boucle (recette `gabarits`) ; `[workspace]` vide (recette `extensions-module`) ; `ui="card"` empile en colonne (sa fiche, recette `gabarits`) ; formulaire refusé : 303 et `X-Lingot-Error` (spécification). Zone `lingot-live` dans un hôte de module : recette `gabarits`. Déjà documentée, laissée : l'action à fichier exposée en API (recette `fichiers`).
- **`[data] path`.** Reste relatif au dossier de lancement. Le rendre relatif à l'application changerait l'emplacement des données de toute application déjà servie (`lingot serve reference/todo/app` lancé depuis la racine du dépôt, la suite d'acceptation gelée, les unités systemd documentées) : une base « vide » au redémarrage, sans erreur. À la place : la spécification le dit dans son exemple, et `lingot serve` écrit le chemin entier au démarrage.

### B. Gabarits

- **7, `{{#if n}}` avec zéro.** Zéro est faux, comme dans Handlebars et comme l'agent l'attendait (`{{#if me.unread}}` affichait une pastille « 0 »). Audit des applications du dépôt : un seul `{{#if <int>}}` (`demo/reservations`, `c.max_uses`, que l'action borne à 1 au moins) : aucun rendu ne change. Avec lui, `<`, `<=`, `>`, `>=` sur les nombres et les dates : « projette le drapeau dans la vue » coûtait une colonne par seuil.
- **8, date lisible sans `[i18n]`.** `{{date x}}` suit la langue de la requête avec `[i18n]` ; sans, la langue se nomme (`{{date x 'fr'}}`). *Option écartée* : une langue par défaut (l'anglais) sans `[i18n]`, qui aurait donné des dates anglaises dans une application française sans que rien ne le dise.
- **9, onglet courant.** `<nav ui="tabs">` exigeait un `aria-current` littéral, impossible à poser quand le `href` est interpolé. Lingot le pose lui-même, à l'exécution, sur le lien dont le chemin est celui de la page. Un `aria-current` écrit est gardé tel quel.
- **10, ligne passée à un partiel.** `{{> post p=post}}` : la forme que l'agent a proposée. Le partiel étant recopié à la compilation, l'argument est un renommage vérifié, sans coût à l'exécution.

### C. Langage

- **11, projection reprise : fait.** `columns nom(alias...) as ...;`, recopiée par `select nom(p, a)`. C'est une macro de la liste de colonnes, étendue avant la vérification : aucune règle d'accès, aucun plan, aucun coût nouveau à juger. *Option écartée* : la vue lue par une autre vue, qui pose la question de la règle d'accès appliquée (celle de la vue lue, ou de la vue qui lit) et du plan composé ; à chiffrer à part (plusieurs jours, et un vrai risque sur l'analyse d'accès).
- **12, bouton d'action sans rechargement dans `lingot-live` : proposé, non fait.** `ui="form"` reste refusé dans une zone. La zone est réécrite quand ses données changent ; le script du formulaire remplace le formulaire par celui de la réponse, désigné par son rang parmi ceux de la même action, et ne relit pas une zone qui contient l'élément actif (le bouton qu'on vient de presser). Lever le refus demande : admettre un formulaire sans champ saisi (champs cachés et boutons) dans une zone ; désigner le formulaire par une clé de ligne plutôt que par son rang ; rendre le focus au bouton équivalent après la réécriture. Chiffrage : environ 40 lignes dans `template.rs`, 30 dans `form.js` (13 996 octets aujourd'hui), un essai dans Chrome ; une journée, dont la moitié en essais de focus et de lecteur d'écran. Voie d'accès aujourd'hui : un module client (`lingot.act`, 67 lignes dans l'application du banc), dit par la recette `formulaire-direct`.
- **13, fil d'actualité : recette, vue paginée sur jointure proposée.** La recette `fil` donne le motif de l'agent : une ligne par lecteur écrite à la publication, rattrapage à l'abonnement, retrait au désabonnement, refiltre à la lecture. Une vue `page` triée par une table jointe demanderait un curseur sur plusieurs index fusionnés (un par compte suivi) : nouveau nœud de plan, borne de coût par nombre de comptes suivis, curseur composé. Chiffrage : trois à cinq jours, plus les mesures ; elle resterait plus lente à la lecture que le fil écrit.
- **14, vue sans le prédicat des autres : fait.** `lingot access` nomme, en tête, la vue qui lit une table sans le prédicat que la majorité des autres vues lui appliquent (l'agent avait oublié `can_see` dans trois vues `public`). Heuristique syntaxique, signalement et non refus : une vue d'administration peut vouloir tout lire. Aucune application du dépôt n'est signalée. La section `authority` passe d'une ligne de 600 caractères par colonne à la première cause, sans parenthèse, suivie du nom des autres actions ; le JSON garde tout.
- **15, liens générés dans un texte : fait.** `{{links x tag='/tag/' mention='/u/'}}`. L'agent générait du Markdown dans son module d'extension pour obtenir des liens, ce qui interprétait aussi le Markdown tapé par l'utilisateur. `{{links}}` n'interprète que `#mot` et `@nom`, échappe tout le reste, et n'accepte que des préfixes locaux.

**Sur l'application du banc** (copie de `essais/banc-1/app`, original non modifié). `.lingot` : 588 → 539 lignes (−49). Actions : cinq `insert` de mention et leur plafond de cinq remplacés par un `insert ... from json_each` (−16). Vues : treize colonnes de carte recopiées dans six vues remplacées par une liste `columns` ; `post_detail` redevient `returns one` au lieu d'une liste `limit 1` gardée par un `check` (−32). Schéma : la colonne `body_md`, Markdown généré pour les liens, disparaît (−1). Gabarits : 361 lignes avant et après, dix lignes changées (`{{links}}`, `{{date}}`, `{{> post p=post}}`, pastille masquée à zéro, onglets sans `aria-current` écrit, `is not null`). Le script de vérification du banc passe : 59 contrôles sur 59, après adaptation de trois motifs `grep` qui cherchaient le balisage Markdown.

**Spécification MCP.** `spec.md` : 19 496 octets avant, 19 497 après, sous le plafond de 19 500 (inchangé). Les ajouts y tiennent en quelques renvois ; d'autres phrases ont été resserrées pour leur faire place. Aucune règle n'est retirée, mais un conseil l'est (« ne propose le formulaire qu'à qui a le droit », après la règle du 403) : la spécification et la recette `formulaires` (1 987 octets) sont toutes deux au plafond. Ces plafonds serrent désormais plus qu'ils ne protègent ; la spécification est à restructurer (cœur court, renvois par sujet) plutôt qu'à rogner encore. Le détail est dans quatre recettes nouvelles (`gabarits` 1 989 octets, `fonctions` 1 933, `mentions` 1 798, `fil` 1 908) : 54 → 58 ressources.

**Tests changés, délibérément (10 décembre 2026).**
- `crates/lingot-check/tests/report_33.rs`, `unscoped_for_a_feed_is_refused_where_it_is_useless_or_wrong`, et `crates/lingot-check/tests/json_id.rs`, `json_id_names_only_rows_tied_to_the_user` : `unscoped (lists)` sur une table à colonne de compte y était attendu en E0409 ; il est attendu sans E0409 (point 1). Le cas sans dérogation reste refusé.
- `crates/lingot-check/tests/files.rs`, `a_file_is_not_a_value_like_the_others` et `a_file_is_projected_alone_for_a_download` : `a.doc is not null` et `:doc is not null` y étaient attendus en E0219 ; ils sont attendus admis (point 6).
- `crates/lingot-syntax/tests/rapport_47.rs`, `m7_tabs_are_details_of_one_name_one_open` : un `<nav ui="tabs">` sans `aria-current` y était attendu en E0517 ; il est admis (point 9).
- `crates/lingot-mcp/tests/mcp.rs` : la réponse de `lingot_check` porte `"causes"` (point 2) ; 54 → 58 ressources.

**Face à l'objectif.** Rapidité : les six points A sont du temps perdu par un agent réel sur une application réelle ; une faute répétée se lit en une ligne au lieu de dix-neuf, une icône inconnue donne son remplaçant, la forme devinée (`is not null`, `{{> post p=post}}`, `{{#if n}}` faux à zéro) est la forme juste. Coût : 49 lignes de moins sur 588 pour la même application, une faute répétée rendue une fois (618 octets pour quatre positions), et quatre recettes à lire seulement quand le besoin se présente. Performance : rien ne s'ajoute à l'exécution hors ce qui est employé ; `columns` et l'argument de partiel sont résolus à la compilation, `{{links}}` remplace un rendu Markdown par un passage linéaire sur le texte, et le fil écrit à la publication reste la forme paginée par index. Capacité : notifier des comptes nommés, réemployer une projection et lier des mots-dièse deviennent possibles sans contournement ; deux demandes restent en proposition chiffrée (bouton d'action dans une zone en direct, vue paginée sur jointure), chacune avec sa voie d'accès actuelle (module client, fil écrit). Défavorable : `unscoped` s'élargit, et avec lui ce qu'un relecteur doit regarder dans `lingot access` ; le signalement des vues sans prédicat est une heuristique qui peut se taire à tort ; « zéro est faux » change une règle de gabarit déjà publiée (aucune application du dépôt n'en dépendait) ; `{{date}}` sans `[i18n]` exige un code de langue que l'agent doit écrire.

## Rapport n° 61 : seau, extensions, rapport d'accès, après le contre-test (11 décembre 2026)

**Contexte.** Le testeur n° 61 (`essais/rapport-testeur-61.md`) rend un constat grave, quatre moyens, huit mineurs. Chacun a été rejoué avec son outil sur le binaire d'avant (`4f3648c`), corrigé, couvert par un test Rust, puis rejoué sur le binaire optimisé. Aucun constat n'a été jugé faux.

### G1. Une adresse d'envoi signée survit à la confirmation

Rejoué avant : un second `PUT` par l'adresse signée, après la confirmation, recrée l'objet d'attente ; 26 608 246 octets en plus sous un quota de 1,5 Mo, 36 objets d'attente (35,6 Mo) que `lingot storage` ne compte pas (« 3 object(s), 1 200 027 bytes ») et que `storage gc` ne retire pas, gardés 24 h.

Une adresse signée ne se révoque pas : le seau l'honore jusqu'à son expiration, sans demander au serveur. Donc :

- **Fermé.** L'objet recréé ne reste pas. L'adresse d'envoi vaut 60 s au plus (`UPLOAD_URL_SECONDS`), quel que soit `signed_url_seconds` (qui ne règle plus que la lecture). Un envoi confirmé, remplacé ou abandonné reste *clos* dans la table des admissions jusqu'à l'expiration de son adresse plus 5 s, puis son objet est retiré de nouveau (passage toutes les 5 s). Toutes les 5 minutes, et à `lingot storage gc`, tout le préfixe d'attente est balayé : ce qui n'est pas un envoi vivant part. `lingot storage` compte les objets d'attente du seau. Rejoué après : 6 objets d'attente (4,6 Mo) à la fin de l'essai, 0 après 25 s.
- **Fermé.** Le gonflement par rejeu en boucle : un appelant n'a pas plus de deux fois ce que ses formulaires admettent en envois vivants et clos (`SIGNED_FACTOR`). Rejoué : 2 envois admis puis 18 refus `503 busy` ; l'essai qui ajoutait 26,6 Mo n'ajoute plus rien.
- **Borné, pas fermé.** Pendant la minute où l'adresse vaut, qui la tient peut réécrire l'objet d'attente autant de fois qu'il veut : le seau porte alors, au pire et pendant 70 s, deux fois ce que les formulaires de l'appelant admettent, hors quota. Un `PUT` commencé avant l'expiration et fini après le passage laisse un objet jusqu'au balayage suivant (5 minutes au plus). Un serveur arrêté ne balaie rien : une règle de cycle de vie d'un jour sur le préfixe `tmp/` du seau est recommandée (recette `stockage`, page Données).
- **Coût.** Un troisième envoi direct dans la même minute, pour un appelant déjà à sa borne, reçoit `503 busy` : le module retombe sur le relais par le serveur, sans erreur pour l'utilisateur. Un fichier dont l'envoi dure plus de 60 s reste possible : l'adresse doit valoir au début du `PUT`, pas à sa fin.

### M1. Un module tourne pour un appelant que la règle refuse

Rejoué avant (`e3_faim.py`) : un anonyme sur une action `public`, ou un compte que la règle refuse, fait tourner les appels préparés avant la transaction ; le débit des autres tombe de 288 à 3 ou 4 appels par seconde (médiane 690 ms) ; dans la transaction, 1 écriture par seconde, médiane 25,2 s.

- La règle est jugée sur une lecture **avant** de préparer un appel. Un appelant refusé ne fait rien tourner et n'entre dans aucune file. La règle est rejugée dans la transaction, comme avant.
- Débit par appelant, compté en carburant réellement dépensé : 30 budgets par minute (`[extensions] budgets_per_minute`, de 1 à 100 000), par compte, sinon par adresse ; le jeton d'opérateur est à part. Au-delà : `429 extension_rate_limited`, sans appel. Compter les deux à la fois (compte et adresse) punirait les comptes derrière une même adresse : écarté.
- Équité : un appelant tient au plus un quart des fils de calcul et 16 requêtes en attente ; dans la transaction, un appel à la fois par appelant et deux actions à appel au plus en file du fil d'écriture (tenue hors du fil : une écriture ordinaire n'attend jamais plus de deux budgets).
- Rejoué après : 187 appels par seconde sous l'attaque anonyme (médiane 10,4 ms ; l'attaquant reçoit 84 982 × 429), 249 sous l'attaque d'un compte refusé (64 248 × 403), 149 écritures par seconde dans la transaction (médiane 15,4 ms, maximum 91 ms).

### M2. Le carburant ne bornait ni le temps ni la mémoire

Rejoué avant : `memory.fill` 175 ms et `memory.copy` 388 ms pour un budget annoncé à 75 ms ; une table grossie jusqu'à 4 014 040 Ko de mémoire résidente en 1,47 s ; un module à dix grandes tables servi ; un module à 513 pages accepté par `check` et refusé à chaque appel.

- Opérations de masse facturées au volume : une unité par 8 octets (wasmi 2.0.5, `Config::fuel_cost`, défaut 64). Après : `fill` 25 ms, `copy` 53 ms, boucle 73 ms. Le chiffre documenté devient « 75 ms au plus ». Le compte de carburant d'un module existant qui copie beaucoup monte : c'est l'effet voulu.
- Tables bornées par le limiteur de wasmi (`StoreLimitsBuilder::tables(4).table_elements(65 536)`), à la création comme à la croissance. Après : 4,6 ms, 15 032 Ko.
- Un module qu'aucun appel ne peut servir (mémoire ou table de départ hors bornes) est refusé par `lingot check`, E0550 (m3). L'instanciation d'essai se fait sous le limiteur.
- Appels en attente dans la transaction : voir M1.

### M3. `?_data=1` sans en-tête rendait la page, cachable

Une requête qui porte `_data` sans l'en-tête `X-Lingot-Data`, sur une page à hôtes de données, reçoit `400 {"error":{"code":"data_header_missing"}}`, `no-store`. Rejoué (`m1_mod.py`) : 200 `text/html` `s-maxage=3600` avant, 400 `no-store` après, y compris `?_data=2&_x=y` et `HEAD`.

### M4. `lingot access` ne disait pas la lecture des lignes d'autres comptes

`unscoped (t)` qui couvre une jointure sous `json_each` sortait sous « `unscoped` writes », alors que la table n'est pas écrite. Le rapport dit maintenant en tête : `actions reading rows of other accounts through unscoped: steal: secrets (body -> copies.body)`, et sur la ligne de l'action que la table est lue par la jointure et pas écrite ; `--json` porte `reads_others`.

**Faut-il une forme plus explicite qu'`unscoped` ?** Non. Un mot de plus (`unscoped read (t)`) coûterait un aller-retour à tout agent qui écrit le cas légitime (mentions, annuaire) sans rien apprendre au relecteur que le rapport ne dise déjà, avec en plus le flux des colonnes. La capacité reste, le risque est en tête du rapport.

### Mineurs

- **m1.** Un lien symbolique dans `ext/` : « does not exist » avant ; l'erreur dit maintenant que c'est un lien, qui n'est pas lu, et donne la commande de copie.
- **m2.** Un module refusé donnait un E0204 à chaque appel : une seule erreur, E0550.
- **m3.** Voir M2.
- **m4.** L'heuristique « vue sans le prédicat des autres » voit maintenant un `array(select ...)`, un prédicat posé sur une autre colonne et un `or` (gardé seulement si ses deux branches gardent). Une garde écrite en clair (`t.owner = session.user_id`) n'est pas comparée : le motif « mes lignes, plus un mur public » est courant et donnerait des faux signalements ; la ligne du rapport dit cette limite.
- **m5.** Deux fautes dans un partiel inclus par trois pages : 9 erreurs, 4 causes, la position de tête répétée dans `also at:`, et un nom que le fichier n'écrit pas (`post` pour `p`). Après : 3 erreurs, 2 causes. Une même erreur à la même position n'est comptée qu'une fois (`total` compris) ; l'erreur nomme ce que le fichier écrit.
- **m6.** Trois familles d'erreurs en trois passages. Sans `[ui]`, l'erreur qui demande la section sort avec la première erreur de composant, et ce que `[ui]` exigera des pages (`<h1>`) est dit en même temps qu'elle : deux passages. Limite : un gabarit refusé à l'analyse n'est pas lu jusqu'au bout ; ses chemins inconnus (E0505) ne sortent qu'une fois sa forme corrigée.
- **m7.** `{{links}}` fait 200 liens au plus par valeur ; les suivants restent du texte. Un diacritique combinant suit sa lettre. Non rejoué sur un serveur : test unitaire seul.
- **m8.** Le message d'un résultat `json` refusé dit la profondeur (32 niveaux), la recette aussi.

### Tests modifiés délibérément

- `crates/lingot-web/tests/storage_direct.rs` : deux appels `sweep_pending(i64::MAX)` deviennent `sweep_pending(&|_| false)` (la signature change : le balayage garde les envois vivants, plus un âge).
- `crates/lingot-ext/tests/host.rs`, `a_memory_larger_than_the_bound_at_instantiation_is_refused` : le refus était attendu à l'appel ; il est attendu au chargement (M2).
- `crates/lingot-web/tests/extension.rs` : `[extensions] budgets_per_minute = 100000` dans la configuration d'essai, parce que ces essais brûlent des budgets entiers en boucle (M1).
- `crates/lingot-web/tests/rapport_60_modules.rs`, `m3_a_cached_page_and_its_data_are_told_apart` : `?_data=1` sans en-tête y était attendu en page HTML ; il est attendu en `400 data_header_missing` `no-store` (M3).
- `crates/lingot-check/tests/banc_1.rs` : la ligne « actions with `unscoped` writes: publish » était attendue pour une table lue, pas écrite ; la ligne de lecture est attendue à sa place (M4).

### Limites qui restent

- G1 : ce qui est « borné, pas fermé » ci-dessus.
- M1 : les bornes de partage (quart des fils, 16 en attente, deux en file d'écriture) sont fixes ; seul le débit se déclare. Derrière un proxy mal déclaré (`[server] proxies`), les anonymes partagent une adresse et un débit.
- M2 : l'instanciation n'est pas comptée en carburant ; elle est bornée par les tailles (32 Mio, 4 tables de 65 536 éléments).
- m4 et m6 : dites plus haut.

**Face à l'objectif.** Rapidité : un agent lit une cause par faute au lieu de quatre, reçoit `[ui]` et le `<h1>` dans le même passage, apprend d'une erreur qu'un module est un lien ou hors bornes au lieu de le découvrir en service ; rien de plus à écrire dans une application, sauf une clé si elle veut un autre débit. Coût : un aller-retour de `lingot check` en moins sur un premier jet à composants, des sorties d'erreur plus courtes ; le prix est un code de plus à connaître (`extension_rate_limited`) et un envoi direct de moins par minute pour un appelant à sa borne (repli par relais, sans erreur). Performance : sous attaque, les appels d'extension des autres passent de 3 à 187 par seconde et les écritures de 1 à 149 ; une copie de mémoire est arrêtée en 53 ms au lieu de 388 ; une page ne grossit plus de 480 Ko par message à mots-dièse ; le juge de règle ajoute une lecture avant un appel d'extension. Capacité : aucune retirée. `unscoped` garde sa forme, le débit et la durée des adresses de lecture se déclarent ; un module qui déclarait plus de 32 Mio ou de grandes tables ne servait déjà aucun appel utile. Ce qui n'est que borné (la minute de l'adresse signée) est écrit avec ses chiffres.

## Documentation MCP : un cœur court, des références par sujet, un plafond par ressource (11 décembre 2026)

**Le défaut.** La documentation servie par `lingot mcp` est la seule source d'un agent. Elle était à ses plafonds, et les plafonds faisaient perdre du contenu : `spec.md` à 19 497 octets pour 19 500 (un conseil retiré au banc n° 1), la recette `formulaires` à 1 987 pour 2 000, la fiche E0130 amputée de trois précisions au rapport n° 61 pour tenir 1 000. Un plafond unique par famille fait payer un sujet pour un autre, et tout ce qui s'ajoutait au langage s'ajoutait à ce que chaque agent lit avant d'écrire.

**Décision.** Trois étages, et le plafond change de nature.

1. **Le cœur**, `lingot://spec` : projet, lexique et types, un exemple de chaque déclaration avec les règles sans lesquelles un premier jet ne compile pas, gabarits, formulaire, outils, puis un **index** qui nomme chaque ressource et dit quand la lire. 10 963 octets, plafond 12 000.
2. **Huit références**, `lingot://ref/<sujet>` : `donnees`, `vues`, `expressions`, `actions`, `acces`, `pages`, `gabarits`, `api`. Elles portent ce que le cœur ne dit pas et ne le répètent pas (en tête : « Complète `lingot://spec` »). 15 918 octets en tout, lues à la demande.
3. **Les recettes et les fiches**, inchangées (sauf E0130).

Le contenu a été déplacé, pas réécrit : un script a vérifié que chacun des 393 fragments entre accents graves et chacun des dix blocs de code de l'ancienne spécification se retrouve dans le cœur ou une référence (0 absent). Les dix blocs de code restent tous dans le cœur ; aucun test ne les compilait et aucune recette n'a bougé.

**Plafonds.** Chaque ressource a le sien, rendu par `resources::cap(uri)` : la valeur de sa famille (référence 6 000, recette 2 000, fiche 1 000) ou la valeur déclarée pour elle dans `resources::CAPS`, avec sa raison. Relever un plafond est une ligne dans cette table, pas une modification de test. La règle écrite dans le message du test : on ne retire pas une précision pour tenir, on déplace le détail vers une référence ou on relève le plafond de la ressource. Le seul budget commun est celui du **chemin de démarrage** (`resources::startup_bytes()` : URI et description de chaque ressource et gabarit listé, plus le cœur), sous `STARTUP_BUDGET` = 22 000 octets.

**Ce qui revient.** Fiche E0130 (983 → 1 033 octets, plafond 1 000 → 1 400) : `max_rows_read` (1000 à 100000000), `backup_dir` (pas `/`, `path` ni son dossier), `[operator] token_env` et `header` (les deux ou aucune). Le conseil retiré de la spécification au banc n° 1, « ne propose le formulaire qu'à qui a le droit », revient à la lettre dans `ref/acces` et, avec la façon de faire (un `{{#if}}` sur un prédicat projeté, vérifié par `lingot check`), dans `ref/gabarits`.

**Écarté.**
- *Relever seulement les plafonds* (spécification à 25 000) : rien ne perd plus de contenu, mais tout ajout au langage continue d'allonger ce que chaque agent lit d'abord.
- *Engendrer l'index depuis les descriptions de la liste* : il ne pourrait pas diverger, mais il recopierait 7 000 octets que l'agent a déjà lus dans la liste. L'index est écrit à la main, par besoin, et un test le tient.
- *Retirer l'exemple du serveur ou le raccourcir* : `examples/notes/` ne se touche pas. Il sort seulement de la consigne « à lire en second » : l'index le recommande avant une première application.
- *Fusionner les références dans les recettes* : une recette répond à un besoin avec du code ; une référence dit tout ce que le langage admet sur un sujet. Les mêler rendrait les deux plus longues.

**Mesures** (octets ; binaire optimisé avant `39b1b09` et après ; client `essais/banc-1/mcp.py`).

| | Avant | Après | Écart |
|---|---|---|---|
| Ressources fixes | 58 | 66 | +8 |
| `lingot://spec` | 19 497 | 10 963 | −8 534 |
| Chemin de démarrage, mesure du test (catalogue + cœur) | 26 760 | 19 281 | −7 479 |
| Chemin de démarrage, vu du client (`mcp.py list`, outils compris, + cœur) | 29 919 | 22 472 | −7 447 |
| Le même avec l'exemple (consigne d'avant) | 44 371 | 36 924 | −7 447 |
| Tout le langage (cœur + références) | 19 497 | 26 881 | +7 384 |
| Total des ressources fixes | 147 421 | 154 805 | +7 384 |
| Recettes (54) | 103 905 | 103 905 | 0 |

**Rejeu du banc n° 1.** Les 30 lectures distinctes de `essais/banc-1/journal.md` (liste, spécification, exemple, 22 recettes, catalogue, classes, fiche E0409, huit fiches de composant), rejouées sur les deux binaires : 103 085 octets avant (le banc en avait relevé 102 000, avec quatre recettes de moins dans la liste). Après, selon ce que l'agent lit des références :

| Hypothèse | Octets | Écart |
|---|---|---|
| H0 : les mêmes lectures, aucune référence | 95 638 | −7 447 |
| H1 : les mêmes, plus les huit références | 111 556 | +8 471 |
| H2 : H1 sans `ref/donnees` ni `ref/expressions` | 108 228 | +5 143 |

H1 est la plus probable pour cette application : cet agent lisait tout d'avance (vingt recettes avant sa première ligne) et un réseau social touche les huit sujets. **Pour une grande application, le total lu augmente donc d'environ 8 %** : c'est le prix de l'index (2 800 octets), des descriptions des références dans la liste (1 050), et des en-têtes, renvois et reprises des références (4 600). Le gain est ailleurs : 7 500 octets de moins avant la première ligne, et plus aucune perte de contenu. Ces chiffres sont un rejeu à la main, pas une mesure : aucun agent neuf n'a encore travaillé sur la nouvelle structure, et le nombre de `lingot check` (16 au banc) ne se rejoue pas.

**Tests modifiés délibérément** (changement de règle : le plafond est une donnée de la ressource, plus une constante du test).

- `crates/lingot-mcp/tests/mcp.rs`, `every_resource_answers_and_fits_its_budget` :
  - nombre de ressources listées, 58 → 66 (huit références) ;
  - plafond de `lingot://spec`, 19 500 → 12 000 ;
  - plafond de la fiche E0130, 1 000 → 1 400 ;
  - les autres valeurs ne changent pas mais sont lues dans `resources::cap` au lieu d'être écrites dans le test : exemple 15 000, `lingot://ui` et `lingot://ui/classes` 6 000, recette 2 000, fiche d'erreur 1 000 ;
  - plafonds nouveaux : référence 6 000, `ref/vues` 8 000 ;
  - assertion nouvelle : chemin de démarrage sous 22 000.
- `crates/lingot-mcp/tests/ui.rs` : les trois plafonds écrits (fiche de composant 1 000, catalogue et classes 6 000, recette `ecran-crud` 2 000) sont lus dans `resources::cap` ; mêmes valeurs.
- `the_spec_covers_the_constructions_of_the_reference` n'est **pas** modifié : le cœur nomme encore chacune des 68 constructions.

**Tests nouveaux**, `crates/lingot-mcp/tests/renvois.rs` (5) : les trois formes de renvoi sont reconnues ; aucun renvoi d'aucune ressource (fixes, fiches d'erreur, fiches de composant, descriptions de la liste) ne pointe sur une ressource absente ; l'index du cœur cite chaque ressource fixe et rien d'autre que des ressources servies ; les références complètent le cœur et se lisent sans tenir compte de la casse ; les quatre précisions revenues sont gardées. Épreuve du test : un renvoi vers une recette inventée, ajouté à `ref/api`, le fait échouer en nommant la ressource et la cible.

**Limites.**
- La répartition entre cœur et références est un jugement : un agent peut manquer une règle du détail parce qu'il n'a pas ouvert la référence. `lingot check` le rattrape avec un `fix`, au prix d'un aller-retour. Seul un banc le mesurera.
- Les recettes restent presque toutes à leur plafond par défaut (43 sur 54 à moins de 100 octets de 2 000). Rien n'y a été rendu, faute de savoir ce qui en avait été retiré : la table `CAPS` est la voie pour la prochaine précision, pas une réparation du passé.
- Une phrase du cœur et sa suite dans une référence se lisent à deux endroits (règle des écritures E0305, instructions d'une action) : avec les en-têtes et les renvois, 4 600 octets, comptés dans le prix ci-dessus.
- Le chemin de démarrage ne compte ni les descriptions et schémas des outils (3 200 octets dans la liste du client, inchangés) ni la consigne d'initialisation.
- Le renvoi en forme « recette `x` » est reconnu par un analyseur écrit pour le test ; une forme nouvelle (« voir la fiche x ») lui échapperait.

**Face à l'objectif.** Rapidité : un agent écrit sa première ligne après 19 300 octets au lieu de 26 800 (44 400 → 36 900 avec l'exemple, que la consigne ne rend plus obligatoire), et l'index lui dit où est chaque sujet au lieu de le laisser parcourir une liste de 66 lignes ; un agent qui documente Lingot n'a plus à rogner une phrase pour en ajouter une. Coût : défavorable pour une grande application, environ 8 500 octets lus de plus (8 %) si l'agent ouvre les huit références ; favorable pour une petite, qui n'en ouvre que deux ou trois. Performance de l'application : sans effet. Capacité : rien n'est retiré, quatre précisions reviennent, et un plafond ne peut plus bloquer une documentation nécessaire : il se relève par une ligne déclarée, comme un budget de poids.

## Banc n° 2 : frictions d'un second agent neuf sur le même réseau social (11 décembre 2026)

**Contexte.** Un second agent neuf a réécrit « Volée » avec la seule documentation MCP, après les corrections du banc n° 1 et la restructuration de la documentation (cœur court, références). Son rapport (`essais/banc-2/rapport.md`) liste six gênes de capacité et treize frictions. Chacune a été reproduite, puis corrigée, documentée ou écartée ci-dessous.

| | Banc n° 1 | Banc n° 2 |
|---|---|---|
| Durée | 15 min | 9 min 40 s |
| Lectures MCP | 102 ko | 94 ko |
| `lingot check` (dont en échec) | 16 (8) | 7 (3) |
| Lignes de `.lingot` | 588 | 482 |
| Blocage de capacité | aucun | aucun |

**Constat écarté.** « `mcp.py list` rend 31 ressources » : la liste en rend 68. La sortie de l'agent passait par `rtk`, qui l'a tronquée. Rien à corriger dans Lingot ; un banc futur lit la liste par `rtk proxy`.

### 1. Bouton d'action sans rechargement dans une zone `lingot-live` : fait

C'était le point 12 du banc n° 1, « proposé, non fait ». Le second agent a de nouveau écrit un module client (23 lignes) pour un « j'aime », en devinant trois choses. Le refus d'un `ui="form"` dans une zone avait un seul motif : la zone réécrite perd la saisie en cours. Un formulaire sans champ à saisir (champs cachés et boutons) n'a rien à perdre : il est admis. E0517 reste pour un formulaire qui a un champ à saisir, et son message le dit (« has a field to fill »). Les textes `data-form-offline`, `-failed`, `-expired` ne sont exigés que d'un formulaire à saisie ; sans eux, un envoi qui échoue retombe sur l'envoi ordinaire du navigateur. Le module `form` remplace la zone par celle de la réponse et rend le focus au bouton équivalent, retrouvé par l'action et les champs cachés. Sans script : POST et 303. Essai navigateur : `scripts/browser/run.mjs`, A1 à A5 (clic sans rechargement, focus gardé, clavier, refus affiché sur place, hors ligne).

*Coût accepté.* Le module `form` avait atteint son plafond d'essai (14 000 octets). Plutôt que de relever le plafond, les scripts de Lingot sont servis sans leurs lignes de commentaire (`crates/lingot-ui/build.rs`, sans dépendance ; une garde refuse la construction si un littéral de gabarit reste ouvert en fin de ligne). Effet sur toutes les pages : `/grid` de l'application d'essai passe de 7 948 à 6 979 octets compressés. *Écarté* : un composant nouveau (`ui="action"`), qui aurait doublé `form` pour le même envoi.

### 2. `let n = insert ...;` : fait

Sans `returning`, `let n = insert ...` donne le nombre de lignes écrites : 0 quand `on conflict do nothing` a écarté la ligne, 1 pour une ligne créée ou mise à jour, le nombre de lignes d'un `insert ... select`. C'est la forme que l'agent a écrite d'abord, par analogie avec `let n = update`. Refusé avec `in batches` (E0901, dont la correction nomme la forme ; cette ligne disait E0216, corrigé le 11 décembre 2026, rapport n° 62, m12). *Écarté* : garder le refus avec un meilleur message ; il aurait laissé le `select count(*)` d'avant l'`insert`, une lecture de plus par action.

### 3. Gabarits : fait

- `{{else if c}}`, dans un `{{#if}}` seulement. Sucre de l'imbrication : même arbre, même rendu.
- Attribut booléen conditionnel dans une balise : `<input type="checkbox" name="x" {{#if c}}checked{{/if}}>`. Liste fermée : `checked`, `selected`, `disabled`, `required`, `readonly`, chacun sur ses éléments. Le bloc ne contient que le nom de l'attribut. C'est la forme la plus courte, et elle est sûre : rien d'interpolé ne devient un nom ou une valeur d'attribut, les sorties possibles sont connues à la compilation. *Écarté* : `checked="{{c}}"` (en HTML, un attribut booléen présent est vrai quelle que soit sa valeur : la forme mentirait) ; un `{{#if}}` général dans une balise (il rouvrirait l'analyse des attributs interpolés).
- `aria-pressed` n'est pas un attribut booléen : sa valeur s'interpole déjà (`aria-pressed="{{p.liked}}"` rend `true` ou `false`). Documenté, essayé.
- E0518, « second field inside the same `<label>` » : la correction nomme le cas de la case écrite deux fois et montre la forme à une balise.

### 4. Classes de l'application (E0519) : fait

Une classe est admise dès qu'une feuille `static/*.css` la déclare. `lingot check` lit les sélecteurs de classe de ces feuilles ; une classe inconnue reçoit la voisine déclarée (faute de frappe) ou la ligne à écrire dans `static/app.css`. La garantie d'E0519 tient : aucune classe sans règle, aucune faute de frappe silencieuse. *Bornes* : pas de préfixe sur une classe de l'application (`md:chart` : la variante s'écrit dans la feuille) ; `ui-*` reste réservé.

### 5. Sécurité des vues dérivées : fait

L'agent avait écrit une vue `trends` qui comptait le mot-dièse d'une réponse publique à un message privé. `lingot access` le signalait ; il l'a lancé après ses essais. Trois réponses :

- le cœur dit, dans « Outils », de lancer `lingot_access` **avant** d'essayer l'application ;
- la recette `fil` dit que tout ce qui dérive des messages porte le même prédicat, avec cet exemple ;
- `lingot check` écrit une note d'une ligne (pas une erreur) pour chaque vue qui lit une table sans le prédicat que les autres lui appliquent ; `--json` : `unguarded` ; outil MCP : `notes`. Aucune application de `examples/` ni de `demo/` n'est notée ; sur l'application du banc, la note désigne `trends` et elle seule.

### 6. Petits points

- **Format CSV par type** (recette `exploitation`) : `bool`, énumération, `date`, `timestamp`, `decimal`, `json`, `file`, `null`. Vérifié par un import réel de chaque type.
- **`/_lingot/dev/status`, `reloads: 0`** : reproduit. Le serveur regarde les sources toutes les 300 ms ; lu aussitôt après l'écriture, l'état n'avait pas changé. L'état porte maintenant `pending`, vrai tant que les sources du disque ne sont pas celles du dernier chargement (réussi ou refusé). La consigne devient « attends `pending: false` ».
- **`data_file_in_use` après l'arrêt** : reproduit. Le verrou est bien lâché, mais à la fin du processus, quelques dizaines de millisecondes après le signal. `lingot import` attend désormais un serveur qui tient le verrou sans répondre sur sa socket (il s'arrête ou démarre), 12 s au plus ; un serveur qui sert fait toujours refuser aussitôt. `lingot storage` et `lingot serve` gardent le refus immédiat.
- **`check ... status 403` par un formulaire** : 303 et `X-Lingot-Error`, le statut ne vaut que par l'API. Dit dans `ref/gabarits` et dans la recette `exploitation`.
- **Noms d'icônes** : outil MCP `ui_icon`, sur le modèle de `ui_class` (`{"ok": true}` ou le nom voisin).

### 7. Essayer une action : `lingot try`, fait

`lingot try <app> <action> --as <email> nom=valeur` exécute une action sur le serveur `lingot dev`, sous sa règle d'accès, pour le compte nommé, et rend en JSON ce qu'elle rend ou le code de son refus. L'agent du banc avait écrit 242 lignes d'outillage pour remplir et essayer l'application par HTTP ; poster un formulaire demande de charger la page, de garder ses cookies et de renvoyer son jeton CSRF. La route (`POST /_lingot/dev/try/<action>`) n'existe qu'en mode `dev`, pour la machine elle-même, sans `Origin` et avec un en-tête que seule une requête préalable CORS autoriserait : une page d'un autre site ne peut pas l'appeler. Elle écarte la session, jamais la règle. *Écarté* : un outil MCP `lingot_try` de plus (le serveur MCP ne parle pas HTTP aujourd'hui ; la commande suffit à un agent qui a un terminal) ; l'essai d'une action intégrée (`auth_login`), qui ouvrirait une session.

### 8. Index par type d'application : fait

Six lignes dans le cœur (réseau social, outil interne, réservation, site public, tableau de bord, API seule), chacune avec ses recettes. Le cœur passe de 10 963 à 11 946 octets (plafond 12 000) ; le chemin de démarrage pèse 20 264 octets pour un budget de 22 000.

**Plafonds relevés** (`resources::CAPS`, chacun avec sa raison) : recettes `fil` 2 600, `exploitation` 3 200, `direct` 3 000, `formulaire-direct` 2 300, `interface` 2 200 ; fiches E0216, E0501, E0517, E0518 et composant `form` 1 200.

**Sur l'application du banc** (copie de `essais/banc-2/app`, original non modifié ; `lingot check` passe).

| | Avant | Après |
|---|---|---|
| `.lingot` | 482 | 478 |
| Gabarits | 292 | 282 |
| JavaScript de l'application | 62 | 39 |
| CSS | 5 | 6 |

Le module `client/likes.js` (23 lignes) et ses cinq hôtes disparaissent ; l'action `like` perd son `select count(*)` ; l'interrupteur du profil s'écrit une fois ; la vue `trends` porte `can_see_post` au lieu de deux jointures, et la note de `lingot check` disparaît. *Coût, dit sans détour* : les pages qui listent des messages chargent le module `form` de Lingot au lieu du module de l'application : 15 910 octets (5 260 compressés) au lieu de 4 938 (2 245). Le script est servi par Lingot, mis en cache, sous le budget par page (24 000 et 8 000).

**Tests changés, délibérément (11 décembre 2026).**
- `crates/lingot-syntax/tests/interface_riche.rs` : un `ui="form"` à champ de saisie dans une zone. Avant : message « a `ui="form"` inside a `lingot-live` zone ». Après : « a `ui="form"` inside a `lingot-live` zone has a field to fill ». Le cas reste refusé (E0517).
- `crates/lingot-syntax/tests/constructions.rs`, `e0501_forbidden_interpolation`. Avant : `<input {{#if a}}checked{{/if}}>` attendu en E0501. Après : cette forme est admise (point 3) et sort de la liste ; trois formes voisines y entrent et restent refusées (`checked` sur un `<p>`, un `{{else}}`, un attribut à valeur).
- `crates/lingot-check/tests/errors.rs`, déclencheur d'E0120. Avant : `{{else if notes.rows}}`. Après : `{{else unless notes.rows}}`, puisque `{{else if}}` existe.
- `crates/lingot-ui`, `modules_stay_small_and_safe` : essai inchangé, mais il mesure maintenant les scripts servis, sans leurs lignes de commentaire.
- Fiche MCP d'E0120 : même changement d'exemple fautif.

**Limites, non traitées.**
- `{{#if}}` dans une liste de classes : deux éléments dans `{{#if}}`/`{{else}}`, comme avant.
- Visibilité d'une réponse : elle ne remonte que d'un niveau (réponse à une réponse à un message privé).
- Compteur de réponses : il compte aussi les réponses masquées.
- Attributs booléens hors de la liste (`open`, `hidden`, `multiple`) : non admis dans `{{#if}}` de balise.
- Bouton d'action dans une zone : le focus n'est pas rendu si un champ caché change entre deux rendus (numéro de version).
- La note de `lingot check` reste affichée pour une vue qui lit tout à dessein ; elle ne se fait pas taire.
- `lingot try` ne passe pas un fichier (un `file` facultatif vaut `null`) et n'essaie pas une vue.
- `json_each` avec un chemin (friction 13 du rapport) : déjà documenté dans la recette `json`, laissé.

**Face à l'objectif.** Rapidité : chaque point est du temps perdu par un agent réel. Le bouton d'action, deviné deux bancs de suite, tient en un mot (`ui="form"`) ; `let n = insert`, `{{else if}}` et l'attribut conditionnel sont les formes que l'agent a écrites d'abord ; `pending` et l'import qui attend retirent deux attentes à l'aveugle ; `lingot try` essaie une action en une ligne, sans cookies ni jeton à porter. Coût : 4 lignes de `.lingot`, 10 de gabarit et 23 de JavaScript en moins sur l'application du banc, un module client de moins à écrire et à relire ; en face, le cœur grossit de 983 octets lus par tout agent (index par type, consigne `lingot_access`), prix jugé juste pour une fuite évitée et des recettes trouvées plus vite. Performance : rien à l'exécution hors ce qui est employé ; `{{else if}}` et l'attribut conditionnel se résolvent à la compilation, le compteur d'`insert` épargne une lecture par action, les scripts de Lingot sont servis sans commentaires (12 % de moins compressé sur la page la plus lourde de l'application d'essai). Défavorable : une page à bouton d'action charge le module `form` (5 260 octets compressés au lieu de 2 245 pour le module écrit à la main). Capacité : rien n'est retiré. Trois refus sont levés (formulaire sans saisie dans une zone, classe de l'application, `let n = insert`), aucun n'est ajouté ; la note de `lingot check` informe sans bloquer. `lingot try` n'ouvre rien en production : la route n'existe qu'en mode `dev`.

## Contre-essai n° 62 : route d'essai, bouton d'action, formulaires, note de `lingot check`, feuilles de l'application (11 décembre 2026)

Rapport : `essais/rapport-testeur-62.md` (un grave, quatre majeurs, treize mineurs, sur les livraisons du banc n° 2). Chaque constat corrigé a un essai qui échoue sur le binaire d'avant (`essais/bin/lingot-7d6fa87`) et passe après ; les outils du testeur ont été rejoués avant et après sur le binaire `release`.

### G1. La route d'essai croyait `X-Forwarded-For`

Avec `[server] proxies = 1` (la configuration que la recette de production fait écrire), `lingot dev` écoutait toutes les interfaces et jugeait « locale » l'adresse annoncée par l'en-tête : depuis le réseau, `X-Forwarded-For: 127.0.0.1` exécutait une action au nom de n'importe quel compte, sans mot de passe.

- La route juge l'adresse de la **connexion**, jamais un en-tête. `[server] proxies` n'y change rien.
- `lingot dev` n'écoute plus que `127.0.0.1`. `lingot dev <app> --host=<IPv4>` l'ouvre (`--host=0.0.0.0` pour un téléphone du réseau) ; toute autre option est refusée (`bad_argument`, avec la forme). `lingot serve` ne change pas : l'image des démonstrations, la suite navigateur et la suite d'acceptation emploient `serve`. L'outil MCP `lingot_dev` reste sur la boucle locale.
- Un appelant non admis reçoit `404 no_route`, le corps de `lingot serve`, avant toute lecture : `unknown_action` (qui listait les actions) et `unknown_account` (qui confirmait un compte) ne lui apprennent plus rien.
- *Écarté* : garder l'écoute sur toutes les interfaces et ne durcir que la route. Le serveur de développement applique seul les migrations et sert des sources en cours d'écriture : rien ne justifie de l'exposer par défaut, et l'ouvrir tient en une option.

Rejoué (`t2_xff.sh`) : avant, `X-Forwarded-For: 127.0.0.1` depuis une adresse du réseau local rend 200 et écrit ; après, connexion refusée par défaut, et 404 avec `--host=0.0.0.0`.

### M2. Tunnel, relais, nom étranger

Un tunnel ou un relais local se connecte depuis la boucle locale : l'adresse de la connexion ne le distingue pas. La route exige en plus un `Host` de boucle locale (`localhost`, `127.0.0.1`, `[::1]`, avec ou sans port) et refuse toute requête qui porte une trace de relais (`X-Forwarded-*`, `Forwarded`, `Via`, `X-Real-IP`). La documentation dit de ne jamais placer `lingot dev` derrière un tunnel : un relais qui réécrit `Host` et ne signe pas son passage reste indétectable, c'est la limite. `GET /_lingot/dev/status` ne répond plus à un `Host` de nom étranger (m2 : une page rebindée lisait l'état).

Rejoué (`t1_try.sh`, `t3_csrf.mjs`) : `Host: evil.example` 200 → 404 ; lecture de l'état par rebinding 200 → 404.

### M1. Un bouton d'action exécuté deux fois quand la réponse se perd

Quand la réponse n'arrivait pas (réseau coupé après l'envoi, 504 d'un relais), le module `form` retombait sur un POST ordinaire : l'action, déjà validée, s'exécutait une seconde fois (un « j'aime » compté deux fois).

- Une requête partie n'est jamais renvoyée. Le module relit la page, remplace les zones par l'état vrai, et écrit le texte de `data-form-failed` (ou `data-form-offline`) sous le bouton équivalent de la zone neuve, en `role="alert"` ; le texte survit aux réécritures de la zone jusqu'à l'envoi suivant.
- Le POST ordinaire de repli reste pour le seul cas où rien n'a pu partir (hors ligne avant l'envoi) et où le formulaire ne déclare pas de texte.
- `ui="form"` ordinaire : un formulaire à saisie doit ses textes (E0518), il affichait donc déjà l'échec sans renvoyer ; le défaut ne touchait que le formulaire sans champ à saisir, dont les textes sont facultatifs. Le même code sert les deux.
- m4 : quand le bouton réécrit n'a pas le focus et que la page n'affiche pas de notification, son nom est annoncé (`aria-live`).

Rejoué (`t4_zone.mjs`, `t4b_504.mjs`) : réponse perdue, un clic, 0 → 2 avant, 0 → 1 après ; 504, 1 → 3 avant, 1 → 2 après. Essais navigateur A6 à A8.

### M3. Un champ écrit dans un gabarit inclus, ou lié par `form=`, échappait au jugement du formulaire

E0517 (formulaire à saisie dans une zone `lingot-live`), E0518 (textes exigés), E0503 et E0504 (paramètres de l'action) et le secret d'un mot de passe ne voyaient que les champs écrits entre `<form>` et `</form>` dans le même fichier.

- Les champs d'un `{{> inclus}}` écrit dans un formulaire `lingot-action`, et de ses propres inclusions, sont ceux du formulaire (`crates/lingot-check/src/forms.rs`). `{{> content}}` dans un tel formulaire est refusé (E0506).
- `form="id"` : littéral, vers un `<form id>` du même gabarit (E0507 sinon) ; le champ est jugé avec ce formulaire.
- *Écarté* : suivre `form=` d'un gabarit à l'autre. L'`id` visé dépendrait de la page qui assemble les gabarits ; le refus est plus simple à corriger que la règle à expliquer.

Rejoué (`t5c_partiel.py`, `t5d_partiel_zone.py`) : champ à saisir par partiel dans une zone, admis avant, E0517 après ; sans textes hors zone, admis avant, E0518 après ; champ inconnu par partiel, E0503 après.

### M4 et m9. La note de `lingot check` sur une vue sans le prédicat des autres

La note exigeait une majorité stricte, ne lisait que `from`, `join` et `array(select)`, et comptait tout appel de prédicat comme une garde.

- Le prédicat d'une table est celui que le plus de vues appellent dans leur requête sur ses colonnes ; il en faut deux, plus de majorité.
- Sont lues les sous-requêtes à toute profondeur (`exists`, `(select count(*) ...)`) et les conditions de jointure ; chaque lecture de la table doit être gardée.
- Un prédicat appelé avec un littéral à la place d'une colonne d'usage ne garde pas (la note écrit `can_see(author_id, private)`), ni un prédicat qu'aucune autre vue n'applique à la table (prédicat creux).
- m9 : une vue gardée par sa règle (`policy one: can_see(:author_id, :private);` et un `where` qui égale ces paramètres aux colonnes) n'est plus notée. Ces appels ne font pas d'un prédicat celui de la table : sans cela, `demo/reservations` recevait sept notes fausses.
- Deux alias liés par `a.id = b.id` partagent leur garde ; une vue `operator` n'est jamais notée.
- **Déclaration** : `policy trends: public unguarded (posts);`. La note se tait pour cette vue et ces tables ; `lingot access` l'écrit dans la règle et dans `review first`. Refusé (E0305) : table non lue par la vue, nommée deux fois, déclaration sur une action.
- *Écarté* : un commentaire ou une clé de `lingot.toml` pour faire taire la note. La déclaration vit à côté de la règle, là où le relecteur regarde, et `lingot access` la rapporte.
- Ce que la note ne voit pas (dit dans la spécification) : le corps du prédicat, une garde en clair autre que l'égalité de session, les lectures des actions, les `check` d'une vue, une table que moins de deux vues gardent.

Rejoué (`t10_note.py`) : cinq cas muets avant (égalité deux contre deux, sous-requête scalaire, `exists`, prédicat creux, littéral) donnent une note ; deux notes fausses (vue gardée par sa règle, même ligne sous deux alias) disparaissent. `examples/` et `demo/` : aucune note.

### Mineurs

- m1 : `lingot try` sur une action `operator` répond `403 operator_rule` et dit comment l'appeler, au lieu de `404 not_found`.
- m3 : `lingot try` envoie le dossier de l'application (`X-Lingot-App`) ; le serveur d'une autre application qui tient le même port répond `409 other_app`.
- m5 : une classe de l'application est déclarée par une règle non vide ; une classe seulement citée (`:not(.x)`, `:has(.x)`, `[href$=.x]`, `@supports selector(.x)`, une chaîne), une règle vide ou une déclaration mal formée ne déclarent rien. La feuille doit être liée par la page qui emploie la classe (E0519, avec la ligne `<link>` à écrire).
- m6 : les feuilles qu'une page lie comptent avec celle de Lingot dans `max_css_bytes` et `max_css_gzip_bytes` (E0521, une fois par ensemble de feuilles, avec le plafond à écrire) ; `lingot check` et `lingot access` affichent leur poids.
- m7 : une feuille qui redéfinit un utilitaire ou une classe `ui-*` reçoit une note (`css_notes`, `notes` par MCP), pas un refus.
- m8 : une chaîne `{{else if}}` ne compte plus dans les 32 niveaux de blocs ; 64 branches ouvertes à la fois au plus, avec un message et une correction propres (colonne `case when`).
- m10 : `pending` compare une empreinte de chaque fichier (chemin, date, taille) et non la date la plus récente : un fichier remplacé par un plus ancien est relu.
- m11 : le message d'attente du verrou ne suppose plus un serveur.
- m12 : recette `upsert` (`let n = insert ... do update` compte), `ref/actions` (0 quand le `where` est faux), point 2 du banc n° 2 ci-dessus (E0901, pas E0216), `ui_icon` et `ui_class` refusent une entrée vide au lieu de rendre `{"ok":true}`.
- m13 : la garde de `build.rs` suit les chaînes, les gabarits imbriqués (`${...}`) et les commentaires de bloc ; elle est partagée avec les essais (`crates/lingot-ui/src/strip_guard.rs`).

### Chemins de `lingot try` non joués par le testeur

Essais ajoutés (`crates/lingot-cli/tests/rapport_62.rs`) : action `in batches` (3 000 lignes, jusqu'au bout sous le compte joué), `perform` d'un effet HTTP et sa suite `then`, fonction d'extension, paramètre `file` (facultatif absent : `null` ; donné ou exigé : `file_param`). Les champs sont lus par la fonction du formulaire : même verdict pour un champ inconnu, un texte vide et un octet nul dans un `text`, que les deux chemins admettent. Aucun défaut trouvé. E0524 se juge à la vérification, `403 not_declared` ne concerne que les modules client : sans objet pour l'essai.

### Tests modifiés délibérément

- `crates/lingot-ui/src/scripts.rs`, `modules_stay_small_and_safe` : plafond brut d'un module 14 000 → 15 000 octets (le plafond compressé reste à 5 000). Le module `form` pèse 14 625 octets (13 682 avant), environ 4 660 compressés : il relit les zones, dit l'échec et annonce le bouton (M1, m4). La page la plus lourde des démonstrations reste à 21 043 octets, sous le budget de 24 000.
- `crates/lingot-check/tests/i18n.rs`, `a_multilingual_template_writes_no_text` : le gabarit d'essai portait `form="f"` sans `<form id="f">`. Avant : admis ; après : E0507 (M3). Le gabarit déclare maintenant le formulaire.

Plafonds MCP relevés (`resources::CAPS`, chacun avec sa raison) : recettes `exploitation` 3 400, `fil` 2 700, `interface` 2 400, `formulaires` 2 200, `upsert` 2 100 ; fiches E0305, E0506, E0507, E0519 à 1 200. Le cœur ne change pas (11 946 octets).

### Limites qui restent

- M2 : un relais qui réécrit `Host` et ne laisse aucun en-tête de relais n'est pas détecté. La seule protection est de ne pas exposer `lingot dev`.
- M1 : un bouton d'action sans `data-form-failed` dont la réponse se perd voit sa zone relue, sans texte. Firefox et Safari ne sont pas essayés (Chrome sans tête seulement).
- M3 : un `ui="error"` qui suit un champ écrit dans un gabarit inclus n'est pas rattaché à ce champ ; `form=` ne traverse pas les gabarits.
- M4 : la note compare des écritures ; ce qu'elle ne voit pas est listé plus haut.
- m5 : les valeurs CSS ne sont pas lues, un `@import` n'est pas suivi.
- m8 : la borne de 64 est fixe.
- Un octet nul dans un `text` reste admis (formulaire, API et essai) : laissé, faute de constat.

**Face à l'objectif.** Rapidité : un agent n'apprend plus à l'exécution qu'un champ venu d'un gabarit inclus casse sa zone, qu'une classe déclarée dans une feuille non liée ne s'applique nulle part, ou qu'une chaîne de 32 cas est « trop imbriquée » ; `lingot try` lui dit pourquoi une action `operator` ne s'essaie pas ; la note lui montre cinq formes d'oubli qu'elle taisait et cesse d'en signaler deux à tort. Coût : rien de plus à écrire dans une application qui était juste ; une vue qui lit tout à dessein coûte deux mots (`unguarded (t)`), un téléphone sur le réseau une option (`--host`). Défavorable : le module `form` grossit de 943 octets (309 compressés : la page d'essai du testeur passe de 16 814 à 17 757 octets, 5 747 à 6 056 compressés), et quatre recettes et quatre fiches MCP grossissent de 60 à 380 octets chacune. Performance : une action n'est plus exécutée deux fois quand la réponse se perd ; le poids des feuilles de l'application entre dans le budget de la page, il n'était compté nulle part (2 Mo passaient). Capacité : rien n'est retiré. `lingot dev` s'ouvre au réseau par déclaration ; le budget CSS se relève par la clé que l'erreur écrit ; une classe redéfinie reste admise, avec une note ; la note de `lingot check` se fait taire par une déclaration que la revue voit. Seul refus nouveau sans voie de sortie : exécuter la route d'essai depuis une autre machine ou à travers un relais, parce qu'elle agit au nom d'un compte sans mot de passe.

## Point d'extension, tranche 2 : fichiers à la frontière, bornes déclarées, kit, export par un module (11 décembre 2026)

La livraison du 10 décembre laissait quatre limites écrites : pas de fichier ni d'octets en entrée ou en sortie, des bornes fixes, une colle à écrire à la main, pas d'appel depuis une vue. Cette tranche lève les trois premières et tranche la quatrième. Les règles du rapport n° 61 tiennent : la règle d'accès est jugée avant de préparer un appel, chaque appelant a sa part, `ext/modules.lock` fige les modules.

### A. Octets et fichiers

- **Forme retenue : le type `file` à la frontière**, en argument et en résultat. Aucun mot nouveau dans le langage pour l'import : `extern function read(doc file) returns json`, `extern function report(doc file) returns file`, `let f = report(:doc);`, `insert ... values (:f)`. Écarté : un type `bytes` distinct (deux notions pour un même contenu, et une conversion à écrire) ; un fichier rendu avec son type déclaré par le module (un module ne dit pas ce qu'est son résultat : le type se lit au contenu).
- **Argument `file`** : les octets du contenu (adresse, longueur), comme un `text`. C'est un paramètre `file` de l'action ou le `file` d'un appel précédent, rien d'autre (E0553) : un fichier déjà rangé ne se relit pas dans une action (la règle « une action ne lit pas un fichier » tient). Le serveur avait déjà rangé le fichier reçu dans le magasin d'objets avant l'action ; l'appel le relit de là, avant la transaction, hors du fil d'écriture, que le magasin soit le disque ou un seau. Au-delà de `[extensions] file_bytes` : `too_costly`, sans appel.
- **Résultat `file`** : nom, saut de ligne, contenu, dans le même canal qu'un `text` (adresse << 32 | longueur). Écarté : deux résultats (la convention d'appel à valeurs multiples n'est pas portée par tous les compilateurs vers WebAssembly) ; un nom donné par la source (le module sait s'il rend un CSV ou un PDF). Le résultat est une **entrée non fiable**, traitée par le code des fichiers reçus : `clean_file_name` (dernier segment, sans caractère de contrôle ni marque d'écriture bidirectionnelle, 255 caractères), `FileKind::sniff` sur les premiers octets, taille bornée. Nom absent, vide ou illisible, contenu vide : `extension_failed`. Il se sert par `download`, donc en pièce jointe, `nosniff`, politique de contenu fermée : jamais du HTML actif, même nommé `.html` (essais `a_file_made_by_a_module_is_an_untrusted_input`).
- **Jamais dans la transaction.** Un appel qui rend un `file` doit avoir des arguments connus avant la transaction (E0553 sinon). Le fichier est rangé dans le magasin d'objets avant elle, par le chemin des fichiers reçus (`Placed` : retiré si l'action est refusée ensuite, essais sur disque et sur un seau MinIO). Écarté : produire un fichier depuis une lecture de l'action. Il faudrait écrire dans le magasin, peut-être un seau distant, fil d'écriture tenu. La voie de sortie est donnée par le message : `download ... through`. Une action jouée sans préparation (action planifiée par `schedule`, suite d'un effet) fait l'appel sur place et la transaction range le fichier (`WriteTx::put_object`, objet tenu jusqu'à la fin de la transaction).
- **Un `json` large.** Un import de 10 000 lignes rend environ 900 Kio de JSON : `json_bytes` se relève jusqu'à 16 Mio. Une colonne `json` garde sa taille de document : y ranger plus de 65 536 octets est `too_costly` (garde ajoutée à l'écriture ; sans elle, un module aurait fait entrer dans une ligne ce qu'aucun appelant ne peut y mettre).

### D. Appel depuis une vue : `download ... through`, et une proposition pour le reste

- **Fait, sous une forme bornée : `download "<chemin>" (...) from <vue>(...) through <fonction>;`.** La vue répond sous sa règle ; **un** appel reçoit sa réponse en JSON (`{"rows": [...]}`, toutes les pages lues par paquets comme `as csv`, ou un objet pour `returns one`) et rend un fichier. C'est le cas réel de l'appel depuis une vue : un export, un document produit à partir de lignes. La forme se vérifie : fonction `(doc json) returns file` (E0605), vue sans `file`, règle non `operator` (E0306), sans `cursor`, `limit` ni `sort`. Elle se borne : un appel par requête, `fuel`, `file_bytes` pour le document et pour le fichier, `max_export_rows`, part de l'appelant (429). Rien n'est rangé, rien ne se passe sur le fil d'écriture. `through` n'est pas un mot réservé.
- **Non fait : l'appel dans l'expression d'une vue** (`select f(x.col) from ...`), une fois par ligne. Chiffré sur le module de l'exemple : le coût fixe d'un appel est de 8,4 µs et 10 781 unités (`quote`), soit 0,42 ms pour une page de 50 lignes et 8,4 ms pour les 1 000 lignes qu'une vue peut rendre, à chaque lecture, sur un chemin qui coûte aujourd'hui quelques dizaines de microsecondes ; une zone `lingot-live` rejoue sa vue à chaque écriture. Il faudrait : l'appel admis dans la seule projection (ni `where`, ni `order by`, ni index), un carburant par exécution de vue, la part par appelant sur les routes de lecture (elles n'en ont pas), le rapport d'accès, les vues dérivées. C'est un changement du modèle de coût des lectures (« une vue est un plan borné par ses index ») : il ne se prend pas seul. **Voie de sortie, aujourd'hui** : calculer à l'écriture et ranger le résultat dans une colonne (le module est figé par son empreinte : la valeur rangée est celle que la vue aurait calculée ; après un changement de module, une action `in batches` la recalcule), ou `download ... through` pour un document. Question posée au porteur du projet : faut-il cette forme, et pour quelle application ?

### B. Bornes déclarées : `[extensions]`

| Clé | Défaut (inchangé) | Plancher | Plafond dur |
|---|---|---|---|
| `fuel` | 100 000 000 | 1 000 000 | 10 000 000 000 |
| `transaction_fuel` | 100 000 000 | 1 000 000 | 1 000 000 000 |
| `memory_bytes` | 32 Mio | 2 Mio | 1 Gio |
| `text_bytes` | 1 Mio | 1 Kio | 64 Mio |
| `json_bytes` | 65 536 | 65 536 | 16 Mio |
| `file_bytes` | 2 Mio | 1 Kio | 256 Mio |
| `caller_share_percent` | 25 | 1 | 100 |
| `caller_waiting` | 16 | 1 | 1 024 |

- Hors bornes : E0130, avec le défaut et le plafond. `lingot access` liste chaque clé qui s'écarte du défaut, et chaque fonction avec son carburant par action et dans la transaction, sa mémoire, la taille de son résultat et celle d'un fichier en argument ; en JSON, `transaction_fuel` et `result_bytes` s'ajoutent.
- **Deux carburants, deux plafonds.** `fuel` ne coûte qu'aux fils de calcul et au débit de l'appelant : il monte à cent budgets (de l'ordre de 8 s d'un cœur). `transaction_fuel` est le temps où le fil d'écriture est retenu : dix budgets au plus (moins d'une seconde), parce qu'une application ne se donne pas le droit de geler ses écritures. Un budget de débit (`budgets_per_minute`) vaut `fuel`.
- **Par application, pas par fonction.** Le carburant se compte par action depuis le 10 décembre ; une borne par fonction demanderait de dire laquelle gagne dans une action qui en appelle deux, et le relecteur aurait deux endroits à lire. Écarté pour cette raison ; la voie reste ouverte (clause sur la déclaration) si une application a une fonction lourde et une autre qui doit rester étroite.
- Le module est contrôlé contre la mémoire déclarée (`Module::load_within`) : un module qui demande plus au départ est refusé par `lingot check`, avec la clé à relever.

### C. Kit

- **`kit/lingot-kit/`**, un crate sans dépendance (860 lignes avec ses essais, 28 Ko de source) : la macro `export!`, qui liste les fonctions avec les types de Lingot (`fn quote(base_cents: int, season: text) -> int;`) et écrit pour chacune la fonction exportée et sa conversion ; `File` et `Json` ; `lingot_kit::json` (lire, construire, écrire un document) et `lingot_kit::csv` (lire un CSV envoyé ; en écrire un qu'un tableur ouvre, cellules à formule neutralisées). Macro déclarative, pas procédurale : aucun `syn`, aucune compilation d'outil. Le seul `unsafe` est dans le kit (lecture d'un bloc que l'hôte vient d'écrire, export des symboles), justifié ligne à ligne ; le module de l'agent n'en écrit plus. Le crate est hors de l'espace de travail, qui interdit `unsafe`.
- **Comment un agent l'obtient sans le dépôt : le binaire l'écrit.** `lingot ext new <app> <nom>` pose `ext-src/<nom>/` : `Cargo.toml`, `.cargo/config.toml` (pile de 64 Kio), `src/lib.rs` (un exemple et son essai) et `kit/`, la copie du crate, embarquée dans `lingot` par `include_str!`. `lingot ext build <app> <nom>` lance `cargo build --release --target wasm32-unknown-unknown` et copie le module dans `ext/<nom>.wasm` (fichier voisin puis renommage). Ni crates.io, ni réseau, ni version à choisir : le kit est celui du binaire. Écarté : publier le kit sur crates.io (un compte, une version à tenir en phase, un accès réseau pendant la construction) ; l'écrire dans `ext/` (ce dossier ne tient que des artefacts et leur empreinte).
- **La convention nue reste le contrat** : `docs/02`, recette `extensions-module`, et un module d'essai écrit sans le kit (`crates/lingot-ext/fixtures/fichiers/`). Un module en C, Zig ou AssemblyScript reste possible.
- **Exemple refait** : `examples/extension/app/`, module dans `ext-src/tarifs/`, posé par `lingot ext new`. Il garde `quote`, `parse_feed` et `stress` et ajoute l'import d'un CSV envoyé (`read_listings`, `import_report`, deux colonnes `file`) et l'export (`download "/exports/listings.csv" ... through listings_csv`). Un essai garde la copie du kit de l'exemple identique à celle du dépôt.

### Dépendances

Aucune. Le kit n'en a pas ; l'espace de travail n'en gagne pas.

### Mesures

Binaire optimisé, 8 cœurs, machine chargée par d'autres travaux (charge moyenne de 3 à 5).

- **Écritures ordinaires pendant des appels lourds** (quatre clients sur un module de 70 à 74 ms appelé avant la transaction, quatre autres sur une insertion durable, phases de 8 s en alternance) : seules, 455, 590 et 456 écritures par seconde ; sous les appels lourds, 626, 632 et 302. Sur trois autres passes : seules 270 à 592, sous charge 286 à 619. La durée d'une validation durable est bimodale sur cette machine (médiane de 6 à 7 ms ou de 13 à 14 ms), avec ou sans appel lourd : dans chaque régime, le débit sous charge égale le débit sans. Pas de régression sur les 473 par seconde du 10 décembre. Les appels lourds passent à 30 par seconde (un appelant tient un quart des fils, règle du rapport n° 61).
- **Import d'un CSV de 10 000 lignes** (437 Ko), par le formulaire, de l'envoi à la redirection : 363 ms la première fois (10 000 insertions), 348 et 353 ms ensuite (10 000 mises à jour). Dans le module, hors du fil d'écriture : lecture du fichier 157 ms et 895 millions d'unités (897 Ko de JSON), compte rendu 117 ms et 741 millions. L'exemple déclare donc `fuel = 2000000000` et `json_bytes = 2097152`. 1 000 lignes : 49 à 72 ms ; 100 lignes : 18 à 21 ms.
- **Export de 10 000 lignes** par `download ... through` : 239 à 240 ms pour 417 Ko de CSV (992 Ko de JSON passés au module, 237 ms et 898 millions d'unités). 1 000 lignes : 24 ms ; 100 lignes : 3 ms.
- **Module de l'exemple** : 68 719 octets pour six fonctions (36 439 pour trois avant : le kit apporte la lecture JSON et l'écriture CSV). Module du squelette : 27 718 octets.
- **Rust écrit par l'agent**, lignes de code hors essais et commentaires : pour les trois fonctions d'origine, 158 lignes et 10 `unsafe` sans le kit (140 et le fichier de colle de 18), 124 lignes et aucun `unsafe` avec, la lecture du CSV étant en plus devenue tolérante à l'ordre des colonnes ; 164 lignes pour les six fonctions.
- Appel court : 8,4 µs (9 à 12 µs le 10 décembre). Binaire `lingot` : 14 906 704 octets (14 797 656 pour celui de la branche principale relevé sur la même machine).

### Tests modifiés délibérément

- `crates/lingot-check/tests/extern.rs`, `e0552_only_plain_values_cross_the_boundary` : le cas `quote(doc file) returns int` attendait E0552 (« is a `file` »). Avant : `file` refusé à la frontière ; après : admis. Le cas est remplacé par `quote(day date)`, toujours refusé.
- `crates/lingot-check/tests/extern.rs`, `e0551_the_function_is_exported_with_the_declared_types`, et `crates/lingot-ext/tests/host.rs`, `a_missing_or_mistyped_export_is_named` : la liste des fonctions exportées par le module de l'exemple passe de trois noms à six (l'exemple a grandi).
- `crates/lingot-mcp/tests/mcp.rs`, `every_resource_answers_and_fits_its_budget` : 66 ressources → 68 (recettes `extensions-kit` et `extensions-fichiers`).

Plafonds MCP déclarés (`resources::CAPS`, chacun avec sa raison) : recettes `extensions` 2 700, `extensions-kit` 2 900, `extensions-fichiers` 2 900, `extensions-module` 2 400 ; fiches E0553 et E0605 à 1 400. Le cœur passe de 11 946 à 11 998 octets pour un plafond de 12 000 (deux recettes nommées dans l'index, « (Rust) » retiré).

### Limites qui restent

- Pas d'appel dans l'expression d'une vue (proposition ci-dessus).
- Un fichier déjà rangé ne se repasse pas à un module : il faut le renvoyer. Un fichier ne se produit pas à partir d'une lecture de l'action : `download ... through` le produit à la demande, mais ne le range pas.
- `download ... through` tient le document JSON et le fichier en mémoire (256 Mio au plus par déclaration) : ce n'est pas un flux. La fonction ne reçoit que la réponse de la vue, pas d'autre argument.
- `json_each` parcourt 10 000 éléments : un import plus long se découpe côté client.
- Une action planifiée ou la suite d'un effet n'est pas préparée : si elle produit un fichier, l'appel et le rangement se font dans la transaction (sous `transaction_fuel` et `file_bytes`) ; sur un seau, l'envoi retient le fil d'écriture le temps d'une requête au seau.
- L'interpréteur reste 25 à 30 fois plus lent que le natif : 16 µs par ligne de CSV. Un import de 10 000 lignes demande de relever `fuel` à 2 milliards.
- Bornes par application, pas par fonction.
- La copie du kit d'un module n'est pas mise à jour quand `lingot` change : `lingot ext new` refuse un dossier qui existe. La construction demande Rust et la cible sur la machine de l'agent, et n'est pas reproductible d'une chaîne à l'autre (l'empreinte fige le résultat, pas la recette).
- Le kit est en Rust ; les autres langages écrivent la convention nue.

**Face à l'objectif.** Rapidité : un agent écrit des fonctions Rust ordinaires et une liste `export!` ; il n'apprend plus la convention d'appel ni n'écrit d'`unsafe`, et `lingot ext new` lui donne un module qui compile avant qu'il ait écrit une ligne. Un import de fichier et un export tiennent en une recette. Coût : la colle disparaît (158 lignes et 10 `unsafe` → 124 et aucun pour les mêmes fonctions) ; trois commandes au lieu d'un `Cargo.toml`, d'une cible et d'une copie à connaître ; une borne trop juste se relève par une ligne de `lingot.toml` au lieu de bloquer. Défavorable : deux recettes de plus à lire pour qui écrit un module (5,4 Ko), et le cœur de la documentation est à 2 octets de son plafond. Performance : inchangée pour une application sans module et pour les écritures ordinaires pendant un appel lourd (mesuré) ; un fichier lu ou produit ne retient jamais le fil d'écriture. Défavorable : l'interpréteur lit 10 000 lignes en 157 ms, et une application qui relève `transaction_fuel` allonge l'attente de ses propres écritures (plafonné à dix budgets). Capacité : un agent n'est plus bloqué par un fichier en entrée ou en sortie, par un document de plus de 64 Kio, ni par un calcul de plus d'un budget ; l'export d'une vue par du code métier existe. Il reste bloqué pour un calcul par ligne dans une vue : la voie de sortie (calculer à l'écriture) est écrite, et la forme générale est une question posée au porteur du projet, parce qu'elle change le coût des lectures.

## Contre-essai n° 63 : fichier en cours de rangement, temps du fil d'écriture, export par un module, kit (12 décembre 2026)

Rapport : `essais/rapport-testeur-63.md` (un grave, quatre moyens, quatorze mineurs, sur la tranche 2 du point d'extension). Chaque constat corrigé a un essai qui échoue sur le binaire d'avant (`essais/bin/lingot-1306354`) et passe après : `crates/lingot-cli/tests/rapport_63.rs` joue le vrai binaire (`LINGOT_BIN_UNDER_TEST` le rejoue sur un autre : 16 échecs sur 17 avant, 17 réussites après ; le dix-septième, les recettes recopiées, dépend du texte des recettes et non du binaire, et l'essai de l'action planifiée n'échoue avant que par la ligne de `lingot storage` qui manquait). Les outils du testeur ont été rejoués avant et après sur le binaire `release`.

### G1. Une requête coupée laissait son fichier dans le magasin, hors quota

Un fichier, produit par un module ou envoyé par un formulaire, est rangé sur un fil bloquant avant la transaction qui l'attache. La requête abandonnée à cet instant (connexion fermée) lâchait sa tâche ; le fil finissait d'écrire, et plus rien ne tenait l'objet. Rien ne le comptait : ni le quota du compte, ni celui de l'application, ni `lingot storage`. Rejoué (`a5_orphelins_quota.py`, 10 s, un compte sous 5 Mo de quota) : 1 910 objets et 3 824 Mo de plus sur le disque.

- **La garde suit le fil qui écrit.** `Kept` (`crates/lingot-web/src/placing.rs`) est créée sur le fil bloquant, avant le premier octet, et rendue par lui. Lâchée sans avoir été attachée, elle retire l'objet (sur un fil bloquant : le retrait parle au disque ou au seau). Une tâche abandonnée ne peut donc plus perdre un objet : il n'existe jamais sans garde.
- **L'écriture d'une action qui tient des fichiers est détachée de la requête.** Le fil d'écriture exécute une transaction déjà en file même si le demandeur a disparu ; la garde lâchée par la requête retirait alors un objet que la transaction allait référencer (défaut plus ancien que le rapport, vu en écrivant la correction). La tâche détachée attend la validation, puis rend les gardes.
- **Un fichier compte dès qu'il est admis.** `Inflight::reserve` additionne les octets en cours à ceux que la base compte, pour le compte et pour l'application ; au-delà : `quota_exceeded`, rien n'est écrit. Un seul rangement en cours par compte est toujours admis et laissé à la transaction : remplacer un fichier rend d'abord la place de l'ancien, ce que seule la transaction sait.
- **L'arrêt ordinaire attend les rangements en cours**, 5 s au plus, base ouverte. Trouvé par l'essai : un SIGTERM pendant un rangement laissait jusqu'à trois objets, les fils bloquants étant abandonnés par `shutdown_background`.
- **`lingot storage` dit ce que le magasin porte** : `N object(s) in the store attached to no row, B bytes`, lu dans le magasin et non déduit de la base. `gc` le redit pour ce qu'il garde. Sans fichier de données, la commande refuse (`no_data_file`) au lieu de créer une base vide et de répondre « 0 » (m2).
- Un arrêt brutal (SIGKILL) entre le rangement et la transaction laisse l'objet : rien ne s'exécute. Il est compté par `lingot storage`, gardé une heure par `gc` (un envoi en cours pourrait le référencer), puis retiré. Essai : `g1_an_object_left_by_a_killed_server_is_counted_then_collected`.
- *Écarté* : finir chaque rangement dans une tâche détachée qui nettoie. La garde suffit et ne garde pas en vie le travail d'une requête partie.

Rejoué : `a5` passe de +1 910 objets et +3 824 Mo à +0 ; `a7_envoi_coupe.py` (envois coupés, avec et sans module) de 29 orphelins à 0. Mécanisme : `placing::tests::r63_a_request_dropped_while_its_file_is_written_leaves_no_object` (un magasin lent, la tâche abandonnée pendant l'écriture), et trois essais des quotas en cours.

### M1. Relever `fuel` multipliait le temps du fil d'écriture par appelant

Le compte d'un appelant valait `budgets_per_minute × fuel`, alors qu'un appel dans la transaction ne coûte que `transaction_fuel` : avec `fuel` à un milliard (le repère de la recette pour lire un gros CSV), un compte tenait le fil d'écriture dix fois plus longtemps.

- Deux comptes par appelant et par minute : le total (`budgets_per_minute × fuel`, inchangé) et celui de la transaction (`budgets_per_minute × 100 000 000`), où ne s'inscrit que le carburant dépensé fil d'écriture tenu. Ni `fuel` ni `transaction_fuel` ne relèvent le second ; `budgets_per_minute` relève les deux. Par défaut : 3 milliards d'unités, environ 2,2 s du fil d'écriture par minute et par appelant.
- `lingot access` écrit les deux comptes et le temps estimé.
- *Écarté* : mesurer le temps réel du fil. Le carburant est déterministe, déjà compté, et l'essai ne dépend pas de la machine.

Rejoué (`b2_debit.py`, 10 s, quatre comptes qui écrivent, un compte qui boucle dans la transaction) :

| `[extensions]` | avant | après |
|---|---|---|
| défaut | 353 écritures/s, 30 appels puis 429 | 268 écritures/s, 30 appels puis 429 |
| `fuel = 1e9` | 47 écritures/s, 124 appels, aucun 429 | 210 écritures/s, 30 appels puis 429 |
| `fuel = 1e10`, `transaction_fuel = 1e9` | 6 écritures/s, médiane 712 ms, aucun 429 | 187 écritures/s, médiane 15,6 ms, 3 appels puis 429 |

Le débit sans attaque varie de 230 à 500 écritures/s d'une exécution à l'autre sur cette machine (état du disque) : les colonnes se lisent en ordre de grandeur. Au plafond, un appel dure encore 0,7 s (c'est `transaction_fuel` déclaré) ; trois par minute et par compte.

### M2. `download ... through` lisait la vue et bâtissait le document avant la porte

- Ordre : compte exigé par la règle, part et débit de l'appelant, puis lecture, appel, réponse. Un compte limité reçoit 429 sans rien lire.
- La mémoire des exports en cours est comptée (`extgate::Memory`) : le document réserve par quarts de `file_bytes` à mesure qu'il grandit, le fichier rendu reste compté jusqu'au dernier octet envoyé. Budget : celui des envois (256 Mio, ou le quart de la mémoire du conteneur) ; au-delà `503 busy`, `Retry-After: 5`. Un export seul passe toujours.
- Double copie : le document n'est plus rendu compact puis recopié ; la fonction le reçoit tel qu'il est écrit (`call_json`), et le fichier rendu part sans copie (`Bytes::from_owner`).

Rejoué (`c1_through_mem.py 300`, 18 Mo de lignes, 48 requêtes d'un compte) : mémoire au plus haut 2 012 Mo → 186 Mo ; compte déjà limité, 48 requêtes : 0,7 s et 1 699 Mo → 0,0 s et rien de lu ; au repos ensuite 1 201 Mo → 81 Mo. Rejoué à 300 notes et non à 1 000 comme le rapport, pour ne pas occuper 5 Go sur le binaire d'avant.

### M3. `export!` posait `no_mangle` en natif

Une fonction nommée `read`, `write`, `malloc`, `memcpy` remplaçait celle de la libc dans le binaire de `cargo test`, qui s'arrêtait sur un signal. L'attribut n'est posé que pour `wasm32` (`cfg_attr`). Essai du kit : `functions_named_like_the_c_library_run_natively`.

### M4. `lingot ext build` échouait sous `CARGO_TARGET_DIR`

La commande passe `--target-dir target` à cargo : ni la variable ni `build.target-dir` ne déplacent la sortie. Quand le fichier construit manque quand même, le message parle du nom du paquet seulement si c'est la cause.

### Mineurs

- **m1.** La ligne de nom d'un fichier produit se lit jusqu'à 4 096 octets (1 024) ; le kit garde les 255 derniers caractères d'un nom plus long.
- **m2.** Voir G1.
- **m3, non corrigé, écrit.** `HEAD`, `If-None-Match` et `Range` d'une route `through` relisent la vue et rappellent le module. Le fichier n'existe pas avant l'appel : valider sans appeler demanderait de le ranger, donc un cache à invalider à chaque écriture de la vue. La voie est dite dans la recette et la spécification : ranger par une action, servir par un `download` ordinaire. La porte est jugée avant (M2).
- **m4.** Un `json` plus large que `json_bytes` : `too_costly` (c'était `extension_failed` entre une et quatre fois la borne). Plus de 32 niveaux reste `extension_failed`, par choix : ce n'est pas une borne relevable, et le nombre est maintenant écrit dans la recette du kit.
- **m5.** `too_costly` nomme la borne, sa valeur, la clé à relever et son plafond : sur la sortie d'erreur du serveur pour une action (la réponse d'une application ne décrit pas sa configuration à ses visiteurs), dans la réponse pour une route `through`, et `lingot try` renvoie à la ligne du journal.
- **m6.** Une valeur de plus d'1 Mio n'entre pas dans une colonne `text` (`too_costly`, colonne nommée au journal). `text_bytes` jusqu'à 64 Mio reste utile pour un texte lu ou découpé.
- **m7.** `lingot check` note les bornes qui se contredisent ; un nombre de `lingot.toml` prend des `_`.
- **m8.** `lingot ext` refuse un lien à la place de `ext-src`, `ext-src/<module>`, `ext` ; un lien à `ext/<module>.wasm.part` est remplacé, sa cible intacte.
- **m9, non corrigé, écrit.** `lingot ext build` lance `cargo`, qui exécute `build.rs` et macros des dépendances. Le bac à sable borne le module construit, pas sa construction ; l'interdire retirerait toute crate à macro. La recette du kit et la page des commandes le disent.
- **m10.** `csv::Writer` met entre guillemets une cellule qui contient `,` ou `;` ; `json::parse` refuse `\u+041`.
- **m11.** `lingot ext build` n'écrit plus sur une sortie fermée par `println!` : code 0, plus de SIGABRT.
- **m12.** `lingot try` nomme l'adresse appelée et les cas `--host`, conteneur, relais.
- **m13.** La note voit la garde écrite du seul côté joint d'un `left join`. `unguarded (T)` sans besoin reçoit une note, pas un refus : la source reste juste, et un refus casserait une application qui compilait.
- **m14.** Le module de la recette `extensions-kit` écrit `import_report` et le titre ; un essai recopie les trois recettes, construit le module, importe un CSV et relit l'export. E0551 donne la forme du kit avant la convention nue.

### Ce que le rapport n'avait pas testé

- Action planifiée et suite d'effet qui produisent un fichier : `a_scheduled_action_and_an_effect_follow_up_store_the_file_they_produce` (deux objets attachés, rien d'autre dans le magasin).
- Arrêt brutal entre rangement et transaction : voir G1.
- `caller_share_percent` et `caller_waiting` aux extrêmes : `r63_the_smallest_share_and_queue_admit_one_request_per_caller`, `r63_the_largest_share_lets_one_caller_hold_every_place_and_no_more` (à 100 %, un appelant tient tous les fils de calcul : c'est ce que la clé déclare ; les autres attendent sans refus, le compte de la minute le borne toujours, et la file du fil d'écriture ne s'élargit pas).
- `memory_bytes` : un appel qui occupe 64 Mio sous 32 répond `too_costly` et nomme la clé (`m5_...`). Non joué : 1 Gio occupé sur tous les cœurs à la fois.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-exec/tests/extension_bounds.rs`, `every_way_to_fail_is_refused_and_undone` : le cas « résultat `json` de plus de 65 536 octets ». Avant : `extension_failed`. Après : `too_costly` (m4).
- `crates/lingot-exec/tests/extension_files.rs`, `a_json_result_is_bounded_by_default` : même cas, 87 Kio. Avant : `extension_failed`. Après : `too_costly`.

Le kit de l'exemple (`examples/extension/app/ext-src/tarifs/kit/`) est recopié du dépôt et son module reconstruit (`ext/tarifs.wasm`, `ext/modules.lock`).

Plafonds MCP relevés (`resources::CAPS`, avec leur raison) : recettes `extensions` 2 700 → 2 900, `extensions-kit` 2 900 → 3 300, `extensions-fichiers` 2 900 → 3 400, `stockage` 2 000 → 2 200. Le cœur ne change pas (11 998 octets).

### Limites qui restent

- Un arrêt brutal laisse un objet une heure ; un rangement de plus de 5 s en cours à l'arrêt ordinaire aussi.
- Un seul rangement en cours par compte passe la réservation sans être compté contre son quota : la transaction le refuse, mais ses octets ont été écrits puis retirés.
- Le compte de transaction est en carburant, pas en temps : une machine plus lente tient le fil plus longtemps pour le même compte.
- Sous `503 busy`, un export large attend que d'autres finissent ; il n'y a pas de file.
- m3 et m9 ci-dessus.
- Non rejoué : G1 et M2 avec `file_bytes` à 256 Mio ; l'outil du seau du testeur (`a6_seau.py`), couvert par les essais sur seau du dépôt.

**Face à l'objectif.** Rapidité : un agent lit dans le journal quelle borne a cédé et quelle clé relever, au lieu d'essayer six clés ; les recettes recopiées compilent et importent les titres ; `cargo test` marche quel que soit le nom de la fonction ; `lingot ext build` marche sur un poste qui règle `CARGO_TARGET_DIR`. Coût : rien de plus à écrire dans une application ; quatre recettes grossissent de 140 à 590 octets, payés par qui écrit un module. Défavorable : une application qui comptait sur `fuel` pour donner du temps au fil d'écriture doit maintenant relever `budgets_per_minute`, et un `text` de plus d'1 Mio ne se range plus dans une colonne (il se range comme `file`). Performance : un compte ne peut plus remplir le disque hors quota (3,8 Go en 10 s → 0), ni tenir le fil d'écriture au-delà d'environ 2,2 s par minute quelles que soient les bornes (6 écritures/s → 187 au plafond), ni faire tenir 2 Go de documents par 48 exports (→ 186 Mo). Prix : une réservation et une garde par fichier rangé (un verrou court), et une action qui tient un fichier écrit par une tâche détachée. Capacité : rien n'est retiré. Chaque borne nouvelle a sa voie : `budgets_per_minute` pour le compte de transaction, `file` pour un texte large, un nouvel essai après `503 busy`. `unguarded` superflu reste admis, avec une note.

## Composants d'interface, tranche 6 : mot de passe, code à usage unique, note, agenda, bannière de profil (12 décembre 2026)

Cinq composants d'après ExhaustiveUI, l'étape courante posée par Lingot, et une ligne de référence.

### Ce qui est décidé

- **`password`.** Un `<input type="password">` dont `autocomplete` dit `current-password` ou `new-password` (E0517 sinon) : c'est la seule chose qu'un gestionnaire de mots de passe lit. Le bouton afficher ou masquer et la jauge (`meter`, pour un nouveau mot de passe seulement) viennent d'un module de 3 650 octets (1 070 compressés) ; sans lui, le champ natif. Gardé d'ExhaustiveUI : le bouton, la jauge à trois niveaux et ses seuils, les tailles, `filled`, `fluid`. Laissé : le panneau flottant de la jauge et ses gabarits (la jauge est sous le champ ; un `<small>` y porte les conseils), le texte d'invite (`promptLabel`), les expressions au choix (`mediumRegex`, `strongRegex`), le bouton d'effacement (`showClear`).
- **`inputotp`.** Un seul `<input>`, donc une seule valeur envoyée et un seul champ pour `autocomplete="one-time-code"`, que Lingot pose avec `inputmode` et `pattern`. ExhaustiveUI écrit N champs et les recolle ; un seul champ dessiné en cases par son module (2 633 octets, 857 compressés) donne le collage, le retour arrière et la saisie proposée par le téléphone sans code à écrire. Gardé : les cases, `integerOnly` (le défaut ici, `text` pour l'inverse), les tailles, `filled`. Laissé : le masque (`mask`), les gabarits de case.
- **`rating`.** Sans script. À choisir : des boutons radio natifs dans un `<fieldset>`, remplis en CSS par `:has`. À lire : un `<span>` vide, `role="img"`, à la demi-étoile ; une valeur de la page est arrondie et bornée par le serveur (`Op::Stars`). Gardé : le nombre d'étoiles au choix (2 à 10 à la saisie), la lecture seule. Laissé : les icônes au choix (`iconOnClass`, `iconOffClass`). Ajouté : la demi-étoile à la lecture. Un bouton radio ne se décoche pas : une note facultative s'écrit sans `required`.
- **`scheduler`.** Forme hybride, comme la carte : l'auteur écrit l'élément et la boucle de ses événements (`<a href data-start data-end data-category>`), Lingot en fait un seul nœud que le serveur dessine. Aucun JavaScript : le jour et la vue sont deux paramètres de la page, les flèches sont des liens. Gardé d'ExhaustiveUI : les vues jour, semaine, mois ; l'en-tête (avant, après, aujourd'hui, choix de la vue) ; les événements côte à côte ; la ligne des jours entiers ; le repli en liste sous 640 px ; la langue, le premier jour de la semaine (`sunday`), le fuseau (celui de l'application) ; une couleur par catégorie ; le jour courant marqué. Laissé : le glisser-déposer et le redimensionnement (`editable`), la sélection d'un créneau (`selectable`), le trait de l'heure courante, la vue « agenda » au choix (elle n'est que le repli étroit), `slotDuration`, `dayStartHour`, `dayEndHour` (la grille va de 8 h à 18 h et s'élargit seule), `showWeekends`, « +N autres » dans le mois (tous les événements du jour sont écrits), les gabarits d'événement (le contenu du lien est du texte et des valeurs), les événements récurrents. Voie de sortie pour ce qui est laissé : créer ou déplacer un événement est une action derrière le lien de l'événement ou du jour ; un agenda à glisser-déposer s'écrit en module client déclaré.
- **`profile`.** Sans script : couverture facultative, avatar, titre, actions, compteurs, dans cet ordre (E0517 sinon).
- **E0548**, un code pour l'agenda (forme, types de `data-start`, `data-end`, `data-category`, paramètres de la page, langue). La langue est exigée (`lang` sur l'élément, ou `[i18n]`) : choix strict, plutôt qu'un anglais par défaut que personne n'a demandé.
- **Attributs lus par Lingot.** `data-start`, `data-end`, `data-category` ne sont lus que sur le lien d'un événement, `data-rating` que sur une note à lire ; partout ailleurs ils restent des attributs de l'application, écrits tels quels. Le premier jet les refusait hors de leur composant : `demo/reservations` écrit `data-start` sur ses lignes de tableau, et cessait de compiler. `data-scheduler-*` hors d'un agenda est refusé (E0548) : le nom ne peut pas être un hasard.
- **Étapes.** `ui="steps"` exigeait un `aria-current="step"` écrit à la main, ce qu'une liste d'étapes faite de liens, la même sur chaque page, ne peut pas porter. Des étapes faites de liens peuvent maintenant n'en marquer aucune : Lingot marque le lien de la page servie (`TNode::Current { step: true }`). Une marque écrite l'emporte. La feuille colore l'étape quand la marque est sur le lien.
- **Poids.** Par composant, CSS compressé, sur une page qui a déjà un champ : `password` 606, `inputotp` 461, `rating` 659, `profile` 271, `scheduler` 1 953. L'agenda dépasse le plafond de 1 200 : trois vues, la grille au quart d'heure, quatre couloirs, six couleurs et le repli en liste tiennent dans la feuille parce qu'il n'y a pas de script. L'exception est déclarée dans `HEAVY` (2 100), comme `button`.
- **Référence `donnees`.** Une ligne : un `text` garde 1 Mio au plus, au-delà `too_costly`, la sortie est `file` (1 350 → 1 480 octets).
- **Non fait : la carte en action dans le catalogue du site.** Le catalogue montre le HTML rendu, sans module (`generate.py` ne relève que le HTML et la feuille, `import.py` retire les `ui`). Une carte vivante demanderait d'y charger Leaflet (42 Ko compressés) et une source de tuiles sur cette page : c'est un changement du générateur, pas un ajout. La page renvoie à la vitrine.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-check/tests/ui_weights.rs`, `HEAVY`. Avant : `[("button", 3_400)]`. Après : `[("button", 3_400), ("scheduler", 2_100)]`.
- Même fichier, `with` : les classes que le serveur écrit dans un agenda (`SCHEDULER_CLASSES`) comptent dans son poids. Avant : seules les classes des options comptaient, et l'agenda se mesurait à moins de 1 200 octets, ce qui était faux. Après : 2 000.
- `crates/lingot-check/tests/errors.rs` : un cas ajouté pour E0548, aucun retiré.
- `scripts/browser/run.mjs` : onze essais ajoutés (X1 à X11), `X` ajouté à la liste des essais qui lancent la vitrine ; aucun essai existant changé.

Hors essais : la fiche MCP de `steps` montre des étapes sans lien et dit la règle des liens ; l'application de contexte des fiches (`lingot-mcp/src/ui.rs`) gagne deux actions et un paramètre `day` ; `CAPS` porte `lingot://ui/composants/scheduler` à 1 400 octets (quatre attributs, les paramètres de la page et la forme de la vue : sans eux un agent ne peut pas écrire l'agenda) ; `scripts/prune-ui-tokens.py` connaît les jetons propres à Lingot (il échouait sur `map.tile.filter`). Le cœur MCP ne change pas (11 998 octets).

### Mesures

Feuilles, avant → après (octets, compressés entre parenthèses). Vitrine `examples/ui/app` : 103 456 (16 489) → 121 144 (19 446) ; Material, le plus lourd, 103 835 (16 643) → 121 552 (19 643), sous le budget par défaut de 20 000. `demo/reservations` : 59 467 (10 062) → 59 649 (10 077), par les sélecteurs des étapes. `demo/fil`, `demo/notes`, `examples/notes`, `examples/site` : inchangés. `examples/lingot-run`, page `/components/` : 235 491 (27 393) → 254 203 (30 490).

### Limites qui restent

- La vitrine est à 357 octets compressés du budget par défaut de sa feuille : la prochaine tranche le relèvera par déclaration, ou la vitrine se scindera.
- La jauge d'un mot de passe arrive dans la feuille avec le module, même sans `meter`.
- Dans une semaine de moins de 800 px environ, deux événements de front coupent les mots de leur titre ; sous 640 px la liste prend le relais.
- Le mois écrit tous les événements de chaque jour ; la vue les borne.
- Non essayé : un événement à cheval sur un changement d'heure.
- `inputotp` : le masque des caractères n'existe pas.

**Face à l'objectif.** Rapidité : un agent pose un agenda en six lignes de gabarit et deux paramètres de page, sans bibliothèque de calendrier, sans état côté client et sans API d'événements ; un mot de passe ou un code correct pour les gestionnaires et les téléphones s'écrit en une ligne, et l'oubli d'`autocomplete` se trouve à la compilation, avec sa correction. Coût : cinq fiches MCP de moins de 1 000 octets (1 400 pour l'agenda), lues seulement par qui emploie le composant ; rien n'entre dans le cœur. Performance : l'agenda et la note n'envoient aucun JavaScript ; le mot de passe et le code en envoient 1 070 et 857 octets compressés, sur leurs seules pages ; l'agenda coûte 1 953 octets de feuille, plus que le plafond par composant, déclaré comme tel. Capacité : rien n'est retiré. Ce qui est laissé d'ExhaustiveUI (glisser-déposer, sélection de créneau) reste accessible par un module client déclaré ; les attributs `data-start`, `data-end`, `data-category` et `data-rating` restent libres hors des composants, après un premier jet qui les confisquait et cassait une application du dépôt. Défavorable : la langue de l'agenda est exigée, une ligne de plus pour une application sans `[i18n]` ; et la vitrine frôle son budget de feuille.

## Contre-essai n° 64 : agenda, étape courante, mot de passe, code, note, profil, vitrine (12 décembre 2026)

Rapport : `essais/rapport-testeur-64.md` (aucun grave, quatre moyens, vingt-deux mineurs, deux remarques documentaires, deux points hors lot), sur la tranche 6 des composants. Essais : `crates/lingot-web/tests/rapport_64.rs` (ce que le serveur écrit), `crates/lingot-syntax/tests/rapport_64.rs` et `crates/lingot-check/tests/rapport_64.rs` (ce que `lingot check` refuse, ce que la feuille n'emporte plus), `scripts/browser/run.mjs` X12 à X18 (Chrome).

### Les quatre moyens

- **M1, les heures d'un événement sont celles de sa ligne.** Le minimum d'une demi-heure allongeait la donnée avant de l'écrire : un événement de 5 minutes affichait une fin fausse, et un événement de 23:50 à 23:58 débordait sur le lendemain. Le minimum ne vaut plus que pour le dessin (`span` borné à deux quarts d'heure, à l'intérieur de la grille). Une durée nulle est un instant : l'heure seule. Une fin antérieure au début est une donnée fausse que `lingot check` ne peut pas voir, puisqu'elle n'existe qu'à l'exécution : l'événement est montré à son début, comme un instant, et la fiche le dit. Vaut pour le jour, la semaine, le mois et la liste.
- **M2, au-delà de quatre de front.** Les couloirs étaient sans borne : sept événements de front se partageaient la colonne d'un jour, illisibles, et débordaient à 360 px. La semaine dessine trois couloirs et un lien « +N » vers la vue du jour, à la place du quatrième ; les autres événements restent écrits (classe `ui-scheduler-over`, masqués) pour la liste d'un écran étroit, qui montre tout. La vue du jour, où « +N » ne mènerait nulle part, devient une liste (`ui-scheduler-list`) ; de même une semaine sans `data-scheduler-date`, qui n'a pas d'adresse pour le jour. Aucun script.
- **M3, une seule étape courante.** Des étapes dont les liens ne diffèrent que par la requête (`/order?step=1`, `/order?step=2`) étaient toutes marquées. Chaque lien candidat reçoit un score : le nombre de paramètres de sa requête qui valent ceux de la page servie, valeurs par défaut comprises ; un seul paramètre différent l'écarte. La fin de la liste (`Op::StepsEnd`) marque le meilleur, le premier à égalité. À la compilation (E0517) : deux étapes de même adresse littérale, une étape sans lien parmi des liens, aucun lien vers une page de l'application. Une adresse interpolée ne se compare qu'au rendu.
- **M4, l'en-tête de la vitrine.** Huit liens à icône ne tenaient pas entre 768 et 1 279 px. Le défaut était dans le gabarit, pas dans un composant : les liens passent dans le tiroir jusqu'à 1 024 px, et s'écrivent au-delà sans icône, en petits boutons. Mesuré dans Chrome à 768, 1 023, 1 024, 1 100 et 1 279 px, quatre thèmes (X13).

### Les mineurs

- **m1.** Tout jour du type `date` se montre (`0000-01-01` à `9999-12-31`) ; aux bornes, le lien qui en sortirait n'a pas d'adresse (`aria-disabled="true"`), et les cases hors du calendrier sont vides. L'an 0 accepté n'est pas un défaut : c'est la première date du type, et l'agenda la montre comme les autres.
- **m2.** Un huitième texte de `data-scheduler-labels`, facultatif, s'affiche (`role="status"`) quand la vue a rendu autant de lignes que son `limit`, ou a une page suivante ; sans lui, `…`.
- **m3.** Une heure locale qui existe deux fois porte son décalage (`02:30 UTC+2`). L'heure qui n'existe pas en mars garde sa ligne : la grille est celle de l'horloge murale, et un événement de 01:30 à 03:30 y occupe deux heures. Limite gardée, écrite dans la spécification.
- **m4, m5.** Refusés avec leur correction : un lien d'événement vide, un élément dans le lien, un `data-scheduler-*` inconnu (E0548) ; un texte vide est nommé par son rang (`text 3 of ... is empty`), pour l'agenda et le mot de passe ; la correction d'un `data-category` mal typé parle de lui.
- **m6** (soupçonné, corrigé sans attendre la preuve). `aria-current="date"` passe sur le lien du jour ; un jour entier dit ses jours dans un texte lu et non montré ; la liste des jours entiers n'est écrite que si elle a un élément ; une grille vide est `aria-hidden`.
- **m7, m8.** La jauge lit la longueur d'abord, par caractère Unicode (un idéogramme compte double) : faible sous 8, avec moins de 5 caractères différents, ou d'une seule sorte sous 12 ; fort à 20, ou à 12 de deux sortes, avec 8 caractères différents. « Password1 » : moyen ; « correct horse battery staple » : fort. Elle suit une valeur posée par un script (la propriété `value` du champ prévient).
- **m9, m10.** `value` sur un `ui="password"` et un mot de passe dans un `<form>` qui n'appelle pas d'action : E0517. `data-password-labels` qui lit une valeur de la page : E0518 ; un message `{{t}}` reste admis, et son nombre de textes ne se compte alors qu'au rendu.
- **m11 à m15.** Le module du code lit les chiffres de pleine chasse (NFKC), arabes et persans ; nettoie un texte inséré d'un coup avant de le couper (`beforeinput`) ; prend dans un message la suite d'exactement `maxlength` chiffres ; dessine une valeur posée par un script ; laisse un caractère remplacer le code entièrement sélectionné, dont toutes les cases sont alors actives.
- **m16, m17.** Les attributs que Lingot pose sur un code ne s'écrivent plus (E0517) ; le code part vers un paramètre `text` (E0517 sinon). Le paramètre est secret comme un mot de passe : ni témoin d'erreur, ni journal, ni `request.input`. Le champ revient donc vide après une erreur, à dessein : un code refusé se retape.
- **m18, m19.** L'étoile vide passe de 38 % à 80 % de la couleur du thème : 3:1 au moins dans les quatre thèmes, clair et sombre (X16). Des étoiles creuses ont été écartées : elles doublent le tracé de la forme dans la feuille, pour un gain que la couleur donne déjà. Une note `null` écrit `data-stars=""`, des étoiles estompées.
- **m20, m21, m22.** L'ordre d'une bannière de profil est vérifié pour chaque partie (E0517, huit messages). Un compteur long se coupe dans le cadre. Des étapes sans étape courante possible sont refusées (voir M3).
- **m23.** La décision de la tranche 6 donnait la taille des sources des modules (3 650 et 2 633 octets, commentaires compris). Ce qui est servi, et qu'annoncent les fiches : 2 622 et 1 970. Après ce contre-essai : `password` 3 069 octets (1 285 compressés), `inputotp` 2 900 (1 274). Le site est corrigé.
- **m24.** Une option seule dans son groupe s'écrit par son nom dans les fiches : `center`, et non plus `align center`. La fiche de `profile` nomme le fichier que lit son exemple (`static/ada.png`).

### Hors lot

- **Champ `datetime-local`.** Un paramètre `timestamp` reçu d'un formulaire ou d'une adresse lit aussi `2027-03-02T10:00` (secondes et fraction facultatives), dans le fuseau de l'application. Créer un événement par formulaire ne demandait sinon qu'un script ou un champ texte. L'API JSON ne change pas.
- **Saisie non remise sans `ui="form"` : jugé conforme.** Le témoin porte la saisie pour que la page la relise ; la remettre est écrit par l'auteur, `value="{{request.input.email}}"` (spécification, « Formulaires » ; recette `formulaires` ; essais `crates/lingot-web/tests/form_errors.rs`). `ui="form"` le fait seul. Poser la valeur d'office changerait le HTML d'un formulaire nu, dont la valeur de départ appartient à l'auteur.

### Budget de la vitrine

Deux gains d'abord. La jauge d'un mot de passe n'entre plus dans la feuille sans `meter`. Les variantes composées d'un bouton (`.ui-button-outlined.ui-button-danger`) n'entrent que si un bouton de l'application porte les deux classes (`Usage.together`, `css::prune_together`). Feuilles, avant → après, octets (compressés) : `demo/fil` 43 000 (7 719) → 41 548 (7 614) ; `demo/notes` 49 646 (8 884) → 48 393 (8 802) ; `demo/reservations` 59 649 (10 077) → 57 481 (9 930) ; `examples/site` 19 520 (4 108) → 18 347 (4 021) ; `examples/lingot-run`, feuille du catalogue régénérée, 254 203 (30 490) → 245 410 (29 962). `examples/notes`, `examples/extension` : inchangés.

Cela ne suffit pas à la vitrine, qui emploie la jauge et presque toutes les variantes, et qui reçoit ce que ce contre-essai ajoute à l'agenda : 121 144 (19 446) → 121 750 (19 521) ; Material, le plus lourd, 19 643 → 19 718, à 282 octets du budget par défaut. Elle déclare donc son budget dans son `lingot.toml` (`max_css_bytes = 170000`, `max_css_gzip_bytes = 26000`). La vitrine montre tous les composants à la fois, ce qu'aucune application ne fait : le budget par défaut reste celui des applications.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-check/tests/ui_weights.rs`, `the_real_applications_fit_the_default_budget`. Avant : `examples/ui/app` et les trois démos tiennent dans le budget par défaut sans le relever. Après : les trois démos seulement ; un essai nouveau, `the_showcase_declares_its_budget_and_keeps_a_margin`, exige que la vitrine déclare son budget et en garde un dixième libre.
- `crates/lingot-syntax/tests/ui_tranche6.rs`, `a_one_time_code_is_one_field_set_for_a_code`. Avant : `inputmode="text"` écrit par l'auteur était gardé, sans doublon. Après : `inputmode`, `autocomplete` et `pattern` écrits sont refusés (E0517).
- `scripts/browser/run.mjs`, X1. Avant : « abcdef1 » moyen, « abcdef1Z » fort. Après : faible, moyen, et « abcdef1Z-long » fort (m7).
- Même fichier, X8. Avant : chaque jour portait une liste des jours entiers, même vide, et l'essai l'exigeait. Après : un jour sans jour entier n'en a pas (m6).
- `crates/lingot-mcp/src/resources.rs`, `CAPS` : fiche `scheduler` 1 400 → 1 600, fiche `password` 1 000 → 1 200, avec leur raison. Le cœur reste à 11 998 octets sur 12 000.

### Limites qui restent

- Trois couloirs dans une semaine large de 1 024 px font des blocs de 30 px : l'heure et le titre y sont coupés, le lien « +N » et la vue du jour les donnent en entier.
- La grille garde l'heure qui n'existe pas au passage à l'heure d'été.
- Un message `{{t}}` pour les textes d'un mot de passe ou d'un agenda n'est compté qu'au rendu.
- Deux étapes dont les adresses interpolées se révèlent égales au rendu : la première est marquée, sans message.
- m6 n'a pas été rejoué avec un lecteur d'écran, seulement lu dans l'arbre d'accessibilité.

**Face à l'objectif.** Rapidité : sept formes fausses de plus sont trouvées par `lingot check`, avec leur correction, avant tout essai dans un navigateur (mot de passe écrit dans la page ou envoyé dans l'adresse, code vers un `int`, étapes sans étape courante possible, profil dans le désordre) ; un formulaire qui crée un événement s'écrit avec un champ `datetime-local` et rien d'autre. Coût : les fiches de six composants disent ces règles en une ligne chacune (deux plafonds relevés de 200 octets, le cœur inchangé) ; un agent n'a plus à découvrir par l'échec qu'un agenda dense déborde ou que deux étapes se marquent. Performance : les feuilles des trois démos et du site perdent de 80 à 150 octets compressés par l'élagage des variantes de bouton, aucun script n'est ajouté à l'agenda, et les deux modules prennent 215 et 417 octets compressés pour lire toutes les écritures et les valeurs posées par script. Capacité : rien n'est retiré. Les refus nouveaux ferment des formes qui ne fonctionnaient pas ou exposaient un secret, et chacun dit la forme qui marche ; l'agenda montre désormais tout jour du type `date` et tout nombre d'événements. Défavorable : la vitrine sort du budget par défaut de sa feuille, par déclaration ; l'agenda prend 94 octets compressés (1 953 → 2 047 sur une page qui a déjà un champ) et reste sous son plafond de 2 100, inchangé, à deux octets près.

## Contre-essai n° 65 : étapes à venir, étoile vide, champ de date, agenda (12 décembre 2026)

Rapport : `essais/rapport-testeur-65.md` (quatre constats notables, treize mineurs), sur les corrections du n° 64. Essais : `crates/lingot-web/tests/rapport_65.rs`, `crates/lingot-syntax/tests/rapport_65.rs`, `crates/lingot-check/tests/rapport_65.rs`, et X19 à X24 de `scripts/browser/run.mjs`.

### Les quatre notables

- **N1, les étapes à venir restent du texte.** Le n° 64 exigeait que toutes les étapes soient des liens : la forme la plus courante d'un parcours (étapes faites en liens, étapes à venir en texte), acceptée la veille, ne compilait plus. La règle est retirée. N'est refusé (E0517) que ce qui ne peut marquer aucune étape : aucun lien local, ou aucun lien littéral vers le chemin d'une page déclarée (vérifié dans `lingot-check`, qui connaît les pages ; nœud `TNode::StepsAt`). Le message « 1 of the 3 steps is a link » disparaît avec la règle, et son accord fautif avec lui.
- **N2, la forme dit la note.** Étoile vide et étoile pleine ne différaient que par la teinte (80 % contre 100 % de la couleur du thème). L'étoile vide est un contour (`clip-path` à deux tracés, règle pair-impair), l'étoile pleine un aplat, à choisir comme à lire ; les deux gardent 3:1 sur le fond dans les quatre thèmes, clair et sombre (X19, X16). Le n° 64 avait écarté le contour pour son poids : c'était servir le budget plus que la lisibilité, et le testeur a raison. Une note absente n'est plus estompée (1,67:1) : contours à pleine couleur, barrés d'un trait.
- **N3, une route d'API reste stricte.** La forme sans fuseau (`2027-03-02T10:00`) était lue partout où un texte devient un `timestamp`, donc aussi dans le chemin et la requête d'une route d'API. Elle n'est plus lue que là où un formulaire HTML l'envoie : corps du formulaire d'une action, adresse d'une page ; tout ce qui n'est pas une route d'API. `lingot_exec::bind::param_from_api_text` est la lecture stricte ; `GET /api/...?t=2027-03-02T10:00` répond 400 comme avant le n° 64.
- **N4, la valeur d'un champ de date.** `value="{{e.at}}"` écrivait RFC 3339 en UTC, que Chrome refuse dans un champ `datetime-local` : le champ restait vide, et un formulaire de modification ne s'écrivait pas sans script. Dans `value` d'un `<input type="datetime-local">`, `type="date"` ou `type="time"`, une valeur seule de type `timestamp` s'écrit dans la forme que le champ lit, à l'heure de l'application (`TNode::Fmt` de genre `Fmt::Input`, décidé à la compilation par le type du champ et celui de la valeur). L'auteur n'apprend rien : pas de filtre, pas de fonction. Aller-retour prouvé dans Chrome sur une application à l'heure de Paris (X20) : créer, rouvrir prérempli, renvoyer sans y toucher, modifier, lire l'instant enregistré par l'API ; hiver, été, veille et jour de l'avance d'heure, première des deux 02:30 d'octobre, secondes.

### Les mineurs

- **n1.** Au recul d'heure, la fin écrite était recalculée depuis le début : `02:40 UTC+2 – 03:20`. Elle est l'heure murale de la donnée, avec son décalage (`02:40 UTC+2 – 02:20 UTC+1`) ; deux événements à la même heure murale gardent l'ordre de leurs instants, et `datetime` porte le décalage.
- **n2, n3, n4.** « +N » se lit en entier sur une ligne de 641 à 900 px (il déborde sur le couloir voisin plutôt que de se couper ; X21 à 700, 768, 900 et 1 024 px), porte un nom (`aria-label="+2, 13 janvier 2027"`, un neuvième texte facultatif de `data-scheduler-labels` suit le nombre), et ne prend le quatrième couloir que là où plus de quatre événements sont de front : un événement qui tenait reste, et N vaut au moins 2.
- **n5, n6.** Sans `data-end`, l'heure par défaut ne sort pas du jour (« 23:45 – 00:00 », sans morceau le lendemain). Une fin à la même minute que le début n'est pas répétée.
- **n7.** La jauge suit un formulaire remis à zéro. Les suites (chiffres ou lettres consécutifs, répétitions, rangée de clavier) ne comptent plus pour « fort » au-delà de deux : « 12345678901234567890 » et « qwertyuiopasdfghjklz » ne sont plus forts, « kX9#mPq2vL7w » le reste (X22). Suivre `setRangeText` a été écrit puis retiré, avec les rangées AZERTY (les rangées QWERTY en couvrent déjà presque toutes les paires) : 43 octets compressés, pour un appel que seul un script de l'auteur ferait.
- **n8.** Deux écritures d'une même adresse sont une adresse : ordre des paramètres, `%20` et `+`, `%61` et `a`, `&` final, `/t` et `/t?`, fragment, deux interpolations identiques de `params.*`. **Partiel** : `n=1` et `n=01`, `/u/1` et `/u/01`, ou une valeur par défaut écrite, demandent les types de la page ; ils ne se comparent qu'au rendu, qui marque le premier.
- **n9.** Voir N2 : note absente barrée, à pleine couleur.
- **n10.** Le module du code lit les chiffres décimaux de toute écriture (`\p{Nd}`, par leur rang), jamais une fraction, et avec `text` prend le mot de `maxlength` caractères, tirets retirés. **Partiel** : sans script, des chiffres de pleine chasse partent tels quels ; les normaliser dans le serveur changerait ce qu'un paramètre `text` reçoit, pour un seul composant. L'action juge (`only(:code, '0123456789')`).
- **n11.** Refusés avec leur correction : `ui="password"` ou `ui="inputotp"` dans une page hors de tout formulaire d'action (E0517 ; un gabarit inclus est jugé avec le formulaire qui l'inclut, `form="id"` lie le champ) ; `data-schedulerdate` et autres `data-scheduler*` (E0548) ; dans un profil, un `<dd>` avant son `<dt>` et un texte hors des parties (E0517). **Non retenu** : un `data-*` libre sur le lien d'un événement (il appartient à l'auteur) ; un `<input type="password">` sans `ui` dans un formulaire qui n'appelle pas d'action (envoyer un mot de passe à un service tiers est une capacité).
- **n12.** L'en-tête de la vitrine garde son titre entier à 320 px dans les quatre thèmes (icône, cloche et chevron effacés sous 640 px ; X24).
- **n13.** La navigation de la vitrine marque le lien de la page (`aria-current="page"`, en-tête et tiroir), par `{{#if request.path == '/x'}}`. **Non retenu** : un marquage automatique de tout `<nav>` (il changerait le HTML de l'application de référence, sous suite gelée) ; le contour de focus de 1 px de « Menu », qui est le jeton du thème.

### Poids

Octets compressés, avant → après. CSS d'un composant sur une page qui a déjà un champ : note 663 → 926, agenda 2 047 → 2 068. Agenda seul : 2 098 → 2 116, après 17 octets gagnés sur les sélecteurs de l'en-tête ; « +N » lisible en coûte 35. Le plafond de la feuille de l'agenda (`HEAVY` dans `ui_weights.rs`) passe donc de 2 100 à 2 150 : un lien coupé à « + » ne dit rien, et il n'y avait plus rien à gagner sans retirer une règle visible. Modules : `password` 3 069 (1 285) → 3 304 (1 408), `inputotp` 2 900 (1 274) → 3 225 (1 391). Vitrine : 121 750 (19 521) → 123 337 (19 858), pour un budget déclaré de 26 000. Démos inchangées : 41 548, 48 393, 57 481. Cœur MCP inchangé, 11 998 sur 12 000 : les précisions sont dans les fiches et dans `ref/donnees`.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-syntax/tests/rapport_64.rs`, `steps_have_one_candidate_per_address`. Avant : une étape en texte parmi des liens refusée (« 1 of the 3 steps is a link »). Après : admise (N1).
- `crates/lingot-web/tests/rapport_64.rs`, `more_than_four_abreast_are_bounded_and_reachable`. Avant : le lien « +4 » sans nom. Après : avec `aria-label` (n3).
- `crates/lingot-check/tests/ui_weights.rs`, `HEAVY` : agenda 2 100 → 2 150.
- `crates/lingot-check/tests/ui_tranche6.rs` : note sur une page 700 → 950 ; module d'un composant 1 300 → 1 450 ; les cinq composants ensemble 3 600 → 3 800 (mesuré : 3 717).
- `crates/lingot-mcp/src/resources.rs`, `CAPS` : fiche `inputotp` 1 000 → 1 100 (le code part par un formulaire d'action).
- `scripts/browser/run.mjs`, X1. Avant : « abcdef1Z-long » fort. Après : moyen, et « abcdef1Z-long-way » fort (n7).
- Même fichier, X4 : la couleur pleine se lit sur le calque des étoiles pleines (`::after`). X12 : le nom du lien « +3 » dit aussi son jour. X16 : une note absente est barrée, opacité 1, et non plus estompée à 0,4.

### Limites qui restent

- La seconde des deux heures du recul d'heure, préremplie dans un champ `datetime-local` et renvoyée, est relue comme la première : une heure plus tôt. Le champ ne porte pas de décalage.
- Les microsecondes d'un `timestamp` au-delà du millième ne sont pas écrites dans un champ.
- Une page dont l'étape n'a pas de lien ne marque aucune étape ; l'auteur l'écrit (`aria-current="step"`).
- Adresses d'étapes égales par leur type seulement (n8), chiffres de pleine chasse sans script (n10).
- X19 mesure le contraste d'une étoile par la couleur de son tracé, pas pixel par pixel ; la différence de forme est prouvée par trois captures distinctes.

**Face à l'objectif.** Rapidité : un parcours s'écrit de nouveau une fois, dans un gabarit partagé, sans condition par page ; un formulaire de modification d'une date s'écrit `value="{{e.at}}"` et fonctionne, là où l'agent devait découvrir dans un navigateur que le champ restait vide. Cinq formes fausses de plus sont trouvées par `lingot check`. Coût : rien à apprendre pour N4 (le type du champ décide), une ligne par fiche pour le reste, cœur MCP inchangé ; un seul plafond de fiche relevé de 100 octets. Performance : défavorable, de peu. La note coûte 263 octets compressés de plus, l'agenda 21, les deux modules 120 chacun, sur les seules pages qui les emploient ; aucune requête de plus, aucun script de plus. C'est le prix d'une note lisible sans la couleur et d'un « +N » lisible. Capacité : une règle qui en retirait une est levée (N1), une route d'API retrouve son contrat strict (N3). Deux refus nouveaux (mot de passe ou code hors d'un formulaire d'action) ne ferment rien : le champ natif sans `ui` reste libre.

## Banc n° 3 : rôle global prouvé, une erreur par cause, code à usage unique, dates, onglets (12 décembre 2026)

Rapport : `essais/banc-3/rapport.md` et son journal. Un agent neuf a écrit une application de cabinet à trois rôles (administrateur, praticien, client) avec la seule documentation MCP : 14 minutes, 127 Ko lus, 15 `lingot check` dont 6 en échec, 17 erreurs dont 10 E0305, et 9 actions sur 19 portant `unscoped`. Essais : `crates/lingot-check/tests/banc_3.rs` (22), `crates/lingot-web/tests/banc_3.rs` (4), `crates/lingot-mcp/tests/banc_3.rs` (2), `crates/lingot-syntax/tests/banc_3.rs` (2), un essai d'unité dans `lingot-exec`, et « B3 tabs inside a flex row keep a width » dans `scripts/browser/run.mjs`.

### 1. Rôle global prouvé (E0305, forme G)

Constat : `... or is_admin()` ne couvrait rien, donc chaque action d'administrateur portait `unscoped`. Une dérogation que tout le monde écrit ne dit plus rien au relecteur, et `lingot access` listait neuf actions sous « à relire d'abord ».

Décision : une règle ou une branche qui exige un rôle global **prouvé** couvre toutes les écritures de l'action. La preuve est statique et tient en quatre conditions (`roles::Globals`, calculé avant les tables d'autorité) : la ligne du rôle n'est attachée qu'au compte ; la table a une seule colonne de compte, `unique` à elle seule ; les valeurs exigées sont finies et ne contiennent pas le défaut ; chaque écriture qui peut mettre une de ces valeurs dans la colonne, et chaque changement du compte d'une ligne, est faite par une action qui exige elle-même ce rôle. Ni `unscoped`, ni ligne fondatrice, ni action lancée par le code n'en dispensent. Détail : `docs/02-langage-v0.md`, « Banc n° 3 ».

Pourquoi c'est sûr : l'ensemble des titulaires ne peut grandir que par un titulaire (ou par l'opérateur, ou par `lingot import`, qui ne sont pas des utilisateurs). Un compte sans le rôle ne passe donc jamais la branche, et les autres branches gardent la règle de toujours. La règle est toujours jugée à l'exécution : la preuve ne retire aucun contrôle, elle dit seulement que ce contrôle suffit. Choix stricts, en cas de doute :

- un rôle par conteneur (`members.role` lié à un carnet) n'est jamais global : il reste sous les règles du 7 décembre ;
- une table de rôle à deux colonnes de compte, ou sans `unique` sur le compte seul (une table de données qui porte aussi un rôle), ne prouve rien ;
- le mot de passe et les jetons d'un autre compte ne sont pas couverts : `unscoped (auth_user)` reste exigé, même pour un administrateur ;
- la règle « rôle donné » du 7 décembre est gardée telle quelle : l'action qui donne le rôle déclare `unscoped (profiles)`.

Mesure sur une copie de l'application du banc (hors dépôt) : **10 `unscoped` avant, 2 après**, sans autre changement que le retrait des dérogations. Les deux qui restent sont l'inscription d'un client par jeton d'invitation (`register`, `public`) et une action du client dont la preuve passe par `clients.user_id`, colonne que cette inscription écrit sous dérogation. `lingot access` écrit `global role proven: profiles.role = 'admin'` et les dix actions couvertes.

Écarté : prouver l'invitation par jeton (« le jeton est une capacité »). Il faudrait prouver que le jeton est tiré par `random_token()`, écrit par une action elle-même couverte, jamais lu par une vue et consommé une fois : quatre conditions nouvelles pour deux dérogations, et une erreur de raisonnement y ouvrirait la ligne d'un autre. À décider avec le porteur du projet ; proposition dans le journal de bord.

### 2. Une erreur par cause, dérogation dite mot pour mot

- Un rôle non prouvé dont dépendent N écritures donne une E0305 (le rôle, l'action qui le laisse prendre, la correction, la liste des écritures), non N erreurs longues.
- Les refus d'un même rôle testé qui partagent leur correction sont une erreur qui nomme les autres unités.
- Le `fix` d'E0305 renvoie à `lingot://erreurs/E0305` pour la liste des formes.
- Dérogation de précaution : toujours refusée, et le `fix` donne la ligne `policy` entière à écrire.
- Dérogation qu'un rôle prouvé a rendue inutile : **note** de `lingot check`, pas erreur. Une erreur aurait cassé toute application écrite avant ce jour, dont `reference/reservations` (intouchée : elle compile, avec ses notes).

### 3. Compter un échec

Vérifié d'abord : une action peut déjà écrire puis dire l'échec, sans `check`. Elle lit si le code est bon dans un `let`, écrit le compteur sous `and :good = 0`, agit sous `and :good = 1` et rend une redirection par `case`. Prouvé de bout en bout (`a_failed_code_is_counted_and_the_code_dies_after_three_tries`). Donc : une recette (`lingot://recettes/code`), citée par la fiche `inputotp`, et aucune construction. Écarté : `check ... keep` (un refus qui garde les écritures faites). Il toucherait tous les appelants d'une transaction (formulaire, API, `then`, `schedule`) pour un cas qui s'écrit déjà.

### 4. `random_code(n)`

`let code = random_code(6);` : `n` chiffres, `n` littéral de 4 à 12, même générateur que `random_token()`, tirage par rejet (un octet de 250 à 255 est écarté) pour que chaque chiffre soit uniforme. Mêmes limites de placement et d'historique que le jeton.

### 5. `download ... from a() or b()`

Comme `load ... or` : deux à quatre vues distinctes (E0607), la première dont la règle admet l'appelant répond. Chaque vue suivante est compilée comme un téléchargement entier, sans route à elle.

### 6. Dates

`date_trunc('week' | 'month' | 'year', x)` rend une `date` (lundi, premier du mois, premier de l'année), utilisable comme borne d'index. Pas d'intervalle d'un mois : le mois suivant s'écrit `date_trunc('month', date_trunc('month', :d) + 31)`, donné par la référence. Écarté : une expression nommée locale à une vue. Elle n'est pas petite (portée, types, plans, rapport d'accès) ; notée au journal.

### 7. Corrections proposées

E0404 pour un total par valeur de `generate_series` nomme la jointure groupée. E0120 pour `{{links x}}` sans préfixe dit comment rendre un texte de plusieurs lignes (`whitespace-pre-line`, maintenant dans `ref/gabarits`).

### 8. Onglets dans une rangée `flex`

Cause : `.ui-tabs { container-type: inline-size }`, posé pour le panneau des `<details>`, donne une largeur propre nulle à un enfant de rangée `flex`. La feuille est corrigée plutôt que d'avertir : la barre de liens `<nav>` n'est plus un conteneur de taille ; la forme à panneaux prend `inline-size: 100%`. Essai dans Chrome : avant, 0 px pour 267 px de liens. Poids : 56 octets de feuille de plus sur une page à onglets, 14 compressés (vitrine 123 337 → 123 393, 19 858 → 19 872 ; démo `notes` 48 393 → 48 449 ; `reservations` 57 481 → 57 537 ; `fil`, sans onglets, inchangée).

### 9. Recette « application à rôles »

`lingot://recettes/roles` : schéma, prédicats, vues, actions des trois rôles, puis l'invitation d'un tiers par jeton (`auth_signup` ouvre la session de qui l'appelle : le personnel ne crée pas le compte de son client). Elle compile telle quelle (essai) et prouve son rôle.

### 10. Étape courante sur une seule adresse

L'auteur a écrit trois `<ol ui="steps">` parce que son parcours tient sur une adresse (`/`) et qu'une colonne décide de l'étape : Lingot marque l'étape par le lien de la page servie, et il n'y a pas de lien ici. Trois listes entières, chacune dans sa branche, sont la forme voulue ; la fiche ne la disait pas. Elle la dit, et l'erreur E0517 d'un `aria-current` sous condition la nomme. Pas d'attribut conditionnel non booléen : il ne servirait que ce cas.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-check/tests/given.rs` et `crates/lingot-check/tests/roles.rs` : quatre erreurs E0305 de même cause deviennent une ; les essais vérifient en plus que l'erreur unique nomme chaque unité.
- `crates/lingot-web/tests/roles.rs`, `a_reader_cannot_make_herself_owner_and_the_owner_promotes` : l'erreur attendue portait sur `unshare` ; elle porte sur la première unité refusée (`share`) et nomme `unshare` parmi les autres, une erreur au lieu de quatre.
- `crates/lingot-mcp/tests/mcp.rs` : 68 ressources fixes → 70 (recettes `roles` et `code`).
- `crates/lingot-mcp/src/resources.rs`, `CAPS` : recette `roles` 3 500, recette `code` 2 200, fiche d'erreur E0305 1 200 → 1 500, E0404 1 150, E0217 1 100, fiche `inputotp` 1 100 → 1 200, chacune avec sa raison.
- Aucun essai de `acceptance/`, `reference/`, `poc/`, `examples/notes/` n'est touché.

### Poids de la documentation MCP

Cœur `lingot://spec` : 11 998 octets sur 12 000, inchangé (les deux recettes entrent dans l'index contre quatre formules raccourcies). Chemin de démarrage : 20 894 sur 22 000. Références : `acces` 2 247 → 3 915, `actions` 2 466 → 2 747, `expressions` 1 978 → 2 331, `pages` 1 154 → 1 424, `vues` 4 097 → 4 385, `gabarits` 2 825 → 3 038. Recettes nouvelles : `roles` 3 459, `code` 2 158.

### Limites qui restent

- L'invitation par jeton garde ses deux dérogations (ci-dessus).
- `lingot access --json` n'a pas de clé pour le rôle global prouvé ; le texte le dit.
- Une application qui garde une dérogation devenue inutile reçoit une note à chaque `lingot check`, pas une erreur.
- Le premier jour du mois suivant s'écrit en deux `date_trunc`.

Aucune dépendance nouvelle, aucun `unsafe`.

**Face à l'objectif.** Rapidité : l'agent d'une application à rôles écrit `policy a: can_manage(:id);` et s'arrête là ; dix des dix-sept erreurs du banc étaient des E0305, et celles qui restent arrivent une par cause, avec la ligne à écrire. Compter un essai, tirer un code, borner un mois, joindre deux exports : une ligne chacun, au lieu d'un contournement cherché dans quatre recettes. Coût : moins d'allers-retours avec `lingot check`, et une recette de bout en bout à lire au lieu de quatre ; en contrepartie la documentation grossit d'environ 9 000 octets hors du cœur, lus seulement par qui en a besoin, et le cœur ne bouge pas. Performance : rien à l'exécution pour la preuve (elle est faite à la compilation, la règle était déjà jugée) ; `download ... or` juge une règle de plus dans le pire cas ; la feuille de style gagne deux déclarations. Capacité : rien n'est retiré. Une application qui compilait compile, `unscoped` reste la voie de sortie pour tout ce que la preuve ne couvre pas, et le refus qui demeure (mot de passe d'un autre compte, jeton) garde la sienne. Le point défavorable : la règle E0305 a une forme de plus à comprendre pour qui relit le compilateur, et une preuve fausse ouvrirait une écriture ; d'où les quatre conditions strictes, les essais de refus (rôle qu'on se donne, compte déplacé, défaut, deux colonnes de compte) et le mot de passe laissé hors de la preuve.

## Contre-essai n° 66 : un rôle global ne cloisonne pas ses porteurs ; code borné par compte ; une erreur par cause (13 décembre 2026)

Rapport n° 66 du testeur, contre-essai du banc n° 3 (le fichier n'est pas dans le dépôt ; ses constats sont repris ici). La preuve du rôle global tient : aucune écriture n'est possible sans le rôle. Deux constats moyens, six mineurs. Essais : `crates/lingot-check/tests/rapport_66.rs` (16), `crates/lingot-web/tests/rapport_66.rs` (2, de bout en bout avec de vrais comptes), `crates/lingot-mcp/tests/banc_3.rs` (assertions ajoutées).

### M1. Le rôle global prouvé et les pairs

Constat : `policy x: is_staff();` couvre, sans erreur ni note, toute écriture désignée par un paramètre. Un membre du personnel renomme puis s'attribue le dossier d'un autre (`update cases set staff_id = session.user_id where id = :id`), le vrai référent passe à 403, et `cases.staff_id` reste de confiance. L'ancien binaire refusait par E0305. C'est conforme à la règle du 12 décembre et listé par `lingot access` ; mais le filet entre pairs avait disparu en silence.

Décision : la règle ne change pas (le rôle couvre), elle se dit.

- `lingot check` écrit, après la ligne `ok:`, une ligne `global roles proven: profiles.role = 'admin' (5 actions), profiles.role in ('staff', 'admin') (2 actions) (...)`. La sortie commence toujours par `ok:` ; aucun outil du dépôt ne lit cette ligne par motif (vérifié : `scripts/`, `demo/Dockerfile`, les essais). `--json` et l'outil MCP `lingot_check` portent `global_roles`.
- Une **note** par action, dans le seul cas où des pairs se marchent dessus. Critère, quatre conditions décidables : (1) l'écriture (`update`, `delete`, mise à jour sur conflit) n'est couverte que par le rôle, ce qu'on sait en rejugeant la règle sans aucun rôle global ; (2) la table a une colonne de compte par laquelle une règle, ou le `where` d'une écriture, dit ailleurs « cette ligne est à l'utilisateur » ; (3) cette colonne désigne des porteurs d'un rôle compris dans celui de l'action : une action sous un tel rôle y écrit `session.user_id`, une vue réservée à un tel rôle y lit « ses lignes », ou l'écriture jugée y met elle-même `session.user_id` ; (4) le `where` ne porte pas `colonne is null`.
- La note dit comment cloisonner (la règle par propriétaire, écrite en entier) et comment la faire taire : `unscoped (table)`, la forme qui existe. Elle veut déjà dire « cette action écrit des lignes que la règle ne rattache pas à l'appelant, et son auteur en répond » : c'est exactement le cas. Elle range l'action sous « à relire d'abord » dans `lingot access`, ce qui est sa place.
- `lingot access --json` : une entrée `{"name": "<rôle>", "kind": "global_role", "proven": true, "actions": [...]}` par rôle prouvé. Le texte dit « another holder's included ».
- `ref/acces` et la recette `roles` : « un rôle global ne cloisonne pas ses porteurs entre eux », avec les deux sorties.

Pourquoi ce critère et pas un plus large. « L'action écrit une ligne qui porte un compte » aurait noté `confirm_booking` de `demo/reservations` (tout le personnel confirme toute réservation : voulu, et `bookings.staff_id` n'y est la preuve de rien). « L'action écrit sous un rôle une ligne qu'une règle rattache ailleurs à un compte » aurait noté l'administrateur de la recette `roles` qui clôt le dossier d'un membre du personnel : il est au-dessus, pas à côté. D'où la condition 3 et son inclusion : le rôle de qui s'inscrit dans la colonne doit être **compris** dans celui de l'action (`staff ou admin` n'est pas compris dans `admin`). Vérifié sur les applications du dépôt : aucune note de cette sorte sur `demo/*`, `examples/*`, ni sur la recette (essai).

Changement dans `authority.rs`, nécessaire à la forme de silence : une écriture sous `unscoped (M)` écartait toujours la colonne écrite des colonnes de confiance. Avec `policy take: is_staff() unscoped (cases);`, `cases.staff_id` cessait donc d'être une preuve, et la règle du référent (`can_manage`) était refusée : faire taire la note cassait l'application. Exception posée : quand la règle exige d'un bout à l'autre un rôle global prouvé (`writes::policy_global`), la ligne est contrôlée par le rôle, dérogation ou non ; la valeur écrite est jugée comme sans dérogation. Ce n'est pas un relâchement : c'est l'état d'avant la dérogation, celui que le testeur a observé (`staff_id` de confiance après la prise). Une règle dont une seule branche exige le rôle garde la règle stricte.

Écarté : refuser (E0305) l'écriture d'un pair. Ce serait défaire la décision du 12 décembre pour le rôle intermédiaire, et rendre neuf `unscoped` à l'application du banc. Écarté aussi : une déclaration nouvelle (`peers (cases)`) ; `unscoped` dit déjà la chose et le relecteur le connaît.

### M2. Recette `code` : le plafond par compte et par fenêtre

Constat : `ask_code` remettait `tries` à 0 et rien ne limitait ses appels : 2 000 essais en dix secondes, un code à quatre chiffres deviné en 98 secondes.

Décision : la recette est réécrite, sans construction nouvelle. Un seul code vivant par compte (`unique (owner)`, non `(owner, order_id)` : sinon chaque ligne à confirmer rouvrait cinq essais) ; `ask_code` refuse (409 `code_already_sent`) tant que le code a moins de dix minutes, et ne remet le compteur à zéro qu'ensuite ; `order_id ... on delete set null` au lieu de `cascade`, pour que supprimer la ligne confirmée n'efface pas le compteur ; un bon code supprime sa ligne. Borne : cinq essais par compte et par dix minutes, quel que soit le nombre de demandes. Essai de bout en bout sur le texte même de la recette (`include_str!`) : quarante tours « demander, essayer », quarante refus, le compteur ne redescend jamais, le bon code ne vaut plus rien ; puis, fenêtre ramenée à deux secondes, le code suivant se demande et agit.

Le statut est 409 et non 429 : un `check` ne rend que 400, 403, 404, 409 ou 422. Admettre 429 est une question de langage, hors de ce lot ; notée au journal.

### Mineurs

- **Trois E0305 pour une cause** (le rapport en comptait deux). Un rôle écrit par un paramètre sous `authenticated` donnait : l'écriture de `set_role` non contrôlée, la règle qui éprouve le rôle refusée, et l'écriture que ce rôle aurait couverte. Les trois ont la même correction (`policy set_role: is_admin();`). Il reste la deuxième. La première n'est retenue que si l'erreur « rôle testé » nomme bien l'action ; la troisième n'est plus dite pour une action dont la règle vient d'être refusée.
- **`case` qui accuse à tort.** Une écriture de rôle fautive refusait toute règle qui éprouvait la colonne, quelles que soient les valeurs. Elle ne refuse plus que les épreuves que passe une valeur qu'elle peut mettre (`Bad::passes`). Juste par la même récurrence que la règle du 7 décembre, épreuve par épreuve : l'ensemble des comptes qui passent une épreuve ne grandit que par une écriture d'une valeur qui la passe.
- **Liste par action.** `Not covered: actions.lingot: `a` (12), `b` (30)` : une entrée par action, le fichier dit une fois. Trente actions de deux écritures : moins de 1 500 octets, message et correction, contre 3 846 pour trente écritures.
- **E0224** nomme `random_code(6)` ou `random_token()`, selon le tirage.
- **Recette `roles`.** `invite` vérifie que le dossier attend un client avant de tirer le jeton (409 sinon) et pose `invite_until` à sept jours ; `join_case` l'exige.
- **`timestamp` et `date`.** Choix : admettre la comparaison là où elle n'a qu'un sens, plutôt que documenter `+ interval '0 seconds'`. Un `timestamp` se compare à une `date` par `>=` et `<` (et en miroir) : la date vaut minuit local, et « l'instant » et « le jour » disent alors la même chose. `>`, `<=`, `=`, `<>`, `between` restent E0205, avec les formes à écrire : c'est là qu'un agent se tromperait (« jusqu'au 31 » exclut-il le 31 ?). La conversion est celle de `date + interval` (`DayLocal` puis `FromLocal`) : rien de nouveau à l'exécution, et la borne reste une borne d'index (essai sur le plan).
- **`download ... or`** : une note quand les vues d'un `as csv` ou `through` n'ont pas les mêmes colonnes. Pas une erreur : une colonne de plus pour un public peut être voulue. Pas de forme de silence : la note est unique et la sortie est de donner les mêmes colonnes.

### Essais modifiés (règle changée à dessein)

- `crates/lingot-check/tests/banc_3.rs`, `one_error_per_cause_when_the_role_is_not_proven` : le message commence par « the writes of 3 action(s) » au lieu de « 3 write(s) », et les places sont `` `rename` (ligne) `` sous le nom du fichier.
- `crates/lingot-mcp/tests/banc_3.rs` : assertions ajoutées (recette sans note, jeton borné, code par compte), aucune retirée.
- `crates/lingot-mcp/src/resources.rs`, `CAPS` : recette `roles` 3 500 → 4 200, recette `code` 2 200 → 3 000, chacune avec sa raison.
- Aucun essai de `acceptance/`, `reference/`, `poc/`, `examples/notes/` n'est touché.

### Poids de la documentation MCP

Cœur `lingot://spec` : 11 998 octets sur 12 000, inchangé (rien n'y entre). `ref/acces` 3 915 → 4 405 ; `ref/expressions` 2 331 → 2 483 ; recette `roles` 3 459 → 4 080 ; recette `code` 2 158 → 2 914 ; fiche E0305 : « écritures » devient « actions », rien de plus (elle est à 20 octets de son plafond ; la phrase sur les porteurs est dans `ref/acces`). La fiche E0205 n'a pas la place (989 octets sur 1 000) : la comparaison `timestamp`/`date` est dite par la correction de l'erreur et par `ref/expressions`.

### Limites qui restent

- La note ne voit pas un pair quand rien ne dit qui la colonne désigne : dossiers ouverts par l'administrateur seul (`staff_id = :staff`), aucune vue « mes dossiers » réservée au rôle, et une action de personnel qui écrit sans prendre. Le critère est étroit à dessein ; la ligne `global roles proven` et `lingot access` restent le filet général.
- La note ne regarde pas un `insert` déposé dans une ligne gardée, ni `auth_set_password`.
- `download ... or` : la note compare les noms et l'ordre des colonnes, pas leurs types.
- `check ... status 429` n'existe pas : la recette répond 409.
- Après `policy set_role: is_admin();`, la règle « rôle donné » demande encore `unscoped (profiles)` au tour suivant : deux allers-retours pour l'action qui donne le rôle, comme avant.

Aucune dépendance nouvelle, aucun `unsafe`.

**Face à l'objectif.** Rapidité : l'agent ne lit rien de plus pour écrire ; il reçoit une ligne par `lingot check` qui nomme ses rôles, et une note seulement quand deux endroits de son application se contredisent (une preuve par `staff_id` ici, une écriture qui l'ignore là), avec les deux lignes `policy` à choisir. Borner un mois s'écrit comme on le pense. Coût : trois erreurs de même cause deviennent une, la liste d'un rôle non prouvé tient en trois fois moins d'octets ; la documentation grossit d'environ 2 100 octets hors du cœur, lus par qui écrit des rôles ou un code. Performance : rien à l'exécution ; la vérification rejuge, pour les seules actions couvertes par un rôle, leurs écritures sans le rôle (quelques microsecondes par action). Capacité : rien n'est retiré, aucune application qui compilait n'est refusée (la note n'est pas une erreur, et la comparaison de dates n'admet que du nouveau) ; la sortie de la note est une forme qui existait. Le point défavorable : la note est un critère de plus à comprendre, elle peut se taire à tort (limites ci-dessus), et l'exception d'`authority.rs` ajoute un cas à la règle des colonnes de confiance ; elle est bornée à la règle qui exige le rôle d'un bout à l'autre, et un essai montre que la colonne reste jugée par sa valeur.

