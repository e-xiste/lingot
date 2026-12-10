//! Rapport n° 57, G2 (10 décembre 2026), de bout en bout par HTTP : dans
//! un tableau éditable trié par une colonne éditable, une ligne renommée
//! qui quitte la page ne fait jamais rendre le formulaire d'une autre
//! ligne, même de version égale (toutes les lignes neuves sont à 0).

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
    fn cookies(&self) -> Vec<String> {
        self.head
            .lines()
            .filter_map(|l| l.strip_prefix("set-cookie: "))
            .map(|c| c.split(';').next().unwrap_or("").to_string())
            .collect()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!(
            "content-length: {}\r\ncontent-type: application/x-www-form-urlencoded\r\n",
            body.len()
        ));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = String::from_utf8_lossy(raw.get(split + 4..).unwrap_or_default()).to_string();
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
        body,
    }
}

const TOML: &str =
    "name = \"items\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/n.redb\"\n[ui]\n";

const SOURCE: &str = "
table items (id id primary key, title text not null, qty int not null default 1, version int not null default 0);
view all_items() as select i.id, i.title, i.qty, i.version from items i
  order by i.id page 3 sort (title, qty) scan (items);
policy all_items: public;
action rename_item(id id, version int, title text) as
begin
  check length(:title) between 1 and 60 else 'title_length';
  check exists (select 1 from items i where i.id = :id and i.version = :version) else 'stale' status 409;
  update items set title = :title, version = :version + 1 where id = :id;
end;
policy rename_item: public unscoped (items);
action set_qty(id id, version int, qty int) as
begin
  check :qty between 0 and 999 else 'qty_range';
  check exists (select 1 from items i where i.id = :id and i.version = :version) else 'stale' status 409;
  update items set qty = :qty, version = :version + 1 where id = :id;
end;
policy set_qty: public unscoped (items);
page \"/\" (sort text = null, cursor text = null)
  load items = all_items(sort => :sort, cursor => :cursor)
  render \"grid.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Items</title></head><body>{{> content}}</body></html>";
const TEXTS: &str = "data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\" data-form-kept=\"Yours:\" data-form-conflict=\"Changed elsewhere.\"";

fn grid() -> String {
    let cell = |action: &str, field: &str, value: &str, head: &str| {
        format!(
            "<td><form ui=\"form\" lingot-action=\"{action}\" {TEXTS}><input type=\"hidden\" name=\"id\" value=\"{{{{i.id}}}}\"><input type=\"hidden\" name=\"version\" value=\"{{{{i.version}}}}\">\
<input ui=\"input\" name=\"{field}\" value=\"{value}\" aria-labelledby=\"{head}\"><small ui=\"error\">Refused.</small><button ui=\"button\">Save</button></form></td>"
        )
    };
    format!(
        "<h1>Items</h1><table ui=\"datatable editable\" aria-label=\"Items\"><thead><tr><th id=\"h-title\">Title</th><th id=\"h-qty\">Qty</th></tr></thead><tbody>{{{{#each items.rows as i}}}}<tr>{}{}</tr>{{{{/each}}}}</tbody></table>",
        cell("rename_item", "title", "{{i.title}}", "h-title"),
        cell("set_qty", "qty", "{{i.qty}}", "h-qty"),
    )
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r57-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/base.html"), BASE).unwrap();
    std::fs::write(dir.join("templates/grid.html"), grid()).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    // Cinq lignes, toutes à la version 0.
    let folder = dir.join("seed");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("items.csv"),
        "id,title,qty,version\n1,Alpha,10,0\n2,Bravo,20,0\n3,Charlie,30,0\n4,Delta,40,0\n5,Echo,50,0\n",
    )
    .unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &folder, &|p: &[String]| p.to_vec()).unwrap();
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

struct Browser {
    port: u16,
    jar: Vec<String>,
}

impl Browser {
    async fn go(&mut self, method: &str, path: &str, extra: &[(&str, &str)], body: &str) -> Resp {
        let cookie = self.jar.join("; ");
        let mut h: Vec<(&str, &str)> = extra.to_vec();
        if !cookie.is_empty() {
            h.push(("cookie", &cookie));
        }
        let r = send(self.port, method, path, &h, body).await;
        for c in r.cookies() {
            let name = c.split('=').next().unwrap_or("").to_string();
            self.jar.retain(|k| !k.starts_with(&format!("{name}=")));
            if !c.ends_with('=') {
                self.jar.push(c);
            }
        }
        r
    }
}

fn csrf(page: &str) -> String {
    let at = page.find("name=\"_csrf\" value=\"").unwrap() + 20;
    page[at..at + page[at..].find('"').unwrap()].to_string()
}

/// Les identifiants cachés (`id`) des formulaires d'un morceau de HTML.
fn ids(html: &str) -> Vec<String> {
    html.split("name=\"id\" value=\"")
        .skip(1)
        .map(|s| s[..s.find('"').unwrap()].to_string())
        .collect()
}

#[tokio::test]
async fn a_row_that_leaves_the_sorted_page_gives_no_form_of_another_row() {
    let s = start("sorted").await;
    let host = format!("http://localhost:{}", s.port);
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let page = b.go("GET", "/?sort=title", &[], "").await;
    assert_eq!(page.status, 200);
    // Page 1 triée : Alpha, Bravo, Charlie ; la cellule Title de Alpha est le
    // formulaire `rename_item` de rang 1.
    let token = csrf(&page.body);
    let head = [("x-lingot-form", "rename_item 1"), ("origin", host.as_str())];
    let body = format!("_csrf={token}&_back=%2F%3Fsort%3Dtitle&_form=1&id=1&version=0&title=Zulu");
    let r = b.go("POST", "/_action/rename_item", &head, &body).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.header("x-lingot-fragment"), Some("1"));
    let at = r.body.find("<template data-part=\"form\"").unwrap();
    let form = &r.body[at..at + r.body[at..].find("</template>").unwrap()];
    // Zulu a quitté la page : aucun formulaire, surtout pas celui de
    // Delta (id 4, version 0), qui a pris sa place.
    assert!(ids(form).is_empty(), "{form}");
    assert!(
        form.starts_with("<template data-part=\"form\" data-count=\"3\">"),
        "{form}"
    );
    // Une ligne qui reste sur la page : son propre formulaire, la version
    // que l'écriture a donnée.
    let body = format!("_csrf={token}&_back=%2F%3Fsort%3Dtitle&_form=1&id=2&version=0&title=Bravo2");
    let r = b.go("POST", "/_action/rename_item", &head, &body).await;
    assert_eq!(r.status, 200);
    let at = r.body.find("<template data-part=\"form\"").unwrap();
    let form = &r.body[at..at + r.body[at..].find("</template>").unwrap()];
    assert_eq!(ids(form), vec!["2".to_string()], "{form}");
    assert!(form.contains("name=\"version\" value=\"1\""), "{form}");
    // Rien n'a été écrit sur une autre ligne.
    let page = b.go("GET", "/?sort=-title", &[], "").await;
    assert!(page.body.contains("value=\"Zulu\"") && page.body.contains("value=\"Echo\""));
    let page = b.go("GET", "/", &[], "").await;
    assert!(page.body.contains("value=\"Charlie\""), "{}", page.body);
}

/// Un refus (409) d'une ligne qui n'est plus sur la page : aucun formulaire
/// n'est marqué à sa place.
#[tokio::test]
async fn a_refusal_for_a_row_off_the_page_marks_no_other_row() {
    let s = start("refused").await;
    let host = format!("http://localhost:{}", s.port);
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let page = b.go("GET", "/?sort=title", &[], "").await;
    let token = csrf(&page.body);
    let head = [("x-lingot-form", "set_qty 1"), ("origin", host.as_str())];
    // Echo (id 5) n'est pas sur la page 1 triée ; version périmée.
    let body = format!("_csrf={token}&_back=%2F%3Fsort%3Dtitle&_form=1&id=5&version=7&qty=3");
    let r = b.go("POST", "/_action/set_qty", &head, &body).await;
    assert_eq!(r.status, 409, "{}", r.body);
    let at = r.body.find("<template data-part=\"form\"").unwrap();
    let form = &r.body[at..at + r.body[at..].find("</template>").unwrap()];
    assert!(ids(form).is_empty(), "{form}");
}
