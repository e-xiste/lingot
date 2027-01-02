//! Présélection par trigrammes d'un parcours filtré par `contains` (15
//! décembre 2026).
//!
//! Une vue qui parcourt une table sans égalité qui la borne (`scan (t)`, ou
//! une égalité sur une énumération ou un booléen seulement) et la filtre par
//! `contains(...)` lisait, pour un motif rare ou absent, toute la table avant
//! de rendre sa page. Le vérificateur reconnaît ici la forme du filtre,
//! demande un index de trigrammes par colonne cherchée (`i/<table>/tri(col)`,
//! tenu à l'écriture comme un index de recherche) et pose sur la table
//! menante un `Prefilter` que l'exécution suit.
//!
//! Forme reconnue : une condition de premier niveau du `where` (sous `and`
//! seulement), qui est un `contains` ou un `or` de termes, chacun étant
//!
//! - une expression qui ne lit aucune ligne (`:q is null`) ;
//! - `contains(h, m)` où `m` ne lit aucune ligne et `h` est une colonne
//!   `text`, nue ou sous `lower` et `unaccent`, de la table menante ou d'une
//!   table jointe à elle par sa clé (`s.id = b.service_id`) ou par une
//!   colonne (`p.user_id = b.client_id`) ; ou, sur la table menante seule,
//!   plusieurs de ses colonnes jointes par une espace (`a || ' ' || b`, #47).
//!
//! Tout autre `contains` sur un tel parcours donne une note de `lingot
//! check`, avec la forme à écrire.

use crate::compile::{IndexReq, SearchReq, any_expr_all, find_search, slots_of};
use crate::ir::{Access, CExpr, PreTerm, Prefilter, Query, UnOp};
use lingot_store::schema::{Schema, TABLE_AUTH_USER, history_base};
use lingot_store::value::{ColType, Value};

/// Un terme reconnu, avant que les index n'existent.
enum Term {
    Free(CExpr),
    Own {
        /// Une colonne, ou celles d'un `a || ' ' || b` (#47).
        cols: Vec<usize>,
        needle: CExpr,
        all: bool,
    },
    Joined {
        step: usize,
        col: usize,
        needle: CExpr,
        cond: CExpr,
        key: usize,
        /// Colonne de la table menante que la jointure compare.
        from: usize,
    },
    /// `starts_with(x.col, préfixe)` sur la table menante (issue #32).
    Prefix {
        col: usize,
        prefix: CExpr,
    },
}

/// Ce que l'analyse d'une requête rend.
pub enum Verdict {
    /// Aucun `contains` ne filtre un parcours non borné.
    Nothing,
    /// Présélection possible.
    Plan(Found),
    /// Un `contains` filtre un parcours non borné, sous une forme que les
    /// index de trigrammes ne servent pas : la table lue, et pourquoi.
    Miss { table: usize, why: String },
}

pub struct Found {
    step: usize,
    terms: Vec<Term>,
    /// Parcours borné par une égalité (`n.notebook_id = :id`) : la
    /// présélection reprend un index de trigrammes qu'une autre vue demande
    /// déjà, sans en créer (issue #41). Un `contains` dans une liste ne
    /// coûte ainsi rien de plus à l'écriture ; une recherche rare dans une
    /// très grande liste ne la lit plus entière.
    reuse: bool,
}

/// L'expression ne lit aucune ligne ni sous-requête : sa valeur est la même
/// pour toute l'exécution.
fn free(e: &CExpr) -> bool {
    let mut slots = Vec::new();
    slots_of(e, &mut slots);
    slots.is_empty()
        && !any_expr_all(e, &|x| {
            matches!(
                x,
                CExpr::Exists { .. }
                    | CExpr::Array(_)
                    | CExpr::Scalar(_)
                    | CExpr::Agg(_)
                    | CExpr::GroupKey(_)
                    | CExpr::Ext(..)
            )
        })
}

/// La colonne que lit `h` : nue, ou sous `lower` et `unaccent`.
fn searched(h: &CExpr) -> Option<(usize, usize)> {
    match h {
        CExpr::Col { slot, col } => Some((*slot, *col)),
        CExpr::Lower(a) | CExpr::Unary(UnOp::Unaccent, a) => searched(a),
        _ => None,
    }
}

/// Les colonnes que joint `h` : `a || ' ' || b`, chacune nue, sous `lower`,
/// `unaccent` ou `coalesce(colonne, '')`, d'une seule table, séparées par
/// exactement une espace, le tout sous `lower` et `unaccent` ou non (#47).
/// L'index range ce même texte : aucune copie n'est à tenir dans la table.
fn joined(h: &CExpr) -> Option<(usize, Vec<usize>)> {
    let parts = match h {
        CExpr::Lower(a) | CExpr::Unary(UnOp::Unaccent, a) => return joined(a),
        CExpr::Concat(parts) => parts,
        _ => return None,
    };
    let text = |e: &CExpr, s: &str| matches!(e, CExpr::Const(Value::Text(t)) if &**t == s);
    let (mut from, mut cols) = (None, Vec::new());
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 {
            if !text(part, " ") {
                return None;
            }
            continue;
        }
        let (slot, col) = match part {
            CExpr::Coalesce(a, b) if text(b, "") => searched(a)?,
            _ => searched(part)?,
        };
        if *from.get_or_insert(slot) != slot {
            return None;
        }
        cols.push(col);
    }
    (cols.len() > 1 && parts.len() == 2 * cols.len() - 1).then_some((from?, cols))
}

fn has_contains(e: &CExpr) -> bool {
    any_expr_all(e, &|x| matches!(x, CExpr::Contains(..) | CExpr::ContainsAll(..)))
}

/// `starts_with(x.col, préfixe)` sur une colonne `text` de la table menante,
/// quand son parcours ne suit pas déjà l'intervalle d'un préfixe ou d'une
/// borne : la vue est lue dans l'ordre d'un autre index (issue #32).
fn prefix_term(schema: &Schema, q: &Query, ti: usize, c: &CExpr) -> Option<Term> {
    let CExpr::StartsWith(h, p) = c else {
        return None;
    };
    let lead = &q.steps[ti];
    let CExpr::Col { slot, col } = **h else {
        return None;
    };
    if slot != lead.slot || col == 0 || !free(p) {
        return None;
    }
    if let Access::Range { lo, hi, prefix, .. } = &lead.access
        && (lo.is_some() || hi.is_some() || prefix.is_some())
    {
        return None;
    }
    let t = &schema.tables[lead.table];
    if lead.table == TABLE_AUTH_USER || history_base(&t.name).is_some() || t.cols[col].ty != ColType::Text {
        return None;
    }
    Some(Term::Prefix {
        col,
        prefix: (**p).clone(),
    })
}

/// La table menante se lit-elle dans l'intervalle d'une égalité qui garde
/// plusieurs lignes (`n.notebook_id = :id`) ?
fn bounded(q: &Query, ti: usize) -> bool {
    matches!(&q.steps[ti].access, Access::Range { eq, at_most_one: false, .. } if !eq.is_empty())
}

/// La table menante se lit-elle sans égalité qui la borne ? Une égalité sur
/// une énumération ou un booléen ne borne pas : `status = :status` garde une
/// part entière de la table.
fn wide(schema: &Schema, q: &Query, ti: usize) -> bool {
    let st = &q.steps[ti];
    match &st.access {
        Access::Scan => true,
        Access::Range {
            eq_cols, at_most_one, ..
        } => {
            !at_most_one
                && eq_cols
                    .iter()
                    .all(|&c| matches!(schema.tables[st.table].cols[c].ty, ColType::Bool | ColType::Enum(_)))
        }
        _ => false,
    }
}

fn term(schema: &Schema, q: &Query, ti: usize, d: &CExpr) -> Result<Term, String> {
    if free(d) {
        return Ok(Term::Free(d.clone()));
    }
    let (h, n, all) = match d {
        CExpr::Contains(h, n) => (h, n, false),
        CExpr::ContainsAll(h, n) => (h, n, true),
        _ => return Err("a term beside it reads a row without being a `contains(...)`".into()),
    };
    if !free(n) {
        return Err("the searched text reads a column".into());
    }
    let Some((slot, cols)) = searched(h).map(|(s, c)| (s, vec![c])).or_else(|| joined(h)) else {
        return Err(
            "its first argument is computed (the index serves a column, bare or under `lower` or `unaccent`, or columns of one table joined as `a || ' ' || b`)"
                .into(),
        );
    };
    let lead = &q.steps[ti];
    let Some((si, st)) = q.steps.iter().enumerate().find(|(_, s)| s.slot == slot) else {
        return Err("its first argument is not a column of a table of this view".into());
    };
    let t = &schema.tables[st.table];
    if st.table == TABLE_AUTH_USER || history_base(&t.name).is_some() {
        return Err(format!("`{}` has no search index", t.name));
    }
    if let Some(&col) = cols.iter().find(|&&c| t.cols[c].ty != ColType::Text) {
        return Err(format!("`{}.{}` is not `text`", t.name, t.cols[col].name));
    }
    if si == ti {
        return Ok(Term::Own {
            cols,
            needle: (**n).clone(),
            all,
        });
    }
    if all {
        return Err("`contains_all` on a joined table is not preselected: search the table the view reads".into());
    }
    let [col] = cols[..] else {
        return Err("joined columns (`a || ' ' || b`) are preselected on the table the view reads only".into());
    };
    let from_lead = |e: &CExpr| match e {
        CExpr::Col { slot, col } if *slot == lead.slot => Some(*col),
        _ => None,
    };
    let link = if si < ti {
        None
    } else {
        match &st.access {
            Access::Point { id } => from_lead(id).map(|f| (0, f)),
            Access::Range {
                eq,
                eq_cols,
                lo: None,
                hi: None,
                prefix: None,
                ..
            } if eq.len() == 1 => from_lead(&eq[0]).map(|f| (eq_cols[0], f)),
            _ => None,
        }
    };
    let Some((key, from)) = link else {
        return Err(format!(
            "`{}` is not joined to `{}` by one equality between a column of each",
            t.name, schema.tables[lead.table].name
        ));
    };
    Ok(Term::Joined {
        step: si,
        col,
        needle: (**n).clone(),
        cond: d.clone(),
        key,
        from,
    })
}

/// Cherche, dans la requête de tête d'une vue, la condition qui présélectionne.
pub fn analyse(schema: &Schema, q: &Query) -> Verdict {
    if q.series.is_some() || q.steps.is_empty() {
        return Verdict::Nothing;
    }
    let ti = q.lead();
    let reuse = !wide(schema, q, ti);
    if reuse && !bounded(q, ti) {
        return Verdict::Nothing;
    }
    let mut miss = None;
    for st in q.steps.iter().skip(ti) {
        // Le `on` d'un `left join` ne retire aucune ligne de la table menante.
        let on: &[CExpr] = if st.left { &[] } else { &st.on };
        for c in on.iter().chain(&st.post) {
            if !reuse
                && st.slot == q.steps[ti].slot
                && let Some(t) = prefix_term(schema, q, ti, c)
            {
                return Verdict::Plan(Found {
                    step: ti,
                    terms: vec![t],
                    reuse,
                });
            }
            if !has_contains(c) {
                continue;
            }
            let parts: &[CExpr] = match c {
                CExpr::Or(v) => v,
                _ => std::slice::from_ref(c),
            };
            let terms: Result<Vec<Term>, String> = parts.iter().map(|d| term(schema, q, ti, d)).collect();
            match terms {
                // Sous une égalité, seuls les termes de la table menante.
                Ok(terms) if reuse && terms.iter().any(|t| matches!(t, Term::Joined { .. })) => {}
                Ok(terms) if terms.iter().any(|t| !matches!(t, Term::Free(_))) => {
                    return Verdict::Plan(Found { step: ti, terms, reuse });
                }
                Ok(_) => {}
                Err(why) => {
                    miss.get_or_insert(why);
                }
            }
        }
    }
    match miss {
        // Sous une égalité, lire la liste entière reste la règle : pas de note.
        Some(_) if reuse => Verdict::Nothing,
        Some(why) => Verdict::Miss {
            table: q.steps[ti].table,
            why,
        },
        None => Verdict::Nothing,
    }
}

/// Les sous-requêtes de la projection (#46) : le compte et la page d'une
/// réponse `{count, page, rows}` filtrée par `contains`. Chacune porte une
/// égalité avec la ligne extérieure ; elle reprend un index de trigrammes
/// qu'une autre vue demande, sans en créer. Seulement si la requête rend une
/// ligne au plus : la présélection se refait à chaque ligne extérieure, et
/// coûterait plus que les petites listes d'une page.
pub fn plan_nested(schema: &Schema, q: &mut Query) {
    let one_row = q.series.is_none()
        && !q.steps.is_empty()
        && q.steps
            .iter()
            .all(|s| matches!(s.access, Access::Point { .. } | Access::Range { at_most_one: true, .. }));
    if !one_row {
        return;
    }
    for e in &mut q.project {
        if let CExpr::Array(sub) | CExpr::Scalar(sub) = e
            && let Verdict::Plan(found) = analyse(schema, sub)
            && found.reuse
        {
            found.plan(schema, sub);
        }
    }
}

fn tri_req(table: usize, cols: &[usize]) -> SearchReq {
    SearchReq {
        table,
        part: Vec::new(),
        cols: cols.to_vec(),
        geo: false,
        tri: true,
    }
}

/// L'index de la table dont la première colonne est `col`.
fn via(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    schema.tables[table]
        .indexes
        .iter()
        .position(|ix| ix.cols.first().is_some_and(|k| k.col == col))
}

/// L'index que demande un préfixe : celui d'un `starts_with` mené par sa
/// colonne.
fn prefix_req(table: usize, col: usize) -> IndexReq {
    IndexReq {
        table,
        eq: Vec::new(),
        tail: vec![(col, false, false)],
        avoid: Vec::new(),
    }
}

impl Found {
    /// Première passe : les index que la présélection demande.
    pub fn request(
        &self,
        schema: &Schema,
        q: &Query,
        searches: &mut std::collections::BTreeSet<SearchReq>,
        indexes: &mut std::collections::BTreeSet<IndexReq>,
    ) {
        if self.reuse {
            return;
        }
        let lead = q.steps[self.step].table;
        for t in &self.terms {
            match t {
                Term::Free(_) => {}
                Term::Own { cols, .. } => {
                    searches.insert(tri_req(lead, cols));
                }
                Term::Prefix { col, .. } => {
                    if via(schema, lead, *col).is_none() {
                        indexes.insert(prefix_req(lead, *col));
                    }
                }
                Term::Joined { step, col, from, .. } => {
                    searches.insert(tri_req(q.steps[*step].table, &[*col]));
                    if via(schema, lead, *from).is_none() {
                        indexes.insert(IndexReq {
                            table: lead,
                            eq: vec![*from],
                            tail: Vec::new(),
                            avoid: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    /// Seconde passe : pose la présélection sur la table menante. Sans
    /// effet si un index manque (source fautive).
    pub fn plan(self, schema: &Schema, q: &mut Query) {
        let lead = q.steps[self.step].table;
        let mut terms = Vec::new();
        for t in self.terms {
            terms.push(match t {
                Term::Free(e) => PreTerm::Free(e),
                Term::Own { cols, needle, all } => {
                    let Some(search) = find_search(schema, &tri_req(lead, &cols)) else {
                        return;
                    };
                    PreTerm::Own { search, needle, all }
                }
                Term::Prefix { col, prefix } => {
                    let Some(via) = via(schema, lead, col) else {
                        return;
                    };
                    PreTerm::Prefix { via, prefix }
                }
                Term::Joined {
                    step,
                    col,
                    needle,
                    cond,
                    key,
                    from,
                } => {
                    let (Some(search), Some(via)) = (
                        find_search(schema, &tri_req(q.steps[step].table, &[col])),
                        via(schema, lead, from),
                    ) else {
                        return;
                    };
                    PreTerm::Joined {
                        step,
                        search,
                        needle,
                        cond,
                        key,
                        via,
                    }
                }
            });
        }
        q.steps[self.step].prefilter = Some(Prefilter { terms });
    }
}
