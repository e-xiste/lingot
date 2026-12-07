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
pub const SYS_TREES: [&str; 9] = [
    "meta",
    "journal",
    "auth/pw",
    "auth/sessions",
    "auth/tokens",
    "files",
    "jobs",
    "jobs/due",
    "jobs/by-effect",
];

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

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    pub ty: ColType,
    pub not_null: bool,
    pub default: DefaultKind,
    /// Table référencée et `on delete cascade` (sinon `restrict`).
    pub references: Option<(usize, bool)>,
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
    pub cascade: bool,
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
                tables.push_str(&format!("  {} {:?} {} {:?}\n", c.name, c.ty, c.not_null, c.references));
            }
            for i in &t.indexes {
                indexes.push_str(&format!("{} {} {:?}\n", self.trees[i.tree], i.unique, i.cols));
            }
        }
        (tables, indexes)
    }
}
