//! Modules client déclarés et carte (10 décembre 2026) : `client/<nom>.js`
//! et l'hôte `lingot-module`, `[client]`, `ui="map"` et `[map]`. Chaque
//! refus a son code (E0540 à E0547) et sa correction.

use lingot_check::ir::Op;
use lingot_check::{Checked, SourceSet, check};

const TOML: &str = "name = \"shop\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[operator]\ntoken_env = \"SHOP_OPERATOR\"\nheader = \"x-shop-operator\"\n";
const UI: &str = "[ui]\nmax_js_bytes = 170000\nmax_js_gzip_bytes = 52000\n";
const MAP: &str =
    "[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"© OpenStreetMap contributors\"\n";

const SOURCE: &str = "
table sales (id id primary key, owner id not null references auth_user(id) on delete cascade, day date not null, total int not null);
table shops (id id primary key, name text not null, lat decimal(6) not null, lon decimal(6) not null);
view my_sales() as
  select s.id, s.day, s.total from sales s where s.owner = session.user_id order by s.day, s.id limit 100;
policy my_sales: authenticated;
view shops_in(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select s.id, s.name, s.lat, s.lon from shops s
  where inside(s.lat, s.lon, :south, :west, :north, :east) order by s.id desc page 100;
policy shops_in: public;
action add_sale(day date, total int) as
begin
  let sale_id = insert into sales (owner, day, total) values (session.user_id, :day, :total) returning id;
  return :sale_id as id;
end;
policy add_sale: authenticated;
action purge() as begin delete from sales where total < 0; end;
policy purge: operator;
action keep(scan file) as begin delete from sales where owner = session.user_id and total < 0; end;
policy keep: authenticated;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load sales = my_sales() render \"home.html\" layout \"base.html\";
page \"/shops\" (south decimal(6) = 41.0, west decimal(6) = -5.0, north decimal(6) = 51.0, east decimal(6) = 9.0)
  load shops = shops_in(south => :south, west => :west, north => :north, east => :east)
  render \"shops.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>";
const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label>Email <input name=\"email\"></label><label>Password <input type=\"password\" name=\"password\"></label><button>Go</button></form>";
const HOME: &str = "<h1>Sales</h1><div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_sale\"><ul>{{#each sales.rows as s}}<li>{{s.day}}: {{s.total}}</li>{{/each}}</ul></div>";
const SHOPS: &str = "<h1>Shops</h1><div ui=\"map search\" aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\"><ul>{{#each shops.rows as s}}<li><a href=\"/?shop={{s.id}}\" data-lat=\"{{s.lat}}\" data-lon=\"{{s.lon}}\">{{s.name}}</a></li>{{/each}}</ul></div>";
const PLAIN: &str = "<h1>Shops</h1><ul>{{#each shops.rows as s}}<li>{{s.name}}</li>{{/each}}</ul>";
const CHART: &str = "export default function (host, data, lingot) {\n  host.textContent = data.rows.length;\n}\n";

fn run(toml: &str, home: &str, shops: &str, client: &[(&str, &str)]) -> Checked {
    let res = check(&SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
            ("shops.html".into(), shops.into()),
        ],
        client: client
            .iter()
            .map(|(n, b)| (n.to_string(), b.as_bytes().to_vec()))
            .collect(),
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn refused(res: &Checked, code: &str, part: &str) -> String {
    let e = res
        .errors
        .iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("no {code} with `{part}`: {:#?}", res.errors));
    e.fix.clone()
}

#[test]
fn a_module_is_compiled_served_under_a_hashed_name_and_counted() {
    // Sans `[ui]` : un module client n'exige pas les composants.
    let res = run(TOML, HOME, PLAIN, &[("chart.js", CHART)]);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let client = p.client.as_ref().unwrap();
    assert_eq!(client.modules.len(), 1);
    let m = &client.modules[0];
    assert!(
        m.path.starts_with("/_lingot/client/chart.") && m.path.ends_with(".js"),
        "{}",
        m.path
    );
    assert_eq!(m.js, CHART.as_bytes());
    assert!(
        client.loader.path.starts_with("/_lingot/client.") && client.loader.js == lingot_ui::scripts::CLIENT.as_bytes()
    );
    // L'hôte : son chargement, les colonnes de la vue, l'action appelée.
    let home = p.pages.iter().find(|p| p.path == "/").unwrap();
    let host = home
        .template
        .iter()
        .find_map(|op| match op {
            Op::Module { name, data, actions } => Some((name, data, actions)),
            _ => None,
        })
        .unwrap();
    assert_eq!(host.0, "chart");
    let data = host.1.as_ref().unwrap();
    assert_eq!((data.load, data.one), (0, false));
    assert_eq!(
        data.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["id", "day", "total"]
    );
    assert_eq!(
        host.2.iter().map(|a| p.actions[*a].name.as_str()).collect::<Vec<_>>(),
        ["add_sale"]
    );
    // L'action a sa route de formulaire, par le module seul.
    let add = p.action("add_sale").unwrap();
    assert!(p.form_routes()[add] && !p.posted_by_form(add));
    // Le poids de la page : le chargeur et le module, rien pour les autres.
    assert_eq!(p.page_js.len(), 1);
    let js = &p.page_js[0];
    assert_eq!(
        (js.page.as_str(), js.names.as_slice()),
        ("/", &["client".to_string(), "chart".to_string()][..])
    );
    assert_eq!(js.bytes, client.loader.js.len() + CHART.len());
    assert_eq!(js.modules, ["chart"]);
    // `lingot access` les montre.
    let text = lingot_check::report::access_text(&p);
    for part in [
        "JavaScript the application ships (see `client`): client/chart.js",
        "POST   /_action/add_sale",
        "module    action add_sale [authenticated]",
        "  module chart  client/chart.js  ",
        "    pages: /\n    reads: load sales of / = view my_sales (authenticated)\n    calls: add_sale (authenticated)\n",
        "  third-party hosts: none\n",
        "  page /: ",
    ] {
        assert!(text.contains(part), "`{part}` not in:\n{text}");
    }
    let json = lingot_check::report::access_json(&p);
    assert!(
        json.contains("{\"name\":\"chart\",\"kind\":\"module\",\"file\":\"client/chart.js\",\"bytes\":"),
        "{json}"
    );
    assert!(json.contains("\"pages\":[\"/\"],\"reads\":[{\"page\":\"/\",\"load\":\"sales\",\"view\":\"my_sales\",\"policy\":\"authenticated\"}],\"calls\":[{\"action\":\"add_sale\",\"policy\":\"authenticated\"}]}"), "{json}");
}

#[test]
fn a_host_names_a_file_and_a_file_is_named_by_a_host() {
    // E0540 : aucun fichier.
    let res = run(TOML, HOME, PLAIN, &[]);
    let fix = refused(&res, "E0540", "`lingot-module=\"chart\"` names no file of `client/`");
    assert!(
        fix.contains("create `client/chart.js`") && fix.contains("export default function (host, data, lingot)"),
        "{fix}"
    );
    let res = run(TOML, HOME, PLAIN, &[("charts.js", CHART)]);
    assert!(refused(&res, "E0540", "chart").contains("or name a module that exists: `charts`"));
    // E0541 : fichier que rien ne nomme, mal nommé, sans export, dossier.
    refused(&res, "E0541", "module `charts` is used by no template");
    for (file, body, part) in [
        ("Chart.js", CHART, "`client/Chart.js` is not named like a module"),
        ("chart.ts", CHART, "`client/chart.ts` is not named like a module"),
        ("lib/", "", "`client/lib` is not a file"),
        ("link.js@", "", "`client/link.js` is not a file"),
    ] {
        let res = run(TOML, HOME, PLAIN, &[("chart.js", CHART), (file, body)]);
        refused(&res, "E0541", part);
    }
    let res = run(TOML, HOME, PLAIN, &[("chart.js", "function f() {}\n")]);
    assert!(refused(&res, "E0541", "`client/chart.js` has no default export").contains("export default function"));
    let res = run(TOML, HOME, PLAIN, &[("chart.js", "")]);
    refused(&res, "E0541", "has no default export");
}

#[test]
fn a_module_stays_inside_the_page_policy() {
    let res = run(
        TOML,
        HOME,
        PLAIN,
        &[(
            "chart.js",
            "import { a } from \"./a.js\";\nexport default function () {}\n",
        )],
    );
    let fix = refused(&res, "E0547", "`client/chart.js` uses an `import`");
    assert!(fix.contains("one self-contained file"), "{fix}");
    // Règle changée le 10 décembre 2026 (rapport n° 60, M4) : `eval`,
    // `new Function` et `import()` ne sont plus refusés à la compilation.
    // La politique des pages les bloque à l'exécution ; `lingot check` les
    // signale par une note, avec leur position (`tests/rapport_60.rs`).
    for (body, what) in [
        ("export default function () { return eval(\"1\"); }\n", "`eval(...)`"),
        (
            "export default function () { return new Function(\"1\"); }\n",
            "`Function(...)`",
        ),
        (
            "export default async function () { await import(\"https://cdn.example.org/x.js\"); }\n",
            "a dynamic `import()`",
        ),
    ] {
        let res = run(TOML, HOME, PLAIN, &[("chart.js", body)]);
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        let notes = &res.program.as_ref().unwrap().client.as_ref().unwrap().notes;
        assert!(notes.iter().any(|n| n.message.starts_with(what)), "{notes:?}");
    }
}

#[test]
fn data_and_actions_are_judged_with_the_page() {
    let host = |attrs: &str| format!("<h1>Sales</h1><div lingot-module=\"chart\" {attrs}>x</div>");
    // E0542 : un chargement de la page.
    let res = run(TOML, &host("lingot-data=\"sale\""), PLAIN, &[("chart.js", CHART)]);
    assert!(refused(&res, "E0542", "`lingot-data=\"sale\"` names no load of the page").contains("`sales`"));
    // E0543 : une action déclarée, ni intégrée, ni `operator`, ni à fichier.
    for (name, part, fix) in [
        (
            "add_sales",
            "names `add_sales`, which is not an action",
            "declared actions: add_sale, keep, purge",
        ),
        ("auth_login", "names `auth_login`, a built-in action", "stay forms"),
        (
            "purge",
            "names `purge`, whose policy is `operator`",
            "`expose` or `schedule`",
        ),
        ("keep", "names `keep`, which takes a file", "send a file with a form"),
    ] {
        let res = run(
            TOML,
            &host(&format!("lingot-actions=\"add_sale {name}\"")),
            PLAIN,
            &[("chart.js", CHART)],
        );
        let got = refused(&res, "E0543", part);
        assert!(got.contains(fix), "{got}");
    }
    // Sans données ni actions : un module de pur comportement.
    let res = run(TOML, &host(""), PLAIN, &[("chart.js", CHART)]);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert!(!p.form_routes()[p.action("add_sale").unwrap()]);
}

#[test]
fn the_form_of_a_host_is_strict() {
    for (html, part) in [
        ("<p lingot-module=\"chart\">x</p>", "`lingot-module` on `<p>`"),
        ("<div lingot-module=\"Chart\">x</div>", "is not a module name"),
        ("<div lingot-module=\"{{request.path}}\">x</div>", "lingot-module"),
        (
            "<div lingot-data=\"sales\">x</div>",
            "`lingot-data` or `lingot-actions` without `lingot-module`",
        ),
        (
            "{{#if session.user_id}}<div lingot-module=\"chart\">x</div>{{/if}}",
            "lingot-module",
        ),
        (
            "<div lingot-module=\"chart\" data-lingot-json=\"{}\">x</div>",
            "data-lingot-json",
        ),
        (
            "<div lingot-module=\"chart\" data-lingot-csrf=\"x\">x</div>",
            "data-lingot-csrf",
        ),
    ] {
        let res = run(TOML, &format!("<h1>Sales</h1>{html}"), PLAIN, &[("chart.js", CHART)]);
        refused(&res, "E0544", part);
    }
    // Le script en ligne reste refusé, avec la voie à suivre.
    let res = run(TOML, "<h1>Sales</h1><script>alert(1)</script>", PLAIN, &[]);
    assert!(refused(&res, "E0501", "`<script>` is not allowed in a template").contains("client/"));
    let res = run(TOML, "<h1>Sales</h1><button onclick=\"go()\">Go</button>", PLAIN, &[]);
    refused(&res, "E0501", "event attribute `onclick` is not allowed");
}

#[test]
fn the_client_section_declares_hosts_and_the_budget_without_ui() {
    let ok = run(
        &format!(
            "{TOML}[client]\nhosts = \"https://api.example.org https://cdn.example.org:8443\"\nmax_js_bytes = 60000\n"
        ),
        HOME,
        PLAIN,
        &[("chart.js", CHART)],
    );
    assert!(ok.errors.is_empty(), "{:#?}", ok.errors);
    let p = ok.program.unwrap();
    let c = p.config.client.as_ref().unwrap();
    assert_eq!(c.hosts, ["https://api.example.org", "https://cdn.example.org:8443"]);
    assert_eq!((c.max_js_bytes, c.max_js_gzip_bytes), (Some(60000), None));
    let text = lingot_check::report::access_text(&p);
    assert!(
        text.contains("[client] hosts = \"https://api.example.org https://cdn.example.org:8443\""),
        "{text}"
    );
    assert!(text.contains("third-party hosts: https://api.example.org (`connect-src`, `img-src`), https://cdn.example.org:8443 (`connect-src`, `img-src`)"), "{text}");
    for bad in [
        "hosts = \"http://api.example.org\"",
        "hosts = \"https://*.example.org\"",
        "hosts = \"https://api.example.org/v1\"",
        "hosts = \"*\"",
        "hosts = \"\"",
        "hosts = api.example.org",
    ] {
        let res = run(&format!("{TOML}[client]\n{bad}\n"), HOME, PLAIN, &[("chart.js", CHART)]);
        refused(
            &res,
            "E0130",
            "`[client] hosts` must be a quoted list of `https://` origins",
        );
    }
    // Le budget : celui de `[client]` sans `[ui]`, celui de `[ui]` sinon.
    let res = run(
        &format!("{TOML}[client]\nmax_js_bytes = 1000\n"),
        HOME,
        PLAIN,
        &[("chart.js", CHART)],
    );
    let fix = refused(&res, "E0521", "page \"/\" loads ");
    assert!(fix.contains("`[client] max_js_bytes`"), "{fix}");
    let res = run(
        &format!("{TOML}[ui]\n[client]\nmax_js_bytes = 60000\n"),
        HOME,
        PLAIN,
        &[("chart.js", CHART)],
    );
    refused(
        &res,
        "E0130",
        "`[client]` sets the JavaScript budget of an application that has `[ui]`",
    );
    let res = run(
        &format!("{TOML}[client]\nscripts = \"x\"\n"),
        HOME,
        PLAIN,
        &[("chart.js", CHART)],
    );
    refused(&res, "E0130", "scripts");
}

#[test]
fn a_map_needs_its_tile_source_its_budget_and_its_places() {
    let chart = [("chart.js", CHART)];
    let full = format!("{TOML}{UI}{MAP}");
    let res = run(&full, HOME, SHOPS, &chart);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let m = p.config.map.as_ref().unwrap();
    assert_eq!(
        (m.origin.as_str(), m.attribution.as_str()),
        ("https://tiles.example.org", "© OpenStreetMap contributors")
    );
    // Leaflet précède le module de la carte, sur la seule page de la carte.
    let names: Vec<&str> = p
        .stylesheet
        .as_ref()
        .unwrap()
        .scripts
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["leaflet", "map"]);
    let js = p.page_js.iter().find(|j| j.page == "/shops").unwrap();
    assert_eq!(
        (js.names.as_slice(), js.libraries.as_slice()),
        (
            &["leaflet".to_string(), "map".to_string()][..],
            &["leaflet".to_string()][..]
        )
    );
    assert!(
        js.bytes > 150_000 && js.gzip_bytes > 40_000 && js.gzip_bytes < 52_000,
        "{js:?}"
    );
    let css = String::from_utf8_lossy(&p.stylesheet.as_ref().unwrap().css).to_string();
    for class in [
        ".ui-map-viewport",
        ".leaflet-pane",
        ".ui-map-pin",
        ".leaflet-popup-content-wrapper",
    ] {
        assert!(css.contains(class), "{class}");
    }
    let text = lingot_check::report::access_text(&p);
    for part in [
        "[map] tiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"",
        "  library leaflet 1.9.4 (BSD-2-Clause), embedded  147552 B (",
        "    pages: /shops\n",
        "third-party hosts: https://tiles.example.org (map tiles: `img-src`)",
    ] {
        assert!(text.contains(part), "`{part}` not in:\n{text}");
    }
    // E0545 : pas de source de tuiles par défaut.
    let res = run(&format!("{TOML}{UI}"), HOME, SHOPS, &chart);
    let fix = refused(
        &res,
        "E0545",
        "a `ui=\"map\"` needs the `[map]` section of `lingot.toml`",
    );
    assert!(
        fix.contains("tiles = ") && fix.contains("attribution = ") && fix.contains("tile.openstreetmap.org"),
        "{fix}"
    );
    // E0521 : le budget par défaut ne porte pas Leaflet ; l'application le monte.
    let res = run(&format!("{TOML}[ui]\n{MAP}"), HOME, SHOPS, &chart);
    let fix = refused(&res, "E0521", "page \"/shops\" loads ");
    assert!(fix.contains("`[ui] max_js_bytes`"), "{fix}");
    // E0130 : `[map]` complet et bien formé.
    for (map, part) in [
        (
            "[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\n",
            "section `[map]` needs `tiles` and `attribution`",
        ),
        (
            "[map]\nattribution = \"x\"\n",
            "section `[map]` needs `tiles` and `attribution`",
        ),
        (
            "[map]\ntiles = \"http://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"x\"\n",
            "`[map] tiles` must be",
        ),
        (
            "[map]\ntiles = \"https://{s}.tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"x\"\n",
            "`[map] tiles` must be",
        ),
        (
            "[map]\ntiles = \"https://tiles.example.org/{z}/{x}.png\"\nattribution = \"x\"\n",
            "`[map] tiles` must be",
        ),
        (
            "[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"\"\n",
            "`[map] attribution` must be",
        ),
    ] {
        let res = run(&format!("{TOML}{UI}{map}"), HOME, SHOPS, &chart);
        refused(&res, "E0130", part);
    }
    // E0546 et E0518 : la forme de la carte.
    let map = |attrs: &str, inner: &str| format!("<h1>Shops</h1><div ui=\"map\" {attrs}>{inner}</div>");
    let place = "<a href=\"/\" data-lat=\"48.85\" data-lon=\"2.35\">Paris</a>";
    let labels = "aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\"";
    for (html, code, part) in [
        (map(labels, "<p>Nothing</p>"), "E0546", "a `ui=\"map\"` holds no place"),
        (
            map(labels, "<a href=\"/\" data-lat=\"48.85\">Paris</a>"),
            "E0546",
            "a place has `data-lat` or `data-lon`, not both",
        ),
        (
            map(labels, "<span data-lat=\"1\" data-lon=\"2\">Paris</span>"),
            "E0546",
            "that is not a link",
        ),
        (format!("<h1>Shops</h1>{place}"), "E0546", "outside a `ui=\"map\"`"),
        (
            map(&format!("{labels} data-map-view=\"48.85,2.35\""), place),
            "E0546",
            "`data-map-view` is not `latitude,longitude,zoom`",
        ),
        (
            map(&format!("{labels} data-map-view=\"98,2.35,4\""), place),
            "E0546",
            "`data-map-view` is not",
        ),
        (
            map("data-map-labels=\"Zoom in|Zoom out|Close|# shops\"", place),
            "E0518",
            "map",
        ),
        (
            map("aria-label=\"Shops\"", place),
            "E0518",
            "a `ui=\"map\"` has no labels",
        ),
        (
            map(
                "aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|shops\"",
                place,
            ),
            "E0518",
            "its last text has no `#`",
        ),
        (
            format!(
                "<h1>Shops</h1><div lingot-live>{}</div>",
                map(labels, place).replace("<h1>Shops</h1>", "")
            ),
            "E0546",
            "inside a `lingot-live` zone",
        ),
    ] {
        let res = run(&full, HOME, &html, &chart);
        refused(&res, code, part);
    }
    // `search` : la page déclare le rectangle.
    let res = run(
        &full,
        &SHOPS
            .replace("{{#each shops.rows as s}}", "{{#each sales.rows as s}}")
            .replace("{{s.lat}}", "1")
            .replace("{{s.lon}}", "2")
            .replace("{{s.name}}", "{{s.total}}"),
        PLAIN,
        &[],
    );
    let fix = refused(
        &res,
        "E0546",
        "page \"/\" shows a `ui=\"map search\"` but does not declare `south`, `west`, `north`, `east`",
    );
    assert!(fix.contains("inside("), "{fix}");
}
