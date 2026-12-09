//! Interface riche, tranche 1 (9 décembre 2026), de bout en bout par HTTP :
//! un formulaire `ui="form"` envoyé par le module (`X-Lingot-Form`) reçoit
//! où aller au lieu d'une redirection, avec le statut du code d'échec (409
//! pour un conflit de version) ; la relecture rend la même page coupée au
//! formulaire, aux zones `lingot-live` et aux notifications. Sans l'en-tête,
//! rien ne change.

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
    "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/n.redb\"\n[ui]\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null, words int not null default 100, version int not null default 0);
view all_notes() as select n.id, n.title from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
view note(id id) returns one as select n.id, n.title, n.version from notes n where n.id = :id;
policy note: public;
action add_note(title text, words int = 100, price decimal(2) = null, code text = '') as
begin
  check length(:title) between 2 and 40 else 'title_length';
  check :words >= 10 and :words <= 900 else 'words_range';
  check only(:code, 'abc') else 'code_chars';
  let id = insert into notes (title, words) values (:title, :words) returning id;
  return :id as id;
end;
policy add_note: public;
action save_note(id id, version int, title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set title = :title, version = :version + 1 where id = :id;
end;
policy save_note: public unscoped (notes);
page \"/\" () load notes = all_notes() render \"home.html\" layout \"base.html\";
page \"/notes/{id}\" (id id) load note = note(id => :id) render \"note.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body>{{> content}}</body></html>";
const HOME: &str = "<h1>Notes</h1>\
<form ui=\"form\" lingot-action=\"add_note\" data-form-offline=\"Offline.\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{request.input.title}}\"></label><small ui=\"error\">2 to 40.</small>\
<label ui=\"label\">Words <input ui=\"input\" name=\"words\"></label>\
<label ui=\"label\">Price <input ui=\"input\" name=\"price\"></label>\
<label ui=\"label\">Code <input ui=\"input\" name=\"code\"></label>\
<button ui=\"button\">Add</button></form>\
<ul lingot-live>{{#each notes.rows as n}}<li>{{n.title}}</li>{{/each}}</ul>\
{{#if request.result.id}}<div ui=\"toast success\"><p>Added.</p></div>{{/if}}";
const NOTE: &str = "<h1>Note</h1>\
<form ui=\"form autosave\" lingot-action=\"save_note\" data-form-offline=\"Offline.\" data-form-saving=\"Saving\" data-form-saved=\"Saved\" data-form-conflict=\"Changed elsewhere.\">\
<input type=\"hidden\" name=\"id\" value=\"{{note.id}}\"><input type=\"hidden\" name=\"version\" value=\"{{note.version}}\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{note.title}}\"></label><small ui=\"error\">2 to 40.</small>\
<button ui=\"button\">Save</button></form>";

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

fn write_app(dir: &std::path::Path, source: &str, note: &str) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in [("base.html", BASE), ("home.html", HOME), ("note.html", note)] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-riche-{}-{name}", std::process::id()));
    write_app(&dir, SOURCE, NOTE);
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

/// Un navigateur : ses cookies.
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

#[tokio::test]
async fn the_module_is_told_where_to_go_and_reads_a_fragment() {
    let s = start("protocol").await;
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let page = b.go("GET", "/", &[], "").await;
    assert_eq!(page.status, 200);
    // Les règles de l'action, que le navigateur juge à la sortie des champs.
    assert!(
        page.body.contains(r#"data-rules="{&quot;title&quot;:{&quot;e&quot;:1,&quot;min&quot;:2,&quot;max&quot;:40},&quot;words&quot;:{&quot;p&quot;:&quot;-?[0-9]+&quot;,&quot;lo&quot;:10,&quot;hi&quot;:900},&quot;price&quot;:{&quot;p&quot;:&quot;-?[0-9]+(\\.[0-9]{1,2})?&quot;},&quot;code&quot;:{&quot;o&quot;:&quot;abc&quot;}}""#),
        "{}",
        page.body
    );
    assert!(page.body.contains("<small class=\"ui-error\" hidden>2 to 40.</small>"));
    assert!(page.body.contains("<script type=\"module\" src=\"/_lingot/ui/form."));
    let token = csrf(&page.body);
    let post = |title: &str| format!("_csrf={token}&_back=%2F&_form=1&title={title}&words=20");
    let module = [("x-lingot-form", "add_note 1"), ("origin", "http://localhost")];

    // Échec : 400, où revenir, le code ; ni redirection ni corps.
    let host = format!("http://localhost:{}", s.port);
    let module_here = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    let r = b.go("POST", "/_action/add_note", &module_here, &post("x")).await;
    assert_eq!(r.status, 400, "{}", r.head);
    assert_eq!(r.header("x-lingot-location"), Some("/"));
    assert_eq!(r.header("x-lingot-error"), Some("title_length"));
    assert_eq!(r.header("location"), None);
    assert_eq!(r.header("cache-control"), Some("no-store"));
    // La relecture : le formulaire marqué, les zones, rien d'autre.
    let f = b.go("GET", "/", &[("x-lingot-form", "add_note 1")], "").await;
    assert_eq!(f.status, 200);
    assert_eq!(f.header("x-lingot-fragment"), Some("1"));
    assert_eq!(f.header("cache-control"), Some("no-store"));
    assert!(
        f.body.starts_with(
            "<template data-part=\"form\" data-count=\"1\"><form method=\"post\" action=\"/_action/add_note\""
        ),
        "{}",
        f.body
    );
    assert!(
        f.body
            .contains("aria-invalid=\"true\" aria-describedby=\"add_note-title-error\"")
    );
    assert!(
        f.body
            .contains("<small class=\"ui-error\" id=\"add_note-title-error\">2 to 40.</small>")
    );
    assert!(f.body.contains("value=\"x\""), "typed value given back");
    assert!(
        f.body
            .contains("<template data-part=\"live\"><ul lingot-live></ul></template>"),
        "{}",
        f.body
    );
    assert!(!f.body.contains("<h1>") && !f.body.contains("<script"));
    // Le message est lu une fois.
    let again = b.go("GET", "/", &[], "").await;
    assert!(!again.body.contains("aria-invalid"));

    // Succès : 200 et l'adresse ; la relecture porte la notification et la
    // zone à jour, le formulaire vidé.
    let token = csrf(&again.body);
    let post = |title: &str| format!("_csrf={token}&_back=%2F&_form=1&title={title}&words=20");
    let r = b.go("POST", "/_action/add_note", &module_here, &post("Hello")).await;
    assert_eq!(
        (r.status, r.header("x-lingot-location"), r.header("x-lingot-error")),
        (200, Some("/"), None)
    );
    let f = b.go("GET", "/", &[("x-lingot-form", "add_note 1")], "").await;
    assert!(
        f.body
            .contains("<template data-part=\"live\"><ul lingot-live><li>Hello</li></ul></template>"),
        "{}",
        f.body
    );
    assert!(
        f.body.contains("<template data-part=\"toast\"><div class=\"ui-toast"),
        "{}",
        f.body
    );
    assert!(f.body.contains("name=\"title\" value=\"\""));

    // Une autre origine reste refusée, jeton ou pas : pas d'adresse.
    let r = b.go("POST", "/_action/add_note", &module, &post("Other")).await;
    assert_eq!((r.status, r.header("x-lingot-location")), (403, None));
    // Un jeton faux : la page de refus, telle quelle.
    let r = b
        .go(
            "POST",
            "/_action/add_note",
            &module_here,
            "_csrf=nope&_back=%2F&title=Hello",
        )
        .await;
    assert_eq!((r.status, r.header("x-lingot-location")), (403, None));
    // Sans l'en-tête : la redirection 303 d'avant.
    let page = b.go("GET", "/", &[], "").await;
    let token = csrf(&page.body);
    let r = b
        .go(
            "POST",
            "/_action/add_note",
            &[("origin", host.as_str())],
            &format!("_csrf={token}&_back=%2F&title=Plain"),
        )
        .await;
    assert_eq!(
        (r.status, r.header("location"), r.header("x-lingot-location")),
        (303, Some("/"), None)
    );
    // Un en-tête mal formé : la page entière.
    let r = b.go("GET", "/", &[("x-lingot-form", "add_note zero")], "").await;
    assert!(r.body.contains("<h1>Notes</h1>") && r.header("x-lingot-fragment").is_none());
}

#[tokio::test]
async fn a_stale_version_is_a_conflict() {
    let s = start("conflict").await;
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let host = format!("http://localhost:{}", s.port);
    let module = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    let page = b.go("GET", "/", &[], "").await;
    let token = csrf(&page.body);
    let r = b
        .go(
            "POST",
            "/_action/add_note",
            &module,
            &format!("_csrf={token}&_back=%2F&_form=1&title=First"),
        )
        .await;
    assert_eq!(r.status, 200);
    let note = b.go("GET", "/notes/1", &[], "").await;
    assert!(
        note.body.contains("class=\"ui-form ui-form-autosave\""),
        "{}",
        note.body
    );
    let token = csrf(&note.body);
    let save = [("x-lingot-form", "save_note 1"), ("origin", host.as_str())];
    let body = |v: u32, t: &str| format!("_csrf={token}&_back=%2Fnotes%2F1&_form=1&id=1&version={v}&title={t}");
    let r = b.go("POST", "/_action/save_note", &save, &body(0, "Second")).await;
    assert_eq!((r.status, r.header("x-lingot-location")), (200, Some("/notes/1")));
    let f = b.go("GET", "/notes/1", &[("x-lingot-form", "save_note 1")], "").await;
    assert!(f.body.contains("name=\"version\" value=\"1\""), "{}", f.body);
    // La même version une seconde fois : 409, rien n'est écrit.
    let r = b.go("POST", "/_action/save_note", &save, &body(0, "Third")).await;
    assert_eq!((r.status, r.header("x-lingot-error")), (409, Some("stale")));
    let _ = b.go("GET", "/notes/1", &[("x-lingot-form", "save_note 1")], "").await;
    let page = b.go("GET", "/notes/1", &[], "").await;
    assert!(page.body.contains("value=\"Second\""));
}

#[test]
fn an_autosave_needs_a_conflict_code() {
    let dir = std::env::temp_dir().join(format!("lingot-web-riche-{}-noversion", std::process::id()));
    let source = SOURCE.replace(" else 'stale' status 409;", " else 'stale';");
    write_app(&dir, &source, NOTE);
    let Err(e) = lingot_web::load_program(&dir) else {
        panic!("refused")
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        e.contains("E0517")
            && e.contains("`ui=\"form autosave\"` calls action `save_note`, which has no conflict code"),
        "{e}"
    );
}
