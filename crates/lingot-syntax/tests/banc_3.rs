//! Banc n° 3 (12 décembre 2026) : une étape tenue par une valeur, sur une
//! seule adresse. L'auteur du banc a écrit trois listes ; c'est la forme
//! voulue, et l'erreur de la forme conditionnelle la nomme.

use lingot_syntax::parse_template;

fn errors(src: &str) -> Vec<(String, String, String)> {
    let (_, errs) = parse_template(0, "p.html", src);
    errs.iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

#[test]
fn a_conditional_current_step_is_told_to_write_one_list_per_step() {
    // Premier essai de l'auteur : l'attribut conditionnel. Il n'est pas
    // booléen (E0501), et la correction renvoie aux éléments entiers.
    let errs = errors("<ol ui=\"steps\"><li {{#if c.step == 1}}aria-current=\"step\"{{/if}}>A</li><li>B</li></ol>");
    assert!(
        errs.iter()
            .any(|e| e.0 == "E0501" && e.2.contains("wrap whole elements in `{{#if}}`")),
        "{errs:#?}"
    );
    // Second essai : le `<li>` entier sous condition. La correction nomme
    // la forme qui compile, une liste par étape.
    let errs = errors(
        "<ol ui=\"steps\">{{#if c.step == 1}}<li aria-current=\"step\">A</li>{{else}}<li>A</li>{{/if}}<li>B</li></ol>",
    );
    let e = errs
        .iter()
        .find(|e| e.1.contains("`aria-current` inside `{{#if}}` or `{{#each}}` in steps"))
        .unwrap_or_else(|| panic!("{errs:#?}"));
    assert!(
        e.2.contains("one whole list per step, each in its branch: `{{#if x.step == 1}}<ol ui=\"steps\">...</ol>{{else if x.step == 2}}"),
        "{e:?}"
    );
    // Un fil d'Ariane garde sa correction courte.
    let errs = errors(
        "<nav ui=\"breadcrumb\" aria-label=\"B\"><ol><li><a href=\"/\">A</a></li>{{#if c.x}}<li><span aria-current=\"page\">B</span></li>{{/if}}</ol></nav>",
    );
    assert!(
        errs.iter().all(|e| !e.2.contains("one whole list per step")),
        "{errs:#?}"
    );
}

#[test]
fn one_list_per_step_in_its_branch_is_accepted() {
    let errs = errors(
        "{{#if c.step == 1}}<ol ui=\"steps\"><li aria-current=\"step\">A</li><li>B</li></ol>\
{{else if c.step == 2}}<ol ui=\"steps\"><li>A</li><li aria-current=\"step\">B</li></ol>{{/if}}",
    );
    assert!(errs.is_empty(), "{errs:#?}");
}
