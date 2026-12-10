//! Rapport du testeur n° 60 (10 décembre 2026), côté vérification : modules
//! client, carte et `<meta name="viewport">`. Un test par constat ; les
//! réponses du serveur sont dans `crates/lingot-web/tests/rapport_60.rs`.

use lingot_check::ir::Op;
use lingot_check::{Checked, SourceSet, check};

const TOML: &str = "name = \"shop\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n";
const UI: &str = "[ui]\nmax_js_bytes = 180000\nmax_js_gzip_bytes = 60000\n";
const MAP: &str =
    "[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"© OpenStreetMap contributors\"\n";

const SOURCE: &str = "
table sales (id id primary key, owner id not null references auth_user(id) on delete cascade, day date not null, total int not null, note text not null default '');
table shops (id id primary key, name text not null, lat decimal(6) not null, lon decimal(6) not null);
view my_sales() as
  select s.id, s.day, s.total, s.note from sales s where s.owner = session.user_id order by s.day, s.id limit 100;
policy my_sales: authenticated;
view shops_all() as select s.id, s.name, s.lat, s.lon from shops s order by s.id limit 100 scan (shops);
policy shops_all: public;
action add_sale(day date, total int) as
begin
  insert into sales (owner, day, total) values (session.user_id, :day, :total);
end;
policy add_sale: authenticated;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load sales = my_sales() render \"home.html\" layout \"base.html\";
page \"/shops\" () load shops = shops_all() render \"shops.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body><header>Shop</header>{{> content}}</body></html>";
const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label>Email <input name=\"email\"></label><label>Password <input type=\"password\" name=\"password\"></label><button>Go</button></form>";
const HOME: &str = "<h1>Sales</h1><div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_sale\"><ul>{{#each sales.rows as s}}<li>{{s.day}}: {{s.total}}</li>{{/each}}</ul></div>";
const PLAIN: &str = "<h1>Shops</h1><ul>{{#each shops.rows as s}}<li>{{s.name}}</li>{{/each}}</ul>";
const OK: &str = "export default function (host, data, lingot) {\n  host.textContent = data.rows.length;\n}\n";
const VIEWPORT: &str = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">";

struct App {
    toml: String,
    base: String,
    home: String,
    shops: String,
    chart: Option<String>,
}

impl App {
    fn new() -> Self {
        App {
            toml: TOML.into(),
            base: BASE.into(),
            home: HOME.into(),
            shops: PLAIN.into(),
            chart: Some(OK.into()),
        }
    }

    fn check(&self) -> Checked {
        let res = check(&SourceSet {
            toml: Some(self.toml.clone()),
            files: vec![("app.lingot".into(), SOURCE.into())],
            templates: vec![
                ("base.html".into(), self.base.clone()),
                ("home.html".into(), self.home.clone()),
                ("login.html".into(), LOGIN.into()),
                ("shops.html".into(), self.shops.clone()),
            ],
            client: self
                .chart
                .iter()
                .map(|js| ("chart.js".to_string(), js.as_bytes().to_vec()))
                .collect(),
            ..Default::default()
        });
        for e in &res.errors {
            assert!(!e.fix.is_empty(), "error without fix: {e:?}");
            assert!(e.line > 0, "error without position: {e:?}");
        }
        res
    }
}

fn refused<'r>(res: &'r Checked, code: &str, part: &str) -> &'r lingot_syntax::Diagnostic {
    res.errors
        .iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("no {code} with `{part}`: {:#?}", res.errors))
}

fn accepted(res: &Checked) -> &lingot_check::ir::Program {
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.as_ref().unwrap()
}

fn text(ops: &[Op], out: &mut String) {
    for op in ops {
        match op {
            Op::Text(t) => out.push_str(t),
            Op::If { then, els, .. } => {
                text(then, out);
                text(els, out);
            }
            Op::Each { body, els, .. } => {
                text(body, out);
                text(els, out);
            }
            _ => {}
        }
    }
}

fn page_text(p: &lingot_check::ir::Program, path: &str) -> String {
    let mut out = String::new();
    text(&p.pages.iter().find(|x| x.path == path).unwrap().template, &mut out);
    out
}

/// M4 : une bibliothèque qui contient `eval` ou `new Function` sans les
/// exécuter n'est plus refusée ; ce que la politique des pages bloquera est
/// noté avec sa position, sans refus. Les mots lus dans un commentaire, une
/// chaîne ou un nom ne sont rien.
#[test]
fn m4_a_library_is_not_refused_for_a_word_and_blocked_calls_are_noted() {
    let mut app = App::new();
    // Ce que le testeur a vu refuser à tort.
    for js in [
        "function retrieval(x) {}\n",
        "// never call eval(x) here\n",
        "const help = 'do not use new Function';\n",
        "const doc = `\nimport x from 'y'\n`;\n",
        // Le lecteur CSV de d3, tel qu'il est écrit dans `d3.min.js`.
        "function csv(n){return new Function(\"d\",\"return {\"+n.map(function(t,n){return JSON.stringify(t)+\": d[\"+n+']||\"\"'}).join(\",\")+\"}\")}\n",
    ] {
        app.chart = Some(format!("{js}{OK}"));
        accepted(&app.check());
    }
    // Ce qu'il a vu passer sans un mot : toujours admis, mais noté.
    for (js, what, column) in [
        ("eval ('1');\n", "`eval(...)`", 1),
        ("x = new  Function('return 1')();\n", "`Function(...)`", 10),
        ("Function('return 1')();\n", "`Function(...)`", 1),
        ("import/**/('/x.js');\n", "a dynamic `import()`", 1),
    ] {
        app.chart = Some(format!("{OK}{js}"));
        let res = app.check();
        let notes = &accepted(&res).client.as_ref().unwrap().notes;
        assert_eq!(notes.len(), 1, "{js}: {notes:?}");
        let n = &notes[0];
        assert_eq!(
            (n.file.as_str(), n.line, n.column),
            ("client/chart.js", 4, column),
            "{js}"
        );
        assert!(
            n.message.starts_with(what) && n.message.contains("page policy"),
            "{}",
            n.message
        );
        // `lingot access` le montre au relecteur.
        let access = lingot_check::report::access_text(res.program.as_ref().unwrap());
        assert!(
            access.contains(&format!("    note: client/chart.js:4:{column}: {what}")),
            "{access}"
        );
    }
    // Un `import` d'un autre fichier ne peut pas aboutir : refusé, à sa place.
    for (js, line, column) in [
        ("const a=1;import x from 'https://evil.example/x.js';\n", 1, 11),
        ("\nimport\n{ x } from './x.js';\n", 2, 1),
        ("import\tx from './x.js';\n", 1, 1),
        ("export{a}from'./x.js';\n", 1, 1),
    ] {
        app.chart = Some(format!("{js}{OK}"));
        let res = app.check();
        let e = refused(&res, "E0547", "`client/chart.js` uses an `import`");
        assert_eq!(
            (e.file.as_str(), e.line, e.column),
            ("client/chart.js", line, column),
            "{js}"
        );
        assert!(
            e.fix.contains("paste the code") && e.fix.contains("remove the `import`"),
            "{}",
            e.fix
        );
    }
}

/// m7 : `export default` est lu dans le code, pas dans le texte.
#[test]
fn m7_the_default_export_is_read_in_the_code() {
    let mut app = App::new();
    app.chart = Some("function f() {}\nexport { f as default };\n".into());
    accepted(&app.check());
    for js in ["// export default\nwindow.x = 1;\n", "const s = 'export default';\n"] {
        app.chart = Some(js.into());
        let res = app.check();
        let e = refused(&res, "E0541", "`client/chart.js` has no default export");
        assert!(
            e.fix.contains("export default function (host, data, lingot)"),
            "{}",
            e.fix
        );
        assert!(e.fix.contains("export { start as default };"), "{}", e.fix);
    }
}

/// M5 : sans `<meta name="viewport">`, Lingot pose le sien avant
/// `</head>` ; celui du gabarit, ou du `{{#head}}` de la page, est gardé
/// seul.
#[test]
fn m5_lingot_writes_the_viewport_a_layout_does_not_write() {
    let mut app = App::new();
    let res = app.check();
    let page = page_text(accepted(&res), "/shops");
    assert!(
        page.contains(&format!("<title>Shop</title>{VIEWPORT}</head>")),
        "{page}"
    );
    assert_eq!(page.matches("name=\"viewport\"").count(), 1, "{page}");
    // Le `{{#head}}` d'une page écrit le sien : seul le sien reste, et
    // seulement sur cette page.
    app.base = BASE.replace("<title>Shop</title>", "{{#head}}<title>Shop</title>{{/head}}");
    app.shops =
        format!("{{{{#head}}}}<title>Shops</title><meta name=\"viewport\" content=\"width=600\">{{{{/head}}}}{PLAIN}");
    let res = app.check();
    let p = accepted(&res);
    let shops = page_text(p, "/shops");
    assert!(
        shops.contains("content=\"width=600\"") && !shops.contains(VIEWPORT),
        "{shops}"
    );
    assert!(page_text(p, "/login").contains(&format!("{VIEWPORT}</head>")));
    app.shops = PLAIN.into();
    // Le sien : rien n'est ajouté.
    for own in [
        "<meta name=\"viewport\" content=\"width=600\">",
        "<meta content=\"width=device-width\" name=\"Viewport\">",
    ] {
        app.base = BASE.replace("<title>", &format!("{own}<title>"));
        let res = app.check();
        let page = page_text(accepted(&res), "/shops");
        assert!(page.contains(own) && !page.contains(VIEWPORT), "{page}");
    }
    // Une application `[ui]` aussi, après le lien de sa feuille.
    app.base = BASE.into();
    app.toml = format!("{TOML}[ui]\n");
    app.home = "<h1>Sales</h1>".into();
    app.chart = None;
    let res = app.check();
    let page = page_text(accepted(&res), "/");
    assert!(
        page.contains("<link rel=\"stylesheet\"") && page.contains(&format!("\">{VIEWPORT}</head>")),
        "{page}"
    );
}

/// m3 : une carte sans budget donne en une erreur les deux valeurs à
/// écrire ; écrites, l'application passe.
#[test]
fn m3_a_page_over_both_budgets_names_both_values() {
    let mut app = App::new();
    app.home = "<h1>Sales</h1>".into();
    app.chart = None;
    app.shops = "<h1>Shops</h1><div ui=\"map\" aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\"><ul>{{#each shops.rows as s}}<li><a href=\"/?shop={{s.id}}\" data-lat=\"{{s.lat}}\" data-lon=\"{{s.lon}}\">{{s.name}}</a></li>{{/each}}</ul></div>".into();
    app.toml = format!("{TOML}[ui]\n{MAP}");
    let res = app.check();
    let e = refused(&res, "E0521", "page \"/shops\" loads ");
    assert!(
        e.message.contains("over the budget of 24000 bytes, and ")
            && e.message.contains(" bytes compressed, over the budget of 8000 bytes"),
        "{}",
        e.message
    );
    let value = |key: &str| -> usize {
        let at = e.fix.find(key).unwrap_or_else(|| panic!("{key} not in {}", e.fix)) + key.len();
        e.fix[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let (raw, gz) = (value("`[ui] max_js_bytes` to "), value("`[ui] max_js_gzip_bytes` to "));
    app.toml = format!("{TOML}[ui]\nmax_js_bytes = {raw}\nmax_js_gzip_bytes = {gz}\n{MAP}");
    accepted(&app.check());
    // Un seul budget dépassé : une seule valeur.
    app.toml = format!("{TOML}[ui]\nmax_js_bytes = {raw}\n{MAP}");
    let res = app.check();
    let e = refused(&res, "E0521", " bytes compressed of JavaScript");
    assert!(
        e.fix.contains("max_js_gzip_bytes") && !e.fix.contains("max_js_bytes` to"),
        "{}",
        e.fix
    );
}

/// m4 : les coordonnées d'un lieu sont jugées à la vérification.
#[test]
fn m4_the_coordinates_of_a_place_are_numbers() {
    let mut app = App::new();
    app.home = "<h1>Sales</h1>".into();
    app.chart = None;
    app.toml = format!("{TOML}{UI}{MAP}");
    let map = |lat: &str, lon: &str| {
        format!(
            "<h1>Shops</h1><div ui=\"map\" aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\"><ul>{{{{#each shops.rows as s}}}}<li><a href=\"/?shop={{{{s.id}}}}\" data-lat=\"{lat}\" data-lon=\"{lon}\">{{{{s.name}}}}</a></li>{{{{/each}}}}</ul></div>"
        )
    };
    for (lat, lon) in [
        ("{{s.lat}}", "{{s.lon}}"),
        ("48.8566", "2.3522"),
        ("-90", "180"),
        (" 0 ", "-0.5"),
    ] {
        app.shops = map(lat, lon);
        accepted(&app.check());
    }
    for (lat, lon, part) in [
        ("abc", "2", "`data-lat=\"abc\"` is not a number between -90 and 90"),
        ("123.4", "2", "`data-lat=\"123.4\"` is not a number"),
        ("", "2", "`data-lat=\"\"` is not a number"),
        ("1e400", "2", "`data-lat=\"1e400\"` is not a number"),
        ("NaN", "2", "`data-lat=\"NaN\"` is not a number"),
        ("1", "181", "`data-lon=\"181\"` is not a number between -180 and 180"),
        ("1,5", "2", "`data-lat=\"1,5\"` is not a number"),
        ("{{s.lat}}0", "2", "`data-lat` mixes text and values"),
        (
            "{{s.name}}",
            "{{s.lon}}",
            "`data-lat` reads `s.name`, which is not a number",
        ),
        (
            "{{s.lat}}",
            "{{s.name}}",
            "`data-lon` reads `s.name`, which is not a number",
        ),
    ] {
        app.shops = map(lat, lon);
        let res = app.check();
        let e = refused(&res, "E0546", part);
        assert_eq!(e.file, "templates/shops.html");
        assert!(
            e.fix.contains("data-lat=\"{{p.lat}}\"") && e.fix.contains("decimal(6)"),
            "{}",
            e.fix
        );
    }
}

/// m8 : une chaîne entre apostrophes est nommée pour ce qu'elle est ; et
/// `lingot access` dit les colonnes qui partent au navigateur.
#[test]
fn m8_apostrophes_are_named_and_access_lists_the_columns_sent() {
    let mut app = App::new();
    app.toml =
        format!("{TOML}{UI}[map]\ntiles = 'https://tiles.example.org/{{z}}/{{x}}/{{y}}.png'\nattribution = \"x\"\n");
    let res = app.check();
    let e = refused(&res, "E0130", "`tiles` is written between apostrophes");
    assert!(
        e.fix.contains("double quotes")
            && e.fix
                .contains("`tiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"`"),
        "{}",
        e.fix
    );
    let app = App::new();
    let res = app.check();
    let p = accepted(&res);
    let access = lingot_check::report::access_text(p);
    // `note` n'est pas affichée par le gabarit : elle part quand même.
    assert!(
        access.contains(
            "    sends to the browser: every column of my_sales (id, day, total, note), shown by the template or not\n"
        ),
        "{access}"
    );
    let json = lingot_check::report::access_json(p);
    assert!(
        json.contains("\"confined\":false,\"sends\":[{\"view\":\"my_sales\",\"columns\":[\"id\",\"day\",\"total\",\"note\"]}],\"notes\":[]"),
        "{json}"
    );
}

/// m1 : `lingot access` dit ce que `lingot-actions` borne et ce qu'il ne
/// borne pas.
#[test]
fn m1_access_tells_what_the_list_of_actions_bounds() {
    let app = App::new();
    let res = app.check();
    let access = lingot_check::report::access_text(accepted(&res));
    assert!(
        access.contains("`lingot.act` reaches only the actions listed under `calls`, but its code is not confined"),
        "{access}"
    );
    assert!(access.contains("    calls: add_sale (authenticated)\n"), "{access}");
}

/// m2 : ce que la politique d'une page à module laisse à ses formulaires
/// vient des gabarits, à la compilation.
#[test]
fn m2_external_form_targets_and_base_are_known_at_compile_time() {
    let mut app = App::new();
    let res = app.check();
    let client = accepted(&res).client.clone().unwrap();
    assert!(client.form_targets.is_empty() && !client.base_tag);
    app.home = format!(
        "{HOME}<form method=\"get\" action=\"https://Search.example.org/find?x=1\"><label>Q <input name=\"q\"></label><button>Go</button></form><form method=\"get\" action=\"/shops\"><button formaction=\"https://search.example.org/other\">Go</button></form>"
    );
    app.base = BASE.replace("<title>", "<base href=\"/\"><title>");
    let res = app.check();
    let client = accepted(&res).client.clone().unwrap();
    assert_eq!(client.form_targets, ["https://search.example.org"]);
    assert!(client.base_tag);
}
