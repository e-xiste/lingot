//! Banc n° 1 (10 décembre 2026), par HTTP sur un vrai serveur : ce que les
//! gabarits rendent. Le nombre zéro est faux dans `{{#if}}`, les
//! comparaisons d'ordre, `{{date}}` sans `[i18n]`, `{{links}}`, un partiel
//! qui reçoit une ligne, et l'onglet de navigation marqué par Lingot.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"banc\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/b.redb\"\n[ui]\ntheme = \"aura\"\n";

const SOURCE: &str = "
view nums() as select g.value as n from generate_series(0, 2) g limit 3;
policy nums: public;
view total() returns one as select count(*) as n from generate_series(1, 3) g;
policy total: public;
page \"/\" (day date = null, q text = null)
  load nums = nums() load total = total() render \"home.html\";
page \"/t/{name}\" (name text) render \"tabs.html\";
page \"/t/{name}/more\" (name text) render \"tabs.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "home.html",
        "<!doctype html><html lang=\"fr\"><head><title>t</title></head><body><h1>t</h1>\
<ul>{{#each nums.rows as r}}<li>{{#if r.n}}yes{{r.n}}{{else}}zero{{/if}}{{#if r.n > 1}} big{{/if}}{{#if r.n <= 1}} small{{/if}}{{#if 2 <= r.n}} two{{/if}}</li>{{/each}}</ul>\
<p id=\"d\">{{date params.day 'fr'}}</p><p id=\"e\">{{date params.day 'en'}}</p>\
<p id=\"l\">{{links params.q tag='/tag/' mention='/u/'}}</p>\
<div id=\"one\">{{> row r=total}}</div><div id=\"each\">{{#each nums.rows as x}}{{> row r=x}}{{/each}}</div>\
</body></html>",
    ),
    ("_row.html", "<b>{{r.n}}</b>"),
    (
        "tabs.html",
        "<!doctype html><html lang=\"fr\"><head><title>t</title></head><body><h1>t</h1>\
<nav ui=\"tabs\" aria-label=\"Sections\"><a href=\"/t/{{params.name}}\">Un</a><a href=\"/t/{{params.name}}/more?x=1\">Plus</a></nav>\
</body></html>",
    ),
];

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
    let dir = std::env::temp_dir().join(format!("lingot-web-banc1-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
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

#[tokio::test]
async fn templates_render_what_the_bench_needed() {
    let s = start("pages").await;
    // `q` : « Salut @Max <b> #Été a#b x@y.z » et un saut de ligne.
    let (status, body) = get(
        s.port,
        "/?day=2027-03-02&q=Salut%20%40Max%20%3Cb%3E%20%23%C3%89t%C3%A9%20a%23b%20x%40y.z%0Afin",
    )
    .await;
    assert_eq!(status, 200, "{body}");
    // Zéro est faux ; ordre contre un littéral, des deux côtés.
    assert!(
        body.contains("<li>zero small</li><li>yes1 small</li><li>yes2 big two</li>"),
        "{body}"
    );
    // Dates en forme longue, langue nommée, sans `[i18n]`.
    assert!(body.contains("<p id=\"d\">2 mars 2027</p>"), "{body}");
    assert!(body.contains("<p id=\"e\">March 2, 2027</p>"), "{body}");
    // Liens : texte échappé, mot en minuscules et encodé dans l'adresse,
    // rien au milieu d'un mot, saut de ligne gardé.
    assert!(
        body.contains(
            "<p id=\"l\">Salut <a href=\"/u/max\">@Max</a> &lt;b&gt; <a href=\"/tag/%C3%A9t%C3%A9\">#Été</a> a#b x@y.z<br>fin</p>"
        ),
        "{body}"
    );
    // Le même partiel pour une vue `returns one` et pour une boucle.
    assert!(body.contains("<div id=\"one\"><b>3</b></div>"), "{body}");
    assert!(
        body.contains("<div id=\"each\"><b>0</b><b>1</b><b>2</b></div>"),
        "{body}"
    );
    // Valeurs absentes : rien, sans erreur.
    let (status, body) = get(s.port, "/").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("<p id=\"d\"></p>"), "{body}");
    assert!(body.contains("<p id=\"l\"></p>"), "{body}");
}

#[tokio::test]
async fn the_current_navigation_tab_is_marked_by_lingot() {
    let s = start("tabs").await;
    let (_, first) = get(s.port, "/t/a%20b").await;
    assert!(
        first.contains("href=\"/t/a%20b\" aria-current=\"page\">Un</a>"),
        "{first}"
    );
    assert!(first.contains("href=\"/t/a%20b/more?x=1\">Plus</a>"), "{first}");
    // La chaîne de requête du lien ne compte pas ; celle de la page non plus.
    let (_, more) = get(s.port, "/t/a%20b/more?y=2").await;
    assert!(more.contains("href=\"/t/a%20b\">Un</a>"), "{more}");
    assert!(
        more.contains("href=\"/t/a%20b/more?x=1\" aria-current=\"page\">Plus</a>"),
        "{more}"
    );
}
