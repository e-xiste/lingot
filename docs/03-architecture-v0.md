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
| `lingot-store` | redb : encodage des lignes et des clés, tables, index, journal, compteurs, import et export CSV, sauvegarde | redb |
| `lingot-exec` | Interprétation des plans de vues et des actions, évaluation des règles | `lingot-check`, `lingot-store` |
| `lingot-image` | Réduction des images envoyées (`as image(n)`) : lecture JPEG, PNG, WebP, réduction, orientation, encodage JPEG ou PNG, sans métadonnées | jpeg-decoder, png, image-webp, jpeg-encoder |
| `lingot-ext` | Bac à sable des fonctions d'extension (`extern function`, 10 décembre 2026, `docs/09-point-d-extension.md`) : charge un module WebAssembly, contrôle ses exports, exécute un appel sous bornes (`[extensions]`, 11 décembre 2026) | wasmi |
| `lingot-web` | Serveur hyper, routeur, sessions, authentification, formulaires, rendu des gabarits, passerelle JSON | `lingot-exec` |
| `lingot-cli` | Binaire `lingot` et ses commandes | tous |
| `kit/lingot-kit` (hors de l'espace de travail) | Le kit d'un module d'extension, compilé pour `wasm32-unknown-unknown` : macro `export!`, types `File` et `Json`, aides `json` et `csv`. Hors de l'espace de travail parce que celui-ci interdit `unsafe`, que la convention d'appel d'un module demande. Embarqué dans le binaire (`include_str!`) et recopié par `lingot ext new` | rien |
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

**Cache (15 décembre 2026).** `lingot_web::cache_bytes` : `LINGOT_CACHE_MB`, sinon un huitième de `MemTotal`, entre 64 et 512 Mio. redb garde les pages jusqu'à ce plafond et ne les rend pas. `lingot import` compacte le fichier à la fin : la construction des index laisse des pages libres.

### Journal d'écriture en tête (19 décembre 2026)

Une validation redb durable écrit chaque page touchée, éparse dans le fichier, puis attend le `fsync` : 2,4 ms en médiane sur la machine de mesure, des pics de 7 à 86 ms, alors qu'un ajout séquentiel suivi d'un `fsync` coûte 0,56 ms (p95 0,84 ms). Le fil d'écriture passait l'essentiel de son temps là (issue #28). `crates/lingot-store/src/wal.rs` :

- `Store::write` valide redb **sans** `fsync` (`Durability::None`), puis ajoute à `<base>.wal` les écritures de la transaction (pose, retrait, vidage d'un arbre, par nom d'arbre), relevées par `WriteTx` au moment où elles touchent redb (`note`), annulations comprises. C'est ce fichier qui reçoit le `fdatasync` avant que `write` rende la main. Un verrou tenu de l'ouverture de la transaction à l'ajout garde l'ordre du journal égal à celui des validations.
- Le fichier fait 1 Mio à sa création, remplis de zéros, et grandit par doublement jusqu'à 16 Mio (`INITIAL`, `CAPACITY`), chaque pas rempli de zéros et synchronisé avec `fsync` : le `fdatasync` d'une place déjà allouée n'a aucune métadonnée à faire durer. Un pas refusé (volume plein) renvoie l'entrée au point de reprise. Un journal impossible à créer laisse la base écrire sans lui, avec un avertissement (corrigé le 19 décembre : un tmpfs de 16 Mio empêchait lingot.run de démarrer).
- Sous `LOW_SPACE` (64 Mio) libres sur le volume, relus par `statvfs` au plus toutes les 500 ms, le journal s'efface : point de reprise s'il reste des entrées, puis validations durables une à une, comme avant le journal. Une base validée sans `fsync` doit être réparée par redb après un arrêt brutal, et cette réparation écrit : sur un volume plein, le serveur ne redémarrait plus (rapport n° 75, B1). Validée durablement, la base reste propre. Le journal revient quand la place revient ; chaque passage est annoncé.
- Tout échec d'un point de reprise (écriture ou `fsync` de la base) ferme les écritures jusqu'au redémarrage (`BROKEN`) : après un échec de `fsync`, l'état du fichier sur le disque n'est plus connu. Une entrée : longueur, empreinte (SHA-256 tronqué à 8 octets), identifiant du journal, rang, charge.
- **Point de reprise** : une validation redb avec `fsync`, qui range dans `meta` (`wal:id`) un identifiant de journal neuf ; le fichier se réécrit alors depuis le début. Il a lieu après 20 000 entrées, 8 Mio, 5 s avec une entrée en attente, avant la première entrée de chaque ouverture, avant une compaction, quand une entrée ne tient plus dans le fichier, et pour une transaction dont les écritures passent 4 Mio (import, gros lot) : celle-ci se valide directement avec `fsync`.
- **Ouverture** : les entrées qui portent l'identifiant rangé dans la base sont rejouées dans l'ordre, et la même validation range un identifiant neuf (`lingot: replayed N acknowledged write(s) from the write-ahead log`). Sans entrée à rejouer, l'ouverture n'écrit rien. **Fermeture** : redb rend tout durable, puis la première entrée du journal est effacée (`Wal::invalidate`). La lecture s'arrête à la première entrée de longueur nulle, d'empreinte fausse, d'un autre identifiant ou d'un autre rang. Rejouer est sûr même si la base porte déjà une partie des entrées : chaque entrée pose ou retire des clés entières, et après une suite d'écritures la valeur d'une clé est la dernière écrite, quel que soit l'état intermédiaire de départ.
- **Hors serveur** : `backup::hold` (sauvegarde, export, restauration d'une base fermée) rejoue d'abord le journal (`db::recover_file`). Une sauvegarde ne garde pas `wal:id` : copiée à la place d'une base, elle ne rejouerait jamais un journal resté à côté. La restauration retire le journal de l'ancienne base.
- Une base sans arbre `meta` s'écrit sans journal, comme avant. Le format de données passe à 6 : un binaire de format 5 ouvrirait une base arrêtée brutalement sans rejouer son journal.

Mesure (Todo du POC, un million de tâches, créations par l'API, même base de départ) : à 1 connexion, 252 → 980 req/s, p95 12,2 → 1,0 ms ; à 16, 1 277 → 7 000 req/s ; à 64, 5 618 → 10 775 req/s.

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

### Sauvegarde et restauration (7 décembre 2026)

Une sauvegarde est une base redb neuve, copie d'un instantané : une transaction de lecture fige la base, et tous ses arbres (`list_tables`) sont recopiés dans l'ordre des clés, par validations de 100 000 entrées sans `fsync`, puis une validation durable. La copie emporte `meta`, donc le format de données (`data:format`) et l'empreinte du schéma (`schema:tables`, `schema:indexes`). Elle s'écrit dans un fichier temporaire du dossier de destination, synchronisé, puis lié sous son nom (lien dur : jamais par-dessus un fichier existant) ; le dossier est synchronisé à son tour. Code : `crates/lingot-store/src/backup.rs`.

redb n'admet qu'un processus par fichier (verrou exclusif). D'où deux chemins :

- **Serveur arrêté** : `lingot backup <app> <fichier>` ouvre la base en lecture seule (en écriture, donc avec réparation, si elle a été mal fermée) et copie lui-même.
- **Serveur en marche** : l'ouverture échoue (`DatabaseAlreadyOpen`). La commande demande alors la copie au serveur sur sa socket Unix, `<dossier>/.<fichier>.sock` à côté de la base (`crates/lingot-web/src/backup.rs`). Le serveur l'ouvre au démarrage, après le port : `bind` dans un dossier privé neuf (`0700`, nom aléatoire), `chmod 0600`, puis renommage à sa place (remplace un reste d'arrêt brutal : le verrou de la base, déjà pris, dit qu'aucun autre serveur ne la sert) ; il la retire à l'arrêt propre si c'est encore la sienne (même inode). Le `bind` se fait sur un chemin relatif court : la limite de 108 octets de `sun_path` ne gêne pas. Protocole : une ligne `lingot-backup 1` (64 octets et 5 s au plus), une réponse `ok <nom>` ou `err <code>`. Ni secret ni port : seul le compte du serveur peut se connecter. Avant de se connecter, la commande vérifie que le chemin est une socket du compte qui possède la base. Le serveur fait la copie hors du fil d'écriture (`spawn_blocking`), dans `[data] backup_dir` (créé en `0700`), sous un nom imprévisible (`<nom>-<instant UTC>-<8 octets aléatoires en hexadécimal>.redb`) ; une copie à la fois par dossier (`err backup_in_progress`). La commande contrôle le nom rendu (`is_backup_name`), le canonise dans `backup_dir` canonique, refuse un lien ou un autre dossier, puis déplace le fichier (`move_into` : lien dur, sinon copie `0600`).

Pendant la copie, ni les lectures ni l'écrivain n'attendent ; redb ne réutilise pas les pages libérées après l'instantané, le fichier de données grandit donc des écritures de ce temps-là (mesuré : 285 à 570 Mo pendant deux copies de la base d'un million de tâches sous écriture continue).

`lingot verify-backup <fichier>` ouvre la sauvegarde en lecture seule avec contrôle d'intégrité de redb (sommes de contrôle de tout le fichier) et donne les lignes par table ; un fichier tenu par un serveur donne `data_file_in_use`, pas `backup_unreadable`. `lingot restore <app> <fichier>` contrôle de même la sauvegarde, puis son format (refus s'il dépasse `DATA_FORMAT`) et son empreinte (refus si tables ou index diffèrent de la source), puis son contenu dans la même transaction de lecture (`check_content`) : aucun arbre multimap, chaque arbre du schéma présent et de type `&[u8] -> &[u8]` (un arbre système plus récent que le format de la sauvegarde peut manquer), aucun arbre inconnu (un arbre `t/`, `u/`, `i/` hors schéma est admis vide), et chaque ligne de chaque table : clé de 8 octets, forme exacte de `encode` (`RowLayout::is_well_formed`), `not null` respectés, énumérations dans leurs bornes. Les index ne sont pas recontrôlés entrée par entrée. Ensuite il prend le verrou de la base : existante, il la tient (serveur arrêté, sinon refus) ; absente, il la crée vide (`create_new`, `0600`) et la tient par redb, pour qu'un serveur lancé pendant la copie échoue (`data_file_in_use`) au lieu d'ouvrir un inode que le renommage effacerait. Un lien symbolique est suivi (`canonicalize`) : la cible est remplacée. Il donne à l'ancienne base un second nom `<fichier>.before-restore-<instant>` par lien dur (passé en `0600`), puis renomme une copie synchronisée de la sauvegarde (née `0600`) à sa place : le nom de la base ne manque jamais, même un instant. Chaque refus a un code (`backup_exists`, `backup_folder_missing`, `backup_format`, `backup_schema`, `backup_unreadable`, `data_file_in_use`, `data_file_is_link`, `server_unreachable`, `backup_unsupported`...), un message et une correction.

Fichiers et droits : tout fichier qu'écrit `lingot-store/src/backup.rs` naît en `0600` (`OpenOptionsExt::mode`, jamais de `chmod` après coup), tout dossier qu'il crée en `0700` (`DirBuilderExt::mode`). `open_store` crée une base absente vide en `0600` avant que redb ne l'ouvre, et signale une base existante lisible par d'autres comptes. `sweep_orphans` retire de `backup_dir` les `.<x>.redb.backup-<pid>-<n>` dont le processus n'existe plus (`/proc/<pid>`) ou inchangés depuis une heure ; il tourne au démarrage du serveur et dans `lingot backup`.

### Historique par ligne (8 décembre 2026)

`table t (...) with history;` ajoute au schéma une vraie table `history(t)` (arbre `t/history(t)`), placée après les tables de la source (`build_histories` dans `lingot-check`, `schema::history_columns` dans `lingot-store`). Colonnes : `id`, `row_id`, `at`, `author`, `action`, `kind`, puis celles de `t` hors `id` ; aucune contrainte, aucune référence. Ce choix réutilise tout : le planificateur et la déduction d'index (une vue `where h.row_id = :p order by h.id desc` demande `i/history(t)/row_id+id~desc`), la pagination, le budget de lecture, le direct (l'arbre est écrit, ses lecteurs sont prévenus), la sauvegarde, l'export, l'empreinte du schéma et les migrations.

L'entrée s'écrit dans `lingot-store/src/rows.rs` (`record_history`), au seul endroit où passent toutes les écritures de lignes : `insert_row`, `update_row` (seulement si la ligne change), `delete_row` (cascades et `set null` compris). Elle va dans la même `WriteTx`, sous le journal d'annulation : un `rollback_to` d'action ou de lot la défait avec la ligne. Une colonne `file` y est recopiée sans contenu (`blob: 0`) : le fichier n'a qu'un propriétaire, la ligne de `t`. L'auteur est porté par la `WriteTx` (`set_author`, type `Author { user, action, at }`), posé par `action_as` (toutes les actions, suites d'effet comprises) et par `batches::run_one` (le compte qui a mis le lot en file), retiré après. Écrire une table à historique sans auteur est une erreur de stockage (`has no author`) : l'import écrit par `put_raw` et n'en a pas besoin, toute autre écriture passe par une action. `at` vaut l'horloge de l'action, à la seconde.

Le vérificateur (`lingot-check/src/history.rs`) n'admet `history(t)` qu'en première table d'une vue (drapeau `Compiler::history_from`, consommé à l'entrée de `select`), exige `h.row_id = :p` au premier niveau (`writes::top_eqs`), puis, une fois les règles compilées, que la règle contrôle `:p` pour `t` (`writes::policy_controls`, le même contrôle qu'une écriture par `:p`). Les directives de migration d'une table s'appliquent à son historique (`migrate::with_histories`, au début de `sync_gated`) ; une directive qui ne trouve pas d'historique dans la base est sans effet. Format de données 3.

**Rétention** (`with history keep <n> days`, 8 décembre 2026). Le vérificateur (`history::keep_days`) pose `TableDef::keep_days` sur la table `history(t)`. Rien ne change à l'écriture d'une ligne. La purge est `rows::purge_history(w, schema, h, cutoff, budget)` : elle parcourt l'arbre de l'historique depuis le début (`id` croissant), garde les entrées dont `at` précède `cutoff`, s'arrête à la première qui ne le précède pas ou à `budget` entrées, puis retire ces entrées et leurs clés d'index. Elle ne lit que ce qu'elle retire, plus une entrée ; elle ne retire jamais une entrée plus récente que `cutoff`, même quand l'horloge a reculé (l'entrée suivante l'arrête). Le serveur la lance par `lingot-web/src/retention.rs` : une tâche tokio, un passage au démarrage puis toutes les dix minutes, qui envoie au fil d'écriture des `Write::HistoryPurge { table }` de `rows::PURGE_SLICE` (250) entrées, l'une après l'autre, jusqu'à `Purge { done: true }`. Comme un lot `in batches`, une tranche est seule dans sa transaction et validée sans `fsync` (une sur `BATCH_SYNC_EVERY` l'est) : une panne refait au plus quelques tranches. Le fil d'écriture calcule `cutoff` à l'horloge de la source et ne fait rien quand elle est figée. Les arbres écrits sont relevés comme ceux d'une action (`take_written`) : les pages en direct qui lisent l'historique sont prévenues.

La rétention n'est pas dans l'empreinte des tables (rien n'est réécrit) mais dans le modèle enregistré : une ligne `  keep <n> days` après les colonnes de `table history(t)`. `migrate::build_plan` compare celle de la base à celle de la source et ajoute une ligne au plan (`keep history(t) 30 days (was: no limit); N entries are older, removed by the server in slices`, le compte suivant la règle de la purge à l'heure réelle), ce qui fait refuser `serve` et appliquer `migrate`. Le format de données ne change pas : un binaire de format 4 plus ancien ne relit pas un modèle qui porte `keep` (ligne inconnue) et se replie sur l'empreinte, qui ne diffère pas ; il sert alors sans purger et réenregistre le modèle sans `keep`, sans rien perdre ; le binaire récent redemande ensuite `lingot migrate`.

### Recherche plein texte (8 décembre 2026)

Une vue `where x.p = :p and matches(x.a, x.b, :q)` demande au premier passage du vérificateur un index de recherche (`SearchReq { table, part, cols }`, `compile::request_search`) ; `build_searches` les ajoute au schéma entre les deux passes, comme `build_indexes`. Chacun est un arbre `i/<table>/<part>+match(<cols>)` (par exemple `i/notes/notebook_id+match(title,body)`), décrit par `lingot_store::search::SearchDef` dans `TableDef::searches` et dans l'empreinte du schéma : ajouter ou changer une recherche fait refuser `serve` et reconstruire par `migrate` (`import::rebuild_table_indexes`, qui reconstruit aussi les index de recherche).

Une clé regroupe les lignes d'un mot dans un paquet de 256 `id` (format de données 4, 8 décembre 2026) : les colonnes de partition codées comme celles d'un index, le mot (texte codé, terminé par `00 00`), puis `!(id >> 8)` en gros-boutiste, pour que les paquets les plus récents viennent d'abord. Valeur : deux octets par ligne du paquet qui contient le mot, l'octet bas de l'`id` puis le poids du mot dans la ligne (somme sur les colonnes de rang × occurrences plafonnées à 3, plafonnée à 255), rangés de l'`id` le plus grand au plus petit. Le paquet ne dépend que de l'`id` : l'arbre ne dépend que des lignes, pas de l'ordre des écritures, et la reconstruction rend le même arbre octet pour octet. L'empreinte des index marque ce format (`buckets`) : une base dont l'index a l'ancien format (une clé par mot et par ligne) le fait reconstruire par `migrate`. L'analyse (`search::each_term`) est écrite à la main : suites alphanumériques Unicode, minuscules, table de retrait des accents (latin, grec, `ё`), 2 à 40 caractères ; aucune dépendance.

L'index se tient dans `rows.rs`, au même endroit que l'historique : `insert_row` ajoute les mots, `update_row` ne réécrit que les mots qui changent (disparus, apparus, poids changé ; tous si la partition change), et rien si aucune colonne cherchée ou de partition ne change, `delete_row` les retire (cascades et `set null` compris). Chaque mot change son paquet par `WriteTx::modify_deferred` : le changement va au journal d'annulation comme un `put`, mais reste dans une table en mémoire de la transaction (clé → valeur) et n'entre dans l'arbre redb qu'à la validation (`Store::write`), ou avant un parcours, un `len` ou un `clear` de cet arbre ; `get` et `contains` le voient sans attendre, et `rollback_to` le défait dans cette table. Un paquet changé par cent lignes d'une transaction n'est écrit qu'une fois, et les paquets sont écrits dans l'ordre des clés. Un paquet vidé disparaît. Les mots d'une ligne s'analysent dans des tampons réutilisés (`search::RowTerms`, rangés par octets, sans allocation par mot). Tout passe par la `WriteTx` et son journal d'annulation. `search::rebuild` reconstruit un index d'une table remplie par morceaux d'environ quatre millions d'entrées, coupés entre deux paquets : chaque morceau est rangé en mémoire par mot, puis ses paquets sont écrits dans l'ordre des clés par `put_raw`.

À l'exécution, le plan d'une vue qui cherche commence par `Access::Search { search, eq, query, order }` (`lingot-exec/src/search.rs`). La requête est découpée en mots entiers et un début de mot ; chaque mot est une liste triée par `!id` (un saut lit le paquet de la cible, et le suivant si aucune de ses lignes n'est sous la cible). L'intersection saute (leapfrog) de liste en liste : la liste en tête propose un `id`, chaque autre cherche la première entrée au moins égale. Le début de mot devient l'union des listes des mots qu'il couvre, s'il en couvre au plus 32 (1 024 s'il est seul) ; au-delà, il est vérifié sur la ligne chargée, ou, seul, toutes ses entrées sont lues. `SearchOrder::Recent` rend les lignes au fil de l'intersection et s'arrête à la page ; `SearchOrder::Rank` lit toutes les lignes trouvées, les trie par (`rank`, `id`) décroissants et reprend au curseur (4 octets de rang, 8 d'`id`). Chaque saut, entrée lue (une ligne d'un paquet, pas un paquet) et ligne chargée compte dans le budget de lecture : le budget est celui de l'ancien format, entrée pour entrée. Une base sans l'arbre l'obtient par `migrate`.

### Index de trigrammes pour `contains` (15 décembre 2026)

Troisième sorte de `SearchDef` (`tri: true`, une colonne `text`, sans partition), et deux arbres :

- `i/<table>/tri(<col>)~new`, **les textes récents** : `id` → forme pliée du texte (`search::gram_fold` : `unaccent`, puis `ſ` ramené à `s` ; la même pour un texte, sa minuscule et son `unaccent`). Une ligne écrite n'y pose qu'une clé.
- `i/<table>/tri(<col>)`, **les listes** : (tranche de 65 536 `id`, trigramme) → rangs des lignes de la tranche, croissants, en écarts de longueur variable (un octet par ligne quand elles se suivent). Les trigrammes d'un texte : chaque suite de trois caractères de sa forme pliée, plus les deux et le dernier caractères de la fin, pour qu'un motif d'un ou deux caractères soit le début d'une clé. Un texte de plus de 1 024 octets ne porte que la marque `GRAM_LONG`.

Quand 1 024 textes récents attendent (`grams::MERGE_AT`), la transaction qui pose le dernier les verse dans les listes (`grams::merge`, sous le journal d'annulation de l'action). Les listes sont rangées par tranche d'abord : celles que touchent des lignes nouvelles sont voisines, et verser coûte des pages en proportion des octets, pas du nombre de trigrammes. La première version tenait une liste par trigramme à chaque écriture, comme l'index de `matches` : vingt à trente pages touchées par ligne, et le débit des créations de Réservations divisé par trois (137 → 80 req/s à une connexion). Les listes sont un sur-ensemble : une ligne supprimée ou un texte changé y laissent leurs entrées, que la reconstruction (`lingot migrate`) retire ; le lecteur relit chaque candidate et lui applique les filtres de la vue.

Côté vérificateur (`lingot-check/src/prefilter.rs`) : après la première passe, `analyse` cherche dans chaque vue une condition toujours vraie pour une ligne rendue qui soit un `or` de termes connus (`PreTerm::Free`, `Own`, `Joined`), et `request` demande les index (`SearchReq { tri: true }`, et un index ordinaire sur la colonne de jointure pour remonter d'une table jointe). Après la seconde, `plan` pose `Step::prefilter`. À l'exécution (`Exec::preselect`, `lingot-exec/src/grams.rs`) : les textes récents sont comparés au motif, les listes de chaque tranche croisées, de la plus récente à la plus ancienne ; au-delà de la borne (`ir::prefilter_cap`) la présélection s'efface et le parcours du plan se fait. Sinon les candidates sont lues par `id`, leurs clés d'index calculées, bornées par l'intervalle du plan, triées, et données à la boucle du parcours, inchangée. L'empreinte des index porte une ligne `grams ... slices`.

### Recherche géographique (8 décembre 2026)

`within(x.lat, x.lon, :lat, :lon, :km)` et `inside(x.lat, x.lon, :south, :west, :north, :east)` suivent le chemin de `matches` : `compile::geo_spec` lit l'appel, `request_search` demande un `SearchReq` marqué `geo`, `build_searches` ajoute un `SearchDef { geo: true, cols: [lat, lon] }` et l'arbre `i/<table>/<part>+geo(<lat>,<lon>)`. L'empreinte des index porte une ligne `geo ... cells` (une table sans recherche géographique garde la sienne) : ajouter la vue fait refuser `serve` et reconstruire par `migrate`. L'accès est `Access::Search { geo: Some(GeoQuery { shape, args, scales }), order }`, `query` valant la constante nulle ; la règle d'accès (`search_policy`), le refus de `scan`, la partition par les égalités et le direct sont ceux de `matches`. `distance` se compile en `CExpr::Distance(slot)`, permis seulement dans la projection d'une vue `within` (`Compiler::geo_distance`, effacé à l'entrée de toute sous-requête).

Stockage (`lingot-store/src/geo.rs`, sans dépendance). Une coordonnée exacte devient une case d'une grille de 2^32 × 2^32 (`floor((v + 90) × 2^32 / 180)` en entiers de 128 bits, à l'échelle de la colonne) ; les deux cases s'entrelacent en une clé de Morton de 64 bits. Clé : partition, Morton (8 octets), `id` (8 octets) ; valeur : latitude et longitude rangées (16 octets), pour filtrer sans charger la ligne. Une ligne à coordonnée nulle ou hors bornes n'a pas d'entrée. `rows.rs` appelle `search::insert_row`, `update_row` (rien si ni les coordonnées ni la partition ne changent), `delete_row`, qui délèguent à `geo` : un `put` ou un `del` par ligne, dans la `WriteTx` et son journal d'annulation. `search::rebuild` délègue à `geo::rebuild` : entrées rangées en mémoire, écrites dans l'ordre par `put_raw`.

Lecture (`lingot-exec/src/geo.rs`, `Exec::geo_step`). La zone est validée (`invalid_param`), puis couverte : boîte englobante du disque (calotte : `asin(sin d / cos φ)` en longitude, toute la largeur si la calotte contient un pôle, deux boîtes si elle passe l'antiméridien) ou rectangle exact, élargie d'un mètre ; `geo::cover` choisit le niveau le plus fin où la couverture tient en 32 cellules, chacune un intervalle de clés, puis fusionne les intervalles voisins. Chaque intervalle est un parcours redb (un saut compté), chaque entrée une lecture comptée ; le filtre est exact (distance arrondie au mètre, ou comparaison des décimaux). `SearchOrder::Recent` lit toute la zone puis range par `id` décroissant ; `SearchOrder::Distance` lit des disques de rayon croissant (1/256 du rayon, au moins 100 m, doublé, quadruplé tant que rien n'est trouvé) et rend, de chacun, les lignes au-delà du précédent, rangées par (distance, `id`) : la page se remplit sans lire la zone entière. Curseur : distance en mètres (8 octets) et `id` (8 octets) ; le premier disque lu a au moins le rayon du curseur.

Distance : haversine sur une sphère de 6 371 km, arrondie au mètre. `geo::sin_det`, `cos_det` et `asin_det` sont des séries à nombre de termes fixe (Taylor jusqu'à x^23, arcsinus par série entière sous 1/2 et réduction au-dessus) : seules `+`, `×`, `÷` et `sqrt`, exactement arrondies par IEEE 754, servent, dans un ordre fixe ; le résultat ne dépend ni de la machine ni de la bibliothèque mathématique du système.

## Exécution

### Plans de vues

Le plan est un arbre d'opérateurs interprété :

| Opérateur | Rôle |
|---|---|
| `IndexRange` | Parcours d'un index sur un préfixe d'égalités, avec borne d'inégalité et reprise au curseur |
| `IndexOnlyRange` | Le même parcours quand l'index porte toutes les colonnes lues : aucune ligne n'est chargée, les colonnes sont relues de la clé. Depuis le 15 décembre 2026, une vue groupée sans page qui lit un intervalle non borné demande un index couvrant (`compile::cover_request` : au plus quatre colonnes de largeur fixe à la suite de celles du parcours) ; deux agrégats identiques n'en font qu'un |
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

- Mots de passe hachés avec Argon2id (19 Mio, deux passes). Le hachage porte ses paramètres : un import déclaré `import_password_cost = "reduced"` écrit des hachages à 1 Mio et une passe, que `auth::needs_rehash` reconnaît ; la connexion qui en vérifie un calcule aussi le hachage au coût entier, et la transaction qui ouvre la session le range (`auth::rehash`, 15 décembre 2026). Une seule mémoire de travail de 19 Mio est gardée d'un hachage à l'autre ; les hachages simultanés réservent la leur au-dessus du seuil où l'allocateur rend la mémoire au système.
- Session : identifiant aléatoire de 256 bits dans un cookie `HttpOnly`, `SameSite=Lax`, `Secure` en production. Table `auth/sessions`.
- Jeton CSRF par session, ajouté par le compilateur à chaque formulaire, comparé en temps constant.
- Jetons d'API : valeur aléatoire montrée une fois, seule son empreinte SHA-256 est stockée.
- Les adresses e-mail sont mises en minuscules à l'inscription et à la connexion.
- Limitation des tentatives de connexion par adresse e-mail et par client : 10 échecs par fenêtre glissante de soixante secondes par défaut (`[auth] login_attempts_per_minute`).

### Connexion par un fournisseur d'identité (8 décembre 2026)

Module `lingot-web/src/oidc.rs`, routes `GET /_lingot/oidc/<nom>/start` et `/callback` ajoutées au routeur pour chaque section `[oidc.<nom>]`.

- **Flux.** `start` tire `state`, `nonce` et le vérificateur PKCE (32 octets du système chacun), garde le flux en mémoire sous l'empreinte du `state` avec l'empreinte du cookie `lingot_oidc` du navigateur (`Path=/_lingot/oidc/`, `HttpOnly`, `SameSite=Lax`, dix minutes), et renvoie au point d'autorisation (`code_challenge_method=S256`). `callback` retire le flux (usage unique, même en cas d'échec), exige le même cookie et le même fournisseur, refuse un `iss` de retour différent (RFC 9207), échange le code au point de jeton (`client_secret_basic`, sinon `client_secret_post` si la découverte ne propose que lui), puis vérifie le jeton d'identité.
- **Bornes.** 10 000 flux en attente au plus (`busy`), dont 600 au plus par /48 IPv6 (`rate_limited`) ; 30 flux commencés par minute et par client (IPv4, /64 en IPv6, une adresse `::ffff:a.b.c.d` comptée comme l'adresse IPv4) et 60 par /48 (`rate_limited`), comme le limiteur des inscriptions (rapport n° 41). La table des départs suit 40 000 clients et /48 au plus : purge de ce qui a plus d'une minute, une fois par seconde au plus, puis `busy` pour un client nouveau. Appels sortants par le client des effets (`client.rs`, TLS vérifié par rustls et `webpki-roots`, aucune redirection suivie), 10 s chacun, corps de 64 Kio au plus. Découverte et JWKS en cache une heure, par émetteur : le cache est lu et rempli sous un verrou court, jamais tenu pendant un appel ; l'appel se fait en un seul vol par émetteur (un verrou d'appel par émetteur, pour la découverte et pour les clés) : un fournisseur muet ne retient que les connexions qui passent par lui. Une clé inconnue fait relire le JWKS une fois par minute au plus ; une découverte manquée n'est retentée que dix secondes après la **fin** de l'essai manqué.
- **Jeton.** JWS compact, en-tête et charge JSON sans clé en double, `crit` refusé. RS256 (`RSA_PKCS1_2048_8192_SHA256`) et ES256 (`ECDSA_P256_SHA256_FIXED`) par `ring` ; tout autre `alg` (`none`, HS256...) est refusé avant le choix de la clé. Clé : celle du `kid`, de même type et d'`alg` compatible, ou la seule clé du type sans `kid`. Affirmations : `iss` égal octet pour octet à `issuer`, `aud` (chaîne ou tableau de chaînes seulement) qui nomme `client_id`, `azp` obligatoire et égal s'il y a plusieurs audiences et refusé s'il est présent sans être une chaîne (`null` compris), comme un `kid` d'en-tête non chaîne, `exp` et `nbf` à 60 s près, `iat` ni futur ni plus vieux que dix minutes, `nonce` comparé en temps constant, `sub` de 1 à 255 octets. Heure réelle, jamais l'horloge de la source.
- **Compte.** Liaison (émetteur, `sub`) → compte dans `meta` (`auth:oidc:` + longueur de l'émetteur + émetteur + `sub`), sans arbre ni format nouveaux. Une première connexion passe par `signups_per_minute`, exige une adresse avec `email_verified: true` et libre, puis crée le compte (sans mot de passe) et sa liaison dans la même transaction (`Write::Oidc`). La session est toujours neuve ; celle que portait le navigateur est fermée.
- **Échecs.** 303 vers `login_page` avec le code dans le cookie flash (`request.error`), détail sans valeur secrète dans `X-Lingot-Error`. Le journal des requêtes n'écrit que le chemin : ni code, ni `state`.

### Gabarits

Les gabarits sont compilés au démarrage en une suite d'instructions : texte littéral, sortie échappée, boucle, condition, inclusion. Le contexte d'échappement (texte, attribut, URL) est déterminé à la compilation à partir de la position dans le HTML.

Dans un attribut d'URL, chaque interpolation est encodée en pourcent.

### Images réduites à l'envoi (8 décembre 2026)

Un paramètre `file as image(n)` (spécification, « Image réduite à l'envoi ») est traité dans `App::form` (`crates/lingot-web/src/app.rs`), après la lecture du corps multipart, puis par `lingot-web/src/images.rs` et la crate `lingot-image`.

- **Bornes du corps.** La borne d'un champ image est `[uploads] max_image_input_bytes` au lieu de `max_file_bytes` ; la borne du formulaire est la somme des bornes de ses champs fichier plus 64 Kio. Le budget mémoire des envois en cours (`UPLOAD_BUDGET_KIB`, 256 Mio) est ramené au quart de la mémoire du groupe de contrôle (cgroup v2, la plus petite `memory.max` du groupe et de ses parents, 8 Mio au moins) : dans un conteneur de 192 Mio, 48 Mio de corps en cours, puis 503. **Depuis le rapport n° 45** (`crates/lingot-web/src/uploads.rs`) : un envoi (`Uploads::start`) est compté pour son envoyeur, le compte (`client.user`) ou, sans session, l'adresse du client (bloc /64) et son /48 en IPv6, deux envois à la fois (quatre par /48), 503 au-delà dès l'en-tête. `Upload::grow` réserve ce qui est reçu, par tranches de 256 Kio, au plus la part de l'envoyeur (le quart du budget, ou un formulaire entier) ; budget de tous plein, attente de 5 s puis 503. `body_kept` borne l'attente de chaque trame par `too_slow_after` (16 Kio/s en moyenne après 10 s, 408) et ne relève plus la borne dure : `keep = min(borne du formulaire, max_request_bytes)`, aucun tampon réservé d'après la longueur annoncée. `lingot check` refuse (E0130) une action à image dont la borne du formulaire dépasse `max_request_bytes` (`request_bound_holds_images`).
- **Ordre.** Les champs image reçoivent d'abord `null` ; la règle de l'action est jugée (`verdict`) ; puis chaque image est réduite et remplace son `null` par un `FileValue` neuf (nom `<racine>.jpg` ou `.png`, type reconnu au contenu). Un refus revient au formulaire comme toute erreur d'action, saisie gardée.
- **Processus à part.** `Reducer` lance `<binaire courant> __reduce-image <n>` (`tokio::process`, `env_clear`, dossier `/`, `kill_on_drop`) : l'image sur l'entrée standard, la réponse sur la sortie, un octet (`j`, `p`, `n` refus, `l` trop grande) puis les octets produits. Le profil `release` est `panic = "abort"` : une panique d'un décodeur dans le serveur l'arrêterait tout entier ; dans un enfant, elle ne coûte que `not_an_image`. La mémoire du décodage est rendue au système à la sortie de l'enfant. Échéance 10 s (l'enfant est tué), un sémaphore de `available_parallelism` places (1 à 4), 20 s d'attente au plus (503 `busy`). Sans binaire désigné (tests de `lingot-web`), la réduction se fait dans `spawn_blocking`. **Depuis le rapport n° 45** : le binaire est `/proc/self/exe` (`self_binary`, repli `current_exe` sans `/proc`), toujours de la version qui sert ; protocole `__reduce-image <côté> <max_file_bytes> <octets>`, l'enfant lit exactement ces octets, écrit dans un tampon borné et répond `o` au-delà de `max_file_bytes` ; le serveur lit au plus `max_file_bytes + 1` octets, sans recopie. Avant de lire, l'enfant se borne (`confine`, `rustix`) : `PR_SET_NO_NEW_PRIVS`, `RLIMIT_AS` = `child_memory(octets)` (32 Mio + image + 96 Mio), `RLIMIT_DATA`, `RLIMIT_CPU` 11/12 s, `RLIMIT_NOFILE` 3, `RLIMIT_FSIZE` et `RLIMIT_CORE` 0 (pas de `RLIMIT_NPROC` : `jpeg-decoder` décode sur des fils ; pas de seccomp, voir le journal des décisions). Places : `places(cœurs, mémoire du groupe, max_image_input_bytes)`, le plus petit de 1..4 cœurs et de la moitié de la mémoire divisée par `child_memory`. Le serveur se rend non lisible par son propre compte au démarrage (`hide_from_same_user`, `PR_SET_DUMPABLE 0`) : `lingot backup` et `lingot monitor` passent par le socket et n'en dépendent pas.
- **Lecture.** JPEG : une sonde écrite à la main lit les segments (SOF0, SOF1, SOF2 seulement, 8 bits, 1 ou 3 composantes), compte les passes (64 au plus), exige la fin d'image (un fichier tronqué est refusé, là où le décodeur remplirait de gris), lit l'orientation EXIF dans APP1 et estime la mémoire du décodage, coefficients d'un JPEG progressif compris, avant tout décodage. `jpeg-decoder` décode ensuite à l'échelle (IDCT réduite 1/2, 1/4, 1/8) la plus petite qui garde au moins `n` px. PNG : `png` avec `Limits`, refus des APNG, orientation dans le bloc `eXIf`. WebP : `image-webp`, refus des animations, orientation dans le bloc `EXIF`. Plus de 50 Mpx ou de 64 Mio estimés : `file_too_large`. **Depuis le rapport n° 45** : la sonde JPEG lit aussi l'en-tête de chaque passe et compte ses octets (`Probe::covers` : 2 bits par bloc en séquentiel, 1 bit dans une passe DC progressive, chaque composante couverte, sinon `not_an_image`) ; `Plan::check` estime chaque étape (décodage, réduction, redressement, encodage) sous 62 Mio et n'optimise les tables de Huffman que s'il reste la place ; PNG : `iCCP` ignoré par `png`, lu par `png_metadata` et décompressé à 64 Kio au plus (`fdeflate`) ; WebP : tampons du décodeur comptés par pixel (avec ou sans perte, avec ou sans alpha). Le profil ICC passe par `icc::clean`, qui le valide et le reconstruit avec ses seules balises de couleur.
- **Calcul.** Réduction par moyenne des surfaces (deux passes séparables, alpha prémultiplié), orientation EXIF appliquée après la réduction, encodage JPEG qualité 85 4:2:0 Huffman optimisé avec profil ICC (64 Kio au plus), ou PNG (compression rapide) si un pixel n'est pas opaque. Aucun bloc EXIF, XMP ni commentaire n'est écrit.
- **Mesures** (Ryzen, binaire `release`, `crates/lingot-image/examples/reduce.rs`) : photo de 12 Mpx (4032 × 3024, 6,4 Mo, EXIF 6 et GPS) réduite à 1600 px en 0,16 s pour 36 Mio de pointe dans l'enfant, 271 Ko produits ; à 256 px, 0,07 s et 12 Mio ; 48 Mpx vers 1600 px, 0,17 s et 36 Mio ; JPEG progressif de 12 Mpx, 0,28 s et 56 Mio. Fil sous 0,5 cœur et 192 Mio (cgroup), photos de 6,4 Mo : 2,7 par seconde pour un client (384 ms chacune), 2,2 à 2,6 par seconde pour 8 ou 16 clients simultanés (la part de processeur borne ; latence médiane 3 s). Avec le budget au quart (48 Mio), 7 corps au plus sont lus à la fois : les envois en trop reçoivent 503 dès l'en-tête. Pointe du groupe entier (cache de pages compris) 130 à 173 Mio, du serveur 93 Mio, aucun arrêt pour manque de mémoire ; avec un budget au tiers (64 Mio), 16 clients menaient le groupe à 199,5 Mio, à 1,5 Mio de sa limite : d'où le quart.

### Export CSV d'une vue (8 décembre 2026)

`download ... as csv` (spécification, « Exports de documents ») : `ir::Download.csv` porte le nom du fichier, l'en-tête de chaque colonne (nom, ou index du message `csv.<vue>.<colonne>`) et son type scalaire, fixés par `lingot-check` (`pages::csv_download`). À l'exécution, module `lingot_web::csv`, sans dépendance nouvelle.

- **Lecture par paquets.** `App::csv_export` prend une place, puis lit le premier paquet sans attendre (`Job::next`) : un refus de la règle, un `check` ou un budget dépassé répondent alors comme une page, avant tout octet. Chaque paquet de 1 000 lignes est lu par `lingot_exec::run_view_export` (règle, `check`, puis la page de la vue au curseur, taille imposée) dans sa propre transaction de lecture, relâchée avant l'envoi. Les paquets suivants sont lus dans `spawn_blocking` par une tâche tokio et passés à la réponse par un canal borné à 2 paquets ; `live::Body::Export` les sert en `chunked`. Mémoire : deux paquets prêts plus celui en cours (≈ 3 × 80 Ko pour des lignes de 80 octets), quel que soit le nombre de lignes. Un export qui tient dans le premier paquet part en `Content-Length`.
- **Interruption.** L'erreur du corps (`live::Cut`) fait fermer la connexion par hyper sans le morceau final : dépassement de `max_export_rows` (lu `min(1 000, reste + 1)` lignes pour le savoir sans en lire davantage), refus survenu en route, arrêt du serveur, client qui ne prend rien pendant 30 s (`SEND_IDLE`). Chaque cas est noté au journal (`warn`, code `export_too_large`, `export_stopped`, `export_idle`, `export_failed`, ou le code de la vue). Un client parti ferme le canal : la tâche s'arrête au paquet suivant.
- **Places.** `Exports` : un compteur sous verrou, 8 au plus, 2 par compte ou par adresse ; la place (`Slot`) est rendue quand la tâche finit, quelle qu'en soit la cause. Au-delà : 503 `busy`, `Retry-After: 5`.
- **Écriture.** `Format` (séparateur, virgule décimale) suit `Locale.decimal` de la langue de la requête ; BOM et en-têtes au premier paquet ; `text_cell` met entre guillemets et préfixe d'une apostrophe une cellule qui pourrait être une formule ; horodatage en heure locale par `tz::local_secs`.
- **Mesures** (Ryzen, binaire `release`, vue `page 500` triée par `created_at desc, id desc`, 1 000 000 de lignes de 4 colonnes, ≈ 70 Mo de CSV) : 1,03 s de bout en bout par `curl`. Avec `LINGOT_CACHE_MB=16` (pour lire la mémoire du serveur et non le cache de redb) : 1,02 s, résident de base ≈ 11 Mio, pointe 39 Mio ; deux exports simultanés 66 Mio ; client lent (lecture limitée) stable à 83 Mio. Avec le cache par défaut de 512 Mio, le résident monte de 54 à 136 Mio au premier export (pages de redb mises en cache), puis reste à 156 Mio aux suivants. Test `crates/lingot-cli/tests/csv_export.rs` (binaire de test, profil de développement optimisé) : 1 000 000 de lignes, 78,7 Mo en 2,95 s dont 1 s de pause du client, résident 30 Mio avant, 36 Mio pendant la pause, pointe 58 Mio.

### En-têtes

Chaque réponse HTML porte `Content-Security-Policy: default-src 'self'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff` et `Referrer-Policy: same-origin`. Le v0 n'envoie aucun JavaScript.

### Compression et TLS

Pas de TLS dans le v0 : le serveur écoute en HTTP. La compression des réponses est facultative ; si elle est ajoutée, elle est consignée, car elle pèse sur les mesures.

### Rangement d'un fichier, débit des extensions (12 décembre 2026)

Après le contre-essai n° 63 (`docs/08-decisions.md`).

- **Garde d'un rangement** (`lingot-web/src/placing.rs`). Un fichier (reçu ou produit par un module) est rangé sur un fil bloquant. La garde `Kept` est créée sur ce fil avant le premier octet : elle porte la place tenue dans le magasin (`Hold`) et la part de quota réservée (`Reservation`, `lingot-store/src/objects.rs`). Une tâche `tokio` abandonnée ne peut pas rendre ce qu'un fil bloquant écrit encore ; c'est donc le fil qui rend la garde, et son `Drop` retire l'objet sans référence, sur un fil bloquant (un retrait parle au disque ou au seau). Les gardes d'une action (`Placed`) sont rendues à sa fin.
- **Écriture détachée.** Quand une action tient des fichiers, son écriture part dans une tâche détachée de la requête : le fil d'écriture exécute une transaction en file même si le demandeur a disparu, et la garde ne doit pas retirer un objet que cette transaction va référencer. La tâche rend les gardes après la validation.
- **Quotas.** `Inflight::reserve` additionne les octets en cours à ceux que la base compte ; la transaction rejuge (`Quota`) avec la vérité de la base.
- **Arrêt.** Après la fermeture des connexions, le processus attend au plus 5 s que `Inflight::in_flight()` retombe à zéro, base encore ouverte.
- **Deux comptes de carburant** (`lingot-web/src/extgate.rs`). `Entry.spent` (tout appel) et `Entry.tx_spent` (appels faits dans la transaction), bornés par `budgets_per_minute × fuel` et par `budgets_per_minute × 100 000 000` (`lingot_check::ir::ext_tx_fuel_per_minute`).
- **Mémoire des exports** (`extgate::Memory`). Une route `download ... through` entre dans la porte, puis réserve la mémoire de son document par quarts de `file_bytes` à mesure qu'il grandit, sur le même fil bloquant que la lecture et l'appel ; le fichier rendu reste compté jusqu'au dernier octet de la réponse (`Bytes::from_owner`).

## Import

`lingot import <app> --dir <dossier>` lit un fichier `<table>.csv` par table, avec en-tête. Les `id` sont fournis par le fichier et les compteurs sont ajustés. `auth_user.csv` porte `id,email,password` en clair : les mots de passe sont hachés à l'import, en parallèle sur tous les cœurs (30 ms de processeur par compte au coût entier, 0,6 ms sous `[auth] import_password_cost = "reduced"`) ; l'import dit le nombre, le coût et le temps. L'import écrit par lots et construit les index à la fin.

## Export (7 décembre 2026)

`lingot export <app> <dossier>` (module `lingot_store::export`) lit une transaction de lecture redb et parcourt l'arbre de chaque table dans l'ordre des clés : chaque ligne est lue colonne par colonne dans ses octets (le texte sans copie), écrite en CSV dans un tampon d'un mégaoctet, sans passer par les index. Les fichiers naissent dans un dossier temporaire voisin, en `0600`, synchronisés ; le manifeste `lingot-export.csv` s'écrit en dernier ; le dossier est renommé sous le nom demandé. Serveur en marche, redb n'admet pas un second processus : la commande demande une sauvegarde à chaud par la socket du serveur (même chemin que `lingot backup`), sous le nom d'un fichier temporaire de sauvegarde de `backup_dir` (retiré par `sweep_orphans` si la commande est tuée), l'exporte, puis la retire. `lingot import` reconnaît le manifeste et lit alors le dossier de façon exacte (`null`, texte vide, compteurs, nombre de lignes).

Fichiers téléversés (8 décembre 2026, module `lingot_store::filedir`) : l'export écrit le contenu de chaque fichier, lu dans l'arbre `files` de la même transaction, sous `files/<référence>/<nom d'origine>` (dossiers `0700`), et le CSV porte ce chemin ; le manifeste ajoute `lingot-files,<nombre>,<prochaine référence>`. L'import (`import_dir_limited`, borné par `[uploads] max_file_bytes`) contrôle le chemin sans toucher au disque, puis ouvre chaque segment par `symlink_metadata` (jamais un lien, un dossier puis un fichier ordinaire), vérifie après ouverture que le fichier ouvert est celui contrôlé (périphérique et inode), lit au plus `max_file_bytes + 1` octets, reconnaît le type au contenu, et range le contenu dans la transaction de sa table. D'un export, il reprend la référence (donc l'`ETag`), refuse une référence déjà prise, compare le nombre de fichiers au manifeste et reprend le compteur `seq.files`.

## Ce qui est mesuré dès le v0

Le serveur expose `GET /_lingot/health`. En mode `serve`, il journalise par requête la durée totale et la durée passée dans redb, pour lire les mesures du POC.

### Supervision intégrée (8 décembre 2026)

Module `lingot_web::monitor`, sans dépendance nouvelle.

- **Collecte** (`mod.rs`, `hist.rs`). `Routes` est construit depuis le programme à chaque chargement (`Live::routes`) : une `RouteStats` par route déclarée, plus six cases fixes. `App::handle` résout la case (`Routes::slot`) depuis la cible du routeur, et en fin de requête appelle `Monitor::record` : compteurs atomiques `Relaxed` (statut, durée totale, temps redb séparé en lecture et écriture selon que la route écrit), histogramme log-linéaire de 216 cases atomiques (8 exactes puis 8 par octave jusqu'à 2^28 µs ; percentile au milieu de la case, ±6,25 %). Compteurs et histogramme sont en 8 bandes alignées sur 128 octets, une par fil (`stripe()`), additionnées au relevé : des requêtes simultanées sur la même route ne se disputent aucune ligne de cache (mesuré : 440 ns par requête sans bandes, 38 ns avec, 8 fils sur une route). Seuls les échecs touchent un verrou (codes par route, erreurs `5xx`) ; une requête n'entre dans le verrou des lentes que si elle dépasse strictement le seuil atomique, ou si l'heure a changé. Le fil d'écriture (`writer.rs`) mesure chaque transaction groupée : commits, écritures, échecs, histogramme des durées de commit.
- **Séries** (`series.rs`, `run.rs`). Un fil `lingot-monitor` s'éveille toutes les 10 s alignées : il relève un instantané des compteurs cumulés et des jauges (`/proc/self/status` et `stat`, taille de la base, `ReadTx::len` de l'arbre des sessions, compteurs des tâches), et à la clôture d'une case de chaque résolution range la différence avec l'instantané d'ouverture (percentiles calculés sur l'histogramme différence). Anneaux indexés par numéro de pas absolu : une case manquante (serveur arrêté) reste vide. 24 grandeurs serveur × (360 + 1 440 + 720) cases ≈ 512 Kio ; 6 grandeurs × (60 + 168) cases par route ≈ 14 Kio, 256 routes au plus. Compteurs d'une route : 8 bandes de 128 octets et 8 histogrammes de 1 728 octets, environ 15 Kio. Mémoire de la supervision, pour une application de 40 routes : environ 2 Mio ; pour 256 routes, environ 10 Mio (au-delà, 15 Kio par route déclarée, les séries par route s'arrêtant à 256), plus la file du journal (16 384 entrées, environ 2 Mio pleine).
- **Persistance** (`persist.rs`). Format binaire versionné (`LINGOTMON1`), séries, routes vues depuis moins de 7 jours, erreurs et lenteurs ; `.<fichier>.monitor` à côté de la base, `0600`, écrit par `tmp` + `sync_data` + `rename` toutes les 5 minutes et à l'arrêt, hors de toute transaction redb. Un fichier abîmé est ignoré (et réécrit) ; un fichier que le système refuse de lire (droits) est gardé tel quel : `run::load` ne retient alors aucun chemin, rien n'est écrit de toute la marche, et un avertissement part sur la console et au journal (`monitor_file_unreadable`). Le journal démarre avant cette lecture, pour pouvoir le dire.
- **Journal** (`journal.rs`). `Journal::send` fait un `try_send` sur une file `sync_channel` bornée ; le fil `lingot-log` écrit la console (texte ou JSON) et deux suites de segments JSONL, vide son tampon chaque seconde et fait le ménage chaque minute. Chaque entrée de requête passe d'abord par `Journal::admit`, à la source, avant d'être construite : un débit à crédit (GCRA, une heure théorique par classe dans un seul `AtomicU64`, mise à jour par compare-and-swap) de 20 `info`, 10 `warn` (4xx, échecs d'action, refus `busy` et 429) et 5 `error` (5xx) par seconde, avec un crédit de 60 secondes de ce débit ; au-delà, l'entrée est comptée (`journal_sampled`, `_warn`, `_error`, compteurs répartis par fil) et ni le disque ni la console ne la voient (après le rapport n° 44). `Caps::dest` range ensuite : tâches (même débit à crédit, 5 par seconde, `journal_sampled_jobs`), 5xx au-delà de 6 par minute et autres requêtes dans `journal-<µs>.jsonl` (16 Mio par segment, 128 Mio, 7 jours) ; événements du serveur et 5xx dans la limite de 6 par minute dans la part réservée `events-<µs>.jsonl` (4 Mio par segment, 16 Mio, 30 jours). Aucune requête anonyme n'écrit dans la part réservée, sauf une 5xx, et au plus 6 par minute (≈ 2,2 Mio par jour : 16 Mio tiennent plus de 7 jours). Rétention aux octets (le segment en cours compté plein) et à l'âge, jamais au nombre de fichiers ; au démarrage, le dernier segment de chaque suite est repris en ajout s'il a de la place (une ligne coupée par un arrêt brutal est close d'un saut de ligne). Débits retenus pour que 128 Mio durent des heures sous un déluge soutenu (lignes de 250 à 290 octets) : toutes classes saturées ensemble ≈ 10,6 Ko/s, 3 h 30 ; `GET` anonymes seuls, 7 h 20 ; 404 seuls, 13 h (`the_journal_lasts_hours_under_a_sustained_flood`). Le fil d'écriture dit sur la console, une fois par seconde au plus (au vidage du tampon, à chaque `flush` et à l'arrêt), combien de lignes n'ont pas été écrites depuis la fois précédente. Recherche (`search`) : lecture octet par octet des deux suites, du plus récent au plus ancien, ligne à ligne (une ligne qui n'est pas de l'UTF-8 est sautée et comptée), filtre sur la ligne brute puis sur ses champs, arrêt au nombre demandé ou à l'échéance ; fusion par date. La page `/logs` la lance dans `spawn_blocking`, 2 à la fois (sémaphore), échéance 2 s. Identifiant de requête : un numéro (24 bits aléatoires par démarrage, puis un compteur de 40 bits pris par blocs de 1 024 par fil) passé dans une permutation à clé de 64 bits (Feistel à 4 tours sur deux moitiés de 32 bits, clés tirées de la clé du serveur par HMAC) : bijective, donc unique ; sans la clé, ni ordre ni écart lisible. En 16 chiffres hexadécimaux, écrit dans l'en-tête sans allocation intermédiaire. Ligne console texte : méthode, route déclarée (sans sa méthode en tête), statut, durées, code. Le direct (`GET /_lingot/live`, servi avant le routeur) a sa case fixe : `live::note` y compte chaque flux ouvert et chaque refus 503 `busy` (`App::note_side`) et lui donne un `X-Request-Id`. Échange d'un ticket : `X-Forwarded-Proto` n'est lu que si `[server] proxies` est déclaré ; sinon l'adresse de la connexion doit être de boucle locale (`access::exchange_allowed_on`) ; le `POST` exige un corps de formulaire et une origine du même site (`access::same_origin`). Ce septième en-tête d'une page faisait agrandir la table d'en-têtes de hyper (6 places par défaut) : `base()` la crée avec 12 places (mesuré : 280 ns pour remplir 6 en-têtes, 550 ns pour 7 avec agrandissement, 415 ns pour 7 dans une table dimensionnée, identifiant compris).
- **Pages** (`page.rs`, `access.rs`). Routes cachées du routeur (`hidden`) : sans accès, la réponse d'une route inconnue. Ticket et cookie : 32 octets aléatoires, gardés en mémoire sous leur HMAC par la clé du serveur (8 tickets, 16 sessions au plus), comparés en temps constant. `GET /_lingot/monitor?ticket=` vérifie le ticket sans le consommer (`Access::ticket_ok`) et sert un formulaire ; `POST /_lingot/monitor` (`Target::MonitorRedeem`, corps de 1 Kio au plus) l'échange. `access::exchange_allowed` refuse l'échange en `http://` hors boucle locale (cookie `Secure`). Mesures JSON sous `/_lingot/monitor/json` (couvert par `Path=/_lingot/monitor`) et `/_lingot/monitor.json` (ancien chemin, en-tête de l'opérateur). Tickets délivrés seulement par la socket Unix (`backup.rs` : demandes `lingot-monitor 1` et `lingot-monitor-ticket 1`). Graphiques : SVG rendus côté serveur, au plus 180 colonnes (les cases sont regroupées au-delà), une info-bulle `<title>` par colonne ; palette bleu, orange, vert d'eau, rouge réservé aux erreurs, mode sombre par `prefers-color-scheme`.
- **Alertes** (`alerts.rs`). Évaluées à la clôture de chaque minute ; envoi par `client::Client` (TLS vérifié) dans une tâche à part. L'alerte `p95` ne juge pas « (no route) » ni les routes du serveur (`alerts::judged`), sauf la connexion OIDC ; elles restent dans les mesures. Le secret du webhook est dans `Program::secret_names` : `lingot serve` ne démarre pas sans lui ; en `dev`, un envoi sans secret écrit `alert_not_delivered`.

## Traductions (8 décembre 2026)

- **`lingot-check::i18n`.** Table des langues connues (règle de pluriel, séparateurs, mois, motifs de date), lecture des catalogues (analyseur TOML plat écrit à la main, sans dépendance), contrôle de l'accord entre langues et des clés appelées. Chaque message est compilé en une suite de morceaux (`Text`, `Arg(i)`), les paramètres triés par nom ; le programme porte `I18n { keys, langs }`. Un catalogue fautif rend `Keys::Broken` : les appels ne sont pas jugés une seconde fois.
- **Gabarits.** `{{t ...}}` compile en `Op::Msg { key, args, ctx }`, résolu par indice : aucune recherche par nom à l'exécution. Le contexte (texte ou attribut) est fixé à la compilation, comme pour toute sortie.
- **`lingot-web::lang`.** Choix de la langue (cookie, puis `Accept-Language`, puis défaut), mise en forme des valeurs (`int`, `decimal`, `date`, `timestamp` au fuseau du serveur) et rendu d'un message. La langue choisie est un indice posé une fois par requête dans le rendu, page et mise en page comprises ; `Content-Language` suit.
- **Route.** `GET /_lingot/lang/<code>` par langue déclarée (cible `Target::Lang`), visible dans la supervision comme une route déclarée.
- **Développement.** `lingot dev` relit aussi `messages/`.
