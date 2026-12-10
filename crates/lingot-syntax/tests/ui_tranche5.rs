//! Composants d'interface, tranche 5 (10 décembre 2026) : séparateur, groupe
//! de champs, panneau, pastille, champ composé, champ à icône, libellés
//! flottants, curseur, boutons à choix, liste, chronologie, groupe de
//! boutons, pastille superposée, retour en haut, zone défilante, barre
//! d'outils, carrousel, arbre, tableau empilé, champ d'heure.

use lingot_syntax::parse_template;
use lingot_syntax::template::TNode;

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn ok(src: &str) {
    let e = errs(src);
    assert!(e.is_empty(), "{src}: {e:?}");
}

fn refused(src: &str, code: &str, msg: &str) {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty(), "{src}: no fix");
}

/// Le HTML rendu, hors des blocs (les gabarits de ces essais n'en ont pas).
fn html(src: &str) -> String {
    let (t, e) = parse_template(0, "t.html", src);
    assert!(e.is_empty(), "{src}: {e:?}");
    let mut out = String::new();
    for n in &t.nodes {
        match n {
            TNode::Text(s) => out.push_str(s),
            _ => out.push('?'),
        }
    }
    out
}

#[test]
fn a_divider_is_an_hr_or_a_text_between_two_lines() {
    assert!(html(r#"<hr ui="divider">"#).contains(r#"class="ui-divider""#));
    let v = html(r#"<hr ui="divider vertical dotted">"#);
    assert!(
        v.contains(r#"class="ui-divider ui-divider-vertical ui-divider-dotted""#),
        "{v}"
    );
    assert!(v.contains(r#"aria-orientation="vertical""#), "{v}");
    ok(r#"<div ui="divider start">Or</div>"#);
    refused(
        r#"<hr ui="divider start">"#,
        "E0517",
        "option `start` or `end` on an `<hr ui=\"divider\">`",
    );
    refused(
        r#"<div ui="divider vertical">Or</div>"#,
        "E0517",
        "option `vertical` on a `<div ui=\"divider\">`",
    );
    refused(
        r#"<hr ui="divider dashed dotted">"#,
        "E0517",
        "options `dashed` and `dotted` of component `divider` exclude each other",
    );
}

#[test]
fn a_fieldset_and_a_selectbutton_start_with_their_legend() {
    ok(r#"<fieldset ui="fieldset"><legend>Contact</legend><p>x</p></fieldset>"#);
    refused(
        r#"<fieldset ui="fieldset"><p>x</p><legend>Contact</legend></fieldset>"#,
        "E0518",
        "a `<fieldset ui=\"fieldset\">` whose first element is `<p>`, not `<legend>`",
    );
    refused(
        r#"<fieldset ui="fieldset">Contact</fieldset>"#,
        "E0518",
        "a `<fieldset ui=\"fieldset\">` has no `<legend>`",
    );
    let sb = |body: &str| format!(r#"<fieldset ui="selectbutton fluid"><legend>View</legend>{body}</fieldset>"#);
    ok(&sb(
        r#"<label><input type="radio" name="v" value="a" checked> A</label><label><input type="radio" name="v" value="b"> B</label>"#,
    ));
    ok(&sb(r#"<label><input type="checkbox" name="b"> Bold</label>"#));
    refused(&sb(""), "E0517", "a `ui=\"selectbutton\"` without choices");
    refused(&sb("<p>x</p>"), "E0517", "a `<p>` in a `ui=\"selectbutton\"`");
    refused(
        &sb(r#"<label><input type="text" name="v"> A</label>"#),
        "E0517",
        "a `<input>` that is not a plain radio button or check box in a `ui=\"selectbutton\"`",
    );
    refused(
        &sb(r#"<label><input ui="radio" type="radio" name="v"> A</label>"#),
        "E0517",
        "a `<input>` that is not a plain radio button or check box in a `ui=\"selectbutton\"`",
    );
    refused(
        r#"<fieldset ui="selectbutton"><label><input type="radio" name="v"> A</label></fieldset>"#,
        "E0518",
        "a `<fieldset ui=\"selectbutton\">` whose first element is `<label>`, not `<legend>`",
    );
}

#[test]
fn a_panel_starts_with_its_header() {
    ok(r#"<section ui="panel"><header><h2>T</h2></header><p>x</p><footer>f</footer></section>"#);
    refused(
        r#"<section ui="panel"><p>x</p></section>"#,
        "E0517",
        "a `ui=\"panel\"` whose first element is `<p>`, not `<header>`",
    );
    refused(
        r#"<div ui="panel">x</div>"#,
        "E0517",
        "a `ui=\"panel\"` has no `<header>`",
    );
}

#[test]
fn a_chip_with_a_remove_button_names_it() {
    ok(r#"<span ui="chip"><svg ui="icon tag"></svg> Work</span>"#);
    ok(
        r#"<span ui="chip">Ada <button><svg ui="icon times"></svg><span class="sr-only">Remove Ada</span></button></span>"#,
    );
    refused(
        r#"<span ui="chip">Ada <button><svg ui="icon times"></svg></button></span>"#,
        "E0518",
        "a `<button>` that holds only an icon has no name",
    );
}

#[test]
fn an_input_group_joins_one_field() {
    ok(r#"<span ui="inputgroup"><span>€</span><input ui="input" name="p" aria-label="Price"></span>"#);
    ok(
        r#"<div ui="inputgroup"><select ui="select" name="c" aria-label="C"><option>a</option></select><button ui="button">Go</button></div>"#,
    );
    refused(
        r#"<span ui="inputgroup"><span>€</span></span>"#,
        "E0517",
        "a `ui=\"inputgroup\"` with 0 fields",
    );
    refused(
        r#"<div ui="inputgroup"><input ui="input" name="a" aria-label="A"><input ui="input" name="b" aria-label="B"></div>"#,
        "E0517",
        "a `ui=\"inputgroup\"` with 2 fields",
    );
    refused(
        r#"<div ui="inputgroup"><input name="a" aria-label="A"></div>"#,
        "E0517",
        "a `<input>` in a `ui=\"inputgroup\"` without `ui=\"input\"` or `ui=\"select\"`",
    );
}

#[test]
fn an_icon_field_holds_an_icon_and_a_field() {
    ok(r#"<span ui="iconfield"><svg ui="icon search"></svg><input ui="input" name="q" aria-label="Search"></span>"#);
    ok(r#"<span ui="iconfield"><input ui="input" name="q" aria-label="Search"><svg ui="icon search"></svg></span>"#);
    refused(
        r#"<span ui="iconfield"><input ui="input" name="q" aria-label="Search"></span>"#,
        "E0517",
        "a `ui=\"iconfield\"` without an icon",
    );
    refused(
        r#"<span ui="iconfield"><svg ui="icon search"></svg><textarea ui="textarea" name="q" aria-label="S"></textarea></span>"#,
        "E0517",
        "a `<textarea>` in a `ui=\"iconfield\"` without `ui=\"input\"`",
    );
}

#[test]
fn a_float_label_gets_its_placeholder_from_lingot() {
    let h = html(r#"<label ui="floatlabel"><input ui="input" name="email"><span>Email</span></label>"#);
    assert!(
        h.contains(r#"<input name="email" class="ui-inputtext" placeholder=" ">"#),
        "{h}"
    );
    let h = html(r#"<label ui="floatlabel on"><textarea ui="textarea" name="b"></textarea><span>Body</span></label>"#);
    assert!(h.contains(r#"placeholder=" ""#), "{h}");
    // Seul le champ du libellé flottant le reçoit.
    let h = html(
        r#"<label ui="floatlabel in"><input ui="input" name="a"><span>A</span></label><label ui="label">B <input ui="input" name="b"></label>"#,
    );
    assert_eq!(h.matches("placeholder").count(), 1, "{h}");
    refused(
        r#"<label ui="floatlabel"><input ui="input" name="e" placeholder="you@example.org"><span>Email</span></label>"#,
        "E0517",
        "`placeholder` on the field of a `ui=\"floatlabel\"`: Lingot sets it",
    );
    refused(
        r#"<label ui="floatlabel"><span>Email</span><input ui="input" name="e"></label>"#,
        "E0517",
        "the text of a `ui=\"floatlabel\"` is not in a `<span>` after its field",
    );
    refused(
        r#"<label ui="floatlabel">Email <input ui="input" name="e"></label>"#,
        "E0517",
        "the text of a `ui=\"floatlabel\"` is not in a `<span>` after its field",
    );
    refused(
        r#"<label ui="floatlabel"><select ui="select" name="e"><option>a</option></select><span>E</span></label>"#,
        "E0517",
        "a `<select>` in a `ui=\"floatlabel\"` that is not a direct `ui` field",
    );
    refused(
        r#"<label ui="floatlabel"><span>E</span></label>"#,
        "E0517",
        "a `ui=\"floatlabel\"` with 0 fields",
    );
    // `iftalabel` accepte une liste et un `placeholder`, sans en poser.
    let h = html(
        r#"<label ui="iftalabel"><select ui="select" name="c"><option>a</option></select><span>Color</span></label>"#,
    );
    assert!(!h.contains("placeholder"), "{h}");
    ok(r#"<label ui="iftalabel"><input ui="input" name="t" placeholder="Groceries"><span>Title</span></label>"#);
}

#[test]
fn a_slider_has_numeric_bounds_in_order() {
    ok(
        r#"<label ui="label">Size <input ui="slider fluid" type="range" name="s" min="0" max="10" step="0.5" value="3"></label>"#,
    );
    ok(r#"<label ui="label">Size <input ui="slider" type="range" name="s" min="{{params.lo}}" step="any"></label>"#);
    refused(
        r#"<input ui="slider" type="range" name="s">"#,
        "E0518",
        "form field has no label",
    );
    refused(
        r#"<label ui="label">S <input ui="slider" type="range" name="s" min="ten"></label>"#,
        "E0517",
        "`min=\"ten\"` on a slider is not a number",
    );
    refused(
        r#"<label ui="label">S <input ui="slider" type="range" name="s" step="0"></label>"#,
        "E0517",
        "`step=\"0\"` on a slider is not a number",
    );
    refused(
        r#"<label ui="label">S <input ui="slider" type="range" name="s" min="5" max="5"></label>"#,
        "E0517",
        "`min` is not below `max` on a slider (5 and 5)",
    );
    refused(
        r#"<label ui="label">S <input ui="slider" type="range" name="s" min="0" max="5" value="9"></label>"#,
        "E0517",
        "`value=\"9\"` is outside `min` and `max` on a slider",
    );
    refused(
        r#"<label ui="label">S <input ui="slider" name="s"></label>"#,
        "E0517",
        "component `slider` does not go on `<input type=\"\">`",
    );
}

#[test]
fn a_toggle_button_holds_one_plain_check_box() {
    ok(r#"<label ui="togglebutton small"><input type="checkbox" name="b"> Bold</label>"#);
    refused(
        r#"<label ui="togglebutton">Bold</label>"#,
        "E0517",
        "a `ui=\"togglebutton\"` without its check box",
    );
    refused(
        r#"<label ui="togglebutton"><input type="radio" name="b"> Bold</label>"#,
        "E0517",
        "a `<input>` that is not a plain check box in a `ui=\"togglebutton\"`",
    );
}

#[test]
fn a_listbox_shows_several_options() {
    ok(r#"<label ui="label">C <select ui="listbox" name="c" size="4"><option>a</option></select></label>"#);
    ok(r#"<label ui="label">C <select ui="listbox fluid" name="c" multiple><option>a</option></select></label>"#);
    ok(r#"<label ui="label">C <select ui="listbox" name="c" size="{{params.n}}"><option>a</option></select></label>"#);
    for bad in ["", r#" size="1""#, r#" size="x""#] {
        refused(
            &format!(r#"<label ui="label">C <select ui="listbox" name="c"{bad}><option>a</option></select></label>"#),
            "E0517",
            "a `ui=\"listbox\"` without `size` of 2 or more, nor `multiple`",
        );
    }
}

#[test]
fn lists_hold_items_only() {
    ok(r#"<ol ui="timeline"><li><time>9:00</time>Start</li>{{#each rows as r}}<li>{{r.x}}</li>{{/each}}</ol>"#);
    ok(r#"<ol ui="timeline horizontal"><li>a</li></ol>"#);
    refused(
        r#"<ol ui="timeline"><div>x</div></ol>"#,
        "E0517",
        "a `<div>` in a `ui=\"timeline\"`",
    );
    let c = html(r#"<ul ui="carousel wide" aria-label="Featured"><li>a</li></ul>"#);
    assert!(c.contains(r#"tabindex="0""#), "{c}");
    refused(
        r#"<ul ui="carousel" aria-label="F"><p>x</p></ul>"#,
        "E0517",
        "a `<p>` in a `ui=\"carousel\"`",
    );
    refused(
        r#"<ul ui="carousel"><li>a</li></ul>"#,
        "E0518",
        "a `ui=\"carousel\"` has no name",
    );
    refused(
        r#"<ul ui="carousel" aria-label="F" tabindex="-1"><li>a</li></ul>"#,
        "E0517",
        "`tabindex` on a `ui=\"carousel\"`: Lingot sets it",
    );
}

#[test]
fn groups_and_regions_are_named() {
    let g = html(
        r#"<div ui="buttongroup" aria-label="View"><button ui="button">A</button><button ui="button">B</button></div>"#,
    );
    assert!(g.contains(r#"role="group""#), "{g}");
    refused(
        r#"<div ui="buttongroup"><button ui="button">A</button></div>"#,
        "E0518",
        "a `ui=\"buttongroup\"` has no name",
    );
    refused(
        r#"<div ui="buttongroup" aria-label="V" role="toolbar"><button ui="button">A</button></div>"#,
        "E0517",
        "`role` on a `ui=\"buttongroup\"` element: Lingot sets it",
    );
    let p = html(r#"<div ui="scrollpanel" aria-labelledby="h"><p>x</p></div><h2 id="h">Log</h2>"#);
    assert!(p.contains(r#"tabindex="0" role="region""#), "{p}");
    refused(
        r#"<div ui="scrollpanel"><p>x</p></div>"#,
        "E0518",
        "a `ui=\"scrollpanel\"` has no name",
    );
    refused(
        r#"<div ui="scrollpanel" aria-label="L" tabindex="-1"><p>x</p></div>"#,
        "E0517",
        "`tabindex` on a `ui=\"scrollpanel\"`: Lingot sets it",
    );
    ok(r#"<div ui="toolbar"><div><button ui="button">New</button></div><div>x</div></div>"#);
}

#[test]
fn an_overlay_badge_holds_a_badge() {
    ok(r#"<a href="/"><span ui="overlaybadge"><svg ui="icon bell"></svg><span ui="badge">3</span></span> Alerts</a>"#);
    refused(
        r#"<span ui="overlaybadge"><svg ui="icon bell"></svg></span>"#,
        "E0517",
        "a `ui=\"overlaybadge\"` without a `ui=\"badge\"`",
    );
}

#[test]
fn scroll_top_goes_to_top_and_is_named() {
    let h = html(r#"<a ui="scrolltop"><svg ui="icon arrow-up"></svg><span class="sr-only">Top</span></a>"#);
    assert!(h.contains(r##"href="#top""##), "{h}");
    refused(
        r##"<a ui="scrolltop" href="#"><svg ui="icon arrow-up"></svg><span class="sr-only">Top</span></a>"##,
        "E0517",
        "`href` on a `ui=\"scrolltop\"`: Lingot sets it",
    );
    refused(
        r#"<a ui="scrolltop"><svg ui="icon arrow-up"></svg></a>"#,
        "E0518",
        "a `<a>` that holds only an icon has no name",
    );
}

#[test]
fn a_tree_branch_starts_with_its_summary() {
    ok(
        r#"<ul ui="tree"><li><details open><summary>Work</summary><ul><li><a href="/">A</a></li></ul></details></li><li><span>B</span></li></ul>"#,
    );
    refused(
        r#"<ul ui="tree"><li><details><ul><li>A</li></ul></details></li></ul>"#,
        "E0517",
        "a `<details>` whose first element is `<ul>`, not `<summary>`",
    );
}

#[test]
fn a_stacked_table_labels_every_cell() {
    let t = |cells: &str| {
        format!(
            r#"<table ui="datatable stack"><thead><tr><th>Name</th><th>Code</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr>{cells}</tr>{{{{else}}}}<tr><td colspan="2" ui="empty">None.</td></tr>{{{{/each}}}}</tbody></table>"#
        )
    };
    ok(&t(
        r#"<td data-label="Name">{{r.name}}</td><td data-label="{{t 'code'}}">{{r.code}}</td>"#,
    ));
    refused(
        &t(r#"<td data-label="Name">{{r.name}}</td><td>{{r.code}}</td>"#),
        "E0518",
        "a cell of a `datatable stack` without `data-label`",
    );
    refused(
        &t(r#"<td data-label=" ">{{r.name}}</td>"#),
        "E0518",
        "a cell of a `datatable stack` without `data-label`",
    );
    // Un tableau ordinaire après un tableau empilé n'en hérite pas.
    ok(&format!(
        "{}<table ui=\"datatable\"><tbody>{{{{#each rows.rows as r}}}}<tr><td>{{{{r.name}}}}</td></tr>{{{{/each}}}}</tbody></table>",
        t(r#"<td data-label="Name">{{r.name}}</td>"#)
    ));
    refused(
        r#"<table ui="datatable stack editable" aria-label="G"><tbody></tbody></table>"#,
        "E0517",
        "options `stack` and `editable` exclude each other",
    );
}

#[test]
fn a_time_field_takes_times() {
    ok(
        r#"<label ui="label">Start <input ui="input" type="time" name="s" min="08:00" max="18:30:00" step="900" value="09:15"></label>"#,
    );
    ok(r#"<label ui="label">Start <input ui="input" type="time" name="s" value=""></label>"#);
    for (attr, v) in [("min", "8:00"), ("max", "24:00"), ("value", "09:60"), ("min", "noon")] {
        refused(
            &format!(r#"<label ui="label">S <input ui="input" type="time" name="s" {attr}="{v}"></label>"#),
            "E0517",
            &format!("`{attr}=\"{v}\"` on a time field is not a time"),
        );
    }
    refused(
        r#"<label ui="label">S <input ui="input" type="time" name="s" step="-60"></label>"#,
        "E0517",
        "`step=\"-60\"` on a time field",
    );
    let e = errs(r#"<input ui="timepicker" name="s">"#);
    assert!(
        e[0].fix.contains("type=\\\"time\\\"") || e[0].fix.contains("type=\"time\""),
        "{}",
        e[0].fix
    );
}

#[test]
fn new_names_lead_to_the_components() {
    for (name, to) in [
        ("splitbutton", "buttongroup"),
        ("segmented", "selectbutton"),
        ("treeview", "tree"),
        ("backtotop", "scrolltop"),
        ("inlinemessage", "message simple small"),
        ("separator", "divider"),
    ] {
        let e = errs(&format!(r#"<div ui="{name}">x</div>"#));
        assert!(
            e[0].fix.contains(&format!("did you mean `{to}`?")),
            "{name}: {}",
            e[0].fix
        );
    }
}
