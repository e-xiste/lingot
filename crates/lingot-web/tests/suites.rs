//! Suites du premier jet de Réservations, de bout en bout : corps vide d'une
//! action exposée, authentification avant validation, liste de valeurs nues,
//! `else 'code'` d'un paramètre de page, `or` de vues, horloge à la seconde.
//!
//! Une application de réservation propre à ce fichier ; chaque test monte sa
//! base par `start("<nom unique>")`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Outils HTTP ----

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<String> {
        let key = format!("{name}: ");
        self.head.lines().find_map(|l| l.strip_prefix(&key).map(str::to_string))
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

/// Une requête brute. Sans corps, aucun `Content-Length` n'est envoyé.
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

async fn get(port: u16, path: &str) -> (u16, String) {
    let r = send(port, "GET", path, &[], "").await;
    (r.status, r.body)
}

async fn get_as(port: u16, path: &str, session: &str) -> (u16, String) {
    let r = send(port, "GET", path, &[("cookie", session)], "").await;
    (r.status, r.body)
}

/// Appel JSON avec un jeton : statut et corps.
async fn call(port: u16, method: &str, path: &str, auth: &str, body: &str) -> (u16, String) {
    let r = send(port, method, path, &[("authorization", auth), JSON], body).await;
    (r.status, r.body)
}

fn code(status: u16, code: &str) -> (u16, String) {
    (status, format!("{{\"error\":{{\"code\":\"{code}\"}}}}"))
}

/// Crée un compte ; rend son cookie de session et son jeton d'API.
async fn account(port: u16, email: &str) -> (String, String) {
    let page = send(port, "GET", "/signup", &[], "").await;
    assert_eq!(page.status, 200);
    let anon = page.cookie("lingot_anon").unwrap();
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2F&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let cookie = format!("lingot_anon={anon}");
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &cookie)],
        &body,
    )
    .await;
    assert_eq!(done.status, 303, "{}", done.head);
    let session = format!("lingot_session={}", done.cookie("lingot_session").unwrap());
    let page = send(port, "GET", "/tokens", &[("cookie", &session)], "").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let body = format!(
        "_csrf={}&_back=%2Ftokens&_then=%2Ftokens&label=api",
        page.hidden("_csrf")
    );
    let made = send(
        port,
        "POST",
        "/_action/auth_create_token",
        &[FORM, ("cookie", &session)],
        &body,
    )
    .await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/tokens", &[("cookie", &flash)], "").await;
    let token = shown
        .body
        .split("<code id=\"t\">")
        .nth(1)
        .unwrap_or_else(|| panic!("{}", shown.body));
    (session, format!("Bearer {}", token.split('<').next().unwrap()))
}

/// La valeur `id` d'une réponse `{"id":n}`.
fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .map(|s| s.trim_end_matches('}'))
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no id in {body}"))
}

// ---- Application ----

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
enum role ('client', 'staff');
enum status ('pending', 'confirmed', 'cancelled');
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, role role not null, unique (user_id));
table services (id id primary key, name text not null, duration_min int not null);
table bookings (
  id id primary key,
  client_id id not null references auth_user(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  start timestamp not null,
  status status not null default 'pending'
);
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff');
predicate is_client() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');

action add_service(name text, minutes int) as
begin
  let id = insert into services (name, duration_min) values (:name, :minutes) returning id;
  return :id as id;
end;
policy add_service: operator;
expose action add_service as post \"/_test/services\";
expose action clock_set as put \"/_test/clock\";
expose action clock_read as get \"/_test/clock\";

action join_as(role role) as
begin
  insert into profiles (user_id, role) values (session.user_id, :role);
end;
policy join_as: authenticated unscoped (profiles);
expose action join_as as post \"/api/join\";

action book(service_id id, start timestamp) as
begin
  let id = insert into bookings (client_id, service_id, start) values (session.user_id, :service_id, :start) returning id;
  return :id as id;
end;
policy book: authenticated;
expose action book as post \"/api/bookings\";

action confirm(id id, note text = null) as
begin
  update bookings set status = 'confirmed' where id = :id and client_id = session.user_id;
  return :id as id;
end;
policy confirm: authenticated;
expose action confirm as put \"/api/bookings/{id}/confirm\";

action unbook(id id) as
begin
  delete from bookings where id = :id and client_id = session.user_id;
  return :id as id;
end;
policy unbook: authenticated;
expose action unbook as delete \"/api/bookings/{id}\";

action ping() as begin return 1 as pong; end;
policy ping: authenticated;
expose action ping as post \"/api/ping\";

action hello() as begin return 1 as ok; end;
policy hello: public;
expose action hello as post \"/api/hello\";

action refuse(n int) as
begin
  check :n > 0 else 'too_small';
  return :n as n;
end;
policy refuse: public;

view services_list() as select s.id, s.name from services s order by s.id limit 50 scan (services);
policy services_list: public;
expose view services_list as get \"/api/services-bare\" rows only;
expose view services_list as get \"/api/services-full\";

action staff_only(n int) as begin return :n as n; end;
policy staff_only: is_staff();
expose action staff_only as post \"/api/staff-only\";

view all_bookings(status status = null) as
  select b.id, b.status from bookings b
  where (:status is null or b.status = :status)
  order by b.start, b.id page 2 max 3 scan (bookings);
policy all_bookings: is_staff();
view my_bookings(status status = null) as
  select b.id, b.status from bookings b
  where b.client_id = session.user_id and (:status is null or b.status = :status)
  order by b.start, b.id page 2 max 3;
policy my_bookings: is_client();
expose view all_bookings or my_bookings as get \"/api/bookings\";
page \"/bookings\" (status status = null, cursor text = null)
  load b = all_bookings(status => :status, cursor => :cursor) or my_bookings(status => :status, cursor => :cursor)
  render \"bookings.html\";

view slots(service_id id, day date = null) returns one as
  select s.name,
         array(select :day + interval '9 hours' + g.value * interval '30 minutes'
               from generate_series(0, 1) g order by g.value limit 2) as slots
  from services s where s.id = :service_id;
policy slots: public;
expose view slots as get \"/api/services/{service_id}/slots\";
page \"/slots/{service_id}\" (service_id id, day date = null else 'bad_day', n int = 2 else 'bad_n', q int = null)
  load v = slots(service_id => :service_id, day => :day)
  render \"slots.html\";

page \"/signup\" () render \"signup.html\";
page \"/tokens\" () authenticated render \"tokens.html\";
function label(name text, minutes int) as :name || ' (' || :minutes || ' min)';
view whoami() returns one as select u.email from auth_user u where u.id = session.user_id;
policy whoami: public;
layout \"base.html\" load me = whoami();
view labels() as
  select s.id, label(s.name, s.duration_min) as label, only(s.name, 'Coupe') as plain, only(s.name, 'abc') as other
  from services s order by s.id limit 10 scan (services);
policy labels: public;
expose view labels as get \"/api/labels\" rows only;
page \"/labels\" () load l = labels() render \"labels.html\" layout \"base.html\";
page \"/board\" () load l = labels() render \"board.html\";
view tick(id id) returns one as select now() as at from services s where s.id = :id;
policy tick: public;
expose view tick as get \"/api/tick/{id}\";
page \"/private\" (n int = null) authenticated render \"private.html\";
page \"/login\" () render \"login.html\";
";

const TEMPLATES: [(&str, &str); 9] = [
    (
        "base.html",
        "<header>{{#if me.email}}{{me.email}}{{else}}anonyme{{/if}}</header>{{> content}}",
    ),
    (
        "labels.html",
        "{{#each l.rows as x}}[{{x.label}} {{x.plain}} {{x.other}}]{{/each}}",
    ),
    (
        "board.html",
        "<ul lingot-live>{{#each l.rows as x}}<li>{{x.label}}</li>{{/each}}</ul>",
    ),
    ("login.html", "<p>login</p>"),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "tokens.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/tokens\"><input name=\"label\"><button>ok</button></form><form lingot-action=\"staff_only\"><input name=\"n\"><button>ok</button></form>",
    ),
    ("private.html", "<p>n={{params.n}}</p>"),
    (
        "bookings.html",
        "<p>{{#each b.rows as x}}[{{x.id}} {{x.status}}]{{/each}} next={{b.next_cursor}}</p>",
    ),
    (
        "slots.html",
        "<p>e={{request.error}} d={{params.day}} n={{params.n}} {{v.name}}:{{#each v.slots as s}}<a href=\"/book?start={{s}}\">{{s}}</a>{{else}}none{{/each}}</p><form lingot-action=\"refuse\" lingot-then=\"/\"><input name=\"n\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    _dir: PathBuf,
    _server: tokio::task::JoinHandle<std::io::Result<()>>,
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-suites-{}-{name}", std::process::id()));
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
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        _dir: dir,
        _server: server,
    }
}

/// Un compte avec son profil : (session, jeton).
async fn member(port: u16, email: &str, role: &str) -> (String, String) {
    let (session, token) = account(port, email).await;
    let (status, body) = call(port, "POST", "/api/join", &token, &format!("{{\"role\":\"{role}\"}}")).await;
    assert_eq!(status, 200, "{body}");
    (session, token)
}

async fn service(port: u16) -> u64 {
    let r = send(
        port,
        "POST",
        "/_test/services",
        &[OP, JSON],
        "{\"name\":\"Coupe\",\"minutes\":30}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    id_of(&r.body)
}

async fn book(port: u16, token: &str, service: u64, start: &str) -> u64 {
    let (status, body) = call(
        port,
        "POST",
        "/api/bookings",
        token,
        &format!("{{\"service_id\":{service},\"start\":\"{start}\"}}"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    id_of(&body)
}

// ---- 1. Corps vide d'une action exposée ----

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_body_is_an_empty_object() {
    let s = start("empty-body").await;
    let port = s.port;
    let (_, token) = member(port, "ana@example.org", "client").await;
    let auth = ("authorization", token.as_str());
    let svc = service(port).await;
    let booking = book(port, &token, svc, "2027-03-02T09:00:00Z").await;

    // Zéro octet : `{}`, sans `Content-Type`, avec le bon, avec un autre.
    for headers in [
        vec![auth],
        vec![auth, JSON],
        vec![auth, ("content-type", "text/plain")],
        vec![auth, ("content-length", "0")],
        vec![auth, ("content-type", "text/plain"), ("content-length", "0")],
    ] {
        let r = send(port, "POST", "/api/ping", &headers, "").await;
        assert_eq!((r.status, r.body.as_str()), (200, "{\"pong\":1}"), "{headers:?}");
    }
    // `put` et `delete` aussi ; les paramètres du chemin restent lus.
    let path = format!("/api/bookings/{booking}/confirm");
    let r = send(port, "PUT", &path, &[auth], "").await;
    assert_eq!((r.status, r.body), (200, format!("{{\"id\":{booking}}}")));
    let r = send(port, "DELETE", &format!("/api/bookings/{booking}"), &[auth], "").await;
    assert_eq!((r.status, r.body), (200, format!("{{\"id\":{booking}}}")));
    // Une action `public`, sans jeton.
    let r = send(port, "POST", "/api/hello", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"ok\":1}"));
    // Une route de l'opérateur : `put` sans corps relâche l'horloge.
    let r = send(port, "PUT", "/_test/clock", &[OP], "").await;
    assert!(r.status == 200 && r.body.ends_with("\"fixed\":false}"), "{}", r.body);

    // Un paramètre requis manque toujours.
    let r = send(port, "POST", "/api/bookings", &[auth], "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(
        r.body.starts_with("{\"error\":{\"code\":\"invalid_param\""),
        "{}",
        r.body
    );
    // Un corps non vide est du JSON annoncé comme tel.
    for headers in [vec![auth], vec![auth, ("content-type", "text/plain")], vec![auth, FORM]] {
        let r = send(port, "POST", "/api/ping", &headers, "{}").await;
        assert_eq!((r.status, r.body), code(415, "unsupported_media_type"), "{headers:?}");
    }
    // ... et valide.
    for body in ["{", "[]", "null", " "] {
        let r = send(port, "POST", "/api/ping", &[auth, JSON], body).await;
        assert_eq!(r.status, 400, "{body}: {}", r.body);
        assert!(r.body.contains("\"invalid_json\""), "{body}: {}", r.body);
    }
    let r = send(port, "POST", "/api/ping", &[auth, JSON], "{}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"pong\":1}"));
}

// ---- 2. L'authentification avant la validation ----

/// Méthode, chemin, en-têtes, corps.
type Faulty<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a str);

#[tokio::test(flavor = "multi_thread")]
async fn a_caller_without_token_is_refused_before_any_validation() {
    let s = start("auth-first").await;
    let port = s.port;
    let (session, token) = member(port, "ana@example.org", "client").await;
    let svc = service(port).await;
    let text = ("content-type", "text/plain");

    // Dix formes de requête fautive, et plus : chacune vaut 400 ou 415 à un
    // appelant authentifié, 401 `unauthenticated` sans jeton.
    let faulty: [Faulty; 13] = [
        ("GET", "/api/bookings?status=nope", &[], ""),
        ("GET", "/api/bookings?unknown=1", &[], ""),
        ("GET", "/api/bookings?limit=999", &[], ""),
        ("GET", "/api/bookings?limit=abc", &[], ""),
        ("GET", "/api/bookings?cursor=garbage", &[], ""),
        ("POST", "/api/bookings", &[JSON], "{"),
        ("POST", "/api/bookings", &[text], "{}"),
        ("POST", "/api/bookings", &[JSON], "{}"),
        (
            "POST",
            "/api/bookings",
            &[JSON],
            "{\"service_id\":\"x\",\"start\":\"2027-03-02T09:00:00Z\"}",
        ),
        (
            "POST",
            "/api/bookings",
            &[JSON],
            "{\"service_id\":1,\"start\":\"2027-03-02T09:00:00Z\",\"more\":1}",
        ),
        ("PUT", "/api/bookings/abc/confirm", &[], ""),
        ("PUT", "/api/bookings/1/confirm", &[JSON], "{\"note\":3}"),
        ("DELETE", "/api/bookings/1?extra=1", &[], ""),
    ];
    for (method, path, headers, body) in faulty {
        let r = send(port, method, path, headers, body).await;
        assert_eq!(
            (r.status, r.body),
            code(401, "unauthenticated"),
            "{method} {path} {body}"
        );
        let mut with = headers.to_vec();
        with.push(("authorization", &token));
        let r = send(port, method, path, &with, body).await;
        assert!(
            r.status == 400 || r.status == 415,
            "{method} {path} {body}: {} {}",
            r.status,
            r.body
        );
    }
    // Un jeton faux : 401, comme avant.
    let r = send(
        port,
        "GET",
        "/api/bookings?status=nope",
        &[("authorization", "Bearer nope")],
        "",
    )
    .await;
    assert_eq!((r.status, r.body), code(401, "unauthenticated"));
    // Une route `public` valide ses paramètres pour tout le monde.
    let (status, body) = get(port, "/api/services/abc/slots").await;
    assert_eq!(status, 400, "{body}");
    let (status, _) = get(port, &format!("/api/services/{svc}/slots?unknown=1")).await;
    assert_eq!(status, 400);
    let r = send(port, "POST", "/api/hello", &[JSON], "{").await;
    assert_eq!(r.status, 400, "{}", r.body);

    // Pages : un visiteur anonyme est renvoyé à la connexion avant tout 400.
    for path in [
        "/private?n=abc",
        "/bookings?status=nope",
        "/bookings?cursor=garbage",
        "/private?n=%ZZ",
    ] {
        let r = send(port, "GET", path, &[], "").await;
        assert_eq!(r.status, 303, "{path}: {}", r.body);
        assert!(r.header("location").unwrap().starts_with("/login"), "{}", r.head);
        // Connecté : la même requête est fautive.
        let (status, body) = get_as(port, path, &session).await;
        assert_eq!(status, 400, "{path}: {body}");
    }
    // Une page ouverte à tous garde son 400.
    let (status, _) = get(port, "/slots/abc").await;
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(status, 404);
}

// ---- 3. Liste de valeurs nues ----

#[tokio::test(flavor = "multi_thread")]
async fn a_list_of_values_in_json_and_in_a_template() {
    let s = start("values").await;
    let port = s.port;
    let svc = service(port).await;
    assert_eq!(
        get(port, &format!("/api/services/{svc}/slots?day=2027-03-02")).await,
        (
            200,
            "{\"name\":\"Coupe\",\"slots\":[\"2027-03-02T09:00:00Z\",\"2027-03-02T09:30:00Z\"]}".to_string()
        )
    );
    let (status, body) = get(port, &format!("/slots/{svc}?day=2027-03-02")).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.starts_with(
            "<p>e= d=2027-03-02 n=2 Coupe:<a href=\"/book?start=2027-03-02T09%3A00%3A00Z\">2027-03-02T09:00:00Z</a><a href=\"/book?start=2027-03-02T09%3A30%3A00Z\">2027-03-02T09:30:00Z</a></p>"
        ),
        "{body}"
    );
}

// ---- 5. `else 'code'` d'un paramètre de page ----

#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_page_parameter_takes_its_default_and_its_code() {
    let s = start("else-code").await;
    let port = s.port;
    let svc = service(port).await;
    let shown = |body: &str| body.split("</p>").next().unwrap().to_string();

    // Mal formé : la valeur par défaut, la page rendue, le code dans
    // `request.error`.
    let (status, body) = get(port, &format!("/slots/{svc}?day=31-12-2027")).await;
    assert_eq!(status, 200, "{body}");
    assert!(shown(&body).starts_with("<p>e=bad_day d= n=2 Coupe:"), "{body}");
    let (status, body) = get(port, &format!("/slots/{svc}?day=2027-03-02&n=abc")).await;
    assert_eq!(status, 200);
    assert!(shown(&body).starts_with("<p>e=bad_n d=2027-03-02 n=2 Coupe:"), "{body}");
    // Deux paramètres fautifs : le premier déclaré donne le code.
    let (_, body) = get(port, &format!("/slots/{svc}?n=abc&day=nope")).await;
    assert!(shown(&body).starts_with("<p>e=bad_day d= n=2 "), "{body}");
    // Bien formé : aucun code.
    let (_, body) = get(port, &format!("/slots/{svc}?day=2027-03-02&n=5")).await;
    assert!(shown(&body).starts_with("<p>e= d=2027-03-02 n=5 "), "{body}");
    // Sans `else`, et pour le segment du chemin : 400 comme avant.
    let (status, _) = get(port, &format!("/slots/{svc}?q=abc")).await;
    assert_eq!(status, 400);
    let (status, _) = get(port, "/slots/abc?day=nope").await;
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(status, 404);

    // Le message d'un formulaire l'emporte sur le code du paramètre.
    let path = format!("/slots/{svc}");
    let page = send(port, "GET", &path, &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    let body = format!("_csrf={}&_back=%2Fslots%2F{svc}&n=0", page.hidden("_csrf"));
    let done = send(port, "POST", "/_action/refuse", &[FORM, ("cookie", &anon)], &body).await;
    assert_eq!(done.status, 303, "{}", done.body);
    let flash = format!("{anon}; lingot_flash={}", done.cookie("lingot_flash").unwrap());
    let (status, body) = get_as(port, &format!("{path}?day=nope"), &flash).await;
    assert_eq!(status, 200);
    assert!(shown(&body).starts_with("<p>e=too_small d= n=2 "), "{body}");
    // Sans lui, le code du paramètre.
    let (_, body) = get_as(port, &format!("{path}?day=nope"), &anon).await;
    assert!(shown(&body).starts_with("<p>e=bad_day d= n=2 "), "{body}");
}

// ---- 7. Une route, plusieurs vues ----

#[tokio::test(flavor = "multi_thread")]
async fn one_route_answers_by_the_first_view_that_admits_the_caller() {
    let s = start("or").await;
    let port = s.port;
    let (ana_session, ana) = member(port, "ana@example.org", "client").await;
    let (_, zoe) = member(port, "zoe@example.org", "client").await;
    let (lou_session, lou) = member(port, "lou@example.org", "staff").await;
    let (nul_session, nul) = account(port, "nul@example.org").await;
    let svc = service(port).await;
    let a1 = book(port, &ana, svc, "2027-03-02T09:00:00Z").await;
    let z1 = book(port, &zoe, svc, "2027-03-02T10:00:00Z").await;
    let a2 = book(port, &ana, svc, "2027-03-02T11:00:00Z").await;
    let row = |id: u64| format!("{{\"id\":{id},\"status\":\"pending\"}}");

    // Le personnel : toutes les réservations, par pages de deux.
    let (status, body) = call(port, "GET", "/api/bookings", &lou, "").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.starts_with(&format!("{{\"rows\":[{},{}],\"next_cursor\":\"", row(a1), row(z1))),
        "{body}"
    );
    let cursor = body.split("\"next_cursor\":\"").nth(1).unwrap().trim_end_matches("\"}");
    assert_eq!(
        call(port, "GET", &format!("/api/bookings?cursor={cursor}"), &lou, "").await,
        (200, format!("{{\"rows\":[{}],\"next_cursor\":null}}", row(a2)))
    );
    assert_eq!(
        call(port, "GET", "/api/bookings?limit=3", &lou, "").await,
        (
            200,
            format!(
                "{{\"rows\":[{},{},{}],\"next_cursor\":null}}",
                row(a1),
                row(z1),
                row(a2)
            )
        )
    );
    // Un client : les siennes, par la seconde vue, même forme de réponse.
    assert_eq!(
        call(port, "GET", "/api/bookings", &ana, "").await,
        (
            200,
            format!("{{\"rows\":[{},{}],\"next_cursor\":null}}", row(a1), row(a2))
        )
    );
    assert_eq!(
        call(port, "GET", "/api/bookings?status=pending", &zoe, "").await,
        (200, format!("{{\"rows\":[{}],\"next_cursor\":null}}", row(z1)))
    );
    assert_eq!(
        call(port, "GET", "/api/bookings?status=cancelled", &zoe, "").await,
        (200, "{\"rows\":[],\"next_cursor\":null}".to_string())
    );
    // Ni l'un ni l'autre : le refus de la dernière vue.
    assert_eq!(
        call(port, "GET", "/api/bookings", &nul, "").await,
        code(403, "forbidden")
    );
    // Anonyme : 401.
    let r = send(port, "GET", "/api/bookings", &[], "").await;
    assert_eq!((r.status, r.body), code(401, "unauthenticated"));

    // La page : le même choix, par la session.
    let (status, body) = get_as(port, "/bookings", &lou_session).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.starts_with(&format!("<p>[{a1} pending][{z1} pending] next=")),
        "{body}"
    );
    assert!(!body.contains("next=</p>"), "{body}");
    assert_eq!(
        get_as(port, "/bookings", &ana_session).await,
        (200, format!("<p>[{a1} pending][{a2} pending] next=</p>"))
    );
    let (status, _) = get_as(port, "/bookings", &nul_session).await;
    assert_eq!(status, 403);
    let r = send(port, "GET", "/bookings", &[], "").await;
    assert_eq!(r.status, 303);
    assert!(r.header("location").unwrap().starts_with("/login"), "{}", r.head);
}

// ---- 9. L'horloge réelle se lit à la seconde ----

#[tokio::test(flavor = "multi_thread")]
async fn the_real_clock_is_read_to_the_second() {
    let s = start("clock").await;
    let port = s.port;
    let whole = "{\"now\":\"2027-03-01T08:00:00Z\",\"fixed\":false}";
    for _ in 0..5 {
        let r = send(port, "GET", "/_test/clock", &[OP], "").await;
        assert_eq!(r.status, 200);
        // Pas de fraction : la forme de `AAAA-MM-JJTHH:MM:SSZ`.
        assert_eq!(r.body.len(), whole.len(), "{}", r.body);
        assert!(
            !r.body.contains('.') && r.body.ends_with("Z\",\"fixed\":false}"),
            "{}",
            r.body
        );
        tokio::time::sleep(std::time::Duration::from_millis(7)).await;
    }
    // Relâchée par `put` : la valeur rendue aussi.
    let r = send(
        port,
        "PUT",
        "/_test/clock",
        &[OP, JSON],
        "{\"now\":\"2027-03-01T08:00:00.250Z\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = send(port, "PUT", "/_test/clock", &[OP, JSON], "{}").await;
    assert_eq!(r.body.len(), whole.len(), "{}", r.body);
    assert!(!r.body.contains('.'), "{}", r.body);
}

// ---- 7. La règle passe avant le refus d'un champ en trop ----

#[tokio::test(flavor = "multi_thread")]
async fn the_policy_is_judged_before_a_stray_field_is_refused() {
    let s = start("stray-field").await;
    let port = s.port;
    let (_, client) = member(port, "ana@example.org", "client").await;
    let (_, staff) = member(port, "bob@example.org", "staff").await;
    let stray = "{\"n\":1,\"extra\":2}";
    // Le compte que la règle écarte reçoit 403, avec ou sans champ en trop.
    assert_eq!(
        call(port, "POST", "/api/staff-only", &client, "{\"n\":1}").await,
        code(403, "forbidden")
    );
    assert_eq!(
        call(port, "POST", "/api/staff-only", &client, stray).await,
        code(403, "forbidden")
    );
    // Le compte admis : le champ en trop reste refusé, et nommé.
    let (status, body) = call(port, "POST", "/api/staff-only", &staff, stray).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("invalid_param") && body.contains("extra"), "{body}");
    assert_eq!(
        call(port, "POST", "/api/staff-only", &staff, "{\"n\":1}").await,
        (200, "{\"n\":1}".to_string())
    );
    // Sans jeton : 401 d'abord.
    let r = send(port, "POST", "/api/staff-only", &[JSON], stray).await;
    assert_eq!(r.status, 401, "{}", r.body);

    // Rapport n° 12 : le compte écarté n'apprend ni les noms ni les types.
    for body in ["", "{}", "{\"n\":\"x\"}", "{\"n\":null}", "{\"zzz\":1}"] {
        let got = call(port, "POST", "/api/staff-only", &client, body).await;
        assert_eq!(got, code(403, "forbidden"), "{body}");
        let (status, _) = call(port, "POST", "/api/staff-only", &staff, body).await;
        assert_eq!(status, 400, "{body}");
    }
    // Formulaire : la page 403 pour le compte écarté, le détail pour l'autre.
    let (client_session, _) = member(port, "cy@example.org", "client").await;
    let (staff_session, _) = member(port, "di@example.org", "staff").await;
    // Règle changée le 24 décembre 2026 (issue #11) : un champ en trop est
    // ignoré ; `zzz=1` sans `n` reste une erreur de paramètre (`n` manque).
    for fields in ["n=x", "zzz=1", ""] {
        for (session, refused) in [(&client_session, true), (&staff_session, false)] {
            let page = send(port, "GET", "/tokens", &[("cookie", session)], "").await;
            let body = format!("_csrf={}&_back=%2Ftokens&{fields}", page.hidden("_csrf"));
            let r = send(port, "POST", "/_action/staff_only", &[FORM, ("cookie", session)], &body).await;
            if refused {
                assert_eq!(r.status, 403, "{fields} {}", r.head);
                assert!(!r.head.contains("invalid_param"), "{}", r.head);
            } else {
                assert_eq!(r.status, 303, "{fields} {}", r.head);
                assert!(r.head.contains("invalid_param"), "{}", r.head);
            }
        }
    }
    // Rapport n° 13 : sans session, la connexion avant tout détail de champ.
    let page = send(port, "GET", "/signup", &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    for fields in ["n=x", "n=1&zzz=1", "n=1"] {
        let body = format!("_csrf={}&{fields}", page.hidden("_csrf"));
        let r = send(port, "POST", "/_action/staff_only", &[FORM, ("cookie", &anon)], &body).await;
        assert_eq!(r.status, 303, "{fields} {}", r.head);
        assert!(
            r.head.contains("ocation: /login") && !r.head.contains("invalid_param"),
            "{}",
            r.head
        );
    }
    // Le compte admis : le paramètre fautif est nommé avant le champ en trop.
    let (status, body) = call(port, "POST", "/api/staff-only", &staff, "{\"zzz\":1}").await;
    assert!(
        status == 400 && body.contains("\"n\"") && !body.contains("zzz"),
        "{body}"
    );
    // Une vue : chaîne de requête, `limit` hors bornes, champ inconnu.
    let (_, nobody) = account(port, "sans-profil@example.org").await;
    for query in ["?zzz=1", "?limit=0", "?status=nope"] {
        let r = send(
            port,
            "GET",
            &format!("/api/bookings{query}"),
            &[("authorization", nobody.as_str())],
            "",
        )
        .await;
        assert_eq!((r.status, r.body), code(403, "forbidden"), "{query}");
        let r = send(
            port,
            "GET",
            &format!("/api/bookings{query}"),
            &[("authorization", client.as_str())],
            "",
        )
        .await;
        assert_eq!(r.status, 400, "{query}");
    }
}

// ---- 8. Liste sans curseur ----

#[tokio::test(flavor = "multi_thread")]
async fn rows_only_drops_the_cursor_of_a_limit_view() {
    let s = start("rows-only").await;
    let port = s.port;
    assert_eq!(
        get(port, "/api/services-bare").await,
        (200, "{\"rows\":[]}".to_string())
    );
    assert_eq!(
        get(port, "/api/services-full").await,
        (200, "{\"rows\":[],\"next_cursor\":null}".to_string())
    );
    let id = service(port).await;
    assert_eq!(
        get(port, "/api/services-bare").await,
        (200, format!("{{\"rows\":[{{\"id\":{id},\"name\":\"Coupe\"}}]}}"))
    );
}

// ---- Fonction, `only`, `layout ... load`, horloge à la seconde ----

#[tokio::test(flavor = "multi_thread")]
async fn a_layout_loads_the_current_user_for_every_page() {
    let s = start("layout").await;
    let port = s.port;
    let svc = service(port).await;
    assert_eq!(
        get(port, "/api/labels").await,
        (
            200,
            "{\"rows\":[{\"id\":1,\"label\":\"Coupe (30 min)\",\"plain\":true,\"other\":false}]}".to_string()
        )
    );
    // Anonyme : la vue `returns one` du gabarit commun ne rend rien, la page
    // est servie quand même.
    assert_eq!(
        get(port, "/labels").await,
        (200, "<header>anonyme</header>[Coupe (30 min) true false]".to_string())
    );
    let (session, _) = account(port, "ana@example.org").await;
    assert_eq!(
        get_as(port, "/labels", &session).await,
        (
            200,
            "<header>ana@example.org</header>[Coupe (30 min) true false]".to_string()
        )
    );
    // `now()` est à la seconde.
    let (status, body) = get(port, &format!("/api/tick/{svc}")).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.len() == "{\"at\":\"2027-03-02T09:00:00Z\"}".len() && body.ends_with("Z\"}"),
        "{body}"
    );
}

// ---- Mise à jour en direct : `lingot-live` ----

#[tokio::test(flavor = "multi_thread")]
async fn a_live_zone_is_told_when_something_is_written() {
    let s = start("live").await;
    let port = s.port;
    // La page qui porte une zone reçoit le script ; les autres non.
    let (status, body) = get(port, "/board").await;
    assert_eq!(status, 200, "{body}");
    // Rapport n° 47 (9 décembre 2026), changement délibéré : le script est
    // servi sous un nom à empreinte (`/_lingot/live.<empreinte>.js`,
    // immuable, gzip) ; `/_lingot/live.js` reste servi, revalidé.
    let tag = &lingot_web::live::script().tag;
    assert!(tag.starts_with("<script src=\"/_lingot/live.") && tag.ends_with(".js\" defer></script>"));
    assert_eq!(body, format!("<ul lingot-live></ul>{tag}"));
    assert!(!get(port, "/labels").await.1.contains("<script"));
    let js = send(port, "GET", "/_lingot/live.js", &[], "").await;
    assert_eq!(js.status, 200);
    assert_eq!(
        js.header("content-type").as_deref(),
        Some("text/javascript; charset=utf-8")
    );
    // Le flux est ouvert pour la page courante (direct ciblé), avec sa
    // chaîne de requête : le serveur juge l'ouverture comme il juge la page.
    assert!(
        js.body
            .contains("EventSource(\"/_lingot/live?page=\" + encodeURIComponent(location.pathname + location.search))")
    );
    // Le flux : rien tant que rien n'est écrit, un événement après une écriture.
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream
        .write_all(format!("GET /_lingot/live?page=%2Fboard HTTP/1.1\r\nhost: localhost:{port}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut seen = String::new();
    read_until(&mut stream, &mut seen, "retry: 2000").await;
    assert!(
        seen.to_lowercase().contains("content-type: text/event-stream"),
        "{seen}"
    );
    assert!(!seen.contains("data: 1"), "{seen}");
    service(port).await;
    read_until(&mut stream, &mut seen, "data: 1").await;
    // La page relue en direct montre la ligne.
    let again = send(port, "GET", "/board", &[("x-lingot-live", "1")], "").await;
    assert!(again.body.contains("<li>Coupe (30 min)</li>"), "{}", again.body);
    assert_eq!(s._app.live_streams.load(std::sync::atomic::Ordering::Relaxed), 1);
}

async fn read_until(stream: &mut tokio::net::TcpStream, seen: &mut String, what: &str) {
    let wait = tokio::time::Duration::from_secs(5);
    let mut buf = [0u8; 1024];
    while !seen.contains(what) {
        let n = tokio::time::timeout(wait, stream.read(&mut buf))
            .await
            .unwrap_or_else(|_| panic!("no `{what}` in {seen:?}"))
            .unwrap();
        assert!(n > 0, "closed: {seen:?}");
        seen.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
}
