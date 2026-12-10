//! Sélecteurs (interface riche, tranche 3, 10 décembre 2026).
//!
//! - Un `<select multiple>` d'un formulaire `lingot-action` envoie plusieurs
//!   valeurs sous un même nom. Son paramètre est un `json` : le serveur en
//!   fait la liste des identifiants reçus (`[3,8]`), que l'action lit par
//!   `json_each` et `json_id`, sous le contrôle des ingestions (E0409).
//!   Refusé (E0507) : un autre type, une action qui reçoit un fichier (le
//!   corps `multipart` n'admet pas deux parties du même nom), un paramètre
//!   qu'un autre formulaire nomme par un champ ordinaire.
//! - `ui="reference <vue>"` : la vue existe, cherche (`matches`) avec son
//!   seul paramètre `text`, projette `id` puis `label` (`text`), porte
//!   `limit n` (50 au plus) et n'est pas `operator` ; le paramètre de
//!   l'action est un `id` (E0524). Le serveur ouvre alors
//!   `GET /_lingot/ui/reference/<vue>`, sous la règle de la vue.

use crate::compile::Compiler;
use crate::ir::{Access, Action, Policy, Ty, View};
use lingot_store::ColType;
use lingot_syntax::template::Template;
use std::collections::HashMap;

/// Réponses d'une référence au plus : une liste à parcourir, pas une page.
pub const REFERENCE_MAX_ROWS: u64 = 50;

/// Ce que le serveur doit savoir : (action, paramètre) qui reçoivent une
/// liste, et les vues interrogées par une référence.
pub struct Pickers {
    pub multi: Vec<(usize, usize)>,
    pub references: Vec<usize>,
}

const SEARCH_VIEW: &str = "view find_notes(q text = null) as select n.id, n.title as label from notes n where n.owner = session.user_id and matches(n.title, :q) order by rank desc, n.id desc limit 10;";

pub fn check(
    c: &mut Compiler,
    templates: &HashMap<String, (Template, u32)>,
    views: &[Option<View>],
    actions: &[Option<Action>],
) -> Pickers {
    let mut out = Pickers {
        multi: Vec::new(),
        references: Vec::new(),
    };
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    // (action, paramètre) : un champ multiple, un champ ordinaire.
    let mut plain: Vec<(usize, usize, lingot_syntax::Span)> = Vec::new();
    let mut multi_at: Vec<(usize, usize, lingot_syntax::Span)> = Vec::new();
    for name in &names {
        let (t, _) = &templates[*name];
        for form in &t.forms {
            let Some(ai) = actions
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.name == form.action))
            else {
                continue;
            };
            let Some(action) = actions[ai].as_ref() else { continue };
            for f in &form.fields {
                let Some(pi) = action.params.iter().position(|p| p.name == f.name) else {
                    continue;
                };
                let p = &action.params[pi];
                if f.multiple {
                    if p.ty != ColType::Json {
                        c.err(
                            "E0507",
                            f.span,
                            format!(
                                "`<select multiple>` sends several values, but parameter `{}` of action `{}` is not `json`",
                                p.name, action.name
                            ),
                            format!(
                                "declare `{} json = null`: it receives the list of the chosen identifiers (`[3,8]`), read by `insert ... select ... from json_each(:{}, '') e join <table> x on x.id = json_id(e.value, '') where x.<owner> = session.user_id`",
                                p.name, p.name
                            ),
                        );
                    } else if action.file_params() > 0 {
                        c.err(
                            "E0507",
                            f.span,
                            format!(
                                "`<select multiple>` in a form of action `{}`, which takes a file",
                                action.name
                            ),
                            "a form that sends a file allows one part per name: choose the values in a form of their own, for an action without a `file`",
                        );
                    } else {
                        multi_at.push((ai, pi, f.span));
                    }
                } else {
                    plain.push((ai, pi, f.span));
                }
                if let Some(view) = &f.reference
                    && p.ty != ColType::Id
                {
                    c.err(
                        "E0524",
                        f.span,
                        format!(
                            "`ui=\"reference {view}\"` sends an `id`, but parameter `{}` of action `{}` is not `id`",
                            p.name, action.name
                        ),
                        format!(
                            "declare `{} id` (or `{} id = null` when the choice may stay empty): the field sends the `id` of the row it found",
                            p.name, p.name
                        ),
                    );
                }
            }
        }
    }
    for (ai, pi, sp) in &multi_at {
        if let Some((_, _, other)) = plain.iter().find(|x| x.0 == *ai && x.1 == *pi) {
            let a = actions[*ai].as_ref().map_or("", |a| a.name.as_str());
            let p = actions[*ai].as_ref().map_or("", |a| a.params[*pi].name.as_str());
            c.err(
                "E0507",
                *sp,
                format!(
                    "parameter `{p}` of action `{a}` is a `<select multiple>` here and another field at line {}",
                    other.line
                ),
                "a `json` parameter fed by a multiple choice receives a list from every form: give the other form a `<select multiple>` too, or its own parameter",
            );
        } else if !out.multi.contains(&(*ai, *pi)) {
            out.multi.push((*ai, *pi));
        }
    }
    for name in &names {
        let (t, _) = &templates[*name];
        for (view, sp) in &t.references {
            if let Some(i) = reference_view(c, view, *sp, views)
                && !out.references.contains(&i)
            {
                out.references.push(i);
            }
        }
    }
    out
}

/// La vue d'une référence, si elle a la forme attendue.
fn reference_view(c: &mut Compiler, name: &str, sp: lingot_syntax::Span, views: &[Option<View>]) -> Option<usize> {
    let Some(i) = views.iter().position(|v| v.as_ref().is_some_and(|v| v.name == name)) else {
        // Une vue qui ne s'analyse pas : rien à dire de plus.
        if views.iter().any(|v| v.is_none()) {
            return None;
        }
        let near = lingot_ui::components::closest(name, views.iter().flatten().map(|v| v.name.as_str()));
        c.err(
            "E0524",
            sp,
            format!("`ui=\"reference {name}\"` names no view"),
            match near {
                Some(n) => format!("did you mean `{n}`? the field searches with a view like `{SEARCH_VIEW}`"),
                None => format!("declare the search view: `{SEARCH_VIEW}`"),
            },
        );
        return None;
    };
    let v = views[i].as_ref()?;
    let searches = v
        .query
        .steps
        .iter()
        .any(|s| matches!(&s.access, Access::Search { geo: None, .. }));
    let label = |k: usize, want: &str, ty: ColType| {
        v.out
            .get(k)
            .is_some_and(|f| f.name == want && f.object.is_none() && f.ty == Ty::Scalar(ty))
    };
    let fault = if v.policy == Policy::Operator {
        Some("is `operator`: a visitor's page cannot call it".to_string())
    } else if v.params.len() != 1 || v.params[0].ty != ColType::Text {
        Some("must take exactly one parameter, the `text` typed in the field".to_string())
    } else if !searches {
        Some("does not search: its `where` has no `matches(..., :q)`".to_string())
    } else if v.out.len() != 2 || !label(0, "id", ColType::Id) || !label(1, "label", ColType::Text) {
        Some("must select two columns, `id` (the row sent) then a `text` named `label` (shown)".to_string())
    } else if v.query.page.is_some() || v.returns_one || v.query.limit.is_none_or(|n| n > REFERENCE_MAX_ROWS) {
        Some(format!(
            "must end with `limit n`, {REFERENCE_MAX_ROWS} at most: the field lists the first matches"
        ))
    } else {
        None
    };
    match fault {
        Some(why) => {
            c.err(
                "E0524",
                sp,
                format!("the view `{name}` of a `ui=\"reference\"` {why}"),
                format!("write it like `{SEARCH_VIEW}`"),
            );
            None
        }
        None => Some(i),
    }
}
