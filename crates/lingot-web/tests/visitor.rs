//! Issue #5 : `session.visitor`, l'identifiant d'un navigateur avec ou sans
//! compte. Une application attache des lignes à un navigateur et les lui
//! réserve, sans compte fabriqué.
use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        let key = format!("{name}: ");
        self.head.lines().find_map(|l| l.strip_prefix(key.as_str()))
    }
    /// Le cookie de navigateur posé par la réponse.
    fn anon(&self) -> Option<String> {
        self.head
            .lines()
            .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
            .and_then(|v| v.split(';').next())
            .map(|v| format!("lingot_anon={v}"))
    }
    fn csrf(&self) -> String {
        let key = "name=\"_csrf\" value=\"";
        let at = self.body.find(key).expect("csrf field") + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    fn titles(&self) -> Vec<String> {
        self.body
            .split("<li>")
            .skip(1)
            .map(|s| s.split('<').next().unwrap().to_string())
            .collect()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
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

const TOML: &str =
    "name = \"visits\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/v.redb\"\n";

const SOURCE: &str = "
table proposals (
  id      id primary key,
  visitor text not null default session.visitor,
  title   text not null
);
view mine() as
  select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 50;
policy mine: public;
view counted() returns one as
  select count(*) as n from proposals p where p.visitor = session.visitor;
policy counted: public;
expose view mine as get \"/api/mine\";
expose action propose as post \"/api/propose\";
table kept (
  id    id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null
);
action enroll(email text, password text) as begin
  let uid = auth_signup(:email, :password);
  insert into kept (owner, title)
    select :uid, p.title from proposals p where p.visitor = session.visitor;
  delete from proposals where visitor = session.visitor;
end;
policy enroll: public;
view kept_mine() as select k.id, k.title from kept k where k.owner = session.user_id order by k.id limit 50;
policy kept_mine: authenticated;
page \"/kept\" () load mine = kept_mine() render \"home.html\";
action propose(title text) as begin
  insert into proposals (title) values (:title);
end;
policy propose: public;
action withdraw(id id) as begin
  delete from proposals where id = :id;
end;
policy withdraw: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () load mine = mine() render \"home.html\";
page \"/count\" () load counted = counted() render \"count.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Mine</title></head><body><ul>{{#each mine.rows as p}}<li>{{p.title}}</li><form lingot-action=\"withdraw\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><button>Withdraw</button></form>{{/each}}</ul><form lingot-action=\"propose\"><input name=\"title\"><button>Propose</button></form></body></html>";
const COUNT: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Count</title></head><body><p>{{counted.n}}</p></body></html>";
const SIGNUP: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Up</title></head><body><form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\" type=\"password\"><button>Sign up</button></form><form lingot-action=\"enroll\"><input name=\"email\"><input name=\"password\" type=\"password\"><button>Join</button></form><form lingot-action=\"auth_logout\"><button>Sign out</button></form></body></html>";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1></body></html>";

async fn start(name: &str) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-visitor-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (f, html) in [
        ("home.html", HOME),
        ("count.html", COUNT),
        ("login.html", LOGIN),
        ("signup.html", SIGNUP),
    ] {
        std::fs::write(dir.join("templates").join(f), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    assert!(program.uses_visitor);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    (port, dir)
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

async fn post(port: u16, cookie: &str, token: &str, action: &str, fields: &str) -> Resp {
    let body = format!("_csrf={token}&_back=%2F&{fields}");
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_browser_without_an_account_keeps_its_own_rows() {
    let (port, dir) = start("own").await;
    // Première visite : le cookie du navigateur est posé par la page même.
    let first = send(port, "GET", "/", &[], "").await;
    assert_eq!(first.status, 200, "{}", first.head);
    let ana = first.anon().expect("browser cookie");
    // Le cookie du navigateur n'est lisible par aucun script.
    let set = first.header("set-cookie").unwrap_or("");
    assert!(
        set.starts_with("lingot_anon=") && set.contains("HttpOnly"),
        "{}",
        first.head
    );
    let token = first.csrf();
    let r = post(port, &ana, &token, "propose", "title=Ana+one").await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    // Issue #11 : un champ en trop est ignoré, sans effet (`visitor` est
    // la colonne du navigateur, jamais un paramètre).
    let r = post(
        port,
        &ana,
        &token,
        "propose",
        "title=Ana+two&visitor=forged&author_id=7",
    )
    .await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    let page = send(port, "GET", "/", &[("cookie", &ana)], "").await;
    assert_eq!(page.titles(), ["Ana one", "Ana two"]);
    assert!(page.anon().is_none(), "the cookie is set once: {}", page.head);

    // Un autre navigateur : rien de ceux d'Ana.
    let other = send(port, "GET", "/", &[], "").await;
    let bob = other.anon().expect("browser cookie");
    assert_ne!(bob, ana);
    assert!(other.titles().is_empty(), "{:?}", other.titles());
    // Bob ne retire pas une proposition d'Ana : la règle refuse (403), sans
    // renvoi à la connexion.
    let r = post(port, &bob, &other.csrf(), "withdraw", "id=1").await;
    assert_eq!(r.status, 403, "{}\n{}", r.head, r.body);
    assert_eq!(send(port, "GET", "/", &[("cookie", &ana)], "").await.titles().len(), 2);
    // Ana retire la sienne.
    let r = post(port, &ana, &token, "withdraw", "id=1").await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    assert_eq!(
        send(port, "GET", "/", &[("cookie", &ana)], "").await.titles(),
        ["Ana two"]
    );

    // Une vue `returns one` lit le même navigateur.
    let counted = send(port, "GET", "/count", &[("cookie", &ana)], "").await;
    assert!(counted.body.contains("<p>1</p>"), "{}", counted.body);
    let counted = send(port, "GET", "/count", &[("cookie", &bob)], "").await;
    assert!(counted.body.contains("<p>0</p>"), "{}", counted.body);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rapport n° 82 : M3 (cookie choisi par le client), M1 (l'API ne lit pas
/// le navigateur), m1 et m2 (déconnexion, connexion).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_server_names_a_browser_and_the_api_reads_none() {
    let (port, dir) = start("forged").await;
    let first = send(port, "GET", "/", &[], "").await;
    let ana = first.anon().expect("browser cookie");
    let token = first.csrf();
    post(port, &ana, &token, "propose", "title=Ana+one").await;

    // M3 : un cookie bien formé que le serveur n'a pas émis ne vaut rien ;
    // la page en pose un neuf.
    let forged = format!("lingot_anon={}", "A".repeat(44));
    let r = send(port, "GET", "/", &[("cookie", &forged)], "").await;
    assert!(r.titles().is_empty(), "{:?}", r.titles());
    let fresh = r.anon().expect("a new cookie replaces the forged one");
    assert_ne!(fresh, forged);
    // Le cookie d'Ana, un caractère changé : refusé aussi.
    let mut bent = ana.clone().into_bytes();
    let last = bent.len() - 1;
    bent[last] = if bent[last] == b'A' { b'B' } else { b'A' };
    let bent = String::from_utf8(bent).unwrap();
    let r = send(port, "GET", "/", &[("cookie", &bent)], "").await;
    assert!(r.titles().is_empty() && r.anon().is_some(), "{}", r.head);

    // M1 : l'API ignore le cookie, `session.visitor` y est nul.
    let api = send(port, "GET", "/api/mine", &[("cookie", &ana)], "").await;
    assert_eq!(api.status, 200, "{}", api.body);
    assert!(api.body.contains("\"rows\":[]"), "{}", api.body);
    // Issue #35 : une écriture sans navigateur le dit.
    let w = send(
        port,
        "POST",
        "/api/propose",
        &[("content-type", "application/json"), ("cookie", &ana)],
        "{\"title\":\"x\"}",
    )
    .await;
    assert_eq!(w.status, 400, "{}", w.body);
    assert!(w.body.contains("\"no_browser\""), "{}", w.body);

    // Rapport n° 83, M2 : un proxy en authentification Basic envoie
    // `Authorization` à chaque page ; le navigateur reste lu.
    let basic = send(
        port,
        "GET",
        "/",
        &[("cookie", &ana), ("authorization", "Basic dXNlcjpwYXNz")],
        "",
    )
    .await;
    assert_eq!(basic.titles(), ["Ana one"]);

    // Rapport n° 83, M1 : la connexion change de navigateur (fixation).
    let body = format!("_csrf={token}&_back=%2F&_then=%2F&email=ana%40example.org&password=motdepasse");
    let r = send(port, "POST", "/_action/auth_signup", &[FORM, ("cookie", &ana)], &body).await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    let renewed = r.anon().expect("a new browser at sign-in");
    assert_ne!(renewed, ana);
    let session = r
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_session="))
        .and_then(|v| v.split(';').next())
        .expect("session")
        .to_string();
    let both = format!("{renewed}; lingot_session={session}");
    let page = send(port, "GET", "/", &[("cookie", &both)], "").await;
    // Les lignes de l'ancien navigateur ne suivent que par une action de
    // connexion qui les rattache (recette `visiteur`).
    assert!(page.titles().is_empty(), "{:?}", page.titles());
    // m1 : la déconnexion change de navigateur.
    let r = send(
        port,
        "POST",
        "/_action/auth_logout",
        &[FORM, ("cookie", &both)],
        &format!("_csrf={}&_back=%2F", page.csrf()),
    )
    .await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    let after = r.anon().expect("a new browser after sign-out");
    assert_ne!(after, renewed);
    assert!(
        send(port, "GET", "/", &[("cookie", &after)], "")
            .await
            .titles()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rapport n° 83, M1 : la connexion change de navigateur ; l'action qui
/// connecte lit encore l'ancien et rattache ses lignes au compte.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_sign_in_action_adopts_the_rows_of_the_browser() {
    let (port, dir) = start("adopt").await;
    let first = send(port, "GET", "/", &[], "").await;
    let ana = first.anon().unwrap();
    let token = first.csrf();
    post(port, &ana, &token, "propose", "title=Cart+one").await;
    post(port, &ana, &token, "propose", "title=Cart+two").await;
    let body = format!("_csrf={token}&_back=%2F&_then=%2Fkept&email=bea%40example.org&password=motdepasse");
    let r = send(port, "POST", "/_action/enroll", &[FORM, ("cookie", &ana)], &body).await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    let renewed = r.anon().expect("new browser");
    assert_ne!(renewed, ana);
    let session = r
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_session="))
        .and_then(|v| v.split(';').next())
        .unwrap()
        .to_string();
    let kept = send(
        port,
        "GET",
        "/kept",
        &[("cookie", &format!("{renewed}; lingot_session={session}"))],
        "",
    )
    .await;
    assert_eq!(kept.titles(), ["Cart one", "Cart two"]);
    // L'ancien cookie, posé d'avance par un tiers, n'a plus rien.
    assert!(
        send(port, "GET", "/", &[("cookie", &ana)], "")
            .await
            .titles()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
