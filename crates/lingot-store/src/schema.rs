//! Schéma physique : tables, colonnes, index, arbres redb.

use crate::codec::{KeyCol, RowLayout};
use crate::value::{ColType, Value};

/// Arbres système, toujours présents, dans cet ordre.
pub const TREE_META: usize = 0;
pub const TREE_JOURNAL: usize = 1;
pub const TREE_AUTH_PW: usize = 2;
pub const TREE_AUTH_SESSIONS: usize = 3;
pub const TREE_AUTH_TOKENS: usize = 4;
/// Contenu des fichiers téléversés : clé = référence (8 octets, gros-boutiste),
/// valeur = les octets. Hors des lignes : lire une ligne ne charge aucun
/// contenu.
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
/// Noms des arbres système.
///
/// Tout ajout d'arbre ici, comme tout changement de la forme de ce qui est
/// stocké (clés, valeurs, entrées de `meta`), augmente `DATA_FORMAT`
/// (`crate::format`) : un binaire plus ancien refuse alors la base au lieu
/// de l'abîmer. Un nom d'arbre système ne commence jamais par `t/`, `u/` ni
/// `i/` : ces préfixes sont ceux des arbres de l'application (voir
/// `is_application_tree`). Un nom n'est jamais retiré ni réutilisé.
pub const SYS_TREES: [&str; 12] = [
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
}

impl TableDef {
    pub fn col(&self, name: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.name == name)
    }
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
        }
        (tables, indexes)
    }
}
