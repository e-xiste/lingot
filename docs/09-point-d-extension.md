# Point d'extension serveur : étude, prototype et livraison

10 décembre 2026. Étude de conception appuyée sur un prototype, puis première livraison le même jour. La section qui suit dit ce qui est livré et ce qui a changé depuis le prototype ; le reste du document est l'étude, gardée telle qu'elle a été écrite, corrigée là où la livraison la contredit. La section « Plan des tranches » dit ce qui reste.

## Livraison du 10 décembre 2026

**Décisions prises par le porteur du projet** (questions de la fin de ce document) :

1. La forme : un langage compilé en WebAssembly (Rust d'abord), exécuté en bac à sable, sans accès au réseau, au disque ni à la base.
2. Le moteur : `wasmi` d'abord. `wasmtime` reste la voie de sortie si une application bute sur le calcul lourd (mesure : un flux CSV de 500 lignes est 25 à 30 fois plus lent qu'en natif sous `wasmi`, 2 à 3 fois sous `wasmtime`, qui coûte +10,3 Mo de binaire et 3 min 41 s de compilation).
3. La chaîne Rust et la cible `wasm32-unknown-unknown` vivent sur la machine de l'agent qui écrit l'application. Le `.wasm` est un artefact de l'application ; `lingot check` enregistre son empreinte, `lingot serve` la vérifie.
4. Pas d'appel depuis une vue dans cette tranche.

**Ce qui a changé depuis le prototype.**

- **L'appel ne retient plus le fil d'écriture** quand ses arguments ne dépendent que de l'entrée de l'action (paramètres, constantes, `session.user_id`, calculs sur eux, résultat d'un appel fait lui-même avant). Le serveur fait ces appels avant d'ouvrir la transaction, sur un fil de calcul, un par cœur au plus. Dans la transaction, l'instruction réévalue ses arguments et prend le résultat préparé s'ils sont les mêmes : le module étant une fonction pure, c'est le résultat qu'un appel sur place aurait rendu. Un échec préparé (borne, piège) n'est rendu que si l'action atteint l'instruction : l'ordre des `check` et des codes est celui d'avant. Rien n'est préparé pour un appelant que la règle refuse d'avance (anonyme sur une action `authenticated`), ni au-delà d'un `check` de l'entrée qui échoue.
- **Les autres appels restent dans la transaction** (un argument vient d'une lecture, de `now()`, d'un appel fait dans la transaction ; action planifiée ; suite d'un effet). C'est la limite documentée, et elle est bornée : voir le point suivant. `lingot explain <app> <action>` dit, pour chaque appel, « before the transaction » ou « in the transaction ».
- **Le carburant se compte par action**, plus par appel : 100 millions d'unités pour les appels faits avant la transaction, autant pour ceux faits dedans. Le prototype donnait 100 millions à chaque appel : une action de dix appels pouvait retenir le fil d'écriture dix fois plus longtemps. Désormais une action préparée le retient au plus un budget (75 à 80 ms mesurés dans une boucle serrée), une action non préparée au plus deux. Le compte est le même que l'appel ait été préparé ou non : l'issue d'une action n'en dépend pas.
- **Empreinte enregistrée et vérifiée** : `ext/modules.lock`, écrit par `lingot check` et par l'outil `lingot_check`, contrôlé par `lingot serve` (E0554, avec position, message et correction). Un module remplacé après la vérification arrête le démarrage, avant l'ouverture de la base.
- **Bornes éprouvées par des tests**, à l'exécution et par HTTP : boucle sans fin, mémoire qui gonfle, récursion sans fin, résultat d'un octet de trop, panique, lecture hors mémoire, division par zéro, `json` invalide ou trop long, module absent, signature qui ne correspond pas, module altéré après `check`, module tronqué. Le serveur reste vivant, l'action est refusée par un code et défaite.
- **Documentation pour agents** : recettes MCP `extensions` (déclarer, appeler, bornes, où l'appel s'exécute) et `extensions-module` (écrire le module en Rust), cinq fiches d'erreur, renvoi dans la spécification servie ; page « Le langage » du site.

**Mesures de la correction.** Binaire optimisé, machine de développement à 8 cœurs, chargée par d'autres travaux pendant la mesure. Quatre clients appellent en boucle un module lent (`spin`, 8 millions de tours, 65 à 75 ms par appel) pendant que quatre autres font une écriture simple (une insertion, validation durable). « Avant » : le même binaire avec la préparation désactivée, soit le comportement du prototype.

| Écritures simples, pendant 10 s | Débit | Médiane | 95e centile | 99e centile | Appels lents aboutis |
|---|---|---|---|---|---|
| Sans module lent | 484 à 550 par seconde | 6,8 à 7,6 ms | 9,6 à 12,4 ms | 14 à 16 ms | aucun |
| Avant : appel sur le fil d'écriture | 16 par seconde | 260 ms | 273 ms | 280 ms | 15,6 par seconde |
| Après : appel avant la transaction | 472 à 473 par seconde | 7,7 à 7,8 ms | 12,9 ms | 16 à 17,7 ms | 49,5 à 52,1 par seconde |
| Témoin, après : argument lu dans une table (appel dans la transaction) | 15 par seconde | 264 ms | 289 à 326 ms | 292 à 375 ms | 14,8 à 15,2 par seconde |

Lecture : un module lent appelé avec les paramètres de l'action ne coûte plus rien aux autres écritures (473 contre 484 par seconde sans lui), et les appels lents eux-mêmes passent trois fois plus vite, puisqu'ils se font en parallèle. Le témoin montre la limite qui reste.

**Limites de cette livraison.**

- Un appel dont un argument vient d'une lecture retient encore le fil d'écriture, au plus un budget de carburant par action (deux pour une action planifiée ou la suite d'un effet). Contournement pour l'agent : passer la valeur en paramètre de l'action quand l'appelant la connaît, ou garder le calcul court.
- Les appels faits avant la transaction n'ont pas de limite de débit par client : ils sont bornés par le carburant et par un appel par cœur à la fois. Une action à règle calculée (`policy a: <expr>`) prépare ses appels avant que la règle soit jugée.
- Bornes fixes, non réglables par l'application. Pas de kit : la colle du module (une quinzaine de lignes, dans la recette `extensions-module`) est recopiée par l'agent.
- 65 536 octets par résultat `json`, 1 Mio par `text` ; ni `file` ni octets ; pas d'appel dans une vue.
- La cause d'une panique reste muette (`unreachable`).
- L'empreinte est vérifiée au démarrage de `lingot serve`, pas consignée au journal des actions.
- Non éprouvé : un agent neuf avec la seule documentation MCP ; une attaque du testeur ; le déterminisme entre architectures.

## Le besoin

Lingot décrit une application par des déclarations : schéma, vues SQL, actions transactionnelles, effets. Les applications visées (un portail d'annonces alimenté par des flux partenaires, un atelier d'évaluation) sont pour moitié du code métier impératif que ces déclarations ne décrivent pas : moteurs de calcul, transformation de flux XML et CSV, règles de tarification, génération de documents. Aujourd'hui, un agent qui en a besoin est bloqué.

L'objectif : qu'il ne le soit plus, sans perdre ce qui fait la thèse. Accès refusé par défaut, vérification à la compilation, transactions, budget, journal rejouable.

## Recommandation

**Des fonctions typées en WebAssembly, exécutées en bac à sable par l'interpréteur `wasmi`, déclarées dans la source par `extern function` et appelées depuis une action.**

Raison principale : c'est la seule forme qui donne à l'agent un vrai langage et ses bibliothèques (Rust, qu'il connaît) **et** garde les cinq garanties sans les affaiblir. Le module n'a aucune capacité : ni base, ni horloge, ni fichier, ni réseau. Tout ce qui lit ou écrit reste dans la source Lingot, sous ses règles d'accès, donc `lingot access` dit toujours vrai. Les autres formes cèdent chacune une garantie de fond :

- le Rust natif cède le bac à sable et le binaire unique ;
- le service externe cède la transaction et le rejeu ;
- un langage embarqué cède la vérification des types à la compilation, ou l'écosystème.

Le prix : l'interpréteur retenu est 25 à 30 fois plus lent que le même code natif (mesuré plus bas), et l'agent doit disposer de la chaîne Rust avec la cible `wasm32-unknown-unknown`.

## Comparaison des formes

### D'abord, face à l'objectif

Les quatre points de la boussole : rapidité de développement pour l'agent, coût de développement, performance de l'application, capacité (l'agent reste-t-il bloqué ?).

| Forme | Rapidité de développement | Coût de développement | Performance de l'application | Capacité |
|---|---|---|---|---|
| **(a) WebAssembly en bac à sable** (recommandée) | Boucle mesurée : test natif du code métier 0,25 s, module reconstruit en 0,6 s, `lingot check` en 10 à 30 ms. Une ligne de déclaration par fonction, une dizaine de lignes de colle par fonction tant que le kit n'existe pas | Rust et ses crates, déjà connus de l'agent. À apprendre : un tableau de cinq types. Chaîne Rust requise sur le poste de l'agent, pas sur le serveur | Appel court : 9 à 12 µs. Calcul long : 25 à 30 fois plus lent que le natif. Binaire : +1,5 Mo | Tout calcul pur. Reste bloqué tant que les tranches 3 et 4 ne sont pas livrées : fichier en entrée ou en sortie, documents de plus de 64 Kio, appel dans une vue |
| **(b) Rust natif lié au binaire** | Boucle longue : la compilation complète de Lingot prend 5 min 04 s à froid en mode optimisé ; chaque application porte tout le code de Lingot | Rust connu, mais il faut apprendre les API internes de Lingot (exécuteur, valeurs, transaction), qui n'ont aucune stabilité | Maximale : un appel de fonction | Tout, y compris ce qu'on ne veut pas : entrées-sorties cachées, `unsafe`, lecture de la base hors règles |
| **(c) Service externe par les effets HTTP** | Deux projets, deux déploiements. Le résultat revient après la validation, par une suite `then` : chaque calcul devient une machine à états | Langage au choix de l'agent. Coût caché : hébergement, secret, supervision et versions d'un second service | Un aller-retour réseau par calcul (millisecondes au mieux), 8 appels de front par défaut | Bloqué pour tout calcul dont l'action a besoin avant de valider (un prix, un score, un contrôle) et pour toute réponse de plus de 64 Kio |
| **(d) Langage embarqué** (JavaScript, Lua, Rhai, Starlark) | La boucle la plus courte : pas de compilation. Mais une faute de type n'apparaît qu'à l'exécution | JavaScript est connu ; Rhai et Starlark sont à apprendre, avec peu d'exemples dans les données d'entraînement. Pas de bibliothèques : un analyseur XML ou un générateur de PDF est à écrire ou à empaqueter à la main | Interpréteur de langage dynamique : plus lent que WebAssembly interprété sur du calcul (non mesuré ici) | Calcul pur, sans écosystème : l'agent reste bloqué dès qu'il faut un format non trivial |

### Ensuite, critère par critère

| Critère | (a) WebAssembly | (b) Rust natif | (c) Service externe | (d) Langage embarqué |
|---|---|---|---|---|
| Ce que l'agent écrit | Une crate Rust ordinaire, testable par `cargo test`, plus une ligne `extern function` par fonction | Une crate liée aux crates de Lingot, plus un point d'enregistrement | Un service HTTP complet, un `effect`, deux actions de suite | Un fichier de script, plus une déclaration |
| Règles d'accès | Intactes : le module ne lit ni n'écrit rien | Perdues : le code natif peut ouvrir la base | Intactes côté Lingot ; le service a ses propres accès, hors rapport | Intactes si l'hôte n'expose rien |
| Transaction | L'appel est dans la transaction ; un échec défait l'action (prouvé) | Dans la transaction ; une panique arrête le serveur (`panic = "abort"`) | Hors transaction par construction : l'effet part après la validation | Dans la transaction |
| Budget | Carburant, mémoire et taille du résultat, comptés de façon déterministe (prouvé) | Aucun : une boucle sans fin tient le fil d'écriture pour toujours | Délai d'appel de 10 s, reprises | Selon le moteur : compteur d'opérations pour Rhai et Starlark, plafond mémoire pour QuickJS ; à vérifier pour Boa |
| Rejeu du journal | Possible : même module, mêmes arguments, même résultat | Possible seulement si le code est déterministe, ce que rien ne contrôle | Impossible : la réponse d'un tiers ne se rejoue pas | Possible si l'hôte retire horloge et aléa |
| Un seul binaire | Oui : le binaire générique, et un fichier `.wasm` dans le dossier de l'application, comme un gabarit | Non : un binaire par application, à reconstruire à chaque version de Lingot | Non : un second service | Oui |
| Sécurité | Bac à sable ; un module hostile ne peut que consommer son budget | Aucune barrière | Surface réseau en plus | Bac à sable, de qualité variable selon le moteur |
| Vérification à la compilation | Exports et types contrôlés contre la déclaration (E0550 à E0553) | Par le compilateur Rust, la plus forte | Aucune : le contrat est une URL | Le nom de la fonction au mieux ; les types à l'exécution |
| Visibilité pour le relecteur | `lingot access` liste les modules, leur empreinte, leurs fonctions, les actions qui les appellent | Rien n'est visible : tout le binaire sort du périmètre | Les effets sont listés ; ce que fait le service ne l'est pas | Le script est lisible, ses appels listables |

### (a) Les moteurs WebAssembly

Versions relevées sur crates.io le 10 décembre 2026. Mesures sur la machine de développement, mode optimisé avec le profil du dépôt (`lto = "fat"`, `codegen-units = 1`, `panic = "abort"`), sur le module de l'exemple (29,6 Ko). Chaque appel crée une instance neuve.

| Moteur | Version | Nature | Poids ajouté au binaire | Compilation à froid | Appel court (`quote`) | Flux de 500 lignes (`parse_feed`) | Boucle, 10⁹ unités de carburant |
|---|---|---|---|---|---|---|---|
| `wasmi`, boucle portable (retenu) | 2.0.5 | Interpréteur, Rust pur ; 16 entrées nouvelles dans `Cargo.lock` | +1,5 Mo | 37 s | 8 à 14 µs | 7,8 à 10 ms | 0,7 à 0,9 s |
| `wasmi`, appels terminaux | 2.0.5 | Le même, autre boucle d'interprétation | +1,5 Mo | 43 s | 9 à 29 µs | 3,6 à 9 ms | 0,3 à 0,95 s |
| `wasmtime`, Cranelift | 47.0.4 | Compilateur à la volée | +10,3 Mo | 3 min 41 s (309 s de processeur) | 25 à 43 µs | 0,6 à 0,9 ms | arrêt en 62 ms |

Lecture de ces mesures :

- Poids ajouté : taille du binaire d'essai moins celle d'un binaire vide (375 368 octets). Dans `lingot`, `wasmi` et l'hôte ajoutent 1 555 424 octets.
- Le même code en natif, pour repère : `feed_to_json` sur 500 lignes en 0,31 à 0,33 ms, `stay_price` en 4 ns. `wasmi` est donc 25 à 30 fois plus lent que le natif sur le flux, `wasmtime` 2 à 3 fois.
- Un appel court coûte surtout la création de l'instance, pas le calcul : 9 à 12 µs pour `wasmi`, 25 à 43 µs pour `wasmtime`.
- `wasmtime` compile le module au chargement : 55 à 120 ms, contre 1 ms pour `wasmi`. Ce temps se paie à chaque `lingot check`, donc dans la boucle de l'agent, sauf à tenir un cache sur disque.
- Boucle d'interprétation par appels terminaux : mesures très dispersées d'une exécution à l'autre (0,3 à 0,95 s pour la même boucle), et débordement de pile en profil `dev`. Elle n'est pas retenue.
- `wasmtime`, colonne de la boucle : le moteur arrête la boucle en 62 ms avec une erreur que mon banc d'essai ne distingue pas d'un piège. Le chiffre ne se compare pas aux deux autres.
- Les mesures varient de 20 à 50 % selon la charge de la machine, partagée avec d'autres agents pendant les essais. Les fourchettes donnent les extrêmes observés sur deux à quatre exécutions.

Autres moteurs, écartés sans mesure :

- `wasmer` 7.6.0 : même classe que `wasmtime` (compilateur), sans avantage ici.
- `tinywasm` 0.12.0-beta.1 : interpréteur encore en version bêta.
- `wasm3` 0.3.1 : liaison vers une bibliothèque C, contre « Rust pur » et sans maintenance active.

**Choix : `wasmi` avec la boucle portable.** Raisons :

- peu de poids et peu de dépendances, ce qui suit la règle du dépôt ;
- le carburant est compté de la même façon sur toute machine, donc la borne est rejouable ;
- la fonctionnalité `deterministic` rend les NaN canoniques.

**Un défaut trouvé pendant le prototype.** Sans la fonctionnalité `portable-dispatch`, `wasmi` enchaîne ses instructions par des appels terminaux que LLVM n'est pas tenu d'optimiser. En profil `dev`, une boucle sans fin du module a débordé la pile du processus hôte : arrêt du serveur, exactement ce que le bac à sable doit empêcher. La fonctionnalité `auto-dispatch` (par défaut) retombe sur la boucle portable quand le profil n'optimise pas, mais elle repose encore sur une optimisation non garantie en mode optimisé. Le prototype impose donc `portable-dispatch`, et paie l'écart de vitesse du tableau.

**Sûreté de `wasmi`.** Son code contient de l'`unsafe` (307 occurrences dans `wasmi/src`). Le bac à sable repose donc sur sa qualité, pas sur le seul compilateur Rust. Il est employé en production par des chaînes de blocs, et a été audité ; ces deux points viennent de ma mémoire et restent à vérifier avant la livraison.

**La porte reste ouverte vers `wasmtime`.** La convention d'appel du prototype n'emploie rien de propre à `wasmi`. Si une application montre un calcul lourd, un second moteur peut s'ajouter derrière une option de compilation, sans changer une ligne de source Lingot ni un module.

### (b) Rust natif : ce que ça coûterait vraiment

- `lingot build` aurait besoin des sources de Lingot et de toute la chaîne Rust sur le poste de l'agent. Mesuré : 5 min 04 s pour compiler `lingot` à froid en mode optimisé. Une compilation incrémentale en profil `dev` serait plus courte, mais le binaire `dev` pèse 245 Mo et n'est pas celui qu'on déploie.
- Les API internes (plans, valeurs, transaction) deviendraient un contrat public à tenir stable.
- Le profil du dépôt arrête le processus sur une panique (`panic = "abort"`) : une faute du code métier arrête le serveur de tous les utilisateurs.
- `lingot access` ne pourrait plus rien promettre : du code natif peut tout faire.

C'est la forme la plus rapide à l'exécution et la plus chère sur les trois autres points. À garder en réserve pour un besoin que le bac à sable ne peut pas servir, pas comme premier point d'extension.

### (c) Service externe : ce que ça donne aujourd'hui, ce qui manque

Ce qui existe : `effect` déclare un appel HTTP, `perform` l'inscrit dans la transaction, la file le livre après la validation avec reprises, et la suite `then` reçoit `response.status`, `response.body` (65 536 octets au plus) ou `response.json`.

Ce que ça donne : un service de transformation de flux se branche dès aujourd'hui (l'effet va chercher le flux, la suite l'insère par `json_each`). C'est la bonne forme quand le code existe déjà ailleurs, ou quand il lui faut ce qu'un bac à sable interdit : réseau, processeur graphique, binaire tiers.

Ce qui manque pour en faire le point d'extension :

- **pas de réponse dans l'action** : un prix calculé par un service n'est connu qu'après la validation, donc l'action ne peut ni le contrôler ni l'écrire dans la même transaction ;
- le corps envoyé est du JSON seulement, et la réponse est bornée à 64 Kio ;
- le rejeu est impossible, et un second service est à héberger, sécuriser et surveiller.

### (d) Langages embarqués

| Moteur | Version | Langage | Connu des agents | Remarques |
|---|---|---|---|---|
| `boa_engine` | 0.22.0 | JavaScript, Rust pur | Oui | Lourd ; bornes de boucle et de récursion, plafond mémoire à vérifier |
| `rquickjs` | 0.15.0 | JavaScript, liaison vers QuickJS (C) | Oui | Plafond mémoire et interruption ; dépendance C |
| `mlua` | 0.12.3 | Lua, liaison C | Assez | Dépendance C |
| `piccolo` | 0.3.3 | Lua, Rust pur | Assez | Jeune |
| `rhai` | 1.27.0 | Rhai, Rust pur | Peu | Langage propre au moteur, à apprendre |
| `starlark` | 0.14.3 | Starlark (proche de Python), Rust pur | Assez | Déterministe par conception ; ni récursion ni boucle `while` par défaut |

Aucun n'a été mesuré ici.

Le coût d'apprentissage, honnêtement : un agent écrit du JavaScript sans documentation, et la boucle sans compilation serait la plus courte de toutes. Rhai et Starlark coûtent des tokens de documentation à chaque session et produisent plus de fautes. Mais aucun de ces langages ne règle le fond du besoin : un flux XML, un PDF ou un tableur demandent une bibliothèque, et un script embarqué n'a pas de gestionnaire de paquets. L'agent écrirait à la main ce que le principe 10 de la vision demande de prendre tout fait.

WebAssembly couvre d'ailleurs ce cas : un agent qui préfère JavaScript peut compiler son script en module (QuickJS compilé en WebAssembly, AssemblyScript). Piste non essayée, notée au plan.

## Syntaxe proposée

### Déclaration

```lingot
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";
```

- Le module est un fichier de `ext/`, à côté de `lingot.toml`. Son nom est simple : minuscules, chiffres, `_`, `-`, puis `.wasm`. Jamais un chemin.
- Types admis, en paramètre et en résultat : `int`, `decimal(s)`, `bool`, `text`, `json`.
- Types refusés (E0552) : `id` (un module ne nomme jamais une ligne), `file`, `date`, `timestamp`, énumérations. Pas de valeur par défaut.
- Le nom partage l'espace des fonctions et des prédicats (E0207).

### Appel

```lingot
let total = quote(:base, :nights, :guests, :season);
```

- **Une seule place** : toute la valeur d'un `let` d'une action. Partout ailleurs (vue, condition, `values`, intérieur d'une expression), c'est une E0553 dont la correction montre la forme.
- Les arguments sont des expressions sans lecture de table : paramètres, variables `let`, littéraux, calculs.
- Un argument `null` donne `null`, sans appel.
- Un résultat `text` ou `json` peut être `null`. Un nombre ou un booléen ne l'est que si un argument peut l'être.
- Un résultat `json` passe le même contrôle qu'un `json` reçu d'un appelant : valide, sans clé en double, 65 536 octets au plus.

C'est le choix le plus strict : un appel par instruction, jamais un appel par ligne. Il suit la règle déjà posée pour `random_token()`.

### Convention d'appel

| Type Lingot | Paramètre WebAssembly | Résultat WebAssembly |
|---|---|---|
| `int`, `decimal(s)` | `i64` (le décimal mis à l'échelle) | `i64` |
| `bool` | `i32` (0 ou 1) | `i32` |
| `text`, `json` | `i32` adresse, `i32` longueur | `i64` : adresse << 32 \| longueur ; adresse 0 pour `null` |

Le module exporte `memory`, et `lingot_alloc(i32) -> i32` dès qu'une fonction reçoit un `text` ou un `json`. Il n'importe rien.

Le Component Model (WIT) donnerait cette convention toute faite, mais `wasmi` ne le porte pas et `wasmtime` le paie en poids. Une convention de quarante lignes, cachée par un kit, coûte moins.

### Codes d'erreur

| Code | Cas | Ce que la correction propose |
|---|---|---|
| E0550 | Module absent, nom qui est un chemin, fichier invalide, module qui importe quelque chose, fonction de démarrage, mémoire non exportée, plus de 16 Mio | La commande de construction ; les modules présents ; la cible à employer ; « un appel extérieur est un `effect` » |
| E0551 | Fonction non exportée, ou exportée avec d'autres types ; `lingot_alloc` absent | Les fonctions que le module exporte ; la signature Rust exacte à écrire |
| E0552 | Type qui ne passe pas la frontière, valeur par défaut | Par type : quoi passer à la place |
| E0553 | Appel mal placé, nombre ou type d'arguments, argument qui lit une table | La forme `let v = f(...);` avec les vrais noms et types |

Exemple de message :

```
app.lingot:30:17: error[E0551]: module `ext/tarifs.wasm` exports `quote` as `(i64, i64, i64, i32, i32) -> (i64)`, and the declaration needs `(i64, i64) -> (i32)`
  fix: make both sides agree: the declared types give `#[unsafe(no_mangle)] pub extern "C" fn quote(base_cents: i64, nights: i64) -> i32` (...); then rebuild the module
```

### Codes rendus à l'exécution

| Issue | Code de l'action | Statut |
|---|---|---|
| Carburant, mémoire ou taille du résultat au-delà de la borne | `too_costly` | 400 |
| Piège du module : panique, accès hors mémoire, division par zéro | `extension_failed` | 500 |
| Résultat qui n'a pas le type déclaré (UTF-8 ou JSON invalide) | `extension_failed` | 500 |

Vérifié par HTTP sur le binaire optimisé, routes d'API de l'exemple : boucle sans fin, 400 `too_costly` en 0,1 à 0,3 s ; allocation sans fin, 400 `too_costly` ; panique, 500 `extension_failed`, cause dans le journal du serveur ; aucune ligne écrite dans les trois cas. Le chemin d'un formulaire HTML (303 et message) n'a pas été éprouvé avec ces deux codes.

Dans les trois cas l'action est défaite. La cause détaillée va sur la sortie d'erreur du serveur, pour l'opérateur ; l'appelant ne reçoit que le code.

`too_costly` est le code du budget de lecture : un appelant voit la même chose, que l'action ait trop lu ou trop calculé.

## Garanties

| Garantie | Comment elle tient | Preuve dans le prototype |
|---|---|---|
| Accès refusé par défaut | Le module n'a aucun import. Il reçoit des valeurs que l'action a lues sous sa règle, et rend une valeur que l'action écrit sous sa règle | `a_module_that_imports_anything_is_refused` ; E0550 |
| Vérification à la compilation | `lingot check` charge le module, valide tout son code, compare chaque export à sa déclaration | `crates/lingot-check/tests/extern.rs`, 14 tests |
| Transaction | L'appel a lieu dans la transaction de l'action, ou juste avant elle quand ses arguments ne dépendent que de l'entrée (livraison). Tout échec rend un code et défait l'action | `fuel_memory_and_a_panic_each_undo_the_action` : la base est, octet pour octet, celle d'avant |
| Budget | Par action (livraison ; par appel dans le prototype) : 100 millions d'unités de carburant de chaque côté de la transaction ; par appel : 32 Mio de mémoire, 1 Mio de résultat. Les unités `operator` y sont soumises aussi : la borne protège le processus | `an_endless_loop_runs_out_of_fuel`, `endless_allocation_hits_the_memory_bound`, `a_result_over_the_bound_is_refused` |
| Rejeu | Pas d'horloge, pas d'aléa, pas d'état : chaque appel reçoit une instance neuve. NaN canoniques. Tout le code est traduit au chargement, donc le carburant d'un appel ne dépend pas des précédents | `the_same_call_spends_the_same_fuel` (même machine seulement) |
| Un binaire | Le binaire `lingot` reste générique. L'application gagne un fichier dans `ext/` | L'exemple tourne avec le binaire du dépôt |
| Visibilité | `lingot access` ouvre sur la liste des modules ; chaque action porte une ligne `extension:` ; `lingot explain` montre l'appel | `the_review_report_shows_where_the_application_leaves_the_verified_source` |

Ce que voit le relecteur, en tête de `lingot access` :

```
extension modules (code outside the verified source; sandboxed: no I/O, no state between calls, bounded fuel and memory)
  ext/tarifs.wasm: 29618 bytes, sha256 2372737921595c6f…
    quote(base_cents int, nights int, guests int, season text) returns int, at most 100000000 fuel and 32 MiB per call; called by: quote_stay
    parse_feed(csv text) returns json, at most 100000000 fuel and 32 MiB per call; called by: import_feed
```

Et sous chaque action : `extension: quote from ext/tarifs.wasm (code outside the verified source, sandboxed)`.

Ce que le relecteur ne voit pas : ce que le module calcule. Il sait en revanche, sans lire le module, ce qu'il ne peut pas faire.

## Les trois cas d'usage

### (i) Calcul pur dans une action : une tarification à règles

Dans le prototype (`examples/extension/`).

Source Lingot :

```lingot
extern function quote(base_cents int, nights int, guests int, season text) returns int
  from "tarifs.wasm";

action quote_stay(listing_id id, nights int, guests int) as
begin
  let base = select l.base_cents from listings l
             where l.id = :listing_id and l.owner = session.user_id;
  let season = select l.season from listings l
               where l.id = :listing_id and l.owner = session.user_id;
  check :base is not null else 'unknown_listing' status 404;
  let total = quote(coalesce(:base, 0), :nights, :guests, coalesce(:season, 'mid'));
  check :total >= 0 else 'out_of_range';
  let quote_id = insert into quotes (listing_id, nights, guests, total_cents)
                 values (:listing_id, :nights, :guests, :total) returning id;
  return :quote_id as id, :total as total_cents;
end;
policy quote_stay: authenticated;
```

Code d'extension (`examples/extension/guest/src/lib.rs`) : une fonction Rust ordinaire, testée par `cargo test` sans WebAssembly, et sa façade exportée.

```rust
pub fn stay_price(base_cents: i64, nights: i64, guests: i64, season: &str) -> Option<i64> {
    if !(1..=365).contains(&nights) || !(1..=12).contains(&guests) { return None; }
    let night = match season {
        "high" => base_cents * 140 / 100,
        "mid" => base_cents,
        "low" => base_cents * 85 / 100,
        _ => return None,
    };
    let extra = (guests - 2).max(0) * night * 12 / 100;
    let discount = match nights { 28.. => 20, 7.. => 10, 3.. => 5, _ => 0 };
    let cleaning = if nights >= 7 { 0 } else { 4_500 };
    Some(((night + extra) * nights * (100 - discount) / 100 + cleaning) / 10 * 10)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn quote(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64 {
    let season = unsafe { abi::text(season_ptr, season_len) };
    stay_price(base_cents, nights, guests, &season).unwrap_or(-1)
}
```

Une gêne relevée : après `check :base is not null`, le typage tient encore `:base` pour possiblement nul, d'où les `coalesce`. Le défaut précède ce prototype et vaut pour tout `let ... = select`.

### (ii) Transformation de flux : un CSV ou un XML de partenaire devient des lignes

Dans le prototype pour le CSV reçu en paramètre ; vérifié à la compilation pour le flux reçu par un effet.

Le module transforme le texte en document JSON ; l'insertion est un `json_each` ordinaire, avec ses règles (E0409, mise à jour sur conflit, 10 000 éléments au plus). Le module ne touche pas à la base.

```lingot
extern function parse_feed(csv text) returns json from "tarifs.wasm";

effect fetch_feed() as
  get "https://partner.example/feed.csv"
  then feed_received(body => response.body);

action pull() as begin perform fetch_feed(); end;
policy pull: operator;
schedule pull every interval '1 hour';

action feed_received(body text = null) as
begin
  let doc = parse_feed(:body);
  check :doc is not null else 'bad_feed';
  insert into offers (reference, title, base_cents)
    select coalesce(json_text(e.value, '/reference'), ''),
           coalesce(json_text(e.value, '/title'), ''),
           coalesce(json_int(e.value, '/base_cents'), 0)
    from json_each(:doc, '') e
    on conflict (reference) do update set title = excluded.title, base_cents = excluded.base_cents;
end;
policy feed_received: operator;
```

Cette source compile aujourd'hui (`a_feed_fetched_by_an_effect_is_parsed_by_the_module`). L'exemple l'exécute dans sa variante à paramètre (`import_feed(csv text)`).

Code d'extension : un lecteur CSV de quarante lignes dans l'exemple (`csv_rows`, `feed_to_json`). Pour du XML, la crate `quick-xml` se compile pour la cible et tourne dans le bac à sable :

- essai hors dépôt, `quick-xml` 0.42.0 : module de 47 322 octets, construit en 1,6 s une fois la crate compilée ;
- 500 éléments `<listing>` (62 767 octets en entrée, 42 231 en sortie) : 65,3 millions d'unités de carburant, 22 ms ;
- la borne par défaut (100 millions) laisse donc passer environ 750 éléments par appel ;
- l'essai n'est pas dans le dépôt : il aurait ajouté un second module binaire et une dépendance à l'exemple. Il reste à refaire dans la tranche 3.

**Ce qui manque pour un vrai flux** (tranche 3) :

- `response.body` et un `json` sont bornés à 65 536 octets, soit quelques centaines d'annonces ;
- un flux envoyé comme fichier ne peut pas être passé au module (`file` ne passe pas la frontière) ;
- un flux de plusieurs dizaines de mégaoctets demande une lecture par morceaux, reprise par `in batches`.

### (iii) Génération d'un document rangé au stockage d'objets

Sur le papier seulement. Deux constructions manquent, notées ici comme propositions.

```lingot
extern function invoice_pdf(invoice json) returns bytes from "documents.wasm";

view invoice_data(invoice_id id) returns one as
  select i.number, i.issued_on, i.total_cents,
         array(select l.label, l.quantity, l.amount_cents
               from invoice_lines l where l.invoice_id = i.id order by l.position) as lines
  from invoices i where i.id = :invoice_id and i.owner = session.user_id;
policy invoice_data: authenticated;

action render_invoice(invoice_id id) as
begin
  -- Proposition 1 : les lignes d'une vue, sous sa règle d'accès, en `json`.
  let data = invoice_data(invoice_id => :invoice_id);
  check :data is not null else 'unknown_invoice' status 404;
  let pdf = invoice_pdf(:data);
  -- Proposition 2 : des octets rendus par un module deviennent un `file`.
  update invoices set document = file(:pdf, 'facture.pdf', 'application/pdf')
    where id = :invoice_id and owner = session.user_id;
end;
policy render_invoice: authenticated;
```

- **Proposition 1, `let x = <vue>(...)`.** Le module reçoit ce que l'API rendrait pour cette vue : la donnée passe par une vue déclarée, donc par sa règle. C'est le principe retenu le 10 décembre pour les modules client.
- **Proposition 2, type `bytes` et `file(octets, nom, type)`.** Un résultat binaire ne vit que le temps de l'action et ne se range que dans une colonne `file`, donc au magasin d'objets, avec ses quotas.

Code d'extension : une crate de génération de PDF en Rust pur compilée pour la cible. Non essayé.

## Mesures

Machine de développement, mode optimisé. Les commandes sont dans les tests marqués `#[ignore]` (`crates/lingot-ext/tests/host.rs`, `crates/lingot-exec/tests/extension.rs`).

| Mesure | Valeur |
|---|---|
| Binaire `lingot` avant | 11 231 840 octets |
| Binaire `lingot` après | 12 787 264 octets (+1,5 Mo) |
| Compilation de `lingot` à froid, mode optimisé | 5 min 04 s avant ; `wasmi` seul ajoute 37 s dans un projet vide |
| Module de l'exemple | 29 618 octets ; construit en 0,6 s ; tests natifs en 0,25 s |
| Chargement et validation du module | 1 ms |
| `lingot check` de l'exemple | 10 à 30 ms |
| Appel court (`quote`, instance neuve, un `text` en argument) | 9 à 12 µs, soit 80 000 à 110 000 appels par seconde sur un fil |
| Action complète `quote_stay` (deux lectures, un appel, une insertion, journal), sans `fsync` | 58 µs, soit 17 000 actions par seconde sur le fil d'écriture |
| `parse_feed`, 500 lignes de CSV (20 Ko) | 7,7 à 10 ms, 46,7 millions d'unités de carburant |
| Action `import_feed` de ces 500 lignes, validation durable | 43 ms |
| Débit du carburant | 1,1 à 1,3 milliard d'unités par seconde dans une boucle serrée ; environ 5 milliards dans du code qui appelle beaucoup de fonctions |
| Borne par défaut, 100 millions d'unités | 20 à 90 ms d'un cœur selon le code |

Trois enseignements :

- **La pile du module domine le coût d'un appel court.** Une crate Rust réserve 1 Mio de pile par défaut ; chaque instance neuve la met à zéro. Avec 64 Kio (une ligne dans `.cargo/config.toml`), l'appel passe de 64 µs à 9 µs. Le kit doit le régler d'office.
- **Le carburant n'est pas un nombre d'instructions.** Une unité vaut entre 0,2 et 0,9 ns selon le code. La borne est rejouable, mais elle ne se lit pas comme une durée.
- **L'appel ne coûte presque rien face à l'écriture.** Une action isolée attend 6 ms le `fsync` (mesure du 7 décembre) ; l'appel court en ajoute 0,009.

## Limites du prototype

- **Une seule place d'appel** : pas d'appel dans une vue, une règle, une `function`.
- **Sur le fil d'écriture.** Un calcul de 90 ms retient les autres écritures pendant 90 ms. La tranche 2 sort du fil les appels qui ne dépendent que des paramètres. *Corrigé à la livraison pour ces appels-là ; voir « Livraison du 10 décembre 2026 ».*
- **64 Kio par document `json`**, 1 Mio par `text` rendu : trop peu pour un vrai flux.
- **Pas de `file`, pas d'octets.** Le cas (iii) ne s'écrit pas.
- **Bornes fixes**, non réglables par l'application.
- **La cause d'un piège est muette.** Une panique Rust en WebAssembly donne `unreachable`, sans message. Le kit devra ranger le message dans un tampon que l'hôte lit après le piège.
- **Dix lignes de colle `unsafe` par fonction** dans le module (`abi.rs` et les façades), que l'agent écrit lui-même.
- **Le module construit est commité** dans `ext/`. `lingot check` ne le reconstruit pas et ne sait pas s'il correspond à sa source.
- **L'empreinte du module n'est pas au journal.** Un rejeu après un changement de module emploierait le nouveau code.
- **`lingot dev` recharge** quand `ext/` change (une ligne ajoutée), sans test de bout en bout.
- **Fiches MCP minimales** : les quatre codes ont leur fiche, sans exemple fautif (il faudrait un module). Ni recette, ni mention dans la spécification servie aux agents. *Livré : deux recettes, cinq fiches, renvoi dans la spécification.*

## Ce que le prototype prouve, et ce qu'il ne prouve pas

Il prouve :

- la déclaration, sa vérification contre un vrai module, et quatre codes d'erreur avec correction ;
- l'appel dans la transaction, avec un calcul et une transformation de flux qui aboutissent à des lignes ;
- les trois issues fautives (carburant, mémoire, panique), chacune défaisant l'action sans toucher aux autres actions du lot ni au serveur ;
- le coût : poids, temps de compilation, appel, débit ;
- qu'une bibliothèque Rust éprouvée (`quick-xml`) se compile pour la cible et tourne sous les bornes.

Il ne prouve pas :

- **qu'un agent neuf sait s'en servir** avec la seule documentation MCP. C'est le critère du projet, et il demande une épreuve ;
- la tenue face à un module hostile : seuls trois comportements fautifs sont essayés. Une attaque du testeur est à faire (bombes de mémoire à l'instanciation, tables et globales géantes, récursion profonde, modules malformés) ;
- le déterminisme entre architectures (x86-64 et ARM) ;
- la charge par HTTP avec plusieurs clients ;
- le cas (iii) et les flux de grande taille.

## Plan des tranches

État au 11 décembre 2026 : les bornes réglables et le kit de la tranche 1, `file` en argument et en résultat et le document au-delà de 64 Kio de la tranche 3 sont livrés, ainsi qu'une forme bornée de la tranche 4 (`download ... through` : un appel par requête sur la réponse d'une vue). L'appel par ligne dans la projection d'une vue reste une proposition chiffrée. Voir `docs/08-decisions.md`, « Point d'extension, tranche 2 ».

| Tranche | Contenu | Critère de sortie |
|---|---|---|
| **1. Livrable minimal** | Ce prototype, durci : bornes réglables (`[extensions]` ou clause de la déclaration), empreinte du module au journal, message d'une panique remis à l'opérateur. Kit : `lingot ext new <nom>` crée la crate (convention, pile de 64 Kio, profil), une macro cache la colle, `lingot ext build` construit et copie. Documentation MCP : recette `extension`, paragraphe de la spécification, exemple publié, fiches avec exemples. Attaque du testeur | Un agent neuf écrit la tarification et l'import de flux avec la seule documentation MCP ; rapport du testeur sans défaut grave |
| **2. Hors du fil d'écriture** (livrée le 10 décembre 2026, sans la borne élargie) | Un appel dont les arguments ne dépendent que des paramètres de l'action s'exécute avant d'entrer dans le fil d'écriture, comme le hachage d'un mot de passe. Borne de carburant plus large pour ces appels | Un calcul de 200 ms ne retarde aucune autre écriture, mesuré. Atteint pour un calcul de 65 à 75 ms, le plus long que la borne admette |
| **3. Données en masse** | `let x = <vue>(...)` (lignes d'une vue en `json`) ; `file` en argument ; type `bytes` et `file(octets, nom, type)` vers le magasin d'objets ; document de travail au-delà de 64 Kio quand il n'est pas rangé ; lecture d'un flux par morceaux avec `in batches` | Les cas (ii) sur un flux XML de 20 Mo et (iii) sur un PDF tournent dans un exemple |
| **4. Lectures** | Appel dans la projection d'une vue, avec un carburant partagé par requête, comme `max_rows_read` | Une vue de 1 000 lignes qui appelle un module tient sous une borne mesurée |
| **5. Selon le besoin** | Second moteur (`wasmtime`) derrière une option de compilation, si une application montre un calcul lourd. Modules écrits dans un autre langage (JavaScript compilé en WebAssembly) | Décidé sur une mesure d'application réelle |

## Questions à trancher par le porteur du projet

1. **La chaîne Rust sur le poste de l'agent.** Une application qui a une extension demande `cargo` et la cible `wasm32-unknown-unknown` là où l'agent travaille (pas sur le serveur). Est-ce acceptable, ou faut-il que `lingot` sache construire le module lui-même ?
2. **Le module construit dans le dépôt de l'application.** Le prototype commite `ext/tarifs.wasm` à côté de sa source. L'autre choix : `lingot check` reconstruit le module depuis sa source et refuse un `.wasm` qui ne correspond pas. Plus sûr pour le relecteur, mais `check` dépend alors de `cargo`.
3. **Vitesse ou poids.** `wasmi` seul (recommandé : +1,5 Mo, 25 à 30 fois plus lent que le natif), ou `wasmtime` dès maintenant (+10,3 Mo, 3 min 41 s de compilation à froid, 2 à 3 fois plus lent que le natif) ?
4. **L'appel dans une vue.** Le garder interdit (une seule place, la plus stricte), ou l'ouvrir en tranche 4 pour les colonnes calculées (un prix affiché, un score de tri) ?
5. **Le rejeu.** Le journal doit-il pouvoir rejouer une action avec le module de l'époque (il faut alors garder les anciens modules), ou suffit-il de consigner l'empreinte pour savoir qu'il a changé ?
