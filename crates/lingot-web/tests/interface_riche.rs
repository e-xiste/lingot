//! Interface riche, tranche 1 (9 décembre 2026), de bout en bout par HTTP :
//! un formulaire `ui="form"` envoyé par le module (`X-Lingot-Form`) reçoit
//! où aller au lieu d'une redirection, avec le statut du code d'échec (409
//! pour un conflit de version). Rapport n° 54 (changement délibéré du
//! protocole) : la réponse porte elle-même la page coupée au formulaire,
//! aux zones `lingot-live` et aux notifications, lue juste après l'action ;
//! plus de message flash ni de relecture. Sans l'en-tête, rien ne change.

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
action rename_note(id id, title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  update notes set title = :title where id = :id;
end;
policy rename_note: public unscoped (notes);
action private_note(title text) as
begin
  insert into notes (title) values (:title);
end;
policy private_note: authenticated;
action save_note(id id, version int, title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set title = :title, version = :version + 1 where id = :id;
end;
policy save_note: public unscoped (notes);
page \"/\" () load notes = all_notes() render \"home.html\" layout \"base.html\";
page \"/notes/{id}\" (id id) load note = note(id => :id) render \"note.html\" layout \"base.html\";
page \"/each\" () load notes = all_notes() render \"each.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body>{{> content}}</body></html>";
const HOME: &str = "<h1>Notes</h1>\
<form ui=\"form\" lingot-action=\"add_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{request.input.title}}\"></label><small ui=\"error\">2 to 40.</small>\
<label ui=\"label\">Words <input ui=\"input\" name=\"words\"></label>\
<label ui=\"label\">Price <input ui=\"input\" name=\"price\"></label>\
<label ui=\"label\">Code <input ui=\"input\" name=\"code\"></label>\
<button ui=\"button\">Add</button></form>\
<ul lingot-live>{{#each notes.rows as n}}<li>{{n.title}}</li>{{/each}}</ul>\
{{#if request.result.id}}<div ui=\"toast success\"><p>Added.</p></div>{{/if}}";
const NOTE: &str = "<h1>Note</h1>\
<form ui=\"form autosave\" lingot-action=\"save_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\" data-form-kept=\"Yours:\" data-form-saving=\"Saving\" data-form-saved=\"Saved\" data-form-conflict=\"Changed elsewhere.\">\
<input type=\"hidden\" name=\"id\" value=\"{{note.id}}\"><input type=\"hidden\" name=\"version\" value=\"{{note.version}}\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{note.title}}\"></label><small ui=\"error\">2 to 40.</small>\
<button ui=\"button\">Save</button></form>";
const EACH: &str = "<h1>Each</h1>{{#each notes.rows as n}}\
<form ui=\"form\" lingot-action=\"rename_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\">\
<input type=\"hidden\" name=\"id\" value=\"{{n.id}}\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{n.title}}\"></label><small ui=\"error\">2 to 40.</small>\
<button ui=\"button\">Rename</button></form>{{/each}}\
<form ui=\"form\" lingot-action=\"private_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label><button ui=\"button\">Add</button></form>";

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
    for (file, html) in [
        ("base.html", BASE),
        ("home.html", HOME),
        ("note.html", note),
        ("each.html", EACH),
    ] {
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

    // Échec : 400, où revenir, le code, sans redirection ; la réponse porte
    // le formulaire marqué et les zones, rien d'autre (rapport n° 54 : plus
    // de message flash ni de relecture).
    let host = format!("http://localhost:{}", s.port);
    let module_here = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    let f = b.go("POST", "/_action/add_note", &module_here, &post("x")).await;
    assert_eq!(f.status, 400, "{}", f.head);
    assert_eq!(f.header("x-lingot-location"), Some("/"));
    assert_eq!(f.header("x-lingot-error"), Some("title_length"));
    assert_eq!(f.header("location"), None);
    assert_eq!(f.header("cache-control"), Some("no-store"));
    assert_eq!(f.header("x-lingot-fragment"), Some("1"));
    assert!(f.cookies().iter().all(|c| !c.starts_with("lingot_flash")), "{}", f.head);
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
    // Aucun message laissé pour la page suivante.
    let again = b.go("GET", "/", &[], "").await;
    assert!(!again.body.contains("aria-invalid"));
    // La relecture par l'en-tête reste possible : la page coupée, sans
    // message.
    let g = b.go("GET", "/", &[("x-lingot-form", "add_note 1")], "").await;
    assert_eq!(g.header("x-lingot-fragment"), Some("1"));
    assert!(!g.body.contains("aria-invalid") && g.body.starts_with("<template data-part=\"form\""));

    // Succès : 200, l'adresse, la notification et la zone à jour, le
    // formulaire vidé, dans la réponse même.
    let token = csrf(&again.body);
    let post = |title: &str| format!("_csrf={token}&_back=%2F&_form=1&title={title}&words=20");
    let f = b.go("POST", "/_action/add_note", &module_here, &post("Hello")).await;
    assert_eq!(
        (f.status, f.header("x-lingot-location"), f.header("x-lingot-error")),
        (200, Some("/"), None)
    );
    assert_eq!(f.header("x-lingot-fragment"), Some("1"));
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
    let f = b.go("POST", "/_action/save_note", &save, &body(0, "Second")).await;
    assert_eq!((f.status, f.header("x-lingot-location")), (200, Some("/notes/1")));
    // La version que cette sauvegarde a écrite, dans sa réponse.
    assert!(f.body.contains("name=\"version\" value=\"1\""), "{}", f.body);
    // La même version une seconde fois : 409, rien n'est écrit.
    let r = b.go("POST", "/_action/save_note", &save, &body(0, "Third")).await;
    assert_eq!((r.status, r.header("x-lingot-error")), (409, Some("stale")));
    let page = b.go("GET", "/notes/1", &[], "").await;
    assert!(page.body.contains("value=\"Second\""));
}

/// Rapport n° 54, M1 : la version qu'adopte un onglet est celle que sa
/// sauvegarde a écrite, jamais celle d'un autre onglet venu entre son envoi
/// et la lecture. L'onglet A enregistre, B enregistre ensuite ; A, qui
/// n'a que la version de sa propre réponse, reçoit 409 : rien n'est écrasé.
#[tokio::test]
async fn a_tab_adopts_only_the_version_its_own_save_wrote() {
    let s = start("race").await;
    let host = format!("http://localhost:{}", s.port);
    let mut a = Browser {
        port: s.port,
        jar: vec![],
    };
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let page = a.go("GET", "/", &[], "").await;
    let token = csrf(&page.body);
    let add = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    a.go(
        "POST",
        "/_action/add_note",
        &add,
        &format!("_csrf={token}&_back=%2F&_form=1&title=First"),
    )
    .await;
    let save = [("x-lingot-form", "save_note 1"), ("origin", host.as_str())];
    let body =
        |t: &str, v: &str, title: &str| format!("_csrf={t}&_back=%2Fnotes%2F1&_form=1&id=1&version={v}&title={title}");
    let ta = csrf(&a.go("GET", "/notes/1", &[], "").await.body);
    let r = a.go("POST", "/_action/save_note", &save, &body(&ta, "0", "A1")).await;
    assert_eq!(r.status, 200);
    let version = |html: &str| {
        let at = html.find("name=\"version\" value=\"").unwrap() + 22;
        html[at..at + html[at..].find('"').unwrap()].to_string()
    };
    let mine = version(&r.body);
    assert_eq!(mine, "1");
    // B ouvre la page (version 1) et enregistre (2), pendant que la
    // réponse de A est en route.
    let pb = b.go("GET", "/notes/1", &[], "").await;
    let r = b
        .go(
            "POST",
            "/_action/save_note",
            &save,
            &body(&csrf(&pb.body), &version(&pb.body), "B's text"),
        )
        .await;
    assert_eq!(r.status, 200);
    // A continue avec la version de sa réponse : conflit.
    let r = a
        .go("POST", "/_action/save_note", &save, &body(&ta, &mine, "A1 then A2"))
        .await;
    assert_eq!((r.status, r.header("x-lingot-error")), (409, Some("stale")));
    // Un refus qui n'est pas un conflit (400) ne fait rien adopter non plus :
    // le module garde la version d'origine. Ici, la réponse a les marques.
    let r = a.go("POST", "/_action/save_note", &save, &body(&ta, &mine, "x")).await;
    assert_eq!((r.status, r.header("x-lingot-error")), (400, Some("title_length")));
    assert!(r.body.contains("aria-invalid=\"true\""), "{}", r.body);
    let page = b.go("GET", "/notes/1", &[], "").await;
    assert!(page.body.contains("value=\"B&#39;s text\""), "{}", page.body);
}

/// Rapport n° 54, M3 : un formulaire par ligne. Une ligne ajoutée par un
/// autre décale les rangs ; la réponse porte le formulaire de la ligne
/// envoyée (reconnu à son champ caché), marqué, pas celui du rang.
#[tokio::test]
async fn the_answered_form_is_the_row_that_was_sent() {
    let s = start("rows").await;
    let host = format!("http://localhost:{}", s.port);
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let token = csrf(&b.go("GET", "/", &[], "").await.body);
    let add = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    for t in ["Alpha", "Beta"] {
        b.go(
            "POST",
            "/_action/add_note",
            &add,
            &format!("_csrf={token}&_back=%2F&_form=1&title={t}"),
        )
        .await;
    }
    // La note 2 est au rang 2 de `/each`. Le module l'envoie au rang 1,
    // comme si la note 1 était arrivée après qu'il a lu la page.
    let send = [("x-lingot-form", "rename_note 1"), ("origin", host.as_str())];
    let r = b
        .go(
            "POST",
            "/_action/rename_note",
            &send,
            &format!("_csrf={token}&_back=%2Feach&_form=1&id=2&title=x"),
        )
        .await;
    assert_eq!(r.status, 400, "{}", r.head);
    assert!(r.body.contains("name=\"id\" value=\"2\""), "{}", r.body);
    assert!(r.body.contains("aria-invalid=\"true\""), "{}", r.body);
    assert!(!r.body.contains("name=\"id\" value=\"1\""), "{}", r.body);
    // Réussi : le formulaire de la note 2, à jour.
    let r = b
        .go(
            "POST",
            "/_action/rename_note",
            &send,
            &format!("_csrf={token}&_back=%2Feach&_form=1&id=2&title=Gamma"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(
        r.body.contains("name=\"id\" value=\"2\"") && r.body.contains("value=\"Gamma\""),
        "{}",
        r.body
    );
}

/// Rapport n° 54, m8 et m11 : sans session, une action `authenticated`
/// répond 401 au module (la même adresse que le 303 ordinaire) ; un texte
/// envoyé avec `\r\n` est enregistré avec `\n`.
#[tokio::test]
async fn no_session_is_a_refusal_and_newlines_are_one_kind() {
    let s = start("anon").await;
    let host = format!("http://localhost:{}", s.port);
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let token = csrf(&b.go("GET", "/each", &[], "").await.body);
    let send = [("x-lingot-form", "private_note 1"), ("origin", host.as_str())];
    let r = b
        .go(
            "POST",
            "/_action/private_note",
            &send,
            &format!("_csrf={token}&_back=%2Feach&title=Hi"),
        )
        .await;
    assert_eq!(
        (r.status, r.header("x-lingot-location"), r.header("x-lingot-error")),
        (401, Some("/"), Some("unauthenticated"))
    );
    // L'envoi ordinaire : la connexion, comme avant.
    let r = b
        .go(
            "POST",
            "/_action/private_note",
            &[("origin", host.as_str())],
            &format!("_csrf={token}&_back=%2Feach&title=Hi"),
        )
        .await;
    assert_eq!((r.status, r.header("location")), (303, Some("/")));
    // Fins de ligne : 2 à 40 caractères, `\r\n` compté comme un.
    let add = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    let title = "a%0D%0A".repeat(20);
    let r = b
        .go(
            "POST",
            "/_action/add_note",
            &add,
            &format!("_csrf={token}&_back=%2F&_form=1&title={title}"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(r.body.contains(&"a\n".repeat(20)), "{}", r.body);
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

/// Rapport n° 55 : m8, un refus rend les champs cachés tels qu'envoyés (pas
/// la version qu'un autre a écrite depuis) ; m9, `X-Lingot-Location` ne
/// reprend qu'un `_back` qui mène à une page ; m7, un 401 porte son défi.
#[tokio::test]
async fn rapport_55_a_refusal_keeps_the_sent_version_and_back_leads_to_a_page() {
    let s = start("r55").await;
    let host = format!("http://localhost:{}", s.port);
    let mut a = Browser {
        port: s.port,
        jar: vec![],
    };
    let mut b = Browser {
        port: s.port,
        jar: vec![],
    };
    let token = csrf(&a.go("GET", "/", &[], "").await.body);
    let add = [("x-lingot-form", "add_note 1"), ("origin", host.as_str())];
    a.go(
        "POST",
        "/_action/add_note",
        &add,
        &format!("_csrf={token}&_back=%2F&_form=1&title=First"),
    )
    .await;
    let save = [("x-lingot-form", "save_note 1"), ("origin", host.as_str())];
    let body =
        |t: &str, v: &str, title: &str| format!("_csrf={t}&_back=%2Fnotes%2F1&_form=1&id=1&version={v}&title={title}");
    let ta = csrf(&a.go("GET", "/notes/1", &[], "").await.body);
    let tb = csrf(&b.go("GET", "/notes/1", &[], "").await.body);
    // B écrit la version 1 ; A, resté à la version 0, envoie un titre trop
    // court : 400, et la réponse garde la version 0 qu'il a envoyée.
    let r = b
        .go("POST", "/_action/save_note", &save, &body(&tb, "0", "B wrote"))
        .await;
    assert_eq!(r.status, 200);
    let r = a.go("POST", "/_action/save_note", &save, &body(&ta, "0", "x")).await;
    assert_eq!((r.status, r.header("x-lingot-error")), (400, Some("title_length")));
    assert!(r.body.contains("name=\"version\" value=\"0\""), "{}", r.body);
    assert!(!r.body.contains("name=\"version\" value=\"1\""), "{}", r.body);
    // Un succès, lui, rend la version écrite.
    let r = b
        .go("POST", "/_action/save_note", &save, &body(&tb, "1", "B again"))
        .await;
    assert!(r.body.contains("name=\"version\" value=\"2\""), "{}", r.body);

    // m9 : un `_back` qui n'est pas une page.
    for back in ["%2F_lingot%2Flive%3Fpage%3D%2F", "%2F_action%2Fadd_note", "%2Fnowhere"] {
        let r = a
            .go(
                "POST",
                "/_action/add_note",
                &add,
                &format!("_csrf={ta}&_back={back}&_form=1&title=Fine"),
            )
            .await;
        assert_eq!(r.status, 200, "{back}");
        assert_eq!(r.header("x-lingot-location"), Some("/"), "{back}");
    }
    let r = a
        .go(
            "POST",
            "/_action/add_note",
            &add,
            &format!("_csrf={ta}&_back=%2Fnotes%2F1%3Fx%3D1&_form=1&title=Fine"),
        )
        .await;
    assert_eq!(r.header("x-lingot-location"), Some("/notes/1?x=1"));

    // m7 : le 401 du module porte `WWW-Authenticate`.
    let send = [("x-lingot-form", "private_note 1"), ("origin", host.as_str())];
    let r = a
        .go(
            "POST",
            "/_action/private_note",
            &send,
            &format!("_csrf={ta}&_back=%2Feach&_form=1&title=Hidden"),
        )
        .await;
    assert_eq!(r.status, 401);
    assert_eq!(r.header("www-authenticate"), Some("Lingot-Session"));
}
