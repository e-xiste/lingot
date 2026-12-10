//! Interface riche, tranche 3 (10 décembre 2026), de bout en bout par HTTP :
//! les valeurs d'un `<select multiple>` arrivent en une liste `json`
//! d'identifiants ; la recherche d'un champ `ui="reference"`
//! (`GET /_lingot/ui/reference/<vue>`) exige l'en-tête du module, n'admet
//! que `q`, et suit la règle de la vue avec la session du visiteur.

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
const ASK: (&str, &str) = ("x-lingot-reference", "1");

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/n.redb\"\n[ui]\n";

const SOURCE: &str = "
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null
);
table links (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  note_id id not null references notes(id) on delete cascade
);
view my_notes() as
  select n.id, n.title from notes n where n.owner = session.user_id order by n.title, n.id limit 100;
policy my_notes: authenticated;
view my_links() as
  select l.id, n.title from links l join notes n on n.id = l.note_id
  where l.owner = session.user_id order by l.id limit 100;
policy my_links: authenticated;
view find_notes(q text = null) as
  select n.id, n.title as label from notes n
  where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 10;
policy find_notes: authenticated;
action add_note(title text) as
begin
  insert into notes (owner, title) values (session.user_id, :title);
end;
policy add_note: authenticated;
action link_notes(notes json = null) as
begin
  delete from links where owner = session.user_id;
  insert into links (owner, note_id)
    select session.user_id, x.id from json_each(:notes, '') e
    join notes x on x.id = json_id(e.value, '') where x.owner = session.user_id;
end;
policy link_notes: authenticated;
action pin_note(id id) as
begin
  -- Rapport n° 58 (G1), changement de règle délibéré : l'action relit la
  -- vue de la référence pour l'`id` reçu (E0524).
  check exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else 'not_found';
  insert into links (owner, note_id)
    select session.user_id, x.id from notes x where x.id = :id and x.owner = session.user_id;
end;
policy pin_note: authenticated;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load notes = my_notes() load links = my_links() render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body>{{> content}}</body></html>";
const LOGIN: &str = "<h1>Sign in</h1><form lingot-action=\"auth_signup\"><label ui=\"label\">Email <input ui=\"input\" type=\"email\" name=\"email\"></label>\
<label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Sign up</button></form>";
const HOME: &str = "<h1>Notes</h1><ul>{{#each links.rows as l}}<li>{{l.title}}</li>{{/each}}</ul>\
<form lingot-action=\"add_note\"><label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label><button ui=\"button\">Add</button></form>\
<form lingot-action=\"link_notes\"><label ui=\"label\">Notes <select multiple ui=\"multiselect\" name=\"notes\" data-multiselect-labels=\"Remove|No match|1 match|# matches\">\
{{#each notes.rows as n}}<option value=\"{{n.id}}\">{{n.title}}</option>{{/each}}</select></label><button ui=\"button\">Link</button></form>\
<form lingot-action=\"pin_note\"><label ui=\"label\">Note <select ui=\"reference find_notes\" name=\"id\" required data-reference-labels=\"No match|1 match|# matches|Search failed\">\
<option value=\"\">Search a note</option></select></label><button ui=\"button\">Pin</button></form>";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-riche3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in [("base.html", BASE), ("login.html", LOGIN), ("home.html", HOME)] {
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

async fn form(port: u16, page: &str, cookie: Option<&str>, action: &str, fields: &str) -> Resp {
    let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", *c)).collect();
    let shown = send(port, "GET", page, &headers, "").await;
    assert_eq!(shown.status, 200, "{page}: {}", shown.head);
    let anon;
    let cookie = match cookie {
        Some(c) => c,
        None => {
            anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
            &anon
        }
    };
    let back = page.replace('/', "%2F");
    let body = format!("_csrf={}&_back={back}&{fields}", shown.hidden("_csrf"));
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

async fn account(port: u16, email: &str) -> String {
    let r = form(
        port,
        "/login",
        None,
        "auth_signup",
        &format!("email={email}&password=motdepasse"),
    )
    .await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

async fn links(port: u16, cookie: &str) -> Vec<String> {
    let r = send(port, "GET", "/", &[("cookie", cookie)], "").await;
    r.body
        .split("<li>")
        .skip(1)
        .map(|s| s.split("</li>").next().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_multiple_choice_arrives_as_a_list_of_identifiers() {
    let s = start("multi").await;
    let ada = account(s.port, "ada%40example.org").await;
    for t in ["Rust", "Go", "Zig"] {
        let r = form(s.port, "/", Some(&ada), "add_note", &format!("title={t}")).await;
        assert_eq!(r.status, 303, "{}", r.body);
    }
    // Le module et le champ natif, sur la page.
    let page = send(s.port, "GET", "/", &[("cookie", &ada)], "").await;
    assert!(page.body.contains("<select multiple name=\"notes\""), "{}", page.body);
    assert!(page.body.contains("/_lingot/ui/picker."), "{}", page.body);
    // Deux valeurs : deux liens, dans l'ordre reçu.
    let r = form(s.port, "/", Some(&ada), "link_notes", "notes=3&notes=1").await;
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(links(s.port, &ada).await, vec!["Zig", "Rust"]);
    // Une valeur qui n'est pas un identifiant : refusée, rien ne change.
    for bad in [
        "notes=1&notes=x",
        "notes=01",
        "notes=-1",
        "notes=1.0",
        "notes=99999999999999999999",
    ] {
        let r = form(s.port, "/", Some(&ada), "link_notes", bad).await;
        assert_eq!(r.status, 303, "{bad}: {}", r.head);
        let flash = format!("{ada}; lingot_flash={}", r.cookie("lingot_flash").expect("flash"));
        let shown = send(s.port, "GET", "/", &[("cookie", &flash)], "").await;
        assert!(
            shown.body.contains("ui-multiselect ui-invalid\" aria-invalid=\"true\""),
            "{bad}: {}",
            shown.body
        );
        assert_eq!(links(s.port, &ada).await, vec!["Zig", "Rust"], "{bad}");
    }
    // Aucune valeur : la liste est vide (le défaut, `null`).
    let r = form(s.port, "/", Some(&ada), "link_notes", "").await;
    assert_eq!(r.status, 303, "{}", r.body);
    assert!(links(s.port, &ada).await.is_empty());
    // Les identifiants d'un autre compte ne lient rien (E0409 à la compilation).
    let bob = account(s.port, "bob%40example.org").await;
    let r = form(s.port, "/", Some(&bob), "link_notes", "notes=1&notes=2").await;
    assert_eq!(r.status, 303, "{}", r.body);
    assert!(links(s.port, &bob).await.is_empty());
}

#[tokio::test]
async fn a_reference_searches_under_the_rule_of_its_view() {
    let s = start("reference").await;
    let ada = account(s.port, "ada%40example.org").await;
    for t in ["Rust", "Go", "Rustacean"] {
        form(s.port, "/", Some(&ada), "add_note", &format!("title={t}")).await;
    }
    let page = send(s.port, "GET", "/", &[("cookie", &ada)], "").await;
    assert!(page.body.contains("data-reference=\"find_notes\""), "{}", page.body);
    let r = send(
        s.port,
        "GET",
        "/_lingot/ui/reference/find_notes?q=rus",
        &[ASK, ("cookie", &ada)],
        "",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        r.body,
        "[{\"id\":3,\"label\":\"Rustacean\"},{\"id\":1,\"label\":\"Rust\"}]"
    );
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    // Le compte d'un autre : la règle de la vue, rien de ce qui n'est pas à lui.
    let bob = account(s.port, "bob%40example.org").await;
    let r = send(
        s.port,
        "GET",
        "/_lingot/ui/reference/find_notes?q=rus",
        &[ASK, ("cookie", &bob)],
        "",
    )
    .await;
    assert_eq!((r.status, r.body.as_str()), (200, "[]"));
    // Sans session : 401, défi de la session.
    let r = send(s.port, "GET", "/_lingot/ui/reference/find_notes?q=rus", &[ASK], "").await;
    assert_eq!(r.status, 401);
    assert_eq!(r.header("www-authenticate"), Some("Lingot-Session"));
    // Sans l'en-tête du module (un lien, un autre site) : 400.
    let r = send(
        s.port,
        "GET",
        "/_lingot/ui/reference/find_notes?q=rus",
        &[("cookie", &ada)],
        "",
    )
    .await;
    assert_eq!(r.status, 400);
    // Un autre paramètre, deux `q`, un texte trop long : 400.
    let long = format!("/_lingot/ui/reference/find_notes?q={}", "a".repeat(201));
    for path in [
        "/_lingot/ui/reference/find_notes?q=a&x=1",
        "/_lingot/ui/reference/find_notes?q=a&q=b",
        long.as_str(),
    ] {
        let r = send(s.port, "GET", path, &[ASK, ("cookie", &ada)], "").await;
        assert_eq!(r.status, 400, "{path}");
    }
    // Une vue qu'aucun champ ne nomme n'a pas de route.
    let r = send(
        s.port,
        "GET",
        "/_lingot/ui/reference/my_notes?q=a",
        &[ASK, ("cookie", &ada)],
        "",
    )
    .await;
    assert_eq!(r.status, 404);
    // Le choix envoyé est un `id` comme un autre.
    let r = form(s.port, "/", Some(&ada), "pin_note", "id=3").await;
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(links(s.port, &ada).await, vec!["Rustacean"]);
}
