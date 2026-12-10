//! Modules client déclarés et carte (10 décembre 2026), de bout en bout par
//! HTTP : le module et le chargeur servis sous un nom à empreinte aux seules
//! pages de l'hôte ; les données de l'hôte en JSON, sous la règle de la vue ;
//! la relecture (`X-Lingot-Data`) et l'appel d'action (`X-Lingot-Module`) ;
//! la politique de contenu élargie aux seuls hôtes déclarés.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const CALL: (&str, &str) = ("x-lingot-module", "1");

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n[ui]\nmax_js_bytes = 170000\nmax_js_gzip_bytes = 52000\n[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"© Map & <contributors>\"\n[client]\nhosts = \"https://api.example.org\"\n";

const SOURCE: &str = "
table sales (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  label text not null,
  total int not null
);
table shops (id id primary key, name text not null, lat decimal(6) not null, lon decimal(6) not null);
view my_sales(min int = 0) as
  select s.id, s.label, s.total from sales s
  where s.owner = session.user_id and s.total >= :min order by s.id limit 100;
policy my_sales: authenticated;
view shops_in(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select s.id, s.name, s.lat, s.lon from shops s
  where inside(s.lat, s.lon, :south, :west, :north, :east) order by s.id desc page 100;
policy shops_in: public;
action add_sale(label text, total int) as
begin
  check length(:label) between 1 and 40 else 'label_length' status 422;
  check :total >= 0 else 'negative';
  let sale_id = insert into sales (owner, label, total) values (session.user_id, :label, :total) returning id;
  return :sale_id as id, :total as total;
end;
policy add_sale: authenticated;
action add_shop(name text, lat decimal(6), lon decimal(6)) as
begin
  insert into shops (name, lat, lon) values (:name, :lat, :lon);
end;
policy add_shop: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (min int = 0) authenticated load sales = my_sales(min => :min) render \"home.html\" layout \"base.html\";
page \"/shops\" (south decimal(6) = 41.0, west decimal(6) = -5.0, north decimal(6) = 51.0, east decimal(6) = 9.0)
  load shops = shops_in(south => :south, west => :west, north => :north, east => :east)
  render \"shops.html\" layout \"base.html\";
page \"/plain\" () render \"plain.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>";
const LOGIN: &str = "<h1>Sign in</h1><form lingot-action=\"auth_signup\"><label ui=\"label\">Email <input ui=\"input\" type=\"email\" name=\"email\"></label>\
<label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Sign up</button></form>";
const HOME: &str = "<h1>Sales</h1><div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_sale\"><ul>{{#each sales.rows as s}}<li>{{s.label}}: {{s.total}}</li>{{/each}}</ul></div>";
const SHOPS: &str = "<h1>Shops</h1><div ui=\"map search\" aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\"><ul>{{#each shops.rows as s}}<li><a href=\"/plain?shop={{s.id}}\" data-lat=\"{{s.lat}}\" data-lon=\"{{s.lon}}\">{{s.name}}</a></li>{{/each}}</ul></div>\
<form lingot-action=\"add_shop\"><label ui=\"label\">Name <input ui=\"input\" name=\"name\"></label><label ui=\"label\">Lat <input ui=\"input\" name=\"lat\"></label><label ui=\"label\">Lon <input ui=\"input\" name=\"lon\"></label><button ui=\"button\">Add</button></form>";
const PLAIN: &str = "<h1>Plain</h1><p>lingot-module=\"chart\" data-map-tiles=\"x\" are only words here.</p>";
const CHART: &str =
    "export default function (host, data, lingot) {\n  host.textContent = String(data.rows.length);\n}\n";

struct Served {
    port: u16,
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
    let dir = std::env::temp_dir().join(format!("lingot-web-client-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("client")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("client/chart.js"), CHART).unwrap();
    for (file, html) in [
        ("base.html", BASE),
        ("login.html", LOGIN),
        ("home.html", HOME),
        ("shops.html", SHOPS),
        ("plain.html", PLAIN),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

async fn account(port: u16, email: &str) -> String {
    let shown = send(port, "GET", "/login", &[], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Flogin&email={email}&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(port, "POST", "/_action/auth_signup", &[FORM, ("cookie", &anon)], &body).await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

/// La valeur d'un attribut de la page, déséchappée.
fn attr(body: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = body.find(&key)? + key.len();
    let raw = body[at..].split('"').next()?;
    Some(
        raw.replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&#39;", "'")
            .replace("&amp;", "&"),
    )
}

async fn call(port: u16, cookie: &str, csrf: &str, action: &str, fields: &str) -> Resp {
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, CALL, ("cookie", cookie)],
        &format!("_csrf={csrf}&{fields}"),
    )
    .await
}

const STRICT: &str = "default-src 'self'; frame-ancestors 'none'";

#[tokio::test]
async fn a_host_receives_its_rows_its_token_and_its_module() {
    let s = start("host").await;
    let ada = account(s.port, "ada@example.org").await;
    let home = send(s.port, "GET", "/", &[("cookie", &ada)], "").await;
    assert_eq!(home.status, 200, "{}", home.head);
    // Le repli rendu par le serveur reste dans l'hôte.
    assert!(
        home.body.contains(
            "<div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_sale\" data-lingot-json=\""
        ),
        "{}",
        home.body
    );
    assert!(home.body.contains("<ul></ul></div>"), "{}", home.body);
    assert_eq!(
        attr(&home.body, "data-lingot-json").unwrap(),
        "{\"rows\":[],\"next_cursor\":null}"
    );
    let csrf = attr(&home.body, "data-lingot-csrf").unwrap();
    assert!(csrf.len() > 40, "{csrf}");
    // Le module, annoncé par un lien, puis le chargeur ; aucun script en ligne.
    let link = home.body.split("<link rel=\"modulepreload\" href=\"").nth(1).unwrap();
    let module = link.split('"').next().unwrap();
    assert!(
        module.starts_with("/_lingot/client/chart.") && module.ends_with(".js"),
        "{module}"
    );
    assert!(
        link.starts_with(&format!(
            "{module}\" data-lingot-module=\"chart\"><script type=\"module\" src=\"/_lingot/client."
        )),
        "{link}"
    );
    assert!(home.body.ends_with("\"></script></body></html>"), "{}", home.body);
    assert_eq!(home.body.matches("<script").count(), 1);
    // La politique : l'hôte déclaré par `[client] hosts`, rien d'autre.
    // Règle changée le 10 décembre 2026 (rapport n° 60, m2) : une page qui
    // charge un module de l'application ferme aussi `form-action` et
    // `base-uri`.
    assert_eq!(
        home.header("content-security-policy"),
        Some(
            "default-src 'self'; img-src 'self' https://api.example.org; connect-src 'self' https://api.example.org; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
        )
    );
    // Le fichier : tel qu'écrit, immuable, jamais exécutable hors d'une page.
    let js = send(s.port, "GET", module, &[], "").await;
    assert_eq!((js.status, js.body.as_str()), (200, CHART));
    assert_eq!(js.header("content-type"), Some("text/javascript; charset=utf-8"));
    assert_eq!(js.header("cache-control"), Some("public, max-age=31536000, immutable"));
    let loader = home
        .body
        .split("<script type=\"module\" src=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let got = send(s.port, "GET", loader, &[], "").await;
    assert_eq!(got.status, 200);
    assert!(got.body.contains("lingot-module"), "{}", got.body);
    let other = module.replace(&module[22..38], "0000000000000000");
    assert_eq!(send(s.port, "GET", &other, &[], "").await.status, 404, "{other}");
    assert_eq!(
        send(s.port, "GET", "/_lingot/client/chart.js", &[], "").await.status,
        404
    );
    // Une page sans hôte : ni module, ni chargeur, la politique stricte, même
    // si son texte cite les attributs.
    let plain = send(s.port, "GET", "/plain", &[], "").await;
    assert_eq!(plain.status, 200);
    assert!(
        !plain.body.contains("<script") && !plain.body.contains("modulepreload"),
        "{}",
        plain.body
    );
    assert_eq!(plain.header("content-security-policy"), Some(STRICT));
}

#[tokio::test]
async fn a_module_calls_its_action_and_reads_its_view_again() {
    let s = start("call").await;
    let ada = account(s.port, "ada@example.org").await;
    let home = send(s.port, "GET", "/", &[("cookie", &ada)], "").await;
    let csrf = attr(&home.body, "data-lingot-csrf").unwrap();
    // Un appel : les valeurs de `return`, en JSON ; ni redirection ni message.
    let r = call(s.port, &ada, &csrf, "add_sale", "label=Tea&total=12").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":1,\"total\":12}"),
        "{}",
        r.head
    );
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert!(r.cookie("lingot_flash").is_none(), "{}", r.head);
    let r = call(s.port, &ada, &csrf, "add_sale", "label=%3Cb%3E%22Cake%22&total=30").await;
    assert_eq!(r.status, 200);
    // Un refus : le code, son champ, son statut.
    let r = call(s.port, &ada, &csrf, "add_sale", "label=&total=1").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (422, "{\"error\":{\"code\":\"label_length\",\"field\":\"label\"}}")
    );
    let r = call(s.port, &ada, &csrf, "add_sale", "label=x&total=-1").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"negative\",\"field\":\"total\"}}")
    );
    let r = call(s.port, &ada, &csrf, "add_sale", "label=x&total=abc").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"invalid_param\",\"field\":\"total\"}}")
    );
    // Sans jeton, d'une autre origine, sans session : refusés, en JSON.
    let r = call(s.port, &ada, "nope", "add_sale", "label=x&total=1").await;
    assert_eq!((r.status, r.body.as_str()), (403, "{\"error\":{\"code\":\"csrf\"}}"));
    let r = send(
        s.port,
        "POST",
        "/_action/add_sale",
        &[FORM, CALL, ("cookie", &ada), ("origin", "https://evil.example")],
        &format!("_csrf={csrf}&label=x&total=1"),
    )
    .await;
    assert_eq!((r.status, r.body.as_str()), (403, "{\"error\":{\"code\":\"origin\"}}"));
    let login = send(s.port, "GET", "/login", &[], "").await;
    let anon = format!("lingot_anon={}", login.cookie("lingot_anon").unwrap());
    let r = call(s.port, &anon, &login.hidden("_csrf"), "add_sale", "label=x&total=1").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (401, "{\"error\":{\"code\":\"unauthenticated\"}}"),
        "{}",
        r.head
    );
    assert!(r.header("location").is_none());
    // Le même envoi sans l'en-tête du module reste un formulaire : 303.
    let r = send(
        s.port,
        "POST",
        "/_action/add_sale",
        &[FORM, ("cookie", &ada)],
        &format!("_csrf={csrf}&_back=%2F&label=Jam&total=5"),
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);

    // La page rend les lignes dans l'attribut, échappées ; la relecture les
    // rend en JSON, avec les paramètres de la page.
    let home = send(s.port, "GET", "/", &[("cookie", &ada)], "").await;
    let rows = "{\"rows\":[{\"id\":1,\"label\":\"Tea\",\"total\":12},{\"id\":2,\"label\":\"<b>\\\"Cake\\\"\",\"total\":30},{\"id\":3,\"label\":\"Jam\",\"total\":5}],\"next_cursor\":null}";
    assert_eq!(attr(&home.body, "data-lingot-json").unwrap(), rows);
    assert!(!home.body.contains("<b>\"Cake"), "{}", home.body);
    let read = send(s.port, "GET", "/", &[("cookie", &ada), ("x-lingot-data", "sales")], "").await;
    assert_eq!((read.status, read.body.as_str()), (200, rows), "{}", read.head);
    assert_eq!(read.header("content-type"), Some("application/json"));
    assert_eq!(read.header("cache-control"), Some("no-store"));
    let read = send(
        s.port,
        "GET",
        "/?min=10",
        &[("cookie", &ada), ("x-lingot-data", "sales")],
        "",
    )
    .await;
    assert!(
        read.body.contains("Tea") && read.body.contains("Cake") && !read.body.contains("Jam"),
        "{}",
        read.body
    );
    // Sous la règle de la vue : un autre compte ne lit que ses lignes ; sans
    // session, 401 et non une redirection.
    let bob = account(s.port, "bob@example.org").await;
    let read = send(s.port, "GET", "/", &[("cookie", &bob), ("x-lingot-data", "sales")], "").await;
    assert_eq!(
        (read.status, read.body.as_str()),
        (200, "{\"rows\":[],\"next_cursor\":null}")
    );
    let read = send(s.port, "GET", "/", &[("x-lingot-data", "sales")], "").await;
    assert_eq!(
        (read.status, read.body.as_str()),
        (401, "{\"error\":{\"code\":\"unauthenticated\"}}"),
        "{}",
        read.head
    );
    // Un paramètre mal formé, un chargement qu'aucun hôte ne nomme.
    let read = send(
        s.port,
        "GET",
        "/?min=x",
        &[("cookie", &ada), ("x-lingot-data", "sales")],
        "",
    )
    .await;
    assert_eq!(
        (read.status, read.body.as_str()),
        (400, "{\"error\":{\"code\":\"invalid_param\"}}")
    );
    for (page, load) in [("/", "nope"), ("/shops", "shops"), ("/plain", "sales")] {
        let read = send(s.port, "GET", page, &[("cookie", &ada), ("x-lingot-data", load)], "").await;
        assert_eq!(
            (read.status, read.body.as_str()),
            (404, "{\"error\":{\"code\":\"not_found\"}}"),
            "{page} {load}"
        );
    }
}

#[tokio::test]
async fn a_map_page_brings_leaflet_its_tiles_and_keeps_its_list() {
    let s = start("map").await;
    let shown = send(s.port, "GET", "/shops", &[], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    for (name, lat, lon) in [
        ("Paris", "48.8566", "2.3522"),
        ("Lyon", "45.764", "4.8357"),
        ("Tokyo", "35.6762", "139.6503"),
    ] {
        let r = send(
            s.port,
            "POST",
            "/_action/add_shop",
            &[FORM, ("cookie", &anon)],
            &format!(
                "_csrf={}&_back=%2Fshops&name={name}&lat={lat}&lon={lon}",
                shown.hidden("_csrf")
            ),
        )
        .await;
        assert_eq!(r.status, 303, "{}", r.head);
    }
    let page = send(s.port, "GET", "/shops", &[], "").await;
    assert_eq!(page.status, 200);
    // Sans JavaScript : la liste des lieux, avec leurs liens.
    assert!(page.body.contains("<div aria-label=\"Shops\" data-map-labels=\"Zoom in|Zoom out|Close|# shops\" class=\"ui-map ui-map-search\"><ul><li><a href=\"/plain?shop=2\" data-lat=\"45.764000\" data-lon=\"4.835700\">Lyon</a></li><li><a href=\"/plain?shop=1\" data-lat=\"48.856600\" data-lon=\"2.352200\">Paris</a></li></ul></div>"), "{}", page.body);
    // Leaflet, puis le module de la carte avec la source de tuiles déclarée.
    let scripts: Vec<&str> = page
        .body
        .split("<script type=\"module\" src=\"")
        .skip(1)
        .map(|x| x.split("></script>").next().unwrap())
        .collect();
    assert_eq!(scripts.len(), 2, "{scripts:?}");
    assert!(
        scripts[0].starts_with("/_lingot/ui/leaflet.") && scripts[0].ends_with(".js\""),
        "{scripts:?}"
    );
    assert!(scripts[1].starts_with("/_lingot/ui/map."), "{scripts:?}");
    assert!(scripts[1].ends_with(".js\" data-map-tiles=\"https://tiles.example.org/{z}/{x}/{y}.png\" data-map-attribution=\"© Map &amp; &lt;contributors&gt;\""), "{scripts:?}");
    assert_eq!(
        page.header("content-security-policy"),
        Some("default-src 'self'; img-src 'self' https://tiles.example.org; frame-ancestors 'none'")
    );
    let leaflet = send(
        s.port,
        "GET",
        scripts[0].trim_end_matches('"'),
        &[("accept-encoding", "gzip")],
        "",
    )
    .await;
    assert_eq!(leaflet.status, 200);
    assert_eq!(leaflet.header("content-encoding"), Some("gzip"));
    assert_eq!(
        leaflet.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    let length: usize = leaflet.header("content-length").unwrap().parse().unwrap();
    assert!((40_000..50_000).contains(&length), "{length}");
    // La recherche de la carte : la page relue pour un autre rectangle.
    let moved = send(
        s.port,
        "GET",
        "/shops?south=30&west=130&north=40&east=145",
        &[("x-lingot-live", "1")],
        "",
    )
    .await;
    assert!(
        moved.body.contains(">Tokyo</a>") && !moved.body.contains(">Paris</a>"),
        "{}",
        moved.body
    );
    // Les autres pages ne chargent ni Leaflet ni la politique élargie.
    let plain = send(s.port, "GET", "/plain", &[], "").await;
    assert!(
        !plain.body.contains("leaflet") && !plain.body.contains("/_lingot/ui/map."),
        "{}",
        plain.body
    );
    assert_eq!(plain.header("content-security-policy"), Some(STRICT));
}
