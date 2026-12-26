//! Erreurs de formulaire et pages d'erreur, de bout en bout par HTTP
//! (7 décembre 2026). Un formulaire refusé revient à sa page avec le code
//! (`request.error`), le champ en cause (`request.error_field`) et les
//! valeurs saisies (`request.input.<nom>`), ni mot de passe ni fichier,
//! portés par le cookie signé du message et jamais par l'URL. Une page
//! refusée (403, 404, 400) est rendue dans la mise en page de l'application,
//! sans rien de la page refusée ; une route inconnue, dans celle de la page
//! de connexion.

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
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no field {name}: {}", self.body))
            + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    /// Le texte de l'élément `id="..."`, s'il est rendu.
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
    }
    /// La valeur réécrite dans le champ `name`.
    fn value_of(&self, name: &str) -> Option<String> {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key)? + key.len();
        Some(self.body[at..].split('"').next()?.to_string())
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

const TOML: &str = "name = \"shelf\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n";

const SOURCE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  pages int not null,
  unique (owner, title)
);

predicate owns(book_id id) as
  exists (select 1 from books b where b.id = :book_id and b.owner = session.user_id);

view shelf() as
  select b.id, b.title from books b where b.owner = session.user_id order by b.id limit 50;
policy shelf: authenticated;

view book(id id) returns one as select b.id, b.title, b.pages from books b where b.id = :id;
policy book: owns(:id);

-- Ce que montre la mise en page : le premier livre de l'appelant.
view first_book() as
  select b.title from books b where b.owner = session.user_id order by b.id limit 1;
policy first_book: public;

action add_book(title text, pages int) as
begin
  check length(:title) between 1 and 60 else 'title_length';
  check :pages between 1 and 5000 else 'pages_range';
  -- Deux paramètres : aucun champ n'est désigné.
  check :pages <> length(:title) else 'odd_pair';
  insert into books (title, pages) values (:title, :pages);
end;
policy add_book: authenticated;

action rename_book(book_id id, title text) as
begin
  update books set title = :title where id = :book_id;
end;
policy rename_book: owns(:book_id);

layout \"base.html\" load first = first_book();

page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/signup\" () render \"signup.html\" layout \"base.html\";
page \"/\" () authenticated load books = shelf() render \"shelf.html\" layout \"base.html\";
page \"/books/{id}\" (id id) load book = book(id => :id) render \"book.html\" layout \"base.html\";
page \"/bare/{id}\" (id id) load book = book(id => :id) render \"book.html\";
page \"/odd/{id}\" (id id) load book = book(id => :id) render \"book.html\" layout \"odd.html\";
";

const TEMPLATES: [(&str, &str); 6] = [
    (
        "base.html",
        "<!doctype html><html><head><title>Shelf</title></head><body><header id=\"nav\">{{#if session.user_id}}{{#each first.rows as f}}<span id=\"first\">{{f.title}}</span>{{/each}}<form lingot-action=\"auth_logout\" lingot-then=\"/login\"><button>out</button></form>{{/if}}</header><main>{{> content}}</main></body></html>",
    ),
    // Une mise en page qui lit un chargement de sa page : pas de mise en
    // page d'erreur, la page d'erreur reste nue.
    (
        "odd.html",
        "<!doctype html><html><head><title>{{book.title}}</title></head><body>{{> content}}</body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>in</button></form>",
    ),
    (
        "signup.html",
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}{{#if request.error_field}}<p id=\"field\">{{request.error_field}}</p>{{/if}}<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\" value=\"{{request.input.email}}\"><input type=\"password\" name=\"password\"><button>up</button></form>",
    ),
    (
        "shelf.html",
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}{{#if request.error_field}}<p id=\"field\">{{request.error_field}}</p>{{/if}}{{#if request.error_field == 'title'}}<p id=\"fix-title\">retype</p>{{/if}}<form lingot-action=\"add_book\"><input name=\"title\" value=\"{{request.input.title}}\"><input name=\"pages\" value=\"{{request.input.pages}}\"><button>add</button></form><ul>{{#each books.rows as b}}<li><a href=\"/books/{{b.id}}\">{{b.title}}</a></li>{{/each}}</ul>",
    ),
    (
        "book.html",
        "<h2 id=\"title\">{{book.title}}</h2>{{#if request.error_field}}<p id=\"field\">{{request.error_field}}</p>{{/if}}<form lingot-action=\"rename_book\"><input type=\"hidden\" name=\"book_id\" value=\"{{book.id}}\"><input name=\"title\" value=\"{{request.input.title}}\"><button>rename</button></form>",
    ),
];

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
    let dir = std::env::temp_dir().join(format!("lingot-web-form-errors-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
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

/// Envoie le formulaire de `page` vers `action`, `_back` étant `back`.
async fn post(port: u16, page: &str, back: &str, cookie: Option<&str>, action: &str, fields: &str) -> Resp {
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
    let body = format!(
        "_csrf={}&_back={}&{fields}",
        shown.hidden("_csrf"),
        back.replace('/', "%2F")
    );
    let mut r = send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await;
    // Le cookie qui a servi, pour relire la page de retour.
    r.head.push_str(&format!("\nx-test-cookie: {cookie}"));
    r
}

/// La page de retour d'un formulaire, lue avec le message qu'il a posé.
async fn back(port: u16, r: &Resp, session: Option<&str>) -> Resp {
    assert_eq!(r.status, 303, "{}", r.head);
    let to = r.header("location").expect("a redirection").to_string();
    let flash = r.cookie("lingot_flash").expect("a message");
    let base = session.map_or_else(|| r.header("x-test-cookie").unwrap().to_string(), String::from);
    send(
        port,
        "GET",
        &to,
        &[("cookie", &format!("{base}; lingot_flash={flash}"))],
        "",
    )
    .await
}

/// Le contenu du cookie du message : `code`, champ, valeurs.
fn flash_payload(r: &Resp) -> String {
    let flash = r.cookie("lingot_flash").expect("a message");
    let b64 = flash.split('.').next().unwrap();
    String::from_utf8(lingot_exec::auth::b64_decode(b64).unwrap()).unwrap()
}

async fn signup(port: u16, email: &str) -> String {
    let r = post(
        port,
        "/signup",
        "/signup",
        None,
        "auth_signup",
        &format!("email={email}%40example.org&password=motdepasse"),
    )
    .await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

/// Le rang du livre `title` dans l'étagère de la session.
async fn book_id(port: u16, session: &str, title: &str) -> String {
    let r = send(port, "GET", "/", &[("cookie", session)], "").await;
    let at = r
        .body
        .find(&format!("\">{title}</a>"))
        .unwrap_or_else(|| panic!("{}", r.body));
    let start = r.body[..at].rfind("/books/").unwrap() + "/books/".len();
    r.body[start..at].to_string()
}

#[tokio::test]
async fn a_failed_check_names_its_field_and_keeps_what_was_typed() {
    let s = start("check").await;
    let ann = signup(s.port, "ann").await;

    // Un `check` qui ne lit que `:title` : le champ est `title`, les deux
    // valeurs saisies reviennent, échappées.
    let r = post(s.port, "/", "/", Some(&ann), "add_book", "title=&pages=12").await;
    assert_eq!(r.header("location"), Some("/"), "aucune valeur dans l'URL");
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("title_length"), "{}", page.body);
    assert_eq!(page.text_of("field").as_deref(), Some("title"));
    assert!(page.text_of("fix-title").is_some(), "{}", page.body);
    assert_eq!(page.value_of("title").as_deref(), Some(""));
    assert_eq!(page.value_of("pages").as_deref(), Some("12"));
    // Lu une fois : la page efface le message.
    assert!(page.head.contains("set-cookie: lingot_flash=;"), "{}", page.head);
    let again = send(s.port, "GET", "/", &[("cookie", &ann)], "").await;
    assert_eq!(again.text_of("field"), None);
    assert_eq!(again.value_of("title").as_deref(), Some(""));
    assert_eq!(again.value_of("pages").as_deref(), Some(""));

    let r = post(
        s.port,
        "/",
        "/",
        Some(&ann),
        "add_book",
        "title=%3Cb%3E%22Dune%22&pages=0",
    )
    .await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("pages_range"));
    assert_eq!(page.text_of("field").as_deref(), Some("pages"));
    assert!(page.text_of("fix-title").is_none());
    assert_eq!(page.value_of("title").as_deref(), Some("&lt;b&gt;&quot;Dune&quot;"));
    assert!(!page.body.contains("<b>"), "{}", page.body);

    // Paramètre mal formé : `invalid_param`, son nom, et ce qui a été tapé.
    let r = post(s.port, "/", "/", Some(&ann), "add_book", "title=Dune&pages=douze").await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("invalid_param"));
    assert_eq!(page.text_of("field").as_deref(), Some("pages"));
    assert_eq!(page.value_of("pages").as_deref(), Some("douze"));
    assert_eq!(page.value_of("title").as_deref(), Some("Dune"));

    // Un `check` qui lit deux paramètres ne désigne aucun champ.
    let r = post(s.port, "/", "/", Some(&ann), "add_book", "title=Dune&pages=4").await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("odd_pair"));
    assert_eq!(page.text_of("field"), None, "{}", page.body);
    assert_eq!(page.value_of("pages").as_deref(), Some("4"));

    // Une valeur trop longue pour le cookie n'est pas réécrite, ni coupée.
    let long = "x".repeat(3000);
    let r = post(
        s.port,
        "/",
        "/",
        Some(&ann),
        "add_book",
        &format!("title={long}&pages=7"),
    )
    .await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("title_length"));
    assert_eq!(page.value_of("title").as_deref(), Some(""));
    assert_eq!(page.value_of("pages").as_deref(), Some("7"));
}

#[tokio::test]
async fn a_unique_violation_names_the_column_written_from_a_field() {
    let s = start("unique").await;
    let ann = signup(s.port, "ann").await;
    for title in ["Dune", "Solaris"] {
        let r = post(
            s.port,
            "/",
            "/",
            Some(&ann),
            "add_book",
            &format!("title={title}&pages=300"),
        )
        .await;
        assert_eq!(r.cookie("lingot_flash"), None, "{}", r.head);
    }
    // `unique (owner, title)` : `owner` est une référence, `title` vient du
    // champ `title`.
    let r = post(s.port, "/", "/", Some(&ann), "add_book", "title=Dune&pages=12").await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.text_of("error").as_deref(), Some("unique_violation"));
    assert_eq!(page.text_of("field").as_deref(), Some("title"));
    assert_eq!(page.value_of("title").as_deref(), Some("Dune"));

    // Même chose par un `update`.
    let id = book_id(s.port, &ann, "Solaris").await;
    let path = format!("/books/{id}");
    let r = post(
        s.port,
        &path,
        &path,
        Some(&ann),
        "rename_book",
        &format!("book_id={id}&title=Dune"),
    )
    .await;
    let page = back(s.port, &r, Some(&ann)).await;
    assert_eq!(page.status, 200);
    assert_eq!(page.text_of("field").as_deref(), Some("title"), "{}", page.body);
    assert_eq!(page.value_of("title").as_deref(), Some("Dune"));
    assert_eq!(page.text_of("title").as_deref(), Some("Solaris"));
}

#[tokio::test]
async fn a_password_is_named_but_never_written_back() {
    let s = start("password").await;
    let r = post(
        s.port,
        "/signup",
        "/signup",
        None,
        "auth_signup",
        "email=bob%40example.org&password=zq7",
    )
    .await;
    let payload = flash_payload(&r);
    // Enregistrement `<longueur>:<clé><longueur>:<valeur>` (rapport n° 34 :
    // plus d'encodage en pourcent dans le cookie).
    assert!(payload.contains("1:e18:password_too_short"), "{payload}");
    assert!(
        !payload.contains("zq7"),
        "le mot de passe est dans le cookie : {payload}"
    );
    assert!(!r.header("location").unwrap_or("").contains("zq7"));
    let page = back(s.port, &r, None).await;
    assert_eq!(page.text_of("error").as_deref(), Some("password_too_short"));
    assert_eq!(page.text_of("field").as_deref(), Some("password"));
    assert_eq!(page.value_of("email").as_deref(), Some("bob@example.org"));
    assert!(!page.body.contains("zq7"));

    // Adresse déjà prise : le champ est `email`.
    signup(s.port, "eve").await;
    let r = post(
        s.port,
        "/signup",
        "/signup",
        None,
        "auth_signup",
        "email=eve%40example.org&password=motdepasse",
    )
    .await;
    assert!(!flash_payload(&r).contains("motdepasse"));
    let page = back(s.port, &r, None).await;
    assert_eq!(page.text_of("error").as_deref(), Some("email_taken"));
    assert_eq!(page.text_of("field").as_deref(), Some("email"));
}

#[tokio::test]
async fn a_refused_page_is_rendered_in_the_layout_without_its_data() {
    let s = start("layout").await;
    let ann = signup(s.port, "ann").await;
    let bob = signup(s.port, "bob").await;
    for (who, title) in [(&ann, "Secret%20d%27Ann"), (&bob, "Livre%20de%20Bob")] {
        let r = post(
            s.port,
            "/",
            "/",
            Some(who),
            "add_book",
            &format!("title={title}&pages=300"),
        )
        .await;
        assert_eq!(r.cookie("lingot_flash"), None, "{}", r.head);
    }
    let id = book_id(s.port, &ann, "Secret d'Ann").await;

    // 403 : la mise en page de Bob (ses propres données), la raison, rien
    // du livre d'Ann.
    let r = send(s.port, "GET", &format!("/books/{id}"), &[("cookie", &bob)], "").await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(r.header("x-lingot-error"), Some("policy"));
    assert!(
        r.body.starts_with("<!doctype html><html><head><title>Shelf</title>"),
        "{}",
        r.body
    );
    assert_eq!(r.text_of("first").as_deref(), Some("Livre de Bob"), "{}", r.body);
    assert!(r.body.contains("<main><h1 data-lingot-status=\"403\" data-lingot-reason=\"policy\">403 Forbidden</h1><p>the policy of `book` refused this user</p></main>"), "{}", r.body);
    assert!(
        !r.body.contains("Secret") && !r.body.contains("id=\"title\""),
        "{}",
        r.body
    );
    // Le formulaire de déconnexion de la mise en page porte son jeton.
    assert!(!r.hidden("_csrf").is_empty());

    // 400 : paramètre mal formé, dans la mise en page.
    let r = send(s.port, "GET", "/books/abc", &[("cookie", &bob)], "").await;
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(r.status, 404);
    assert!(
        r.body.contains("<header id=\"nav\">") && r.body.contains("data-lingot-reason=\"invalid_param\""),
        "{}",
        r.body
    );

    // Page sans mise en page : la page d'erreur nue, comme avant.
    let r = send(s.port, "GET", &format!("/bare/{id}"), &[("cookie", &bob)], "").await;
    assert_eq!(r.status, 403);
    assert!(
        r.body
            .starts_with("<!doctype html><html><head><meta charset=\"utf-8\"><title>Forbidden</title>"),
        "{}",
        r.body
    );
    // Mise en page qui lit un chargement de la page : nue aussi.
    let r = send(s.port, "GET", &format!("/odd/{id}"), &[("cookie", &bob)], "").await;
    assert_eq!(r.status, 403);
    assert!(
        r.body
            .starts_with("<!doctype html><html><head><meta charset=\"utf-8\"><title>Forbidden</title>"),
        "{}",
        r.body
    );
    assert!(!r.body.contains("Secret"));

    // Route inconnue : la mise en page de la page de connexion, pour un
    // anonyme comme pour un compte.
    let r = send(s.port, "GET", "/nowhere", &[], "").await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("x-lingot-error"), Some("no_route"));
    assert!(r.body.contains("<header id=\"nav\"></header><main><h1 data-lingot-status=\"404\" data-lingot-reason=\"no_route\">404 Not Found</h1></main>"), "{}", r.body);
    let r = send(s.port, "GET", "/nowhere", &[("cookie", &bob)], "").await;
    assert_eq!(r.text_of("first").as_deref(), Some("Livre de Bob"));

    // Un formulaire refusé par sa règle : la mise en page de sa page.
    let r = post(
        s.port,
        "/",
        &format!("/books/{id}"),
        Some(&bob),
        "rename_book",
        &format!("book_id={id}&title=Pris"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.head);
    assert!(
        r.body.contains("<header id=\"nav\">") && r.body.contains("data-lingot-reason=\"policy\""),
        "{}",
        r.body
    );
    assert_eq!(r.cookie("lingot_flash"), None);
    let still = send(s.port, "GET", &format!("/books/{id}"), &[("cookie", &ann)], "").await;
    assert_eq!(still.text_of("title").as_deref(), Some("Secret d'Ann"));

    // L'anonyme est toujours renvoyé à la connexion.
    let r = send(s.port, "GET", "/", &[], "").await;
    assert_eq!((r.status, r.header("location")), (303, Some("/login")));
}
