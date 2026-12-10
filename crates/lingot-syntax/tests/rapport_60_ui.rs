//! Rapport du testeur n° 60, composants (10 décembre 2026) : M8 (noms
//! accessibles) et m15 à m22 (formes admises mais cassées au rendu, valeurs
//! non jugées, rôles écrits à la main). Chaque cas reprend un gabarit des
//! fichiers `c1.txt` à `c5.txt` du testeur.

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
    assert!(e.fix.len() > 20, "{src}: no fix");
}

fn html(src: &str) -> String {
    let (t, e) = parse_template(0, "t.html", src);
    assert!(e.is_empty(), "{src}: {e:?}");
    t.nodes
        .iter()
        .map(|n| match n {
            TNode::Text(s) => s.as_str(),
            _ => "?",
        })
        .collect()
}

const FIELD: &str = r#"<label ui="label">T <input ui="input" name="title"></label>"#;

/// M8 : une légende vide, blanche ou réduite à une icône ne nomme pas le
/// groupe.
#[test]
fn m8_a_legend_names_its_group() {
    for (legend, why) in [
        ("<legend></legend>", "is empty"),
        ("<legend>   </legend>", "is empty"),
        (r#"<legend><svg ui="icon star"></svg></legend>"#, "holds only an icon"),
    ] {
        refused(
            &format!(r#"<fieldset ui="fieldset">{legend}{FIELD}</fieldset>"#),
            "E0518",
            &format!("the `<legend>` of a `ui=\"fieldset\"` {why}: the group has no name"),
        );
    }
    refused(
        r#"<fieldset ui="selectbutton"><legend></legend><label><input type="radio" name="a" value="1"> G</label><label><input type="radio" name="a" value="2"> R</label></fieldset>"#,
        "E0518",
        "the `<legend>` of a `ui=\"selectbutton\"` is empty: the group has no name",
    );
    ok(&format!(
        r#"<fieldset ui="fieldset"><legend><svg ui="icon star"></svg><span class="sr-only">Contact</span></legend>{FIELD}</fieldset>"#
    ));
    ok(&format!(
        r#"<fieldset ui="fieldset"><legend>{{{{t 'contact'}}}}</legend>{FIELD}</fieldset>"#
    ));
}

/// M8 : chaque choix d'un `selectbutton` et un `togglebutton` portent un
/// nom : un texte, ou `aria-label` sur le champ.
#[test]
fn m8_a_choice_and_a_toggle_have_a_name() {
    let sb = |a: &str, b: &str| {
        format!(r#"<fieldset ui="selectbutton"><legend>C</legend><label>{a}</label><label>{b}</label></fieldset>"#)
    };
    refused(
        &sb(
            r#"<input type="radio" name="a" value="1">"#,
            r#"<input type="radio" name="a" value="2">"#,
        ),
        "E0518",
        "a choice of a `ui=\"selectbutton\"` is empty: it has no name",
    );
    refused(
        &sb(
            r#"<input type="radio" name="a" value="1"><svg ui="icon star"></svg>"#,
            r#"<input type="radio" name="a" value="2"> B"#,
        ),
        "E0518",
        "a choice of a `ui=\"selectbutton\"` holds only an icon: it has no name",
    );
    ok(&sb(
        r#"<input type="radio" name="a" value="1" aria-label="List"><svg ui="icon list"></svg>"#,
        r#"<input type="radio" name="a" value="2"><svg ui="icon star"></svg><span class="sr-only">Grid</span>"#,
    ));
    refused(
        r#"<label ui="togglebutton"><input type="checkbox" name="b"></label>"#,
        "E0518",
        "a `ui=\"togglebutton\"` is empty: it has no name",
    );
    refused(
        r#"<label ui="togglebutton"><input type="checkbox" name="b"><svg ui="icon star"></svg></label>"#,
        "E0518",
        "a `ui=\"togglebutton\"` holds only an icon: it has no name",
    );
    ok(
        r#"<label ui="togglebutton"><input type="checkbox" name="b" aria-label="Bold"><svg ui="icon star"></svg></label>"#,
    );
    ok(r#"<label ui="togglebutton"><input type="checkbox" name="b"> Bold</label>"#);
}

/// M8 : en-tête d'un panneau, résumé, lien de retour en haut.
#[test]
fn m8_a_header_a_summary_and_a_scrolltop_have_a_name() {
    refused(
        r#"<section ui="panel"><header></header><p>x</p></section>"#,
        "E0518",
        "the `<header>` of a `ui=\"panel\"` is empty: the panel has no title",
    );
    ok(r#"<section ui="panel"><header><button ui="button">Add</button></header><p>x</p></section>"#);
    refused(
        r#"<ul ui="tree"><li><details><summary></summary><ul><li><a href="/">A</a></li></ul></details></li></ul>"#,
        "E0518",
        "a `<summary>` is empty: nothing says what it opens",
    );
    refused(
        "<details><summary> </summary><p>x</p></details>",
        "E0518",
        "a `<summary>` is empty: nothing says what it opens",
    );
    refused(
        r#"<a ui="scrolltop"></a>"#,
        "E0518",
        "a `ui=\"scrolltop\"` link is empty: it has no name",
    );
    refused(
        r#"<a ui="scrolltop"><svg ui="icon arrow-up"></svg></a>"#,
        "E0518",
        "a `<a>` that holds only an icon has no name",
    );
    ok(r#"<a ui="scrolltop" aria-label="Top"><svg ui="icon arrow-up"></svg></a>"#);
    ok(r#"<a ui="scrolltop"><svg ui="icon arrow-up"></svg><span class="sr-only">Top</span></a>"#);
}

/// m15 : formes que la feuille ne sait pas dessiner.
#[test]
fn m15_combinations_the_sheet_cannot_draw_are_refused() {
    refused(
        r#"<span ui="iconfield"><svg ui="icon search"></svg><input ui="input calendar" type="date" name="q" aria-label="q" data-calendar-label="Pick"></span>"#,
        "E0517",
        "a `input calendar` inside a `ui=\"iconfield\"`",
    );
    refused(
        r#"<div ui="inputgroup"><span>#</span><select ui="select filter" name="q" aria-label="q"><option value="a">a</option></select></div>"#,
        "E0517",
        "a `select filter` inside a `ui=\"inputgroup\"`",
    );
    for t in ["date", "time"] {
        refused(
            &format!(r#"<label ui="floatlabel"><input ui="input" type="{t}" name="q"><span>T</span></label>"#),
            "E0517",
            &format!("a `type=\"{t}\"` field in a `ui=\"floatlabel\"`"),
        );
    }
    ok(r#"<label ui="iftalabel"><input ui="input" type="date" name="q"><span>T</span></label>"#);
    refused(
        r#"<label ui="floatlabel"><input ui="input" name="q"><span>T</span><span>U</span></label>"#,
        "E0517",
        "a second `<span>` in a `ui=\"floatlabel\"`",
    );
    refused(
        r#"<div ui="inputgroup"><span>#</span><label ui="floatlabel"><input ui="input" name="q"><span>Q</span></label></div>"#,
        "E0517",
        "a `ui=\"floatlabel\"` inside a `ui=\"inputgroup\"`",
    );
    refused(
        r#"<div ui="inputgroup"><div ui="inputgroup"><input ui="input" name="q" aria-label="q"></div></div>"#,
        "E0517",
        "a `ui=\"inputgroup\"` inside a `ui=\"inputgroup\"`",
    );
    refused(
        r#"<div ui="buttongroup" aria-label="x"><div ui="buttongroup" aria-label="y"><button ui="button">A</button></div></div>"#,
        "E0517",
        "a `ui=\"buttongroup\"` inside a `ui=\"buttongroup\"`",
    );
    // Deux groupes côte à côte, et un bouton dans un formulaire du groupe.
    ok(
        r#"<div ui="buttongroup" aria-label="x"><form><button ui="button">A</button></form><button ui="button">B</button></div><div ui="buttongroup" aria-label="y"><button ui="button">C</button></div>"#,
    );
}

/// m16 : les bornes non écrites d'un curseur sont celles du navigateur.
#[test]
fn m16_a_slider_is_judged_with_the_default_bounds() {
    let s = |a: &str| format!(r#"<input ui="slider" type="range" name="n" aria-label="n" {a}>"#);
    refused(
        &s(r#"value="150""#),
        "E0517",
        "`value=\"150\"` is outside `min` and `max` on a slider",
    );
    refused(
        &s(r#"value="-5""#),
        "E0517",
        "`value=\"-5\"` is outside `min` and `max` on a slider",
    );
    refused(
        &s(r#"max="-5""#),
        "E0517",
        "`min` is not below `max` on a slider (0 and -5)",
    );
    refused(
        &s(r#"min="200""#),
        "E0517",
        "`min` is not below `max` on a slider (200 and 100)",
    );
    ok(&s(r#"min="200" max="300" value="250""#));
    ok(&s(r#"value="50""#));
    // Une borne interpolée n'est pas connue : rien n'est jugé contre elle.
    ok(&s(r#"min="{{lo}}" value="150" max="200""#));
    // m20 : la correction d'un pas nul dit ce qui manque (le message est
    // tenu par un essai de la tranche 5).
    let e = errs(&s(r#"step="0""#));
    assert!(e[0].fix.contains("above zero, or `any`"), "{}", e[0].fix);
}

/// m17 : heure à fraction vide, valeur hors de la plage.
#[test]
fn m17_a_time_value_is_a_time_inside_its_range() {
    let t = |a: &str| format!(r#"<input ui="input" type="time" name="at" aria-label="at" {a}>"#);
    refused(
        &t(r#"value="09:00:00.""#),
        "E0517",
        "`value=\"09:00:00.\"` on a time field is not a time",
    );
    ok(&t(r#"value="09:00:00.5""#));
    ok(&t(r#"value="09:00:00.123""#));
    refused(
        &t(r#"min="09:00" max="17:00" value="20:00""#),
        "E0517",
        "`value=\"20:00\"` is outside `min` and `max` on a time field",
    );
    ok(&t(r#"min="09:00" max="17:00" value="17:00""#));
    // `min` après `max` : la plage passe minuit.
    ok(&t(r#"min="22:00" max="06:00" value="23:30""#));
    refused(
        &t(r#"min="22:00" max="06:00" value="12:00""#),
        "E0517",
        "`value=\"12:00\"` is outside `min` and `max` on a time field",
    );
}

/// m18 : la structure d'un `selectbutton`.
#[test]
fn m18_a_selectbutton_is_one_group_of_one_kind() {
    let sb = |body: &str| format!(r#"<fieldset ui="selectbutton"><legend>C</legend>{body}</fieldset>"#);
    refused(
        &sb(
            r#"<label><input type="radio" name="color" value="a"> G</label><label><input type="radio" name="body" value="b"> R</label>"#,
        ),
        "E0517",
        "radio buttons named `color` and `body` in one `ui=\"selectbutton\"`",
    );
    refused(
        &sb(r#"<label><input type="radio" value="a"> G</label><label><input type="radio" value="b"> R</label>"#),
        "E0517",
        "a radio button without `name` in a `ui=\"selectbutton\"`",
    );
    refused(
        &sb(
            r#"<label><input type="radio" name="a" value="a"> G</label><label><input type="checkbox" name="b" value="b"> R</label>"#,
        ),
        "E0517",
        "radio buttons and check boxes mixed in a `ui=\"selectbutton\"`",
    );
    refused(
        &sb(r#"<label><input type="radio" name="a" value="a"> G</label><label>Orphan</label>"#),
        "E0517",
        "a `ui=\"selectbutton\"` with 2 `<label>`s for 1 fields",
    );
    refused(
        &sb(r#"<label><input type="radio" name="a" value="a"><input type="radio" name="a" value="b"> G</label>"#),
        "E0517",
        "a `ui=\"selectbutton\"` with 1 `<label>`s for 2 fields",
    );
    refused(
        &sb(
            r#"<label><input type="radio" name="a" value="a" checked> G</label><label><input type="radio" name="a" value="b" checked> R</label>"#,
        ),
        "E0517",
        "two radio buttons `checked` in a `ui=\"selectbutton\"`",
    );
    // Des cases de noms différents, plusieurs cochées : un choix multiple.
    ok(&sb(
        r#"<label><input type="checkbox" name="b" checked> B</label><label><input type="checkbox" name="i" checked> I</label>"#,
    ));
    // Une liste : les comptes ne se jugent pas.
    ok(&sb(
        r#"{{#each notes.rows as n}}<label><input type="radio" name="a" value="{{n.id}}"> {{n.title}}</label>{{/each}}"#,
    ));
    // Un seul choix reste admis (essai de la tranche 5).
    ok(&sb(r#"<label><input type="checkbox" name="b"> Bold</label>"#));
}

/// m19 : pas de rôle sans son clavier.
#[test]
fn m19_a_written_role_is_refused_on_native_components() {
    refused(
        r#"<div ui="toolbar" role="toolbar" aria-label="x"><div><button ui="button">A</button></div></div>"#,
        "E0517",
        "`role` on a `ui=\"toolbar\"`",
    );
    refused(
        r#"<ul ui="tree" role="tree"><li><a href="/">A</a></li></ul>"#,
        "E0517",
        "`role` on a `ui=\"tree\"`",
    );
    refused(
        r#"<ul ui="tree"><li role="treeitem"><a href="/">A</a></li></ul>"#,
        "E0517",
        "`role` on a `<li>` inside a `ui=\"tree\"`",
    );
    refused(
        r#"<ul ui="carousel" aria-label="x" role="region"><li>a</li></ul>"#,
        "E0517",
        "`role` on a `ui=\"carousel\"`",
    );
    refused(
        r#"<ul ui="carousel" aria-label="x" aria-roledescription="carousel"><li>a</li></ul>"#,
        "E0517",
        "`aria-roledescription` on a `ui=\"carousel\"`",
    );
    refused(
        r#"<label ui="togglebutton" role="button" aria-pressed="true"><input type="checkbox" name="b"> Bold</label>"#,
        "E0517",
        "`role` on a `ui=\"togglebutton\"`",
    );
    refused(
        r#"<label ui="togglebutton"><input type="checkbox" name="b" aria-pressed="true"> Bold</label>"#,
        "E0517",
        "`aria-pressed` on a `<input>` inside a `ui=\"togglebutton\"`",
    );
}

/// m20 : messages qui disent la faute.
#[test]
fn m20_messages_name_the_fault() {
    refused(
        r#"<label ui="togglebutton"><input type="checkbox" name="b"><input type="checkbox" name="c"> Bold</label>"#,
        "E0517",
        "a `ui=\"togglebutton\"` with 2 check boxes",
    );
    let e = errs(r#"<div ui="buttongroup" role="toolbar" aria-label="x"><button ui="button">A</button></div>"#);
    assert_eq!(e[0].message, "`role` on a `ui=\"buttongroup\"` element: Lingot sets it");
    assert!(e[0].fix.contains("`ui=\"buttongroup\"` (`group`)"), "{}", e[0].fix);
    assert!(!e[0].fix.contains("toast"), "{}", e[0].fix);
    // La fiche dit « un `<time>` en tête » : c'est jugé.
    refused(
        r#"<ol ui="timeline"><li><b>Title</b> <time>2026-01-01</time></li></ol>"#,
        "E0517",
        "a `<time>` that is not the first element of its event in a `ui=\"timeline\"`",
    );
    refused(
        r#"<ol ui="timeline"><li>Title <time>2026-01-01</time></li></ol>"#,
        "E0517",
        "a `<time>` that is not the first element of its event in a `ui=\"timeline\"`",
    );
    refused(
        r#"<ol ui="timeline"><li><time>a</time><time>b</time>x</li></ol>"#,
        "E0517",
        "a `<time>` that is not the first element of its event in a `ui=\"timeline\"`",
    );
    ok(r#"<ol ui="timeline"><li><time>a</time>x</li><li><time>b</time><p>y</p></li><li>z</li></ol>"#);
}

/// m21 : une chronologie horizontale défile ; elle prend le focus.
#[test]
fn m21_a_horizontal_timeline_takes_the_focus() {
    let h = html(r#"<ol ui="timeline horizontal"><li>x</li></ol>"#);
    assert!(h.contains(r#"tabindex="0""#), "{h}");
    let v = html(r#"<ol ui="timeline"><li>x</li></ol>"#);
    assert!(!v.contains("tabindex"), "{v}");
    refused(
        r#"<ol ui="timeline horizontal" tabindex="0"><li>x</li></ol>"#,
        "E0517",
        "`tabindex` on a `ui=\"timeline\"`: Lingot sets it",
    );
}

/// m22 : contenus non jugés.
#[test]
fn m22_contents_are_judged() {
    refused(r#"<span ui="chip"></span>"#, "E0517", "an empty `ui=\"chip\"`");
    ok(r#"<span ui="chip">{{n.title}}</span>"#);
    ok(r#"<span ui="chip"><svg ui="icon tag"></svg></span>"#);
    refused(r#"<a ui="chip">A</a>"#, "E0517", "a `<a ui=\"chip\">` without `href`");
    refused(
        r#"<a ui="chip" href="/">A <form><button><span class="sr-only">Remove</span></button></form></a>"#,
        "E0517",
        "a `<form>` inside a link chip",
    );
    refused(
        r#"<span ui="overlaybadge"><span ui="badge">3</span></span>"#,
        "E0517",
        "a `ui=\"overlaybadge\"` that holds only its badge",
    );
    refused(
        r#"<span ui="overlaybadge"><svg ui="icon bell"></svg><span ui="badge">3</span><span ui="badge">4</span></span>"#,
        "E0517",
        "a second `ui=\"badge\"` in a `ui=\"overlaybadge\"`",
    );
    ok(r#"<span ui="overlaybadge">Inbox<span ui="badge">3</span></span>"#);
    refused(
        r#"<ol ui="timeline">texte nu<li>a</li></ol>"#,
        "E0517",
        "a text outside the `<li>`s of a `ui=\"timeline\"`",
    );
    refused(
        r#"<ul ui="carousel" aria-label="x">texte<li>a</li></ul>"#,
        "E0517",
        "a text outside the `<li>`s of a `ui=\"carousel\"`",
    );
    refused(
        r#"<a ui="scrolltop"><span class="sr-only">Top</span></a><a ui="scrolltop"><span class="sr-only">Top2</span></a>"#,
        "E0517",
        "a second `ui=\"scrolltop\"` in the template",
    );
    refused(
        r#"{{#each notes.rows as n}}<a ui="scrolltop"><span class="sr-only">Top</span></a>{{/each}}"#,
        "E0517",
        "a `ui=\"scrolltop\"` inside `{{#each}}`",
    );
    refused(
        r#"<select ui="listbox" size="99999999" name="c" aria-label="c"><option>a</option></select>"#,
        "E0517",
        "`size=\"99999999\"` on a `ui=\"listbox\"`",
    );
    ok(r#"<select ui="listbox" size="50" name="c" aria-label="c"><option>a</option></select>"#);
}
