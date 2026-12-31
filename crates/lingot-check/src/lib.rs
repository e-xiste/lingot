//! lingot-check : résolution des noms, typage, règles d'accès, choix des
//! index, plans, catalogue d'erreurs.
//!
//! Tous les fichiers `.lingot` sont lus comme une seule source. La
//! vérification se fait en deux passes : la première relève les index dont
//! les vues et les actions ont besoin, la seconde produit les plans sur les
//! index figés.

mod authority;
pub mod batches;
pub mod catalog;
pub mod client;
mod columns;
pub mod compile;
pub mod config;
mod derived;
pub(crate) mod effects;
pub use effects::resolve_origin;
pub mod ext;
mod formrules;
mod forms;
mod history;
pub mod i18n;
mod ingest;
pub mod ir;
pub mod language;
pub mod pages;
pub mod pickers;
mod prefilter;
pub mod report;
mod roles;
mod testdecl;
mod tokens;
pub mod ui;
mod variants;
mod writes;

use compile::{Compiler, IndexReq, PEnv, SelMode, Unit, build_indexes, find_index};
use ir::*;
use lingot_store::migrate::Directive;
use lingot_store::schema::{
    ChildRef, ColumnDef, DefaultKind, IndexDef, OnDelete, SYS_TREES, TABLE_AUTH_USER, TableDef,
};
use lingot_store::{KeyCol, RowLayout};
use lingot_syntax::ast::{self, Decl, ExprKind, PolicyRule};
use lingot_syntax::template::Template;
use lingot_syntax::{Diagnostic, Span, parse_source_full, parse_template_with};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Les sources d'une application.
#[derive(Clone, Debug, Default)]
pub struct SourceSet {
    pub toml: Option<String>,
    /// (nom du fichier, contenu), triés par nom.
    pub files: Vec<(String, String)>,
    /// (nom du fichier sans dossier, contenu).
    pub templates: Vec<(String, String)>,
    /// Fichiers de `static/` : (nom sans dossier, contenu), triés par nom.
    pub statics: Vec<(String, Vec<u8>)>,
    /// Catalogues de messages, `messages/<code>.toml` : (nom sans dossier,
    /// contenu), triés par nom. Un sous-dossier y figure sous `nom/` (refusé,
    /// E0109).
    pub messages: Vec<(String, String)>,
    /// Fichiers de `public/`, servis à la racine (9 décembre 2026) : (nom,
    /// contenu), triés par nom ; ceux de `public/.well-known/` sous
    /// `.well-known/<nom>`. Un autre dossier y figure sous `nom/`, un lien
    /// ou un fichier spécial sous `nom@` (refusés, E0108).
    pub publics: Vec<(String, Vec<u8>)>,
    /// Modules client, `client/<nom>.js` (10 décembre 2026) : (nom du
    /// fichier, contenu), triés par nom. Un dossier y figure sous `nom/`,
    /// un lien ou un fichier spécial sous `nom@` (refusés, E0541).
    pub client: Vec<(String, Vec<u8>)>,
    /// Fichiers illisibles : (nom, cause). Chacun donne une erreur E0107.
    pub unreadable: Vec<(String, String)>,
    /// `static` ou `public` qui n'est pas un vrai dossier (rapport n° 51,
    /// Mo1 et m5) : (dossier, `true` pour un lien symbolique, `false` pour
    /// un fichier ou un fichier spécial). Refusé (E0108), jamais lu.
    pub bad_dirs: Vec<(&'static str, bool)>,
    /// Modules d'extension, `ext/*.wasm` : (nom sans dossier, contenu),
    /// triés par nom. Un lien ou un fichier spécial n'est pas lu.
    pub exts: Vec<(String, Vec<u8>)>,
}

impl SourceSet {
    /// Lit `lingot.toml`, les `*.lingot`, `templates/*.html` et `static/*` d'un dossier.
    pub fn load(dir: &Path) -> std::io::Result<SourceSet> {
        let mut set = SourceSet {
            toml: std::fs::read_to_string(dir.join("lingot.toml")).ok(),
            ..Default::default()
        };
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "lingot") {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                match std::fs::read_to_string(&path) {
                    Ok(text) => set.files.push((name, text)),
                    Err(e) => set.unreadable.push((name, e.to_string())),
                }
            }
        }
        set.files.sort();
        if let Ok(rd) = std::fs::read_dir(dir.join("templates")) {
            for entry in rd {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == "html") {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    match std::fs::read_to_string(&path) {
                        Ok(text) => set.templates.push((name, text)),
                        Err(e) => set.unreadable.push((format!("templates/{name}"), e.to_string())),
                    }
                }
            }
        }
        set.templates.sort();
        let static_ok = served_dir(dir, "static", &mut set);
        if let Some(rd) = static_ok.then(|| std::fs::read_dir(dir.join("static")).ok()).flatten() {
            for entry in rd {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                // Jamais de lien suivi ni de fichier spécial lu : un lien
                // symbolique servirait un fichier hors de l'application, un
                // tube ou un périphérique bloquerait la lecture. Le type se
                // lit sans suivre le lien ; `check` refuse ces entrées (E0108).
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    set.unreadable
                        .push((format!("static/{name}"), "cannot read file metadata".into()));
                    continue;
                };
                if meta.is_dir() {
                    set.statics.push((format!("{name}/"), Vec::new()));
                    continue;
                }
                if !meta.is_file() {
                    set.statics.push((format!("{name}@"), Vec::new()));
                    continue;
                }
                // Lecture bornée : la taille annoncée peut mentir ou changer.
                let mut body = Vec::new();
                let read = std::fs::File::open(&path).and_then(|f| {
                    use std::io::Read;
                    f.take(ir::STATIC_MAX_BYTES as u64 + 1).read_to_end(&mut body)
                });
                match read {
                    Ok(_) => set.statics.push((name, body)),
                    Err(e) => set.unreadable.push((format!("static/{name}"), e.to_string())),
                }
            }
        }
        set.statics.sort();
        // `client/` : comme `static/`, ni lien suivi ni fichier spécial lu.
        let client_dir = dir.join("client");
        if std::fs::symlink_metadata(&client_dir).is_ok_and(|m| m.is_dir())
            && let Ok(rd) = std::fs::read_dir(&client_dir)
        {
            for entry in rd {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                match std::fs::symlink_metadata(&path) {
                    Ok(meta) if meta.is_dir() => set.client.push((format!("{name}/"), Vec::new())),
                    Ok(meta) if !meta.is_file() => set.client.push((format!("{name}@"), Vec::new())),
                    Ok(_) => {
                        let mut body = Vec::new();
                        let read = std::fs::File::open(&path).and_then(|f| {
                            use std::io::Read;
                            f.take(client::MODULE_MAX_BYTES as u64 + 1).read_to_end(&mut body)
                        });
                        match read {
                            Ok(_) => set.client.push((name, body)),
                            Err(e) => set.unreadable.push((format!("client/{name}"), e.to_string())),
                        }
                    }
                    Err(e) => set.unreadable.push((format!("client/{name}"), e.to_string())),
                }
            }
        }
        set.client.sort();
        if let Ok(rd) = std::fs::read_dir(dir.join("messages")) {
            for entry in rd {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                // Comme `static/` : ni lien suivi, ni fichier spécial lu.
                match std::fs::symlink_metadata(&path) {
                    Ok(meta) if meta.is_file() => {
                        let mut body = Vec::new();
                        let read = std::fs::File::open(&path).and_then(|f| {
                            use std::io::Read;
                            f.take(i18n::CATALOG_MAX_BYTES as u64 + 1).read_to_end(&mut body)
                        });
                        match read.map(|_| String::from_utf8(body)) {
                            Ok(Ok(text)) => set.messages.push((name, text)),
                            Ok(Err(_)) => set
                                .unreadable
                                .push((format!("messages/{name}"), "not valid UTF-8".into())),
                            Err(e) => set.unreadable.push((format!("messages/{name}"), e.to_string())),
                        }
                    }
                    Ok(_) => set.messages.push((format!("{name}/"), String::new())),
                    Err(e) => set.unreadable.push((format!("messages/{name}"), e.to_string())),
                }
            }
        }
        set.messages.sort();
        if served_dir(dir, "public", &mut set) {
            read_public(&dir.join("public"), "", &mut set);
        }
        set.publics.sort();
        if let Ok(rd) = std::fs::read_dir(dir.join("ext")) {
            for entry in rd {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                // Comme `static/` : ni lien suivi, ni fichier spécial lu ;
                // lecture bornée.
                if path.extension().is_some_and(|e| e == "wasm")
                    && !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                {
                    // Rapport n° 61, m1 : noté, pour un message exact.
                    set.exts.push((format!("{name}@"), Vec::new()));
                } else if path.extension().is_some_and(|e| e == "wasm") {
                    let mut body = Vec::new();
                    let read = std::fs::File::open(&path).and_then(|f| {
                        use std::io::Read;
                        f.take(lingot_ext::MODULE_MAX_BYTES as u64 + 1).read_to_end(&mut body)
                    });
                    match read {
                        Ok(_) => set.exts.push((name, body)),
                        Err(e) => set.unreadable.push((format!("ext/{name}"), e.to_string())),
                    }
                }
            }
        }
        set.exts.sort();
        Ok(set)
    }
}

/// Rapport n° 51, Mo1 : `static/` et `public/` sont des dossiers de
/// l'application, jamais un lien symbolique (qui servirait un dossier hors
/// de l'application, `/etc` par exemple) ni un fichier. Le type se lit sans
/// suivre le lien. `true` : un vrai dossier, ou absent ; sinon il est noté
/// dans `bad_dirs` (E0108) et rien n'en est lu, pas même les noms.
fn served_dir(app: &Path, name: &'static str, set: &mut SourceSet) -> bool {
    match std::fs::symlink_metadata(app.join(name)) {
        Ok(m) if m.file_type().is_symlink() => {
            set.bad_dirs.push((name, true));
            false
        }
        Ok(m) if !m.is_dir() => {
            set.bad_dirs.push((name, false));
            false
        }
        _ => true,
    }
}

/// E0108 pour `static` ou `public` qui n'est pas un vrai dossier.
fn bad_dir(set: &SourceSet, name: &str, errs: &mut Vec<Diagnostic>) {
    for (_, link) in set.bad_dirs.iter().filter(|d| d.0 == name) {
        let (msg, fix) = if *link {
            (
                format!("`{name}/` is a symbolic link"),
                format!(
                    "make `{name}/` a real folder of the application and copy the files into it: Lingot never follows a link, which could serve files from outside the application"
                ),
            )
        } else {
            (
                format!("`{name}` is a file, not a folder"),
                format!(
                    "`{name}/` must be a folder: remove or rename the file `{name}`, then put the served files in a folder `{name}/`"
                ),
            )
        };
        errs.push(Diagnostic::new(
            "E0108",
            &format!("{name}/"),
            Span::new(0, 1, 1),
            msg,
            fix,
        ));
    }
}

/// Nom admis pour un fichier ou un dossier de `public/` : minuscules,
/// chiffres, `.`, `_`, `-`, commençant par une lettre ou un chiffre.
fn public_name_ok(name: &str) -> bool {
    name.len() <= 100
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// Lit `public/` et ses sous-dossiers (rapport n° 52, B4 : `public/fonts/`
/// est servi sous `/fonts/`), `ir::PUBLIC_MAX_DEPTH` niveaux au plus : ni
/// lien suivi, ni fichier spécial lu, lecture bornée. Un dossier trop
/// profond ou mal nommé n'est pas lu : il figure sous `nom/` (refusé).
fn read_public(dir: &Path, prefix: &str, set: &mut SourceSet) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let depth = prefix.matches('/').count();
    for entry in rd.flatten() {
        // Au-delà du nombre admis, la vérification refuse : inutile de
        // lire plus loin.
        if set.publics.len() > ir::PUBLIC_MAX_FILES {
            return;
        }
        let path = entry.path();
        let name = format!(
            "{prefix}{}",
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        );
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            set.unreadable
                .push((format!("public/{name}"), "cannot read file metadata".into()));
            continue;
        };
        if meta.is_dir() {
            let base = name.rsplit('/').next().unwrap_or("");
            let named = public_name_ok(base) || name == ".well-known";
            if named && depth < ir::PUBLIC_MAX_DEPTH {
                read_public(&path, &format!("{name}/"), set);
            } else {
                set.publics.push((format!("{name}/"), Vec::new()));
            }
            continue;
        }
        if !meta.is_file() {
            set.publics.push((format!("{name}@"), Vec::new()));
            continue;
        }
        let mut body = Vec::new();
        let read = std::fs::File::open(&path).and_then(|f| {
            use std::io::Read;
            f.take(ir::PUBLIC_MAX_BYTES as u64 + 1).read_to_end(&mut body)
        });
        match read {
            Ok(_) => set.publics.push((name, body)),
            Err(e) => set.unreadable.push((format!("public/{name}"), e.to_string())),
        }
    }
}

/// Résultat d'une vérification.
pub struct Checked {
    pub program: Option<Program>,
    pub errors: Vec<Diagnostic>,
}

const BUILTIN_TYPES: [&str; 10] = [
    "id",
    "int",
    "decimal",
    "bool",
    "text",
    "date",
    "timestamp",
    "interval",
    "file",
    "json",
];
const BUILTIN_FUNCS: [&str; 44] = [
    "round",
    "matches",
    "within",
    "inside",
    "json_text",
    "json_int",
    "json_decimal",
    "json_bool",
    "json_get",
    "json_id",
    "contains",
    "contains_all",
    "starts_with",
    "only",
    "only_alnum",
    "file_name",
    "file_size",
    "file_type",
    "now",
    "today",
    "date",
    "extract",
    "lower",
    "upper",
    "trim",
    "trim_ascii",
    "chr",
    "unaccent",
    "lpad",
    "length",
    "word_count",
    "replace",
    "substring",
    "split_part",
    "strpos",
    "coalesce",
    "count",
    "sum",
    "min",
    "max",
    "random_token",
    "random_code",
    "date_trunc",
    "secret",
];

struct Decls<'a> {
    enums: Vec<&'a ast::EnumDecl>,
    tables: Vec<&'a ast::TableDecl>,
    predicates: Vec<&'a ast::PredicateDecl>,
    views: Vec<&'a ast::ViewDecl>,
    actions: Vec<&'a ast::ActionDecl>,
    policies: Vec<&'a ast::PolicyDecl>,
    pages: Vec<&'a ast::PageDecl>,
    exposes: Vec<&'a ast::ExposeDecl>,
    schedules: Vec<&'a ast::ScheduleDecl>,
    downloads: Vec<&'a ast::DownloadDecl>,
    layouts: Vec<&'a ast::LayoutDecl>,
    migrations: Vec<&'a ast::MigrateDecl>,
    effects: Vec<&'a ast::EffectDecl>,
    externs: Vec<&'a ast::ExternDecl>,
    tests: Vec<&'a ast::TestDecl>,
}

/// Empreinte FNV-1a 64 bits : l'`ETag` d'un fichier statique.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Valide les fichiers de `static/` (E0108) et prépare ceux qui seront servis.
fn static_files(src: &SourceSet, errs: &mut Vec<Diagnostic>) -> Vec<ir::StaticFile> {
    let mut out = Vec::new();
    bad_dir(src, "static", errs);
    let mut refuse = |name: &str, msg: String, fix: String| {
        errs.push(Diagnostic::new(
            "E0108",
            &format!("static/{name}"),
            Span::new(0, 1, 1),
            msg,
            fix,
        ));
    };
    let allowed = || {
        let exts: Vec<String> = ir::STATIC_TYPES.iter().map(|t| format!("`.{}`", t.0)).collect();
        exts.join(", ")
    };
    if src.statics.len() > ir::STATIC_MAX_FILES {
        refuse(
            "",
            format!(
                "`static/` holds {} files, the limit is {}",
                src.statics.len(),
                ir::STATIC_MAX_FILES
            ),
            "remove files that no template uses".to_string(),
        );
    }
    for (name, body) in &src.statics {
        if name.ends_with('/') {
            refuse(
                name,
                format!("`static/{name}` is a folder"),
                "`static/` is flat: move the files up and name them `static/<file>`".to_string(),
            );
            continue;
        }
        if let Some(real) = name.strip_suffix('@') {
            refuse(
                real,
                format!("`static/{real}` is a symbolic link or a special file"),
                "copy the file itself into `static/`: Lingot serves regular files only and never follows a link"
                    .to_string(),
            );
            continue;
        }
        let well_named = name.len() <= 100
            && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
        if !well_named {
            refuse(
                name,
                format!("static file name `{name}` is not allowed"),
                "use lowercase letters, digits, `.`, `_` and `-`, starting with a letter or a digit".to_string(),
            );
            continue;
        }
        let ext = name.rsplit_once('.').map_or("", |p| p.1);
        let Some((_, content_type)) = ir::STATIC_TYPES.iter().find(|t| t.0 == ext) else {
            refuse(
                name,
                format!("static file `{name}` has an extension that Lingot does not serve"),
                format!(
                    "allowed extensions: {}; Lingot sends no JavaScript and no HTML from `static/`",
                    allowed()
                ),
            );
            continue;
        };
        if body.len() > ir::STATIC_MAX_BYTES {
            refuse(
                name,
                format!("static file `{name}` is larger than {} MiB", ir::STATIC_MAX_BYTES >> 20),
                "compress or resize it, or host large media outside the application".to_string(),
            );
            continue;
        }
        out.push(ir::StaticFile {
            name: name.clone(),
            content_type,
            body: body.clone(),
            etag: format!("\"{:016x}\"", fnv1a(body)),
        });
    }
    out
}

/// Routes des pages (vrai) et des téléchargements (faux) : segments
/// littéraux, `None` pour un paramètre. Un lien d'un gabarit n'est préfixé
/// de la langue que s'il peut mener à une page (langue dans le chemin).
fn link_routes(d: &[Decl]) -> Vec<(Vec<Option<String>>, bool)> {
    let shape = |path: &str| -> Vec<Option<String>> {
        if path == "/" {
            return Vec::new();
        }
        path.trim_start_matches('/')
            .split('/')
            .map(|s| (!s.starts_with('{')).then(|| s.to_string()))
            .collect()
    };
    d.iter()
        .filter_map(|decl| match decl {
            Decl::Page(p) => Some((shape(&p.path), true)),
            Decl::Download(x) => Some((shape(&x.path), false)),
            _ => None,
        })
        .collect()
}

/// Valide les fichiers de `public/` (E0108), servis à la racine, et ajoute
/// le `sitemap.xml` de `[seo] sitemap` (9 décembre 2026). `pages` : les
/// chemins déclarés ; `compiled` : les pages compilées.
fn public_files(
    src: &SourceSet,
    config: Option<&ir::Config>,
    pages: &[(&str, Span)],
    downloads: &[&str],
    compiled: &[ir::Page],
    errs: &mut Vec<Diagnostic>,
) -> (Vec<ir::StaticFile>, Option<ir::SitemapPlan>) {
    let mut out = Vec::new();
    bad_dir(src, "public", errs);
    let mut refuse = |name: &str, msg: String, fix: String| {
        errs.push(Diagnostic::new(
            "E0108",
            &format!("public/{name}"),
            Span::new(0, 1, 1),
            msg,
            fix,
        ));
    };
    let allowed = || {
        let exts: Vec<String> = ir::PUBLIC_TYPES.iter().map(|t| format!("`.{}`", t.0)).collect();
        exts.join(", ")
    };
    if src.publics.len() > ir::PUBLIC_MAX_FILES {
        refuse(
            "",
            format!(
                "`public/` holds {} files, the limit is {}",
                src.publics.len(),
                ir::PUBLIC_MAX_FILES
            ),
            "keep the files served at the root (`robots.txt`, `favicon.ico`, `llms.txt`...); the others go to `static/`"
                .to_string(),
        );
    }
    for (name, body) in &src.publics {
        if let Some(dir) = name.strip_suffix('/') {
            let base = dir.rsplit('/').next().unwrap_or("");
            if public_name_ok(base) {
                refuse(
                    dir,
                    format!(
                        "folder `public/{dir}` is more than {} levels deep",
                        ir::PUBLIC_MAX_DEPTH
                    ),
                    format!(
                        "keep at most {} levels of folders in `public/` (`public/fonts/latin/x.woff2`): move the files up",
                        ir::PUBLIC_MAX_DEPTH
                    ),
                );
            } else {
                refuse(
                    dir,
                    format!("folder name `public/{dir}` is not allowed"),
                    "name folders with lowercase letters, digits, `.`, `_` and `-`, starting with a letter or a digit (only `.well-known` starts with a dot)".to_string(),
                );
            }
            continue;
        }
        if let Some(real) = name.strip_suffix('@') {
            refuse(
                real,
                format!("`public/{real}` is a symbolic link or a special file"),
                "copy the file itself into `public/`: Lingot serves regular files only and never follows a link"
                    .to_string(),
            );
            continue;
        }
        let file = name.rsplit('/').next().unwrap_or(name);
        let folders: Vec<&str> = name.split('/').collect();
        let folders = &folders[..folders.len() - 1];
        if !public_name_ok(file)
            || folders.len() > ir::PUBLIC_MAX_DEPTH
            || folders
                .iter()
                .enumerate()
                .any(|(i, f)| !(public_name_ok(f) || i == 0 && *f == ".well-known"))
        {
            refuse(
                name,
                format!("public file name `{name}` is not allowed"),
                "use lowercase letters, digits, `.`, `_` and `-`, starting with a letter or a digit".to_string(),
            );
            continue;
        }
        // Rapport n° 53, m5 : un dossier de premier niveau ne recouvre ni
        // un espace de Lingot (`/static/`, `/api/`), ni le préfixe d'une
        // langue (`/en/`), où il ne serait jamais servi.
        if let Some(top) = folders.first() {
            let lang = config.is_some_and(|c| c.languages.iter().any(|l| l == top));
            if lang || matches!(*top, "static" | "api" | "_lingot" | "_action") {
                refuse(
                    name,
                    format!(
                        "folder `public/{top}` covers {}",
                        if lang {
                            format!(
                                "the prefix of the language `{top}` (`/{top}/...` serves the pages in that language)"
                            )
                        } else {
                            format!("`/{top}/`, which Lingot serves itself")
                        }
                    ),
                    if *top == "static" {
                        format!(
                            "move the file to `static/{}`, served at `/static/`",
                            &name["static/".len()..]
                        )
                    } else {
                        format!(
                            "rename the folder (`public/files/{}`): `/static/`, `/api/`, `/_lingot/`, `/_action/` and the language prefixes belong to Lingot",
                            &name[top.len() + 1..]
                        )
                    },
                );
                continue;
            }
        }
        let ext = file.rsplit_once('.').map_or("", |p| p.1);
        let Some((_, content_type)) = ir::PUBLIC_TYPES.iter().find(|t| t.0 == ext) else {
            refuse(
                name,
                format!("public file `{name}` has an extension that Lingot does not serve"),
                format!(
                    "allowed extensions: {}; Lingot sends no JavaScript and no HTML from `public/`: a page is declared by `page`",
                    allowed()
                ),
            );
            continue;
        };
        if body.len() > ir::PUBLIC_MAX_BYTES {
            refuse(
                name,
                format!("public file `{name}` is larger than {} MiB", ir::PUBLIC_MAX_BYTES >> 20),
                "keep root files small; large media go to `static/` or outside the application".to_string(),
            );
            continue;
        }
        if let Some((path, _)) = pages.iter().find(|(p, _)| p.strip_prefix('/') == Some(name.as_str())) {
            refuse(
                name,
                format!("public file `{name}` and page \"{path}\" have the same address"),
                format!("rename the page or remove `public/{name}`: one address, one answer"),
            );
            continue;
        }
        // Rapport n° 51, m1 : un `download` aussi a une adresse.
        if let Some(path) = downloads.iter().find(|p| p.strip_prefix('/') == Some(name.as_str())) {
            refuse(
                name,
                format!("public file `{name}` and download \"{path}\" have the same address"),
                format!("change the path of the download or remove `public/{name}`: one address, one answer"),
            );
            continue;
        }
        out.push(ir::StaticFile {
            name: name.clone(),
            content_type,
            body: body.clone(),
            etag: format!("\"{:016x}\"", fnv1a(body)),
        });
    }
    let Some(seo) = config.and_then(|c| c.seo.as_ref()).filter(|s| s.sitemap) else {
        return (out, None);
    };
    if src.publics.iter().any(|p| p.0 == "sitemap.xml") {
        refuse(
            "sitemap.xml",
            "`public/sitemap.xml` and `[seo] sitemap = true` both make `/sitemap.xml`".into(),
            "remove `public/sitemap.xml` and let Lingot write it from the cached pages, or remove `sitemap = true`"
                .into(),
        );
        return (out, None);
    }
    if downloads.contains(&"/sitemap.xml") {
        refuse(
            "sitemap.xml",
            "download \"/sitemap.xml\" and `[seo] sitemap = true` both make `/sitemap.xml`".into(),
            "change the path of the download, or remove `sitemap = true`".into(),
        );
        return (out, None);
    }
    if let Some((path, _)) = pages.iter().find(|(p, _)| *p == "/sitemap.xml") {
        refuse(
            "sitemap.xml",
            format!("page \"{path}\" and `[seo] sitemap = true` both make `/sitemap.xml`"),
            "rename the page, or remove `sitemap = true`".into(),
        );
        return (out, None);
    }
    let langs: &[String] = match config {
        Some(c) if c.lang_path => &c.languages,
        _ => &[],
    };
    let listed: Vec<&ir::Page> = compiled
        .iter()
        .filter(|p| p.cache.is_some() && p.segs.iter().all(|s| matches!(s, ir::Seg::Lit(_))))
        .collect();
    let dynamic = compiled.iter().any(|p| p.sitemap.is_some());
    if listed.is_empty() && !dynamic {
        errs.push(Diagnostic::new(
            "E0130",
            "lingot.toml",
            Span::new(0, 1, 1),
            "`[seo] sitemap = true`, but no page would be listed",
            "the sitemap lists the pages that declare `cache` and have no path parameter: add `cache interval '1 hour'` to the public pages, or remove `sitemap`",
        ));
        return (out, None);
    }
    let at = |lang: usize, path: &str| {
        if lang == 0 {
            format!("{}{path}", seo.origin)
        } else {
            format!("{}/{}{path}", seo.origin, langs[lang])
        }
    };
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    for p in listed {
        for lang in 0..langs.len().max(1) {
            xml.push_str("<url><loc>");
            xml.push_str(&at(lang, &p.path));
            xml.push_str("</loc>");
            if !langs.is_empty() {
                for (i, code) in langs.iter().enumerate() {
                    xml.push_str(&format!(
                        "<xhtml:link rel=\"alternate\" hreflang=\"{code}\" href=\"{}\"/>",
                        at(i, &p.path)
                    ));
                }
                xml.push_str(&format!(
                    "<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\"/>",
                    at(0, &p.path)
                ));
            }
            xml.push_str("</url>\n");
        }
    }
    if dynamic {
        let plan = ir::SitemapPlan {
            head: xml,
            origin: seo.origin.clone(),
            langs: langs.to_vec(),
        };
        return (out, Some(plan));
    }
    xml.push_str("</urlset>\n");
    let body = xml.into_bytes();
    out.push(ir::StaticFile {
        name: "sitemap.xml".into(),
        content_type: "application/xml; charset=utf-8",
        etag: format!("\"{:016x}\"", fnv1a(&body)),
        body,
    });
    (out, None)
}

/// Vérifie toute la source d'une application.
pub fn check(src: &SourceSet) -> Checked {
    let mut files: Vec<String> = src.files.iter().map(|f| f.0.clone()).collect();
    let tpl_base = files.len();
    files.extend(src.templates.iter().map(|t| format!("templates/{}", t.0)));
    let toml_file = files.len();
    files.push("lingot.toml".to_string());
    let msg_base = files.len();
    // Un dossier ou un lien y figure sous `nom/` : nommé sans la barre.
    files.extend(
        src.messages
            .iter()
            .map(|m| format!("messages/{}", m.0.strip_suffix('/').unwrap_or(&m.0))),
    );

    let mut errs: Vec<Diagnostic> = Vec::new();
    for (name, cause) in &src.unreadable {
        errs.push(Diagnostic::new(
            "E0107",
            name,
            Span::new(0, 1, 1),
            format!("cannot read `{name}`: {cause}"),
            "save the file as UTF-8 text",
        ));
    }
    let mut decls: Vec<Decl> = Vec::new();
    // Déclarations abandonnées par l'analyseur : (mot-clé, nom).
    let mut broken: Vec<(String, String)> = Vec::new();
    for (i, (name, text)) in src.files.iter().enumerate() {
        let (d, e, b) = parse_source_full(i as u32, name, text);
        decls.extend(d);
        errs.extend(e);
        broken.extend(b);
    }
    // Listes de colonnes nommées : recopiées dans les vues avant tout
    // jugement (banc n° 1).
    let column_names = columns::expand(&mut decls, &files, &mut errs);
    let broken_kind = |k: &str| broken.iter().any(|b| b.0 == k);
    let statics = static_files(src, &mut errs);
    let config = config::parse(src.toml.as_deref(), toml_file as u32, &mut errs);
    let lang_path = config.as_ref().is_some_and(|c| c.lang_path);
    let mut templates: HashMap<String, (Template, u32)> = HashMap::new();
    // Liens de connexion des gabarits : (fichier, fournisseur, position).
    let mut oidc_links: Vec<(u32, String, Span)> = Vec::new();
    // Un gabarit refusé n'est pas lu jusqu'au bout : ses `{{t}}` manquent
    // (rapport n° 50, A1).
    let mut templates_failed = false;
    for (i, (name, text)) in src.templates.iter().enumerate() {
        let file = (tpl_base + i) as u32;
        let (t, e) = parse_template_with(file, &files[file as usize], text, lang_path);
        templates_failed |= !e.is_empty();
        // Rapport n° 61, m6 : un gabarit refusé n'est pas lu jusqu'au bout,
        // et ses composants ne sont pas relevés. Sans `[ui]`, l'erreur qui
        // le demande sortait donc au passage suivant, après une première
        // erreur sur un composant qui n'a pas de sens sans cette section.
        if !e.is_empty()
            && t.ui.is_empty()
            && config.as_ref().is_some_and(|cfg| cfg.ui.is_none())
            && let Some(at) = text.find(" ui=\"")
        {
            let line = text[..at].matches('\n').count() as u32 + 1;
            let col = text[..at].rsplit('\n').next().map_or(0, |l| l.chars().count()) as u32 + 2;
            errs.push(Diagnostic::new(
                "E0517",
                &files[file as usize],
                Span::new(file, line, col),
                "`ui` components need the `[ui]` section of `lingot.toml`",
                "add `[ui]` to `lingot.toml` (theme `aura`, primary color `emerald`, dark mode `auto` by default): Lingot then builds the stylesheet of the components and of the Tailwind classes the templates use",
            ));
        }
        errs.extend(e);
        oidc_links.extend(t.oidc.iter().map(|(n, sp)| (file, n.clone(), *sp)));
        for (wanted, span) in &t.statics {
            if !src.statics.iter().any(|s| s.0 == *wanted) {
                let known: Vec<String> = src.statics.iter().map(|s| format!("`/static/{}`", s.0)).collect();
                errs.push(Diagnostic::new(
                    "E0509",
                    &files[file as usize],
                    *span,
                    format!("static file `static/{wanted}` does not exist"),
                    if known.is_empty() {
                        format!("create the file `static/{wanted}` next to `templates/`")
                    } else {
                        format!(
                            "create `static/{wanted}`, or use an existing file: {}",
                            known.join(", ")
                        )
                    },
                ));
            }
        }
        templates.insert(name.clone(), (t, file));
    }
    // Rapport n° 62, M3 : les champs d'un gabarit inclus dans un formulaire
    // sont ceux de ce formulaire, avant tout jugement des formulaires.
    forms::fields_through_includes(&mut templates, &files, &mut errs);
    // Rapport n° 52, B6 : `docs.fr.html` et `docs.en.html` sont les versions
    // de `docs.html`, jointes en un seul gabarit.
    if let Some(cfg) = &config {
        variants::merge(&mut templates, &cfg.languages, &files, &mut errs);
    }
    // Avec `[seo] origin` (30 décembre 2026 ; avant, seulement avec la
    // langue dans le chemin) : le lien `canonical` de chaque page, et ses
    // `hreflang` quand la langue est dans le chemin, avant `</head>`. Un
    // `canonical` écrit à la main en ferait deux (sous `[i18n] path`, le
    // gabarit l'a déjà refusé).
    if config.as_ref().is_some_and(|c| c.seo.is_some()) {
        let mut names: Vec<&String> = templates.keys().filter(|_| !lang_path).collect();
        names.sort();
        for name in names {
            let (t, file) = &templates[name];
            for span in &t.seo.canonical {
                errs.push(Diagnostic::new(
                    "E0501",
                    &files[*file as usize],
                    *span,
                    "`<link rel=\"canonical\">` written by hand: Lingot writes it",
                    "remove the `<link>`: with `[seo] origin`, Lingot writes before `</head>` the `canonical` link of each page, absolute on the origin, from the route (its path parameters re-encoded, never the query string or the `Host` header)",
                ));
            }
        }
        for (t, _) in templates.values_mut() {
            if t.seo.head_end {
                ui::node_before_head_end(&mut t.nodes, lingot_syntax::template::TNode::HeadLinks);
            }
        }
    }
    // Composants et classes des gabarits, feuille de l'application, liée
    // avant `</head>` (section « Composants d'interface »).
    let mut stylesheet = match &config {
        Some(cfg) => ui::stylesheet(
            cfg.ui.as_ref(),
            &mut templates,
            &files,
            toml_file as u32,
            &ui::app_classes(&src.statics),
            &mut errs,
        ),
        None => None,
    };
    // Rapport n° 60, M5 : `<meta name="viewport">` pour qui ne l'écrit pas,
    // en dernier dans `<head>`, après le lien de la feuille.
    ui::viewport(&mut templates);
    // Modules client et cartes (10 décembre 2026).
    let client_assets = client::assets(&src.client, &templates, &files, &mut errs);
    if let Some(cfg) = &config {
        ui::maps(cfg, &templates, &files, &mut errs);
    }
    // Un lien de connexion nomme un fournisseur déclaré (E0514). Sans
    // configuration lisible, son erreur suffit.
    if let Some(cfg) = &config {
        for (file, name, span) in &oidc_links {
            if cfg.oidc.iter().any(|o| o.name == *name) {
                continue;
            }
            let known: Vec<String> = cfg.oidc.iter().map(|o| format!("`{}`", o.name)).collect();
            errs.push(Diagnostic::new(
                "E0514",
                &files[*file as usize],
                *span,
                format!("sign-in link names the identity provider `{name}`, which `lingot.toml` does not declare"),
                if known.is_empty() {
                    format!(
                        "declare it in `lingot.toml`: `[oidc.{name}]` with `issuer`, `client_id`, `client_secret` (the name of a secret) and `redirect_uri`"
                    )
                } else {
                    format!("use a declared provider ({}), or add `[oidc.{name}]` to `lingot.toml`", known.join(", "))
                },
            ));
        }
    }

    // Traductions : catalogues, et ce que les gabarits en font.
    let catalogs: Vec<(String, String, u32)> = src
        .messages
        .iter()
        .enumerate()
        .map(|(i, (n, t))| (n.clone(), t.clone(), (msg_base + i) as u32))
        .collect();
    let unreadable: Vec<String> = src.unreadable.iter().map(|u| u.0.clone()).collect();
    let messages = i18n::load(
        config
            .as_ref()
            .map(|c| c.languages.as_slice())
            .filter(|l| !l.is_empty()),
        config.is_none(),
        src.toml.as_deref(),
        toml_file as u32,
        &catalogs,
        &unreadable,
        &templates,
        templates_failed,
        &decls
            .iter()
            .filter_map(|d| match d {
                Decl::Download(x) if x.csv => Some(x.view.name.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        &files,
        &mut errs,
    );

    let mut d = Decls {
        enums: Vec::new(),
        tables: Vec::new(),
        predicates: Vec::new(),
        views: Vec::new(),
        actions: Vec::new(),
        policies: Vec::new(),
        pages: Vec::new(),
        exposes: Vec::new(),
        schedules: Vec::new(),
        downloads: Vec::new(),
        layouts: Vec::new(),
        migrations: Vec::new(),
        effects: Vec::new(),
        externs: Vec::new(),
        tests: Vec::new(),
    };
    for decl in &decls {
        match decl {
            Decl::Enum(x) => d.enums.push(x),
            Decl::Table(x) => d.tables.push(x),
            Decl::Predicate(x) => d.predicates.push(x),
            Decl::View(x) => d.views.push(x),
            Decl::Action(x) => d.actions.push(x),
            Decl::Policy(x) => d.policies.push(x),
            Decl::Page(x) => d.pages.push(x),
            Decl::Expose(x) => d.exposes.push(x),
            Decl::Schedule(x) => d.schedules.push(x),
            Decl::Download(x) => d.downloads.push(x),
            Decl::Layout(x) => d.layouts.push(x),
            Decl::Migrate(x) => d.migrations.push(x),
            Decl::Effect(x) => d.effects.push(x),
            Decl::Extern(x) => d.externs.push(x),
            Decl::Columns(_) => {}
            Decl::Test(x) => d.tests.push(x),
        }
    }

    let mut c = Compiler {
        files: &files,
        uses_visitor: false,
        no_browser: false,
        max_rows_read: config
            .as_ref()
            .map_or(ir::DEFAULT_MAX_ROWS_READ, |cfg| cfg.max_rows_read),
        max_view_rows: config
            .as_ref()
            .map_or(ir::DEFAULT_MAX_VIEW_ROWS, |cfg| cfg.max_view_rows),
        in_optional: false,
        max_export_rows: config
            .as_ref()
            .map_or(ir::DEFAULT_MAX_EXPORT_ROWS, |cfg| cfg.max_export_rows),
        allow_absent: false,
        absent_not_null: Vec::new(),
        link_routes: if lang_path { link_routes(&decls) } else { Vec::new() },
        page_routes: link_routes(&decls).into_iter().filter(|r| r.1).map(|r| r.0).collect(),
        step_links: (0, false),
        lang_codes: match &config {
            Some(cfg) if cfg.lang_path => cfg.languages.clone(),
            _ => Vec::new(),
        },
        errs,
        columns: column_names,
        schema: Schema::default(),
        enum_vals: Vec::new(),
        predicates: HashMap::new(),
        reqs: BTreeSet::new(),
        frozen: false,
        moving: None,
        // Configuration fautive : on ne reproche pas en plus l'absence de
        // `[operator]`.
        operator: config.as_ref().is_none_or(|c| c.operator.is_some()),
        // Configuration fautive : `request.theme` n'est pas reproché.
        ui: config.as_ref().is_none_or(|c| c.ui.is_some()),
        origin: config.as_ref().is_none_or(|c| c.seo.is_some()),
        link: false,
        file_ok: false,
        file_view: false,
        in_where: 0,
        view_scan: compile::ViewScan::No,
        array_link: None,
        open_view: false,
        paged_view: false,
        ext_view: false,
        ext_check: false,
        effects: Vec::new(),
        externs: HashMap::new(),
        broken_externs: HashMap::new(),
        json_id_at: Vec::new(),
        insert_target: None,
        authority: Vec::new(),
        global_roles: Vec::new(),
        token_writes: Vec::new(),
        password_setters: Vec::new(),
        role_misses: Vec::new(),
        role_notes: Vec::new(),
        role_dups: Vec::new(),
        history_from: false,
        search_view: false,
        search_here: false,
        search_reqs: BTreeSet::new(),
        geo_distance: None,
        messages,
    };
    build_schema(&mut c, &d);
    declare_names(&mut c, &d);
    // Les signatures des effets précèdent les actions, qui les lancent.
    c.effects = effects::signatures(&mut c, &d.effects);
    // Les fonctions d'extension aussi : chaque module est chargé et ses
    // exports contrôlés avant qu'une action ne les appelle.
    let ext_bounds = config.as_ref().map(|c| c.ext).unwrap_or_default();
    let externs = ext::signatures(&mut c, &d.externs, &src.exts, &ext_bounds);
    c.externs = externs.iter().map(|f| (f.name.clone(), f.clone())).collect();

    // Première passe : relève les index nécessaires.
    let (views, actions) = compile_units(&mut c, &d);
    let had_errors = !c.errs.is_empty();
    let mut capped: Vec<(String, usize)> = Vec::new();
    let (views, actions) = if had_errors {
        (views, actions)
    } else {
        // Présélection par trigrammes (15 décembre 2026) : les index que
        // demandent les vues filtrées par `contains`.
        for v in views.iter().flatten() {
            for q in all_queries(v) {
                if let prefilter::Verdict::Plan(found) = prefilter::analyse(&c.schema, q) {
                    found.request(&c.schema, q, &mut c.search_reqs, &mut c.reqs);
                }
            }
        }
        // Index compté (issue #29) pour la dernière table d'un agrégat ;
        // sinon, index couvrant d'un agrégat qui lit un intervalle non borné.
        let mut asked = BTreeSet::new();
        for v in views.iter().flatten() {
            asked.extend(compile::count_requests(&c.schema, &v.query));
        }
        let counts = compile::select_counts(&asked);
        for v in views.iter().flatten() {
            let own = compile::count_request(&c.schema, &v.query);
            if own.as_ref().is_none_or(|r| !counts.contains(r))
                && let Some(req) = compile::cover_request(&c.schema, &v.query)
            {
                c.reqs.insert(req);
            }
            // Rapport n° 76, M1 : une demande écartée par le plafond le dit.
            for r in compile::count_requests(&c.schema, &v.query) {
                if !counts.contains(&r) {
                    capped.push((v.name.clone(), r.table));
                }
            }
        }
        // Seconde passe : index figés, plans définitifs.
        let reqs = std::mem::take(&mut c.reqs);
        build_indexes(&mut c.schema, &reqs);
        compile::build_counts(&mut c.schema, &counts);
        let searches = std::mem::take(&mut c.search_reqs);
        compile::build_searches(&mut c.schema, &searches);
        link_children(&mut c.schema);
        c.frozen = true;
        // Les verdicts de la première passe sur les jetons sont provisoires
        // (`tokens.rs`) : la seconde les rend tous.
        c.token_writes.clear();
        c.role_notes.clear();
        compile_units(&mut c, &d)
    };

    let (mut views, mut actions) = (views, actions);
    // Une déclaration qui ne s'analyse pas existe quand même : ses usages ne
    // doivent pas être signalés comme des noms inconnus.
    if broken_kind("view") {
        views.push(None);
    }
    if broken_kind("action") {
        actions.push(None);
    }
    for v in views.iter_mut().flatten().filter(|_| c.errs.is_empty()) {
        compile::index_only(&c.schema, &mut v.query);
        for_variants(v, &mut |w| compile::index_only(&c.schema, &mut w.query));
    }
    if c.errs.is_empty() {
        for (decl, v) in d.views.iter().zip(views.iter_mut()) {
            let Some(v) = v else { continue };
            match prefilter::analyse(&c.schema, &v.query) {
                prefilter::Verdict::Plan(found) => found.plan(&c.schema, &mut v.query),
                prefilter::Verdict::Miss { table, why } => {
                    let note = unindexed_contains_note(&c, decl, v, table, &why);
                    c.role_notes.push(note);
                }
                prefilter::Verdict::Nothing => {}
            }
            prefilter::plan_nested(&c.schema, &mut v.query);
            let schema = &c.schema;
            let mut plan = |w: &mut View| {
                prefilter::plan_nested(schema, &mut w.query);
                if let prefilter::Verdict::Plan(found) = prefilter::analyse(schema, &w.query) {
                    found.plan(schema, &mut w.query);
                }
            };
            for (_, sorted) in &mut v.sorts {
                plan(sorted);
                for_variants(sorted, &mut plan);
            }
            for_variants(v, &mut plan);
            compile::counted_plans(&c.schema, &mut v.query);
        }
        capped.dedup();
        for (view, table) in capped {
            let span = d.views.iter().find(|x| x.name.name == view).map(|x| x.name.span);
            let at = span.map_or(String::new(), |s| {
                let file = c.files.get(s.file as usize).cloned().unwrap_or_default();
                format!("{file}:{}:{}: ", s.line, s.col)
            });
            c.role_notes.push(format!(
                "{at}view `{view}` aggregates `{tn}`, which already keeps {max} counted indexes (each one costs a read and a write on every write of the table): this aggregate reads its rows. Views that read the same columns share one counted index",
                tn = c.schema.tables[table].name,
                max = compile::COUNTS_PER_TABLE,
            ));
        }
    }
    password_fields_are_secret(&mut actions, &templates);
    if let Some(cfg) = &config {
        request_bound_holds_images(&mut c, cfg, &actions, src.toml.as_deref(), toml_file as u32);
        request_bound_holds_texts(&mut c, cfg, &actions, src.toml.as_deref(), toml_file as u32);
    }

    let (pages, apis, downloads, error_layouts) = pages::compile_pages(
        &mut c,
        &d.pages,
        &d.layouts,
        &d.downloads,
        &d.exposes,
        &views,
        &actions,
        &templates,
        config.as_ref(),
    );
    pages::image_sources(&mut c, &downloads, &templates);
    // Interface riche, tranche 3 : choix multiples et références.
    let guard = pickers::Guard {
        views: &d.views,
        actions: &d.actions,
        policies: &d.policies,
    };
    let pickers = pickers::check(&mut c, &templates, &views, &actions, &guard);
    let page_paths: Vec<(&str, Span)> = d.pages.iter().map(|p| (p.path.as_str(), p.span)).collect();
    let download_paths: Vec<&str> = d.downloads.iter().map(|x| x.path.as_str()).collect();
    let (publics, sitemap) = public_files(src, config.as_ref(), &page_paths, &download_paths, &pages, &mut c.errs);
    // Rapport n° 47 : cibles des boutons (toute application) ; styles en
    // ligne et listes filtrées sous une zone `lingot-live` (`[ui]`).
    ui::targets(&d.pages, &templates, &files, &mut c.errs);
    // Rapport n° 61, m6 : sans `[ui]` mais avec des composants, la section
    // va venir (E0517) ; ce qu'elle exigera des pages est dit du même coup.
    let ui_coming = !templates_failed
        && config.as_ref().is_some_and(|cfg| cfg.ui.is_none())
        && templates.values().any(|(t, _)| !t.ui.is_empty());
    if ui_coming {
        ui::seo(&d.pages, &templates, &files, &mut c.errs);
    }
    if config.as_ref().is_some_and(|cfg| cfg.ui.is_some()) {
        ui::seo(&d.pages, &templates, &files, &mut c.errs);
        ui::inline_styles(&templates, &files, &mut c.errs);
        ui::filters_in_live_zones(&d.pages, &templates, &files, &mut c.errs);
    }
    // Rapport n° 62, m5 à m7 : feuilles de l'application liées par chaque
    // page, leur poids, les classes de Lingot qu'elles redéfinissent.
    let app_css = ui::app_sheets(
        &d.pages,
        &templates,
        &files,
        config.as_ref().and_then(|cfg| cfg.ui.as_ref()),
        &src.statics,
        stylesheet.as_ref(),
        &mut c.errs,
    );
    // Rapport n° 57, M2 : `{{markdown}}` apporté par une inclusion.
    ui::markdown_in_text_includes(&d.pages, &templates, &files, &mut c.errs);
    ui::map_search_params(&d.pages, &templates, &files, &mut c.errs);
    let page_js = match &config {
        Some(cfg) => ui::page_scripts(
            &d.pages,
            &templates,
            &files,
            cfg,
            stylesheet.as_mut(),
            client_assets.as_ref(),
            &mut c.errs,
        ),
        None => Vec::new(),
    };

    // Un historique ne garde jamais un jeton tiré par `random_token()`.
    for (table, action, col, source) in history::tokens(&c.schema, &actions) {
        let name = c.schema.tables[table].name.clone();
        if let Some(t) = d.tables.iter().find(|t| t.name.name == name) {
            c.err(
                "E0224",
                t.history.unwrap_or(t.name.span),
                format!(
                    "table `{name}` keeps a history, and action `{action}` writes a value from `{source}` into `{name}.{col}`: the history would keep it after it is used"
                ),
                format!(
                    "keep the value of `{source}` in a table without history (`table {name}_tokens (...)`, joined by its `id`), or remove `with history` from `{name}`"
                ),
            );
        }
    }
    let schedules = compile_schedules(&mut c, &d.schedules, &views, &actions);
    let tests = testdecl::compile_tests(&mut c, &d.tests, &views, &actions);
    let migrations = compile_migrations(&mut c, &d.migrations);
    let sigs = std::mem::take(&mut c.effects);
    let effects = effects::compile(&mut c, &d.effects, &sigs, &views, &actions);

    let authority = std::mem::take(&mut c.authority);
    let global_roles = std::mem::take(&mut c.global_roles);
    let token_writes = std::mem::take(&mut c.token_writes);
    let password_setters = std::mem::take(&mut c.password_setters);
    // Rapport n° 67 (m6) : un index qui porte une colonne `text` relevée.
    // La valeur entière entre dans chaque clé : rien ne casse, mais le fil
    // d'écriture est tenu trois fois plus longtemps. Une note, avec la
    // mesure.
    for t in &c.schema.tables {
        if lingot_store::schema::history_base(&t.name).is_some() {
            continue;
        }
        for ix in &t.indexes {
            let Some((col, n)) = ix.cols.iter().find_map(|k| {
                let col = &t.cols[k.col];
                col.max_bytes
                    .filter(|n| col.ty == ColType::Text && *n > lingot_store::rows::TEXT_MAX_BYTES)
                    .map(|n| (col, n))
            }) else {
                continue;
            };
            let keys: Vec<&str> = ix.cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
            c.role_notes.push(format!(
                "table `{tn}` keeps an index on ({keys}) ({origin}), and `{tn}.{cn}` is raised to {n} bytes by `max_bytes`: the whole value enters each key of the index. Measured with 16 MiB values: a write holds the writer 0.8 s instead of 0.25 s, and the database stores the value twice. Sort or constrain on a short column instead (a title, a date, a digest of `{cn}` computed by an extension function and kept in its own column), and keep `{cn}` out of `unique (...)`, `order by` and `where`",
                tn = t.name,
                cn = col.name,
                keys = keys.join(", "),
                origin = if ix.unique {
                    "a `unique` constraint"
                } else {
                    "deduced from the `where` and `order by` of a view or an action"
                },
            ));
        }
    }
    // Issue #35 : une action exposée qui remplit une colonne `not null
    // default session.visitor` échoue toujours sur `/api/`, où il n'y a
    // pas de navigateur.
    for api in apis.iter().filter(|a| !a.is_view) {
        if let Some(act) = actions.get(api.target).and_then(Option::as_ref)
            && act.error_codes.iter().any(|k| k == "no_browser")
        {
            c.role_notes.push(format!(
                "action `{}` is exposed as `{}`, but it fills a `not null` column that defaults to `session.visitor`: on `/api/` there is no browser, so the call always fails with `no_browser`. Serve it from a page form, or declare the column without `not null` (the row then belongs to no browser)",
                act.name, api.path
            ));
        }
    }
    let mut role_notes: Vec<String> = Vec::new();
    for n in std::mem::take(&mut c.role_notes) {
        if !role_notes.contains(&n) {
            role_notes.push(n);
        }
    }
    let (unguarded, unguarded_unneeded) = columns::unguarded(&decls);
    let i18n = match std::mem::take(&mut c.messages) {
        i18n::Keys::Ready(i) => Some(i),
        _ => None,
    };
    let mut errors = c.errs;
    // Conséquences d'une déclaration qui ne s'analyse pas : seule la cause
    // est rendue.
    let consequences: &[(&str, &[&str])] = &[
        ("table", &["E0201", "E0701"]),
        ("enum", &["E0208"]),
        ("predicate", &["E0204"]),
        ("view", &["E0303", "E0211"]),
        ("action", &["E0303", "E0211"]),
        ("policy", &["E0301"]),
        ("effect", &["E0802"]),
        ("extern", &["E0204"]),
        ("columns", &["E0204"]),
    ];
    for (kind, codes) in consequences {
        if broken_kind(kind) {
            errors.retain(|e| !codes.contains(&e.code));
        }
    }
    // Rapport n° 68 (m11) : une fonction d'extension nommée comme un
    // agrégat (`count`) est refusée pour son nom ; ses appels, lus comme
    // l'agrégat, ne donnent pas une seconde erreur, fausse.
    let aggregates = ["count", "sum", "min", "max", "avg"];
    if errors.iter().any(|e| {
        e.code == "E0207"
            && aggregates
                .iter()
                .any(|a| e.message == format!("`{a}` is a built-in function"))
    }) {
        errors.retain(|e| e.code != "E0214");
    }
    // Rapport n° 68 (M1) : l'action qui déplace une ligne sous `unscoped`
    // rend sa référence libre. Quand une autre action s'appuie sur cette
    // référence, la sortie « déplacement ouvert » (`unscoped (T, D)`) ne
    // compile plus : la correction de l'erreur de dépôt dit de contrôler la
    // ligne, au lieu de proposer une ligne `policy` qui mènerait à E0305.
    let freeing: Vec<(String, String)> = errors
        .iter()
        .filter(|e| e.code == "E0305")
        .filter_map(|e| {
            let (head, tail) = e.message.split_once("` does so under `unscoped (")?;
            let action = head.rsplit_once('`')?.1;
            Some((action.to_string(), tail.split_once(')')?.0.to_string()))
        })
        .collect();
    for e in errors.iter_mut().filter(|e| e.code == "E0305") {
        let Some((action, table)) = freeing
            .iter()
            .find(|(a, _)| e.message.starts_with(&format!("action `{a}` (")))
        else {
            continue;
        };
        if !e.message.contains("the row would move into") {
            continue;
        }
        let Some((control, _)) = e.fix.split_once("; or if any user may move ") else {
            continue;
        };
        e.fix = format!(
            "{}, and make that policy control the row of `{table}` it updates as well; an open move (`unscoped`) is not possible here: other actions tie rows of `{table}` to the user through the column `{action}` writes",
            control.replace(&format!(" unscoped ({table});`"), ";`")
        );
    }
    // Banc n° 4 (14 décembre 2026) : une ligne trouvée par un jeton puis
    // recopiée dans une autre table (invitations recopiées dans les
    // membres) donnait sept erreurs, dont cinq conséquences : la colonne
    // écrite n'était plus de confiance pour chaque règle qui s'y appuie, le
    // rôle recopié n'était plus prouvé. Une erreur par cause : la première
    // action qui recopie porte l'erreur et la forme prouvée, les autres y
    // sont nommées, et les E0305 restantes attendent le `check` suivant
    // (le message dit combien).
    let marker = authority::COPIED_BY_TOKEN;
    let direct = |e: &Diagnostic| {
        e.code == "E0305"
            && e.message.starts_with("action `")
            && e.message.contains(marker)
            && !e.message.contains("is not trusted: ")
    };
    // Les actions qui recopient, dans l'ordre où les messages les nomment :
    // chacune est décrite par « action `x` (...) writes ... » jusqu'au motif.
    let mut copiers: Vec<(String, String)> = Vec::new();
    for e in errors.iter().filter(|e| e.code == "E0305") {
        let mut rest = e.message.as_str();
        while let Some(at) = rest.find(marker) {
            let piece = &rest[..at + marker.len()];
            if let Some(from) = piece.rfind("action `")
                && let Some((name, _)) = piece[from + 8..].split_once('`')
                && !copiers.iter().any(|c| c.0 == name)
            {
                copiers.push((name.to_string(), piece[from..].to_string()));
            }
            rest = &rest[at + marker.len()..];
        }
    }
    if let Some((first, described)) = copiers.first().cloned() {
        let held = errors.iter().filter(|e| e.code == "E0305").count();
        // L'erreur de l'action elle-même si elle existe ; sinon la première
        // conséquence, réduite à sa cause et à la forme prouvée.
        let root = match errors
            .iter()
            .find(|e| direct(e) && e.message.starts_with(&format!("action `{first}`")))
        {
            Some(e) => Some(e.clone()),
            None => errors
                .iter()
                .find(|e| e.code == "E0305" && e.message.contains(marker))
                .and_then(|e| {
                    let from = e.fix.find(authority::SEAT_FIX)?;
                    let to = e.fix[from..].find(authority::SEAT_FIX_END)? + authority::SEAT_FIX_END.len();
                    let mut d = e.clone();
                    d.message = described;
                    d.fix = e.fix[from..from + to].to_string();
                    Some(d)
                }),
        };
        if let Some(mut root) = root {
            // Rapport n° 70, A-m9 : la seule voie proposée est la forme
            // prouvée. `unscoped (<conteneur>)` collé tel quel ne compilait
            // pas (les E0305 retenues reviennent une à une, sans suite).
            if let Some(from) = root.fix.find(authority::SEAT_FIX)
                && let Some(to) = root.fix[from..].find(authority::SEAT_FIX_END)
            {
                root.fix = root.fix[from..from + to + authority::SEAT_FIX_END.len()].to_string();
            }
            let direct_others = errors.iter().filter(|e| direct(e)).count().saturating_sub(1);
            let withheld = held.saturating_sub(1 + direct_others);
            errors.retain(|e| e.code != "E0305");
            let others: Vec<String> = copiers[1..].iter().map(|c| format!("`{}`", c.0)).collect();
            if !others.is_empty() {
                root.message
                    .push_str(&format!("; {} copies the same way, same correction", others.join(", ")));
            }
            if withheld > 0 {
                root.message.push_str(&format!(
                    "; {withheld} other E0305 error(s), most of which rest on the copied column, are withheld until this one is corrected"
                ));
            }
            errors.push(root);
        }
    }
    // Les causes d'abord : configuration, source, puis gabarits.
    // Rapport n° 50, A1 : une clé de catalogue que nul gabarit n'emploie
    // (E0228) se déduit des gabarits ; elle passe après eux, pour que
    // `lingot_check`, limité à 20 erreurs, montre les causes d'abord.
    let derived = |e: &Diagnostic| e.code == "E0228" && e.message.ends_with("is used by no template");
    let rank = |e: &Diagnostic| (derived(e), e.file.starts_with("templates/"), e.file != "lingot.toml");
    errors.sort_by(|a, b| {
        (rank(a), &a.file, a.line, a.column, a.code).cmp(&(rank(b), &b.file, b.line, b.column, b.code))
    });
    errors.dedup();
    // Une route inconnue : la mise en page de la page de connexion, que tout
    // visiteur peut voir.
    // Sans page de connexion (application sans comptes, #39) : la première
    // page dont la mise en page sert aux erreurs ; elle ne charge que des
    // vues de `layout`, publiques.
    let fallback_layout = config.as_ref().and_then(|cfg| {
        pages
            .iter()
            .find(|p| p.path == cfg.login_page)
            .map(|p| p.error_layout)
            .unwrap_or_else(|| pages.iter().find_map(|p| p.error_layout))
    });
    let program = match (errors.is_empty(), config) {
        (true, Some(config)) => Some(Program {
            live: src.templates.iter().any(|t| t.1.contains("lingot-live")),
            uses_visitor: c.uses_visitor,
            config,
            views: views.into_iter().flatten().collect(),
            actions: {
                // Plans définitifs : l'empreinte des instructions par lots.
                let mut actions: Vec<Action> = actions.into_iter().flatten().collect();
                batches::seal(&c.schema, &mut actions);
                actions
            },
            schema: c.schema,
            fallback_layout,
            error_layouts,
            pages,
            apis,
            statics,
            publics,
            sitemap,
            stylesheet,
            client: client_assets,
            page_js,
            schedules,
            migrations,
            effects,
            externs,
            authority,
            global_roles,
            token_writes,
            password_setters,
            role_notes,
            unguarded,
            unguarded_unneeded,
            app_css,
            downloads,
            i18n,
            multi_params: pickers.multi,
            references: pickers.references,
            tests,
            predicates: d
                .predicates
                .iter()
                .map(|p| PredicateText {
                    name: p.name.name.clone(),
                    params: p
                        .params
                        .iter()
                        .map(|x| format!("{} {}", x.name.name, x.ty.name))
                        .collect::<Vec<_>>()
                        .join(", "),
                    body: report::fmt_expr(&p.body),
                })
                .collect(),
        }),
        _ => None,
    };
    // Rapport n° 70, A-m4 : une correction qui récrit la règle d'une unité
    // à débit garde ce débit. Chaque ligne `policy <nom>: ...;` proposée
    // sans `limit` le reçoit, après la règle, avant les dérogations.
    for d in &decls {
        let Decl::Policy(p) = d else { continue };
        let Some(l) = &p.limit else { continue };
        let limit = format!(
            " limit {}{} per interval '{}'{}",
            l.count,
            if l.failures { " failures" } else { "" },
            l.text,
            if l.by_account { " by account" } else { "" }
        );
        let head = format!("`policy {}: ", p.target.name);
        for e in errors.iter_mut().filter(|e| e.code != "E0307" && e.code != "E0101") {
            let mut out = String::with_capacity(e.fix.len() + limit.len());
            let mut rest = e.fix.as_str();
            while let Some(i) = rest.find(&head) {
                let (before, line) = rest.split_at(i + head.len());
                out.push_str(before);
                let Some(end) = line.find(";`") else {
                    rest = line;
                    break;
                };
                let rule = &line[..end];
                if rule.contains(" limit ") || rule.starts_with("operator") {
                    out.push_str(rule);
                } else {
                    let cut = [" unscoped (", " unguarded ("]
                        .iter()
                        .filter_map(|m| rule.rfind(m))
                        .min()
                        .unwrap_or(rule.len());
                    out.push_str(&rule[..cut]);
                    out.push_str(&limit);
                    out.push_str(&rule[cut..]);
                }
                rest = &line[end..];
            }
            out.push_str(rest);
            e.fix = out;
        }
    }
    Checked { program, errors }
}

/// Vérifie un dossier d'application.
pub fn check_dir(dir: &Path) -> std::io::Result<Checked> {
    Ok(check(&SourceSet::load(dir)?))
}

pub(crate) fn reserved_prefix(c: &mut Compiler, id: &ast::Ident, what: &str) -> bool {
    if id.name.starts_with("auth_") {
        c.err(
            "E0104",
            id.span,
            format!("{what} name `{}` uses the reserved prefix `auth_`", id.name),
            format!("rename it, for example `{}`", id.name.trim_start_matches("auth_")),
        );
        true
    } else {
        false
    }
}

fn build_schema(c: &mut Compiler, d: &Decls) {
    // Énumérations.
    for e in &d.enums {
        reserved_prefix(c, &e.name, "enum");
        if BUILTIN_TYPES.contains(&e.name.name.as_str()) || c.schema.enums.iter().any(|x| x.0 == e.name.name) {
            c.err(
                "E0207",
                e.name.span,
                format!("type `{}` is already defined", e.name.name),
                "choose another enum name",
            );
            continue;
        }
        let mut vals: Vec<String> = Vec::new();
        for (v, sp) in &e.values {
            if vals.contains(v) {
                c.err(
                    "E0207",
                    *sp,
                    format!("enum value '{v}' is listed twice"),
                    "list each value once",
                );
            } else {
                vals.push(v.clone());
            }
        }
        if vals.len() > 255 {
            c.err(
                "E0209",
                e.name.span,
                "an enum has at most 255 values",
                "use a table for a long list of values",
            );
            vals.truncate(255);
        }
        c.schema.enums.push((e.name.name.clone(), vals.clone()));
        c.enum_vals.push(vals);
    }
    c.schema.trees = SYS_TREES.iter().map(|s| s.to_string()).collect();

    // Table intégrée `auth_user`.
    let col = |name: &str, ty, not_null| ColumnDef {
        name: name.to_string(),
        ty,
        not_null,
        default: DefaultKind::None,
        references: None,
        max_bytes: None,
    };
    let auth_cols = vec![
        col("id", ColType::Id, true),
        col("email", ColType::Text, true),
        col("created_at", ColType::Timestamp, true),
    ];
    push_table(&mut c.schema, "auth_user", auth_cols);
    add_unique(&mut c.schema, 0, &[1]);

    // Tables : d'abord les noms, pour résoudre les références.
    let mut declared: Vec<(usize, &ast::TableDecl)> = Vec::new();
    for t in &d.tables {
        reserved_prefix(c, &t.name, "table");
        if t.name.name == "generate_series" {
            c.err(
                "E0209",
                t.name.span,
                "`generate_series` is the built-in series of integers, not a table name",
                "choose another name for the table",
            );
        }
        if t.name.name == "json_each" {
            c.err(
                "E0209",
                t.name.span,
                "`json_each` is the built-in source of the elements of a JSON array, not a table name",
                "choose another name for the table",
            );
        }
        if c.schema.table(&t.name.name).is_some() {
            c.err(
                "E0207",
                t.name.span,
                format!("table `{}` is declared twice", t.name.name),
                "keep one declaration per table",
            );
            continue;
        }
        push_table(&mut c.schema, &t.name.name, Vec::new());
        declared.push((c.schema.tables.len() - 1, t));
    }
    let histories: Vec<(usize, &ast::TableDecl)> = declared.iter().filter(|d| d.1.history.is_some()).copied().collect();
    for (ti, t) in declared {
        let mut cols: Vec<ColumnDef> = Vec::new();
        for (i, cd) in t.columns.iter().enumerate() {
            if i == 0 {
                if cd.name.name != "id" || cd.ty.name != "id" || !cd.primary_key {
                    c.err(
                        "E0209",
                        cd.name.span,
                        format!(
                            "the first column of table `{}` must be `id id primary key`",
                            t.name.name
                        ),
                        "write `id id primary key` as the first column; its value is assigned by Lingot",
                    );
                }
                cols.push(ColumnDef {
                    name: "id".into(),
                    ty: ColType::Id,
                    not_null: true,
                    default: DefaultKind::None,
                    references: None,
                    max_bytes: None,
                });
                continue;
            }
            if cd.primary_key {
                c.err(
                    "E0209",
                    cd.name.span,
                    "only the first column `id` is a primary key",
                    "remove `primary key`; use `unique (...)` for other keys",
                );
            }
            if cols.iter().any(|x| x.name == cd.name.name) {
                c.err(
                    "E0207",
                    cd.name.span,
                    format!("column `{}` is declared twice", cd.name.name),
                    "keep one declaration per column",
                );
                continue;
            }
            let Some(ty) = c.resolve_type(&cd.ty) else {
                cols.push(ColumnDef {
                    name: cd.name.name.clone(),
                    ty: ColType::Text,
                    not_null: cd.not_null,
                    default: DefaultKind::None,
                    references: None,
                    max_bytes: None,
                });
                continue;
            };
            let default = match &cd.default {
                None => DefaultKind::None,
                Some(e) if ty == ColType::File => {
                    c.err(
                        "E0219",
                        e.span,
                        format!("column `{}` is a `file` and cannot have a default", cd.name.name),
                        "remove `default ...`: a file only comes from an action parameter; leave the column nullable when a row may have no file",
                    );
                    DefaultKind::None
                }
                Some(e) => column_default(c, e, ty, cd.not_null),
            };
            let references = match &cd.references {
                None => None,
                Some(r) => match c.schema.table(&r.table.name) {
                    None => {
                        let mut names: Vec<&str> = c.schema.tables.iter().map(|t| t.name.as_str()).collect();
                        names.sort();
                        let list = names.join(", ");
                        c.err(
                            "E0201",
                            r.table.span,
                            format!("unknown table `{}`", r.table.name),
                            format!("declared tables: {list}"),
                        );
                        None
                    }
                    Some(rt) => {
                        if r.column.name != "id" {
                            c.err(
                                "E0209",
                                r.column.span,
                                "a foreign key references the `id` column",
                                format!("write `references {}(id)`", r.table.name),
                            );
                        }
                        if ty == ColType::Json {
                            // Rapport n° 29, B6 : la liste de E0223 nomme la
                            // clé étrangère.
                            c.err(
                                "E0223",
                                cd.ty.span,
                                format!("column `{}` is a `json` and cannot be a foreign key", cd.name.name),
                                format!(
                                    "keep the reference in its own column of type `id`: `{}_id id references {}(id)`, and the document in a `json` column beside it; {}",
                                    cd.name.name,
                                    r.table.name,
                                    compile::JSON_FIX
                                ),
                            );
                        } else if ty != ColType::Id {
                            c.err(
                                "E0205",
                                cd.ty.span,
                                "a column with `references` must have type `id`",
                                format!("write `{} id ... references {}(id)`", cd.name.name, r.table.name),
                            );
                        }
                        if r.set_null && cd.not_null {
                            c.err(
                                "E0222",
                                cd.name.span,
                                format!(
                                    "column `{}` is `not null` and `on delete set null`: deleting the `{}` row it references would leave it without a value",
                                    cd.name.name, r.table.name
                                ),
                                format!(
                                    "remove `not null` so the column can become null (`{0} id references {1}(id) on delete set null`), or keep `not null` with `on delete cascade` (the row is deleted too) or `on delete restrict` (the deletion is refused)",
                                    cd.name.name, r.table.name
                                ),
                            );
                        }
                        let on_delete = match (r.cascade, r.set_null) {
                            (true, _) => OnDelete::Cascade,
                            (false, true) => OnDelete::SetNull,
                            (false, false) => OnDelete::Restrict,
                        };
                        Some((rt, on_delete))
                    }
                },
            };
            cols.push(ColumnDef {
                name: cd.name.name.clone(),
                ty,
                not_null: cd.not_null,
                default,
                references,
                max_bytes: text_limit(c, cd, ty),
            });
        }
        if cols.is_empty() {
            cols.push(ColumnDef {
                name: "id".into(),
                ty: ColType::Id,
                not_null: true,
                default: DefaultKind::None,
                references: None,
                max_bytes: None,
            });
        }
        let types: Vec<ColType> = cols.iter().map(|x| x.ty).collect();
        c.schema.tables[ti].layout = RowLayout::new(&types);
        c.schema.tables[ti].cols = cols;
        for u in &t.uniques {
            let mut idx = Vec::new();
            let mut ok = true;
            for col in &u.columns {
                match c.schema.tables[ti].col(&col.name) {
                    Some(ci) if idx.contains(&ci) => {
                        c.err(
                            "E0207",
                            col.span,
                            format!("column `{}` is listed twice in `unique`", col.name),
                            "list each column once",
                        );
                        ok = false;
                    }
                    Some(ci) if c.schema.tables[ti].cols[ci].ty == ColType::File => {
                        c.err(
                            "E0219",
                            col.span,
                            format!("column `{}` is a `file` and cannot be part of `unique`", col.name),
                            "remove it from `unique (...)`: a file is neither compared nor indexed; make its row unique by another column (an owner, a name stored as `text`)",
                        );
                        ok = false;
                    }
                    Some(ci) if c.schema.tables[ti].cols[ci].ty == ColType::Json => {
                        c.err(
                            "E0223",
                            col.span,
                            format!("column `{}` is a `json` and cannot be part of `unique`", col.name),
                            format!("remove it from `unique (...)`: a `json` value is neither compared nor indexed; keep the value that must be unique in its own column (`text`, `int`...), filled from the document with `json_text(:data, '/ref')` in the action; {}", compile::JSON_FIX),
                        );
                        ok = false;
                    }
                    Some(ci) => idx.push(ci),
                    None => {
                        let cols = c.schema.tables[ti]
                            .cols
                            .iter()
                            .map(|c| c.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        c.err(
                            "E0202",
                            col.span,
                            format!("table `{}` has no column `{}`", t.name.name, col.name),
                            format!("columns of `{}`: {cols}", t.name.name),
                        );
                        ok = false;
                    }
                }
            }
            if ok {
                if c.schema.tables[ti]
                    .indexes
                    .iter()
                    .any(|ix| ix.unique && ix.cols.iter().map(|k| k.col).collect::<Vec<_>>() == idx)
                {
                    c.err(
                        "E0207",
                        u.span,
                        "this `unique` constraint is declared twice",
                        "keep one",
                    );
                } else {
                    add_unique(&mut c.schema, ti, &idx);
                }
            }
        }
        // Chaque clé étrangère a son index, pour la cascade.
        let fk_cols: Vec<usize> = c.schema.tables[ti]
            .cols
            .iter()
            .enumerate()
            .filter(|(_, x)| x.references.is_some())
            .map(|(i, _)| i)
            .collect();
        for col in fk_cols {
            c.reqs.insert(IndexReq {
                table: ti,
                eq: vec![col],
                tail: Vec::new(),
                avoid: Vec::new(),
            });
        }
    }
    build_histories(c, &histories);
}

/// `with history` : la table `history(<t>)` de chaque table qui le déclare,
/// après toutes les tables de la source (`history.rs`).
fn build_histories(c: &mut Compiler, histories: &[(usize, &ast::TableDecl)]) {
    for (ti, t) in histories {
        let span = t.history.unwrap_or(t.name.span);
        let clash = history::clashes(&c.schema, *ti);
        if !clash.is_empty() {
            let list = clash.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            c.err(
                "E0224",
                span,
                format!(
                    "table `{}` keeps a history, whose own columns are `row_id`, `at`, `author`, `action` and `kind`: its column {list} takes one of these names",
                    t.name.name
                ),
                format!(
                    "rename {list} in `table {}` (for example `{}_`), or remove `with history`",
                    t.name.name, clash[0]
                ),
            );
            continue;
        }
        let cols = lingot_store::schema::history_columns(&c.schema.tables[*ti]);
        push_table(&mut c.schema, &lingot_store::schema::history_name(&t.name.name), cols);
        let hi = c.schema.tables.len() - 1;
        c.schema.tables[*ti].history = Some(hi);
        if let Some(k) = &t.keep {
            match history::keep_days(&t.name.name, k) {
                Ok(days) => c.schema.tables[hi].keep_days = Some(days),
                Err((at, msg, fix)) => c.err("E0224", at, msg, fix),
            }
        }
    }
}

fn push_table(schema: &mut Schema, name: &str, cols: Vec<ColumnDef>) {
    let tree = schema.trees.len();
    schema.trees.push(format!("t/{name}"));
    let types: Vec<ColType> = cols.iter().map(|c| c.ty).collect();
    schema.tables.push(TableDef {
        name: name.to_string(),
        tree,
        layout: RowLayout::new(&types),
        cols,
        indexes: Vec::new(),
        children: Vec::new(),
        history: None,
        searches: Vec::new(),
        counts: Vec::new(),
        keep_days: None,
    });
}

fn add_unique(schema: &mut Schema, ti: usize, cols: &[usize]) {
    let t = &schema.tables[ti];
    let name = cols
        .iter()
        .map(|&c| t.cols[c].name.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let key: Vec<KeyCol> = cols
        .iter()
        .map(|&c| KeyCol {
            col: c,
            ty: t.cols[c].ty,
            nullable: !t.cols[c].not_null,
            desc: false,
            nulls_first: false,
        })
        .collect();
    let tree = schema.trees.len();
    schema.trees.push(format!("u/{}/{}", t.name, name));
    schema.tables[ti].indexes.push(IndexDef {
        name,
        tree,
        cols: key,
        unique: true,
    });
}

fn column_default(c: &mut Compiler, e: &ast::Expr, ty: ColType, not_null: bool) -> DefaultKind {
    let fix = "a default is a literal, `now()` (timestamp), `today()` (date) or `session.user_id` (id)";
    match &e.kind {
        ExprKind::Call { name, args, .. } if name == "now" && args.is_empty() => {
            if ty != ColType::Timestamp {
                c.err(
                    "E0215",
                    e.span,
                    "`now()` is a default for `timestamp` columns only",
                    fix,
                );
            }
            DefaultKind::Now
        }
        ExprKind::Call { name, args, .. } if name == "today" && args.is_empty() => {
            if ty != ColType::Date {
                c.err("E0215", e.span, "`today()` is a default for `date` columns only", fix);
            }
            DefaultKind::Today
        }
        ExprKind::SessionUserId => {
            if ty != ColType::Id {
                c.err(
                    "E0215",
                    e.span,
                    "`session.user_id` is a default for `id` columns only",
                    fix,
                );
            }
            DefaultKind::SessionUser
        }
        ExprKind::SessionVisitor => {
            if ty != ColType::Text {
                c.err(
                    "E0215",
                    e.span,
                    "`session.visitor` is a default for `text` columns only",
                    fix,
                );
            }
            DefaultKind::SessionVisitor
        }
        ExprKind::Null => {
            if not_null {
                c.err(
                    "E0215",
                    e.span,
                    "`default null` on a `not null` column",
                    "remove the default or `not null`",
                );
            }
            DefaultKind::Const(Value::Null)
        }
        ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_) => match c.literal(e, Some(ty)) {
            Some(t) if t.ty == Some(ty) => match t.e {
                CExpr::Const(v) => DefaultKind::Const(v),
                _ => DefaultKind::None,
            },
            Some(t) => {
                let (w, g) = (
                    compile::type_name(&c.schema, ty),
                    t.ty.map(|x| compile::type_name(&c.schema, x)).unwrap_or_default(),
                );
                c.err(
                    "E0215",
                    e.span,
                    format!("default of type `{g}` for a column of type `{w}`"),
                    format!("give a `{w}` literal"),
                );
                DefaultKind::None
            }
            None => DefaultKind::None,
        },
        _ => {
            c.err("E0215", e.span, "this expression cannot be a column default", fix);
            DefaultKind::None
        }
    }
}

/// Relie chaque table à celles qui la référencent.
fn link_children(schema: &mut Schema) {
    let mut links: Vec<(usize, ChildRef)> = Vec::new();
    for (ti, t) in schema.tables.iter().enumerate() {
        for (ci, col) in t.cols.iter().enumerate() {
            if let Some((parent, on_delete)) = col.references
                && let Some(index) = find_index(
                    schema,
                    &IndexReq {
                        table: ti,
                        eq: vec![ci],
                        tail: Vec::new(),
                        avoid: Vec::new(),
                    },
                )
            {
                links.push((
                    parent,
                    ChildRef {
                        table: ti,
                        col: ci,
                        index,
                        on_delete,
                    },
                ));
            }
        }
    }
    for t in &mut schema.tables {
        t.children.clear();
    }
    for (parent, child) in links {
        schema.tables[parent].children.push(child);
    }
}

/// Vérifie l'unicité des noms et enregistre les prédicats.
fn declare_names<'a>(c: &mut Compiler<'a>, d: &Decls<'a>) {
    for p in &d.predicates {
        let kind = if p.value { "function" } else { "predicate" };
        reserved_prefix(c, &p.name, kind);
        // `decimal(2)` est un type : un appel `decimal(...)` se lirait comme lui.
        if p.name.name == "decimal" {
            c.err(
                "E0207",
                p.name.span,
                "`decimal` is reserved: `decimal(s)` is the type of fixed-point numbers",
                format!("choose another {kind} name, for example `to_amount`"),
            );
            continue;
        }
        if BUILTIN_FUNCS.contains(&p.name.name.as_str()) || c.predicates.contains_key(&p.name.name) {
            c.err(
                "E0207",
                p.name.span,
                format!("`{}` is already a function or a predicate", p.name.name),
                format!("choose another {kind} name"),
            );
            continue;
        }
        let mut seen: Vec<&str> = Vec::new();
        for prm in &p.params {
            if seen.contains(&prm.name.name.as_str()) {
                c.err(
                    "E0207",
                    prm.name.span,
                    format!("parameter `{}` is declared twice", prm.name.name),
                    "keep one",
                );
            }
            seen.push(&prm.name.name);
            // Rapport n° 84, m7 : `= absent` non plus.
            if prm.default.is_some() || prm.absent.is_some() {
                c.err(
                    "E0215",
                    prm.name.span,
                    format!("a {kind} parameter has no default"),
                    "remove the default (`= absent` only exists on an action parameter)",
                );
            }
        }
        no_file_params(c, &p.params, kind);
        no_else_params(c, &p.params, kind);
        c.predicates.insert(p.name.name.clone(), p);
    }
    // Chaque prédicat est vérifié seul, même s'il n'est jamais appelé. Les
    // index qu'il demanderait ne sont pas retenus : seuls les appels comptent.
    let saved = c.reqs.clone();
    for p in &d.predicates {
        if !c.predicates.get(&p.name.name).is_some_and(|x| std::ptr::eq(*x, *p)) {
            continue;
        }
        let mut map = HashMap::new();
        let mut ok = true;
        for prm in &p.params {
            match c.resolve_type(&prm.ty) {
                Some(ty) => {
                    map.insert(
                        prm.name.name.clone(),
                        compile::Typed {
                            e: CExpr::Param(0),
                            ty: Some(ty),
                            nullable: false,
                        },
                    );
                }
                None => ok = false,
            }
        }
        if ok {
            let mut unit = Unit {
                authenticated: true,
                pred_stack: vec![p.name.name.clone()],
                ..Default::default()
            };
            let mut scopes = Vec::new();
            if let Some(t) = c.expr(
                &mut unit,
                &mut scopes,
                &PEnv::Pred(&map),
                &p.body,
                (!p.value).then_some(ColType::Bool),
                &mut None,
            ) && !p.value
                && t.ty != Some(ColType::Bool)
            {
                c.err(
                    "E0205",
                    p.body.span,
                    format!("predicate `{}` must be a boolean expression", p.name.name),
                    "write a condition, for example `exists (select 1 from ...)`",
                );
            }
        }
    }
    c.reqs = saved;
    let mut seen: HashMap<&str, &str> = HashMap::new();
    let names = d
        .views
        .iter()
        .map(|v| (&v.name, "view"))
        .chain(d.actions.iter().map(|a| (&a.name, "action")));
    for (id, kind) in names {
        reserved_prefix(c, id, kind);
        if CLOCK_ACTIONS.contains(&id.name.as_str()) {
            c.err(
                "E0207",
                id.span,
                format!("`{}` is the name of a built-in action", id.name),
                "choose another name; the built-in `clock_set` and `clock_read` exist when lingot.toml has an `[operator]` section",
            );
        } else if let Some(prev) = seen.get(id.name.as_str()) {
            c.err(
                "E0207",
                id.span,
                format!("`{}` is already declared as a {prev}", id.name),
                "views and actions share one namespace; choose another name",
            );
        } else {
            seen.insert(&id.name, kind);
        }
    }
}

/// Un `file` n'est le paramètre que d'une action : il arrive par un
/// formulaire, jamais par une URL. Rend faux si un paramètre de `list` en est
/// un.
pub(crate) fn no_file_params(c: &mut Compiler, list: &[ast::Param], what: &str) -> bool {
    let mut ok = true;
    for p in list.iter().filter(|p| p.ty.name == "file") {
        c.err(
            "E0219",
            p.ty.span,
            format!("parameter `{}` of a {what} cannot be a `file`", p.name.name),
            format!(
                "only an action takes a `file` parameter, sent by `<input type=\"file\" name=\"{}\">` in a `lingot-action` form; pass the `id` of the row that holds the file instead",
                p.name.name
            ),
        );
        ok = false;
    }
    ok
}

/// `else 'code'` n'a de sens que sur un paramètre de page : ailleurs, une
/// valeur mal formée est toujours refusée. Rend `false` s'il y en avait un.
pub(crate) fn no_else_params(c: &mut Compiler, list: &[ast::Param], what: &str) -> bool {
    let mut ok = true;
    for p in list {
        if let Some((_, span)) = &p.else_code {
            c.err(
                "E0510",
                *span,
                format!("parameter `{}` of a {what} cannot have `else '<code>'`", p.name.name),
                format!(
                    "remove `else '...'`: only a page parameter read from the query string takes it (`page \"/list\" ({} {} = null else 'bad_{}') ...`); a {what} always refuses a malformed value",
                    p.name.name, p.ty.name, p.name.name
                ),
            );
            ok = false;
        }
    }
    ok
}

pub(crate) fn params(c: &mut Compiler, list: &[ast::Param], reserved: &[&str]) -> Option<Vec<ParamDef>> {
    let mut out: Vec<ParamDef> = Vec::new();
    let mut ok = true;
    for p in list {
        if out.iter().any(|x| x.name == p.name.name) {
            c.err(
                "E0207",
                p.name.span,
                format!("parameter `{}` is declared twice", p.name.name),
                "keep one",
            );
            ok = false;
            continue;
        }
        // `_csrf`, `_back`, `_then`, `_form` : les champs que le serveur ajoute à un
        // formulaire. Un paramètre de ce nom recevrait le jeton CSRF.
        if p.name.name.starts_with('_') {
            c.err(
                "E0207",
                p.name.span,
                format!("parameter name `{}` is reserved", p.name.name),
                "rename it without the leading `_`: names starting with `_` belong to the form fields the server adds (`_csrf`, `_back`, `_then`, `_form`)",
            );
            ok = false;
            continue;
        }
        if reserved.contains(&p.name.name.as_str()) {
            c.err(
                "E0207",
                p.name.span,
                format!("parameter name `{}` is reserved here", p.name.name),
                if p.name.name == "limit" {
                    "a `page n max m` view receives `limit` implicitly; do not declare it"
                } else if p.name.name == "page" {
                    "a `page n numbered k` view receives `page` (the page number, 1 to k) implicitly; do not declare it"
                } else if p.name.name == "sort" {
                    "a view with `sort (...)` receives `sort` implicitly; do not declare it"
                } else {
                    "a paged view receives `cursor` implicitly; do not declare it"
                },
            );
            ok = false;
            continue;
        }
        let Some(ty) = c.resolve_type(&p.ty) else {
            ok = false;
            continue;
        };
        if let Some(at) = p.absent {
            if !c.allow_absent {
                c.err(
                    "E0215",
                    at,
                    format!("parameter `{}` is declared `= absent` outside an action", p.name.name),
                    "`= absent` declares an action parameter the caller may leave out (a partial update); a view or a page reads `= null` instead",
                );
                ok = false;
                continue;
            }
            out.push(ParamDef {
                name: p.name.name.clone(),
                ty,
                required: false,
                nullable: true,
                default: Value::Null,
            });
            continue;
        }
        let (required, nullable, default) = match &p.default {
            None => (true, false, Value::Null),
            Some(e) => {
                if !matches!(
                    e.kind,
                    ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_)
                ) {
                    c.err(
                        "E0215",
                        e.span,
                        "a parameter default must be a literal",
                        "write a literal or `null`",
                    );
                    ok = false;
                    continue;
                }
                match c.literal(e, Some(ty)) {
                    Some(t) if t.ty == Some(ty) => match t.e {
                        CExpr::Const(v) => (false, v.is_null(), v),
                        _ => (false, true, Value::Null),
                    },
                    Some(t) => {
                        let (w, g) = (
                            compile::type_name(&c.schema, ty),
                            t.ty.map(|x| compile::type_name(&c.schema, x)).unwrap_or_default(),
                        );
                        c.err(
                            "E0215",
                            e.span,
                            format!("default of type `{g}` for a parameter of type `{w}`"),
                            format!("give a `{w}` literal or `null`"),
                        );
                        ok = false;
                        continue;
                    }
                    None => {
                        ok = false;
                        continue;
                    }
                }
            }
        };
        out.push(ParamDef {
            name: p.name.name.clone(),
            ty,
            required,
            nullable,
            default,
        });
    }
    ok.then_some(out)
}

/// Note de `lingot check` (15 décembre 2026) : une vue filtre par `contains`
/// une table qu'aucune égalité ne borne, sous une forme que l'index de
/// trigrammes ne sert pas. Elle donne la condition à écrire.
fn unindexed_contains_note(c: &Compiler, decl: &ast::ViewDecl, v: &View, table: usize, why: &str) -> String {
    let t = &c.schema.tables[table];
    let from = &decl.select.from;
    let alias = std::iter::once(from)
        .chain(decl.select.joins.iter().map(|j| &j.table))
        .find(|r| r.table.name == t.name)
        .map_or(from.alias.name.as_str(), |r| r.alias.name.as_str());
    let col = t
        .cols
        .iter()
        .find(|k| k.ty == ColType::Text)
        .map_or("name", |k| k.name.as_str());
    let text = v
        .params
        .iter()
        .find(|p| p.ty == ColType::Text)
        .map_or("'text'".to_string(), |p| format!(":{}", p.name));
    let span = decl.name.span;
    let file = c.files.get(span.file as usize).cloned().unwrap_or_default();
    format!(
        "{file}:{}:{}: view `{name}` filters `{tn}` with `contains(...)` and no equality bounds the rows it reads: a text that few rows contain, or none, makes each call read the whole table ({why}). Lingot keeps a trigram index and reads only the rows that can match when the condition stands at the top level of `where` (under `and` only) as `contains(lower({alias}.{col}), lower({text}))`, alone or in an `or` of such conditions on columns of `{tn}` and of tables joined to it by a key; `lingot explain {name}` then shows `Preselect`. Words rather than substrings are the work of `matches(...)`, which has its own index and rules",
        span.line,
        span.col,
        name = v.name,
        tn = t.name,
    )
}

fn compile_units<'a>(c: &mut Compiler<'a>, d: &Decls<'a>) -> (Vec<Option<View>>, Vec<Option<Action>>) {
    // Règles d'accès : exactement une par vue et par action.
    let mut policies: HashMap<&str, &ast::PolicyDecl> = HashMap::new();
    let builtins = [
        "auth_signup",
        "auth_login",
        "auth_logout",
        "auth_create_token",
        "auth_revoke_tokens",
    ];
    for p in &d.policies {
        let name = p.target.name.as_str();
        let clock = CLOCK_ACTIONS.contains(&name);
        if builtins.contains(&name) || clock {
            if !c.frozen {
                c.err(
                    "E0303",
                    p.target.span,
                    format!("built-in action `{name}` already has its policy"),
                    if clock {
                        "remove this policy: `clock_set` and `clock_read` are always `operator`"
                    } else {
                        "remove this policy"
                    },
                );
            }
            continue;
        }
        if !d.views.iter().any(|v| v.name.name == name) && !d.actions.iter().any(|a| a.name.name == name) {
            // Une déclaration fautive n'est pas connue : ne pas en rajouter.
            let syntax_errors = c.errs.iter().any(|e| e.code.starts_with("E01"));
            if !c.frozen && !syntax_errors {
                let mut names: Vec<&str> = d
                    .views
                    .iter()
                    .map(|v| v.name.name.as_str())
                    .chain(d.actions.iter().map(|a| a.name.name.as_str()))
                    .collect();
                names.sort();
                c.err(
                    "E0303",
                    p.target.span,
                    format!("policy for `{name}`, which is neither a view nor an action"),
                    if names.is_empty() {
                        "declare the view or the action first, then its policy".to_string()
                    } else {
                        format!("declared views and actions: {}", names.join(", "))
                    },
                );
            }
            continue;
        }
        if policies.contains_key(name) {
            if !c.frozen {
                c.err(
                    "E0302",
                    p.target.span,
                    format!("`{name}` has two policies"),
                    "keep exactly one `policy` per view or action",
                );
            }
            continue;
        }
        policies.insert(name, p);
    }

    let mut views = Vec::new();
    for v in &d.views {
        views.push(compile_view(c, v, policies.get(v.name.name.as_str()).copied()));
    }
    let mut actions: Vec<Option<Action>> = builtin_actions(c.operator).into_iter().map(Some).collect();
    let mut pending: Vec<(usize, &ast::ActionDecl, Pending)> = Vec::new();
    for a in &d.actions {
        match compile_action(c, a, policies.get(a.name.name.as_str()).copied()) {
            Some((act, p)) => {
                pending.push((actions.len(), a, p));
                actions.push(Some(act));
            }
            None => actions.push(None),
        }
    }
    // Les colonnes de confiance se calculent sur toute l'application, avant
    // le contrôle des écritures de chaque action (`authority.rs`).
    let site_of: Vec<usize> = pending
        .iter()
        .filter(|(i, _, _)| actions[*i].is_some())
        .map(|(i, _, _)| *i)
        .collect();
    let sites: Vec<authority::Site> = pending
        .iter()
        .filter_map(|(i, a, _)| {
            actions[*i].as_ref().map(|act| authority::Site {
                action: act,
                spans: write_spans(a),
                launches: launches(d, &a.name.name),
            })
        })
        .collect();
    let globals = {
        let policies: Vec<&Policy> = views
            .iter()
            .flatten()
            .map(|v| &v.policy)
            .chain(sites.iter().map(|s| &s.action.policy))
            .collect();
        let reads: Vec<(&Policy, &Query)> = views.iter().flatten().map(|v| (&v.policy, &v.query)).collect();
        roles::globals(&c.schema, &policies, &sites, &reads)
    };
    // Les rôles globaux prouvés (`roles::Globals`) précèdent les colonnes de
    // confiance, qui en dépendent.
    let trust = authority::compute(&c.schema, &sites, c.files, globals);
    // Jeton = capacité (`tokens.rs`) : les colonnes par lesquelles une
    // écriture désigne sa ligne, jugées une fois, colonnes de confiance
    // connues (l'émission d'un jeton est une écriture couverte).
    let tokens = {
        let vs: Vec<&View> = views.iter().flatten().collect();
        tokens::compute(&c.schema, &vs, &sites, &trust, c.frozen)
    };
    // Une vue d'historique : sa règle contrôle la ligne qu'elle lit
    // (`history.rs`).
    for (k, v) in views.iter_mut().enumerate() {
        if let Some((msg, fix)) = v.as_ref().and_then(|v| history::rule(&c.schema, v, &trust)) {
            c.err("E0224", d.views[k].name.span, msg, fix);
            *v = None;
        }
    }
    // Colonnes de rôle (`roles.rs`) : une règle qui éprouve le rôle de
    // l'utilisateur ne vaut que si chacun ne peut pas s'écrire le rôle qu'il
    // veut.
    let role_units: Vec<roles::Unit> = {
        let mut units = Vec::new();
        for v in views.iter().flatten() {
            units.push(roles::Unit {
                policy: &v.policy,
                rule: &v.policy_text,
                names: v.params.iter().map(|p| p.name.as_str()).collect(),
                by: format!("view `{}`", v.name),
            });
        }
        for (i, _, p) in &pending {
            let Some(act) = &actions[*i] else { continue };
            units.push(roles::Unit {
                policy: &act.policy,
                rule: &p.rule_text,
                names: act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect(),
                by: format!("action `{}`", act.name),
            });
        }
        units
    };
    let roles = roles::compute(&c.schema, &role_units, &sites, c.files, &trust);
    let refused: Vec<(String, String)> = role_units
        .iter()
        .map(|u| roles.refusal(&c.schema, u).unwrap_or_default())
        .collect();
    // Droits dérivés (`derived.rs`) : une règle ne s'appuie pas sur une
    // table remplie grâce à l'autorité d'une autre, sauf si chacune de ses
    // lignes suit, par cascade, la ligne dont elle vient.
    let derived = derived::compute(&c.schema, &role_units, &sites, c.files, &trust);
    let drefused: Vec<(String, String)> = role_units
        .iter()
        .enumerate()
        .map(|(k, u)| derived.refusal(&c.schema, k, u).unwrap_or_default())
        .collect();
    let derived_cols = derived.columns(&c.schema);
    let role_cols = roles.columns();
    let role_unscoped: Vec<(usize, Vec<usize>)> = site_of
        .iter()
        .enumerate()
        .map(|(k, i)| (*i, roles.unscoped_used(k)))
        .collect();
    drop(role_units);
    drop(sites);
    // Les colonnes qui rangent les lignes de leur table derrière une règle
    // (rapport n° 37) : un `insert` n'y dépose qu'une valeur contrôlée.
    let guards = {
        let mut reads: Vec<authority::Read> = Vec::new();
        for v in views.iter().flatten() {
            let names: Vec<&str> = v.params.iter().map(|p| p.name.as_str()).collect();
            reads.push(authority::Read {
                query: &v.query,
                policy: &v.policy,
                policy_text: &v.policy_text,
                names: names.clone(),
                by: format!("view `{}`", v.name),
            });
            if let Policy::Expr(e) = &v.policy {
                for q in authority::policy_reads(e) {
                    reads.push(authority::Read {
                        query: q,
                        policy: &v.policy,
                        policy_text: &v.policy_text,
                        names: names.clone(),
                        by: format!("the policy of view `{}`", v.name),
                    });
                }
            }
        }
        for (i, _, p) in &pending {
            let Some(act) = &actions[*i] else { continue };
            let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
            if let Policy::Expr(e) = &act.policy {
                for q in authority::policy_reads(e) {
                    reads.push(authority::Read {
                        query: q,
                        policy: &act.policy,
                        policy_text: &p.rule_text,
                        names: names.clone(),
                        by: format!("the policy of action `{}`", act.name),
                    });
                }
            }
            for st in &act.stmts {
                if let CStmt::LetSelect { query, .. } | CStmt::InsertSelect { query, .. } = st {
                    reads.push(authority::Read {
                        query,
                        policy: &act.policy,
                        policy_text: &p.rule_text,
                        names: names.clone(),
                        by: format!("action `{}`", act.name),
                    });
                }
            }
        }
        authority::guards(&c.schema, &reads, &trust)
    };
    for (i, a, p) in &pending {
        let used: &[usize] = role_unscoped.iter().find(|r| r.0 == *i).map_or(&[], |r| r.1.as_slice());
        let ok = match &actions[*i] {
            Some(act) => {
                let k = site_of.iter().position(|s| s == i);
                let climbs = k.map_or_else(Vec::new, |k| roles.climbs(k));
                let visitor_ok = check_visitor_columns(c, a, act);
                check_writes(c, a, act, p, &trust, &tokens, &guards, used, &climbs) && visitor_ok
            }
            None => true,
        };
        if !ok {
            actions[*i] = None;
        }
    }
    // Les règles qui éprouvent une colonne de rôle hors de confiance, dans
    // l'ordre des unités : vues, puis actions.
    let mut refused = refused.into_iter().zip(drefused);
    let view_at: Vec<(usize, Span)> = d
        .views
        .iter()
        .zip(&views)
        .enumerate()
        .filter(|(_, (_, v))| v.is_some())
        .map(|(k, (a, _))| (k, a.name.span))
        .collect();
    // Banc n° 3 : une erreur par cause. Les unités refusées pour la même
    // écriture de rôle (même correction) sont listées dans la première.
    // Positions des actions refusées ici (rapport n° 66).
    let mut told: Vec<Span> = Vec::new();
    let mut causes: Vec<(Span, String, String, Vec<String>)> = Vec::new();
    let mut cause = |span: Span, msg: String, fix: String, unit: String| match causes.iter_mut().find(|x| x.2 == fix) {
        Some(x) => x.3.push(unit),
        None => causes.push((span, msg, fix, Vec::new())),
    };
    for (k, span) in view_at {
        let Some((r, dr)) = refused.next() else { continue };
        for (msg, fix) in [r, dr].into_iter().filter(|r| !r.0.is_empty()) {
            cause(span, msg, fix, format!("view `{}`", d.views[k].name.name));
            views[k] = None;
        }
    }
    for i in site_of {
        let Some((_, a, _)) = pending.iter().find(|p| p.0 == i) else {
            continue;
        };
        let Some((r, dr)) = refused.next() else { continue };
        for (msg, fix) in [r, dr].into_iter().filter(|r| !r.0.is_empty()) {
            cause(a.name.span, msg, fix, format!("action `{}`", a.name.name));
            told.push(a.name.span);
            actions[i] = None;
        }
    }
    let said: Vec<String> = causes.iter().map(|x| x.2.clone()).collect();
    for (span, msg, fix, name) in std::mem::take(&mut c.role_dups) {
        if !said.iter().any(|f| f.contains(&format!("in action `{name}`"))) {
            c.err("E0305", span, msg, fix);
        }
    }
    for (span, msg, fix, others) in causes {
        let msg = if others.is_empty() {
            msg
        } else {
            format!(
                "{msg}. One cause, one correction: it also refuses the policy of {}",
                others.join(", of ")
            )
        };
        c.err("E0305", span, msg, fix);
    }
    // Les écritures qu'un rôle global non prouvé aurait couvertes : une
    // erreur par rôle et par raison, avec la liste des places.
    // Rapport n° 66 : une action dont la règle vient d'être refusée pour ce
    // même rôle (« rôle testé », ci-dessus) a déjà son erreur et sa
    // correction : la même cause ne se dit pas deux fois. Et une entrée par
    // action, non par écriture, rangée par fichier.
    let mut misses = std::mem::take(&mut c.role_misses);
    misses.retain(|m| !told.contains(&m.span));
    while !misses.is_empty() {
        let first = misses.remove(0);
        let mut places = vec![(first.span, first.action.clone())];
        misses.retain(|m| {
            let same = m.role == first.role && m.why == first.why;
            if same && !places.iter().any(|p| p.0 == m.span) {
                places.push((m.span, m.action.clone()));
            }
            !same
        });
        let mut by_file: Vec<(u32, Vec<String>)> = Vec::new();
        for (span, name) in &places {
            let entry = format!("`{name}` ({})", span.line);
            match by_file.iter_mut().find(|f| f.0 == span.file) {
                Some(f) => f.1.push(entry),
                None => by_file.push((span.file, vec![entry])),
            }
        }
        let listed: Vec<String> = by_file
            .iter()
            .map(|(file, names)| {
                format!(
                    "{}: {}",
                    c.files.get(*file as usize).map_or("?", |f| f.as_str()),
                    names.join(", ")
                )
            })
            .collect();
        c.err(
            "E0305",
            first.span,
            format!(
                "the writes of {} action(s) are not covered: their policy counts on the global role `{}`, which is not proven: {}. Not covered: {}",
                places.len(),
                first.role,
                first.why,
                listed.join("; ")
            ),
            format!(
                "{}: the role is then proven and covers each write as written; or add `unscoped (<table written>)` to the policy of an action whose author answers for it. Detail: `lingot://erreurs/E0305`, recipe `lingot://recettes/roles`",
                first.fix
            ),
        );
    }
    // Rôles globaux prouvés : qui les exige pour écrire (`lingot access`).
    for act in actions.iter().flatten() {
        let writes = act.stmts.iter().any(|st| {
            matches!(
                st,
                CStmt::Update { .. } | CStmt::Delete { .. } | CStmt::InsertValues { .. } | CStmt::InsertSelect { .. }
            )
        });
        if !writes {
            continue;
        }
        for role in writes::global_roles(&c.schema, &act.policy, &trust) {
            match c.global_roles.iter_mut().find(|g| g.0 == role) {
                Some(g) if g.1.contains(&act.name) => {}
                Some(g) => g.1.push(act.name.clone()),
                None => c.global_roles.push((role, vec![act.name.clone()])),
            }
        }
    }
    c.authority = trust.columns(&c.schema);
    for r in role_cols {
        let tb = &c.schema.tables[r.table];
        c.authority.push(AuthorityCol {
            table: tb.name.clone(),
            column: tb.cols[r.col].name.clone(),
            trusted: r.trusted,
            why: r.why,
            role: true,
            derived: false,
        });
    }
    c.authority.extend(derived_cols);
    (views, actions)
}

fn compile_policy(
    c: &mut Compiler,
    unit: &mut Unit,
    name: &ast::Ident,
    kind: &str,
    p: Option<&ast::PolicyDecl>,
) -> Option<(Policy, String)> {
    let Some(p) = p else {
        c.err(
            "E0301",
            name.span,
            format!("{kind} `{}` has no policy", name.name),
            format!(
                "add `policy {}: <rule>;` (use `public`, `authenticated`, `operator` or a predicate)",
                name.name
            ),
        );
        return None;
    };
    match &p.rule {
        PolicyRule::Public => {
            unit.authenticated = false;
            Some((Policy::Public, "public".to_string()))
        }
        PolicyRule::Authenticated => {
            unit.authenticated = true;
            Some((Policy::Authenticated, "authenticated".to_string()))
        }
        PolicyRule::Operator => {
            // Même sans la section : le corps se juge comme celui d'une unité
            // `operator`, pour ne pas ajouter une erreur de parcours.
            unit.authenticated = false;
            unit.operator = true;
            if !c.operator {
                c.err(
                    "E0306",
                    p.target.span,
                    format!(
                        "{kind} `{}` has the `operator` rule, but lingot.toml has no `[operator]` section",
                        name.name
                    ),
                    OPERATOR_SECTION_FIX,
                );
                return None;
            }
            unit.authenticated = false;
            unit.operator = true;
            Some((Policy::Operator, "operator".to_string()))
        }
        PolicyRule::Expr(e) => {
            unit.authenticated = true;
            let mut scopes = Vec::new();
            let t = c.expr(unit, &mut scopes, &PEnv::Unit, e, Some(ColType::Bool), &mut None)?;
            if t.ty != Some(ColType::Bool) {
                c.err(
                    "E0205",
                    e.span,
                    "a policy must be a boolean expression",
                    "write `public`, `authenticated`, a predicate call or a condition",
                );
                return None;
            }
            if !on_user(&t.e) {
                c.err(
                    "E0304",
                    e.span,
                    "this policy does not depend on `session.user_id`: it grants the same access to every user",
                    "test the user's right, for example `exists (select 1 from <table> x where x.<owner_column> = session.user_id and x.id = :<param>)`; write `authenticated` or `public` if no per-user check is intended",
                );
                return None;
            }
            // Issue #40 : la garde se compile comme la règle, dans son unité.
            let text = match (&p.not_found_unless, &e.kind) {
                (Some(g), ast::ExprKind::And(_, rest)) => {
                    let mut scopes = Vec::new();
                    let gt = c.expr(unit, &mut scopes, &PEnv::Unit, g, Some(ColType::Bool), &mut None)?;
                    unit.not_found_unless = Some(gt.e);
                    format!("{} else not_found and {}", report::fmt_expr(g), report::fmt_expr(rest))
                }
                _ if p.else_not_found => format!("{} else not_found", report::fmt_expr(e)),
                _ => report::fmt_expr(e),
            };
            Some((Policy::Expr(t.e), text))
        }
    }
}

/// `limit n [failures] per interval '...' [by account]` d'une règle (banc
/// n° 4, 14 décembre 2026). `Err` : la déclaration est fautive (E0307).
fn declared_limit(
    c: &mut Compiler,
    decl: Option<&ast::PolicyDecl>,
    kind: &str,
    name: &str,
) -> Result<Option<ir::Limit>, ()> {
    let Some(l) = decl.and_then(|d| d.limit.as_ref()) else {
        return Ok(None);
    };
    let rule = &decl.expect("a limit has its policy").rule;
    let written = |count: u64, text: &str| {
        format!(
            "limit {count}{} per interval '{text}'{}",
            if l.failures { " failures" } else { "" },
            if l.by_account { " by account" } else { "" }
        )
    };
    if *rule == PolicyRule::Operator {
        c.err(
            "E0307",
            l.span,
            format!("{kind} `{name}` has the `operator` rule and a `limit`: the operator is never limited"),
            format!("remove the limit: write `policy {name}: operator;`"),
        );
        return Err(());
    }
    if l.by_account && *rule == PolicyRule::Public {
        c.err(
            "E0307",
            l.span,
            format!(
                "{kind} `{name}` is `public` and its limit counts `by account`: an anonymous caller has no account"
            ),
            format!(
                "remove `by account` to count per client address: `policy {name}: public {};`",
                written(l.count, &l.text).replace(" by account", "")
            ),
        );
        return Err(());
    }
    if l.count == 0 || l.count > ir::LIMIT_MAX_COUNT {
        c.err(
            "E0307",
            l.span,
            format!(
                "a limit counts between 1 and {} calls per interval, not {}",
                ir::LIMIT_MAX_COUNT,
                l.count
            ),
            format!(
                "write a number in that range, for example `{}`; to close a view or an action to everyone, change its rule",
                written(l.count.clamp(1, ir::LIMIT_MAX_COUNT), &l.text)
            ),
        );
        return Err(());
    }
    if l.micros < 1_000_000 || l.micros > ir::LIMIT_MAX_MICROS {
        c.err(
            "E0307",
            l.span,
            format!(
                "the interval of a limit goes from 1 second to 1 day, not '{}': the server keeps one instant per counted call for that long",
                l.text
            ),
            format!("write for example `{}`", written(l.count, if l.micros < 1_000_000 { "1 second" } else { "1 day" })),
        );
        return Err(());
    }
    Ok(Some(ir::Limit {
        count: l.count as u32,
        failures: l.failures,
        micros: l.micros,
        by_account: l.by_account,
        interval: l.text.clone(),
    }))
}

/// Correction proposée quand `[operator]` manque.
pub(crate) const OPERATOR_SECTION_FIX: &str = "add to lingot.toml: `[operator]`, `token_env = \"OPERATOR_TOKEN\"`, `header = \"X-Operator-Token\"`; a request then reaches `operator` views and actions only with that header set to the value of that environment variable";

fn compile_view(c: &mut Compiler, v: &ast::ViewDecl, policy: Option<&ast::PolicyDecl>) -> Option<View> {
    let policy_decl = policy;
    let mut reserved: Vec<&str> = Vec::new();
    if v.page.is_some() {
        reserved.push("cursor");
    }
    if v.page.is_some() && v.page_max.is_some() {
        reserved.push("limit");
    }
    if !v.sort.is_empty() {
        reserved.push("sort");
    }
    if v.page.is_some() && v.numbered.is_some() {
        reserved.push("page");
    }
    let mut prm = params(c, &v.params, &reserved);
    // Issue #4 : `page n numbered k` reçoit `page int = 1`, dernier de ses
    // paramètres ; la requête le lit par son rang.
    let numbered_param = match (&mut prm, v.page.and(v.numbered)) {
        (Some(list), Some(_)) => {
            list.push(ParamDef {
                name: "page".into(),
                ty: ColType::Int,
                required: false,
                nullable: false,
                default: Value::Int(1),
            });
            Some(list.len() - 1)
        }
        _ => None,
    };
    let no_files = no_file_params(c, &v.params, "view") & no_else_params(c, &v.params, "view");
    let mut unit = Unit {
        params: prm.clone().unwrap_or_default(),
        ..Default::default()
    };
    let mut pol = compile_policy(c, &mut unit, &v.name, "view", policy);
    let limit = declared_limit(c, policy, "view", &v.name.name);
    if let Some(id) = policy.and_then(|p| p.unscoped.first()) {
        c.err(
            "E0305",
            id.span,
            format!("view `{}` has `unscoped (...)`, but a view writes nothing", v.name.name),
            "remove `unscoped (...)` from this policy: it only exempts the `update`, `delete`, `auth_set_password` and `auth_revoke_tokens` of an action from the write check",
        );
        pol = None;
    }
    // `unguarded (t)` (rapport n° 62, M4) : la vue dit lire `t` à dessein
    // sans le prédicat que les autres vues lui appliquent. Chaque table est
    // nommée une fois, et la vue la lit.
    let declared = policy.map_or(&[][..], |p| &p.unguarded);
    for (k, id) in declared.iter().enumerate() {
        if c.table_idx(id).is_none() {
            pol = None;
        } else if declared[..k].iter().any(|x| x.name == id.name) {
            c.err(
                "E0305",
                id.span,
                format!("`unguarded` names table `{}` twice", id.name),
                "remove it from `unguarded`: name each table once",
            );
            pol = None;
        } else if !columns::tables_read(&v.select).contains(&id.name.as_str()) {
            c.err(
                "E0305",
                id.span,
                format!("`unguarded` names `{}`, but view `{}` does not read it", id.name, v.name.name),
                format!(
                    "remove it from `unguarded`: the declaration is for a table the view reads (`from`, `join`, or a subquery) without the predicate other views apply to it; view `{}` reads: {}",
                    v.name.name,
                    {
                        let mut read = columns::tables_read(&v.select);
                        read.sort_unstable();
                        read.dedup();
                        read.join(", ")
                    }
                ),
            );
            pol = None;
        }
    }
    if !declared.is_empty()
        && let Some((_, text)) = &mut pol
    {
        let names: Vec<&str> = declared.iter().map(|t| t.name.as_str()).collect();
        *text = format!("{text} unguarded ({})", names.join(", "));
    }
    // Les conditions d'entrée se jugent hors de la requête : ni ses lignes,
    // ni son `scan (...)`.
    let checks = view_checks(c, &mut unit, v);
    let prm = prm?;
    let mut scopes = Vec::new();
    // Seule une vue `returns one` peut rendre un fichier, pour `download`.
    c.file_view = v.returns_one && v.page.is_none() && v.select.limit.is_none();
    let scan_ok = declared_scan(c, v, &unit);
    // Déclaration fautive : la requête se juge comme si elle était bonne,
    // pour ne pas ajouter une erreur de parcours.
    c.view_scan = scan_ok.unwrap_or(compile::ViewScan::Declared);
    c.paged_view = v.page.is_some();
    c.ext_view = true;
    c.history_from = true;
    c.search_view = true;
    c.open_view = !matches!(pol, Some((Policy::Authenticated | Policy::Expr(_), _)));
    let planned = c.select(&mut unit, &mut scopes, &PEnv::Unit, &v.select, SelMode::View, &[]);
    c.open_view = false;
    c.history_from = false;
    c.search_view = false;
    c.file_view = false;
    c.view_scan = compile::ViewScan::No;
    c.paged_view = false;
    c.ext_view = false;
    let (policy, policy_text) = pol?;
    let limit = limit.ok()?;
    let mut p = planned?;
    let checks = checks?;
    if let Some((msg, fix)) = history::shape(&c.schema, &v.name.name, &p.query, &p.cols, prm.len()) {
        c.err("E0224", v.name.span, msg, fix);
        return None;
    }
    if !no_files {
        return None;
    }
    let name = &v.name.name;
    scan_ok?;
    let mut ok = true;
    if let Some(st) = p.query.steps.first()
        && let Access::Search { eq, geo, .. } = &st.access
    {
        ok &= search_policy(c, v, st.table, eq, geo.as_ref(), &policy);
    }
    // Pas de `scan` de précaution : la table nommée doit en avoir besoin.
    if scan_ok == Some(compile::ViewScan::Declared)
        && let Some(st) = p.query.steps.first()
        && let Access::Search { geo, .. } = &st.access
    {
        let id = &v.scan[0];
        c.err(
            "E0406",
            id.span,
            format!("`scan ({})` is useless: the search index bounds the rows read", id.name),
            if geo.is_some() {
                "remove `scan (...)`: a view that searches places reads only the rows of the searched area"
            } else {
                "remove `scan (...)`: a view that searches reads only the rows that have the searched words"
            },
        );
        return None;
    }
    if scan_ok == Some(compile::ViewScan::Declared) && !p.query.steps.iter().any(|s| s.unbounded) {
        let id = &v.scan[0];
        c.err(
            "E0406",
            id.span,
            format!(
                "`scan ({})` is useless: an equality already bounds table `{}`",
                id.name, id.name
            ),
            "remove `scan (...)`: the view reads only the rows its equalities select",
        );
        ok = false;
    }
    if v.select.series.is_some()
        && let Some((_, sp)) = v.page
    {
        c.err(
            "E0407",
            sp,
            format!("view `{name}` pages over `generate_series`"),
            "a series has no index to page on: end the view with `limit n` (a series gives at most 1000 values), or declare it `returns one` with an aggregate",
        );
        return None;
    }
    let one_row = p.single_row || (p.query.grouped && p.query.group_by.is_empty());
    match (v.returns_one, v.page, v.select.limit) {
        (true, None, None) => {
            if !one_row {
                c.err(
                    "E0405",
                    v.name.span,
                    format!("view `{name}` says `returns one` but may return several rows"),
                    "bound every table by its `id` or by all columns of a `unique` constraint, or remove `returns one` and add `limit n`",
                );
                ok = false;
            }
        }
        (true, _, _) => {
            c.err(
                "E0402",
                v.name.span,
                format!("view `{name}` has `returns one` with `page` or `limit`"),
                "a `returns one` view takes neither `page` nor `limit`",
            );
            ok = false;
        }
        (false, Some((n, sp)), limit) => {
            if let Some((_, lsp)) = limit {
                c.err(
                    "E0402",
                    lsp,
                    format!("view `{name}` has both `limit` and `page`"),
                    "keep one: `page n` for cursor pagination, or `limit n` for a bounded list",
                );
                ok = false;
            }
            // Borne relevable (28 décembre 2026) : `[server] max_view_rows`.
            let most = c.max_view_rows;
            if !(1..=most).contains(&n) {
                c.err(
                    "E0402",
                    sp,
                    format!("page size {n} is out of range"),
                    format!("use a page size between 1 and {most}{}", raise_rows(most, n)),
                );
                ok = false;
            }
            if let Some((m, msp)) = v.page_max {
                if !(n..=most).contains(&m) {
                    c.err(
                        "E0402",
                        msp,
                        format!("maximum page size {m} is out of range"),
                        format!("write `page {n} max m` with m between {n} (the default size) and {most}{}; without `max`, the page size is fixed and the view takes no `limit`", raise_rows(most, m)),
                    );
                    ok = false;
                }
                p.query.page_max = Some(m);
            }
            if let Some((k, ksp)) = v.numbered {
                // La page k se lit en sautant (k − 1) pages : au plus
                // 100 000 lignes passées à la plus grande taille de page, ou
                // `[server] max_rows_read` s'il est plus grand (budget
                // relevable, suite de #3, 26 décembre 2026).
                let size = v.page_max.map_or(n, |m| m.0);
                let rows = NUMBERED_ROWS.max(c.max_rows_read);
                if k == 0 || k.saturating_mul(size) > rows {
                    c.err(
                        "E0402",
                        ksp,
                        format!("highest page number {k} is out of range for pages of {size} rows"),
                        format!(
                            "write `numbered k` with k between 1 and {}: reaching page k reads the (k − 1) × {size} rows before it, at most {rows} (`[server] max_rows_read`, or 100000 if it is smaller); raise `max_rows_read` for more, keep cursor links (`next_cursor`), or narrow the list with a filter",
                            (rows / size.max(1)).max(1)
                        ),
                    );
                    ok = false;
                }
                if let Some(param) = numbered_param {
                    p.query.numbered = Some(Numbered { max: k, param });
                    // Rapport n° 83, m6 : le curseur est scellé sans le
                    // numéro ; une requête qui le lirait rendrait des pages
                    // suivantes sous un autre filtre. `:page` se lit dans un
                    // `check` seulement.
                    if crate::compile::any_query_all(&p.query, &|e| *e == CExpr::Param(param)) {
                        c.err(
                            "E0207",
                            ksp,
                            format!("view `{}` reads `:page` in its query", v.name.name),
                            "read `:page` only in a `check` (`check :page <= 20 else 'too_far'`): the page number chooses how many rows to skip, not which rows match; filter by another parameter",
                        );
                        ok = false;
                    }
                }
            }
            ok &= check_paged(c, v, &p.query);
            p.query.page = Some(n);
        }
        (false, None, Some((n, sp))) => {
            let most = c.max_view_rows;
            if !(1..=most).contains(&n) {
                c.err(
                    "E0402",
                    sp,
                    format!("limit {n} is out of range"),
                    format!(
                        "use `limit n` with n between 1 and {most}, or `page n` for more rows{}",
                        raise_rows(most, n)
                    ),
                );
                ok = false;
            }
        }
        (false, None, None) => {
            c.err(
                "E0402",
                v.name.span,
                format!("view `{name}` has neither `page` nor `limit`"),
                format!("end the view with `page 50` (cursor pagination) or `limit n` (n ≤ {}), or declare it `returns one`", c.max_view_rows),
            );
            ok = false;
        }
    }
    if !ok {
        return None;
    }
    let mut view = View {
        name: name.clone(),
        params: prm,
        returns_one: v.returns_one,
        policy,
        limit,
        policy_text,
        not_found: policy_decl.is_some_and(|d| d.else_not_found),
        not_found_unless: unit.not_found_unless.take(),
        user_conds: report::user_conds(&v.select, &c.predicates),
        checks,
        query: p.query,
        out: p.fields,
        nslots: unit.nslots,
        sorts: Vec::new(),
        default_sort: None,
        filtered: Vec::new(),
    };
    view.filtered = optional_variants(c, v, policy_decl, &view);
    view.nslots = view.filtered.iter().map(|s| s.1.nslots).fold(view.nslots, usize::max);
    if !v.sort.is_empty() {
        let (sorts, default) = view_sorts(c, v, policy_decl, &view)?;
        view.nslots = sorts.iter().map(|s| s.1.nslots).fold(view.nslots, usize::max);
        view.sorts = sorts;
        view.default_sort = default;
    }
    Some(view)
}

/// Les requêtes d'une vue : la sienne, celles de ses tris et de ses filtres
/// facultatifs, et de leurs propres filtres facultatifs.
fn all_queries(v: &View) -> Vec<&Query> {
    let mut out = vec![&v.query];
    for (_, w) in &v.sorts {
        out.extend(all_queries(w));
    }
    for (_, w) in &v.filtered {
        out.extend(all_queries(w));
    }
    out
}

/// Applique `f` à chaque variante de filtre facultatif d'une vue, et à
/// leurs propres variantes (pas aux tris : l'appelant les parcourt).
fn for_variants(v: &mut View, f: &mut dyn FnMut(&mut View)) {
    for (_, w) in &mut v.filtered {
        f(w);
        for_variants(w, f);
    }
}

/// Filtres facultatifs d'une vue servis par un index, au plus.
const OPTIONAL_MAX: usize = 2;

/// Termes `(:p is null or x.col = :p)` du `where` (sous des `and`
/// seulement) dont `x` est la première table : (rang du terme, nom de `p`,
/// colonne).
fn optional_terms(v: &ast::ViewDecl) -> Vec<(usize, String, String)> {
    fn parts<'e>(e: &'e ast::Expr, out: &mut Vec<&'e ast::Expr>) {
        match &e.kind {
            ExprKind::And(a, b) => {
                parts(a, out);
                parts(b, out);
            }
            _ => out.push(e),
        }
    }
    let alias = &v.select.from.alias.name;
    let mut all = Vec::new();
    if let Some(w) = &v.select.where_ {
        parts(w, &mut all);
    }
    let mut out: Vec<(usize, String, String)> = Vec::new();
    for (i, e) in all.iter().enumerate() {
        let ExprKind::Or(a, b) = &e.kind else { continue };
        let (ExprKind::IsNull { expr, negated: false }, ExprKind::Cmp(ast::CmpOp::Eq, l, r)) = (&a.kind, &b.kind)
        else {
            continue;
        };
        let ExprKind::Param(p) = &expr.kind else { continue };
        let col = match (&l.kind, &r.kind) {
            (ExprKind::Column { table: Some(t), name }, ExprKind::Param(q))
            | (ExprKind::Param(q), ExprKind::Column { table: Some(t), name })
                if t == alias && q == p =>
            {
                name.clone()
            }
            _ => continue,
        };
        if !out.iter().any(|(_, q, _)| q == p) {
            out.push((i, p.clone(), col));
        }
    }
    out
}

/// Filtre facultatif servi par un index (retours d'Atlas v0.3, 28 décembre
/// 2026). Pour chaque terme `(:p is null or x.col = :p)` de la table menante,
/// la vue est recompilée avec `x.col = :p` à sa place : la table est alors
/// atteinte par cette égalité, et l'index déduit (`col` puis l'ordre) sert la
/// page. La variante n'est gardée que si elle lit par un index plus d'égalités
/// que la vue ; sinon, ou si elle ne compile pas, elle disparaît sans erreur
/// (c'est une optimisation, pas une règle). Deux termes au plus, sans
/// combinaison : chaque variante coûte un index par ordre (et par tri
/// déclaré). Le premier paramètre donné choisit ; les autres termes filtrent
/// son intervalle.
fn optional_variants(
    c: &mut Compiler,
    v: &ast::ViewDecl,
    policy: Option<&ast::PolicyDecl>,
    view: &View,
) -> Vec<(usize, View)> {
    if c.in_optional || view.returns_one || view.query.grouped || view.query.series.is_some() {
        return Vec::new();
    }
    let eqs = |q: &Query| match q.steps.get(q.lead()).map(|s| &s.access) {
        Some(Access::Range { eq, .. }) => eq.len(),
        Some(Access::Point { .. }) => usize::MAX,
        _ => 0,
    };
    let base = eqs(&view.query);
    let mut out = Vec::new();
    for (at, p, col) in optional_terms(v).into_iter().take(OPTIONAL_MAX) {
        let Some(slot) = v.params.iter().position(|x| x.name.name == p) else {
            continue;
        };
        let mut d = v.clone();
        d.sort = Vec::new();
        // L'égalité borne la table : son `scan` devient inutile (E0406).
        let from = v.select.from.table.name.clone();
        d.scan.retain(|t| t.name != from);
        let mut all = Vec::new();
        fn split(e: ast::Expr, out: &mut Vec<ast::Expr>) {
            match e.kind {
                ExprKind::And(a, b) => {
                    split(*a, out);
                    split(*b, out);
                }
                _ => out.push(e),
            }
        }
        if let Some(w) = d.select.where_.take() {
            split(w, &mut all);
        }
        let span = all[at].span;
        all[at] = ast::Expr {
            kind: ExprKind::Cmp(
                ast::CmpOp::Eq,
                Box::new(ast::Expr {
                    kind: ExprKind::Column {
                        table: Some(v.select.from.alias.name.clone()),
                        name: col,
                    },
                    span,
                }),
                Box::new(ast::Expr {
                    kind: ExprKind::Param(p),
                    span,
                }),
            ),
            span,
        };
        d.select.where_ = all.into_iter().reduce(|a, b| {
            let span = a.span;
            ast::Expr {
                kind: ExprKind::And(Box::new(a), Box::new(b)),
                span,
            }
        });
        let (errs, notes, reqs, searches) = (c.errs.len(), c.role_notes.len(), c.reqs.clone(), c.search_reqs.clone());
        c.in_optional = true;
        let var = compile_view(c, &d, policy);
        c.in_optional = false;
        match var {
            Some(var) if c.errs.len() == errs && eqs(&var.query) > base => out.push((slot, var)),
            _ => {
                c.errs.truncate(errs);
                c.role_notes.truncate(notes);
                c.reqs = reqs;
                c.search_reqs = searches;
            }
        }
    }
    out
}

/// Plus de colonnes triables par une vue : chacune donne deux plans, et deux
/// index pour une vue paginée.
const SORT_MAX: usize = 8;

/// Les variantes triées d'une vue (clé, plan) et la clé de son ordre écrit.
type ViewSorts = (Vec<(String, View)>, Option<String>);

/// `sort (a, b, ...)` d'une vue (tranche 3, 9 décembre 2026) : une variante
/// compilée par colonne et par sens, `a` (croissant) et `-a`
/// (décroissant). Chaque variante est la vue même, son `order by` remplacé :
/// pour une vue `page`, `x.a [desc], x.id [desc]`, servi par un index déduit
/// comme tout tri paginé ; pour une vue `limit`, `a [desc]` puis l'ordre
/// écrit, trié en mémoire. Le tri n'est jamais construit à partir d'une
/// donnée : l'appelant choisit une variante parmi celles-ci. Rend aussi la
/// clé que l'ordre écrit sert déjà (`a` ou `-a`), s'il commence par une
/// colonne triable.
fn view_sorts(c: &mut Compiler, v: &ast::ViewDecl, policy: Option<&ast::PolicyDecl>, view: &View) -> Option<ViewSorts> {
    let vname = &v.name.name;
    let first = v.sort.first().map_or(v.name.span, |i| i.span);
    let fault = |c: &mut Compiler, sp: Span, msg: String, fix: String| {
        c.err("E0410", sp, msg, fix);
        None
    };
    if v.returns_one {
        return array_sorts(c, v, policy);
    }
    if let Some(st) = view.query.steps.first()
        && matches!(st.access, Access::Search { .. })
    {
        return fault(
            c,
            first,
            format!("view `{vname}` searches: its order is the one of the search"),
            "remove `sort (...)`: a view with `matches(...)`, `within(...)` or `inside(...)` keeps the order the search allows (`rank desc, x.id desc` or `x.id desc`); write a second view without the search to sort a plain list".into(),
        );
    }
    if v.sort.len() > SORT_MAX {
        return fault(
            c,
            v.sort[SORT_MAX].span,
            format!("view `{vname}` sorts by more than {SORT_MAX} columns"),
            format!(
                "keep at most {SORT_MAX} columns in `sort (...)`: each one adds two plans, and two indexes to a paged view"
            ),
        );
    }
    let paged = v.page.is_some();
    let alias = &v.select.from.alias.name;
    // Nom de sortie de chaque colonne projetée : l'alias, sinon le nom de la
    // colonne nue.
    let out_name = |it: &ast::SelectItem| -> Option<String> {
        if it.object.is_some() {
            return None;
        }
        match (&it.alias, &it.expr.kind) {
            (Some(a), _) => Some(a.name.clone()),
            (None, ExprKind::Column { name, .. }) => Some(name.clone()),
            _ => None,
        }
    };
    // Rapport n° 68 (m3) : la liste ne propose que ce qui se trie. Ni une
    // sous-requête ni l'appel d'une fonction d'extension (calculé après le
    // tri, une fois par ligne rendue).
    let sortable = |it: &&ast::SelectItem| match &it.expr.kind {
        ExprKind::Scalar(_) | ExprKind::Array(_) => false,
        ExprKind::Call { name, .. } => !c.externs.contains_key(name) && !c.broken_externs.contains_key(name),
        _ => true,
    };
    let names: Vec<String> = v.select.items.iter().filter(sortable).filter_map(&out_name).collect();
    let mut seen: Vec<&str> = Vec::new();
    let mut keys: Vec<(&ast::Ident, ast::Expr)> = Vec::new();
    for id in &v.sort {
        let key = id.name.as_str();
        if seen.contains(&key) {
            return fault(
                c,
                id.span,
                format!("column `{key}` is written twice in `sort (...)`"),
                "name each column once: it sorts both ways (`?sort=name` and `?sort=-name`)".into(),
            );
        }
        seen.push(key);
        let Some(item) = v.select.items.iter().find(|it| out_name(it).as_deref() == Some(key)) else {
            let near = lingot_ui::components::closest(key, names.iter().map(|n| n.as_str()));
            let list = names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            return fault(
                c,
                id.span,
                format!("view `{vname}` projects no column `{key}` to sort by"),
                match near {
                    Some(n) => format!("did you mean `{n}`? `sort (...)` names projected columns: {list}"),
                    None => format!("`sort (...)` names projected columns: {list}"),
                },
            );
        };
        let sub = matches!(item.expr.kind, ExprKind::Scalar(_) | ExprKind::Array(_));
        if sub {
            return fault(
                c,
                id.span,
                format!("column `{key}` of view `{vname}` is computed by a subquery: it cannot be sorted"),
                "sort by a column of the rows themselves; a total per row (`(select count(*) ...)`) or an `array(...)` is not a sort key".into(),
            );
        }
        let expr = if paged {
            match &item.expr.kind {
                ExprKind::Column { table, name } if table.as_deref().is_none_or(|t| t == alias) && name != "id" => {
                    ast::Expr {
                        kind: ExprKind::Column {
                            table: Some(alias.clone()),
                            name: name.clone(),
                        },
                        span: id.span,
                    }
                }
                ExprKind::Column { name, .. } if name == "id" => {
                    return fault(
                        c,
                        id.span,
                        format!("column `{key}` of view `{vname}` is an `id`"),
                        "remove it from `sort (...)`: the order by `id` is the order of creation, already the tie-break of every sort".into(),
                    );
                }
                _ => {
                    return fault(
                        c,
                        id.span,
                        format!(
                            "column `{key}` of paged view `{vname}` is not a column of its first table `{}`",
                            v.select.from.table.name
                        ),
                        format!(
                            "a paged view sorts by an index of its first table: sort by a column `{alias}.<col>`, or end the view with `limit n` to sort in memory"
                        ),
                    );
                }
            }
        } else {
            // Vue à `limit` : tri en mémoire, par l'alias s'il y en a un
            // (un agrégat se trie par son alias), sinon par la colonne.
            match &item.alias {
                Some(a) => ast::Expr {
                    kind: ExprKind::Column {
                        table: None,
                        name: a.name.clone(),
                    },
                    span: id.span,
                },
                None => ast::Expr {
                    span: id.span,
                    ..item.expr.clone()
                },
            }
        };
        keys.push((id, expr));
    }
    // Clé que l'ordre écrit sert déjà : sa première colonne, si elle est
    // triable dans le même sens que la variante.
    let same = |a: &ast::Expr, b: &ast::Expr| match (&a.kind, &b.kind) {
        (ExprKind::Column { table: ta, name: na }, ExprKind::Column { table: tb, name: nb }) => {
            na == nb && ta.as_deref().unwrap_or(alias) == tb.as_deref().unwrap_or(alias)
        }
        _ => false,
    };
    let default = v.select.order_by.first().and_then(|o| {
        keys.iter().find(|(_, e)| same(e, &o.expr)).map(|(id, _)| {
            if o.desc {
                format!("-{}", id.name)
            } else {
                id.name.clone()
            }
        })
    });
    let mut out = Vec::new();
    let mut ok = true;
    for (id, expr) in keys {
        for desc in [false, true] {
            let mut order = vec![ast::OrderItem {
                expr: expr.clone(),
                desc,
                nulls_first: None,
            }];
            // Rapport n° 79, M1 : la clé que l'ordre écrit sert déjà (la
            // clé par défaut) suit l'ordre écrit tel quel, départage compris.
            // Sinon `?sort=-c` et l'ordre par défaut, annoncés pareils
            // (`aria-sort`), départageraient autrement, et la vue tiendrait
            // un index de plus.
            let written = default.as_deref() == Some(&*if desc { format!("-{}", id.name) } else { id.name.clone() });
            if written {
                order = v.select.order_by.clone();
            } else if paged {
                order.push(ast::OrderItem {
                    expr: ast::Expr {
                        kind: ExprKind::Column {
                            table: Some(alias.clone()),
                            name: "id".into(),
                        },
                        span: id.span,
                    },
                    // Issue #9 : à égalité, l'identifiant croissant, dans
                    // les deux sens (l'ordre de création, celui des cahiers).
                    desc: false,
                    nulls_first: None,
                });
            } else {
                order.extend(v.select.order_by.iter().filter(|o| !same(&o.expr, &expr)).cloned());
            }
            let mut d = v.clone();
            d.sort = Vec::new();
            d.select.order_by = order;
            let before = c.errs.len();
            match compile_view(c, &d, policy) {
                Some(var) if c.errs.len() == before => {
                    let key = if desc { format!("-{}", id.name) } else { id.name.clone() };
                    out.push((key, var));
                }
                _ => {
                    // L'erreur du tri est dite par la variante (E0403...) :
                    // une phrase de plus nomme la colonne de `sort (...)`.
                    if c.errs.len() == before {
                        c.err(
                            "E0410",
                            id.span,
                            format!("view `{vname}` cannot be sorted by `{}`", id.name),
                            "remove the column from `sort (...)`",
                        );
                    }
                    ok = false;
                }
            }
            if !ok {
                break;
            }
        }
        if !ok {
            return None;
        }
    }
    Some((out, default))
}

/// Retours d'Atlas v0.3 (29 décembre 2026) : une vue `returns one` qui
/// projette un seul `array(select ...)` laisse l'appelant choisir l'ordre de
/// cet `array` par `sort (...)` : `?sort=name`, `?sort=-population`, à l'API
/// comme sur une page. Les clés nomment des colonnes projetées par
/// l'`array`, prises dans sa première table ; chaque clé, dans chaque sens,
/// compile une variante de la vue dont l'`array` est trié par cette colonne
/// puis par `id` croissant (l'ordre écrit pour la clé qu'il sert déjà).
/// Avec `offset`, l'ordre de chaque variante est servi par un index, comme
/// celui de l'`array` écrit.
fn array_sorts(c: &mut Compiler, v: &ast::ViewDecl, policy: Option<&ast::PolicyDecl>) -> Option<ViewSorts> {
    let vname = &v.name.name;
    let first = v.sort.first().map_or(v.name.span, |i| i.span);
    let fault = |c: &mut Compiler, sp: Span, msg: String, fix: String| {
        c.err("E0410", sp, msg, fix);
        None
    };
    let arrays: Vec<usize> = v
        .select
        .items
        .iter()
        .enumerate()
        .filter(|(_, it)| matches!(it.expr.kind, ExprKind::Array(_)))
        .map(|(i, _)| i)
        .collect();
    let [at] = arrays[..] else {
        return fault(
            c,
            first,
            if arrays.is_empty() {
                format!("view `{vname}` returns one row: there is nothing to sort")
            } else {
                format!(
                    "view `{vname}` projects {} `array(...)`: `sort (...)` would not say which one it orders",
                    arrays.len()
                )
            },
            if arrays.is_empty() {
                "remove `sort (...)`; a view with `page n` or `limit n`, or a `returns one` view that projects one `array(select ...)`, lets the caller choose its order".into()
            } else {
                "keep one `array(...)` in the view that sorts, and move the others to their own views".into()
            },
        );
    };
    let ExprKind::Array(sel) = &v.select.items[at].expr.kind else {
        return None;
    };
    if v.sort.len() > SORT_MAX {
        return fault(
            c,
            v.sort[SORT_MAX].span,
            format!("view `{vname}` sorts by more than {SORT_MAX} columns"),
            format!("keep at most {SORT_MAX} columns in `sort (...)`: each one adds two plans"),
        );
    }
    let alias = sel.from.alias.name.clone();
    let out_name = |it: &ast::SelectItem| -> Option<String> {
        match (&it.alias, &it.expr.kind) {
            (Some(a), _) => Some(a.name.clone()),
            (None, ExprKind::Column { name, .. }) => Some(name.clone()),
            _ => None,
        }
    };
    let names: Vec<String> = sel.items.iter().filter_map(out_name).collect();
    let col = |name: &str, span: Span| ast::Expr {
        kind: ExprKind::Column {
            table: Some(alias.clone()),
            name: name.into(),
        },
        span,
    };
    let mut keys: Vec<(&ast::Ident, String)> = Vec::new();
    for id in &v.sort {
        let key = id.name.as_str();
        if keys.iter().any(|k| k.0.name == key) {
            return fault(
                c,
                id.span,
                format!("column `{key}` is written twice in `sort (...)`"),
                "name each column once: it sorts both ways (`?sort=name` and `?sort=-name`)".into(),
            );
        }
        let Some(item) = sel.items.iter().find(|it| out_name(it).as_deref() == Some(key)) else {
            let list = names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            return fault(
                c,
                id.span,
                format!("the `array(...)` of view `{vname}` projects no column `{key}` to sort by"),
                format!("`sort (...)` of a `returns one` view names columns of its `array(...)`: {list}"),
            );
        };
        match &item.expr.kind {
            ExprKind::Column { name, .. } if name == "id" => {
                return fault(
                    c,
                    id.span,
                    format!("column `{key}` of the `array(...)` of view `{vname}` is an `id`"),
                    "remove it from `sort (...)`: the order by `id` is the order of creation, already the tie-break of every sort".into(),
                );
            }
            ExprKind::Column { table, name } if table.as_deref().is_none_or(|t| t == alias) => {
                keys.push((id, name.clone()));
            }
            _ => {
                return fault(
                    c,
                    id.span,
                    format!(
                        "column `{key}` of the `array(...)` of view `{vname}` is not a column of its first table `{}`",
                        sel.from.table.name
                    ),
                    format!(
                        "sort by a column `{alias}.<col>` of the first table of the `array(...)`, whose index serves the order"
                    ),
                );
            }
        }
    }
    let same = |e: &ast::Expr, name: &str| matches!(&e.kind, ExprKind::Column { table, name: n } if n == name && table.as_deref().is_none_or(|t| t == alias));
    let default = sel.order_by.first().and_then(|o| {
        keys.iter().find(|(_, n)| same(&o.expr, n)).map(|(id, _)| {
            if o.desc {
                format!("-{}", id.name)
            } else {
                id.name.clone()
            }
        })
    });
    let mut out = Vec::new();
    for (id, name) in &keys {
        for desc in [false, true] {
            let key = if desc { format!("-{}", id.name) } else { id.name.clone() };
            let order = if default.as_deref() == Some(key.as_str()) {
                sel.order_by.clone()
            } else {
                vec![
                    ast::OrderItem {
                        expr: col(name, id.span),
                        desc,
                        nulls_first: None,
                    },
                    ast::OrderItem {
                        expr: col("id", id.span),
                        desc: false,
                        nulls_first: None,
                    },
                ]
            };
            let mut d = v.clone();
            d.sort = Vec::new();
            if let ExprKind::Array(s) = &mut d.select.items[at].expr.kind {
                s.order_by = order;
            }
            let before = c.errs.len();
            match compile_view(c, &d, policy) {
                Some(var) if c.errs.len() == before => out.push((key, var)),
                _ => {
                    if c.errs.len() == before {
                        c.err(
                            "E0410",
                            id.span,
                            format!("view `{vname}` cannot be sorted by `{}`", id.name),
                            "remove the column from `sort (...)`",
                        );
                    }
                    return None;
                }
            }
        }
    }
    Some((out, default))
}

/// Une recherche sans égalité qui la borne (paramètre ou session) lit toute
/// la table par son index : seule une vue `public` (chaque ligne est à tous)
/// ou `operator` le peut. Toute autre règle dit que les lignes ne sont pas à
/// tous : la recherche doit porter l'égalité que la règle contrôle.
fn search_policy(
    c: &mut Compiler,
    v: &ast::ViewDecl,
    table: usize,
    eq: &[CExpr],
    geo: Option<&GeoQuery>,
    policy: &Policy,
) -> bool {
    if eq.iter().any(compile::varies) || matches!(policy, Policy::Public | Policy::Operator) {
        return true;
    }
    let t = &c.schema.tables[table];
    let a = &v.select.from.alias.name;
    // Même règle pour les deux recherches ; seul l'appel cité change.
    let (code, call) = match geo.map(|g| g.shape) {
        None => ("E0225", "matches(...)"),
        Some(GeoShape::Within) => ("E0226", "within(...)"),
        Some(GeoShape::Inside) => ("E0226", "inside(...)"),
    };
    let example = match crate::writes::owner_col(&c.schema, table) {
        Some(o) => format!("`{a}.{o} = session.user_id and {call}`"),
        None => match t.cols.iter().find(|x| x.references.is_some()) {
            Some(x) => format!("`{a}.{0} = :{0} and {call}`, the policy controlling `:{0}`", x.name),
            None => format!("`{a}.<column> = :<param> and {call}`, the policy controlling `:<param>`"),
        },
    };
    let rule = match policy {
        Policy::Authenticated => "`authenticated`".to_string(),
        _ => "its policy".to_string(),
    };
    c.err(
        code,
        v.select.from.table.span,
        format!(
            "view `{}` searches all of `{}` under {rule}: only a `public` or `operator` view searches a whole table",
            v.name.name, t.name
        ),
        format!(
            "bound the search by the rows the caller may read, for example {example}; search the whole table only if every row is public (`policy {}: public;`)",
            v.name.name
        ),
    );
    false
}

/// Nombre maximal de `check` d'une vue.
const VIEW_CHECKS_MAX: usize = 8;

/// Conditions d'entrée d'une vue : `check <cond> else '<code>' [status n]`
/// avant le `select`. Chacune lit les paramètres, `session.user_id`,
/// l'horloge, des prédicats et des `exists (...)` bornés ; jamais une ligne
/// de la vue, un agrégat ou une suite.
fn view_checks(c: &mut Compiler, unit: &mut Unit, v: &ast::ViewDecl) -> Option<Vec<ViewCheck>> {
    let name = &v.name.name;
    let mut ok = true;
    if let Some(extra) = v.checks.get(VIEW_CHECKS_MAX) {
        c.err(
            "E0221",
            extra.span,
            format!("view `{name}` has {} `check`, more than {VIEW_CHECKS_MAX}", v.checks.len()),
            format!("keep at most {VIEW_CHECKS_MAX}: join conditions that give the same code with `and`, or move a rule into a predicate"),
        );
        ok = false;
    }
    let mut out: Vec<ViewCheck> = Vec::with_capacity(v.checks.len());
    for k in &v.checks {
        let status = k.status.map_or(400, |s| s.0);
        let mut this_ok = true;
        if !compile::check_code_ok(&k.code) {
            c.err(
                "E0221",
                k.span,
                format!("error code '{}' is not an identifier", k.code),
                "use lowercase letters, digits and `_`, for example 'day_out_of_range'",
            );
            this_ok = false;
        }
        if let Some(prev) = out.iter().find(|x| x.code == k.code).map(|x| x.status)
            && prev != status
        {
            c.err(
                "E0221",
                k.status.map_or(k.span, |s| s.1),
                format!(
                    "error code '{}' has two statuses in this view: {prev} and {status}",
                    k.code
                ),
                format!(
                    "a code has one status: write `status {}` on every `check` that gives '{}', or use two codes",
                    prev.max(status),
                    k.code
                ),
            );
            this_ok = false;
        }
        let mut scopes = Vec::new();
        // 26 décembre 2026 (Notes v0.2) : une fonction d'extension peut
        // s'appeler dans la condition, une fois par lecture, avant la requête.
        c.ext_check = true;
        let compiled = c.expr(unit, &mut scopes, &PEnv::Unit, &k.cond, Some(ColType::Bool), &mut None);
        c.ext_check = false;
        match compiled {
            Some(t) if c.want_bool(&t, k.cond.span, "`check` condition") && this_ok => out.push(ViewCheck {
                cond: t.e,
                code: k.code.clone(),
                status,
                text: report::fmt_expr(&k.cond),
            }),
            _ => ok = false,
        }
    }
    ok.then_some(out)
}

/// Contrôle le `scan (...)` d'une vue, avant sa requête. Rend ce que le
/// planificateur doit en savoir, ou `None` si la déclaration est fautive.
fn declared_scan(c: &mut Compiler, v: &ast::ViewDecl, unit: &Unit) -> Option<compile::ViewScan> {
    use compile::ViewScan;
    let sel = &v.select;
    let aggregates = sel.items.iter().any(|i| compile::has_aggregate(&i.expr));
    let Some(first) = v.scan.first() else {
        // Ce que E0401 peut proposer : rien pour une suite, ni pour une vue
        // qui désigne une seule ligne.
        return Some(if sel.series.is_some() || (v.returns_one && !aggregates) {
            ViewScan::No
        } else {
            ViewScan::Hint
        });
    };
    let name = &v.name.name;
    if unit.operator {
        c.err(
            "E0406",
            first.span,
            format!("view `{name}` is `operator`: it may already read whole tables, `scan (...)` declares nothing"),
            "remove `scan (...)` from this view",
        );
        return None;
    }
    if v.returns_one && !aggregates {
        c.err(
            "E0406",
            first.span,
            format!("view `{name}` is `returns one` without aggregate: it names one row and cannot scan"),
            "remove `scan (...)` and name the row by its `id` or a `unique` constraint; a `returns one` view scans only to aggregate: `select count(*) as total from ...`",
        );
        return None;
    }
    let filtered = (sel.series.is_none()).then_some(&sel.from.table.name);
    let mut ok = true;
    for (i, id) in v.scan.iter().enumerate() {
        if v.scan[..i].iter().any(|x| x.name == id.name) {
            c.err(
                "E0406",
                id.span,
                format!("table `{}` is named twice in `scan (...)`", id.name),
                "name the table once",
            );
            ok = false;
        } else if filtered != Some(&id.name) {
            let joined = sel.joins.iter().any(|j| j.table.table.name == id.name);
            let fix = match filtered {
                Some(t) => format!("only the first table of the view can be scanned: write `scan ({t})` if `{t}` has no bounding equality, or remove `scan (...)`; a joined table and a subquery are always reached by an equality"),
                None => "remove `scan (...)`: this view starts from `generate_series`, and the tables it joins are reached by an equality".to_string(),
            };
            c.err(
                "E0406",
                id.span,
                if joined {
                    format!("`scan ({})` names a joined table", id.name)
                } else {
                    format!(
                        "`scan ({})` names a table that is not the first table of view `{name}`",
                        id.name
                    )
                },
                fix,
            );
            ok = false;
        }
    }
    ok.then_some(ViewScan::Declared)
}

/// Règles d'une vue paginée : le tri est servi par l'index de la table qui
/// mène la requête, et se termine par une colonne unique.
fn check_paged(c: &mut Compiler, v: &ast::ViewDecl, q: &Query) -> bool {
    let name = &v.name.name;
    let span: Span = v.page.map(|p| p.1).unwrap_or(v.name.span);
    if q.grouped {
        c.err(
            "E0403",
            span,
            format!("paged view `{name}` cannot aggregate"),
            "use `limit n` for an aggregated view",
        );
        return false;
    }
    if v.select.order_by.is_empty() {
        c.err(
            "E0403",
            span,
            format!("paged view `{name}` has no `order by`"),
            "add `order by <columns>, t.id` ending with the driving table's `id`",
        );
        return false;
    }
    // La table menante : la première qui rend plusieurs lignes. Celles qui
    // la précèdent sont lues une fois (une ligne au plus).
    let li = q.lead();
    let lead = &q.steps[li];
    let lead_ok = !lead.single() && !lead.left;
    let others_ok = q.steps[li + 1..].iter().all(Step::single);
    if !q.sort.is_empty() || !lead_ok {
        let tn = c.schema.tables[lead.table].name.clone();
        let from = &v.select.from.table.name;
        // La table menante n'est pas toujours celle écrite après `from` :
        // une table jointe bornée par un paramètre peut passer devant.
        let whose = if v.select.series.is_none() && tn == *from {
            format!("`{tn}`, the first table of the view")
        } else {
            format!("`{tn}`, the table this view reads row by row (`{from}`, written after `from`, is reached from it)")
        };
        c.err(
            "E0403",
            v.select.order_by[0].expr.span,
            format!("the sort of paged view `{name}` cannot be served by an index"),
            format!("order only by columns of {whose}, written as plain columns (`order by x.name, x.id`); to page the rows of another table (the tasks of the lists I am a member of), join it straight to the table that bounds the reader by the key they share (`from members m join tasks t on t.list_id = m.list_id`) and sort by its columns only, ending with its `id`: a merged page, see `lingot://recettes/fil`; or use `limit n`, which compiles but sorts in memory"),
        );
        return false;
    }
    if !others_ok {
        c.err(
            "E0403",
            span,
            format!("paged view `{name}` joins a table that can return several rows per row"),
            "join only by `id` or by all columns of a `unique` constraint; move one-to-many data into `array(select ...)` or `exists (...)`; to page the rows of a joined table (the posts of the accounts I follow), sort by its columns only, ending with its `id`: a merged page",
        );
        return false;
    }
    let last = v.select.order_by.last().map(|o| &o.expr);
    let last_is_id = matches!(last.map(|e| &e.kind), Some(ExprKind::Column { table: Some(_), name }) if name == "id");
    if !last_is_id {
        c.err(
            "E0403",
            last.map(|e| e.span).unwrap_or(span),
            format!("the `order by` of paged view `{name}` must end with a unique column"),
            "add the driving table's `id` at the end: `order by x.<column>, x.id`",
        );
        return false;
    }
    true
}

fn compile_action(c: &mut Compiler, a: &ast::ActionDecl, decl: Option<&ast::PolicyDecl>) -> Option<(Action, Pending)> {
    c.allow_absent = true;
    c.absent_not_null.clear();
    let prm = params(c, &a.params, &[]);
    c.allow_absent = false;
    no_else_params(c, &a.params, "action");
    let mut unit = Unit {
        params: prm.clone().unwrap_or_default(),
        ..Default::default()
    };
    // Issue #11 : un drapeau caché par paramètre `= absent`, juste après
    // les paramètres déclarés ; vrai quand l'appelant ne l'a pas envoyé.
    let absent: Vec<usize> = match &prm {
        Some(defs) => a
            .params
            .iter()
            .filter(|p| p.absent.is_some())
            .filter_map(|p| defs.iter().position(|d| d.name == p.name.name))
            .collect(),
        None => Vec::new(),
    };
    for &i in &absent {
        let name = compile::absent_flag(&unit.params[i].name);
        unit.params.push(ParamDef {
            name,
            ty: ColType::Bool,
            required: false,
            nullable: false,
            default: Value::Bool(false),
        });
    }
    let pol = compile_policy(c, &mut unit, &a.name, "action", decl);
    let limit = declared_limit(c, decl, "action", &a.name.name);
    let prm = prm?;
    let nparams = prm.len();
    let nfiles = prm.iter().filter(|p| p.ty == ColType::File).count();
    let mut files_ok = true;
    if nfiles > ACTION_MAX_FILES
        && let Some(extra) = a.params.iter().filter(|p| p.ty.name == "file").nth(ACTION_MAX_FILES)
    {
        c.err(
            "E0219",
            extra.name.span,
            format!(
                "action `{}` takes {nfiles} `file` parameters, the limit is {ACTION_MAX_FILES}",
                a.name.name
            ),
            format!(
                "keep at most {ACTION_MAX_FILES} `file` parameters per action; send the other files with another form"
            ),
        );
        files_ok = false;
    }
    // Un paramètre nommé `password` est un mot de passe, appelé ou non.
    if prm.iter().any(|p| p.name == "password") {
        unit.secrets.push("password".to_string());
    }
    let stmts = c.statements(&mut unit, &a.body, nparams);
    let no_browser = std::mem::take(&mut c.no_browser);
    let leaks = secret_leaks(c, a, decl, &unit.secrets);
    let (policy, mut policy_text) = pol?;
    let limit = limit.ok()?;
    let (stmts, returns, mut codes) = stmts?;
    if leaks || !files_ok {
        return None;
    }
    codes.insert(0, "invalid_param".to_string());
    // Débit déclaré : l'appel au-delà rend `rate_limited`, 429.
    if limit.is_some() {
        if !codes.iter().any(|c| c == "rate_limited") {
            codes.push("rate_limited".to_string());
        }
        unit.statuses.retain(|s| s.0 != "rate_limited");
        unit.statuses.push(("rate_limited".to_string(), 429));
    }
    // Codes que le serveur rend avant la transaction, pour un fichier reçu.
    if nfiles > 0 {
        codes.push("file_too_large".to_string());
        codes.push("file_empty".to_string());
        // `[storage] max_bytes` ou `max_account_bytes` atteint (10 décembre
        // 2026) : l'action est défaite.
        codes.push("quota_exceeded".to_string());
    }
    // `photo file as image(1600)` : réduite à l'envoi, ou refusée avec
    // `not_an_image` (ni JPEG, ni PNG, ni WebP, ou illisible).
    let images: Vec<(usize, u32)> = a
        .params
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.image.map(|(side, _)| (i, side)))
        .collect();
    if !images.is_empty() && !codes.iter().any(|c| c == "not_an_image") {
        codes.push("not_an_image".to_string());
    }
    if unit.arith {
        codes.push("overflow".to_string());
    }
    if unit.div {
        codes.push("division_by_zero".to_string());
    }
    if no_browser {
        codes.push("no_browser".to_string());
    }
    // Contrôle des écritures (E0305) : la règle est énoncée dans `writes`.
    // Une unité `operator` n'a pas d'utilisateur : elle en est dispensée.
    let rule_text = policy_text.clone();
    let mut exempt: Vec<(usize, Span)> = Vec::new();
    let mut covered = true;
    if let Some(id) = decl.and_then(|d| d.unguarded.first()) {
        c.err(
            "E0305",
            id.span,
            "`unguarded (...)` on the policy of an action: it is a declaration of a view",
            "remove `unguarded (...)`: it says that a view reads a table on purpose without the predicate other views apply to it; the writes of an action are exempted by `unscoped (...)`",
        );
        covered = false;
    }
    for id in decl.map_or(&[][..], |d| &d.unscoped) {
        let Some(t) = c.table_idx(id) else {
            covered = false;
            continue;
        };
        if exempt.iter().any(|e| e.0 == t) {
            c.err(
                "E0305",
                id.span,
                format!("`unscoped` names table `{}` twice", id.name),
                "remove it from `unscoped`: name each table once",
            );
            covered = false;
            continue;
        }
        exempt.push((t, id.span));
    }
    // Dérogation fautive : la cause seule, sans juger les écritures.
    if !covered {
        return None;
    }
    let unscoped: Vec<usize> = exempt.iter().map(|e| e.0).collect();
    if !exempt.is_empty() {
        let names: Vec<&str> = unscoped.iter().map(|t| c.schema.tables[*t].name.as_str()).collect();
        policy_text = format!("{policy_text} unscoped ({})", names.join(", "));
    }
    let pending = Pending { rule_text, exempt };
    if !covered {
        return None;
    }
    let mut secrets: Vec<usize> = unit
        .secrets
        .iter()
        .filter_map(|n| prm.iter().position(|p| p.name == *n))
        .collect();
    secrets.sort_unstable();
    secrets.dedup();
    let fields = error_fields(&c.schema, &stmts, &unit.auth, prm.len());
    let absent_not_null: Vec<usize> = absent
        .iter()
        .copied()
        .filter(|&i| c.absent_not_null.contains(&prm[i].name))
        .collect();
    Some(Action {
        name: a.name.name.clone(),
        params: prm,
        nlets: unit.params.len() - nparams,
        lets: unit.params[nparams..].to_vec(),
        policy,
        limit,
        policy_text,
        not_found: decl.is_some_and(|d| d.else_not_found),
        not_found_unless: unit.not_found_unless.take(),
        absent_not_null,
        absent,
        stmts,
        returns,
        builtin: None,
        nslots: unit.nslots,
        error_codes: codes,
        statuses: unit.statuses.into_iter().filter(|s| s.1 != 400).collect(),
        auth: unit.auth,
        secrets,
        unscoped,
        aliases: unit.slot_names,
        fields,
        images,
    })
    .map(|act| (act, pending))
}

/// Position de chaque écriture d'une action (`insert`, `update`, `delete`),
/// dans l'ordre de la source : celui des instructions compilées.
/// Les voies par lesquelles le code lance l'action, sans le jeton de
/// l'opérateur : `schedule`, suite `then` ou `else` d'un effet (rapport
/// n° 35, H1). Lues dans la source : les effets et les planifications se
/// compilent après les actions.
fn launches(d: &Decls, action: &str) -> Vec<authority::Launch> {
    let mut out = Vec::new();
    if d.schedules.iter().any(|s| s.action.name == action) {
        out.push(authority::Launch::Schedule);
    }
    for e in &d.effects {
        for (call, then) in [(&e.then, true), (&e.els, false)] {
            let Some(call) = call.as_ref().filter(|c| c.action.name == action) else {
                continue;
            };
            let args = call
                .args
                .iter()
                .map(|(name, v)| {
                    let arg = match &v.kind {
                        ast::ExprKind::Param(p) => authority::SuiteArg::Effect(p.clone()),
                        ast::ExprKind::Null => authority::SuiteArg::Null,
                        _ => authority::SuiteArg::Other,
                    };
                    (name.name.clone(), arg)
                })
                .collect();
            out.push(authority::Launch::Suite {
                effect: e.name.name.clone(),
                then,
                args,
            });
        }
    }
    out
}

/// Issue #5 : une colonne `default session.visitor` porte le navigateur qui
/// a écrit la ligne. Elle ne reçoit que `session.visitor` : sans quoi une
/// règle `x.visitor = session.visitor` ne prouverait rien.
fn check_visitor_columns(c: &mut Compiler, a: &ast::ActionDecl, act: &Action) -> bool {
    let is_visitor_col =
        |c: &Compiler, t: usize, col: usize| c.schema.tables[t].cols[col].default == DefaultKind::SessionVisitor;
    let mut bad: Vec<(usize, usize)> = Vec::new();
    for st in &act.stmts {
        match st {
            CStmt::InsertValues {
                table, values, upsert, ..
            } => {
                for (col, v) in values.iter().enumerate() {
                    let fine = matches!(
                        v,
                        InsertValue::SessionVisitor | InsertValue::Expr(CExpr::SessionVisitor)
                    );
                    if is_visitor_col(c, *table, col) && !fine {
                        bad.push((*table, col));
                    }
                }
                for (col, e) in upsert.iter().flat_map(|u| &u.sets) {
                    if is_visitor_col(c, *table, *col) && *e != CExpr::SessionVisitor {
                        bad.push((*table, *col));
                    }
                }
            }
            CStmt::InsertSelect {
                table,
                cols,
                query,
                upsert,
                ..
            } => {
                for (i, col) in cols.iter().enumerate() {
                    if is_visitor_col(c, *table, *col) && query.project.get(i) != Some(&CExpr::SessionVisitor) {
                        bad.push((*table, *col));
                    }
                }
                for (col, e) in upsert.iter().flat_map(|u| &u.sets) {
                    if is_visitor_col(c, *table, *col) && *e != CExpr::SessionVisitor {
                        bad.push((*table, *col));
                    }
                }
            }
            CStmt::Update { table, sets, .. } => {
                for (col, e) in sets {
                    if is_visitor_col(c, *table, *col) && *e != CExpr::SessionVisitor {
                        bad.push((*table, *col));
                    }
                }
            }
            _ => {}
        }
    }
    bad.dedup();
    for (t, col) in &bad {
        let (tn, cn) = (
            c.schema.tables[*t].name.clone(),
            c.schema.tables[*t].cols[*col].name.clone(),
        );
        c.err(
            "E0305",
            a.name.span,
            format!(
                "action `{}` writes another value than `session.visitor` into `{tn}.{cn}`, which defaults to `session.visitor`: that column holds the browser that wrote the row, and a rule `{cn} = session.visitor` relies on it",
                a.name.name
            ),
            format!(
                "write `session.visitor` itself into `{cn}` (not a variable or an expression that holds it), or leave it out of the `insert` (its default fills it); to hand a row over to an account, write the account into a column of its own (`owner id references auth_user(id)`) and keep `{cn}`"
            ),
        );
    }
    bad.is_empty()
}

fn write_spans(a: &ast::ActionDecl) -> Vec<Span> {
    a.body
        .iter()
        .filter_map(|st| match st {
            ast::Stmt::Insert(i) => Some(i.span),
            ast::Stmt::Update { span, .. } | ast::Stmt::Delete { span, .. } => Some(*span),
            _ => None,
        })
        .collect()
}

/// Ce que le contrôle des écritures d'une action garde pour la fin : la
/// règle sans dérogation et les tables nommées par `unscoped`. Le contrôle
/// attend que toutes les actions soient compilées : les tables d'autorité se
/// calculent sur toute l'application (`authority.rs`).
struct Pending {
    rule_text: String,
    exempt: Vec<(usize, Span)>,
}

/// `max_bytes <n>` d'une colonne (13 décembre 2026) : la taille qu'une
/// colonne `text` garde au plus, relevée au-delà du défaut
/// (`rows::TEXT_MAX_BYTES`) jusqu'au plafond (`rows::TEXT_LIMIT_BYTES`).
/// Tout autre type, ou un nombre hors de ces bornes : E0209.
fn text_limit(c: &mut Compiler, cd: &ast::ColumnDecl, ty: ColType) -> Option<usize> {
    use lingot_store::rows::{TEXT_LIMIT_BYTES, TEXT_MAX_BYTES};
    let (n, at) = cd.max_bytes?;
    let name = &cd.name.name;
    if ty != ColType::Text {
        c.err(
            "E0209",
            at,
            format!("`max_bytes` on column `{name}`, which is not a `text`"),
            format!(
                "remove `max_bytes`: it only sets what a `text` column keeps (default {TEXT_MAX_BYTES} bytes); a `json` document keeps 65536 bytes, a `file` follows `[uploads] max_file_bytes`"
            ),
        );
        return None;
    }
    // Rapport n° 67 (m2) : sous le défaut aussi, `max_bytes` est une
    // déclaration utile. Une colonne `text` garde 1 Mio, mais le corps d'une
    // requête s'arrête à 64 Kio : `max_bytes 262144` ouvre le corps de
    // l'action qui la remplit (et la colonne ne garde pas plus). Seul un
    // nombre que 64 Kio portent déjà ne change rien.
    if n <= ir::BODY_DEFAULT_BYTES as u64 {
        c.err(
            "E0209",
            at,
            format!(
                "`max_bytes {n}` on column `{name}` opens nothing: the body of a request already carries {} bytes",
                ir::BODY_DEFAULT_BYTES
            ),
            format!(
                "remove `max_bytes`, or write a number between {} and {TEXT_LIMIT_BYTES}: what the column keeps at most, and what a request may bring to it (a `text` column without `max_bytes` keeps {TEXT_MAX_BYTES} bytes, written by an import or an extension function, and receives {} bytes by request); to accept less, validate in the action: `check length(:{name}) <= 2000 else 'too_long';`",
                ir::BODY_DEFAULT_BYTES + 1,
                ir::BODY_DEFAULT_BYTES
            ),
        );
        return None;
    }
    if n > TEXT_LIMIT_BYTES as u64 {
        c.err(
            "E0209",
            at,
            format!(
                "`max_bytes {n}` on column `{name}` is above what a `text` column can keep: {TEXT_LIMIT_BYTES} bytes ({} MiB)",
                TEXT_LIMIT_BYTES >> 20
            ),
            format!(
                "write `max_bytes {TEXT_LIMIT_BYTES}` at most; a larger content is a `file` column (stored outside the row, served by `download`), which an extension function reads"
            ),
        );
        return None;
    }
    Some(n as usize)
}

/// Contrôle des écritures (E0305) et des ingestions (E0409) d'une action
/// compilée, une fois les colonnes de confiance connues. Rend faux si une
/// erreur a été signalée.
#[allow(clippy::too_many_arguments)]
fn check_writes(
    c: &mut Compiler,
    a: &ast::ActionDecl,
    act: &Action,
    pending: &Pending,
    trust: &authority::Trust,
    tokens: &tokens::Tokens,
    guards: &[authority::Guard],
    role_unscoped: &[usize],
    role_climbs: &[usize],
) -> bool {
    let stmts = &act.stmts;
    let nparams = act.params.len();
    let all_params: Vec<ParamDef> = act.params.iter().chain(&act.lets).cloned().collect();
    let policy_text = &act.policy_text;
    let unscoped = &act.unscoped;
    let rule_text = &pending.rule_text;
    let exempt = &pending.exempt;
    let mut covered = true;
    // Une dérogation qui seule rend sûre une écriture de colonne de rôle
    // (`roles.rs`) sert.
    let mut used: Vec<bool> = exempt.iter().map(|e| role_unscoped.contains(&e.0)).collect();
    if act.policy == Policy::Operator {
        if let Some(e) = exempt.first() {
            c.err(
                "E0305",
                e.1,
                format!(
                    "action `{}` is `operator`: its writes are not checked, `unscoped` exempts nothing",
                    a.name.name
                ),
                format!("write `policy {}: operator;` without `unscoped (...)`", a.name.name),
            );
            covered = false;
        }
    } else {
        let created = writes::created(stmts);
        // Rapport n° 66 (M1) : une écriture que seul un rôle global couvre,
        // sur une ligne dont une colonne de compte désigne des porteurs de
        // ce même rôle. Une note par action ; `unscoped (table)` la fait
        // taire (et sert donc).
        let bare = (!trust.global.is_empty()).then(|| trust.without_roles());
        let mut peer: Option<(usize, writes::Peer, &str, Option<usize>)> = None;
        for st in stmts {
            let (verb, table, query) = match st {
                CStmt::Update { table, query, .. } => ("updates", *table, query),
                CStmt::Delete { table, query, .. } => ("deletes", *table, query),
                _ => continue,
            };
            let sets: &[(usize, CExpr)] = match st {
                CStmt::Update { sets, .. } => sets,
                _ => &[],
            };
            // Rapport n° 67 (M2) : une colonne de compte libre ne couvre pas
            // l'écriture d'une colonne identifiante.
            let strict = writes::strict_sets(&c.schema, trust, table, sets);
            let Err(why) = writes::write_covered(&c.schema, &act.policy, &created, nparams, query, trust, strict)
            else {
                if let Some(bare) = &bare
                    && writes::write_covered(&c.schema, &act.policy, &created, nparams, query, bare, strict).is_err()
                    && let Some(found) = writes::peer_write(&c.schema, &act.policy, table, sets, Some(query), trust)
                {
                    if let Some(i) = unscoped.iter().position(|t| *t == table) {
                        used[i] = true;
                    } else if peer.is_none() {
                        let slot = query.steps[0].slot;
                        let key = writes::top_eqs(query).iter().find_map(|q| match q.rhs {
                            CExpr::Param(p) if q.slot == slot && q.col == 0 && *p < nparams => Some(*p),
                            _ => None,
                        });
                        let took = found.via.is_none()
                            && sets
                                .iter()
                                .any(|(k, e)| *k == found.col && matches!(e, CExpr::SessionUser));
                        peer = Some((table, found, if took { "takes over" } else { verb }, key));
                    }
                }
                continue;
            };
            // (T) : la ligne est désignée par un jeton prouvé (`tokens.rs`).
            let token = tokens.judge(&c.schema, act, st);
            if let tokens::Verdict::Covered { label } = &token {
                if let Some(i) = unscoped.iter().position(|t| *t == table) {
                    // La dérogation d'avant le 13 décembre 2026 : elle reste
                    // valable (et listée), une note dit qu'elle ne sert plus.
                    used[i] = true;
                    let kept: Vec<&str> = unscoped
                        .iter()
                        .filter(|t| **t != table)
                        .map(|t| c.schema.tables[*t].name.as_str())
                        .collect();
                    let line = if kept.is_empty() {
                        format!("policy {}: {rule_text};", a.name.name)
                    } else {
                        format!("policy {}: {rule_text} unscoped ({});", a.name.name, kept.join(", "))
                    };
                    c.role_notes.push(format!(
                        "action `{}` declares `unscoped ({})`, but the token that names the row now covers its write: write `{line}`; left there, the exemption stays listed under `review first` by `lingot access`, and what the action writes is not trusted as a proof",
                        a.name.name, c.schema.tables[table].name
                    ));
                } else {
                    match c.token_writes.iter_mut().find(|g| g.0 == *label) {
                        Some(g) if g.1.contains(&act.name) => {}
                        Some(g) => g.1.push(act.name.clone()),
                        None => c.token_writes.push((label.clone(), vec![act.name.clone()])),
                    }
                }
                continue;
            }
            if let Some(i) = unscoped.iter().position(|t| *t == table) {
                used[i] = true;
                continue;
            }
            let (token_why, token_fix) = match token {
                tokens::Verdict::Refused { why, fix } => (format!(". {why}"), format!("{fix}; or: ")),
                tokens::Verdict::Hint(fix) => (String::new(), format!("{fix}; or: ")),
                _ => (String::new(), String::new()),
            };
            let tn = c.schema.tables[table].name.clone();
            let culprits = trust.culprits(&c.schema, |t| {
                writes::write_covered(&c.schema, &act.policy, &created, nparams, query, t, strict).is_ok()
            });
            let (note, first) = trust.note(&c.schema, &culprits).unwrap_or_default();
            let (free_why, free_fix) = Some(strict)
                .filter(|s| *s && note.is_empty())
                .and_then(|_| writes::free_note(&c.schema, trust, table, &writes::session_cols(&c.schema, query)))
                .unwrap_or_default();
            let token_fix = format!("{free_fix}{token_fix}");
            let msg = format!(
                "action `{}` {verb} rows of `{tn}` that its policy `{policy_text}` does not control{}{note}{free_why}{token_why}",
                a.name.name,
                writes::detail(&c.schema, table, &why, &all_params)
            );
            // Banc n° 3 : la règle compte sur un rôle global qui n'est pas
            // prouvé. Une erreur par cause, rendue après toutes les actions.
            if let Some((role, why, fix)) = writes::policy_unproven(&c.schema, &act.policy, trust) {
                c.role_misses.push(compile::RoleMiss {
                    role,
                    why,
                    fix,
                    span: a.name.span,
                    action: a.name.name.clone(),
                });
                covered = false;
                continue;
            }
            let frees = sets
                .iter()
                .any(|(k, _)| authority::id_domain(&c.schema, table, *k).is_some());
            let fix = writes::fix(
                &c.schema,
                &a.name.name,
                rule_text,
                unscoped,
                table,
                &why,
                &all_params,
                frees,
            );
            // Rapport n° 66 : l'action écrit un rôle sans en tenir un. La
            // règle de chaque unité qui éprouve ce rôle est refusée avec la
            // correction (`policy a: is_admin();`), qui couvre aussi cette
            // écriture : une cause, une erreur. Dite seulement si l'autre
            // ne l'est pas.
            if role_climbs.contains(&table) {
                c.role_dups
                    .push((a.name.span, msg, format!("{first}{fix}"), a.name.name.clone()));
                covered = false;
                continue;
            }
            c.err("E0305", a.name.span, msg, format!("{token_fix}{first}{fix}"));
            covered = false;
        }
        // Une mise à jour sur conflit écrit une ligne existante : celle dont
        // la clé `unique` vaut la clé proposée (`writes::upsert_covered`).
        for st in stmts {
            let (table, values, upsert, query) = match st {
                CStmt::InsertValues {
                    table,
                    values,
                    upsert: Some(u),
                    ..
                } => (*table, values, u, None),
                CStmt::InsertSelect {
                    table,
                    defaults,
                    upsert: Some(u),
                    query,
                    ..
                } => (*table, defaults, u, Some(query)),
                _ => continue,
            };
            let session = CExpr::SessionUser;
            let visitor = CExpr::SessionVisitor;
            let key: Vec<(usize, Option<&CExpr>)> = c.schema.tables[table].indexes[upsert.index]
                .cols
                .iter()
                .map(|k| {
                    let v = match &values[k.col] {
                        InsertValue::Expr(e) => Some(e),
                        InsertValue::SessionUser => Some(&session),
                        InsertValue::SessionVisitor => Some(&visitor),
                        InsertValue::FromSelect(i) => query.and_then(|q| q.project.get(*i)),
                        InsertValue::Now | InsertValue::Today => None,
                    };
                    (k.col, v)
                })
                .collect();
            let strict = writes::strict_sets(&c.schema, trust, table, &upsert.sets);
            let pass = |t: &authority::Trust| {
                writes::upsert_covered(&c.schema, &act.policy, &created, nparams, table, &key, query, t, strict).is_ok()
            };
            if pass(trust) {
                if let Some(bare) = &bare
                    && !pass(bare)
                    && let Some(found) = writes::peer_write(&c.schema, &act.policy, table, &upsert.sets, None, trust)
                {
                    if let Some(i) = unscoped.iter().position(|t| *t == table) {
                        used[i] = true;
                    } else if peer.is_none() {
                        peer = Some((table, found, "updates on conflict", None));
                    }
                }
                continue;
            }
            let (note, first) = trust
                .note(&c.schema, &trust.culprits(&c.schema, pass))
                .unwrap_or_default();
            if let Some(i) = unscoped.iter().position(|t| *t == table) {
                used[i] = true;
                continue;
            }
            let t = &c.schema.tables[table];
            let cols: Vec<&str> = t.indexes[upsert.index]
                .cols
                .iter()
                .map(|k| t.cols[k.col].name.as_str())
                .collect();
            let keyed: Vec<usize> = key
                .iter()
                .filter(|k| {
                    k.1.is_some_and(|v| {
                        matches!(v, CExpr::SessionUser) || matches!(v, CExpr::Col { .. } if query.is_some())
                    })
                })
                .map(|k| k.0)
                .collect();
            let (free_why, free_fix) = Some(strict)
                .filter(|s| *s)
                .and_then(|_| writes::free_note(&c.schema, trust, table, &keyed))
                .unwrap_or_default();
            let msg = format!(
                "action `{}` updates on conflict rows of `{}` found by `({})`, which its policy `{policy_text}` does not control{note}{free_why}",
                a.name.name,
                t.name,
                cols.join(", ")
            );
            let fix = writes::upsert_fix(&c.schema, &a.name.name, rule_text, unscoped, table, upsert.index);
            c.err("E0305", a.name.span, msg, format!("{free_fix}{first}{fix}"));
            covered = false;
        }
        if let Some((table, found, verb, key)) = peer {
            let t = &c.schema.tables[table];
            let tn = t.name.as_str();
            let role = &found.role;
            let key = key.map_or("<the key>".to_string(), |p| format!(":{}", all_params[p].name));
            let at = format!(
                "{}:{}",
                c.files.get(a.name.span.file as usize).map_or("?", |f| f.as_str()),
                a.name.span.line
            );
            let silence = writes::unscoped_with(&c.schema, rule_text, unscoped, table);
            let an = &a.name.name;
            c.role_notes.push(match found.via {
                None => {
                    let cn = t.cols[found.col].name.as_str();
                    format!(
                        "action `{an}` ({at}) {verb} rows of `{tn}` under the global role `{role}` alone, and `{tn}.{cn}` names accounts that hold this role: a global role does not separate its holders, each of them writes the rows of the others. To separate them, require the owner of the row: `policy {an}: exists (select 1 from {tn} x where x.id = {key} and x.{cn} = session.user_id);` (add `or <a higher role>` for an administrator). If every holder may write every row of `{tn}`, say so: `policy {an}: {silence};`"
                    )
                }
                // Rapport n° 67 (m8) : la ligne est rattachée à celle d'un
                // pair par une référence.
                Some((fk, parent)) => {
                    let p = &c.schema.tables[parent];
                    let (pn, cn, fkn) = (p.name.as_str(), p.cols[found.col].name.as_str(), t.cols[fk].name.as_str());
                    format!(
                        "action `{an}` ({at}) {verb} rows of `{tn}` under the global role `{role}` alone, and `{tn}.{fkn}` attaches them to a row of `{pn}`, whose `{pn}.{cn}` names accounts that hold this role: a global role does not separate its holders, each of them writes what is attached to the rows of the others. To separate them, require the owner of the row of `{pn}`: `policy {an}: exists (select 1 from {tn} y join {pn} x on x.id = y.{fkn} where y.id = {key} and x.{cn} = session.user_id);` (add `or <a higher role>` for an administrator). If every holder may write every row of `{tn}`, say so: `policy {an}: {silence};`"
                    )
                }
            });
        }
        // Même règle pour le compte dont l'action change le mot de passe ou
        // révoque les jetons.
        for st in stmts {
            let (user, does, call, other) = match st {
                CStmt::SetPassword { user } => (
                    user,
                    "sets the password",
                    "auth_set_password(session.user_id, :password);",
                    "found by a reset token, or changed by an administrator",
                ),
                CStmt::RevokeTokens { user, .. } => (
                    user,
                    "revokes the API tokens",
                    "auth_revoke_tokens(session.user_id, :label);",
                    "an administrator revokes the tokens of a member",
                ),
                _ => continue,
            };
            if writes::account_covered(&c.schema, &act.policy, &created, user, trust) {
                continue;
            }
            if let Some(i) = unscoped.iter().position(|t| *t == TABLE_AUTH_USER) {
                used[i] = true;
                // Rapport n° 67 (m1) : qui fixe le mot de passe d'un autre
                // compte entre sous ce compte, porteur d'un rôle ou non.
                if matches!(st, CStmt::SetPassword { .. }) && !c.password_setters.iter().any(|s| s.0 == a.name.name) {
                    let roles = if writes::policy_global(&c.schema, &act.policy, trust) {
                        writes::global_roles(&c.schema, &act.policy, trust)
                    } else {
                        Vec::new()
                    };
                    c.password_setters.push((a.name.name.clone(), roles));
                }
                continue;
            }
            c.err(
                "E0305",
                a.name.span,
                format!(
                    "action `{}` {does} of an account that its policy `{policy_text}` does not control",
                    a.name.name
                ),
                format!(
                    "write `{call}`, or pass a parameter that the policy compares to `session.user_id` (`:user_id = session.user_id`); an account is only designated by the user's own identity. If the account is another one ({other}), say so: `policy {}: {};` (the exemption is listed by `lingot access`)",
                    a.name.name,
                    writes::unscoped_with(&c.schema, rule_text, unscoped, TABLE_AUTH_USER)
                ),
            );
            covered = false;
        }
    }
    // Une ingestion `json_each` ne rattache rien à une ligne d'autrui et ne
    // lit rien d'une ligne d'autrui (E0409) : chaque table qu'elle lit est à
    // l'utilisateur par elle-même (`ingest.rs`). `operator` en est dispensé.
    if act.policy != Policy::Operator {
        // Les `insert ... select` menés par `json_each`, dans l'ordre de la
        // source : pour la position, l'alias et la forme du `where`.
        let sources: Vec<&ast::Select> = a
            .body
            .iter()
            .filter_map(|st| match st {
                ast::Stmt::Insert(ast::Insert {
                    source: ast::InsertSource::Select(sel),
                    ..
                }) if sel.series.is_some() && sel.from.table.name == "json_each" => Some(&**sel),
                _ => None,
            })
            .collect();
        let ingests = stmts.iter().filter_map(|st| match st {
            CStmt::InsertSelect { query, .. } if query.series.as_ref().is_some_and(|g| g.each.is_some()) => Some(query),
            _ => None,
        });
        let public = act.policy == Policy::Public;
        for (k, query) in ingests.enumerate() {
            let sel = sources.get(k).copied();
            for u in ingest::untied(&c.schema, query, public, trust, &act.policy) {
                // Une table que le flux a le droit de nommer chez autrui,
                // déclarée par `unscoped (t)` : l'auteur répond lui-même du
                // contrôle (rapport n° 33, H1). Depuis le banc n° 1 (10
                // décembre 2026) la dérogation couvre aussi une table qui a
                // une colonne de compte (un annuaire de profils : notifier
                // les comptes qu'un message nomme), mais jamais `auth_user`
                // (adresses), ni une action `public`, qui n'a pas
                // d'utilisateur ; elle compte alors comme employée, l'E0409
                // dit quoi faire.
                if let Some(i) = unscoped.iter().position(|t| *t == u.table) {
                    used[i] = true;
                    if !public && u.table != TABLE_AUTH_USER {
                        continue;
                    }
                }
                let tn = c.schema.tables[u.table].name.clone();
                let alias = act
                    .aliases
                    .iter()
                    .find(|(s, _)| *s == u.slot)
                    .map_or(tn.as_str(), |(_, n)| n.as_str())
                    .to_string();
                let span = sel
                    .and_then(|s| s.joins.iter().find(|j| j.table.alias.name == alias))
                    .filter(|_| !u.sub)
                    .map_or(a.name.span, |j| j.table.alias.span);
                // Comment la table est atteinte : par `json_id`, par les
                // colonnes comparées à l'élément, par une jointure, ou par une
                // sous-requête.
                let step = query.steps.iter().find(|s| s.slot == u.slot);
                let by_id = writes::json_id_steps(query).iter().any(|(s, _)| *s == u.slot);
                let cols = step.map(ingest::element_cols).unwrap_or_default();
                let what = if u.sub {
                    format!("reads rows of `{tn}` in a subquery")
                } else if by_id {
                    format!("names rows of `{tn}` by `json_id`")
                } else if !cols.is_empty() {
                    let names: Vec<&str> = cols
                        .iter()
                        .map(|k| c.schema.tables[u.table].cols[*k].name.as_str())
                        .collect();
                    format!("names rows of `{tn}` by `{}`", names.join("`, `"))
                } else {
                    format!("joins rows of `{tn}`")
                };
                let msg = if public {
                    format!(
                        "action `{}` is `public`: it {what} (alias `{alias}`), which cannot be tied to a user",
                        a.name.name
                    )
                } else {
                    format!(
                        "action `{}` {what} that are not tied to the user (alias `{alias}`)",
                        a.name.name
                    )
                };
                // Un `exists` sur une table d'appartenance dont une colonne
                // n'est pas de confiance : nommer l'écriture qui l'écarte.
                let (note, first) = if public {
                    (String::new(), String::new())
                } else {
                    let culprits = trust.culprits(&c.schema, |t| {
                        !ingest::untied(&c.schema, query, false, t, &act.policy)
                            .iter()
                            .any(|v| v.slot == u.slot && v.sub == u.sub)
                    });
                    trust.note(&c.schema, &culprits).unwrap_or_default()
                };
                let msg = format!("{msg}{note}");
                let fix = ingest::fix(
                    &c.schema,
                    &ingest::FixCtx {
                        action: &a.name.name,
                        table: u.table,
                        alias: &alias,
                        has_where: if u.sub { None } else { sel.map(|s| s.where_.is_some()) },
                        public,
                        rule: rule_text,
                        unscoped,
                    },
                );
                c.err("E0409", span, msg, format!("{first}{fix}"));
                covered = false;
            }
        }
    }
    // Ligne déposée dans un conteneur gardé (rapport n° 37) : un `insert`,
    // ou un `update` (`set` d'un `do update` compris) qui déplace une ligne,
    // met une valeur non sûre pour `D` dans `M.c`, quand une lecture range
    // les lignes de `M` par `c` derrière une règle. Seule issue sans
    // contrôler la valeur : `unscoped (D)`.
    for dep in trust.deposits(&a.name.name) {
        let Some(d) = authority::guarded_domain(&c.schema, dep.table, dep.col) else {
            continue;
        };
        let Some(g) = guards.iter().find(|g| g.table == dep.table && g.col == dep.col) else {
            continue;
        };
        if let Some(i) = unscoped.iter().position(|t| *t == d) {
            used[i] = true;
            continue;
        }
        // Une conséquence d'une colonne écartée par un autre dépôt refusé :
        // seule la cause est nommée.
        if !dep.root
            && trust.causes_flagged(dep.deps, |t, col| {
                authority::guarded_domain(&c.schema, t, col).is_some()
                    && guards.iter().any(|g| g.table == t && g.col == col)
            })
        {
            continue;
        }
        if let Some((role, why, fix)) = writes::policy_unproven(&c.schema, &act.policy, trust) {
            c.role_misses.push(compile::RoleMiss {
                role,
                why,
                fix,
                span: a.name.span,
                action: a.name.name.clone(),
            });
            covered = false;
            continue;
        }
        let (msg, fix) = deposit_error(c, &a.name.name, act, rule_text, d, &dep, g, trust);
        c.err("E0305", a.name.span, msg, fix);
        covered = false;
    }
    if act.policy != Policy::Operator {
        // Pas de dérogation de précaution : chacune répond à une écriture
        // que la règle ne couvre pas.
        // Banc n° 3 : le message dit quoi écrire, mot pour mot ; le détail
        // des cas qui demandent la dérogation est dans `lingot://ref/acces`.
        let kept: Vec<&str> = exempt
            .iter()
            .zip(&used)
            .filter(|(_, u)| **u)
            .map(|(e, _)| c.schema.tables[e.0].name.as_str())
            .collect();
        let line = if kept.is_empty() {
            format!("policy {}: {rule_text};", a.name.name)
        } else {
            format!("policy {}: {rule_text} unscoped ({});", a.name.name, kept.join(", "))
        };
        let by_role = writes::policy_global(&c.schema, &act.policy, trust)
            || !writes::global_roles(&c.schema, &act.policy, trust).is_empty();
        for (e, used) in exempt.iter().zip(&used) {
            if !used {
                let tn = c.schema.tables[e.0].name.clone();
                // Rendue inutile par un rôle global prouvé : une note. Une
                // application écrite avant le 12 décembre 2026 compile sans
                // changement ; la dérogation reste listée par `lingot access`.
                if by_role {
                    c.role_notes.push(format!(
                        "action `{}` declares `unscoped ({tn})`, but a proven global role now covers its writes on `{tn}`: write `{line}`; left there, the exemption stays listed under `review first` by `lingot access`",
                        a.name.name
                    ));
                    continue;
                }
                c.err(
                    "E0305",
                    e.1,
                    format!(
                        "`unscoped` names `{tn}`, but the policy of action `{}` already covers every write it makes on `{tn}`: there is nothing to exempt",
                        a.name.name
                    ),
                    format!(
                        "remove it from `unscoped`: write `{line}` (an exemption only answers a write the policy leaves uncontrolled; cases: `lingot://ref/acces`)"
                    ),
                );
                covered = false;
            }
        }
    }
    covered
}

/// Message et correction d'un `insert` qui dépose une ligne dans un
/// conteneur gardé (rapport n° 37). La correction contrôle la valeur comme
/// le fait la lecture qui garde le conteneur (sa règle, le paramètre
/// renommé), ajoutée à la règle de l'action ; sinon par la colonne de
/// propriétaire du conteneur ; sinon celle de l'écriture elle-même. Puis la
/// dérogation `unscoped (D)`.
#[allow(clippy::too_many_arguments)]
fn deposit_error(
    c: &Compiler,
    an: &str,
    act: &Action,
    rule_text: &str,
    d: usize,
    dep: &authority::Deposit,
    g: &authority::Guard,
    trust: &authority::Trust,
) -> (String, String) {
    let schema = &c.schema;
    let mn = &schema.tables[dep.table].name;
    let cn = &schema.tables[dep.table].cols[dep.col].name;
    let dn = &schema.tables[d].name;
    let account = d == TABLE_AUTH_USER;
    // Une ligne nouvelle « atterrit » ; une ligne existante (`update`, `set`
    // d'un `do update`) est déplacée.
    let (lands, into) = if dep.moved { ("move", "into") } else { ("land", "in") };
    let shows = if account {
        format!(
            "{} keeps the rows of `{mn}` of an account for that account alone (by `{mn}.{cn}`, under its policy `{}`): the row would {lands} among another user's rows",
            g.by, g.rule
        )
    } else {
        format!(
            "{} keeps the rows of `{mn}` of a row of `{dn}` behind its policy `{}` (by `{mn}.{cn}`): the row would {lands} {into} a row of `{dn}` of another user, among rows only the users that policy proves may see",
            g.by, g.rule
        )
    };
    let (note, first) = if dep.root {
        (String::new(), String::new())
    } else {
        trust.note(schema, dep.deps).unwrap_or_default()
    };
    let msg = format!("{}, and {shows}{note}", dep.text);
    let with_unscoped = |rule: String| {
        if act.unscoped.is_empty() {
            rule
        } else {
            let names: Vec<&str> = act.unscoped.iter().map(|t| schema.tables[*t].name.as_str()).collect();
            format!("{rule} unscoped ({})", names.join(", "))
        }
    };
    let control = match (dep.param, account) {
        (Some(p), false) => {
            let renamed = g
                .param
                .as_deref()
                .filter(|q| g.rule_params.len() == 1 && g.rule_params[0] == *q)
                .map(|q| rename_param(&g.rule, q, p));
            let cand = renamed.or_else(|| {
                writes::owner_col(schema, d)
                    .map(|o| format!("exists (select 1 from {dn} x where x.id = :{p} and x.{o} = session.user_id)"))
            });
            match cand {
                Some(cand) => {
                    let rule = match act.policy {
                        Policy::Expr(_) if rule_text.contains(" or ") => format!("({rule_text}) and {cand}"),
                        Policy::Expr(_) => format!("{rule_text} and {cand}"),
                        _ => cand,
                    };
                    format!(
                        "in action `{an}`, control `:{p}` for `{dn}` as {} does: `policy {an}: {};`",
                        g.by,
                        with_unscoped(rule)
                    )
                }
                None => dep.fix.to_string(),
            }
        }
        _ => dep.fix.to_string(),
    };
    let escape = if act.policy == Policy::Operator {
        None
    } else if account {
        Some(format!(
            "if any user may give such a row to any account, say so: `policy {an}: {};` (listed by `lingot access` under `review first`): you then answer yourself for what lands there",
            writes::unscoped_with(schema, rule_text, &act.unscoped, d)
        ))
    } else if dep.moved {
        Some(format!(
            "if any user may move rows of `{mn}` into any row of `{dn}`, say so: `policy {an}: {};` (listed by `lingot access` under `review first`): you then answer yourself for what lands there",
            writes::unscoped_with(schema, rule_text, &act.unscoped, d)
        ))
    } else {
        Some(format!(
            "if any user may put rows into `{mn}` of any row of `{dn}` (a request to join, an inbox), say so: `policy {an}: {};` (listed by `lingot access` under `review first`): you then answer yourself for what lands there",
            writes::unscoped_with(schema, rule_text, &act.unscoped, d)
        ))
    };
    // Une écriture qui n'est non sûre que parce qu'une autre colonne est
    // écartée : la correction ne vise que la cause (rapport n° 35, M3).
    let fix = match (dep.root, escape) {
        (false, Some(e)) if !first.is_empty() => format!("{first}{e}"),
        (false, None) if !first.is_empty() => first.trim_end_matches("; or ").to_string(),
        (_, Some(e)) => format!("{first}{control}; or {e}"),
        (_, None) => format!("{first}{control}"),
    };
    (msg, fix)
}

/// Le texte d'une règle où le paramètre `:from` devient `:to`.
pub(crate) fn rename_param(rule: &str, from: &str, to: &str) -> String {
    let pat = format!(":{from}");
    let mut out = String::new();
    let mut rest = rule;
    while let Some(i) = rest.find(&pat) {
        let after = &rest[i + pat.len()..];
        out.push_str(&rest[..i]);
        if after.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_') {
            out.push_str(&pat);
        } else {
            out.push(':');
            out.push_str(to);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Le champ fautif de chaque code d'erreur d'une action (`Action::fields`) :
/// un `check` qui ne lit qu'un paramètre ; une contrainte `unique` dont une
/// seule colonne, hors références, reçoit un paramètre ; l'adresse ou le mot
/// de passe des appels `auth_*`. Un code que deux instructions attribuent à
/// deux champs différents, ou à aucun, n'a pas de champ.
fn error_fields(schema: &Schema, stmts: &[CStmt], auth: &AuthCalls, nparams: usize) -> Vec<(String, usize)> {
    // Le seul paramètre que lit une expression : `Some(None)` si elle n'en
    // lit aucun, `None` si elle en lit plusieurs ou lit une variable `let`.
    let single = |e: &CExpr| -> Option<Option<usize>> {
        let mut found: Option<usize> = None;
        let mut many = false;
        compile::visit_expr(e, &mut |x| {
            if let CExpr::Param(i) = x {
                if *i >= nparams || found.is_some_and(|f| f != *i) {
                    many = true;
                }
                found = Some(*i);
            }
        });
        (!many).then_some(found)
    };
    let mut seen: Vec<(String, Option<usize>)> = Vec::new();
    let mut note = |code: &str, p: Option<usize>| match seen.iter_mut().find(|s| s.0 == code) {
        Some(s) if s.1 != p => s.1 = None,
        Some(_) => {}
        None => seen.push((code.to_string(), p)),
    };
    // Le champ d'une contrainte `unique` : les colonnes qu'écrit
    // l'instruction, hors références, reçoivent un seul paramètre.
    // Le champ d'une contrainte `unique` : les colonnes qu'écrit
    // l'instruction, hors références, reçoivent un seul paramètre.
    fn unique_field<'e>(
        t: &TableDef,
        cols: &[KeyCol],
        value: &dyn Fn(usize) -> Option<&'e CExpr>,
        single: &dyn Fn(&CExpr) -> Option<Option<usize>>,
    ) -> Option<usize> {
        let mut field = None;
        for k in cols {
            if t.cols[k.col].references.is_some() || t.cols[k.col].ty == ColType::Id {
                continue;
            }
            let Some(e) = value(k.col) else { continue };
            match single(e) {
                None => return None,
                Some(None) => {}
                Some(Some(p)) if field.is_some_and(|f| f != p) => return None,
                Some(Some(p)) => field = Some(p),
            }
        }
        field
    }
    for s in stmts {
        match s {
            // `invalid_param` se nomme à la lecture des champs.
            CStmt::Check { code, .. } if code == "invalid_param" => {}
            CStmt::Check { cond, code } => note(code, single(cond).flatten()),
            CStmt::InsertValues {
                table,
                values,
                on_conflict_nothing: false,
                upsert,
                ..
            } => {
                let t = &schema.tables[*table];
                let value = |c: usize| match values.get(c) {
                    Some(InsertValue::Expr(e)) => Some(e),
                    _ => None,
                };
                for (ii, idx) in t.indexes.iter().enumerate() {
                    if idx.unique && upsert.as_ref().is_none_or(|u| u.index != ii) {
                        note("unique_violation", unique_field(t, &idx.cols, &value, &single));
                    }
                }
            }
            CStmt::Update { table, sets, .. } => {
                let t = &schema.tables[*table];
                let value = |c: usize| sets.iter().find(|s| s.0 == c).map(|s| &s.1);
                for idx in t.indexes.iter().filter(|i| i.unique) {
                    if idx.cols.iter().any(|k| value(k.col).is_some()) {
                        note("unique_violation", unique_field(t, &idx.cols, &value, &single));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some((email, password)) = auth.signup {
        for code in ["email_invalid", "email_taken"] {
            note(code, Some(email));
        }
        note("password_too_short", Some(password));
    }
    if let Some(password) = auth.set_password {
        note("password_too_short", Some(password));
    }
    seen.into_iter()
        .filter_map(|(code, p)| Some((code, p.filter(|p| *p < nparams)?)))
        .collect()
}

/// `[uploads] max_request_bytes` reste une borne dure (rapport n° 45) : le
/// corps d'un formulaire dont une action réduit une image
/// (`file as image(n)`) doit y tenir entier, chaque fichier à sa taille
/// admise (`max_image_input_bytes` pour une image, `max_file_bytes` sinon)
/// plus 64 Kio pour les autres champs. Sinon E0130, sur la clé fautive de
/// `lingot.toml`, avec la valeur qui convient.
fn request_bound_holds_images(
    c: &mut Compiler,
    cfg: &Config,
    actions: &[Option<ir::Action>],
    toml: Option<&str>,
    toml_file: u32,
) {
    let Some((a, need)) = actions
        .iter()
        .flatten()
        .filter(|a| !a.images.is_empty())
        .map(|a| {
            let files: usize = (0..a.params.len())
                .filter(|&i| a.params[i].ty == ColType::File)
                .map(|i| {
                    if a.image_side(i).is_some() {
                        cfg.max_image_input_bytes
                    } else {
                        cfg.max_file_bytes
                    }
                })
                .sum();
            (a, files + MULTIPART_SLACK_BYTES)
        })
        .max_by_key(|(_, need)| *need)
    else {
        return;
    };
    if need <= cfg.max_request_bytes {
        return;
    }
    let line = toml
        .and_then(|t| {
            let key = |k: &str| t.lines().position(|l| l.trim_start().starts_with(k));
            key("max_request_bytes")
                .or_else(|| key("max_image_input_bytes"))
                .or_else(|| key("[uploads]"))
        })
        .map_or(1, |n| n as u32 + 1);
    let mib = need.div_ceil(1 << 20);
    let fix = if mib << 20 <= REQUEST_LIMIT_BYTES {
        format!(
            "in `[uploads]`, write `max_request_bytes = {}` ({mib} MiB), or lower `max_image_input_bytes`",
            mib << 20
        )
    } else {
        format!(
            "lower `max_image_input_bytes` in `[uploads]` so that the files of `{}` and 65536 bytes fit in `max_request_bytes` (at most {REQUEST_LIMIT_BYTES})",
            a.name
        )
    };
    c.err(
        "E0130",
        Span::new(toml_file, line, 1),
        format!(
            "action `{}` receives up to {need} bytes (its files at their limits, with `max_image_input_bytes` = {} for an image, and 65536 bytes of other fields), more than `max_request_bytes` = {}: the hard bound of a form body",
            a.name, cfg.max_image_input_bytes, cfg.max_request_bytes
        ),
        fix,
    );
}

/// 13 décembre 2026 : une action qui remplit une colonne `text` relevée
/// (`max_bytes`) reçoit un corps plus large que 64 Kio (`Action::body_bytes`,
/// plus ses fichiers à leurs limites). `[uploads] max_request_bytes` reste la
/// borne dure de tout corps : s'il ne tient pas ce corps, la valeur que la
/// colonne admet serait refusée en chemin. E0130, sur la clé, avec la valeur
/// qui convient.
fn request_bound_holds_texts(
    c: &mut Compiler,
    cfg: &Config,
    actions: &[Option<ir::Action>],
    toml: Option<&str>,
    toml_file: u32,
) {
    let schema = &c.schema;
    let Some((a, room, need)) = actions
        .iter()
        .flatten()
        .filter_map(|a| {
            let room = a.text_room(schema);
            if room == 0 {
                return None;
            }
            let files: usize = (0..a.params.len())
                .filter(|&i| a.params[i].ty == ColType::File)
                .map(|i| {
                    if a.image_side(i).is_some() {
                        cfg.max_image_input_bytes
                    } else {
                        cfg.max_file_bytes
                    }
                })
                .sum();
            Some((a, room, files.saturating_add(a.body_bytes(schema))))
        })
        // La première action au plus grand corps : l'erreur nomme celle que
        // l'auteur a écrite d'abord.
        .reduce(|best, x| if x.2 > best.2 { x } else { best })
    else {
        return;
    };
    if need <= cfg.max_request_bytes {
        return;
    }
    let line = toml
        .and_then(|t| {
            let key = |k: &str| t.lines().position(|l| l.trim_start().starts_with(k));
            key("max_request_bytes").or_else(|| key("[uploads]"))
        })
        .map_or(1, |n| n as u32 + 1);
    let mib = need.div_ceil(1 << 20);
    let name = a.name.clone();
    c.err(
        "E0130",
        Span::new(toml_file, line, 1),
        format!(
            "action `{name}` fills `text` columns raised by `max_bytes` ({room} bytes) from its parameters: its request body goes up to {need} bytes (65536, three times those columns for the encoding of a form, and its files), more than `[uploads] max_request_bytes` = {}, the hard bound of a request body: a value the column admits would be refused on the way",
            cfg.max_request_bytes
        ),
        if mib << 20 <= REQUEST_LIMIT_BYTES {
            format!(
                "in `[uploads]`, write `max_request_bytes = {}` ({mib} MiB); or lower `max_bytes` on the column",
                mib << 20
            )
        } else {
            format!("lower `max_bytes` on the column, or `max_file_bytes`: a request body is at most {REQUEST_LIMIT_BYTES} bytes")
        },
    );
}

/// Un paramètre qu'un champ `type="password"` d'un gabarit envoie (ou d'un
/// `type` qui n'est pas littéral) est secret, quel que soit son nom : jamais
/// mis dans le cookie du message ni réécrit dans la page (E0505), jamais
/// écrit au journal.
fn password_fields_are_secret(actions: &mut [Option<ir::Action>], templates: &HashMap<String, (Template, u32)>) {
    for (t, _) in templates.values() {
        for form in &t.forms {
            let Some(a) = actions.iter_mut().flatten().find(|a| a.name == form.action) else {
                continue;
            };
            // Rapport n° 64, m17 : un code à usage unique de même.
            for f in form.fields.iter().filter(|f| f.password || f.otp) {
                if let Some(i) = a.params.iter().position(|p| p.name == f.name)
                    && !a.secrets.contains(&i)
                {
                    a.secrets.push(i);
                    a.secrets.sort_unstable();
                }
            }
        }
    }
}

/// E0218 : un mot de passe ne sort pas des appels `auth_*`. Il n'est lu
/// ailleurs que par `check length(:password) ...`. Rend vrai s'il y a une fuite.
fn secret_leaks(c: &mut Compiler, a: &ast::ActionDecl, policy: Option<&ast::PolicyDecl>, secrets: &[String]) -> bool {
    use ast::{InsertSource, Stmt};
    if secrets.is_empty() {
        return false;
    }
    // Usages relevés, et pour chacun : est-il dans un `check` ?
    struct Uses {
        list: Vec<(String, Span, bool)>,
        in_check: Vec<bool>,
    }
    impl Uses {
        fn expr(&mut self, e: &ast::Expr, check: bool) {
            compile::param_uses(e, &mut self.list);
            self.in_check.resize(self.list.len(), check);
        }
        fn select(&mut self, s: &ast::Select) {
            compile::select_param_uses(s, &mut self.list);
            self.in_check.resize(self.list.len(), false);
        }
    }
    let mut u = Uses {
        list: Vec::new(),
        in_check: Vec::new(),
    };
    if let Some(ast::PolicyDecl {
        rule: PolicyRule::Expr(e),
        ..
    }) = policy
    {
        u.expr(e, false);
    }
    for st in &a.body {
        match st {
            Stmt::Check { cond, .. } => u.expr(cond, true),
            Stmt::Insert(ins) => {
                match &ins.source {
                    InsertSource::Values(vals) => vals.iter().for_each(|v| u.expr(v, false)),
                    InsertSource::Select(sel) => u.select(sel),
                }
                if let Some(up) = &ins.upsert {
                    up.sets.iter().for_each(|(_, v)| u.expr(v, false));
                    up.cond.iter().for_each(|v| u.expr(v, false));
                }
            }
            Stmt::Let { select, .. } => u.select(select),
            // Dans un appel `auth_*`, seul le dernier argument est un mot de
            // passe : l'adresse et le compte sont lus comme toute valeur.
            Stmt::LetExpr { expr, .. } => match &expr.kind {
                ExprKind::Call { name, args, .. } if name == "auth_signup" || name == "auth_login" => {
                    args.iter().take(1).for_each(|v| u.expr(v, false))
                }
                _ => u.expr(expr, false),
            },
            // `auth_revoke_tokens` ne reçoit aucun mot de passe : ses deux
            // arguments sont lus.
            Stmt::Call { name, args, .. } => {
                let read = if name.name == "auth_revoke_tokens" {
                    args.len()
                } else {
                    1
                };
                args.iter().take(read).for_each(|v| u.expr(v, false))
            }
            Stmt::Update { sets, cond, .. } => {
                sets.iter().for_each(|(_, v)| u.expr(v, false));
                cond.iter().for_each(|v| u.expr(v, false));
            }
            Stmt::Delete { cond, .. } => cond.iter().for_each(|v| u.expr(v, false)),
            Stmt::Return { items, .. } => items.iter().for_each(|i| u.expr(&i.expr, false)),
            Stmt::Perform { args, .. } => args.iter().for_each(|(_, v)| u.expr(v, false)),
        }
    }
    let mut leak = false;
    for ((name, span, in_length), check) in u.list.into_iter().zip(u.in_check) {
        if secrets.contains(&name) && !(check && in_length) {
            c.err(
                "E0218",
                span,
                format!("parameter `:{name}` is a password: it is only passed to an `auth_*` call"),
                format!("pass `:{name}` as is, as the last argument of `auth_signup`, `auth_login` or `auth_set_password`, which hash it; its only other use is `check length(:{name}) >= 12 else 'code';`. A password is never stored, compared, returned or logged; a parameter that is not a password needs another name"),
            );
            leak = true;
        }
    }
    leak
}

fn builtin_actions(operator: bool) -> Vec<Action> {
    let text = |name: &str| ParamDef {
        name: name.to_string(),
        ty: ColType::Text,
        required: true,
        nullable: false,
        default: Value::Null,
    };
    let mk = |name: &str,
              params: Vec<ParamDef>,
              policy: Policy,
              b: Builtin,
              returns: Vec<(String, ColType)>,
              codes: &[&str]| Action {
        name: name.to_string(),
        params: params.clone(),
        nlets: 0,
        lets: Vec::new(),
        policy_text: match policy {
            Policy::Public => "public".into(),
            Policy::Operator => "operator".into(),
            _ => "authenticated".into(),
        },
        policy,
        limit: None,
        not_found: false,
        not_found_unless: None,
        absent: Vec::new(),
        absent_not_null: Vec::new(),
        stmts: Vec::new(),
        returns,
        builtin: Some(b),
        nslots: 0,
        error_codes: codes.iter().map(|s| s.to_string()).collect(),
        statuses: Vec::new(),
        auth: AuthCalls::default(),
        secrets: Vec::new(),
        unscoped: Vec::new(),
        aliases: Vec::new(),
        images: Vec::new(),
        // Adresse et mot de passe : les seuls champs qu'un code désigne.
        fields: codes
            .iter()
            .filter_map(|code| {
                let name = match *code {
                    "email_invalid" | "email_taken" => "email",
                    "password_too_short" => "password",
                    _ => return None,
                };
                Some((code.to_string(), params.iter().position(|p| p.name == name)?))
            })
            .collect(),
    };
    let mut out = vec![
        mk(
            "auth_signup",
            vec![text("email"), text("password")],
            Policy::Public,
            Builtin::Signup,
            vec![],
            &[
                "invalid_param",
                "email_invalid",
                "email_taken",
                "password_too_short",
                "rate_limited",
            ],
        ),
        mk(
            "auth_login",
            vec![text("email"), text("password")],
            Policy::Public,
            Builtin::Login,
            vec![],
            &["invalid_param", "invalid_credentials", "rate_limited"],
        ),
        mk("auth_logout", vec![], Policy::Public, Builtin::Logout, vec![], &[]),
        mk(
            "auth_create_token",
            vec![text("label")],
            Policy::Authenticated,
            Builtin::CreateToken,
            vec![("token".to_string(), ColType::Text)],
            &["invalid_param"],
        ),
        mk(
            "auth_revoke_tokens",
            // Sans libellé : tous les jetons du compte.
            vec![ParamDef {
                required: false,
                nullable: true,
                ..text("label")
            }],
            Policy::Authenticated,
            Builtin::RevokeTokens,
            vec![("revoked".to_string(), ColType::Int)],
            &["invalid_param"],
        ),
    ];
    if operator {
        // L'horloge de la source : mêmes valeurs rendues par les deux actions.
        let shape = || {
            vec![
                ("now".to_string(), ColType::Timestamp),
                ("fixed".to_string(), ColType::Bool),
            ]
        };
        let now = ParamDef {
            name: "now".to_string(),
            ty: ColType::Timestamp,
            required: false,
            nullable: true,
            default: Value::Null,
        };
        out.push(mk(
            "clock_set",
            vec![now],
            Policy::Operator,
            Builtin::ClockSet,
            shape(),
            &["invalid_param"],
        ));
        out.push(mk(
            "clock_read",
            vec![],
            Policy::Operator,
            Builtin::ClockRead,
            shape(),
            &[],
        ));
    }
    out
}

/// Vérifie les déclarations `migrate` contre les tables de la source : une
/// suppression nomme ce que la source n'a plus, un renommage va d'un nom
/// qu'elle n'a plus vers un nom qu'elle a. La base n'est pas consultée : une
/// déclaration déjà appliquée reste valide, et sera ignorée.
fn compile_migrations(c: &mut Compiler, decls: &[&ast::MigrateDecl]) -> Vec<Directive> {
    use ast::MigrateOp as Op;
    let mut out: Vec<Directive> = Vec::new();
    // Ce que chaque déclaration retire et ce qu'elle nomme à neuf.
    let mut sources: Vec<String> = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    // Noms qu'une déclaration quitte : un renommage peut y mener sans que la
    // source les déclare encore (`title` vers `name`, puis `name` vers `label`).
    let leaving: Vec<String> = decls
        .iter()
        .map(|m| match &m.op {
            Op::DropTable(t) | Op::RenameTable(t, _) => t.name.clone(),
            Op::DropColumn(t, col) | Op::RenameColumn(t, col, _) => format!("{}.{}", t.name, col.name),
        })
        .collect();
    for m in decls {
        let has_table = |c: &Compiler, t: &str| c.schema.table(t).is_some();
        let has_col = |c: &Compiler, t: &str, col: &str| {
            c.schema
                .table(t)
                .is_some_and(|ti| c.schema.tables[ti].col(col).is_some())
        };
        let (directive, source, target) = match &m.op {
            Op::DropTable(t) => (Directive::DropTable(t.name.clone()), t.name.clone(), None),
            Op::DropColumn(t, col) => (
                Directive::DropColumn(t.name.clone(), col.name.clone()),
                format!("{}.{}", t.name, col.name),
                None,
            ),
            Op::RenameTable(a, b) => (
                Directive::RenameTable(a.name.clone(), b.name.clone()),
                a.name.clone(),
                Some(b.name.clone()),
            ),
            Op::RenameColumn(t, a, b) => (
                Directive::RenameColumn(t.name.clone(), a.name.clone(), b.name.clone()),
                format!("{}.{}", t.name, a.name),
                Some(format!("{}.{}", t.name, b.name)),
            ),
        };
        let problem: Option<(Span, String, String)> = match &m.op {
            Op::DropTable(t) | Op::DropColumn(t, _) | Op::RenameTable(t, _) | Op::RenameColumn(t, _, _)
                if t.name == "auth_user" =>
            {
                Some((
                    t.span,
                    "the built-in table `auth_user` is neither dropped nor renamed, and keeps its columns".into(),
                    "remove this `migrate` declaration".into(),
                ))
            }
            Op::RenameTable(_, b) if b.name == "auth_user" => Some((
                b.span,
                "no table is renamed to the built-in table `auth_user`".into(),
                "remove this `migrate` declaration".into(),
            )),
            Op::DropTable(t) if has_table(c, &t.name) && lingot_store::schema::history_base(&t.name).is_some() => {
                let base = lingot_store::schema::history_base(&t.name).unwrap_or_default();
                Some((
                    t.span,
                    format!(
                        "`migrate drop table {}` but the table `{base}` still declares `with history`",
                        t.name
                    ),
                    format!(
                        "remove `with history` from `table {base}` to delete its history, or remove this `migrate` declaration"
                    ),
                ))
            }
            Op::DropTable(t) if has_table(c, &t.name) => Some((
                t.span,
                format!("`migrate drop table {0}` but the table `{0}` is still declared", t.name),
                format!(
                    "remove the declaration `table {} (...)` and what reads or writes it, or remove this `migrate` declaration",
                    t.name
                ),
            )),
            Op::DropColumn(t, _) | Op::RenameColumn(t, _, _) if !has_table(c, &t.name) => Some((
                t.span,
                format!("`migrate` names the table `{}`, which is not declared", t.name),
                format!(
                    "name the table as the source declares it now (after a rename: its new name); to delete a whole table, write `migrate drop table {};`",
                    t.name
                ),
            )),
            Op::DropColumn(t, col) if has_col(c, &t.name, &col.name) => Some((
                col.span,
                format!(
                    "`migrate drop column {0}.{1}` but the table `{0}` still declares the column `{1}`",
                    t.name, col.name
                ),
                format!(
                    "remove the column `{}` from `table {}`, or remove this `migrate` declaration",
                    col.name, t.name
                ),
            )),
            Op::RenameTable(a, b) if !has_table(c, &b.name) && !leaving.contains(&b.name) => Some((
                b.span,
                format!(
                    "`migrate rename table {} to {1}` but the table `{1}` is not declared",
                    a.name, b.name
                ),
                format!(
                    "declare the table under its new name, `table {} (...)`, or remove this `migrate` declaration",
                    b.name
                ),
            )),
            Op::RenameTable(a, b) if has_table(c, &a.name) => Some((
                a.span,
                format!(
                    "`migrate rename table {0} to {1}` but the table `{0}` is still declared",
                    a.name, b.name
                ),
                format!(
                    "a renamed table is declared once, under its new name: remove `table {} (...)`, or remove this `migrate` declaration",
                    a.name
                ),
            )),
            Op::RenameColumn(t, a, b)
                if !has_col(c, &t.name, &b.name) && !leaving.contains(&format!("{}.{}", t.name, b.name)) =>
            {
                Some((
                    b.span,
                    format!(
                        "`migrate rename column {0}.{1} to {2}` but the table `{0}` has no column `{2}`",
                        t.name, a.name, b.name
                    ),
                    format!(
                        "declare the column under its new name `{}` in `table {}`, or remove this `migrate` declaration",
                        b.name, t.name
                    ),
                ))
            }
            Op::RenameColumn(t, a, b) if has_col(c, &t.name, &a.name) => Some((
                a.span,
                format!(
                    "`migrate rename column {0}.{1} to {2}` but the table `{0}` still declares the column `{1}`",
                    t.name, a.name, b.name
                ),
                format!(
                    "a renamed column is declared once, under its new name: remove `{}` from `table {}`, or remove this `migrate` declaration",
                    a.name, t.name
                ),
            )),
            _ => None,
        };
        if let Some((span, msg, fix)) = problem {
            c.err("E0701", span, msg, fix);
            continue;
        }
        if sources.contains(&source) || target.as_ref().is_some_and(|t| targets.contains(t)) {
            c.err(
                "E0701",
                m.span,
                format!("`{directive}` repeats or contradicts an earlier `migrate` declaration"),
                "keep one `migrate` declaration per dropped or renamed table or column",
            );
            continue;
        }
        sources.push(source);
        targets.extend(target);
        out.push(directive);
    }
    out
}

/// Les mots d'un contrôle d'action lancée sans utilisateur : par un
/// `schedule`, ou par le `then` ou le `else` d'un effet.
pub(crate) struct Unattended {
    pub code: &'static str,
    /// « scheduled action », « effect target ».
    pub subject: &'static str,
    /// « a schedule », « an effect ».
    pub runner: &'static str,
    /// « schedule », « call ».
    pub verb: &'static str,
    /// « scheduled », « called by an effect ».
    pub done: &'static str,
}

const SCHEDULE_RULES: Unattended = Unattended {
    code: "E0604",
    subject: "scheduled action",
    runner: "a schedule",
    verb: "schedule",
    done: "scheduled",
};

/// Une action que le serveur lance seul : déclarée par l'application, de
/// règle `operator`, sans appel `auth_*` ni paramètre `file`. Rend son indice,
/// et faux si un contrôle a échoué ; `None` si elle n'est pas utilisable du
/// tout (inconnue, intégrée, ou prenant un fichier).
pub(crate) fn unattended_action(
    c: &mut Compiler,
    w: &Unattended,
    id: &ast::Ident,
    views: &[Option<View>],
    actions: &[Option<Action>],
) -> Option<(usize, bool)> {
    let name = &id.name;
    let mut ok = true;
    let Some(ai) = actions.iter().position(|a| a.as_ref().is_some_and(|a| a.name == *name)) else {
        if views.iter().flatten().any(|v| v.name == *name) {
            c.err(
                w.code,
                id.span,
                format!("`{name}` is a view: {} runs an action", w.runner),
                format!("{} an action whose policy is `operator`", w.verb),
            );
        } else if CLOCK_ACTIONS.contains(&name.as_str()) {
            c.err(
                w.code,
                id.span,
                format!("built-in action `{name}` cannot be {}", w.done),
                format!("{} an action declared by the application", w.verb),
            );
        } else if !actions.iter().any(|a| a.is_none()) {
            let mut names: Vec<&str> = actions
                .iter()
                .flatten()
                .filter(|a| a.builtin.is_none())
                .map(|a| a.name.as_str())
                .collect();
            names.sort();
            c.err(
                "E0211",
                id.span,
                format!("unknown action `{name}`"),
                if names.is_empty() {
                    "declare the action first".to_string()
                } else {
                    format!("declared actions: {}", names.join(", "))
                },
            );
        }
        return None;
    };
    let action = actions[ai].as_ref()?;
    if action.builtin.is_some() {
        c.err(
            w.code,
            id.span,
            format!("built-in action `{name}` cannot be {}", w.done),
            format!("{} an action declared by the application", w.verb),
        );
        return None;
    }
    if !action.auth.is_empty() {
        c.err(
            w.code,
            id.span,
            format!(
                "{} `{name}` calls `{}`: {} has no {} to give",
                w.subject,
                action.auth.names().join("`, `"),
                w.runner,
                if action.auth.takes_password() {
                    "password"
                } else {
                    "account"
                }
            ),
            format!(
                "{} an action without `auth_*` calls; accounts and passwords change in actions that a form or a route calls",
                w.verb
            ),
        );
        ok = false;
    }
    if action.policy != Policy::Operator {
        c.err(
            w.code,
            id.span,
            format!(
                "{} `{name}` has the policy `{}`: {} runs without a user",
                w.subject, action.policy_text, w.runner
            ),
            format!("write `policy {name}: operator;`"),
        );
        ok = false;
    }
    if action.file_params() > 0 {
        c.err(
            w.code,
            id.span,
            format!(
                "{} `{name}` takes a `file`: {} has no file to send",
                w.subject, w.runner
            ),
            format!(
                "{} an action without a `file` parameter; a file only comes from a `lingot-action` form",
                w.verb
            ),
        );
        return None;
    }
    Some((ai, ok))
}

/// Vérifie les déclarations `schedule` : une action `operator` de
/// l'application, sans paramètre obligatoire, planifiée une seule fois, à un
/// intervalle d'une seconde à un jour.
fn compile_schedules(
    c: &mut Compiler,
    decls: &[&ast::ScheduleDecl],
    views: &[Option<View>],
    actions: &[Option<Action>],
) -> Vec<Schedule> {
    let mut out: Vec<Schedule> = Vec::new();
    for s in decls {
        let name = &s.action.name;
        let mut ok = true;
        if !(SCHEDULE_MIN_MICROS..=SCHEDULE_MAX_MICROS).contains(&s.micros) {
            c.err(
                "E0604",
                s.span,
                format!("schedule interval '{}' is out of range", s.text),
                "use an interval from `interval '1 second'` to `interval '1 day'`",
            );
            ok = false;
        }
        let Some((ai, fit)) = unattended_action(c, &SCHEDULE_RULES, &s.action, views, actions) else {
            continue;
        };
        ok &= fit;
        let Some(action) = actions[ai].as_ref() else { continue };
        if let Some(p) = action.params.iter().find(|p| p.required) {
            c.err(
                "E0604",
                s.action.span,
                format!(
                    "scheduled action `{name}` has the required parameter `{}`: a schedule passes no argument",
                    p.name
                ),
                format!(
                    "give every parameter a default, for example `{} <type> = null`, or remove it",
                    p.name
                ),
            );
            ok = false;
        }
        if out.iter().any(|x| x.action == ai) {
            c.err(
                "E0604",
                s.action.span,
                format!("action `{name}` is scheduled twice"),
                "keep one `schedule` per action",
            );
            ok = false;
        }
        if ok {
            out.push(Schedule {
                action: ai,
                every_micros: s.micros,
            });
        }
    }
    out
}

/// Vrai si une règle dépend de `session.user_id`. Un `case` en dépend quand
/// chacune de ses branches en dépend ; un `else` absent ou `false` refuse
/// tout le monde et ne retire rien.
fn on_user(e: &CExpr) -> bool {
    match e {
        // Issue #5 : le navigateur est un appelant comme le compte.
        CExpr::SessionUser | CExpr::SessionVisitor => true,
        CExpr::Case(whens, els) => {
            !whens.is_empty()
                && whens.iter().all(|(_, v)| on_user(v))
                && (on_user(els) || matches!(**els, CExpr::Const(Value::Null | Value::Bool(false))))
        }
        _ => compile::any_child(e, &on_user, &|q| compile::each_query_cond(q, &on_user)),
    }
}

/// Suite d'une correction E0402 : la borne d'une vue se relève par
/// `[server] max_view_rows` (28 décembre 2026) quand la valeur demandée tient
/// sous le plafond.
fn raise_rows(most: u64, wanted: u64) -> String {
    if wanted > most && wanted <= ir::MAX_VIEW_ROWS_CEILING {
        format!(
            ", or raise the bound in `lingot.toml`: `[server] max_view_rows = {wanted}` (every read of the view may then send that many rows)"
        )
    } else {
        String::new()
    }
}
