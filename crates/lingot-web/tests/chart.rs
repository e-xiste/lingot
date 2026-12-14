//! Graphiques (`ui="chart"`, 14 décembre 2026), de bout en bout : ce que le
//! serveur écrit dans la page à partir des lignes d'une vue.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head[9..12].parse().unwrap(), head.to_string(), body.to_string())
}

// Paris est à UTC+1 en décembre : 23:00Z est minuit, le lendemain.
const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
enum region ('north', 'south', 'west');
table sales (id id primary key, label text not null, month date not null, at timestamp not null,
  region region, amount decimal(2), units int);
view sales() as
  select s.id, s.label, s.month, s.at, s.region, s.amount, s.units from sales s
  order by s.id limit 100 scan (sales);
policy sales: public;
view none(id id = null) as
  select s.id, s.label, s.amount from sales s where s.id = :id order by s.id limit 10;
policy none: public;
view by_region() as
  select s.region, sum(s.amount) as total, count(*) as n from sales s
  group by s.region order by s.region limit 10 scan (sales);
policy by_region: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (id id = null)
  load sales = sales()
  load empty = none(id => :id)
  load regions = by_region()
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1 id=\"t\">Sales</h1>
<figure id=\"bars\" ui=\"chart bar stacked\" lang=\"en\" aria-labelledby=\"t\" data-chart-labels=\"Product|Sales|Data & table|Nothing <yet>\">
{{#each sales.rows as s}}<data data-x=\"{{s.label}}\" data-y=\"{{s.amount}}\" data-series=\"{{s.region}}\"></data>{{/each}}
</figure>
<figure id=\"hours\" ui=\"chart line\" lang=\"fr\" aria-label=\"Par heure\" data-chart-labels=\"Heure|Unités|Données|Rien\">
{{#each sales.rows as s}}<data data-x=\"{{s.at}}\" data-y=\"{{s.units}}\"></data>{{/each}}
</figure>
<div lingot-live><figure id=\"pie\" ui=\"chart donut small\" lang=\"en\" aria-label=\"By region\" data-chart-labels=\"Region|Sales|Data|Nothing\">
{{#each regions.rows as r}}<data data-x=\"{{r.region}}\" data-y=\"{{r.total}}\"></data>{{/each}}
</figure></div>
<figure id=\"none\" ui=\"chart area\" lang=\"en\" aria-label=\"None\" data-chart-labels=\"Product|Sales|Data & table|Nothing <yet>\">
{{#each empty.rows as s}}<data data-x=\"{{s.label}}\" data-y=\"{{s.amount}}\"></data>{{/each}}
</figure>
<p>Trend <span ui=\"chart sparkline\" aria-label=\"Units\">{{#each sales.rows as s}}<data data-y=\"{{s.units}}\"></data>{{/each}}</span></p>";

const ROWS: &str = "id,label,month,at,region,amount,units
1,Tea,2026-10-01,2026-12-13T23:00:00Z,north,120.50,3
2,Tea,2026-10-01,2026-12-14T05:00:00Z,west,30.00,5
3,<img src=x onerror=alert(1)>,2026-11-01,2026-12-14T11:00:00Z,north,-12.25,
4,Salt & \"pepper\",2026-12-01,2026-12-14T17:00:00Z,,99.00,8
5,Milk,2026-12-01,2026-12-14T23:00:00Z,west,,13
";

struct Served {
    port: u16,
    _app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-chart-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>P</title></head><body>{{> content}}</body></html>";
    for (file, html) in [("base.html", base), ("login.html", "<h1>In</h1>"), ("home.html", HOME)] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("sales.csv"), ROWS).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

/// Le graphique d'`id` donné : de sa balise à sa fermeture.
fn chart<'a>(body: &'a str, id: &str, close: &str) -> &'a str {
    let i = body
        .find(&format!(" id=\"{id}\""))
        .unwrap_or_else(|| panic!("no {id} in {body}"));
    let rest = &body[i..];
    &rest[..rest.find(close).unwrap() + close.len()]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_draws_its_charts_from_the_rows_of_its_views() {
    let s = start("page").await;
    let (status, head, body) = get(s.port, "/").await;
    assert_eq!(status, 200);
    // Aucun script n'est appelé par un graphique ; la zone `lingot-live`
    // appelle le sien.
    assert_eq!(body.matches("<script").count(), 1, "{body}");
    assert!(body.contains("lingot-live"));
    assert!(!head.to_lowercase().contains("unsafe-inline"), "{head}");
    assert!(!body.contains("<data"), "the points are not written");

    // Barres empilées : la balise de l'auteur, la légende, les valeurs.
    let bars = chart(&body, "bars", "</figure>");
    assert!(
        bars.contains("class=\"ui-chart ui-chart-bar ui-chart-stacked\""),
        "{bars}"
    );
    assert!(bars.contains("aria-labelledby=\"t\""));
    // L'énumération garde une couleur par valeur : `west` est la troisième,
    // `south`, sans ligne, n'est pas dans la légende.
    assert!(
        bars.contains("ui-chart-s1\" width=\"10\" height=\"10\" rx=\"2\"/></svg>north</li>"),
        "{bars}"
    );
    assert!(
        bars.contains("ui-chart-s3\" width=\"10\" height=\"10\" rx=\"2\"/></svg>west</li>"),
        "{bars}"
    );
    assert!(!bars.contains("south"));
    assert!(bars.contains("<title>north · Tea: 120.50</title>"));
    assert!(bars.contains("<title>west · Tea: 30.00</title>"));
    // Rapport n° 69 (A-M2) : une ligne sans série reste dessinée, dans une
    // série à part (un tiret sans sixième texte) ; seule une valeur `null`
    // fait qu'une ligne n'est pas un point.
    assert!(
        bars.contains("ui-chart-s4\" width=\"10\" height=\"10\" rx=\"2\"/></svg>—</li>"),
        "{bars}"
    );
    assert!(
        bars.contains("<title>— · Salt &amp; \"pepper\": 99.00</title>"),
        "{bars}"
    );
    assert!(!bars.contains("Milk"), "{bars}");
    // Le texte des données est échappé, partout où il est écrit.
    assert!(!body.contains("<img src=x"), "{body}");
    assert!(bars.contains("&lt;img src=x onerror=alert(1)&gt;: -12.25</title>"));
    assert!(bars.contains("<th scope=\"row\">&lt;img src=x onerror=alert(1)&gt;</th>"));
    // Les textes du gabarit sont ceux de son attribut : un `&` isolé y est
    // du texte, comme dans la page ; `<` y est échappé.
    assert!(bars.contains("<summary>Data & table</summary>"), "{bars}");
    // Une valeur négative : zéro est la ligne de base, au milieu.
    assert!(bars.contains(">-50<") && bars.contains(">150<"), "{bars}");

    // Courbe sur des instants : l'heure du fuseau de l'application, en
    // français. 23:00Z le 13 est minuit le 14 à Paris.
    let hours = chart(&body, "hours", "</figure>");
    assert!(hours.contains("<title>14 décembre 2026 à 00:00: 3</title>"), "{hours}");
    assert!(
        hours.contains(">14 déc<") && hours.contains(">12:00<") && hours.contains(">15 déc<"),
        "{hours}"
    );
    // Quatre points (une valeur `null` omise), une seule série, sans légende.
    assert_eq!(hours.matches("ui-chart-dot").count(), 4);
    assert!(hours.contains("ui-chart-s0") && !hours.contains("ui-chart-legend"));

    // Anneau d'une vue groupée, dans une zone tenue à jour ; le groupe
    // sans région (`null` sur l'axe) est une part, nommée d'un tiret
    // (rapport n° 69, A-M2).
    let pie = chart(&body, "pie", "</figure>");
    assert!(
        pie.contains("<bdi>north</bdi> <b>108.25</b> <small>46%</small>"),
        "{pie}"
    );
    assert!(pie.contains("<bdi>west</bdi> <b>30.00</b>"), "{pie}");
    assert!(pie.contains("<bdi>—</bdi> <b>99.00</b> <small>42%</small>"), "{pie}");
    assert!(pie.contains("<text class=\"ui-chart-total\" y=\"3\">237."), "{pie}");

    // Aucune ligne : l'état vide, avec le texte du gabarit, échappé.
    let none = chart(&body, "none", "</figure>");
    assert!(
        none.ends_with("<p class=\"ui-chart-empty\">Nothing &lt;yet&gt;</p>\n</figure>")
            || none.contains("<p class=\"ui-chart-empty\">Nothing &lt;yet&gt;</p>"),
        "{none}"
    );
    assert!(!none.contains("<svg") && !none.contains("<details"));

    // Le sparkline : une image nommée dans la ligne de texte.
    let at = body.find("class=\"ui-chart ui-chart-sparkline\"").unwrap();
    let spark = &body[body[..at].rfind("<span").unwrap()..];
    let spark = &spark[..spark.find("</span>").unwrap()];
    assert!(
        spark.contains("role=\"img\"") && spark.contains("aria-label=\"Units\""),
        "{spark}"
    );
    assert!(spark.contains("<svg viewBox=\"0 0 100 24\" preserveAspectRatio=\"none\" aria-hidden=\"true\">"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sheet_served_with_a_chart_has_its_rules_and_both_schemes() {
    let s = start("sheet").await;
    let (_, _, body) = get(s.port, "/").await;
    let href = &body[body.find("/_lingot/ui/").unwrap()..];
    let href = &href[..href.find('"').unwrap()];
    let (status, _, css) = get(s.port, href).await;
    assert_eq!(status, 200);
    for rule in [
        ".ui-chart-legend",
        ".ui-chart-round",
        ".ui-chart-sparkline",
        "@container",
        "@media print",
        "#257de0",
        "#338ced",
    ] {
        assert!(css.contains(rule), "{rule}");
    }
}
