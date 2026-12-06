//! Routeur : un arbre de segments construit au démarrage. Un segment
//! littéral l'emporte sur un segment paramètre.

use lingot_check::ir::{ApiSeg, Program, Seg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Page(usize),
    /// Formulaire : `POST /_action/<nom>`.
    Form(usize),
    Api(usize),
    /// Fichier de `static/` : `GET /static/<nom>`.
    Static(usize),
    Health,
    /// Mode `dev` : état du dernier rechargement.
    DevStatus,
}

#[derive(Default)]
struct Node {
    lits: Vec<(String, Node)>,
    param: Option<Box<Node>>,
    get: Option<Target>,
    post: Option<Target>,
}

#[derive(Default)]
pub struct Router {
    root: Node,
}

pub enum Found<'a> {
    /// La cible et les segments paramètres, dans l'ordre du chemin.
    Hit(Target, Vec<&'a str>),
    /// Le chemin existe, pas avec cette méthode ; la valeur de `Allow`.
    WrongMethod(&'static str),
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
            r.add(&segs, false, Target::Page(i));
        }
        for (i, a) in p.actions.iter().enumerate() {
            r.add(&[Some("_action"), Some(a.name.as_str())], true, Target::Form(i));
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
            r.add(&segs, !api.is_view, Target::Api(i));
        }
        for (i, f) in p.statics.iter().enumerate() {
            r.add(&[Some("static"), Some(f.name.as_str())], false, Target::Static(i));
        }
        r.add(&[Some("_lingot"), Some("health")], false, Target::Health);
        r.add(
            &[Some("_lingot"), Some("dev"), Some("status")],
            false,
            Target::DevStatus,
        );
        r
    }

    fn add(&mut self, segs: &[Option<&str>], post: bool, target: Target) {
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
        if post {
            node.post = Some(target);
        } else {
            node.get = Some(target);
        }
    }

    pub fn find<'a>(&self, path: &'a str, post: bool) -> Found<'a> {
        let mut params = Vec::new();
        let rest = path.strip_prefix('/').unwrap_or(path);
        let segs: Vec<&str> = if rest.is_empty() {
            Vec::new()
        } else {
            rest.split('/').collect()
        };
        match walk(&self.root, &segs, &mut params) {
            Some(node) => match if post { node.post } else { node.get } {
                Some(t) => Found::Hit(t, params),
                None => Found::WrongMethod(if post { "GET, HEAD" } else { "POST" }),
            },
            None => Found::None,
        }
    }
}

fn walk<'n, 'a>(node: &'n Node, segs: &[&'a str], params: &mut Vec<&'a str>) -> Option<&'n Node> {
    let Some((first, rest)) = segs.split_first() else {
        return (node.get.is_some() || node.post.is_some()).then_some(node);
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
