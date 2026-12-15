//! Import à coût de hachage réduit (15 décembre 2026) : un compte importé
//! porte un hachage Argon2id léger ; sa première connexion réussie le
//! remplace par un hachage au coût nominal, sans fermer ses sessions ni
//! changer son mot de passe. Un échec ne change rien.

use lingot_exec::auth;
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

const TOML: &str = "name = \"import\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\nimport_password_cost = \"reduced\"\n[data]\npath = \"data/c.redb\"\n";

const SOURCE: &str = "
action sign_in(email text, password text) as
begin
  let uid = auth_login(:email, :password);
  return '/account' as redirect;
end;
policy sign_in: public;

view mine() returns one as select u.email from auth_user u where u.id = session.user_id;
policy mine: authenticated;

page \"/login\" () render \"login.html\";
page \"/plain\" () render \"plain.html\";
page \"/account\" () load me = mine() render \"account.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"sign_in\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "plain.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/account\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    ("account.html", "<p>me={{me.email}}</p>"),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    program: lingot_check::ir::Program,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-import-cost-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    assert!(program.config.import_reduced_cost);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program.clone(), None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        program,
        server,
    }
}

impl Served {
    /// Un compte tel que `lingot import` le crée sous `import_password_cost
    /// = "reduced"`.
    fn imported(&self, email: &str, password: &str) -> u64 {
        let hash = auth::hash_password_for_import(password);
        assert!(auth::needs_rehash(&hash) && auth::verify_password(password, &hash));
        self.store
            .write(true, |w| auth::create_user(w, &self.program.schema, email, &hash, 1))
            .unwrap()
    }
    fn stored(&self, user: u64) -> String {
        auth::password_hash(&self.store.read().unwrap(), user).unwrap().unwrap()
    }
    async fn form(&self, page: &str, action: &str, fields: &str) -> Resp {
        let shown = send(self.port, "GET", page, &[], "").await;
        assert_eq!(shown.status, 200, "{page}: {}", shown.head);
        let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
        let back = page.replace('/', "%2F");
        let body = format!("_csrf={}&_back={back}&{fields}", shown.hidden("_csrf"));
        send(
            self.port,
            "POST",
            &format!("/_action/{action}"),
            &[FORM, ("cookie", &anon)],
            &body,
        )
        .await
    }
    async fn me(&self, session: &str) -> Resp {
        send(self.port, "GET", "/account", &[("cookie", session)], "").await
    }
}

fn session(r: &Resp) -> String {
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_login_replaces_a_reduced_hash_by_a_full_one() {
    let s = start("first").await;
    // Par l'action de l'application (`auth_login` dans une action déclarée),
    // puis par l'action fournie `auth_login`.
    for (email, page, action) in [
        ("ana%40example.org", "/login", "sign_in"),
        ("bob%40example.org", "/plain", "auth_login"),
    ] {
        let plain = email.replace("%40", "@");
        let user = s.imported(&plain, "motdepasse");
        let light = s.stored(user);
        // Un échec ne change rien.
        let bad = s
            .form(page, action, &format!("email={email}&password=mauvais-mot"))
            .await;
        assert!(bad.cookie("lingot_session").is_none(), "{}", bad.head);
        assert_eq!(s.stored(user), light);
        // La première réussite range un hachage au coût nominal.
        let first = s
            .form(page, action, &format!("email={email}&password=motdepasse"))
            .await;
        assert_eq!(first.status, 303, "{}", first.head);
        let first = session(&first);
        let full = s.stored(user);
        assert_ne!(full, light);
        assert!(!auth::needs_rehash(&full), "{full}");
        assert!(auth::verify_password("motdepasse", &full) && !auth::verify_password("mauvais-mot", &full));
        // La suivante le garde, et la première session reste ouverte.
        let second = s
            .form(page, action, &format!("email={email}&password=motdepasse"))
            .await;
        let second = session(&second);
        assert_eq!(s.stored(user), full);
        for cookie in [&first, &second] {
            let me = s.me(cookie).await;
            assert_eq!(me.status, 200, "{}", me.head);
            assert!(me.body.contains(&format!("me={plain}")), "{}", me.body);
        }
    }
}

/// Un hachage au coût nominal n'est jamais refait.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_cost_hash_is_kept() {
    let s = start("kept").await;
    let hash = auth::hash_password("motdepasse");
    assert!(!auth::needs_rehash(&hash));
    let user = s
        .store
        .write(true, |w| {
            auth::create_user(w, &s.program.schema, "eve@example.org", &hash, 1)
        })
        .unwrap();
    let ok = s
        .form("/login", "sign_in", "email=eve%40example.org&password=motdepasse")
        .await;
    session(&ok);
    assert_eq!(s.stored(user), hash);
}
