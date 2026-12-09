//! Catalogue des composants (9 décembre 2026) : une surcouche à `id`
//! littéral (`dialog`, `drawer`, `menu`, `popover`) dans `{{#each}}`
//! répéterait son `id` à chaque ligne, et le bouton de chaque ligne ouvrirait
//! celle de la première : un dialogue de suppression supprimerait la
//! mauvaise ligne. Refusée (E0517), avec la forme juste dans la correction.

use lingot_syntax::parse_template;

#[test]
fn an_overlay_inside_each_is_refused() {
    for (src, comp) in [
        (
            r#"{{#each rows.rows as r}}<button commandfor="d" command="show-modal">Delete</button><dialog ui="dialog" id="d" aria-label="Delete"><p>Sure?</p></dialog>{{/each}}"#,
            "dialog",
        ),
        (
            r#"{{#each rows.rows as r}}<button commandfor="d" command="show-modal">Edit</button><dialog ui="drawer" id="d" aria-label="Edit"><p>x</p></dialog>{{/each}}"#,
            "drawer",
        ),
        (
            r#"<ul>{{#each rows.rows as r}}<li><button popovertarget="m">Actions</button><div ui="menu" id="m"><a href="/">Open</a></div></li>{{/each}}</ul>"#,
            "menu",
        ),
        (
            r#"{{#each rows.rows as r}}{{#if r.x}}<button popovertarget="p">Help</button><div ui="popover" id="p"><p>x</p></div>{{/if}}{{/each}}"#,
            "popover",
        ),
    ] {
        let (_, errs) = parse_template(0, "t.html", src);
        let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
        assert_eq!(e.code, "E0517", "{src}");
        assert_eq!(e.message, format!("a `ui=\"{comp}\"` inside `{{{{#each}}}}`"));
        assert!(e.fix.contains("page of one row"), "{}", e.fix);
    }
    // Hors de la boucle, sur la page d'une ligne : admis.
    let (_, errs) = parse_template(
        0,
        "t.html",
        r#"<button commandfor="d" command="show-modal">Delete</button><dialog ui="dialog" id="d" aria-label="Delete"><form lingot-action="remove"><input type="hidden" name="id" value="{{params.id}}"><button>Delete</button></form></dialog>{{#each rows.rows as r}}<p>{{r.x}}</p>{{/each}}"#,
    );
    assert!(errs.is_empty(), "{errs:?}");
}
