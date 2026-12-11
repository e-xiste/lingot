//! Rapport n° 62, M3 : un formulaire se juge avec ses champs, où qu'ils
//! soient écrits. Un champ d'un gabarit inclus entre `<form>` et `</form>`
//! appartient à ce formulaire : il compte pour E0503 (champ inconnu de
//! l'action), E0504 (paramètre exigé), E0507 (fichier), le secret d'un mot
//! de passe, E0517 (champ à remplir dans une zone `lingot-live`) et E0518
//! (textes d'un `ui="form"`). Le champ lié par `form="id"` est rattaché par
//! l'analyseur, dans son gabarit.

use std::collections::{BTreeSet, HashMap};

use lingot_syntax::Diagnostic;
use lingot_syntax::template::{LooseField, Template, typed_form_fault};

/// Les gabarits que nomme `{{> name}}` : `_name.html`, ou ses versions par
/// langue (`_name.fr.html`), pas encore jointes à cet instant.
fn files_of<'t>(name: &str, templates: &'t HashMap<String, (Template, u32)>) -> Vec<&'t Template> {
    let exact = format!("_{name}.html");
    if let Some((t, _)) = templates.get(&exact) {
        return vec![t];
    }
    let prefix = format!("_{name}.");
    templates
        .iter()
        .filter(|(k, _)| {
            k.strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(".html"))
                .is_some_and(|lang| !lang.is_empty() && !lang.contains('.'))
        })
        .map(|(_, (t, _))| t)
        .collect()
}

/// Les champs qu'apporte l'inclusion de `name` : ceux qu'il écrit hors de
/// ses formulaires, et ceux des gabarits qu'il inclut de même.
fn loose(
    name: &str,
    templates: &HashMap<String, (Template, u32)>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<LooseField>,
) {
    if !seen.insert(name.to_string()) {
        return;
    }
    for t in files_of(name, templates) {
        out.extend(t.loose_fields.iter().cloned());
        for inner in &t.loose_includes {
            loose(inner, templates, seen, out);
        }
    }
}

/// Rattache à chaque formulaire d'action les champs des gabarits inclus
/// entre ses balises, puis rejuge le `ui="form"` qui reçoit ainsi un champ
/// à remplir. À appeler une fois, avant toute lecture de `forms[].fields`.
pub fn fields_through_includes(
    templates: &mut HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    let mut names: Vec<String> = templates.keys().cloned().collect();
    names.sort();
    for name in names {
        let Some((t, file)) = templates.get(&name) else {
            continue;
        };
        let file_name = files.get(*file as usize).map_or("", |s| s.as_str());
        // Rapport n° 65, n11 : un mot de passe ou un code écrit dans une
        // page hors de tout formulaire d'action ne part nulle part, ou part
        // dans une adresse. Dans un gabarit inclus (`_nom.html`), il est
        // jugé avec le formulaire qui l'inclut.
        if !name.rsplit('/').next().unwrap_or("").starts_with('_') {
            for f in t.loose_fields.iter() {
                let Some(comp) = f.secret else { continue };
                errs.push(Diagnostic::new(
                    "E0517",
                    file_name,
                    f.span,
                    format!("a `ui=\"{comp}\"` outside a `lingot-action` form"),
                    format!("put the field in a `<form lingot-action=\"...\">`, whose action receives it in a `text` parameter: the form posts it in the body of the request; outside a form it is sent nowhere, and a `method=\"get\"` form writes it in the address, kept by the history of the browser and the logs of a proxy; or link it to such a form, `<input ui=\"{comp}\" form=\"<id of the form>\" ...>`"),
                ));
            }
        }
        let mut added: Vec<(usize, Vec<LooseField>)> = Vec::new();
        for (inc, fi, span) in &t.form_includes {
            if inc == "content" {
                errs.push(Diagnostic::new(
                    "E0506",
                    file_name,
                    *span,
                    "`{{> content}}` inside a `lingot-action` form",
                    "close the form before `{{> content}}`: Lingot checks a form with the fields of its template and of the partials it includes, and a layout does not know the pages it wraps",
                ));
                continue;
            }
            let mut fields = Vec::new();
            loose(inc, templates, &mut BTreeSet::new(), &mut fields);
            if !fields.is_empty() {
                added.push((*fi, fields));
            }
        }
        if added.is_empty() {
            continue;
        }
        let Some((t, _)) = templates.get_mut(&name) else {
            continue;
        };
        for (fi, fields) in added {
            let Some(form) = t.forms.get_mut(fi) else { continue };
            let was_typed = form.typed;
            form.typed |= fields.iter().any(|f| f.typed);
            form.fields.extend(fields.into_iter().filter_map(|f| f.field));
            if !was_typed && let Some((code, msg, fix)) = typed_form_fault(form) {
                errs.push(Diagnostic::new(code, file_name, form.span, msg, fix));
            }
        }
    }
}
