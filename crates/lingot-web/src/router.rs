//! Routeur : un arbre de segments construit au démarrage. Un segment
//! littéral l'emporte sur un segment paramètre.

use lingot_check::ir::{ApiSeg, Method, Program, Seg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Page(usize),
    /// Formulaire : `POST /_action/<nom>`.
    Form(usize),
    Api(usize),
    /// Fichier de `static/` : `GET /static/<nom>`.
    Static(usize),
    /// Fichier de `public/`, ou le sitemap produit par Lingot, servi à la
    /// racine (9 décembre 2026) : `GET /robots.txt`.
    Public(usize),
    /// `GET /sitemap.xml` fait à la demande (30 décembre 2026) : une page
    /// au moins déclare `sitemap <vue>`.
    Sitemap,
    /// Feuille de style d'une application `[ui]` :
    /// `GET /_lingot/ui/<empreinte>.css`.
    Stylesheet,
    /// Feuille d'un autre thème offert (`[ui] themes`, tranche 4) :
    /// `GET /_lingot/ui/<empreinte>.css`.
    ThemeSheet(usize),
    /// Choix du thème `i` de `Stylesheet::offered` (tranche 4) :
    /// `GET /_lingot/theme/<nom>`.
    Theme(usize),
    /// Module d'un composant `[ui]` (tranche 2) :
    /// `GET /_lingot/ui/<nom>.<empreinte>.js`.
    UiScript(usize),
    /// Aperçu d'un champ Markdown (interface riche, tranche 2, 10 décembre
    /// 2026) : `POST /_lingot/ui/markdown`, le texte rendu comme par
    /// `{{markdown x}}`. Seulement si une page a un `textarea markdown`.
    MarkdownPreview,
    /// Recherche d'un champ `ui="reference <vue>"` (interface riche,
    /// tranche 3, 10 décembre 2026) : `GET /_lingot/ui/reference/<vue>?q=`,
    /// la vue de rang `i` sous sa règle. Seulement si un gabarit la nomme.
    Reference(usize),
    /// Fichier téléversé : route d'un `download`.
    Download(usize),
    Health,
    /// Mode `dev` : état du dernier rechargement.
    DevStatus,
    /// `POST /_lingot/dev/try/<action>` : essai d'une action, mode `dev`.
    DevTry,
    /// File des appels sortants, pour l'opérateur : `GET /_lingot/jobs`.
    Jobs,
    /// L'opérateur clôt un travail par lots et les suivants de son
    /// exécution : `DELETE /_lingot/jobs/batches/{id}`.
    BatchCancel,
    /// L'opérateur clôt les travaux par lots d'un compte :
    /// `DELETE /_lingot/jobs/batches?user={id}`.
    BatchesCancel,
    /// Tableau de bord de la supervision : `GET /_lingot/monitor`.
    Monitor,
    /// L'échange d'un ticket contre le cookie du tableau de bord :
    /// `POST /_lingot/monitor` (formulaire, champ `ticket`).
    MonitorRedeem,
    /// Ses mesures en JSON : `GET /_lingot/monitor/json`, et
    /// `GET /_lingot/monitor.json` (l'ancien chemin, que le cookie
    /// `Path=/_lingot/monitor` ne couvre pas : l'en-tête de l'opérateur).
    MonitorJson,
    /// Son journal : `GET /_lingot/monitor/logs`.
    MonitorLogs,
    /// Connexion par le fournisseur d'identité `i` de `[oidc.<nom>]` :
    /// `GET /_lingot/oidc/<nom>/start`.
    OidcStart(usize),
    /// Retour du fournisseur : `GET /_lingot/oidc/<nom>/callback`.
    OidcCallback(usize),
    /// Choix de la langue `i` de `[i18n] languages` :
    /// `GET /_lingot/lang/<code>`.
    Lang(usize),
}

#[derive(Default)]
struct Node {
    lits: Vec<(String, Node)>,
    param: Option<Box<Node>>,
    /// Une cible par méthode, dans l'ordre de `Method::ALL`.
    routes: [Option<Target>; 5],
    /// Méthodes réservées à l'opérateur (un bit par méthode).
    hidden: u8,
}

fn slot(m: Method) -> usize {
    match m {
        Method::Get => 0,
        Method::Post => 1,
        Method::Put => 2,
        Method::Delete => 3,
        Method::Patch => 4,
    }
}

/// Valeur de l'en-tête `Allow` pour un ensemble de méthodes (`HEAD` suit
/// `GET`).
pub fn allow(mask: u8) -> String {
    let names = ["GET, HEAD", "POST", "PUT", "DELETE", "PATCH"];
    let list: Vec<&str> = (0..5).filter(|i| mask & (1 << i) != 0).map(|i| names[i]).collect();
    list.join(", ")
}

#[derive(Default)]
pub struct Router {
    root: Node,
}

pub enum Found<'a> {
    /// La cible et les segments paramètres, dans l'ordre du chemin.
    Hit(Target, Vec<&'a str>),
    /// Le chemin existe, pas avec cette méthode. `open` : les méthodes que
    /// tout le monde peut connaître ; `all` : avec celles de l'opérateur.
    WrongMethod {
        open: u8,
        all: u8,
    },
    None,
}

impl Router {
    pub fn new(p: &Program) -> Router {
        let mut r = Router::default();
        for (i, page) in p.pages.iter().enumerate() {
            let segs: Vec<Option<&str>> = page
                .segs
                .iter()
                .map(|s| match s {
                    Seg::Lit(l) => Some(l.as_str()),
                    Seg::Param(_) => None,
                })
                .collect();
            r.add(&segs, Method::Get, false, Target::Page(i));
        }
        // Une vue suivante d'un `or` n'a pas de route à elle.
        for (i, d) in p.downloads.iter().enumerate().filter(|(_, d)| !d.alt) {
            let segs: Vec<Option<&str>> = d
                .segs
                .iter()
                .map(|s| match s {
                    Seg::Lit(l) => Some(l.as_str()),
                    Seg::Param(_) => None,
                })
                .collect();
            r.add(&segs, Method::Get, false, Target::Download(i));
        }
        // Une action se poste par formulaire si un gabarit porte ce
        // formulaire, et seulement alors (`Program::form_routes`).
        let posted = p.form_routes();
        for (i, a) in p.actions.iter().enumerate() {
            if posted[i] {
                r.add(
                    &[Some("_action"), Some(a.name.as_str())],
                    Method::Post,
                    false,
                    Target::Form(i),
                );
            }
        }
        for (i, api) in p.apis.iter().enumerate() {
            let segs: Vec<Option<&str>> = api
                .segs
                .iter()
                .map(|s| match s {
                    ApiSeg::Lit(l) => Some(l.as_str()),
                    ApiSeg::Param(_) => None,
                })
                .collect();
            r.add(&segs, api.method, api.operator, Target::Api(i));
        }
        for (i, f) in p.statics.iter().enumerate() {
            r.add(
                &[Some("static"), Some(f.name.as_str())],
                Method::Get,
                false,
                Target::Static(i),
            );
        }
        for (i, f) in p.publics.iter().enumerate() {
            let segs: Vec<Option<&str>> = f.name.split('/').map(Some).collect();
            r.add(&segs, Method::Get, false, Target::Public(i));
        }
        if p.sitemap.is_some() {
            r.add(&[Some("sitemap.xml")], Method::Get, false, Target::Sitemap);
        }
        if let Some(sheet) = &p.stylesheet
            && let Some(name) = sheet.path.strip_prefix("/_lingot/ui/")
        {
            r.add(
                &[Some("_lingot"), Some("ui"), Some(name)],
                Method::Get,
                false,
                Target::Stylesheet,
            );
        }
        if let Some(sheet) = &p.stylesheet
            && !sheet.themes.is_empty()
        {
            for (i, t) in sheet.themes.iter().enumerate() {
                if let Some(name) = t.path.strip_prefix("/_lingot/ui/") {
                    r.add(
                        &[Some("_lingot"), Some("ui"), Some(name)],
                        Method::Get,
                        false,
                        Target::ThemeSheet(i),
                    );
                }
            }
            for (i, name) in sheet.offered().enumerate() {
                r.add(
                    &[Some("_lingot"), Some("theme"), Some(name)],
                    Method::Get,
                    false,
                    Target::Theme(i),
                );
            }
        }
        // Modules des composants, bibliothèques embarquées, chargeur et
        // modules client (10 décembre 2026) : chacun sous son adresse à
        // empreinte.
        for (i, s) in p.scripts().enumerate() {
            let segs: Vec<Option<&str>> = s.path.trim_start_matches('/').split('/').map(Some).collect();
            r.add(&segs, Method::Get, false, Target::UiScript(i));
        }
        if p.stylesheet
            .iter()
            .flat_map(|s| s.scripts.iter())
            .any(|s| s.name == "markdown")
        {
            r.add(
                &[Some("_lingot"), Some("ui"), Some("markdown")],
                Method::Post,
                false,
                Target::MarkdownPreview,
            );
        }
        for &v in &p.references {
            r.add(
                &[
                    Some("_lingot"),
                    Some("ui"),
                    Some("reference"),
                    Some(p.views[v].name.as_str()),
                ],
                Method::Get,
                false,
                Target::Reference(v),
            );
        }
        r.add(&[Some("_lingot"), Some("health")], Method::Get, false, Target::Health);
        r.add(
            &[Some("_lingot"), Some("dev"), Some("status")],
            Method::Get,
            false,
            Target::DevStatus,
        );
        r.add(
            &[Some("_lingot"), Some("dev"), Some("try"), None],
            Method::Post,
            true,
            Target::DevTry,
        );
        for (i, o) in p.config.oidc.iter().enumerate() {
            let base = [Some("_lingot"), Some("oidc"), Some(o.name.as_str())];
            r.add(
                &[base[0], base[1], base[2], Some("start")],
                Method::Get,
                false,
                Target::OidcStart(i),
            );
            r.add(
                &[base[0], base[1], base[2], Some("callback")],
                Method::Get,
                false,
                Target::OidcCallback(i),
            );
        }
        for (i, code) in p.config.languages.iter().enumerate() {
            r.add(
                &[Some("_lingot"), Some("lang"), Some(code.as_str())],
                Method::Get,
                false,
                Target::Lang(i),
            );
        }
        // Réservée à l'opérateur : sans le secret, la route n'existe pas.
        r.add(&[Some("_lingot"), Some("jobs")], Method::Get, true, Target::Jobs);
        // La supervision : cachée comme les routes de l'opérateur (son accès
        // est jugé par `monitor::page::serve`).
        r.add(&[Some("_lingot"), Some("monitor")], Method::Get, true, Target::Monitor);
        r.add(
            &[Some("_lingot"), Some("monitor")],
            Method::Post,
            true,
            Target::MonitorRedeem,
        );
        r.add(
            &[Some("_lingot"), Some("monitor"), Some("json")],
            Method::Get,
            true,
            Target::MonitorJson,
        );
        r.add(
            &[Some("_lingot"), Some("monitor.json")],
            Method::Get,
            true,
            Target::MonitorJson,
        );
        r.add(
            &[Some("_lingot"), Some("monitor"), Some("logs")],
            Method::Get,
            true,
            Target::MonitorLogs,
        );
        let batches = [Some("_lingot"), Some("jobs"), Some("batches")];
        r.add(&batches, Method::Delete, true, Target::BatchesCancel);
        r.add(
            &[batches[0], batches[1], batches[2], None],
            Method::Delete,
            true,
            Target::BatchCancel,
        );
        r
    }

    fn add(&mut self, segs: &[Option<&str>], method: Method, hidden: bool, target: Target) {
        let mut node = &mut self.root;
        for s in segs {
            node = match s {
                Some(l) => {
                    let pos = match node.lits.iter().position(|(k, _)| k == l) {
                        Some(p) => p,
                        None => {
                            node.lits.push((l.to_string(), Node::default()));
                            node.lits.len() - 1
                        }
                    };
                    &mut node.lits[pos].1
                }
                None => node.param.get_or_insert_with(Default::default),
            };
        }
        node.routes[slot(method)] = Some(target);
        if hidden {
            node.hidden |= 1 << slot(method);
        }
    }

    /// Cherche la route d'un chemin. `method` : `None` pour une méthode que
    /// Lingot ne sert jamais (`PATCH`...).
    pub fn find<'a>(&self, path: &'a str, method: Option<Method>) -> Found<'a> {
        let mut params = Vec::new();
        let rest = path.strip_prefix('/').unwrap_or(path);
        let segs: Vec<&str> = if rest.is_empty() {
            Vec::new()
        } else {
            rest.split('/').collect()
        };
        match walk(&self.root, &segs, &mut params) {
            Some(node) => match method.and_then(|m| node.routes[slot(m)]) {
                Some(t) => Found::Hit(t, params),
                None => {
                    let all = (0..5).filter(|i| node.routes[*i].is_some()).fold(0, |m, i| m | 1 << i);
                    Found::WrongMethod {
                        open: all & !node.hidden,
                        all,
                    }
                }
            },
            None => Found::None,
        }
    }
}

fn walk<'n, 'a>(node: &'n Node, segs: &[&'a str], params: &mut Vec<&'a str>) -> Option<&'n Node> {
    let Some((first, rest)) = segs.split_first() else {
        return node.routes.iter().any(|r| r.is_some()).then_some(node);
    };
    if let Some((_, child)) = node.lits.iter().find(|(k, _)| k == first)
        && let Some(n) = walk(child, rest, params)
    {
        return Some(n);
    }
    if let Some(child) = &node.param
        && !first.is_empty()
    {
        params.push(first);
        if let Some(n) = walk(child, rest, params) {
            return Some(n);
        }
        params.pop();
    }
    None
}
