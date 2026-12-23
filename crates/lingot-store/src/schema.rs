//! Schéma physique : tables, colonnes, index, arbres redb.

use crate::codec::{KeyCol, RowLayout};
use crate::value::{ColType, Value};

/// Arbres système, toujours présents, dans cet ordre.
pub const TREE_META: usize = 0;
pub const TREE_JOURNAL: usize = 1;
pub const TREE_AUTH_PW: usize = 2;
pub const TREE_AUTH_SESSIONS: usize = 3;
pub const TREE_AUTH_TOKENS: usize = 4;
/// Contenu des fichiers téléversés d'avant le magasin d'objets (format 4) :
/// clé = référence (8 octets, gros-boutiste), valeur = les octets. Depuis le
/// 10 décembre 2026, un fichier neuf va au magasin (`TREE_FILE_REFS`) ;
/// `lingot migrate` y déplace ces contenus.
pub const TREE_FILES: usize = 5;
/// File des appels sortants (`perform`) : clé = identifiant du travail
/// (8 octets, gros-boutiste), valeur = le travail encodé.
pub const TREE_JOBS: usize = 6;
/// Échéancier des travaux en attente : clé = instant de la prochaine
/// tentative puis identifiant, valeur vide. Le livreur ne lit que lui.
pub const TREE_JOBS_DUE: usize = 7;
/// Le même échéancier rangé par effet : clé = nom de l'effet, un octet nul,
/// l'instant, l'identifiant. Le livreur y prend son tour à chaque effet :
/// un effet engorgé ne retarde pas les autres.
pub const TREE_JOBS_BY_EFFECT: usize = 8;
/// Travaux par lots (`in batches`) : clé = identifiant du travail (8 octets,
/// gros-boutiste), valeur = le travail encodé, curseur compris.
pub const TREE_BATCHES: usize = 9;
/// File des travaux par lots en attente : clé = compte de l'exécution (0 :
/// sans compte), identifiant de l'exécution d'action qui les a inscrits,
/// identifiant du travail ; valeur vide. Le premier travail de chaque
/// exécution est le seul à pouvoir avancer. (Avant le 7 décembre 2026 : sans
/// le compte ; `lingot-exec` récrit ces clés à sa première écriture.)
pub const TREE_BATCHES_QUEUE: usize = 10;
/// Jetons d'API rangés par compte : clé = compte (8 octets, gros-boutiste)
/// puis empreinte du jeton (la clé de `auth/tokens`), valeur vide. Révoquer
/// les jetons d'un compte ne lit que les siens. (Ajouté le 7 décembre 2026 :
/// `lingot-exec` le remplit à sa première écriture de jeton pour une base
/// créée avant.)
pub const TREE_AUTH_TOKENS_BY_USER: usize = 11;
/// Références des fichiers rangés dans le magasin d'objets (10 décembre
/// 2026) : clé = référence (8 octets, gros-boutiste), valeur = empreinte
/// SHA-256 (32 octets), taille et compte qui l'a envoyé (8 octets chacun,
/// petit-boutistes ; compte 0 : aucun). Voir `crate::objects`.
pub const TREE_FILE_REFS: usize = 12;
/// Objets du magasin : clé = empreinte SHA-256, valeur = nombre de
/// références puis taille (8 octets chacun, petit-boutistes). Un objet
/// absent d'ici n'est référencé par aucune ligne.
pub const TREE_OBJECTS: usize = 13;
/// Octets des fichiers de chaque compte (quota) : clé = compte (8 octets,
/// gros-boutiste), valeur = octets (8 octets, petit-boutiste).
pub const TREE_OBJECTS_BY_ACCOUNT: usize = 14;
/// Noms des arbres système.
///
/// Tout ajout d'arbre ici, comme tout changement de la forme de ce qui est
/// stocké (clés, valeurs, entrées de `meta`), augmente `DATA_FORMAT`
/// (`crate::format`) : un binaire plus ancien refuse alors la base au lieu
/// de l'abîmer. Un nom d'arbre système ne commence jamais par `t/`, `u/` ni
/// `i/` : ces préfixes sont ceux des arbres de l'application (voir
/// `is_application_tree`). Un nom n'est jamais retiré ni réutilisé.
pub const SYS_TREES: [&str; 15] = [
    "meta",
    "journal",
    "auth/pw",
    "auth/sessions",
    "auth/tokens",
    "files",
    "jobs",
    "jobs/due",
    "jobs/by-effect",
    "batches",
    "batches/queue",
    "auth/tokens/by-user",
    "files/refs",
    "objects",
    "objects/by-account",
];

/// Arbre d'une table (`t/<table>`) ou d'un index (`u/<table>/<nom>`,
/// `i/<table>/<nom>`) de l'application : il suit la source, et une migration
/// peut le vider quand la source retire sa table ou son index. Tout autre
/// arbre est un arbre système : il appartient au binaire.
pub fn is_application_tree(name: &str) -> bool {
    ["t/", "u/", "i/"].iter().any(|p| name.starts_with(p))
}

/// Indice de la table intégrée `auth_user`.
pub const TABLE_AUTH_USER: usize = 0;

#[derive(Clone, Debug, PartialEq)]
pub enum DefaultKind {
    None,
    Const(Value),
    Now,
    Today,
    SessionUser,
    /// `default session.visitor` (issue #5) : colonne `text` qui porte le
    /// navigateur qui a écrit la ligne.
    SessionVisitor,
}

/// Ce que devient une ligne enfant quand la ligne qu'elle référence est
/// supprimée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnDelete {
    /// La suppression est refusée tant qu'une ligne enfant existe.
    Restrict,
    /// La ligne enfant est supprimée aussi.
    Cascade,
    /// La colonne de la ligne enfant passe à `null`.
    SetNull,
}

impl OnDelete {
    /// Tel qu'il s'écrit dans la source, après `on delete`.
    pub fn keyword(self) -> &'static str {
        match self {
            OnDelete::Restrict => "restrict",
            OnDelete::Cascade => "cascade",
            OnDelete::SetNull => "set null",
        }
    }

    pub fn from_keyword(s: &str) -> Option<OnDelete> {
        [OnDelete::Restrict, OnDelete::Cascade, OnDelete::SetNull]
            .into_iter()
            .find(|o| o.keyword() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    pub ty: ColType,
    pub not_null: bool,
    pub default: DefaultKind,
    /// Table référencée et comportement à la suppression de la ligne
    /// référencée.
    pub references: Option<(usize, OnDelete)>,
    /// `max_bytes <n>` sur une colonne `text` (13 décembre 2026) : octets
    /// que la colonne garde au plus, à la place de `rows::TEXT_MAX_BYTES`.
    /// `None` : le défaut. C'est une règle d'écriture, pas une forme de
    /// stockage : elle n'entre ni dans l'empreinte du schéma ni dans le
    /// modèle de migration.
    pub max_bytes: Option<usize>,
}

impl ColumnDef {
    /// Octets qu'une valeur `text` de cette colonne peut peser.
    pub fn text_limit(&self) -> usize {
        self.max_bytes.unwrap_or(crate::rows::TEXT_MAX_BYTES)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct IndexDef {
    pub name: String,
    pub tree: usize,
    pub cols: Vec<KeyCol>,
    /// Index d'une contrainte `unique` : clé = colonnes, valeur = `id`.
    /// Sinon : clé = colonnes puis `id`, valeur vide.
    pub unique: bool,
}

/// Une clé étrangère qui pointe vers cette table.
#[derive(Clone, Debug, PartialEq)]
pub struct ChildRef {
    pub table: usize,
    pub col: usize,
    /// Index de la table enfant dont la première colonne est `col`.
    pub index: usize,
    pub on_delete: OnDelete,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableDef {
    pub name: String,
    pub tree: usize,
    pub cols: Vec<ColumnDef>,
    pub layout: RowLayout,
    pub indexes: Vec<IndexDef>,
    pub children: Vec<ChildRef>,
    /// `with history` : la table de son historique (`history(<nom>)`), où
    /// chaque écriture d'une ligne ajoute une entrée dans la même
    /// transaction (`rows::record_history`).
    pub history: Option<usize>,
    /// Index de recherche plein texte déduits des vues qui cherchent dans
    /// cette table (`matches(...)`), maintenus à chaque écriture de ligne
    /// (`crate::search`).
    pub searches: Vec<crate::search::SearchDef>,
    /// Index comptés (issue #29, `counts.rs`) : une entrée par valeur
    /// distincte des colonnes, le nombre de lignes pour valeur. Jamais dans
    /// `indexes` : ils ne portent pas d'`id`, et rien d'autre qu'un agrégat
    /// ne doit les prendre pour un index.
    pub counts: Vec<IndexDef>,
    /// Sur la table d'un historique (`history(<t>)`) seulement : la rétention
    /// de `with history keep <n> days`. Le serveur retire, par tranches
    /// bornées, les entrées plus vieilles (`rows::purge_history`) ; `None` :
    /// l'historique garde tout.
    pub keep_days: Option<u32>,
}

impl TableDef {
    pub fn col(&self, name: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.name == name)
    }
}

/// Colonnes propres d'une table d'historique, avant celles de sa table :
/// `id` (l'entrée, dans l'ordre des écritures), `row_id` (la ligne écrite),
/// `at` (l'instant de l'écriture, horloge de la source, à la seconde),
/// `author` (`session.user_id` de l'action, `null` sans utilisateur),
/// `action` (l'action qui a écrit) et `kind` (`insert`, `update` ou
/// `delete`). Une table qui déclare `with history` ne prend aucun de ces
/// noms pour ses propres colonnes.
pub const HISTORY_COLS: [&str; 6] = ["id", "row_id", "at", "author", "action", "kind"];

/// Nom de la table d'historique d'une table, tel que la source le lit :
/// `from history(notes) h`. Aucun nom de table déclaré ne peut le prendre.
pub fn history_name(table: &str) -> String {
    format!("history({table})")
}

/// La table dont `name` est l'historique, s'il en est un.
pub fn history_base(name: &str) -> Option<&str> {
    name.strip_prefix("history(")?.strip_suffix(')')
}

/// Colonnes de la table d'historique de `base` : les colonnes propres
/// (`HISTORY_COLS`), puis chaque colonne de `base` sauf `id`, au même type,
/// toutes facultatives, sans défaut ni référence. Une entrée garde les
/// valeurs de la ligne après l'écriture (avant, pour `delete`) ; une colonne
/// ajoutée plus tard est `null` dans les entrées plus anciennes.
pub fn history_columns(base: &TableDef) -> Vec<ColumnDef> {
    let own = [
        ColType::Id,
        ColType::Id,
        ColType::Timestamp,
        ColType::Id,
        ColType::Text,
        ColType::Text,
    ];
    let mut cols: Vec<ColumnDef> = HISTORY_COLS
        .iter()
        .zip(own)
        .enumerate()
        .map(|(i, (name, ty))| ColumnDef {
            name: name.to_string(),
            ty,
            // `id`, `row_id`, `at`, `action` et `kind` ont toujours une valeur.
            not_null: i != 3,
            default: DefaultKind::None,
            references: None,
            max_bytes: None,
        })
        .collect();
    cols.extend(base.cols.iter().skip(1).map(|c| ColumnDef {
        name: c.name.clone(),
        ty: c.ty,
        not_null: false,
        default: DefaultKind::None,
        references: None,
        // L'historique garde ce que la table a gardé.
        max_bytes: c.max_bytes,
    }));
    cols
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Schema {
    pub enums: Vec<(String, Vec<String>)>,
    pub tables: Vec<TableDef>,
    /// Noms de tous les arbres redb ; l'indice est l'identifiant de l'arbre.
    pub trees: Vec<String>,
}

impl Schema {
    pub fn table(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|t| t.name == name)
    }

    /// Valeurs des énumérations, pour les formes texte.
    pub fn enum_values(&self) -> Vec<Vec<String>> {
        self.enums.iter().map(|e| e.1.clone()).collect()
    }

    /// Empreinte lisible du schéma et de ses index, rangée dans `meta` pour
    /// détecter un changement au démarrage.
    pub fn fingerprint(&self) -> (String, String) {
        let mut tables = String::new();
        let mut indexes = String::new();
        for (name, vals) in &self.enums {
            tables.push_str(&format!("enum {name} {vals:?}\n"));
        }
        for t in &self.tables {
            tables.push_str(&format!("table {}\n", t.name));
            for c in &t.cols {
                // `restrict` et `cascade` gardent leur forme d'origine
                // (`false`, `true`) : l'empreinte d'une base déjà écrite ne
                // change pas.
                let references = match c.references {
                    None => "None".to_string(),
                    Some((rt, OnDelete::Restrict)) => format!("Some(({rt}, false))"),
                    Some((rt, OnDelete::Cascade)) => format!("Some(({rt}, true))"),
                    Some((rt, OnDelete::SetNull)) => format!("Some(({rt}, set null))"),
                };
                tables.push_str(&format!("  {} {:?} {} {references}\n", c.name, c.ty, c.not_null));
            }
            for i in &t.indexes {
                indexes.push_str(&format!("{} {} {:?}\n", self.trees[i.tree], i.unique, i.cols));
            }
            // Une table sans index de recherche garde son empreinte d'avant.
            // `buckets` : le format de l'index (une clé par mot et par
            // paquet de 256 `id`, 8 décembre 2026) ; une base dont l'index a
            // l'ancien format (une clé par mot et par ligne) a une autre
            // empreinte : `serve` refuse, `migrate` reconstruit.
            for i in &t.counts {
                indexes.push_str(&format!("{} count {:?}\n", self.trees[i.tree], i.cols));
            }
            for x in t.searches.iter().filter(|x| x.geo) {
                indexes.push_str(&format!("{} geo {:?} {:?} cells\n", self.trees[x.tree], x.part, x.cols));
            }
            for x in t.searches.iter().filter(|x| !x.geo && !x.tri) {
                indexes.push_str(&format!(
                    "{} search {:?} {:?} buckets\n",
                    self.trees[x.tree], x.part, x.cols
                ));
            }
            // Index de trigrammes (`contains`, 15 décembre 2026).
            for x in t.searches.iter().filter(|x| x.tri) {
                indexes.push_str(&format!("{} grams {:?} slices\n", self.trees[x.tree], x.cols));
            }
        }
        (tables, indexes)
    }
}
