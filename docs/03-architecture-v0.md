# Architecture de Lingot v0

Le v0 est un interpréteur : le compilateur vérifie la source et produit des plans, le runtime exécute ces plans sur redb et sert les pages avec hyper. La génération de Rust viendra après le POC, sans changer le langage.

## Vue d'ensemble

```
source .lingot + gabarits
        |
   [ syntaxe ]  ->  AST
        |
   [ vérification ]  ->  programme vérifié : schéma, plans, routes, gabarits compilés
        |
   [ runtime ]
      serveur HTTP (hyper)  ->  routeur  ->  page | action | API
                                   |
                              exécuteur de plans
                                   |
                                 redb : tables, index, journal, sessions
```

Une lecture traverse le serveur, le routeur, l'exécuteur et redb en lecture seule. Une écriture passe par une action, dans une transaction redb unique qui écrit les lignes, les index et l'entrée de journal.

## Crates

| Crate | Rôle | Dépend de |
|---|---|---|
| `lingot-syntax` | Analyse lexicale et syntaxique des `.lingot` et des gabarits, AST, positions | rien |
| `lingot-check` | Résolution des noms, typage, règles d'accès, choix des index, plans, catalogue d'erreurs | `lingot-syntax` |
| `lingot-store` | redb : encodage des lignes et des clés, tables, index, journal, compteurs, import CSV | redb |
| `lingot-exec` | Interprétation des plans de vues et des actions, évaluation des règles | `lingot-check`, `lingot-store` |
| `lingot-web` | Serveur hyper, routeur, sessions, authentification, formulaires, rendu des gabarits, passerelle JSON | `lingot-exec` |
| `lingot-cli` | Binaire `lingot` et ses commandes | tous |
| `lingot-mcp` | Serveur MCP (jalon 9) | `lingot-check` |

Les analyseurs sont écrits à la main, en descente récursive. C'est ce qui permet des erreurs précises avec correction proposée.

## Stockage

### Organisation dans redb

| Table redb | Clé | Valeur |
|---|---|---|
| `t/<table>` | `id` sur 8 octets, gros-boutiste | ligne encodée |
| `i/<table>/<index>` | colonnes de l'index encodées, puis `id` | vide |
| `u/<table>/<contrainte>` | colonnes de la contrainte `unique` encodées | `id` |
| `journal` | numéro de séquence | action, paramètres, utilisateur, horodatage |
| `meta` | nom | compteurs d'identifiants, version du schéma |
| `auth/users`, `auth/sessions`, `auth/tokens` | voir Authentification | |

### Encodage des clés

Les clés d'index sont comparables octet par octet, pour que l'ordre de redb soit l'ordre voulu.

| Type | Encodage |
|---|---|
| `id` | 8 octets gros-boutistes |
| `int`, `date`, `timestamp` | entier gros-boutiste, bit de signe inversé |
| `bool`, énumération | 1 octet (rang de la valeur) |
| `text` | octets UTF-8, `0x00` échappé, terminateur `0x00 0x00` |
| `null` | un octet de présence devant chaque colonne nullable : placé avant ou après les valeurs selon `nulls first` ou `nulls last` |
| `desc` | complément bit à bit de la colonne encodée |

### Déduction des index

Pour chaque accès à une table, le vérificateur relève les colonnes contraintes par égalité (E), la colonne d'inégalité éventuelle (R) et les colonnes de tri (O). Il demande un index sur `(E..., R ou O..., id)`. Les index demandés par toutes les vues et actions sont dédupliqués : un index dont un autre est le préfixe est supprimé.

Les contraintes `unique` et les clés étrangères créent aussi leur index.

Si E est vide, c'est l'erreur E0401.

### Évolution du schéma

Le v0 ne migre pas. Au démarrage, si le schéma ou la liste des index diffère de celui enregistré dans `meta`, `lingot dev` reconstruit les index manquants et refuse un changement de table incompatible avec un message clair. `lingot serve` refuse de démarrer.

## Exécution

### Plans de vues

Le plan est un arbre d'opérateurs interprété :

| Opérateur | Rôle |
|---|---|
| `IndexRange` | Parcours d'un index sur un préfixe d'égalités, avec borne d'inégalité et reprise au curseur |
| `PointGet` | Lecture d'une ligne par `id` |
| `Lookup` | Jointure par boucle imbriquée : pour chaque ligne, `IndexRange` ou `PointGet` dans la table jointe |
| `SemiJoin` | `exists` et `not exists` |
| `Filter` | Condition résiduelle |
| `Aggregate` | `group by` par hachage, agrégats avec `filter` |
| `Sort` | Tri en mémoire, seulement pour une vue à `limit` |
| `Limit` | Arrêt après n lignes, production du curseur suivant |
| `Collect` | `array(select ...)` : sous-plan exécuté par ligne |

L'ordre des jointures est celui de la source, en partant de la table la plus contrainte. Le v0 n'a pas d'optimiseur à coûts.

Le curseur encode la dernière clé d'index lue. Un curseur invalide donne 400. Il ne peut pas élargir l'accès : le parcours reste borné par le préfixe d'égalités, et la règle d'accès est évaluée avant.

`lingot explain` imprime ce plan, les index utilisés et une borne des lignes lues quand elle est connue.

### Actions

1. Analyse et typage des paramètres. Échec : `invalid_param`.
2. Ouverture d'une transaction d'écriture redb.
3. Évaluation de la règle d'accès. Refus : abandon, 403.
4. Exécution des instructions dans l'ordre. Un `check` faux abandonne avec son code.
5. Maintien des index et des contraintes à chaque écriture ; suppression en cascade selon les clés étrangères.
6. Ajout de l'entrée de journal.
7. Validation.

redb n'a qu'un écrivain à la fois : les actions sont sérialisées. Les lectures ne bloquent pas.

### Concurrence

hyper tourne sur tokio. Les accès redb sont bloquants : ils s'exécutent hors des tâches asynchrones (fils dédiés ou `spawn_blocking`). Mesure le coût avant de choisir, et consigne le choix.

## Web

### Routeur

Les routes sont connues à la compilation : pages, actions de formulaire (`POST /_action/<nom>`), API. Le routeur est un arbre de segments construit au démarrage, sans expression régulière.

### Sessions et authentification

- Mots de passe hachés avec Argon2id (crate à vérifier sur crates.io).
- Session : identifiant aléatoire de 256 bits dans un cookie `HttpOnly`, `SameSite=Lax`, `Secure` en production. Table `auth/sessions`.
- Jeton CSRF par session, ajouté par le compilateur à chaque formulaire, comparé en temps constant.
- Jetons d'API : valeur aléatoire montrée une fois, seule son empreinte SHA-256 est stockée.
- Les adresses e-mail sont mises en minuscules à l'inscription et à la connexion.
- Limitation des tentatives de connexion par adresse e-mail et par client : 10 échecs par fenêtre glissante de soixante secondes par défaut (`[auth] login_attempts_per_minute`).

### Gabarits

Les gabarits sont compilés au démarrage en une suite d'instructions : texte littéral, sortie échappée, boucle, condition, inclusion. Le contexte d'échappement (texte, attribut, URL) est déterminé à la compilation à partir de la position dans le HTML.

Dans un attribut d'URL, chaque interpolation est encodée en pourcent.

### En-têtes

Chaque réponse HTML porte `Content-Security-Policy: default-src 'self'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff` et `Referrer-Policy: same-origin`. Le v0 n'envoie aucun JavaScript.

### Compression et TLS

Pas de TLS dans le v0 : le serveur écoute en HTTP. La compression des réponses est facultative ; si elle est ajoutée, elle est consignée, car elle pèse sur les mesures.

## Import

`lingot import <app> --dir <dossier>` lit un fichier `<table>.csv` par table, avec en-tête. Les `id` sont fournis par le fichier et les compteurs sont ajustés. `auth_user.csv` porte `id,email,password` en clair : les mots de passe sont hachés à l'import, en parallèle. L'import écrit par lots et construit les index à la fin.

## Ce qui est mesuré dès le v0

Le serveur expose `GET /_lingot/health`. En mode `serve`, il journalise par requête la durée totale et la durée passée dans redb, pour lire les mesures du POC.
