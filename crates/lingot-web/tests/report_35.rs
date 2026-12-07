//! Rapport n° 35 du testeur (7 décembre 2026), de bout en bout avec de vrais
//! comptes (inscription par formulaire, session, jeton d'API).
//!
//! H1 : une suite d'effet ou une action planifiée (`operator`, lancée par le
//! code) ne blanchit plus une valeur choisie par l'utilisateur dans une
//! table d'autorité. Les deux formes du testeur ne compilent pas ; servies,
//! les formes correctes laissent le propriétaire ajouter un membre par la
//! suite d'un effet ou par une action planifiée, et Mallory n'entre nulle
//! part.
//!
//! M3 : la correction proposée pour l'inscription publique qui écrit
//! librement la table de membres, appliquée telle quelle, compile, et
//! l'invitation par le propriétaire marche toujours.

use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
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
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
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

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"r35\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table teams (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table seats (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (team_id, user_id)
);
table docs (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  title text not null
);
table requests (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  done bool not null default false
);

action new_team(name text) as
begin
  let t = insert into teams (name) values (:name) returning id;
  insert into seats (team_id, user_id) values (:t, session.user_id);
  insert into docs (team_id, title) values (:t, 'doc de ' || :name);
  return :t as id;
end;
policy new_team: authenticated;
expose action new_team as post \"/api/teams\";

action invite(team_id id, who id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :who) on conflict do nothing;
end;
policy invite: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);
expose action invite as post \"/api/invite\";

action edit(team_id id, title text) as
begin
  update docs set title = :title where team_id = :team_id;
end;
policy edit: exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id);
expose action edit as post \"/api/edit\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view seats_all() as select s.team_id, s.user_id from seats s order by s.id limit 100;
policy seats_all: operator;
expose view seats_all as get \"/_test/seats\";
view docs_all() as select d.team_id, d.title from docs d order by d.id limit 100;
policy docs_all: operator;
expose view docs_all as get \"/_test/docs\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// Forme 1 : `perform`, puis la suite `then` inscrit un membre. `POLICY` :
/// la règle de l'action qui lance l'effet.
fn suite(partner: u16, policy: &str) -> String {
    format!(
        "effect notify(team_id id, uid id) as
  post \"http://127.0.0.1:{partner}/join\"
  json (team_id => :team_id, uid => :uid)
  retry 1
  then joined(team_id => :team_id, uid => :uid);
action add_via_partner(team_id id, who id) as
begin
  perform notify(team_id => :team_id, uid => :who);
end;
policy add_via_partner: {policy};
expose action add_via_partner as post \"/api/add_via_partner\";
action joined(team_id id, uid id) as
begin
  insert into seats (team_id, user_id) values (:team_id, :uid) on conflict do nothing;
end;
policy joined: operator;"
    )
}

/// Forme 2 : une action planifiée recopie une demande.
fn scheduled(policy: &str) -> String {
    format!(
        "action propose(team_id id, who id) as
begin
  insert into requests (team_id, user_id) values (:team_id, :who);
end;
policy propose: {policy};
expose action propose as post \"/api/propose\";
action accept_all() as
begin
  insert into seats (team_id, user_id) select r.team_id, r.user_id from requests r where r.done = false on conflict do nothing;
  update requests set done = true where done = false;
end;
policy accept_all: operator;
schedule accept_all every interval '1 seconds';"
    )
}

const OWNED: &str = "exists (select 1 from seats m where m.team_id = :team_id and m.user_id = session.user_id)";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
];

fn source_set(src: &str) -> lingot_check::SourceSet {
    lingot_check::SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src.to_string())],
        templates: TEMPLATES.iter().map(|(n, h)| (n.to_string(), h.to_string())).collect(),
        ..Default::default()
    }
}

/// Un partenaire HTTP local qui répond 200 à tout.
struct Partner {
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Partner {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn partner() -> Partner {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let service = service_fn(|_req: Request<Incoming>| async {
                    Ok::<_, std::convert::Infallible>(Response::new(Full::new(Bytes::from("{}"))))
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    Partner { port, task }
}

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

async fn start(name: &str, src: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r35-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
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

/// Un vrai compte, inscrit par le formulaire : (en-tête `Authorization`
/// d'un jeton d'API, identifiant).
async fn account(port: u16, name: &str) -> (String, u64) {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=api").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    let bearer = format!("Bearer {}", shown.text_of("t").expect("a token"));
    let me = send(port, "GET", "/api/me", &[("authorization", &bearer)], "").await;
    (bearer, id_of(&me.body))
}

fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

async fn post(port: u16, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, "POST", path, &[JSON, ("authorization", bearer)], body).await
}

async fn seen(port: u16, path: &str) -> String {
    let r = send(port, "GET", path, &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

/// Attend qu'une ligne apparaisse (suite d'effet, planification).
async fn until(port: u16, path: &str, part: &str) -> String {
    for _ in 0..100 {
        let body = seen(port, path).await;
        if body.contains(part) {
            return body;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{part} never seen in {path}: {}", seen(port, path).await);
}

#[test]
fn the_two_forms_of_the_report_do_not_compile() {
    let base = lingot_check::check(&source_set(BASE));
    assert!(base.errors.is_empty(), "{:#?}", base.errors);
    for (src, parts) in [
        (
            suite(9, "authenticated"),
            [
                "action `joined` (app.lingot:",
                "runs as the `then` of effect `notify`, without the operator token",
            ],
        ),
        (
            scheduled("authenticated"),
            [
                "action `accept_all` (app.lingot:",
                "runs on its `schedule`, without the operator token",
            ],
        ),
    ] {
        let res = lingot_check::check(&source_set(&format!("{BASE}\n{src}")));
        assert!(res.program.is_none(), "{src}");
        let e = res
            .errors
            .iter()
            .find(|e| e.code == "E0305" && e.message.contains("action `edit`"))
            .unwrap_or_else(|| panic!("{:#?}", res.errors));
        for part in parts {
            assert!(e.message.contains(part), "{part}\n{e:?}");
        }
    }
}

#[tokio::test]
async fn the_owner_adds_a_member_through_an_effect_and_mallory_cannot() {
    let p = partner().await;
    let s = start("suite", &format!("{BASE}\n{}", suite(p.port, OWNED))).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (mallory, mallory_id) = account(port, "mallory").await;
    let (carol, carol_id) = account(port, "carol").await;
    let team = id_of(&post(port, &bob, "/api/teams", "{\"name\":\"B\"}").await.body);
    // Mallory demande, par l'effet, à entrer dans l'équipe de Bob : refusé à
    // l'action, rien n'est inscrit, la suite ne part pas.
    let r = post(
        port,
        &mallory,
        "/api/add_via_partner",
        &format!("{{\"team_id\":{team},\"who\":{mallory_id}}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Bob ajoute Carol par l'effet : la suite l'inscrit, elle écrit.
    let r = post(
        port,
        &bob,
        "/api/add_via_partner",
        &format!("{{\"team_id\":{team},\"who\":{carol_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    until(port, "/_test/seats", &format!("\"user_id\":{carol_id}")).await;
    let r = post(
        port,
        &carol,
        "/api/edit",
        &format!("{{\"team_id\":{team},\"title\":\"carol\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(
        port,
        &mallory,
        "/api/edit",
        &format!("{{\"team_id\":{team},\"title\":\"mallory\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let seats = seen(port, "/_test/seats").await;
    assert!(!seats.contains(&format!("\"user_id\":{mallory_id}}}")), "{seats}");
    let docs = seen(port, "/_test/docs").await;
    assert!(
        docs.contains("\"title\":\"carol\"") && !docs.contains("mallory"),
        "{docs}"
    );
}

#[tokio::test]
async fn the_owner_adds_a_member_through_a_scheduled_action_and_mallory_cannot() {
    let s = start("schedule", &format!("{BASE}\n{}", scheduled(OWNED))).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (mallory, mallory_id) = account(port, "mallory").await;
    let (carol, carol_id) = account(port, "carol").await;
    let team = id_of(&post(port, &bob, "/api/teams", "{\"name\":\"B\"}").await.body);
    let r = post(
        port,
        &mallory,
        "/api/propose",
        &format!("{{\"team_id\":{team},\"who\":{mallory_id}}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(
        port,
        &bob,
        "/api/propose",
        &format!("{{\"team_id\":{team},\"who\":{carol_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    until(port, "/_test/seats", &format!("\"user_id\":{carol_id}")).await;
    let r = post(
        port,
        &carol,
        "/api/edit",
        &format!("{{\"team_id\":{team},\"title\":\"carol\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let r = post(
        port,
        &mallory,
        "/api/edit",
        &format!("{{\"team_id\":{team},\"title\":\"mallory\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let seats = seen(port, "/_test/seats").await;
    assert!(!seats.contains(&format!("\"user_id\":{mallory_id}}}")), "{seats}");
}

/// M3 : l'inscription publique qui écrit librement `seats.team_id`.
const JOIN_SIGNUP: &str = "action join_signup(email text, password text, t id) as
begin
  let uid = auth_signup(:email, :password);
  insert into seats (team_id, user_id) values (:t, :uid);
end;
policy join_signup: public;";

#[tokio::test]
async fn the_proposed_fix_compiles_and_the_owner_still_invites() {
    let res = lingot_check::check(&source_set(&format!("{BASE}\n{JOIN_SIGNUP}")));
    assert!(res.program.is_none());
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains("action `edit`"))
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.message.contains("action `join_signup`"), "{e:?}");
    assert!(!e.fix.contains("in action `invite`"), "{e:?}");
    // La correction, telle quelle.
    let start_at = e.fix.find("`policy join_signup:").expect("an example") + 1;
    let rule = &e.fix[start_at..start_at + e.fix[start_at..].find('`').unwrap()];
    let fixed = JOIN_SIGNUP.replace("policy join_signup: public;", rule);
    let s = start("m3", &format!("{BASE}\n{fixed}")).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (carol, carol_id) = account(port, "carol").await;
    let team = id_of(&post(port, &bob, "/api/teams", "{\"name\":\"B\"}").await.body);
    // L'invitation par le propriétaire marche toujours.
    let r = post(
        port,
        &bob,
        "/api/invite",
        &format!("{{\"team_id\":{team},\"who\":{carol_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(
        port,
        &carol,
        "/api/edit",
        &format!("{{\"team_id\":{team},\"title\":\"carol\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
}
