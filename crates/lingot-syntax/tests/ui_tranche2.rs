//! Composants de la tranche 2 (9 décembre 2026) : icônes, surcouches,
//! infobulle, commandes d'invocation.

use lingot_syntax::parse_template;
use lingot_syntax::template::{TNode, Template};

fn parse(src: &str) -> Template {
    let (t, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{errs:?}");
    t
}

fn err(src: &str) -> (String, String, String) {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    (e.code.to_string(), e.message.clone(), e.fix.clone())
}

fn text(t: &Template) -> String {
    let mut out = String::new();
    for n in &t.nodes {
        match n {
            TNode::Text(s) => out.push_str(s),
            TNode::Out { path, .. } => out.push_str(&format!("{{{{{}}}}}", path.join("."))),
            _ => out.push('?'),
        }
    }
    out
}

#[test]
fn an_icon_is_drawn_in_the_page() {
    let t = parse(r#"<svg ui="icon check"></svg>"#);
    let h = text(&t);
    assert!(h.starts_with(r#"<svg class="ui-icon" viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" focusable="false" aria-hidden="true"><path d=""#), "{h}");
    assert!(h.ends_with("\"/></svg>"), "{h}");
    // Écrite fermée : même rendu.
    assert_eq!(text(&parse(r#"<svg ui="icon check" />"#)), h);
    // Options : style, plein, taille, classes de l'auteur.
    let h = text(&parse(
        r#"<svg ui="icon heart solid large" class="text-red-600"></svg>"#,
    ));
    assert!(
        h.starts_with(r#"<svg class="ui-icon ui-icon-lg text-red-600" viewBox"#),
        "{h}"
    );
    assert!(h.contains(r#"fill="currentColor""#) && !h.contains("stroke="), "{h}");
    let h = text(&parse(r#"<svg ui="icon check sharp bold"></svg>"#));
    assert!(
        h.contains(r#"stroke-width="2" stroke-linecap="square" focusable"#),
        "{h}"
    );
    // Nommée : une image.
    let h = text(&parse(r#"<svg ui="icon bell" aria-label="Notifications"></svg>"#));
    assert!(h.contains(r#" role="img""#) && !h.contains("aria-hidden"), "{h}");
}

#[test]
fn an_unknown_icon_gets_its_closest_name() {
    let (code, msg, fix) = err(r#"<svg ui="icon chek"></svg>"#);
    assert_eq!((code.as_str(), msg.as_str()), ("E0517", "unknown icon `chek`"));
    assert!(fix.contains("`check`"), "{fix}");
    let (_, _, fix) = err(r#"<svg ui="icon pi-times"></svg>"#);
    assert!(fix.contains("without the font prefix"), "{fix}");
    let (_, msg, _) = err(r#"<svg ui="icon large"></svg>"#);
    assert_eq!(msg, "an icon needs a name before its option `large`");
    let (_, msg, _) = err(r#"<svg ui="icon"></svg>"#);
    assert_eq!(msg, "an icon needs a name");
    let (_, msg, _) = err(r#"<svg ui="icon star solid bold"></svg>"#);
    assert_eq!(msg, "options `solid` and a weight exclude each other");
    let (_, msg, _) = err(r#"<span ui="icon star"></span>"#);
    assert_eq!(msg, "component `icon` does not go on `<span>`");
}

#[test]
fn an_icon_is_empty_and_its_drawing_is_lingots() {
    let (code, msg, _) = err(r#"<svg ui="icon check"><path d="M0 0"/></svg>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0517", "an icon `<svg ui=\"icon ...\">` has content")
    );
    let (_, msg, _) = err(r#"<svg ui="icon check" width="24"></svg>"#);
    assert_eq!(msg, "`width` on an icon: Lingot sets it");
    let (_, msg, _) = err(r#"<svg ui="icon check" aria-hidden="true"></svg>"#);
    assert_eq!(msg, "`aria-hidden` on an icon: Lingot sets it");
}

#[test]
fn a_button_with_only_an_icon_needs_a_name() {
    let (code, msg, fix) = err(r#"<button ui="button"><svg ui="icon trash"></svg></button>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0518", "a `<button>` that holds only an icon has no name")
    );
    assert!(
        fix.contains("ui=\\\"tooltip\\\"") || fix.contains("ui=\"tooltip\""),
        "{fix}"
    );
    let (_, msg, _) = err(r#"<a href="/x"> <svg ui="icon cog"></svg> </a>"#);
    assert_eq!(msg, "a `<a>` that holds only an icon has no name");
    // Nommé : par un texte, une sortie, un texte caché, une infobulle,
    // `aria-label`, ou l'icône elle-même.
    for ok in [
        r#"<button><svg ui="icon trash"></svg> Delete</button>"#,
        r#"<button><svg ui="icon trash"></svg>{{label}}</button>"#,
        r#"<button><svg ui="icon trash"></svg><span class="sr-only">Delete</span></button>"#,
        r#"<button ui="button text"><svg ui="icon trash"></svg><span ui="tooltip">Delete</span></button>"#,
        r#"<button aria-label="Delete"><svg ui="icon trash"></svg></button>"#,
        r#"<a href="/x"><svg ui="icon trash" aria-label="Delete"></svg></a>"#,
        r#"<a href="/x">{{#if x}}<svg ui="icon check"></svg>{{/if}} Done</a>"#,
    ] {
        parse(ok);
    }
}

#[test]
fn a_tooltip_lives_in_what_it_describes() {
    let h = text(&parse(
        r#"<a href="/s"><svg ui="icon cog"></svg><span ui="tooltip bottom">Settings</span></a>"#,
    ));
    assert!(
        h.contains(r#"<span class="ui-tooltip ui-tooltip-bottom">Settings</span>"#),
        "{h}"
    );
    let h = text(&parse(
        r#"<button><svg ui="icon cog"></svg><span ui="tooltip">Settings</span></button>"#,
    ));
    assert!(h.contains(r#"class="ui-tooltip ui-tooltip-top""#), "{h}");
    let (code, msg, _) = err(r#"<p><span ui="tooltip">Hi</span></p>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0517", "a tooltip outside a `<button>` or `<a>`")
    );
}

#[test]
fn a_dialog_is_named_targeted_and_also_a_popover() {
    let t = parse(
        r#"<button ui="button danger" commandfor="confirm" command="show-modal">Delete</button>
<dialog ui="dialog small" id="confirm" aria-labelledby="confirm-title"><h2 id="confirm-title">Sure?</h2>
<footer><button commandfor="confirm" command="close">Cancel</button></footer></dialog>"#,
    );
    let h = text(&t);
    assert!(h.contains(r#"commandfor="confirm" command="show-modal" popovertarget="confirm" popovertargetaction="show" class="ui-button ui-button-danger">"#), "{h}");
    assert!(
        h.contains(
            r#"<dialog id="confirm" aria-labelledby="confirm-title" class="ui-dialog ui-dialog-sm" popover="auto">"#
        ),
        "{h}"
    );
    assert!(
        h.contains(r#"command="close" popovertarget="confirm" popovertargetaction="hide">"#),
        "{h}"
    );
    // Rapport n° 47 (9 décembre 2026), changement délibéré : une cible
    // interpolée est refusée (la spécification dit « `id` littéral »,
    // vérifié sur la page).
    let (code, msg, _) = err(r#"<button commandfor="d-{{p.id}}" command="show-modal">X</button>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0501", "`commandfor` holds an interpolation")
    );
    // Sans nom, sans id : refusés.
    let (code, msg, _) = err(r#"<dialog ui="dialog" id="d"></dialog>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0518", "a `ui=\"dialog\"` has no name")
    );
    let (code, msg, _) = err(r#"<dialog ui="drawer right" aria-label="Menu"></dialog>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0517", "a `ui=\"drawer\"` element has no literal `id`")
    );
    let (_, msg, _) = err(r#"<div ui="menu"></div>"#);
    assert_eq!(msg, "a `ui=\"menu\"` element has no literal `id`");
}

#[test]
fn a_drawer_menu_and_toast_get_their_defaults() {
    let h = text(&parse(
        r#"<dialog ui="drawer" id="nav" aria-label="Navigation"></dialog>"#,
    ));
    assert!(h.contains(r#"class="ui-drawer ui-drawer-left" popover="auto""#), "{h}");
    let h = text(&parse(r#"<div ui="menu end" id="account"><a href="/me">Me</a></div>"#));
    assert!(h.contains(r#"class="ui-menu ui-menu-end" popover="auto""#), "{h}");
    // Rapport n° 47 (9 décembre 2026), changement délibéré : en bas à droite
    // par défaut (la notification ne couvre plus l'en-tête), et une
    // notification `sticky` est un `<dialog>` qu'un bouton ferme.
    let h = text(&parse(r#"<div ui="toast success">Published</div>"#));
    assert_eq!(
        h,
        r#"<div class="ui-toast ui-toast-success ui-toast-bottom-right" role="status">Published</div>"#
    );
    let h = text(&parse(
        r#"<dialog ui="toast error top-center sticky" id="t">No<button commandfor="t" command="close">Close</button></dialog>"#,
    ));
    assert!(
        h.starts_with(r#"<dialog id="t" class="ui-toast ui-toast-error ui-toast-top-center ui-toast-sticky" open="" role="alert">No"#),
        "{h}"
    );
    let h = text(&parse(
        r#"<details ui="accordion" name="faq"><summary>Q</summary><p>A</p></details>"#,
    ));
    assert!(h.starts_with(r#"<details name="faq" class="ui-accordion">"#), "{h}");
}

#[test]
fn commands_are_the_browsers_own() {
    let (code, msg, fix) = err(r#"<button commandfor="d" command="--spin">X</button>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        (
            "E0501",
            "custom command `--spin`: only the commands of the browser are allowed"
        )
    );
    assert!(fix.contains("`show-modal`"), "{fix}");
    let (_, msg, _) = err(r#"<button commandfor="d" command="open">X</button>"#);
    assert_eq!(msg, "unknown command `open`");
    let (_, msg, _) = err(r#"<button command="close">X</button>"#);
    assert_eq!(msg, "a button with `command` or `commandfor` needs both");
    let (_, msg, _) = err(r#"<div commandfor="d" command="close">X</div>"#);
    assert_eq!(msg, "`command` and `commandfor` on `<div>`");
    // Rapport n° 47 (9 décembre 2026), changement délibéré : un
    // `popovertarget` écrit par l'auteur sur un bouton à commande est refusé
    // (Lingot le pose ; celui de l'auteur l'emportait et cassait le repli).
    let (code, msg, _) = err(r#"<button commandfor="d" command="toggle-popover" popovertarget="d">X</button>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0501", "`popovertarget` on a button with a command: Lingot sets it")
    );
}

#[test]
fn a_button_that_shows_only_an_icon_is_square() {
    let t = parse(r#"<button ui="button text"><svg ui="icon trash"></svg><span ui="tooltip">Delete</span></button>"#);
    let h = text(&t);
    assert!(
        h.starts_with(r#"<button class="ui-button ui-button-icon-only ui-button-text">"#),
        "{h}"
    );
    assert!(t.ui.iter().any(|u| u.classes.contains(&"ui-button-icon-only")));
    let h = text(&parse(
        r#"<a ui="button" href="/n"><svg ui="icon bell"></svg><span class="sr-only">Notifications</span></a>"#,
    ));
    assert!(h.contains("ui-button-icon-only"), "{h}");
    // Un texte visible : un bouton ordinaire.
    let h = text(&parse(r#"<button ui="button"><svg ui="icon plus"></svg> New</button>"#));
    assert!(!h.contains("icon-only"), "{h}");
}

#[test]
fn a_filtered_select_is_a_select() {
    let h = text(&parse(
        r#"<label ui="label">Country <select ui="select filter fluid" name="c"><option>A</option></select></label>"#,
    ));
    assert!(
        h.contains(r#"class="ui-select ui-select-filter ui-select-fluid""#),
        "{h}"
    );
}
