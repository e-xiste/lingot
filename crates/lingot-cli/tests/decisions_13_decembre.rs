//! Les deux décisions du 13 décembre 2026, de bout en bout sur le vrai
//! binaire :
//! - A : la limite d'une colonne `text` se relève par `max_bytes` (module,
//!   formulaire, API JSON, export, import, limite baissée puis relevée) ;
//! - B : une invitation par jeton, sans `unscoped` (jeton faux, rejoué,
//!   vide, échu).

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn bin() -> String {
    std::env::var("LINGOT_BIN_UNDER_TEST").unwrap_or_else(|_| env!("CARGO_BIN_EXE_lingot").to_string())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct App {
    dir: PathBuf,
    port: u16,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("server.log")).unwrap_or_default()
    }

    fn source(&self, source: &str) {
        std::fs::write(self.dir.join("app/app.lingot"), source).unwrap();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Les formulaires de l'application des textes (A).
const FORMS: &str = "<form lingot-action=\"paste\"><textarea name=\"body\"></textarea><button>ok</button></form>
<form lingot-action=\"brief\"><textarea name=\"body\"></textarea><button>ok</button></form>";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "{{#if request.result.token}}<code id=\"tok\">{{request.result.token}}</code>{{/if}}
<form lingot-action=\"auth_create_token\"><input name=\"label\" value=\"api\"><button>ok</button></form>",
    ),
    ("note.html", "<pre>{{n.body}}</pre>"),
];

fn write_app(name: &str, source: &str, extra: &str) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-cli-d13-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::create_dir_all(dir.join("app/ext")).unwrap();
    let port = free_port();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!(
            "name = \"d13\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/d13.redb\"\n{extra}"
        ),
    )
    .unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("app/templates").join(file), html).unwrap();
    }
    std::fs::copy(
        root().join("crates/lingot-ext/fixtures/r63.wasm"),
        dir.join("app/ext/r63.wasm"),
    )
    .unwrap();
    let app = App { dir, port };
    app.source(source);
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    app
}

fn lingot(app: &App, args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(&app.dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Resp {
    fn cookies(&self) -> String {
        self.head
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(": ")?;
                k.eq_ignore_ascii_case("set-cookie")
                    .then(|| v.split(';').next().unwrap_or("").to_string())
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn hidden(&self, name: &str) -> String {
        let text = self.text();
        let key = format!("name=\"{name}\" value=\"");
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}: {text}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
}

fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Option<Resp> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(60))).ok()?;
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    // Un corps refusé ferme la connexion avant la fin de l'envoi : la
    // réponse se lit quand même.
    let _ = s.write_all(&bytes);
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    Some(Resp {
        status: head.split(' ').nth(1)?.parse().ok()?,
        head,
        body: raw[at + 4..].to_vec(),
    })
}

const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");
const JSON: (&str, &str) = ("Content-Type", "application/json");

struct Server(Child, bool);

impl Server {
    fn start(app: &App, mode: &str) -> Server {
        let log = std::fs::File::create(app.dir.join("server.log")).unwrap();
        let child = Command::new(bin())
            .args([mode, "app"])
            .current_dir(&app.dir)
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap();
        let began = Instant::now();
        while request(app.port, "GET", "/_lingot/health", &[], b"").is_none() {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "`lingot {mode}` did not start: {}",
                app.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Server(child, false)
    }

    /// SIGTERM par le PID, et la fin du processus attendue.
    fn stop(mut self) {
        self.term();
    }

    fn term(&mut self) {
        if std::mem::replace(&mut self.1, true) {
            return;
        }
        let _ = Command::new("kill").args(["-TERM", &self.0.id().to_string()]).status();
        let _ = self.0.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.term();
    }
}

const ANA: &str = "ana@example.org";

/// `lingot try app <action> k=v ... [--as <compte>]` : la sortie, d'une ligne.
fn attempt(app: &App, who: Option<&str>, action: &str, args: &[&str]) -> String {
    let mut all = vec!["try", "app", action];
    all.extend_from_slice(args);
    if let Some(w) = who {
        all.extend_from_slice(&["--as", w]);
    }
    text(&lingot(app, &all)).trim().to_string()
}

fn code_of(out: &str) -> String {
    let key = "\"code\":\"";
    match out.find(key) {
        Some(at) => out[at + key.len()..].split('"').next().unwrap().to_string(),
        None if out.contains("\"ok\":true") => "ok".to_string(),
        None => format!("? {out}"),
    }
}

/// La valeur `"name":<nombre ou texte>` d'une sortie de `lingot try`.
fn field(out: &str, name: &str) -> String {
    let key = format!("\"{name}\":");
    let at = out.find(&key).unwrap_or_else(|| panic!("no {name}: {out}")) + key.len();
    out[at..]
        .trim_start_matches('"')
        .split(['"', ',', '}'])
        .next()
        .unwrap()
        .to_string()
}

fn enroll(app: &App, email: &str) {
    let out = attempt(
        app,
        None,
        "enroll",
        &[&format!("email={email}"), "password=longpassword1"],
    );
    assert_eq!(code_of(&out), "ok", "{out}");
}

/// Ouvre la session d'Ana par le formulaire : (cookie, jeton CSRF).
fn login(app: &App) -> (String, String) {
    let shown = request(app.port, "GET", "/login", &[], b"").unwrap();
    let anon = shown.cookies();
    let body = format!(
        "_csrf={}&_back=%2Flogin&email=ana%40example.org&password=longpassword1",
        shown.hidden("_csrf")
    );
    let done = request(
        app.port,
        "POST",
        "/_action/auth_login",
        &[FORM, ("Cookie", &anon)],
        body.as_bytes(),
    )
    .unwrap();
    assert_eq!(done.status, 303, "{}", done.head);
    let session = done.cookies();
    let home = request(app.port, "GET", "/", &[("Cookie", &session)], b"").unwrap();
    (session, home.hidden("_csrf"))
}

/// Un jeton d'API d'Ana, créé par le formulaire.
fn api_token(app: &App, session: &str, csrf: &str) -> String {
    let done = request(
        app.port,
        "POST",
        "/_action/auth_create_token",
        &[FORM, ("Cookie", session)],
        format!("_csrf={csrf}&_back=%2F&label=api").as_bytes(),
    )
    .unwrap();
    assert_eq!(done.status, 303, "{}", done.head);
    let both = format!("{session}; {}", done.cookies());
    let home = request(app.port, "GET", "/", &[("Cookie", &both)], b"").unwrap().text();
    let at = home.find("id=\"tok\">").unwrap_or_else(|| panic!("{home}")) + 9;
    home[at..].split('<').next().unwrap().to_string()
}

// --- A : `max_bytes` --------------------------------------------------------

fn texts(limit: &str) -> String {
    format!(
        "
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null default '',
  body text not null{limit}
);
table briefs (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null
);
extern function words(n int) returns text from \"r63.wasm\";
action enroll(email text, password text) as
begin
  let uid = auth_signup(:email, :password);
end;
policy enroll: public;
action jot(n int) as
begin
  let t = words(:n);
  check :t is not null else 'nothing';
  insert into notes (body) values (:t);
end;
policy jot: authenticated;
action rewrite(id id, n int) as
begin
  let t = words(:n);
  check :t is not null else 'nothing';
  update notes set body = :t where id = :id and owner = session.user_id;
end;
policy rewrite: authenticated;
action retitle(id id, title text) as
begin
  let n = update notes set title = :title where id = :id and owner = session.user_id;
  return :n as n;
end;
policy retitle: authenticated;
action paste(body text) as
begin
  insert into notes (body) values (:body);
end;
policy paste: authenticated;
action brief(body text) as
begin
  insert into briefs (body) values (:body);
end;
policy brief: authenticated;
action largest() as
begin
  let c = select max(length(n.body)) from notes n where n.owner = session.user_id;
  let k = select count(*) from notes n where n.owner = session.user_id;
  return :c as c, :k as k;
end;
policy largest: authenticated;
view one(id id) returns one as
  select n.id, n.title, n.body from notes n where n.id = :id and n.owner = session.user_id;
policy one: authenticated;
expose view one as get \"/api/notes/{{id}}\";
expose action paste as post \"/api/notes\";
expose action brief as post \"/api/briefs\";
page \"/login\" () render \"login.html\";
page \"/\" () render \"home.html\";
page \"/n/{{id}}\" (id id) load n = one(id => :id) render \"note.html\";
"
    )
}

const EXT: &str = "[extensions]\ntext_bytes = 8388608\nmemory_bytes = 67108864\n";

#[test]
fn a_raised_text_column_from_end_to_end() {
    let app = write_app("texts", &texts(" max_bytes 4194304"), EXT);
    let home = app.dir.join("app/templates/home.html");
    std::fs::write(&home, format!("{}{FORMS}", TEMPLATES[1].1)).unwrap();

    // `lingot access` liste la colonne relevée, texte et JSON.
    let access = text(&lingot(&app, &["access", "app"]));
    assert!(
        access.contains("column limits (schema,")
            && access.contains("  notes.body max_bytes = 4194304 (default 1048576)"),
        "{access}"
    );
    let json = text(&lingot(&app, &["access", "app", "--json"]));
    assert!(
        json.contains("{\"name\":\"notes.body max_bytes\",\"kind\":\"setting\",\"value\":4194304,\"default\":1048576}"),
        "{json}"
    );

    let dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    let ana = Some(ANA);

    // Par un module : 3 Mo passent, 5 Mo non, et le refus nomme la limite,
    // la déclaration qui la relève, son plafond et la voie `file`.
    assert_eq!(code_of(&attempt(&app, ana, "jot", &["n=3000000"])), "ok");
    let before = app.log().len();
    let out = attempt(&app, ana, "jot", &["n=5000000"]);
    assert_eq!(code_of(&out), "too_costly", "{out}");
    let log = app.log()[before..].to_string();
    for part in [
        "5000000 bytes",
        "`notes.body`",
        "4194304",
        "max_bytes",
        "16777216",
        "`file`",
    ] {
        assert!(log.contains(part), "`{part}` is missing: {log}");
    }

    // Par un formulaire : 2 Mio d'un texte que le codage double.
    let (session, csrf) = login(&app);
    let cookie = ("Cookie", session.as_str());
    let two = "é".repeat(1 << 20);
    let encoded = "%C3%A9".repeat(1 << 20);
    let form = format!("_csrf={csrf}&_back=%2F&body={encoded}");
    assert!(form.len() > 6 << 20);
    let done = request(app.port, "POST", "/_action/paste", &[FORM, cookie], form.as_bytes()).unwrap();
    assert_eq!(done.status, 303, "{}{}", done.head, done.text());
    let page = request(app.port, "GET", "/n/2", &[cookie], b"").unwrap();
    assert_eq!(page.status, 200);
    assert!(page.text().contains(&two[..2000]) && page.body.len() > 2 << 20);

    // La même taille vers une colonne qui n'est pas relevée : le corps est
    // refusé avant d'être lu, et la réponse dit quoi déclarer.
    let small = format!("_csrf={csrf}&_back=%2F&body={encoded}");
    let no = request(app.port, "POST", "/_action/brief", &[FORM, cookie], small.as_bytes()).unwrap();
    assert_eq!(no.status, 413, "{}", no.head);
    let why = format!("{}{}", no.head, no.text());
    assert!(why.contains("65536 bytes") && why.contains("max_bytes"), "{why}");

    // Par l'API JSON, puis relu par elle.
    let token = api_token(&app, &session, &csrf);
    let bearer = format!("Bearer {token}");
    let auth = ("Authorization", bearer.as_str());
    let three = "a".repeat(3 << 20);
    let made = request(
        app.port,
        "POST",
        "/api/notes",
        &[JSON, auth],
        format!("{{\"body\":\"{three}\"}}").as_bytes(),
    )
    .unwrap();
    assert!(made.status == 200 || made.status == 201, "{}{}", made.head, made.text());
    let read = request(app.port, "GET", "/api/notes/3", &[auth], b"").unwrap();
    assert_eq!(read.status, 200);
    assert!(read.body.len() > 3 << 20);
    // Au-delà de la colonne : refusé, la limite nommée.
    let five = "a".repeat(5 << 20);
    let no = request(
        app.port,
        "POST",
        "/api/notes",
        &[JSON, auth],
        format!("{{\"body\":\"{five}\"}}").as_bytes(),
    )
    .unwrap();
    assert!(no.status >= 400 && no.status < 500, "{}", no.head);
    // Vers la colonne ordinaire : 413, la déclaration nommée.
    let no = request(
        app.port,
        "POST",
        "/api/briefs",
        &[JSON, auth],
        format!("{{\"body\":\"{three}\"}}").as_bytes(),
    )
    .unwrap();
    assert_eq!(no.status, 413, "{}", no.head);
    // Le corps d'une erreur d'API ne porte que son code : la borne et la
    // déclaration sont dans l'en-tête `x-lingot-error`.
    assert!(no.text().contains("body_too_large"), "{}", no.text());
    assert!(
        no.head.contains("65536 bytes") && no.head.contains("max_bytes"),
        "{}",
        no.head
    );

    let out = attempt(&app, ana, "largest", &[]);
    assert_eq!(
        (field(&out, "c"), field(&out, "k")),
        ("3145728".into(), "3".into()),
        "{out}"
    );
    dev.stop();

    // L'export garde les valeurs entières.
    let o = lingot(&app, &["export", "app", "out"]);
    assert!(o.status.success(), "{}", text(&o));

    // --- La limite baissée sous des valeurs présentes (2 Mio) -------------
    app.source(&texts(" max_bytes 2097152"));
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    // Aucune migration : la limite est une règle d'écriture.
    let plan = text(&lingot(&app, &["migrate", "app", "--dry-run"]));
    assert!(!plan.contains("notes"), "{plan}");
    let dev = Server::start(&app, "dev");
    // Les valeurs plus longues restent là, lues entières.
    let (session, _) = login(&app);
    let cookie = ("Cookie", session.as_str());
    let page = request(app.port, "GET", "/n/1", &[cookie], b"").unwrap();
    assert_eq!(page.status, 200);
    assert!(page.body.len() > 3_000_000);
    // Une autre colonne de la ligne s'écrit : la valeur inchangée n'est
    // pas rejugée.
    let out = attempt(&app, ana, "retitle", &["id=1", "title=kept"]);
    assert_eq!((code_of(&out), field(&out, "n")), ("ok".into(), "1".into()), "{out}");
    // Une valeur nouvelle tient dans la limite du jour.
    assert_eq!(code_of(&attempt(&app, ana, "rewrite", &["id=2", "n=2000000"])), "ok");
    let before = app.log().len();
    let out = attempt(&app, ana, "rewrite", &["id=1", "n=2500000"]);
    assert_eq!(code_of(&out), "too_costly", "{out}");
    assert!(app.log()[before..].contains("2097152"), "{}", app.log());
    let out = attempt(&app, ana, "largest", &[]);
    assert_eq!(field(&out, "c"), "3145728", "{out}");
    dev.stop();

    // L'import d'un export qui porte une valeur au-dessus de la limite du
    // jour est refusé en entier, la limite et la déclaration nommées.
    let fresh = write_app("texts-in", &texts(" max_bytes 2097152"), EXT);
    let dir = app.dir.join("out");
    let o = lingot(&fresh, &["import", "app", "--dir", dir.to_str().unwrap()]);
    let out = text(&o);
    assert!(!o.status.success(), "{out}");
    assert!(
        out.contains("notes.csv") && out.contains("`body`") && out.contains("2097152") && out.contains("max_bytes"),
        "{out}"
    );
    // Sous la limite d'origine, il passe.
    fresh.source(&texts(" max_bytes 4194304"));
    let o = lingot(&fresh, &["import", "app", "--dir", dir.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o));

    // --- La limite retirée (1 Mio), puis relevée ---------------------------
    app.source(&texts(""));
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    let access = text(&lingot(&app, &["access", "app"]));
    assert!(!access.contains("column limits"), "{access}");
    let dev = Server::start(&app, "dev");
    let out = attempt(&app, ana, "retitle", &["id=1", "title=still"]);
    assert_eq!(code_of(&out), "ok", "{out}");
    assert_eq!(code_of(&attempt(&app, ana, "jot", &["n=1500000"])), "too_costly");
    dev.stop();
    app.source(&texts(" max_bytes 4194304"));
    let dev = Server::start(&app, "dev");
    assert_eq!(code_of(&attempt(&app, ana, "jot", &["n=4000000"])), "ok");
    dev.stop();
}

// --- B : jeton = capacité ---------------------------------------------------

const INVITES: &str = "
table cases (
  id id primary key,
  staff_id id not null default session.user_id references auth_user(id) on delete cascade,
  client_id id references auth_user(id) on delete set null,
  title text not null,
  invite text,
  invite_until timestamp,
  unique (invite)
);
action enroll(email text, password text) as
begin
  let uid = auth_signup(:email, :password);
end;
policy enroll: public;
action open_case(title text) as
begin
  let id = insert into cases (title) values (:title) returning id;
  return :id as id;
end;
policy open_case: authenticated;
action invite(case_id id) as
begin
  let token = random_token();
  let n = update cases set invite = :token, invite_until = now() + interval '7 days'
    where id = :case_id and client_id is null;
  check :n = 1 else 'already_joined' status 409;
  return :token as token;
end;
policy invite: exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action invite_briefly(case_id id) as
begin
  let token = random_token();
  update cases set invite = :token, invite_until = now() + interval '1 second' where id = :case_id;
  return :token as token;
end;
policy invite_briefly: exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action join_case(token text, email text, password text) as
begin
  let uid = auth_signup(:email, :password);
  let n = update cases set client_id = :uid, invite = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_token' status 404;
end;
policy join_case: public;
action mine() as
begin
  let c = select count(*) from cases c where c.client_id = session.user_id;
  return :c as c;
end;
policy mine: authenticated;
action waiting() as
begin
  let c = select count(*) from cases c where c.staff_id = session.user_id and c.invite is not null;
  let k = select count(*) from cases c where c.staff_id = session.user_id and c.client_id is not null;
  return :c as c, :k as k;
end;
policy waiting: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () render \"home.html\";
";

#[test]
fn an_invitation_by_token_from_end_to_end() {
    let app = write_app("invites", INVITES, "");
    // Aucune dérogation ; `lingot access` nomme l'écriture couverte.
    assert!(!INVITES.contains("unscoped"));
    let access = text(&lingot(&app, &["access", "app"]));
    assert!(
        access.contains("token proven: cases.invite (random_token(), never read, single use, until cases.invite_until")
            && access.contains("without an account: join_case"),
        "{access}"
    );
    let json = text(&lingot(&app, &["access", "app", "--json"]));
    assert!(
        json.contains("\"kind\":\"token\",\"proven\":true,\"actions\":[\"join_case\"]"),
        "{json}"
    );

    let _dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    let ana = Some(ANA);
    for title in ["one", "two", "three"] {
        assert_eq!(
            code_of(&attempt(&app, ana, "open_case", &[&format!("title={title}")])),
            "ok"
        );
    }
    let join = |token: &str, email: &str| {
        attempt(
            &app,
            None,
            "join_case",
            &[
                &format!("token={token}"),
                &format!("email={email}"),
                "password=longpassword1",
            ],
        )
    };
    let count = |who: &str, action: &str, name: &str| field(&attempt(&app, Some(who), action, &[]), name);

    // Un autre compte ne tire pas de jeton pour le dossier d'Ana.
    enroll(&app, "eve@example.org");
    let out = attempt(&app, Some("eve@example.org"), "invite", &["case_id=1"]);
    assert_ne!(code_of(&out), "ok", "{out}");

    let out = attempt(&app, ana, "invite", &["case_id=1"]);
    assert_eq!(code_of(&out), "ok", "{out}");
    let token = field(&out, "token");
    assert!(token.len() >= 32, "{out}");
    assert_eq!(count(ANA, "waiting", "c"), "1");

    // Un jeton faux : refusé, et le compte ouvert par `auth_signup` dans la
    // même transaction n'existe pas.
    assert_eq!(code_of(&join("not-the-token", "bob@example.org")), "bad_token");
    // Un jeton vide ou absent ne désigne pas les lignes sans invitation.
    assert_eq!(code_of(&join("", "bob@example.org")), "bad_token");
    let out = attempt(
        &app,
        None,
        "join_case",
        &["email=bob@example.org", "password=longpassword1"],
    );
    assert_ne!(code_of(&out), "ok", "{out}");
    assert_eq!(count(ANA, "waiting", "k"), "0");

    // Le bon jeton : Bob (dont l'adresse est restée libre) rejoint le
    // dossier, une fois.
    let out = join(&token, "bob@example.org");
    assert_eq!(code_of(&out), "ok", "{out}");
    assert_eq!(count("bob@example.org", "mine", "c"), "1");
    assert_eq!(
        (count(ANA, "waiting", "c"), count(ANA, "waiting", "k")),
        ("0".into(), "1".into())
    );
    // Rejoué : le jeton est consommé. L'échéance de la ligne court encore
    // (`join_case` ne la vide pas) : un jeton vide n'y entre pas non plus.
    assert_eq!(code_of(&join(&token, "carl@example.org")), "bad_token");
    assert_eq!(code_of(&join("", "carl@example.org")), "bad_token");
    // Le dossier a son client : plus d'invitation.
    assert_eq!(code_of(&attempt(&app, ana, "invite", &["case_id=1"])), "already_joined");

    // Échu : une seconde plus tard, le jeton ne vaut plus rien.
    let out = attempt(&app, ana, "invite_briefly", &["case_id=2"]);
    let brief = field(&out, "token");
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(code_of(&join(&brief, "carl@example.org")), "bad_token");
    assert_eq!(count(ANA, "waiting", "k"), "1");
    // Un jeton neuf sur le même dossier remplace l'ancien.
    let out = attempt(&app, ana, "invite", &["case_id=2"]);
    let fresh = field(&out, "token");
    assert_ne!(fresh, brief);
    assert_eq!(code_of(&join(&fresh, "carl@example.org")), "ok");
    assert_eq!(count("carl@example.org", "mine", "c"), "1");
    assert_eq!(count(ANA, "waiting", "k"), "2");
}
