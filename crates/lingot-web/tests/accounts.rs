//! Comptes et suites d'une action, de bout en bout : inscription avec
//! profil, connexion avec redirection par rôle, mot de passe oublié,
//! redirection décidée par l'action, statut d'un code d'erreur.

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
    // Une requête sans corps n'annonce pas de longueur.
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

const TOML: &str = "name = \"comptes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/c.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
enum role ('client', 'staff');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  name text not null,
  role role not null default 'client',
  unique (user_id)
);
table password_resets (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  token text not null,
  expires_at timestamp not null,
  unique (token)
);
table outbox (id id primary key, kind text not null, recipient text not null, body text not null);
table items (id id primary key, owner id not null references auth_user(id) on delete cascade, n int not null);

action register(email text, password text, name text, kind text = 'client') as
begin
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id, name, role)
    values (:uid, trim(:name), case when :kind = 'staff' then 'staff' else 'client' end);
  check length(trim(:name)) between 1 and 80 else 'name_length';
  return '/welcome' as redirect;
end;
policy register: public;

action sign_in(email text, password text) as
begin
  let uid = auth_login(:email, :password);
  let role = select p.role from profiles p where p.user_id = :uid;
  return case when :role = 'staff' then '/staff' else '/account' end as redirect;
end;
policy sign_in: public;

action forgot_password(email text) as
begin
  let token = random_token();
  insert into password_resets (user_id, token, expires_at)
    select u.id, :token, now() + interval '30 minutes' from auth_user u where u.email = lower(trim(:email));
  insert into outbox (kind, recipient, body)
    select 'password_reset', u.email, '/reset?token=' || :token from auth_user u where u.email = lower(trim(:email));
end;
policy forgot_password: public;

action reset_password(token text, password text) as
begin
  let uid = select r.user_id from password_resets r where r.token = :token and r.expires_at > now();
  check :uid is not null else 'invalid_token' status 404;
  delete from password_resets where user_id = :uid;
  auth_set_password(:uid, :password);
  return '/login' as redirect;
end;
policy reset_password: public unscoped (password_resets, auth_user);

action change_password(password text) as begin auth_set_password(session.user_id, :password); end;
policy change_password: authenticated;

action open_item(n int) as
begin
  check :n < 100 else 'too_many' status 409;
  check :n >= 0 else 'negative' status 422;
  check :n <> 13 else 'unlucky';
  let id = insert into items (owner, n) values (session.user_id, :n) returning id;
  return :id as id, '/items/' || :id as redirect;
end;
policy open_item: authenticated;
expose action open_item as post \"/api/items\";

action go(to text = null) as
begin
  insert into outbox (kind, recipient, body) values ('go', 'x', coalesce(:to, ''));
  return :to as redirect;
end;
policy go: public;
expose action go as post \"/api/go\";

view item(id id) returns one as select i.n from items i where i.id = :id and i.owner = session.user_id;
policy item: authenticated;
view mine() returns one as
  select u.email, p.name from auth_user u join profiles p on p.user_id = u.id where u.id = session.user_id;
policy mine: authenticated;
expose view mine as get \"/api/me\";

view outbox_all() as select o.kind, o.recipient, o.body from outbox o order by o.id limit 1000;
policy outbox_all: operator;
expose view outbox_all as get \"/_test/outbox\";
view n_users() returns one as select count(*) as n from auth_user u;
policy n_users: operator;
expose view n_users as get \"/_test/n/users\";
view n_profiles() returns one as select count(*) as n from profiles p;
policy n_profiles: operator;
expose view n_profiles as get \"/_test/n/profiles\";
view n_resets() returns one as select count(*) as n from password_resets r;
policy n_resets: operator;
expose view n_resets as get \"/_test/n/resets\";
expose action clock_set as put \"/_test/clock\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/forgot\" () render \"forgot.html\";
page \"/reset\" (token text = '') render \"reset.html\";
page \"/welcome\" () load me = mine() render \"account.html\";
page \"/account\" () load me = mine() render \"account.html\";
page \"/staff\" () load me = mine() render \"account.html\";
page \"/settings\" () load me = mine() render \"settings.html\";
page \"/tools\" () render \"tools.html\";
page \"/items/{id}\" (id id) load it = item(id => :id) render \"item.html\";
";

const TEMPLATES: [(&str, &str); 8] = [
    (
        "login.html",
        "<form lingot-action=\"sign_in\" lingot-then=\"/never\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"register\"><input name=\"email\"><input name=\"password\"><input name=\"name\"><input name=\"kind\"><button>ok</button></form>",
    ),
    (
        "forgot.html",
        "<form lingot-action=\"forgot_password\" lingot-then=\"/login\"><input name=\"email\"><button>ok</button></form>",
    ),
    (
        "reset.html",
        "<form lingot-action=\"reset_password\"><input type=\"hidden\" name=\"token\" value=\"{{params.token}}\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "account.html",
        "<p>me={{me.email}} name={{me.name}} at={{request.path}}</p>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form><form lingot-action=\"change_password\" lingot-then=\"/settings\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "tools.html",
        "<p>e={{request.error}} r={{request.result.redirect}} id={{request.result.id}}</p><form lingot-action=\"go\" lingot-then=\"/then\"><input name=\"to\"><button>ok</button></form><form lingot-action=\"open_item\" lingot-then=\"/then\"><input name=\"n\"><button>ok</button></form>",
    ),
    ("item.html", "<p>item n={{it.n}}</p>"),
];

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
    let dir = std::env::temp_dir().join(format!("lingot-web-acc-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Envoie le formulaire de `page` vers `action`. `cookie` : la session, ou
/// rien pour un visiteur (le cookie anonyme de la page porte alors le jeton).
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
    let back = page.split('?').next().unwrap().replace('/', "%2F");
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

fn session(r: &Resp) -> String {
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

async fn register(port: u16, email: &str, name: &str, kind: &str) -> Resp {
    form(
        port,
        "/signup",
        None,
        "register",
        &format!("email={email}&password=motdepasse&name={name}&kind={kind}"),
    )
    .await
}

async fn sign_in(port: u16, email: &str, password: &str) -> Resp {
    form(
        port,
        "/login",
        None,
        "sign_in",
        &format!("email={email}&password={password}"),
    )
    .await
}

/// Nombre de comptes, de profils et de demandes de réinitialisation.
async fn totals(port: u16) -> String {
    let mut out = Vec::new();
    for what in ["users", "profiles", "resets"] {
        let r = send(port, "GET", &format!("/_test/n/{what}"), &[OP], "").await;
        let n = r.body.trim_start_matches("{\"n\":").trim_end_matches('}').to_string();
        out.push(format!("\"{what}\":{n}"));
    }
    format!("{{{}}}", out.join(","))
}

async fn outbox(port: u16) -> String {
    send(port, "GET", "/_test/outbox", &[OP], "").await.body
}

/// Inscription avec profil : les deux lignes ou aucune, session ouverte, et
/// la suite décidée par l'action.
#[tokio::test(flavor = "multi_thread")]
async fn signup_with_profile_is_one_transaction() {
    let s = start("signup").await;
    let port = s.port;
    let done = register(port, "Ana%40Example.org", "++Ana++", "client").await;
    assert_eq!(
        (done.status, done.header("location")),
        (303, Some("/welcome")),
        "{}",
        done.head
    );
    // La session est ouverte par la réponse de l'action.
    let set = done
        .head
        .lines()
        .find(|l| l.starts_with("set-cookie: lingot_session="))
        .unwrap();
    assert!(set.contains("HttpOnly") && set.contains("SameSite=Lax"), "{set}");
    let ana = session(&done);
    let page = send(port, "GET", "/welcome", &[("cookie", &ana)], "").await;
    assert!(
        page.body.contains("me=ana@example.org name=Ana at=/welcome"),
        "{}",
        page.body
    );
    assert_eq!(totals(port).await, "{\"users\":1,\"profiles\":1,\"resets\":0}");

    // Adresse déjà prise : aucun profil de plus, pas de session.
    let again = register(port, "ana%40example.org", "Autre", "client").await;
    assert_eq!((again.status, again.header("location")), (303, Some("/signup")));
    assert_eq!(again.header("x-lingot-error"), Some("email_taken"));
    assert!(again.cookie("lingot_session").is_none());
    // Mêmes contrôles que l'action intégrée.
    let weak = form(
        port,
        "/signup",
        None,
        "register",
        "email=bob%40example.org&password=court&name=Bob",
    )
    .await;
    assert_eq!(weak.header("x-lingot-error"), Some("password_too_short"));
    let bad = form(
        port,
        "/signup",
        None,
        "register",
        "email=pas-une-adresse&password=motdepasse&name=Bob",
    )
    .await;
    assert_eq!(bad.header("x-lingot-error"), Some("email_invalid"));
    // Un `check` qui échoue après `auth_signup` : pas de compte non plus.
    let unnamed = register(port, "bob%40example.org", "+++", "client").await;
    assert_eq!(unnamed.header("x-lingot-error"), Some("name_length"));
    assert!(unnamed.cookie("lingot_session").is_none());
    assert_eq!(totals(port).await, "{\"users\":1,\"profiles\":1,\"resets\":0}");
    // L'adresse refusée reste libre.
    let bob = register(port, "bob%40example.org", "Bob", "staff").await;
    assert_eq!(bob.header("location"), Some("/welcome"), "{}", bob.head);
    assert_eq!(totals(port).await, "{\"users\":2,\"profiles\":2,\"resets\":0}");
    // Aucun formulaire ne vise l'action intégrée : elle n'a pas de route
    // (rapport n° 11 du testeur : elle ouvrait un compte sans profil).
    let builtin = form(
        port,
        "/signup",
        None,
        "auth_signup",
        "email=eve%40example.org&password=motdepasse",
    )
    .await;
    assert_eq!(builtin.header("x-lingot-error"), Some("no_route"), "{}", builtin.head);
    assert!(builtin.cookie("lingot_session").is_none());
    assert_eq!(totals(port).await, "{\"users\":2,\"profiles\":2,\"resets\":0}");
}

/// Connexion par une action : redirection selon une colonne lue par `:uid`,
/// qui l'emporte sur `lingot-then` ; la limite de tentatives reste active.
#[tokio::test(flavor = "multi_thread")]
async fn login_redirects_by_role_and_keeps_the_attempt_limit() {
    let s = start("login").await;
    let port = s.port;
    register(port, "client%40example.org", "Cli", "client").await;
    register(port, "staff%40example.org", "Sta", "staff").await;
    register(port, "target%40example.org", "Tar", "client").await;
    for (email, to) in [("client%40example.org", "/account"), ("staff%40example.org", "/staff")] {
        let r = form(
            port,
            "/login",
            None,
            "sign_in",
            &format!("_then=%2Fnever&email={email}&password=motdepasse"),
        )
        .await;
        assert_eq!((r.status, r.header("location")), (303, Some(to)), "{}", r.head);
        let cookie = session(&r);
        let page = send(port, "GET", to, &[("cookie", &cookie)], "").await;
        assert!(page.body.contains(&format!("at={to}")), "{}", page.body);
    }
    // Adresse inconnue et mauvais mot de passe : même code, pas de session.
    for (email, pw) in [
        ("nobody%40example.org", "motdepasse"),
        ("client%40example.org", "mauvais-mot"),
    ] {
        let r = sign_in(port, email, pw).await;
        assert_eq!(
            (r.header("location"), r.header("x-lingot-error")),
            (Some("/login"), Some("invalid_credentials"))
        );
        assert!(r.cookie("lingot_session").is_none());
    }
    // Dix échecs par minute et par adresse, comme l'action intégrée...
    // La limite compte par minute d'horloge : onze tentatives à cheval sur
    // deux minutes ne seraient pas bloquées. Assez de marge, ou la minute
    // suivante (défaut du test, 7 décembre 2026).
    let into_minute = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        % 60_000;
    if into_minute > 50_000 {
        tokio::time::sleep(std::time::Duration::from_millis((60_000 - into_minute + 200) as u64)).await;
    }
    for _ in 0..10 {
        let r = sign_in(port, "target%40example.org", "mauvais-mot").await;
        assert_eq!(r.header("x-lingot-error"), Some("invalid_credentials"), "{}", r.head);
    }
    let blocked = sign_in(port, "target%40example.org", "motdepasse").await;
    assert_eq!(
        blocked.header("x-lingot-error"),
        Some("rate_limited"),
        "{}",
        blocked.head
    );
    assert!(blocked.cookie("lingot_session").is_none());
    // ... et l'action intégrée, qu'aucun formulaire ne vise, n'est pas une
    // seconde voie pour essayer des mots de passe.
    let builtin = form(
        port,
        "/login",
        None,
        "auth_login",
        "email=target%40example.org&password=motdepasse",
    )
    .await;
    assert_eq!(builtin.header("x-lingot-error"), Some("no_route"));
    // Les réussites ne comptent pas.
    for _ in 0..12 {
        let r = sign_in(port, "staff%40example.org", "motdepasse").await;
        assert_eq!(r.header("location"), Some("/staff"), "{}", r.head);
    }
}

/// Mot de passe oublié : jeton en table, expiration, usage unique, ancien mot
/// de passe refusé, sessions fermées, jeton d'API intact.
#[tokio::test(flavor = "multi_thread")]
async fn forgotten_password_end_to_end() {
    let s = start("forgot").await;
    let port = s.port;
    let ana = session(&register(port, "ana%40example.org", "Ana", "client").await);
    let second = session(&sign_in(port, "ana%40example.org", "motdepasse").await);
    let bob = session(&register(port, "bob%40example.org", "Bob", "client").await);
    // Un jeton d'API pour Ana.
    let made = form(
        port,
        "/settings",
        Some(&ana),
        "auth_create_token",
        "_then=%2Fsettings&label=api",
    )
    .await;
    let flash = format!("{ana}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    let token = shown
        .body
        .split("<code id=\"t\">")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap()
        .to_string();
    let bearer = format!("Bearer {token}");
    let api = ("authorization", bearer.as_str());
    assert_eq!(send(port, "GET", "/api/me", &[api], "").await.status, 200);

    send(
        port,
        "PUT",
        "/_test/clock",
        &[OP, JSON],
        "{\"now\":\"2030-01-01T10:00:00Z\"}",
    )
    .await;
    // Adresse inconnue : même réponse, rien n'est écrit.
    let unknown = form(
        port,
        "/forgot",
        None,
        "forgot_password",
        "_then=%2Flogin&email=nobody%40example.org",
    )
    .await;
    assert_eq!((unknown.status, unknown.header("location")), (303, Some("/login")));
    assert_eq!(outbox(port).await, "{\"rows\":[],\"next_cursor\":null}");
    let asked = form(
        port,
        "/forgot",
        None,
        "forgot_password",
        "_then=%2Flogin&email=+ANA%40example.org+",
    )
    .await;
    assert_eq!(
        (asked.status, asked.header("location"), asked.header("x-lingot-error")),
        (303, Some("/login"), None)
    );
    let sent = outbox(port).await;
    let link = sent
        .split("\"body\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let reset_token = link.strip_prefix("/reset?token=").unwrap_or_else(|| panic!("{sent}"));
    assert!(
        reset_token.len() == 43 && sent.contains("\"recipient\":\"ana@example.org\""),
        "{sent}"
    );
    assert_eq!(totals(port).await, "{\"users\":2,\"profiles\":2,\"resets\":1}");
    let reset = |token: String, password: &'static str| async move {
        form(
            port,
            &format!("/reset?token={token}"),
            None,
            "reset_password",
            &format!("token={token}&password={password}"),
        )
        .await
    };

    // Jeton faux, puis jeton expiré : `invalid_token`, rien ne change.
    let wrong = reset("A".repeat(43), "nouveau-mot-de-passe").await;
    assert_eq!(
        (wrong.header("location"), wrong.header("x-lingot-error")),
        (Some("/reset"), Some("invalid_token"))
    );
    send(
        port,
        "PUT",
        "/_test/clock",
        &[OP, JSON],
        "{\"now\":\"2030-01-01T10:30:00Z\"}",
    )
    .await;
    let late = reset(reset_token.to_string(), "nouveau-mot-de-passe").await;
    assert_eq!(late.header("x-lingot-error"), Some("invalid_token"));
    assert_eq!(send(port, "GET", "/account", &[("cookie", &ana)], "").await.status, 200);
    send(
        port,
        "PUT",
        "/_test/clock",
        &[OP, JSON],
        "{\"now\":\"2030-01-01T10:29:59Z\"}",
    )
    .await;
    // Mot de passe trop court : refusé avant toute écriture, le jeton reste.
    let short = reset(reset_token.to_string(), "court").await;
    assert_eq!(short.header("x-lingot-error"), Some("password_too_short"));
    assert_eq!(totals(port).await, "{\"users\":2,\"profiles\":2,\"resets\":1}");

    let done = reset(reset_token.to_string(), "nouveau-mot-de-passe").await;
    assert_eq!(
        (done.status, done.header("location"), done.header("x-lingot-error")),
        (303, Some("/login"), None),
        "{}",
        done.head
    );
    // Pas de session ouverte par un changement de mot de passe.
    assert!(done.cookie("lingot_session").is_none());
    // Usage unique.
    let twice = reset(reset_token.to_string(), "encore-un-autre-mot").await;
    assert_eq!(twice.header("x-lingot-error"), Some("invalid_token"));
    assert_eq!(totals(port).await, "{\"users\":2,\"profiles\":2,\"resets\":0}");
    // Toutes les sessions d'Ana sont fermées, pas celle de Bob.
    for old in [&ana, &second] {
        let r = send(port, "GET", "/account", &[("cookie", old)], "").await;
        assert_eq!((r.status, r.header("location")), (303, Some("/login")), "{}", r.head);
    }
    assert_eq!(send(port, "GET", "/account", &[("cookie", &bob)], "").await.status, 200);
    // Le jeton d'API reste valable.
    let me = send(port, "GET", "/api/me", &[api], "").await;
    assert_eq!(
        (me.status, me.body.as_str()),
        (200, "{\"email\":\"ana@example.org\",\"name\":\"Ana\"}")
    );
    // L'ancien mot de passe est refusé, le nouveau ouvre une session.
    let old = sign_in(port, "ana%40example.org", "motdepasse").await;
    assert_eq!(old.header("x-lingot-error"), Some("invalid_credentials"));
    let new = sign_in(port, "ana%40example.org", "nouveau-mot-de-passe").await;
    assert_eq!(new.header("location"), Some("/account"), "{}", new.head);
    let ana = session(&new);

    // Changer son propre mot de passe ferme aussi la session qui le demande.
    let short = form(port, "/settings", Some(&ana), "change_password", "password=court").await;
    assert_eq!(short.header("x-lingot-error"), Some("password_too_short"));
    let changed = form(
        port,
        "/settings",
        Some(&ana),
        "change_password",
        "password=troisieme-mot",
    )
    .await;
    assert_eq!(
        (changed.status, changed.header("x-lingot-error")),
        (303, None),
        "{}",
        changed.head
    );
    assert_eq!(send(port, "GET", "/account", &[("cookie", &ana)], "").await.status, 303);
    assert!(
        sign_in(port, "ana%40example.org", "troisieme-mot")
            .await
            .cookie("lingot_session")
            .is_some()
    );
    // Aucun mot de passe n'a atteint une table lisible.
    let sent = outbox(port).await;
    for secret in ["motdepasse", "nouveau-mot-de-passe", "troisieme-mot"] {
        assert!(!sent.contains(secret), "{sent}");
    }
}

/// `redirect` : suivi par un formulaire, contrôlé avant la validation ; une
/// clé ordinaire par l'API.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_decides_where_the_form_goes() {
    let s = start("redirect").await;
    let port = s.port;
    let ana = session(&register(port, "ana%40example.org", "Ana", "client").await);
    // La ligne créée s'ouvre directement, malgré `lingot-then`.
    let made = form(port, "/tools", Some(&ana), "open_item", "_then=%2Fthen&n=7").await;
    assert_eq!(
        (made.status, made.header("location")),
        (303, Some("/items/1")),
        "{}",
        made.head
    );
    let item = send(port, "GET", "/items/1", &[("cookie", &ana)], "").await;
    assert!(item.body.contains("item n=7"), "{}", item.body);
    // `request.result` porte toujours les valeurs rendues.
    let flash = format!("{ana}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/tools", &[("cookie", &flash)], "").await;
    assert!(shown.body.contains("r=/items/1 id=1"), "{}", shown.body);

    let go =
        |to: &'static str| async move { form(port, "/tools", None, "go", &format!("_then=%2Fthen&to={to}")).await };
    let ok = go("%2Fitems%2F1%3Ftab%3Dnotes").await;
    assert_eq!((ok.status, ok.header("location")), (303, Some("/items/1?tab=notes")));
    // `null` : comportement habituel.
    let none = form(port, "/tools", None, "go", "_then=%2Fthen").await;
    assert_eq!((none.status, none.header("location")), (303, Some("/then")));
    let written = outbox(port).await.matches("\"kind\":\"go\"").count();
    assert_eq!(written, 2);
    for bad in [
        "%2F%2Fevil.example",
        "%2F%5Cevil.example",
        "https%3A%2F%2Fevil.example%2F",
        "%2Fa%0D%0Aset-cookie%3A+x%3D1",
        "%2Fa%0Ab",
        "%2Fa%09b",
        "%2Fa+b",
        "evil",
    ] {
        let r = go(bad).await;
        assert_eq!(
            (r.status, r.header("location"), r.header("x-lingot-error")),
            (303, Some("/tools"), Some("invalid_redirect")),
            "{bad}: {}",
            r.head
        );
        assert!(!r.head.contains("evil") && !r.head.contains("x=1"), "{}", r.head);
    }
    // Rien n'a été écrit par les actions refusées.
    assert_eq!(outbox(port).await.matches("\"kind\":\"go\"").count(), written);
    // Par l'API : une clé comme une autre, sans redirection.
    let api = send(port, "POST", "/api/go", &[JSON], "{\"to\":\"/items/1\"}").await;
    assert_eq!(
        (api.status, api.body.as_str(), api.header("location")),
        (200, "{\"redirect\":\"/items/1\"}", None)
    );
    let api = send(port, "POST", "/api/go", &[JSON], "{}").await;
    assert_eq!((api.status, api.body.as_str()), (200, "{\"redirect\":null}"));
    // La valeur reste contrôlée : le même code, en 400.
    let api = send(port, "POST", "/api/go", &[JSON], "{\"to\":\"//evil.example\"}").await;
    assert_eq!(
        (api.status, api.body.contains("invalid_redirect")),
        (400, true),
        "{}",
        api.body
    );
}

/// `check ... status n` : le statut de la réponse d'erreur de l'API ; le
/// formulaire ne change pas.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_code_carries_its_status() {
    let s = start("status").await;
    let port = s.port;
    let ana = session(&register(port, "ana%40example.org", "Ana", "client").await);
    let made = form(
        port,
        "/settings",
        Some(&ana),
        "auth_create_token",
        "_then=%2Fsettings&label=api",
    )
    .await;
    let flash = format!("{ana}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    let token = shown
        .body
        .split("<code id=\"t\">")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap()
        .to_string();
    let bearer = format!("Bearer {token}");
    let api = ("authorization", bearer.as_str());
    for (n, status, code) in [(100, 409, "too_many"), (-1, 422, "negative"), (13, 400, "unlucky")] {
        let r = send(port, "POST", "/api/items", &[api, JSON], &format!("{{\"n\":{n}}}")).await;
        assert_eq!(r.status, status, "{}", r.body);
        assert!(r.body.contains(&format!("\"{code}\"")), "{}", r.body);
        // Formulaire : retour à la page avec le code, comme toujours.
        let f = form(port, "/tools", Some(&ana), "open_item", &format!("n={n}")).await;
        assert_eq!(
            (f.status, f.header("location"), f.header("x-lingot-error")),
            (303, Some("/tools"), Some(code))
        );
    }
    let ok = send(port, "POST", "/api/items", &[api, JSON], "{\"n\":5}").await;
    assert_eq!(
        (ok.status, ok.body.as_str()),
        (200, "{\"id\":1,\"redirect\":\"/items/1\"}")
    );
    // Une erreur de Lingot garde son statut.
    let r = send(port, "POST", "/api/items", &[api, JSON], "{\"n\":\"x\"}").await;
    assert_eq!(r.status, 400, "{}", r.body);
    let r = send(port, "POST", "/api/items", &[JSON], "{\"n\":1}").await;
    assert_eq!(r.status, 401);
}
