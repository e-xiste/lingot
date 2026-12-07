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
| getrandom | 0.4 | lingot-exec | Aléa du système pour les identifiants de session, les jetons et les sels |
| subtle | 2.6 | lingot-exec | Comparaison en temps constant |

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
- **B1, B2 : limites documentées précisément** (`docs/02`), non corrigées. **Tranche proposée**, à décider : (a) *colonnes de rôle comme colonnes d'autorité* : toute colonne (énumération, booléen, texte) lue par une règle d'accès dans une table dont une colonne identifiante est lue aussi devient suivie ; une écriture y est sûre si elle vient d'une action dont la règle contrôle la ligne par une **autre** ligne de la même table d'autorité (le propriétaire sur la ligne d'un membre) ou d'une ligne créée ; la ligne écrite liée par son propre compte (`user_id = session.user_id`) ne contrôle pas son rôle ; non sûre : la règle qui s'appuie sur le rôle est refusée, avec la même chaîne de causes. Coût : `set_my_role` devient E0305 (voulu), l'invitation qui fixe le rôle reste admise ; le rôle donné reste à borner par `check`. (b) *révocation* : une table de contenu dont une colonne identifiante a été écrite sous une règle d'appartenance (`pins.list_id` sous `is_member`) est marquée **dérivée** ; une règle d'accès qui s'appuie sur une table dérivée est refusée (« appuie-toi sur la table qui porte l'autorité »), sauf si la table dérivée porte `references` vers la ligne d'appartenance elle-même (`member_id references members(id) on delete cascade`) : le retrait du membre supprime alors l'épingle, par cascade. C'est la voie la plus simple pour que la révocation se propage sans mécanisme nouveau. (c) `lingot access` : une ligne `review first` pour chaque écriture d'une colonne de rôle et chaque table dérivée lue par une règle, en attendant (a) et (b). (Tranche (a) faite le même jour sous une forme plus stricte : « Colonnes de rôle » ci-dessous ; (b) et (c) restent à décider.)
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

Non fait : l'autorité dérivée (tranche (b)) ; une épreuve écrite dans un `check` du corps d'une action n'est pas lue ; un rôle donné survit au retrait du rôle de celui qui l'a donné ; un administrateur ne donne un rôle qu'il ne passe pas qu'avec `unscoped` ; la correction n'est pas toujours applicable telle quelle quand l'épreuve compare un paramètre (`d.shape = :s`) : elle propose alors de déplacer l'écriture.
