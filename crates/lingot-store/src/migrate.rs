//! Migrations de schéma. La source est la vérité : pas de fichiers de
//! migration.
//!
//! La base garde un modèle lisible du schéma qu'elle contient (clé
//! `schema:model` de l'arbre `meta`). À l'ouverture, ce modèle est comparé au
//! schéma de la source : ce qui est sûr s'applique seul (table ou colonne
//! ajoutée, `not null` vérifié, énumération étendue), ce qui détruit ou
//! renomme exige une déclaration `migrate` dans la source. Le plan s'applique
//! dans une seule transaction d'écriture : un refus ne laisse rien de changé.

use crate::codec::RowLayout;
use crate::db::{Reader, Store, StoreError, WriteTx};
use crate::format;
use crate::import::{IndexError, rebuild_table_indexes};
use crate::rows::id_key;
use crate::schema::{DefaultKind, OnDelete, Schema, TREE_META, is_application_tree};
use crate::value::{ColType, Value, day_of, now_micros, write_text};
use std::ops::Bound;

const KEY_TABLES: &[u8] = b"schema:tables";
const KEY_INDEXES: &[u8] = b"schema:indexes";
const KEY_MODEL: &[u8] = b"schema:model";
/// Première ligne du modèle enregistré. La forme 2 est celle de la 1 ; seule
/// la tête change : les binaires d'avant `DATA_FORMAT`, qui ne relisent que
/// la forme 1, prennent un modèle de forme 2 pour un modèle absent, et ne
/// vident alors aucun arbre qu'ils ne connaissent pas (ils comparent la base
/// à leur propre schéma). C'est la seule protection possible contre eux :
/// ils ne lisent pas le format de la base.
const MODEL_HEAD: &str = "lingot-model 2";
/// Têtes relues : la forme 1 est celle des bases d'avant `DATA_FORMAT`.
const MODEL_HEADS: [&str; 2] = ["lingot-model 1", MODEL_HEAD];

/// Une déclaration `migrate` de la source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Directive {
    DropTable(String),
    /// Table, colonne.
    DropColumn(String, String),
    /// Ancien nom, nouveau nom.
    RenameTable(String, String),
    /// Table (son nom dans la source courante), ancien nom, nouveau nom.
    RenameColumn(String, String, String),
}

impl std::fmt::Display for Directive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Directive::DropTable(t) => write!(f, "migrate drop table {t};"),
            Directive::DropColumn(t, c) => write!(f, "migrate drop column {t}.{c};"),
            Directive::RenameTable(a, b) => write!(f, "migrate rename table {a} to {b};"),
            Directive::RenameColumn(t, a, b) => write!(f, "migrate rename column {t}.{a} to {b};"),
        }
    }
}

/// Une migration refusée : ce qui l'empêche, et quoi écrire pour la rendre
/// possible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub fix: String,
    /// Le plan qui était en cours, quand ce sont les lignes de la base qui
    /// l'ont fait refuser ; vide quand aucun plan n'a pu être établi.
    pub plan: Vec<String>,
}

impl Refusal {
    fn new(message: impl Into<String>, fix: impl Into<String>) -> Refusal {
        Refusal {
            message: message.into(),
            fix: fix.into(),
            plan: Vec::new(),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}\n  fix: {}", self.message, self.fix)
    }
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        Refusal::new(
            e.to_string(),
            "check that the data file is readable and writable and that the disk is not full, then retry",
        )
    }
}

/// Ce que fait `sync` quand le schéma de la source diffère de celui de la
/// base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `lingot serve` : ne migre jamais ; refuse en montrant le plan.
    Refuse,
    /// `lingot migrate`, `lingot dev` : applique le plan.
    Apply,
    /// `lingot migrate --dry-run` : déroule tout le plan sur les données, puis
    /// abandonne la transaction.
    DryRun,
}

/// Résultat d'un `sync` accepté.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Une ligne par opération ; vide quand il n'y avait rien à migrer.
    pub plan: Vec<String>,
    /// Le plan a été écrit dans la base.
    pub applied: bool,
}

// ---- Modèle enregistré ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelColumn {
    pub name: String,
    /// `id`, `int`, `bool`, `text`, `date`, `timestamp`, `file` ou
    /// `enum:<nom>`.
    pub ty: String,
    pub not_null: bool,
    /// Nom de la table référencée.
    pub references: Option<String>,
    /// Comportement à la suppression de la ligne référencée. `None` sans
    /// référence, et pour un modèle enregistré avant que Lingot ne le note.
    pub on_delete: Option<OnDelete>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTable {
    pub name: String,
    pub cols: Vec<ModelColumn>,
    /// Rétention d'un historique (`with history keep <n> days`), ligne
    /// `  keep <n> days` du modèle. Un modèle enregistré avant elle n'en a
    /// pas : l'historique gardait tout.
    pub keep_days: Option<u32>,
}

impl ModelTable {
    fn col(&self, name: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.name == name)
    }
}

/// Le schéma tel que la base le contient : de quoi relire ses lignes et le
/// comparer, par les noms, à celui de la source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub enums: Vec<(String, Vec<String>)>,
    pub tables: Vec<ModelTable>,
    pub trees: Vec<String>,
}

fn type_name(schema: &Schema, ty: ColType) -> String {
    match ty {
        ColType::Id => "id".into(),
        // Une durée n'est jamais une colonne.
        ColType::Int | ColType::Interval => "int".into(),
        ColType::Bool => "bool".into(),
        ColType::Text => "text".into(),
        ColType::Date => "date".into(),
        ColType::Timestamp => "timestamp".into(),
        ColType::File => "file".into(),
        ColType::Enum(e) => match schema.enums.get(e as usize) {
            Some((name, _)) => format!("enum:{name}"),
            None => "enum:".into(),
        },
        // L'échelle fait partie du type : la changer est un changement de
        // type, que la migration refuse.
        ColType::Decimal(s) => format!("decimal({s})"),
        ColType::Json => "json".into(),
    }
}

/// Type physique d'un type du modèle. Le rang de l'énumération ne compte pas
/// pour la disposition des lignes.
fn col_type(ty: &str) -> Option<ColType> {
    Some(match ty {
        "id" => ColType::Id,
        "int" => ColType::Int,
        "bool" => ColType::Bool,
        "text" => ColType::Text,
        "date" => ColType::Date,
        "timestamp" => ColType::Timestamp,
        "file" => ColType::File,
        "json" => ColType::Json,
        t if t.starts_with("enum:") => ColType::Enum(0),
        t if t.starts_with("decimal(") => {
            let scale: u8 = t.strip_prefix("decimal(")?.strip_suffix(')')?.parse().ok()?;
            if !(1..=crate::value::DECIMAL_MAX_SCALE).contains(&scale) {
                return None;
            }
            ColType::Decimal(scale)
        }
        _ => return None,
    })
}

/// Type tel qu'il s'écrit dans la source.
fn shown(ty: &str) -> &str {
    ty.strip_prefix("enum:").unwrap_or(ty)
}

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

impl Model {
    pub fn of(schema: &Schema) -> Model {
        Model {
            enums: schema.enums.clone(),
            tables: schema
                .tables
                .iter()
                .map(|t| ModelTable {
                    name: t.name.clone(),
                    cols: t
                        .cols
                        .iter()
                        .map(|c| ModelColumn {
                            name: c.name.clone(),
                            ty: type_name(schema, c.ty),
                            not_null: c.not_null,
                            references: c.references.map(|(rt, _)| schema.tables[rt].name.clone()),
                            on_delete: c.references.map(|r| r.1),
                        })
                        .collect(),
                    keep_days: t.keep_days,
                })
                .collect(),
            trees: schema.trees.clone(),
        }
    }

    fn table(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|t| t.name == name)
    }

    /// Forme texte, une ligne par élément :
    ///
    /// ```text
    /// lingot-model 2
    /// enum color
    ///   value red
    /// table notes
    ///   column id id not null
    ///   column owner id not null references auth_user
    ///     on delete cascade
    /// tree t/notes
    /// ```
    ///
    /// La ligne `on delete` suit sa colonne : un modèle enregistré sans elle
    /// se relit, le comportement y est seulement inconnu.
    pub fn to_text(&self) -> String {
        let mut out = String::from(MODEL_HEAD);
        out.push('\n');
        for (name, values) in &self.enums {
            out.push_str(&format!("enum {name}\n"));
            for v in values {
                out.push_str("  value ");
                escape(v, &mut out);
                out.push('\n');
            }
        }
        for t in &self.tables {
            out.push_str(&format!("table {}\n", t.name));
            for c in &t.cols {
                out.push_str(&format!("  column {} {}", c.name, c.ty));
                if c.not_null {
                    out.push_str(" not null");
                }
                if let Some(r) = &c.references {
                    out.push_str(&format!(" references {r}"));
                }
                out.push('\n');
                if let Some(o) = c.on_delete {
                    out.push_str(&format!("    on delete {}\n", o.keyword()));
                }
            }
            if let Some(d) = t.keep_days {
                out.push_str(&format!("  keep {d} days\n"));
            }
        }
        for t in &self.trees {
            out.push_str(&format!("tree {t}\n"));
        }
        out
    }

    /// Relit la forme texte. `None` : ce n'est pas un modèle de cette version.
    pub fn parse(text: &str) -> Option<Model> {
        let mut lines = text.lines();
        if !MODEL_HEADS.contains(&lines.next()?) {
            return None;
        }
        let mut m = Model::default();
        // Ce que la dernière ligne de tête a ouvert : une énumération ou une table.
        let mut in_enum = false;
        for line in lines {
            if let Some(v) = line.strip_prefix("  value ") {
                if !in_enum {
                    return None;
                }
                m.enums.last_mut()?.1.push(unescape(v));
            } else if let Some(o) = line.strip_prefix("    on delete ") {
                // Après une colonne qui référence une table, une fois.
                let col = m.tables.last_mut().filter(|_| !in_enum)?.cols.last_mut()?;
                if col.references.is_none() || col.on_delete.is_some() {
                    return None;
                }
                col.on_delete = Some(OnDelete::from_keyword(o)?);
            } else if let Some(rest) = line.strip_prefix("  keep ") {
                // Après les colonnes d'une table, une fois.
                let t = m.tables.last_mut().filter(|_| !in_enum)?;
                if t.keep_days.is_some() {
                    return None;
                }
                t.keep_days = Some(rest.strip_suffix(" days")?.parse().ok().filter(|d| *d > 0)?);
            } else if let Some(rest) = line.strip_prefix("  column ") {
                if in_enum {
                    return None;
                }
                let mut words = rest.split(' ');
                let name = words.next()?.to_string();
                let ty = words.next()?.to_string();
                col_type(&ty)?;
                let mut col = ModelColumn {
                    name,
                    ty,
                    not_null: false,
                    references: None,
                    on_delete: None,
                };
                while let Some(w) = words.next() {
                    match w {
                        "not" if words.next() == Some("null") => col.not_null = true,
                        "references" => col.references = Some(words.next()?.to_string()),
                        _ => return None,
                    }
                }
                m.tables.last_mut()?.cols.push(col);
            } else if let Some(name) = line.strip_prefix("enum ") {
                in_enum = true;
                m.enums.push((name.to_string(), Vec::new()));
            } else if let Some(name) = line.strip_prefix("table ") {
                in_enum = false;
                m.tables.push(ModelTable {
                    name: name.to_string(),
                    cols: Vec::new(),
                    keep_days: None,
                });
            } else if let Some(name) = line.strip_prefix("tree ") {
                m.trees.push(name.to_string());
            } else if !line.is_empty() {
                return None;
            }
        }
        // Toute table a au moins sa colonne `id`.
        if m.tables.iter().any(|t| t.cols.is_empty()) {
            return None;
        }
        Some(m)
    }
}

// ---- Plan ----

/// D'où vient une colonne de la nouvelle disposition.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// Colonne de l'ancienne ligne.
    Old(usize),
    /// Colonne nouvelle : son défaut, ou `null`.
    Fill(Value),
}

/// Ce qu'il faut faire d'une table de la source.
#[derive(Debug)]
struct TablePlan {
    /// Table de l'ancien modèle dont elle reprend les lignes ; `None` : créée.
    old: Option<usize>,
    old_layout: Option<RowLayout>,
    cols: Vec<Source>,
    /// Les lignes changent de disposition.
    rewrite: bool,
    /// La table change de nom, donc d'arbre.
    moved: bool,
    /// Colonnes qui deviennent `not null` : (nom, colonne de l'ancienne ligne).
    new_not_null: Vec<(String, usize)>,
    /// Clés étrangères à vérifier : colonnes de la nouvelle ligne.
    foreign_keys: Vec<usize>,
    /// Colonnes `file` supprimées : colonnes de l'ancienne ligne.
    dropped_files: Vec<usize>,
    reindex: bool,
}

#[derive(Debug)]
struct Plan {
    lines: Vec<String>,
    /// Une entrée par table de la source, dans son ordre.
    tables: Vec<TablePlan>,
    /// Tables de l'ancien modèle à supprimer.
    dropped: Vec<usize>,
}

/// Le schéma de la source, le modèle de la base et la liste d'arbres qui
/// couvre les deux : ceux de la source d'abord, aux mêmes indices.
struct Ctx<'a> {
    schema: &'a Schema,
    old: &'a Model,
    trees: Vec<String>,
}

fn table_tree(name: &str) -> String {
    format!("t/{name}")
}

fn seq_key(name: &str) -> Vec<u8> {
    format!("seq:{name}").into_bytes()
}

impl Ctx<'_> {
    fn tree(&self, name: &str) -> Result<usize, StoreError> {
        self.trees
            .iter()
            .position(|t| t == name)
            .ok_or_else(|| StoreError(format!("tree `{name}` is missing from the recorded schema")))
    }

    fn old_tree(&self, oi: usize) -> Result<usize, StoreError> {
        self.tree(&table_tree(&self.old.tables[oi].name))
    }
}

fn count_rows(r: &impl Reader, tree: usize) -> Result<u64, StoreError> {
    let mut n = 0u64;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })?;
    Ok(n)
}

fn is_empty(r: &impl Reader, tree: usize) -> Result<bool, StoreError> {
    let mut any = false;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        any = true;
        Ok(false)
    })?;
    Ok(!any)
}

fn rows_text(n: u64) -> String {
    if n == 1 { "1 row".into() } else { format!("{n} rows") }
}

/// Un littéral tel qu'il s'écrit dans la source.
fn literal(schema: &Schema, ty: ColType, v: &Value) -> String {
    let mut s = String::new();
    write_text(v, ty, &schema.enum_values(), &mut s);
    match v {
        Value::Text(_) | Value::Enum(_) | Value::Date(_) | Value::Ts(_) => format!("'{}'", s.replace('\'', "''")),
        _ => s,
    }
}

fn list(values: &[String]) -> String {
    let quoted: Vec<String> = values.iter().map(|v| format!("'{}'", v.replace('\'', "''"))).collect();
    quoted.join(", ")
}

/// Lignes de l'empreinte des index qui concernent une table.
fn index_lines<'a>(fingerprint: &'a str, table: &str) -> Vec<&'a str> {
    fingerprint
        .lines()
        .filter(|l| {
            let tree = l.split(' ').next().unwrap_or("");
            tree.split('/').nth(1) == Some(table)
        })
        .collect()
}

/// Compare le modèle de la base au schéma de la source. Ne lit de la base
/// que le nombre de lignes de chaque table.
fn build_plan(r: &impl Reader, cx: &Ctx, directives: &[Directive], old_indexes: Option<&str>) -> Result<Plan, Refusal> {
    let (schema, old) = (cx.schema, cx.old);
    let new_indexes = schema.fingerprint().1;
    let now = now_micros().div_euclid(1_000_000) * 1_000_000;
    let mut lines: Vec<String> = Vec::new();

    // Quelle table de la base chaque table de la source reprend : un
    // renommage déclaré d'abord, le même nom sinon.
    let mut origin: Vec<Option<usize>> = vec![None; schema.tables.len()];
    let mut taken = vec![false; old.tables.len()];
    for (ti, t) in schema.tables.iter().enumerate() {
        if old.table(&t.name).is_some() {
            continue;
        }
        // Remonte les renommages : `a` vers `b` puis `b` vers `c` mène de
        // `c` à la table `a` d'une base restée deux versions en arrière.
        let mut name = t.name.as_str();
        for _ in 0..directives.len() {
            let Some(from) = directives.iter().find_map(|d| match d {
                Directive::RenameTable(a, b) if b == name => Some(a.as_str()),
                _ => None,
            }) else {
                break;
            };
            if let Some(oi) = old.table(from)
                && !taken[oi]
            {
                origin[ti] = Some(oi);
                taken[oi] = true;
                break;
            }
            name = from;
        }
    }
    for (ti, t) in schema.tables.iter().enumerate() {
        if let Some(oi) = old.table(&t.name)
            && !taken[oi]
        {
            origin[ti] = Some(oi);
            taken[oi] = true;
        }
    }
    // Nom, dans la source, d'une table de la base.
    let new_name = |old_name: &str| -> Option<&str> {
        let oi = old.table(old_name)?;
        let ti = origin.iter().position(|o| *o == Some(oi))?;
        Some(schema.tables[ti].name.as_str())
    };

    let mut dropped = Vec::new();
    for (oi, ot) in old.tables.iter().enumerate() {
        if taken[oi] {
            continue;
        }
        let n = count_rows(r, cx.old_tree(oi)?)?;
        // Supprimée sous son nom, ou sous un nom que des renommages lui ont donné.
        let mut name = ot.name.as_str();
        let mut declared = false;
        for _ in 0..=directives.len() {
            if directives
                .iter()
                .any(|d| matches!(d, Directive::DropTable(t) if t == name))
            {
                declared = true;
                break;
            }
            let Some(next) = directives.iter().find_map(|d| match d {
                Directive::RenameTable(a, b) if a == name => Some(b.as_str()),
                _ => None,
            }) else {
                break;
            };
            name = next;
        }
        if !declared {
            return Err(Refusal::new(
                format!(
                    "table `{}` is in the data file ({}) but the source no longer declares it",
                    ot.name,
                    rows_text(n)
                ),
                format!(
                    "to delete the table and its rows, declare `migrate drop table {0};`; if it was renamed, declare `migrate rename table {0} to <new_name>;`",
                    ot.name
                ),
            ));
        }
        lines.push(format!("drop table {} ({})", ot.name, rows_text(n)));
        dropped.push(oi);
    }

    let mut extended: Vec<&str> = Vec::new();
    let mut tables = Vec::new();
    for (ti, t) in schema.tables.iter().enumerate() {
        let Some(oi) = origin[ti] else {
            lines.push(format!("create table {}", t.name));
            tables.push(TablePlan {
                old: None,
                old_layout: None,
                cols: Vec::new(),
                rewrite: false,
                moved: false,
                new_not_null: Vec::new(),
                foreign_keys: Vec::new(),
                dropped_files: Vec::new(),
                reindex: true,
            });
            continue;
        };
        let ot = &old.tables[oi];
        let n = count_rows(r, cx.old_tree(oi)?)?;
        let rows = rows_text(n);
        let moved = ot.name != t.name;
        if moved {
            lines.push(format!("rename table {} to {} ({rows})", ot.name, t.name));
        }
        // Quelle colonne de la base chaque colonne de la source reprend : le
        // même nom d'abord, un renommage déclaré sinon.
        let mut used = vec![false; ot.cols.len()];
        let mut origins: Vec<Option<usize>> = t.cols.iter().map(|c| ot.col(&c.name)).collect();
        for oc in origins.iter().flatten() {
            used[*oc] = true;
        }
        for (ci, c) in t.cols.iter().enumerate() {
            if origins[ci].is_some() {
                continue;
            }
            let mut name = c.name.as_str();
            for _ in 0..directives.len() {
                let Some(from) = directives.iter().find_map(|d| match d {
                    Directive::RenameColumn(dt, a, b) if *dt == t.name && b == name => Some(a.as_str()),
                    _ => None,
                }) else {
                    break;
                };
                if let Some(oc) = ot.col(from).filter(|oc| !used[*oc]) {
                    origins[ci] = Some(oc);
                    used[oc] = true;
                    break;
                }
                name = from;
            }
        }
        // Une colonne disparue sans déclaration : refusée avant de regarder
        // les colonnes nouvelles, dont l'une est peut-être son nouveau nom.
        for (oc, o) in ot.cols.iter().enumerate() {
            let mut name = o.name.as_str();
            let mut declared = false;
            for _ in 0..=directives.len() {
                if directives
                    .iter()
                    .any(|d| matches!(d, Directive::DropColumn(dt, dc) if *dt == t.name && dc == name))
                {
                    declared = true;
                    break;
                }
                let Some(next) = directives.iter().find_map(|d| match d {
                    Directive::RenameColumn(dt, a, b) if *dt == t.name && a == name => Some(b.as_str()),
                    _ => None,
                }) else {
                    break;
                };
                name = next;
            }
            if !used[oc] && !declared {
                return Err(Refusal::new(
                    format!(
                        "column `{}.{}` is in the data file ({rows}) but the source no longer declares it",
                        t.name, o.name
                    ),
                    format!(
                        "to delete the column and its values, declare `migrate drop column {0}.{1};`; if it was renamed, declare `migrate rename column {0}.{1} to <new_name>;`",
                        t.name, o.name
                    ),
                ));
            }
        }
        let mut cols = Vec::new();
        let mut new_not_null = Vec::new();
        let mut changed_fks = Vec::new();
        for (ci, c) in t.cols.iter().enumerate() {
            let ty = type_name(schema, c.ty);
            let from = origins[ci];
            if let Some(oc) = from
                && ot.cols[oc].name != c.name
            {
                lines.push(format!(
                    "rename column {}.{} to {} ({rows})",
                    t.name, ot.cols[oc].name, c.name
                ));
            }
            let reference = c.references.map(|(rt, _)| schema.tables[rt].name.as_str());
            let Some(oc) = from else {
                let fill = match &c.default {
                    DefaultKind::Const(v) => v.clone(),
                    DefaultKind::Now => Value::Ts(now),
                    DefaultKind::Today => Value::Date(day_of(now)),
                    DefaultKind::None | DefaultKind::SessionUser | DefaultKind::SessionVisitor => Value::Null,
                };
                if fill.is_null() && c.not_null && n > 0 {
                    let why = match c.default {
                        DefaultKind::SessionUser => " (`default session.user_id` has no user during a migration)",
                        DefaultKind::SessionVisitor => " (`default session.visitor` has no browser during a migration)",
                        _ => "",
                    };
                    return Err(Refusal::new(
                        format!(
                            "new column `{}.{}` is `not null` without a default the migration can use{why}, and the table has {rows}",
                            t.name, c.name
                        ),
                        format!(
                            "give the column a literal default (`{} {} not null default <literal>`), or declare it without `not null`",
                            c.name,
                            shown(&ty)
                        ),
                    ));
                }
                let mut line = format!("add column {}.{} {}", t.name, c.name, shown(&ty));
                if c.not_null {
                    line.push_str(" not null");
                }
                match &c.default {
                    DefaultKind::Const(v) => line.push_str(&format!(" default {}", literal(schema, c.ty, v))),
                    DefaultKind::Now => line.push_str(" default now()"),
                    DefaultKind::Today => line.push_str(" default today()"),
                    DefaultKind::None | DefaultKind::SessionUser | DefaultKind::SessionVisitor => {}
                }
                lines.push(format!("{line} ({rows})"));
                if reference.is_some() && !fill.is_null() {
                    changed_fks.push(ci);
                }
                cols.push(Source::Fill(fill));
                continue;
            };
            let o = &ot.cols[oc];
            if o.ty != ty {
                return Err(Refusal::new(
                    format!(
                        "column `{}.{}` changes type from `{}` to `{}`: a migration does not convert values",
                        t.name,
                        c.name,
                        shown(&o.ty),
                        shown(&ty)
                    ),
                    format!(
                        "keep `{0} {1}`, add a column of the new type under another name, copy the values with an action, then remove `{0}` and declare `migrate drop column {2}.{0};`",
                        o.name,
                        shown(&o.ty),
                        t.name
                    ),
                ));
            }
            if let ColType::Enum(e) = c.ty
                && let Some((name, new_values)) = schema.enums.get(e as usize)
                && let Some((_, old_values)) = old.enums.iter().find(|e| e.0 == *name)
                && old_values != new_values
            {
                if !new_values.starts_with(old_values) {
                    return Err(Refusal::new(
                        format!(
                            "enum `{name}` changes or reorders its existing values (data file: {}; source: {}): a row stores the rank of its value",
                            list(old_values),
                            list(new_values)
                        ),
                        format!(
                            "keep the existing values in their order and add new values at the end: `enum {name} ({}, ...);`",
                            list(old_values)
                        ),
                    ));
                }
                if !extended.contains(&name.as_str()) {
                    extended.push(name.as_str());
                    lines.push(format!(
                        "extend enum {name} with {}",
                        list(&new_values[old_values.len()..])
                    ));
                }
            }
            if c.not_null && !o.not_null {
                lines.push(format!("set not null {}.{} ({rows} checked)", t.name, c.name));
                new_not_null.push((c.name.clone(), oc));
            } else if !c.not_null && o.not_null {
                lines.push(format!("drop not null {}.{}", t.name, c.name));
            }
            let old_reference = o.references.as_deref().and_then(new_name);
            if reference != old_reference {
                match reference {
                    Some(parent) => {
                        lines.push(format!(
                            "add foreign key {}.{} -> {parent} ({rows} checked)",
                            t.name, c.name
                        ));
                        changed_fks.push(ci);
                    }
                    None => lines.push(format!("drop foreign key {}.{}", t.name, c.name)),
                }
            }
            cols.push(Source::Old(oc));
        }
        let mut dropped_files = Vec::new();
        for (oc, o) in ot.cols.iter().enumerate() {
            if used[oc] {
                continue;
            }
            lines.push(format!("drop column {}.{} ({rows})", t.name, o.name));
            if o.ty == "file" {
                dropped_files.push(oc);
            }
        }
        let rewrite = cols.len() != ot.cols.len() || cols.iter().enumerate().any(|(i, s)| *s != Source::Old(i));
        let types: Option<Vec<ColType>> = ot.cols.iter().map(|c| col_type(&c.ty)).collect();
        let Some(types) = types else {
            return Err(StoreError("the recorded schema names an unknown column type".into()).into());
        };
        if ot.keep_days != t.keep_days {
            lines.push(keep_line(r, cx.old_tree(oi)?, &t.name, ot, &types, t.keep_days)?);
        }
        let indexes_differ =
            old_indexes.is_some_and(|old_fp| index_lines(old_fp, &ot.name) != index_lines(&new_indexes, &t.name));
        if indexes_differ && !rewrite && !moved && n > 0 {
            lines.push(format!("rebuild indexes of {} ({rows})", t.name));
        }
        // Une table réécrite voit toutes ses clés étrangères vérifiées.
        let foreign_keys = if rewrite || moved {
            (0..t.cols.len())
                .filter(|ci| {
                    t.cols[*ci].references.is_some()
                        && (changed_fks.contains(ci) || matches!(cols[*ci], Source::Old(_)))
                })
                .collect()
        } else {
            changed_fks
        };
        tables.push(TablePlan {
            old: Some(oi),
            old_layout: Some(RowLayout::new(&types)),
            cols,
            rewrite,
            moved,
            new_not_null,
            foreign_keys,
            dropped_files,
            reindex: rewrite || moved || indexes_differ,
        });
    }
    Ok(Plan { lines, tables, dropped })
}

fn keep_text(days: Option<u32>) -> String {
    match days {
        Some(1) => "1 day".into(),
        Some(d) => format!("{d} days"),
        None => "no limit".into(),
    }
}

/// La ligne du plan d'une rétention d'historique ajoutée, changée ou
/// retirée (`with history keep <n> days`). La migration ne retire rien
/// elle-même : elle enregistre la rétention, et le serveur purge par
/// tranches. La ligne dit combien d'entrées sont déjà plus vieilles
/// (comptées depuis la plus ancienne, jusqu'à la première plus récente :
/// la règle de la purge, `rows::purge_history`).
fn keep_line(
    r: &impl Reader,
    tree: usize,
    table: &str,
    ot: &ModelTable,
    types: &[ColType],
    keep: Option<u32>,
) -> Result<String, StoreError> {
    let was = keep_text(ot.keep_days);
    let Some(days) = keep else {
        return Ok(format!("keep every entry of {table} (was: {was})"));
    };
    let cutoff = now_micros().saturating_sub(i64::from(days) * 86_400_000_000);
    let layout = RowLayout::new(types);
    let at = ot.col("at");
    let mut older = 0u64;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        let (Some(at), Ok(key)) = (at, <[u8; 8]>::try_from(k)) else {
            return Ok(false);
        };
        match layout.decode(v, u64::from_be_bytes(key)).get(at) {
            Some(Value::Ts(t)) if *t < cutoff => {
                older += 1;
                Ok(true)
            }
            _ => Ok(false),
        }
    })?;
    let entries = if older == 1 {
        "1 entry is".to_string()
    } else {
        format!("{older} entries are")
    };
    Ok(format!(
        "keep {table} {} (was: {was}); {entries} older, removed by the server in slices",
        keep_text(keep)
    ))
}

// ---- Application ----

/// Pourquoi la transaction d'écriture s'arrête sans être validée.
enum Stop {
    Refused(Refusal),
    /// `--dry-run` : tout a été déroulé, rien n'est gardé.
    DryRun,
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Self {
        Stop::Refused(e.into())
    }
}

impl From<Refusal> for Stop {
    fn from(r: Refusal) -> Self {
        Stop::Refused(r)
    }
}

/// Lignes lues par lot : un arbre ne se parcourt pas pendant qu'on y écrit.
const BATCH: usize = 4096;

type Row = (u64, Vec<u8>);

/// Appelle `f` pour toutes les lignes d'un arbre, par lots. `f` peut écrire
/// dans l'arbre, aux mêmes clés.
fn each_batch(w: &WriteTx, tree: usize, mut f: impl FnMut(&[Row]) -> Result<(), Stop>) -> Result<(), Stop> {
    let mut last: Option<[u8; 8]> = None;
    let mut rows: Vec<Row> = Vec::new();
    loop {
        rows.clear();
        let lo = match &last {
            Some(k) => Bound::Excluded(k.as_slice()),
            None => Bound::Unbounded,
        };
        w.scan(tree, lo, Bound::Unbounded, &mut |k, v| {
            if k.len() == 8 {
                let mut a = [0u8; 8];
                a.copy_from_slice(k);
                rows.push((u64::from_be_bytes(a), v.to_vec()));
            }
            Ok(rows.len() < BATCH)
        })?;
        let Some(end) = rows.last() else { return Ok(()) };
        last = Some(end.0.to_be_bytes());
        f(&rows)?;
        // Une migration est validée ou abandonnée en entier : pas de journal
        // d'annulation à garder en mémoire.
        w.forget_undo();
    }
}

/// La référence d'un fichier part avec sa colonne ou sa table : son objet
/// perd une référence (magasin d'objets), ou son contenu d'avant le magasin
/// est supprimé.
fn drop_blob(w: &WriteTx, v: &Value) -> Result<(), StoreError> {
    if let Value::File(f) = v {
        crate::objects::unlink(w, f.blob)?;
    }
    Ok(())
}

/// Déroule le plan dans la transaction `w`.
fn apply(w: &WriteTx, cx: &Ctx, plan: &Plan) -> Result<(), Stop> {
    let (schema, old) = (cx.schema, cx.old);

    // Tables supprimées : leurs fichiers, leurs lignes, leur compteur.
    for &oi in &plan.dropped {
        let ot = &old.tables[oi];
        let tree = cx.old_tree(oi)?;
        let types: Vec<ColType> = ot.cols.iter().filter_map(|c| col_type(&c.ty)).collect();
        let layout = RowLayout::new(&types);
        if !layout.file_cols().is_empty() {
            each_batch(w, tree, |rows| {
                for (id, row) in rows {
                    for &c in layout.file_cols() {
                        drop_blob(w, &layout.get(row, *id, c))?;
                    }
                }
                Ok(())
            })?;
        }
        w.clear(tree)?;
        w.del(TREE_META, &seq_key(&ot.name))?;
    }

    // Tables gardées : contrôle des `not null`, fichiers libérés, lignes
    // réécrites ou déplacées.
    for (t, tp) in schema.tables.iter().zip(&plan.tables) {
        let (Some(oi), Some(layout)) = (tp.old, &tp.old_layout) else {
            continue;
        };
        if !tp.rewrite && !tp.moved && tp.dropped_files.is_empty() && tp.new_not_null.is_empty() {
            continue;
        }
        let ot = &old.tables[oi];
        let old_tree = cx.old_tree(oi)?;
        let mut vals: Vec<Value> = Vec::with_capacity(t.cols.len());
        let mut buf = Vec::new();
        each_batch(w, old_tree, |rows| {
            for (id, row) in rows {
                for (name, oc) in &tp.new_not_null {
                    if layout.is_null(row, *oc) {
                        return Err(Refusal::new(
                            format!(
                                "column `{}.{name}` becomes `not null`, but rows hold `null` there, for example id {id}",
                                t.name
                            ),
                            format!(
                                "keep `{name}` nullable, serve this source and fill the rows with an action (`update {} set {name} = ...`), then add `not null`",
                                t.name
                            ),
                        )
                        .into());
                    }
                }
                for &oc in &tp.dropped_files {
                    drop_blob(w, &layout.get(row, *id, oc))?;
                }
                if tp.rewrite {
                    let olds = layout.decode(row, *id);
                    vals.clear();
                    vals.extend(tp.cols.iter().map(|s| match s {
                        Source::Old(oc) => olds[*oc].clone(),
                        Source::Fill(v) => v.clone(),
                    }));
                    t.layout.encode(&vals, &mut buf);
                    w.put_raw(t.tree, &id_key(*id), &buf)?;
                } else if tp.moved {
                    w.put_raw(t.tree, &id_key(*id), row)?;
                }
            }
            Ok(())
        })?;
        if tp.moved {
            w.clear(old_tree)?;
            // Le compteur suit la table : l'insertion suivante reçoit l'id suivant.
            let mut seq = Vec::new();
            if w.get(TREE_META, &seq_key(&ot.name), &mut seq)? {
                w.put(TREE_META, &seq_key(&t.name), &seq)?;
                w.del(TREE_META, &seq_key(&ot.name))?;
            } else {
                w.del(TREE_META, &seq_key(&t.name))?;
            }
        }
    }

    // Tables créées : vides, compteur neuf.
    for (t, tp) in schema.tables.iter().zip(&plan.tables) {
        if tp.old.is_none() {
            w.clear(t.tree)?;
            w.del(TREE_META, &seq_key(&t.name))?;
        }
    }

    // Clés étrangères, une fois toutes les tables à leur place.
    for (t, tp) in schema.tables.iter().zip(&plan.tables) {
        for &ci in &tp.foreign_keys {
            let Some((parent, _)) = t.cols[ci].references else {
                continue;
            };
            let parent = &schema.tables[parent];
            let mut known: Option<u64> = None;
            let mut orphan: Option<(u64, u64)> = None;
            w.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, row| {
                let mut a = [0u8; 8];
                a.copy_from_slice(&k[..8]);
                let id = u64::from_be_bytes(a);
                if let Value::Id(target) = t.layout.get(row, id, ci)
                    && known != Some(target)
                {
                    if !w.contains(parent.tree, &id_key(target))? {
                        orphan = Some((id, target));
                        return Ok(false);
                    }
                    known = Some(target);
                }
                Ok(true)
            })?;
            if let Some((id, target)) = orphan {
                let col = &t.cols[ci].name;
                return Err(Refusal::new(
                    format!(
                        "column `{}.{col}` references `{}`, but rows point to a missing row, for example id {id} ({col} = {target})",
                        t.name, parent.name
                    ),
                    format!(
                        "declare `{col}` without `references`, serve this source and fix or delete these rows with an action, then add `references {}(id)`",
                        parent.name
                    ),
                )
                .into());
            }
        }
    }

    // Arbres de table ou d'index de l'ancien modèle que la source n'a plus :
    // vidés. Un arbre système inconnu a déjà fait refuser (`unknown_system_trees`) :
    // il n'est jamais vidé.
    for name in &old.trees {
        if !schema.trees.contains(name) && is_application_tree(name) {
            w.clear(cx.tree(name)?)?;
        }
    }

    for (t, tp) in schema.tables.iter().zip(&plan.tables) {
        if !tp.reindex {
            continue;
        }
        rebuild_table_indexes(w, t).map_err(|e| match e {
            IndexError::Store(e) => Stop::from(e),
            IndexError::Duplicate { cols, id } => Refusal::new(
                format!(
                    "rows of `{}` violate unique ({cols}), for example id {id}",
                    t.name
                ),
                format!(
                    "remove `unique ({cols})`, serve this source and delete or change the duplicates with an action, then add the constraint"
                ),
            )
            .into(),
        })?;
    }
    w.forget_undo();
    Ok(())
}

fn meta(r: &impl Reader, key: &[u8]) -> Result<Option<String>, StoreError> {
    let mut buf = Vec::new();
    Ok(if r.get(TREE_META, key, &mut buf)? {
        String::from_utf8(buf).ok()
    } else {
        None
    })
}

/// Le modèle enregistré dans la base, s'il y en a un.
pub fn recorded_model(store: &Store) -> Result<Option<Model>, StoreError> {
    let r = store.read()?;
    Ok(meta(&r, KEY_MODEL)?.as_deref().and_then(Model::parse))
}

/// Arbres système du modèle enregistré que ce binaire ne connaît pas : ni
/// arbre de table ou d'index de l'application (`is_application_tree`), ni
/// arbre du schéma de la source (qui contient tous les arbres système de ce
/// binaire). Ils viennent d'un binaire plus récent.
pub fn unknown_system_trees<'a>(old: &'a Model, schema: &Schema) -> Vec<&'a str> {
    old.trees
        .iter()
        .filter(|t| !is_application_tree(t) && !schema.trees.contains(t))
        .map(String::as_str)
        .collect()
}

const DIFFER: &str = "the tables declared by the source differ from the tables of the data file";

/// Les déclarations, plus celles qu'elles impliquent pour les historiques
/// (`with history`) : l'historique d'une table la suit, renommée ou
/// supprimée, ses colonnes renommées ou supprimées, sans déclaration de
/// plus. Une déclaration qui ne trouve rien à faire (la table n'avait pas
/// d'historique) est sans effet.
pub fn with_histories(directives: &[Directive]) -> Vec<Directive> {
    use crate::schema::{history_base, history_name};
    let mut out = directives.to_vec();
    for d in directives {
        let table = match d {
            Directive::DropTable(t) | Directive::DropColumn(t, _) | Directive::RenameColumn(t, _, _) => t,
            Directive::RenameTable(a, _) => a,
        };
        // Un historique n'a pas d'historique.
        if history_base(table).is_some() {
            continue;
        }
        let mirrored = match d {
            Directive::DropTable(t) => Directive::DropTable(history_name(t)),
            Directive::DropColumn(t, col) => Directive::DropColumn(history_name(t), col.clone()),
            Directive::RenameTable(a, b) => Directive::RenameTable(history_name(a), history_name(b)),
            Directive::RenameColumn(t, a, b) => Directive::RenameColumn(history_name(t), a.clone(), b.clone()),
        };
        if !out.contains(&mirrored) {
            out.push(mirrored);
        }
    }
    out
}

/// Met la base au schéma de la source, selon `mode`, et enregistre le schéma.
///
/// Le magasin doit avoir été ouvert avec `schema.trees` ; il les retrouve à
/// la sortie. Une base sans ligne n'a rien à migrer : elle prend le schéma
/// de la source.
pub fn sync(store: &Store, schema: &Schema, directives: &[Directive], mode: Mode) -> Result<Outcome, Refusal> {
    sync_gated(store, schema, directives, mode, &|| ())
}

/// Comme `sync`. `gate` est appelé une fois, dans la transaction, juste avant
/// la validation qui écrit : jusqu'à son retour rien n'est écrit, et il peut
/// ne pas rendre la main (commande interrompue). Il n'est pas appelé quand
/// rien ne s'écrit (`DryRun`, refus).
pub fn sync_gated(
    store: &Store,
    schema: &Schema,
    directives: &[Directive],
    mode: Mode,
    gate: &dyn Fn(),
) -> Result<Outcome, Refusal> {
    let (tables_fp, indexes_fp) = schema.fingerprint();
    let model = Model::of(schema);
    let model_text = model.to_text();
    let (old_tables, old_indexes, old_model) = {
        let r = store.read()?;
        (meta(&r, KEY_TABLES)?, meta(&r, KEY_INDEXES)?, meta(&r, KEY_MODEL)?)
    };
    if old_tables.as_deref() == Some(tables_fp.as_str())
        && old_indexes.as_deref() == Some(indexes_fp.as_str())
        && old_model.as_deref() == Some(model_text.as_str())
    {
        // Rien à migrer ; une base d'avant le format le reçoit.
        if mode != Mode::DryRun {
            let r = store.read()?;
            let lower = format::recorded(&r)? < format::DATA_FORMAT;
            drop(r);
            if lower {
                store.write(true, |w| format::raise(w).map(|_| ()))?;
            }
        }
        return Ok(Outcome::default());
    }
    let old = match old_model.as_deref().and_then(Model::parse) {
        Some(m) => m,
        None => {
            // Base écrite avant que Lingot n'enregistre le modèle : seule
            // l'empreinte dit si les tables sont celles de la source.
            if old_tables.as_ref().is_some_and(|o| *o != tables_fp) {
                let r = store.read()?;
                for t in &schema.tables {
                    if !is_empty(&r, t.tree)? {
                        return Err(Refusal::new(
                            format!(
                                "{DIFFER}, and this data file was written before Lingot recorded the schema it migrates from"
                            ),
                            "serve the previous source once with this version of Lingot (it records the schema of the data file), then run `lingot migrate <app>` with the new source",
                        ));
                    }
                }
            }
            model
        }
    };

    // Avant toute écriture, même celle qui crée les arbres de l'ancien modèle.
    let unknown = unknown_system_trees(&old, schema);
    if !unknown.is_empty() {
        return Err(Refusal::new(
            format!(
                "the data file holds system tree(s) {} that this lingot binary (data format {}) does not know: a newer lingot binary wrote this data file, and this one would empty them; no data was changed",
                unknown.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>().join(", "),
                format::DATA_FORMAT
            ),
            "use the lingot binary that wrote this data file, or a newer one",
        ));
    }

    let mut trees = schema.trees.clone();
    let old_trees = old.trees.iter().cloned();
    for name in old_trees.chain(old.tables.iter().map(|t| table_tree(&t.name))) {
        if !trees.contains(&name) {
            trees.push(name);
        }
    }
    let widened = trees.len() != schema.trees.len();
    if widened {
        store.set_trees(&trees)?;
    }
    let cx = Ctx {
        schema,
        old: &old,
        trees,
    };
    let stamps = [
        (KEY_TABLES, tables_fp.as_str()),
        (KEY_INDEXES, indexes_fp.as_str()),
        (KEY_MODEL, model_text.as_str()),
    ];
    let directives = &with_histories(directives);
    let result = run(store, &cx, directives, old_indexes.as_deref(), mode, &stamps, gate);
    if widened {
        let back = store.set_trees(&schema.trees);
        if result.is_ok() {
            back?;
        }
    }
    result
}

fn run(
    store: &Store,
    cx: &Ctx,
    directives: &[Directive],
    old_indexes: Option<&str>,
    mode: Mode,
    stamps: &[(&[u8], &str)],
    gate: &dyn Fn(),
) -> Result<Outcome, Refusal> {
    let stamp = |w: &WriteTx| -> Result<(), StoreError> {
        for (key, text) in stamps {
            w.put(TREE_META, key, text.as_bytes())?;
        }
        format::raise(w)?;
        w.forget_undo();
        Ok(())
    };
    let plan = {
        let r = store.read()?;
        let mut populated = false;
        for oi in 0..cx.old.tables.len() {
            if !is_empty(&r, cx.old_tree(oi)?)? {
                populated = true;
                break;
            }
        }
        if !populated {
            drop(r);
            if mode == Mode::DryRun {
                return Ok(Outcome::default());
            }
            // Base vide : rien à migrer, le schéma de la source s'installe.
            store.write(true, |w| -> Result<(), StoreError> {
                for name in &cx.old.trees {
                    if !cx.schema.trees.contains(name) && is_application_tree(name) {
                        w.clear(cx.tree(name)?)?;
                    }
                }
                for t in &cx.old.tables {
                    if cx.schema.table(&t.name).is_none() {
                        w.del(TREE_META, &seq_key(&t.name))?;
                    }
                }
                gate();
                stamp(w)
            })?;
            return Ok(Outcome::default());
        }
        build_plan(&r, cx, directives, old_indexes)
    };
    let plan = match plan {
        Ok(p) => p,
        Err(e) if mode == Mode::Refuse => {
            return Err(Refusal::new(
                format!("{DIFFER}, and `lingot migrate` would refuse: {}", e.message),
                e.fix,
            ));
        }
        Err(e) => return Err(e),
    };
    if mode == Mode::Refuse && !plan.lines.is_empty() {
        // Rapport n° 76, m1 : seuls les index diffèrent quand la source n'a
        // pas changé mais que le binaire en déduit d'autres (index comptés).
        let only_indexes = plan.lines.iter().all(|l| l.starts_with("rebuild indexes of "));
        let mut message = if only_indexes {
            "the indexes this lingot binary derives from the source differ from those of the data file (a new source, or a new lingot version that derives other indexes). Pending migration:".to_string()
        } else {
            format!("{DIFFER}. Pending migration:")
        };
        for l in &plan.lines {
            message.push_str("\n    ");
            message.push_str(l);
        }
        return Err(Refusal::new(
            message,
            "run `lingot migrate <app>` to apply it (`lingot migrate <app> --dry-run` checks it against the rows without writing); `lingot serve` never migrates",
        ));
    }
    let done = store.write(true, |w| -> Result<(), Stop> {
        apply(w, cx, &plan)?;
        if mode == Mode::DryRun {
            return Err(Stop::DryRun);
        }
        gate();
        stamp(w)?;
        Ok(())
    });
    match done {
        Ok(()) => Ok(Outcome {
            applied: !plan.lines.is_empty(),
            plan: plan.lines,
        }),
        Err(Stop::DryRun) => Ok(Outcome {
            plan: plan.lines,
            applied: false,
        }),
        Err(Stop::Refused(r)) => Err(Refusal { plan: plan.lines, ..r }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::KeyCol;
    use crate::rows::insert_row;
    use crate::schema::{ColumnDef, IndexDef, SYS_TREES, TableDef};

    fn col(name: &str, ty: ColType, not_null: bool, references: Option<(usize, bool)>) -> ColumnDef {
        let references =
            references.map(|(t, cascade)| (t, if cascade { OnDelete::Cascade } else { OnDelete::Restrict }));
        ColumnDef {
            name: name.into(),
            ty,
            not_null,
            default: DefaultKind::None,
            references,
            max_bytes: None,
        }
    }

    /// Construit un schéma : `(table, colonnes, colonnes d'un index unique)`.
    fn schema(enums: &[(&str, &[&str])], tables: Vec<(&str, Vec<ColumnDef>, Option<usize>)>) -> Schema {
        let mut s = Schema {
            enums: enums
                .iter()
                .map(|(n, vs)| (n.to_string(), vs.iter().map(|v| v.to_string()).collect()))
                .collect(),
            tables: Vec::new(),
            trees: SYS_TREES.iter().map(|t| t.to_string()).collect(),
        };
        for (name, cols, unique) in tables {
            let tree = s.trees.len();
            s.trees.push(table_tree(name));
            let types: Vec<ColType> = cols.iter().map(|c| c.ty).collect();
            let mut indexes = Vec::new();
            if let Some(c) = unique {
                indexes.push(IndexDef {
                    name: cols[c].name.clone(),
                    tree: s.trees.len(),
                    cols: vec![KeyCol {
                        col: c,
                        ty: cols[c].ty,
                        nullable: !cols[c].not_null,
                        desc: false,
                        nulls_first: false,
                    }],
                    unique: true,
                });
                s.trees.push(format!("u/{name}/{}", cols[c].name));
            }
            s.tables.push(TableDef {
                name: name.into(),
                tree,
                layout: RowLayout::new(&types),
                cols,
                indexes,
                children: Vec::new(),
                history: None,
                searches: Vec::new(),
                counts: Vec::new(),
                keep_days: None,
            });
        }
        s
    }

    fn users() -> (&'static str, Vec<ColumnDef>, Option<usize>) {
        (
            "auth_user",
            vec![
                col("id", ColType::Id, true, None),
                col("email", ColType::Text, true, None),
            ],
            Some(1),
        )
    }

    fn notes_v1() -> Schema {
        schema(
            &[("color", &["red", "blue"])],
            vec![
                users(),
                (
                    "notes",
                    vec![
                        col("id", ColType::Id, true, None),
                        col("title", ColType::Text, true, None),
                        col("color", ColType::Enum(0), false, None),
                    ],
                    None,
                ),
            ],
        )
    }

    struct Base {
        store: Store,
        path: std::path::PathBuf,
    }

    impl Drop for Base {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// Base neuve au schéma `s`, avec trois notes.
    fn base(name: &str, s: &Schema) -> Base {
        let path = std::env::temp_dir().join(format!("lingot-migrate-{}-{name}.redb", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path, &s.trees, 1 << 20).unwrap();
        sync(&store, s, &[], Mode::Refuse).unwrap();
        let ti = s.table("notes").unwrap();
        store
            .write(true, |w| -> Result<(), StoreError> {
                for title in ["a", "b", "c"] {
                    let mut vals = vec![Value::Null; s.tables[ti].cols.len()];
                    vals[1] = Value::text(title);
                    vals[2] = Value::Enum(1);
                    insert_row(w, s, ti, &mut vals, false).unwrap();
                }
                Ok(())
            })
            .unwrap();
        Base { store, path }
    }

    /// Rouvre la base avec les arbres de `s`, comme le fait un démarrage.
    fn reopen(b: &Base, s: &Schema) {
        b.store.set_trees(&s.trees).unwrap();
    }

    fn rows(b: &Base, s: &Schema, table: &str) -> Vec<Vec<Value>> {
        let t = &s.tables[s.table(table).unwrap()];
        let r = b.store.read().unwrap();
        let mut out = Vec::new();
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            let mut a = [0u8; 8];
            a.copy_from_slice(k);
            out.push(t.layout.decode(v, u64::from_be_bytes(a)));
            Ok(true)
        })
        .unwrap();
        out
    }

    #[test]
    fn model_text_round_trip() {
        let mut s = notes_v1();
        s.enums.push((
            "odd".into(),
            vec!["two words".into(), "back\\slash".into(), "new\nline".into()],
        ));
        s.tables[1].cols.push(col("owner", ColType::Id, true, Some((0, true))));
        let m = Model::of(&s);
        let text = m.to_text();
        assert!(
            text.starts_with("lingot-model 2\nenum color\n  value red\n  value blue\n"),
            "{text}"
        );
        assert!(text.contains("table notes\n  column id id not null\n  column title text not null\n  column color enum:color\n  column owner id not null references auth_user\n"), "{text}");
        assert!(text.contains("tree t/notes\n"), "{text}");
        assert_eq!(Model::parse(&text), Some(m.clone()));
        // La forme 1, celle des bases d'avant `DATA_FORMAT`, se relit encore.
        let v1 = text.replacen("lingot-model 2", "lingot-model 1", 1);
        assert_eq!(Model::parse(&v1), Some(m));
        assert_eq!(Model::parse("something else"), None);
        assert_eq!(Model::parse("lingot-model 1\ntable t\n  column id blob\n"), None);
        assert_eq!(Model::parse("lingot-model 1\n  column id id\n"), None);
    }

    #[test]
    fn same_schema_is_a_no_op() {
        let s = notes_v1();
        let b = base("noop", &s);
        assert_eq!(sync(&b.store, &s, &[], Mode::Refuse), Ok(Outcome::default()));
        assert_eq!(recorded_model(&b.store).unwrap(), Some(Model::of(&s)));
    }

    #[test]
    fn added_column_takes_its_default() {
        let a = notes_v1();
        let b = base("add", &a);
        let mut s = notes_v1();
        let mut rank = col("rank", ColType::Int, true, None);
        rank.default = DefaultKind::Const(Value::Int(7));
        // Au milieu : toute la ligne change de disposition.
        s.tables[1].cols.insert(1, rank);
        s.tables[1].cols.push(col("note", ColType::Text, false, None));
        let types: Vec<ColType> = s.tables[1].cols.iter().map(|c| c.ty).collect();
        s.tables[1].layout = RowLayout::new(&types);
        reopen(&b, &s);

        let refused = sync(&b.store, &s, &[], Mode::Refuse).unwrap_err();
        assert!(
            refused
                .message
                .contains("add column notes.rank int not null default 7 (3 rows)"),
            "{refused}"
        );
        assert!(refused.fix.contains("lingot migrate"), "{refused}");

        let dry = sync(&b.store, &s, &[], Mode::DryRun).unwrap();
        assert_eq!(
            dry.plan,
            [
                "add column notes.rank int not null default 7 (3 rows)",
                "add column notes.note text (3 rows)"
            ]
        );
        assert!(!dry.applied);
        assert_eq!(
            recorded_model(&b.store).unwrap(),
            Some(Model::of(&a)),
            "a dry run writes nothing"
        );

        let done = sync(&b.store, &s, &[], Mode::Apply).unwrap();
        assert!(done.applied);
        let got = rows(&b, &s, "notes");
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[1],
            [
                Value::Id(2),
                Value::Int(7),
                Value::text("b"),
                Value::Enum(1),
                Value::Null
            ]
        );
        assert_eq!(sync(&b.store, &s, &[], Mode::Refuse), Ok(Outcome::default()));
    }

    /// Ajouter une colonne `json` est une migration ordinaire ; passer une
    /// colonne de `text` à `json` (ou l'inverse) est un changement de type,
    /// refusé.
    #[test]
    fn json_columns_migrate_like_any_column() {
        let a = notes_v1();
        let b = base("json", &a);
        let mut s = notes_v1();
        s.tables[1].cols.push(col("meta", ColType::Json, false, None));
        let types: Vec<ColType> = s.tables[1].cols.iter().map(|c| c.ty).collect();
        s.tables[1].layout = RowLayout::new(&types);
        reopen(&b, &s);
        let done = sync(&b.store, &s, &[], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["add column notes.meta json (3 rows)"]);
        assert_eq!(rows(&b, &s, "notes")[0][3], Value::Null);
        assert!(Model::of(&s).to_text().contains("  column meta json\n"));
        assert_eq!(Model::parse(&Model::of(&s).to_text()), Some(Model::of(&s)));

        for (from, to) in [(ColType::Json, ColType::Text), (ColType::Text, ColType::Json)] {
            let mut t = s.clone();
            t.tables[1].cols[3].ty = to;
            let types: Vec<ColType> = t.tables[1].cols.iter().map(|c| c.ty).collect();
            t.tables[1].layout = RowLayout::new(&types);
            if from == ColType::Text {
                // D'abord une base dont la colonne est un `text`.
                let mut u = s.clone();
                u.tables[1].cols[3].ty = ColType::Text;
                u.tables[1].layout = RowLayout::new(&[ColType::Id, ColType::Text, ColType::Enum(0), ColType::Text]);
                let b2 = base("json-from-text", &a);
                reopen(&b2, &u);
                sync(&b2.store, &u, &[], Mode::Apply).unwrap();
                reopen(&b2, &t);
                let e = sync(&b2.store, &t, &[], Mode::Apply).unwrap_err();
                assert!(e.message.contains("changes type from `text` to `json`"), "{e}");
            } else {
                reopen(&b, &t);
                let e = sync(&b.store, &t, &[], Mode::Apply).unwrap_err();
                assert!(e.message.contains("changes type from `json` to `text`"), "{e}");
                reopen(&b, &s);
            }
        }
    }

    #[test]
    fn destructive_changes_need_a_declaration() {
        let a = notes_v1();
        let b = base("drop", &a);
        let mut s = notes_v1();
        s.tables[1].cols.remove(2);
        s.tables[1].layout = RowLayout::new(&[ColType::Id, ColType::Text]);
        reopen(&b, &s);
        let e = sync(&b.store, &s, &[], Mode::Apply).unwrap_err();
        assert!(e.message.contains("`notes.color`"), "{e}");
        assert!(
            e.fix.contains("migrate drop column notes.color;")
                && e.fix.contains("migrate rename column notes.color to"),
            "{e}"
        );
        // Rien n'a changé : la source d'avant relit ses lignes.
        reopen(&b, &a);
        assert_eq!(
            rows(&b, &a, "notes")[0],
            [Value::Id(1), Value::text("a"), Value::Enum(1)]
        );

        reopen(&b, &s);
        let d = [Directive::DropColumn("notes".into(), "color".into())];
        let done = sync(&b.store, &s, &d, Mode::Apply).unwrap();
        assert_eq!(done.plan, ["drop column notes.color (3 rows)"]);
        assert_eq!(rows(&b, &s, "notes")[2], [Value::Id(3), Value::text("c")]);
        // Déjà faite : la déclaration ne s'applique plus, et ne gêne pas.
        assert_eq!(sync(&b.store, &s, &d, Mode::Refuse), Ok(Outcome::default()));
    }

    #[test]
    fn renamed_table_keeps_rows_and_counter() {
        let a = notes_v1();
        let b = base("rename", &a);
        let mut s = notes_v1();
        s.tables[1].name = "memos".into();
        s.tables[1].cols[1].name = "name".into();
        s.trees[s.tables[1].tree] = "t/memos".into();
        reopen(&b, &s);
        let e = sync(&b.store, &s, &[], Mode::Apply).unwrap_err();
        assert!(
            e.fix.contains("migrate drop table notes;") && e.fix.contains("migrate rename table notes to"),
            "{e}"
        );
        let d = [
            Directive::RenameTable("notes".into(), "memos".into()),
            Directive::RenameColumn("memos".into(), "title".into(), "name".into()),
        ];
        let done = sync(&b.store, &s, &d, Mode::Apply).unwrap();
        assert_eq!(
            done.plan,
            [
                "rename table notes to memos (3 rows)",
                "rename column memos.title to name (3 rows)"
            ]
        );
        assert_eq!(rows(&b, &s, "memos").len(), 3);
        let id = b
            .store
            .write(true, |w| -> Result<Option<u64>, StoreError> {
                let mut vals = vec![Value::Null, Value::text("d"), Value::Null];
                Ok(insert_row(w, &s, 1, &mut vals, false).unwrap())
            })
            .unwrap();
        assert_eq!(id, Some(4));
        // L'ancien arbre est vide.
        let mut both = s.trees.clone();
        both.push("t/notes".into());
        b.store.set_trees(&both).unwrap();
        assert!(is_empty(&b.store.read().unwrap(), both.len() - 1).unwrap());
    }

    #[test]
    fn checks_run_on_the_rows() {
        let a = notes_v1();
        let b = base("checks", &a);
        // `color` devient `not null` : toutes les lignes en ont une.
        let mut s = notes_v1();
        s.tables[1].cols[2].not_null = true;
        let done = sync(&b.store, &s, &[], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["set not null notes.color (3 rows checked)"]);
        // Une ligne sans couleur : le retour à `not null` est refusé.
        sync(&b.store, &a, &[], Mode::Apply).unwrap();
        b.store
            .write(true, |w| -> Result<(), StoreError> {
                let mut vals = vec![Value::Null, Value::text("d"), Value::Null];
                insert_row(w, &a, 1, &mut vals, false).unwrap();
                Ok(())
            })
            .unwrap();
        let e = sync(&b.store, &s, &[], Mode::Apply).unwrap_err();
        assert!(
            e.message.contains("`notes.color` becomes `not null`") && e.message.contains("id 4"),
            "{e}"
        );
        assert_eq!(sync(&b.store, &s, &[], Mode::DryRun), Err(e));

        // Énumération : ajout en fin admis, ordre changé refusé.
        let mut longer = notes_v1();
        longer.enums[0].1.push("green".into());
        let done = sync(&b.store, &longer, &[], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["extend enum color with 'green'"]);
        let mut swapped = notes_v1();
        swapped.enums[0].1 = vec!["blue".into(), "red".into(), "green".into()];
        let e = sync(&b.store, &swapped, &[], Mode::Apply).unwrap_err();
        assert!(
            e.message.contains("enum `color`") && e.fix.contains("at the end"),
            "{e}"
        );

        // Type changé : refusé.
        let mut typed = notes_v1();
        typed.enums[0].1.push("green".into());
        typed.tables[1].cols[1].ty = ColType::Int;
        typed.tables[1].layout = RowLayout::new(&[ColType::Id, ColType::Int, ColType::Enum(0)]);
        let e = sync(&b.store, &typed, &[], Mode::Apply).unwrap_err();
        assert!(
            e.message.contains("from `text` to `int`") && e.fix.contains("migrate drop column notes.title;"),
            "{e}"
        );

        // Contrainte `unique` ajoutée sur des doublons : refusée, puis admise.
        b.store
            .write(true, |w| -> Result<(), StoreError> {
                let mut vals = vec![Value::Null, Value::text("a"), Value::Null];
                insert_row(w, &longer, 1, &mut vals, false).unwrap();
                Ok(())
            })
            .unwrap();
        let unique = |s: &mut Schema| {
            s.enums[0].1.push("green".into());
            s.tables[1].indexes.push(IndexDef {
                name: "title".into(),
                tree: s.trees.len(),
                cols: vec![KeyCol {
                    col: 1,
                    ty: ColType::Text,
                    nullable: false,
                    desc: false,
                    nulls_first: false,
                }],
                unique: true,
            });
            s.trees.push("u/notes/title".into());
        };
        let mut u = notes_v1();
        unique(&mut u);
        reopen(&b, &u);
        let e = sync(&b.store, &u, &[], Mode::Apply).unwrap_err();
        assert!(e.message.contains("violate unique (title)"), "{e}");
        assert_eq!(recorded_model(&b.store).unwrap(), Some(Model::of(&longer)));
    }

    /// Une colonne `file` supprimée, ou sa table : les contenus partent avec.
    #[test]
    fn dropped_files_free_their_content() {
        use crate::value::FileValue;
        let with_scan = || {
            let mut s = notes_v1();
            s.tables[1].cols.push(col("scan", ColType::File, false, None));
            s.tables[1].layout = RowLayout::new(&[ColType::Id, ColType::Text, ColType::Enum(0), ColType::File]);
            s
        };
        // Depuis le magasin d'objets (10 décembre 2026) : les références.
        let blobs = |b: &Base| count_rows(&b.store.read().unwrap(), crate::schema::TREE_FILE_REFS).unwrap();
        let upload = |b: &Base, s: &Schema| {
            b.store
                .write(true, |w| -> Result<(), StoreError> {
                    for name in ["a.txt", "b.txt"] {
                        let file = FileValue::received(name, b"hello");
                        let mut vals = vec![Value::Null, Value::text(name), Value::Null, Value::File(Box::new(file))];
                        insert_row(w, s, 1, &mut vals, false).unwrap();
                    }
                    Ok(())
                })
                .unwrap();
        };
        let a = with_scan();
        let b = base("files", &a);
        upload(&b, &a);
        assert_eq!(blobs(&b), 2);

        // La colonne part : ses deux contenus aussi, les lignes restent.
        let plain = notes_v1();
        let d = [Directive::DropColumn("notes".into(), "scan".into())];
        let dry = sync(&b.store, &plain, &d, Mode::DryRun).unwrap();
        assert_eq!(dry.plan, ["drop column notes.scan (5 rows)"]);
        assert_eq!(blobs(&b), 2, "a dry run keeps the files");
        sync(&b.store, &plain, &d, Mode::Apply).unwrap();
        assert_eq!(blobs(&b), 0);
        assert_eq!(rows(&b, &plain, "notes").len(), 5);

        // La colonne revient (vide), puis toute la table part.
        let done = sync(&b.store, &a, &[], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["add column notes.scan file (5 rows)"]);
        upload(&b, &a);
        assert_eq!(blobs(&b), 2);
        let gone = schema(&[("color", &["red", "blue"])], vec![users()]);
        reopen(&b, &gone);
        sync(&b.store, &gone, &[Directive::DropTable("notes".into())], Mode::Apply).unwrap();
        assert_eq!(blobs(&b), 0);
    }

    #[test]
    fn foreign_key_and_dropped_table() {
        let with_owner = |references: bool| {
            let mut s = notes_v1();
            s.tables[1]
                .cols
                .push(col("owner", ColType::Id, false, references.then_some((0, true))));
            s.tables[1].layout = RowLayout::new(&[ColType::Id, ColType::Text, ColType::Enum(0), ColType::Id]);
            s
        };
        let a = with_owner(false);
        let b = base("fk", &a);
        b.store
            .write(true, |w| -> Result<(), StoreError> {
                let mut user = vec![Value::Null, Value::text("a@x.io")];
                insert_row(w, &a, 0, &mut user, false).unwrap();
                let mut vals = vec![Value::Null, Value::text("d"), Value::Null, Value::Id(1)];
                insert_row(w, &a, 1, &mut vals, false).unwrap();
                Ok(())
            })
            .unwrap();
        let s = with_owner(true);
        let done = sync(&b.store, &s, &[], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["add foreign key notes.owner -> auth_user (4 rows checked)"]);
        sync(&b.store, &a, &[], Mode::Apply).unwrap();
        b.store
            .write(true, |w| -> Result<(), StoreError> {
                let mut vals = vec![Value::Null, Value::text("e"), Value::Null, Value::Id(99)];
                insert_row(w, &a, 1, &mut vals, false).unwrap();
                Ok(())
            })
            .unwrap();
        let e = sync(&b.store, &s, &[], Mode::Apply).unwrap_err();
        assert!(e.message.contains("id 5 (owner = 99)"), "{e}");

        // La table disparaît : déclarée, elle est vidée avec son compteur.
        let gone = schema(&[("color", &["red", "blue"])], vec![users()]);
        reopen(&b, &gone);
        assert!(sync(&b.store, &gone, &[], Mode::Apply).is_err());
        let done = sync(&b.store, &gone, &[Directive::DropTable("notes".into())], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["drop table notes (5 rows)"]);
        // Recréée, elle repart de l'id 1.
        reopen(&b, &a);
        let done = sync(&b.store, &a, &[Directive::DropTable("notes".into())], Mode::Apply).unwrap();
        assert_eq!(done.plan, ["create table notes"]);
        assert!(rows(&b, &a, "notes").is_empty());
        let id = b
            .store
            .write(true, |w| -> Result<Option<u64>, StoreError> {
                let mut vals = vec![Value::Null, Value::text("z"), Value::Null, Value::Null];
                Ok(insert_row(w, &a, 1, &mut vals, false).unwrap())
            })
            .unwrap();
        assert_eq!(id, Some(1));
    }

    fn recorded_format(b: &Base) -> u64 {
        format::recorded(&b.store.read().unwrap()).unwrap()
    }

    /// Tout le contenu des arbres `trees`, dans l'ordre.
    fn dump(store: &Store, trees: &[String]) -> Vec<(String, Vec<u8>, Vec<u8>)> {
        let r = store.read().unwrap();
        let mut out = Vec::new();
        for (i, name) in trees.iter().enumerate() {
            r.scan(i, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
                out.push((name.clone(), k.to_vec(), v.to_vec()));
                Ok(true)
            })
            .unwrap();
        }
        out
    }

    /// Écrit le format directement dans le fichier, sans passer par `Store`
    /// (qui refuserait de l'ouvrir).
    fn force_format(path: &std::path::Path, to: u64) {
        let db = redb::Database::create(path).unwrap();
        let w = db.begin_write().unwrap();
        {
            let mut t = w
                .open_table(redb::TableDefinition::<&[u8], &[u8]>::new("meta"))
                .unwrap();
            t.insert(format::KEY_FORMAT, to.to_le_bytes().as_slice()).unwrap();
        }
        w.commit().unwrap();
    }

    #[test]
    fn a_new_data_file_is_born_at_the_current_format() {
        let s = notes_v1();
        let b = base("born", &s);
        assert_eq!(recorded_format(&b), format::DATA_FORMAT);
    }

    #[test]
    fn a_newer_data_format_is_refused_before_any_write() {
        let s = notes_v1();
        let b = base("newer", &s);
        let newer = format::DATA_FORMAT + 1;
        b.store
            .write(true, |w| w.put(TREE_META, format::KEY_FORMAT, &newer.to_le_bytes()))
            .unwrap();
        let before = dump(&b.store, &s.trees);
        b.store.close().unwrap();

        // Une source qui ajouterait un arbre : l'ouverture le créerait.
        let mut wider = s.clone();
        wider.trees.push("t/extra".into());
        let Err(e) = Store::open(&b.path, &wider.trees, 1 << 20) else {
            panic!("a data file of a newer format was opened");
        };
        assert!(e.0.contains(&format!("data format {newer}")), "{e}");
        assert!(
            e.0.contains(&format!("({})", format::DATA_FORMAT)),
            "the message names the format of the binary: {e}"
        );
        assert!(
            e.0.contains(&format!(
                "use a lingot binary of format {newer} or newer; no data was changed"
            )),
            "{e}"
        );

        // Rouverte par un binaire de ce format (le test l'imite en remettant
        // le format), aucun arbre n'a bougé, et l'arbre de trop n'existe pas.
        // (Les octets du fichier, eux, changent : redb récrit son en-tête à
        // chaque ouverture.)
        force_format(&b.path, format::DATA_FORMAT);
        let store = Store::open(&b.path, &s.trees, 1 << 20).unwrap();
        let mut after = dump(&store, &s.trees);
        for e in after.iter_mut() {
            if e.0 == "meta" && e.1 == format::KEY_FORMAT {
                e.2 = newer.to_le_bytes().to_vec();
            }
        }
        assert_eq!(after, before);
        store.close().unwrap();
        let db = redb::Database::create(&b.path).unwrap();
        let r = redb::ReadableDatabase::begin_read(&db).unwrap();
        assert!(
            r.open_table(redb::TableDefinition::<&[u8], &[u8]>::new("t/extra"))
                .is_err()
        );
    }

    #[test]
    fn a_data_file_without_format_opens_and_receives_it() {
        let s = notes_v1();
        let b = base("unformatted", &s);
        // Comme une base écrite avant le format : ni format, ni modèle de
        // forme 2.
        let v1 = Model::of(&s).to_text().replacen(MODEL_HEAD, "lingot-model 1", 1);
        b.store
            .write(true, |w| -> Result<(), StoreError> {
                w.del(TREE_META, format::KEY_FORMAT)?;
                w.put(TREE_META, KEY_MODEL, v1.as_bytes())
            })
            .unwrap();
        assert_eq!(recorded_format(&b), 0);
        b.store.close().unwrap();
        let store = Store::open(&b.path, &s.trees, 1 << 20).unwrap();
        let b = Base {
            store,
            path: b.path.clone(),
        };
        // `--dry-run` n'écrit rien, pas même le format.
        sync(&b.store, &s, &[], Mode::DryRun).unwrap();
        assert_eq!(recorded_format(&b), 0);
        let done = sync(&b.store, &s, &[], Mode::Refuse).unwrap();
        assert!(done.plan.is_empty(), "{:?}", done.plan);
        assert_eq!(recorded_format(&b), format::DATA_FORMAT);
        assert_eq!(rows(&b, &s, "notes").len(), 3);
        assert_eq!(recorded_model(&b.store).unwrap().unwrap(), Model::of(&s));
        let text = meta(&b.store.read().unwrap(), KEY_MODEL).unwrap().unwrap();
        assert!(text.starts_with(MODEL_HEAD), "{text}");

        // Même schéma, modèle à jour : le format manquant s'inscrit aussi.
        b.store
            .write(true, |w| w.del(TREE_META, format::KEY_FORMAT).map(|_| ()))
            .unwrap();
        sync(&b.store, &s, &[], Mode::Refuse).unwrap();
        assert_eq!(recorded_format(&b), format::DATA_FORMAT);

        // Le format ne descend jamais.
        let newer = format::DATA_FORMAT + 7;
        b.store
            .write(true, |w| w.put(TREE_META, format::KEY_FORMAT, &newer.to_le_bytes()))
            .unwrap();
        b.store.write(true, |w| format::raise(w).map(|_| ())).unwrap();
        assert_eq!(recorded_format(&b), newer);
    }

    #[test]
    fn an_unknown_system_tree_is_refused_and_kept() {
        let s = notes_v1();
        let b = base("unknown", &s);
        // Un binaire plus récent, du même format par erreur, a un arbre
        // système de plus, rempli, et l'a inscrit dans le modèle.
        let mut newer = s.clone();
        newer.trees.push("auth/future".into());
        let future = newer.trees.len() - 1;
        reopen(&b, &newer);
        sync(&b.store, &newer, &[], Mode::Apply).unwrap();
        b.store.write(true, |w| w.put(future, b"k", b"precious")).unwrap();
        let before = dump(&b.store, &newer.trees);

        // Ce binaire-ci ne le connaît pas : refus, en tout mode, rien vidé.
        reopen(&b, &s);
        for mode in [Mode::Refuse, Mode::Apply, Mode::DryRun] {
            let e = sync(&b.store, &s, &[], mode).unwrap_err();
            assert!(e.message.contains("`auth/future`"), "{e}");
            assert!(e.message.contains("no data was changed"), "{e}");
            assert!(e.fix.contains("newer"), "{e}");
        }
        reopen(&b, &newer);
        assert_eq!(dump(&b.store, &newer.trees), before);
        assert_eq!(recorded_model(&b.store).unwrap().unwrap(), Model::of(&newer));
        assert_eq!(unknown_system_trees(&Model::of(&newer), &s), ["auth/future"]);
        // Un arbre d'index que la source retire n'est pas un arbre système.
        let mut indexed = s.clone();
        indexed.trees.push("i/notes/title".into());
        assert!(unknown_system_trees(&Model::of(&indexed), &s).is_empty());
    }
}

#[cfg(test)]
mod history_tests {
    use super::{Directive, with_histories};
    use crate::schema::{history_base, history_name};

    #[test]
    fn a_history_is_named_after_its_table_and_follows_its_directives() {
        assert_eq!(history_name("notes"), "history(notes)");
        assert_eq!(history_base("history(notes)"), Some("notes"));
        assert_eq!(history_base("notes"), None);
        let d = vec![
            Directive::RenameTable("memos".into(), "notes".into()),
            Directive::DropColumn("notes".into(), "body".into()),
            Directive::DropTable("history(drafts)".into()),
        ];
        let got: Vec<String> = with_histories(&d).iter().map(|d| d.to_string()).collect();
        assert_eq!(
            got,
            [
                "migrate rename table memos to notes;",
                "migrate drop column notes.body;",
                "migrate drop table history(drafts);",
                "migrate rename table history(memos) to history(notes);",
                "migrate drop column history(notes).body;",
            ]
        );
        // Une déclaration déjà écrite n'est pas doublée.
        assert_eq!(with_histories(&with_histories(&d)).len(), 5);
    }
}
