//! Graphiques (`ui="chart"`, 14 décembre 2026) : ce que `lingot check`
//! vérifie d'un graphique contre le schéma, la vue et la page, et ce que sa
//! feuille pèse.

use lingot_check::{Checked, SourceSet, check};
use lingot_ui::components::{CHART_MAX_POINTS, chart_classes, expand};

const TOML: &str =
    "name = \"shop\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
enum region ('north', 'south');
table sales (id id primary key, month date not null, at timestamp not null, label text not null,
  region region not null, amount decimal(2) not null, units int, paid bool not null);
view by_month() as
  select s.id, s.month, s.at, s.label, s.region, s.amount, s.units, s.paid from sales s
  order by s.month, s.id limit 200 scan (sales);
policy by_month: public;
view all_sales() as
  select s.id, s.month, s.amount from sales s order by s.id limit 1000 scan (sales);
policy all_sales: public;
view paged() as
  select s.id, s.month, s.amount from sales s order by s.id page 50 scan (sales);
policy paged: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (cursor text = null)
  load sales = by_month()
  load every = all_sales()
  load some = paged(cursor => :cursor)
  render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>";

const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";

const CHART: &str = "<h1>Sales</h1>
<figure ui=\"chart bar\" lang=\"en\" aria-label=\"Sales by month\" data-chart-labels=\"Month|Sales|Data|No sale yet\">
{{#each sales.rows as s}}<data data-x=\"{{s.month}}\" data-y=\"{{s.amount}}\" data-series=\"{{s.region}}\"></data>{{/each}}
</figure>";

fn run_with(toml: &str, home: &str) -> Checked {
    let res = check(&SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
        assert!(e.message.is_ascii() || e.message.contains('`'), "{e:?}");
    }
    res
}

fn run(home: &str) -> Checked {
    run_with(TOML, home)
}

fn refused(home: &str, code: &str, msg: &str) {
    let res = run(home);
    let e = res.errors.first().unwrap_or_else(|| panic!("no error for {home}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{:?}", res.errors);
}

fn ops(res: &Checked) -> String {
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = res.program.as_ref().unwrap();
    let page = p.pages.iter().find(|pg| pg.path == "/").unwrap();
    format!("{:?}", page.template)
}

#[test]
fn a_chart_compiles_to_one_operation_and_no_script() {
    let res = run(CHART);
    let ops = ops(&res);
    assert_eq!(ops.matches("Chart(ChartOp").count(), 1, "{ops}");
    for part in [
        "kind: Bar",
        "horizontal: false",
        "stacked: false",
        "size: 1",
        "max: 500",
        "locale: Some(0)",
        "Date))",
        "Enum(",
    ] {
        assert!(ops.contains(part), "{part} in {ops}");
    }
    // Le `<data>` n'est pas écrit : le serveur dessine.
    assert!(!ops.contains("<data"), "{ops}");
    let p = res.program.as_ref().unwrap();
    let sheet = p.stylesheet.as_ref().unwrap();
    let css = String::from_utf8_lossy(&sheet.css);
    for class in [
        ".ui-chart-legend",
        ".ui-chart-s8",
        ".ui-chart-h3",
        ".ui-chart-data",
        "@container",
    ] {
        assert!(css.contains(class), "{class}");
    }
    // Rien d'un autre type de graphique, et aucun script.
    for class in [
        ".ui-chart-round",
        ".ui-chart-dot",
        ".ui-chart-sparkline",
        ".ui-chart-label",
    ] {
        assert!(!css.contains(class), "{class}");
    }
    assert!(sheet.scripts.is_empty(), "a chart calls no module");
}

#[test]
fn a_page_without_chart_carries_nothing_of_it() {
    let res = run("<h1>Sales</h1><p>None</p>");
    let p = res.program.as_ref().unwrap();
    let css = String::from_utf8_lossy(&p.stylesheet.as_ref().unwrap().css);
    assert!(
        !css.contains("ui-chart"),
        "the sheet of an application without chart names it"
    );
    assert!(
        !css.contains("#257de0"),
        "the series colors are in the sheet without chart"
    );
}

#[test]
fn every_type_and_option_compiles() {
    for (ui, element, extra, part) in [
        ("chart", "figure", "", "kind: Bar"),
        (
            "chart bar horizontal stacked large",
            "div",
            "",
            "horizontal: true, stacked: true, zero: false, size: 2",
        ),
        ("chart line zero small", "figure", "", "zero: true, size: 0"),
        ("chart area stacked", "figure", "", "kind: Area"),
    ] {
        let home = CHART
            .replace("ui=\"chart bar\"", &format!("ui=\"{ui}\""))
            .replace("figure", element)
            .replace(" lang=\"en\"", &format!(" lang=\"en\"{extra}"));
        let ops = ops(&run(&home));
        assert!(ops.contains(part), "{ui}: {part} in {ops}");
    }
    for kind in ["pie", "donut"] {
        let home = CHART
            .replace("chart bar", &format!("chart {kind}"))
            .replace(" data-series=\"{{s.region}}\"", "");
        assert!(ops(&run(&home)).contains("series: None"));
    }
    // Un sparkline : sur un `<span>`, sans textes, sans langue, sans axe.
    let spark = "<h1>Sales</h1><p>Trend <span ui=\"chart sparkline\" aria-label=\"Sales\">{{#each sales.rows as s}}<data data-y=\"{{s.units}}\"></data>{{/each}}</span></p>";
    let ops = ops(&run(spark));
    for part in ["kind: Sparkline", "x: None", "locale: None"] {
        assert!(ops.contains(part), "{part} in {ops}");
    }
    assert!(
        expand("chart sparkline", "span", None)
            .unwrap()
            .attrs
            .contains(&("role", "img"))
    );
    assert!(expand("chart", "div", None).unwrap().attrs.contains(&("role", "group")));
    assert!(
        expand("chart", "figure", None)
            .unwrap()
            .classes
            .contains(&"ui-chart-bar")
    );
}

#[test]
fn a_chart_reads_typed_columns() {
    refused(
        &CHART.replace("{{s.amount}}", "{{s.label}}"),
        "E0549",
        "`data-y` reads `s.label`, which is not an `int` nor a `decimal`",
    );
    refused(
        &CHART.replace("{{s.month}}", "{{s.paid}}"),
        "E0549",
        "`data-x` reads `s.paid`, which is not a text, an `enum`, a `date`, a `timestamp` nor a number",
    );
    refused(
        &CHART.replace("{{s.region}}", "{{s.units}}"),
        "E0549",
        "`data-series` reads `s.units`, which is not a `text` nor an `enum`",
    );
    // Chaque type admis de l'axe.
    for col in ["month", "at", "label", "region", "units", "amount"] {
        let res = run(&CHART.replace("{{s.month}}", &format!("{{{{s.{col}}}}}")));
        assert!(res.errors.is_empty(), "{col}: {:?}", res.errors);
    }
    refused(
        &CHART.replace("{{s.amount}}", "{{s.nope}}"),
        "E0505",
        "`s` has no field `nope`",
    );
}

#[test]
fn a_chart_bounds_its_points_and_the_bound_is_declared() {
    let many = CHART
        .replace("sales.rows", "every.rows")
        .replace(" data-series=\"{{s.region}}\"", "");
    let res = run(&many);
    let e = res.errors.first().expect("a view of 1000 rows in a chart of 500");
    assert_eq!(e.code, "E0549");
    assert_eq!(
        e.message,
        format!("the view of this chart returns up to 1000 rows, the chart draws {CHART_MAX_POINTS} points at most")
    );
    // La correction proposée compile.
    assert!(e.fix.contains("data-chart-max=\"1000\""), "{}", e.fix);
    let raised = many.replace(" lang=\"en\"", " lang=\"en\" data-chart-max=\"1000\"");
    assert!(ops(&run(&raised)).contains("max: 1000"));
    // Une borne déclarée sous celle de la vue est la même faute, à la
    // position de la borne.
    let low = many.replace(" lang=\"en\"", " lang=\"en\" data-chart-max=\"100\"");
    assert_eq!(run(&low).errors[0].code, "E0549");
    // Une vue paginée n'a pas de `limit` écrit : le serveur s'arrête à la
    // borne.
    let paged = many.replace("every.rows", "some.rows");
    assert!(ops(&run(&paged)).contains("max: 500"));
    for bad in ["0", "many", "10001", "{{params.cursor}}", ""] {
        refused(
            &many.replace(" lang=\"en\"", &format!(" lang=\"en\" data-chart-max=\"{bad}\"")),
            "E0549",
            "`data-chart-max` is not a number of points",
        );
    }
}

#[test]
fn the_shape_of_a_chart_is_checked() {
    let cases: [(String, &str, &str); 17] = [
        (
            CHART.replace(" aria-label=\"Sales by month\"", ""),
            "E0518",
            "a `ui=\"chart\"` has no name",
        ),
        (
            CHART.replace(" data-chart-labels=\"Month|Sales|Data|No sale yet\"", ""),
            "E0518",
            "a `ui=\"chart\"` has no texts",
        ),
        (
            CHART.replace("Month|Sales|Data|No sale yet", "Month|Sales"),
            "E0518",
            "`data-chart-labels` names 2 texts, a chart takes 4 to 5",
        ),
        (
            CHART.replace("Month|Sales|Data|No sale yet", "Month||Data|None"),
            "E0518",
            "text 2 of `data-chart-labels` is empty",
        ),
        (
            CHART.replace(" lang=\"en\"", ""),
            "E0549",
            "a `ui=\"chart\"` has no language: the application declares no `[i18n]`",
        ),
        (
            CHART.replace("lang=\"en\"", "lang=\"xx\""),
            "E0549",
            "`lang=\"xx\"` on a chart names an unknown language",
        ),
        (
            CHART.replace(" data-y=\"{{s.amount}}\"", ""),
            "E0549",
            "the point of a chart has no `data-y`",
        ),
        (
            CHART.replace(" data-x=\"{{s.month}}\"", ""),
            "E0549",
            "the point of a chart has no `data-x`",
        ),
        (
            CHART.replace("<data ", "<span ").replace("</data>", "</span>"),
            "E0549",
            "a `<span>` in a `ui=\"chart\"` that is not a point",
        ),
        (
            CHART.replace("></data>", ">{{s.label}}</data>"),
            "E0549",
            "the point of a chart holds more than its three values",
        ),
        (
            CHART.replace("{{/each}}", "{{else}}Nothing{{/each}}"),
            "E0549",
            "`{{else}}` in the loop of a `ui=\"chart\"`",
        ),
        (
            CHART.replace("{{#each sales.rows as s}}", "<p>Hi</p>{{#each sales.rows as s}}"),
            "E0549",
            "a `<p>` in a `ui=\"chart\"` that is not a point",
        ),
        (
            CHART.replace("data-y=\"{{s.amount}}\"", "data-y=\"12\""),
            "E0549",
            "`data-y` is not one value of the row",
        ),
        (
            CHART.replace("chart bar", "chart pie"),
            "E0549",
            "`data-series` on a `pie` chart",
        ),
        (
            CHART.replace(" lang=\"en\"", " lang=\"en\" data-chart-title=\"x\""),
            "E0549",
            "`data-chart-title` is not an attribute of a chart",
        ),
        (
            format!("{CHART}<p data-chart-max=\"3\">x</p>"),
            "E0549",
            "`data-chart-max` outside a `ui=\"chart\"`",
        ),
        (
            "<h1>Sales</h1><figure ui=\"chart\" lang=\"en\" aria-label=\"S\" data-chart-labels=\"A|B|C|D\"></figure>"
                .into(),
            "E0549",
            "a `ui=\"chart\"` without points",
        ),
    ];
    for (home, code, msg) in &cases {
        refused(home, code, msg);
    }
    // Options et éléments : chaque option avec les types qu'elle dessine.
    for (ui, element, msg) in [
        (
            "chart line horizontal",
            "figure",
            "option `horizontal` on a `line` chart",
        ),
        ("chart pie stacked", "figure", "option `stacked` on a `pie` chart"),
        ("chart bar zero", "figure", "option `zero` on a `bar` chart"),
        ("chart sparkline", "figure", "a `sparkline` chart on `<figure>`"),
        ("chart line", "span", "a `line` chart on `<span>`"),
        (
            "chart bar line",
            "figure",
            "options `bar` and `line` of component `chart` exclude each other",
        ),
        ("chart bars", "figure", "unknown option `bars` for component `chart`"),
    ] {
        let (m, fix) = expand(ui, element, None).unwrap_err();
        assert_eq!(m, msg);
        assert!(!fix.is_empty());
    }
    // Hors d'un graphique, `data-x`, `data-y` et `data-series` sont des
    // attributs de l'application, écrits tels quels.
    let free = ops(&run(
        "<h1>Sales</h1><p data-x=\"1\" data-y=\"2\" data-series=\"a\">x</p>",
    ));
    assert!(
        free.contains("data-x=\\\"1\\\" data-y=\\\"2\\\" data-series=\\\"a\\\""),
        "{free}"
    );
}

#[test]
fn the_fix_of_each_shape_error_compiles() {
    // La correction type nomme une vue `sales` et ses colonnes `month` et
    // `amount` : écrite telle quelle dans cette application, elle compile.
    let res =
        run("<h1>Sales</h1><figure ui=\"chart\" lang=\"en\" aria-label=\"S\" data-chart-labels=\"A|B|C|D\"></figure>");
    let fix = &res.errors[0].fix;
    let (from, to) = (fix.find("`<figure").unwrap() + 1, fix.find("</figure>`").unwrap() + 9);
    let res = run(&format!("<h1>Sales</h1>{}", &fix[from..to]));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
}

#[test]
fn the_sheet_of_a_chart_is_cut_to_its_type() {
    let all = |ui: &str, el: &str| {
        let e = expand(ui, el, None).unwrap();
        chart_classes(&e.classes)
    };
    assert!(all("chart sparkline", "span").len() < all("chart pie", "figure").len());
    assert!(all("chart line", "figure").contains(&"ui-chart-dot"));
    assert!(!all("chart bar", "figure").contains(&"ui-chart-dot"));
    assert!(all("chart bar horizontal", "figure").contains(&"ui-chart-value"));
    assert!(all("chart donut", "figure").contains(&"ui-chart-total"));
}
