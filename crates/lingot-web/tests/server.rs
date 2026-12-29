//! Le serveur de bout en bout, sur un port libre, avec la Todo de référence.
//! La suite d'acceptation (Playwright) couvre le contrat complet ; ces tests
//! gardent les invariants du serveur dans `cargo test`.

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
            .unwrap_or_else(|| panic!("no field {name} in {}", self.body))
            + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

async fn start(name: &str) -> u16 {
    start_app(name, "reference/todo/app").await
}

async fn start_app(name: &str, app: &str) -> u16 {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let program = lingot_web::load_program(&root.join(app)).unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-web-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    port
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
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
    // Noms d'en-tête en minuscules ; les valeurs (cookies en base64) restent telles quelles.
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

/// Inscrit un utilisateur et rend son cookie de session.
async fn signup(port: u16, email: &str) -> String {
    let page = send(port, "GET", "/signup", &[], "").await;
    assert_eq!(page.status, 200);
    let anon = page.cookie("lingot_anon").expect("anonymous cookie for the CSRF token");
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2F&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &format!("lingot_anon={anon}"))],
        &body,
    )
    .await;
    assert_eq!(
        (done.status, done.header("location")),
        (303, Some("/")),
        "{}",
        done.head
    );
    let set = done
        .head
        .lines()
        .find(|l| l.starts_with("set-cookie: lingot_session="))
        .unwrap();
    assert!(set.contains("HttpOnly") && set.contains("SameSite=Lax"), "{set}");
    format!("lingot_session={}", done.cookie("lingot_session").unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_forms_and_escaping() {
    let port = start("pages").await;
    assert_eq!(send(port, "GET", "/_lingot/health", &[], "").await.body, "ok");
    let anon = send(port, "GET", "/", &[], "").await;
    assert_eq!((anon.status, anon.header("location")), (303, Some("/login")));
    assert_eq!(send(port, "GET", "/nope", &[], "").await.status, 404);
    assert_eq!(send(port, "PUT", "/", &[], "").await.status, 405);
    assert_eq!(send(port, "POST", "/", &[], "").await.status, 405);

    let session = signup(port, "ana%40example.org").await;
    let home = send(port, "GET", "/", &[("cookie", &session)], "").await;
    assert_eq!(home.status, 200);
    assert_eq!(
        home.header("content-security-policy"),
        Some("default-src 'self'; frame-ancestors 'none'")
    );
    assert_eq!(home.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(home.header("referrer-policy"), Some("same-origin"));
    assert!(!home.body.to_lowercase().contains("<script"), "no JavaScript is sent");
    let csrf = home.hidden("_csrf");

    // Sans jeton, avec un mauvais jeton, depuis une autre origine : refus, rien d'écrit.
    let name = "name=%3Cscript%3Ealert(1)%3C%2Fscript%3E%22%3E";
    let cookie = ("cookie", session.as_str());
    assert_eq!(
        send(port, "POST", "/_action/create_list", &[FORM, cookie], name)
            .await
            .status,
        403
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/_action/create_list",
            &[FORM, cookie],
            &format!("_csrf=AAAA&{name}")
        )
        .await
        .status,
        403
    );
    let cross = [FORM, cookie, ("origin", "https://evil.example")];
    assert_eq!(
        send(
            port,
            "POST",
            "/_action/create_list",
            &cross,
            &format!("_csrf={csrf}&{name}")
        )
        .await
        .status,
        403
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/_action/create_list",
            &[cookie],
            &format!("_csrf={csrf}&{name}")
        )
        .await
        .status,
        415
    );
    assert!(
        !send(port, "GET", "/", &[cookie], "")
            .await
            .body
            .contains("dashboard-row")
    );
    // Chaque refus dit pourquoi : en-tête, attribut et phrase.
    let refused = send(port, "POST", "/_action/create_list", &[FORM, cookie], name).await;
    assert_eq!(refused.header("x-lingot-error"), Some("csrf"));
    assert!(refused.body.contains("data-lingot-reason=\"csrf\"") && refused.body.contains("hidden `_csrf` field"));
    let foreign = send(port, "GET", "/lists/999", &[cookie], "").await;
    assert_eq!(
        (foreign.status, foreign.header("x-lingot-error")),
        (403, Some("policy"))
    );
    let malformed = send(port, "GET", "/lists/abc", &[cookie], "").await;
    assert!(
        malformed
            .body
            .contains("parameter `list_id`: expected id (unsigned integer), required"),
        "{}",
        malformed.body
    );
    // Un cookie étranger mal encodé ne fait pas perdre la session.
    let noisy = format!("{session}; other=\u{e9}");
    assert_eq!(send(port, "GET", "/", &[("cookie", &noisy)], "").await.status, 200);
    assert_eq!(send(port, "HEAD", "/_lingot/health", &[], "").await.status, 200);

    // Avec le jeton : créé, et le nom sort échappé.
    let ok = send(
        port,
        "POST",
        "/_action/create_list",
        &[FORM, cookie],
        &format!("_csrf={csrf}&_back=%2F&{name}"),
    )
    .await;
    assert_eq!((ok.status, ok.header("location")), (303, Some("/")));
    let home = send(port, "GET", "/", &[cookie], "").await;
    assert!(
        home.body.contains("&lt;script&gt;alert(1)&lt;/script&gt;&quot;&gt;")
            || home.body.contains("&lt;script&gt;alert(1)&lt;/script&gt;\"&gt;"),
        "{}",
        home.body
    );
    assert!(!home.body.contains("<script>alert"));

    // Validation refusée : retour à la page d'origine, erreur lue une seule fois.
    let bad = send(
        port,
        "POST",
        "/_action/create_list",
        &[FORM, cookie],
        &format!("_csrf={csrf}&_back=%2F&name="),
    )
    .await;
    assert_eq!((bad.status, bad.header("location")), (303, Some("/")));
    assert_eq!(bad.header("x-lingot-error"), Some("name_length"));
    let flash = format!("{session}; lingot_flash={}", bad.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/", &[("cookie", &flash)], "").await;
    assert!(
        shown.body.contains("data-testid=\"form-error\">name_length<"),
        "{}",
        shown.body
    );
    assert_eq!(
        shown.cookie("lingot_flash").as_deref(),
        Some(""),
        "the flash cookie is cleared"
    );
    // Le message d'un autre navigateur n'est pas accepté.
    let other = signup(port, "bob%40example.org").await;
    let stolen = format!("{other}; lingot_flash={}", bad.cookie("lingot_flash").unwrap());
    assert!(
        !send(port, "GET", "/", &[("cookie", &stolen)], "")
            .await
            .body
            .contains("form-error")
    );

    // Redirection ouverte refusée : `_then` externe ignoré.
    let evil = format!("_csrf={csrf}&_back=%2F&_then=%2F%2Fevil.example&name=x");
    assert_eq!(
        send(port, "POST", "/_action/create_list", &[FORM, cookie], &evil)
            .await
            .header("location"),
        Some("/")
    );
    // Paramètre mal formé : 400. Liste d'autrui : 403.
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(send(port, "GET", "/lists/abc", &[cookie], "").await.status, 404);
    assert_eq!(
        send(port, "GET", "/lists/1?done=maybe", &[cookie], "").await.status,
        400
    );
    assert_eq!(
        send(port, "GET", "/lists/1?cursor=%27+OR+1%3D1", &[cookie], "")
            .await
            .status,
        400
    );
    assert_eq!(
        send(port, "GET", "/lists/1", &[("cookie", &other)], "").await.status,
        403
    );
    assert_eq!(send(port, "GET", "/lists/1", &[cookie], "").await.status, 200);

    // Déconnexion : la session ne vaut plus rien.
    let out = send(
        port,
        "POST",
        "/_action/auth_logout",
        &[FORM, cookie],
        &format!("_csrf={csrf}&_then=%2Flogin"),
    )
    .await;
    assert_eq!((out.status, out.header("location")), (303, Some("/login")));
    assert_eq!(send(port, "GET", "/", &[cookie], "").await.status, 303);
}

#[tokio::test(flavor = "multi_thread")]
async fn json_api() {
    let port = start("api").await;
    let session = signup(port, "ana%40example.org").await;
    let cookie = ("cookie", session.as_str());
    let settings = send(port, "GET", "/settings", &[cookie], "").await;
    let csrf = settings.hidden("_csrf");
    let made = send(
        port,
        "POST",
        "/_action/auth_create_token",
        &[FORM, cookie],
        &format!("_csrf={csrf}&_then=%2Fsettings&label=api"),
    )
    .await;
    let with_flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &with_flash)], "").await;
    let token = shown
        .body
        .split("data-testid=\"token-value\">")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap()
        .to_string();
    assert!(token.starts_with("lgt_"));
    assert!(
        !send(port, "GET", "/settings", &[cookie], "")
            .await
            .body
            .contains("token-value"),
        "shown once"
    );
    send(
        port,
        "POST",
        "/_action/create_list",
        &[FORM, cookie],
        &format!("_csrf={csrf}&name=Courses"),
    )
    .await;

    let bearer = format!("Bearer {token}");
    let auth = ("authorization", bearer.as_str());
    let json = ("content-type", "application/json");
    // Jeton absent, faux, ou cookie seul : 401.
    assert_eq!(send(port, "GET", "/api/lists", &[], "").await.status, 401);
    assert_eq!(
        send(port, "GET", "/api/lists", &[("authorization", "Bearer lgt_nope")], "")
            .await
            .status,
        401
    );
    assert_eq!(send(port, "GET", "/api/lists", &[cookie], "").await.status, 401);

    let lists = send(port, "GET", "/api/lists", &[auth], "").await;
    assert_eq!(lists.header("content-type"), Some("application/json"));
    assert_eq!(
        lists.body,
        r#"{"rows":[{"id":1,"name":"Courses","role":"owner"}],"next_cursor":null}"#
    );

    let created = send(
        port,
        "POST",
        "/api/lists/1/tasks",
        &[auth, json],
        r#"{"title":"Lait \"entier\"","due":"2026-12-31"}"#,
    )
    .await;
    assert_eq!((created.status, created.body.as_str()), (201, r#"{"id":1}"#));
    send(
        port,
        "POST",
        "/api/lists/1/tasks",
        &[auth, json],
        r#"{"title":"Pain","due":null,"priority":"high"}"#,
    )
    .await;
    let tasks = send(port, "GET", "/api/lists/1/tasks", &[auth], "").await;
    assert_eq!(
        tasks.body,
        r#"{"rows":[{"id":1,"title":"Lait \"entier\"","done":false,"due":"2026-12-31","priority":"normal","tags":[]},{"id":2,"title":"Pain","done":false,"due":null,"priority":"high","tags":[]}],"next_cursor":null}"#
    );
    assert_eq!(
        send(port, "GET", "/api/lists/1/tasks?done=true", &[auth], "")
            .await
            .body,
        r#"{"rows":[],"next_cursor":null}"#
    );

    // Une erreur dit quel paramètre et ce qui était attendu.
    for (body, why) in [
        (r#"{"title":""}"#, r#"{"code":"title_length"}"#),
        (
            r#"{"title":"x","priority":"urgent"}"#,
            r#"{"code":"invalid_param","param":"priority","expected":"JSON string: one of: low, normal, high"}"#,
        ),
        (
            r#"{"title":"x","due":"31/12/2026"}"#,
            r#"{"code":"invalid_param","param":"due","expected":"JSON string: date (YYYY-MM-DD)"}"#,
        ),
        (
            r#"{"title":5}"#,
            r#"{"code":"invalid_param","param":"title","expected":"JSON string: text, required"}"#,
        ),
        (
            r#"{"title":"x","list_id":2}"#,
            r#"{"code":"invalid_param","param":"list_id","expected":"a declared parameter, given once"}"#,
        ),
        (
            r#"{"title":"x","nope":1}"#,
            r#"{"code":"invalid_param","param":"nope","expected":"a declared parameter, given once"}"#,
        ),
        (
            r#"{}"#,
            r#"{"code":"invalid_param","param":"title","expected":"JSON string: text, required"}"#,
        ),
        (r#"[1]"#, r#"{"code":"invalid_json"}"#),
        ("{", r#"{"code":"invalid_json"}"#),
    ] {
        let r = send(port, "POST", "/api/lists/1/tasks", &[auth, json], body).await;
        assert_eq!((r.status, r.body), (400, format!(r#"{{"error":{why}}}"#)), "{body}");
    }
    let r = send(port, "POST", "/api/lists/1/tasks", &[auth], r#"{"title":"x"}"#).await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (415, r#"{"error":{"code":"unsupported_media_type"}}"#)
    );
    // Paramètre répété, schéma d'autorisation en minuscules, HEAD, méthode refusée.
    let twice = send(port, "GET", "/api/lists/1/tasks?done=true&done=false", &[auth], "").await;
    assert_eq!(twice.status, 400);
    let lower = format!("bearer {token}");
    assert_eq!(
        send(port, "GET", "/api/lists", &[("authorization", &lower)], "")
            .await
            .status,
        200
    );
    let head = send(port, "HEAD", "/api/lists", &[auth], "").await;
    assert_eq!((head.status, head.body.as_str()), (200, ""));
    let put = send(port, "PUT", "/api/lists", &[auth], "").await;
    assert_eq!((put.status, put.header("allow")), (405, Some("GET, HEAD")));
    assert_eq!(put.body, r#"{"error":{"code":"method_not_allowed"}}"#);
    assert_eq!(
        send(port, "GET", "/api", &[auth], "").await.body,
        r#"{"error":{"code":"not_found"}}"#
    );
    assert_eq!(
        send(port, "GET", "/api/lists/1/tasks?nope=1", &[auth], "").await.status,
        400
    );
    assert_eq!(
        send(port, "GET", "/api/lists/1/tasks?cursor=zzz", &[auth], "")
            .await
            .body,
        r#"{"error":{"code":"invalid_cursor"}}"#
    );
    assert_eq!(send(port, "GET", "/api/lists/x/tasks", &[auth], "").await.status, 400);
    let foreign = send(port, "GET", "/api/lists/999/tasks", &[auth], "").await;
    assert_eq!(
        (foreign.status, foreign.body.as_str()),
        (403, r#"{"error":{"code":"forbidden"}}"#)
    );
    assert_eq!(
        send(port, "POST", "/api/lists/999/tasks", &[auth, json], r#"{"title":"x"}"#)
            .await
            .status,
        403
    );
    assert_eq!(
        send(port, "GET", "/api/nope", &[auth], "").await.body,
        r#"{"error":{"code":"not_found"}}"#
    );
    // Un corps trop gros est refusé sans être lu en entier.
    let big = format!(r#"{{"title":"{}"}}"#, "x".repeat(70_000));
    assert_eq!(
        send(port, "POST", "/api/lists/1/tasks", &[auth, json], &big)
            .await
            .status,
        413
    );
}

/// Écritures concurrentes : chacune reçoit son identifiant, aucune ne se perd.
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_writes_are_grouped_and_all_applied() {
    let port = start("concurrent").await;
    let session = signup(port, "ana%40example.org").await;
    let cookie = ("cookie", session.as_str());
    let csrf = send(port, "GET", "/settings", &[cookie], "").await.hidden("_csrf");
    let made = send(
        port,
        "POST",
        "/_action/auth_create_token",
        &[FORM, cookie],
        &format!("_csrf={csrf}&label=api"),
    )
    .await;
    let with_flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &with_flash)], "").await;
    let token = shown
        .body
        .split("data-testid=\"token-value\">")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap()
        .to_string();
    send(
        port,
        "POST",
        "/_action/create_list",
        &[FORM, cookie],
        &format!("_csrf={csrf}&name=L"),
    )
    .await;
    let mut handles = Vec::new();
    for n in 0..120 {
        let bearer = format!("Bearer {token}");
        handles.push(tokio::spawn(async move {
            let body = format!(r#"{{"title":"t{n}"}}"#);
            let r = send(
                port,
                "POST",
                "/api/lists/1/tasks",
                &[("authorization", &bearer), ("content-type", "application/json")],
                &body,
            )
            .await;
            assert_eq!(r.status, 201, "{}", r.body);
            r.body
        }));
    }
    let mut ids = std::collections::BTreeSet::new();
    for h in handles {
        ids.insert(h.await.unwrap());
    }
    assert_eq!(ids.len(), 120, "every write got its own id");
    let bearer = format!("Bearer {token}");
    let mut seen = 0;
    let mut path = "/api/lists/1/tasks".to_string();
    loop {
        let page = send(port, "GET", &path, &[("authorization", &bearer)], "").await;
        seen += page.body.matches("\"title\"").count();
        match page.body.split("\"next_cursor\":\"").nth(1) {
            Some(c) => path = format!("/api/lists/1/tasks?cursor={}", c.trim_end_matches("\"}")),
            None => break,
        }
    }
    assert_eq!(seen, 120);
}

#[tokio::test(flavor = "multi_thread")]
async fn static_files_are_served_and_revalidated() {
    let port = start_app("static", "examples/notes/app").await;
    // Servi sans session, avec son type, sans exécution possible.
    let css = send(port, "GET", "/static/app.css", &[], "").await;
    assert_eq!(css.status, 200);
    assert!(css.body.starts_with("body {"), "{}", css.body);
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));
    assert_eq!(css.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(css.header("cache-control"), Some("no-cache"));
    assert_eq!(
        css.header("content-security-policy"),
        Some("default-src 'none'; style-src 'unsafe-inline'; sandbox")
    );
    // Revalidation : même empreinte, pas de corps.
    let etag = css.header("etag").unwrap().to_string();
    let again = send(port, "GET", "/static/app.css", &[("if-none-match", &etag)], "").await;
    assert_eq!((again.status, again.body.as_str()), (304, ""));
    let stale = send(port, "GET", "/static/app.css", &[("if-none-match", "\"0\"")], "").await;
    assert_eq!(stale.status, 200);
    // Issue #26 : un fichier texte de moins de 256 octets part tel quel,
    // même au client qui accepte gzip ; il dit qu'il pourrait varier.
    assert_eq!(css.header("vary"), Some("Accept-Encoding"));
    let small = send(port, "GET", "/static/app.css", &[("accept-encoding", "gzip")], "").await;
    assert_eq!((small.status, small.header("content-encoding")), (200, None));
    assert_eq!(small.header("etag"), Some(etag.as_str()));
    // Rien d'autre sous `/static/`, et pas d'écriture.
    assert_eq!(send(port, "GET", "/static/nope.css", &[], "").await.status, 404);
    assert_eq!(send(port, "GET", "/static/../lingot.toml", &[], "").await.status, 404);
    assert_eq!(send(port, "POST", "/static/app.css", &[], "").await.status, 405);
    // La page de connexion charge la feuille de style.
    let login = send(port, "GET", "/login", &[], "").await;
    assert!(login.body.contains("href=\"/static/app.css\""), "{}", login.body);
}

async fn login(port: u16, email: &str, password: &str) -> Resp {
    let page = send(port, "GET", "/login", &[], "").await;
    let anon = page.cookie("lingot_anon").expect("anonymous cookie for the CSRF token");
    let body = format!(
        "_csrf={}&_back=%2Flogin&_then=%2F&email={email}&password={password}",
        page.hidden("_csrf")
    );
    let cookie = format!("lingot_anon={anon}");
    send(port, "POST", "/_action/auth_login", &[FORM, ("cookie", &cookie)], &body).await
}

/// Seuls les échecs comptent dans la limite de connexion (dix par minute par
/// défaut) : un utilisateur qui se connecte souvent n'est jamais bloqué.
#[tokio::test(flavor = "multi_thread")]
async fn login_limit_counts_failures_only() {
    let port = start("limit").await;
    signup(port, "often%40example.org").await;
    signup(port, "target%40example.org").await;
    for _ in 0..12 {
        let ok = login(port, "often%40example.org", "motdepasse").await;
        assert!(ok.cookie("lingot_session").is_some(), "{}", ok.head);
    }
    for _ in 0..10 {
        let bad = login(port, "target%40example.org", "mauvais-mot").await;
        assert_eq!(
            bad.header("x-lingot-error"),
            Some("invalid_credentials"),
            "{}",
            bad.head
        );
    }
    // Limite atteinte : même le bon mot de passe est refusé jusqu'à la minute suivante.
    let blocked = login(port, "target%40example.org", "motdepasse").await;
    assert_eq!(
        blocked.header("x-lingot-error"),
        Some("rate_limited"),
        "{}",
        blocked.head
    );
    assert!(blocked.cookie("lingot_session").is_none());
    // L'autre compte n'est pas touché.
    let other = login(port, "often%40example.org", "motdepasse").await;
    assert!(other.cookie("lingot_session").is_some());
}

/// Écrit une petite application dans un dossier temporaire et la sert.
async fn start_source(name: &str, source: &str, templates: &[(&str, &str)]) -> u16 {
    let dir = std::env::temp_dir().join(format!("lingot-web-src-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("lingot.toml"),
        "name = \"calc\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/calc.redb\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in templates {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    port
}

/// Un débordement arithmétique est une erreur 400 de code `overflow`, dans
/// une vue comme dans une action, par l'API comme par une page : jamais 500.
#[tokio::test(flavor = "multi_thread")]
async fn arithmetic_overflow_is_a_400() {
    let port = start_source(
        "overflow",
        "table counters (id id primary key, qty int not null, day date not null default today());
         action open(qty int) as begin
           let id = insert into counters (qty) values (:qty) returning id;
           return :id as id;
         end;
         policy open: public;
         action bump(id id, n int) as begin
           update counters set qty = qty + :n where id = :id;
           return :n * 2 as twice;
         end;
         policy bump: public unscoped (counters);
         view calc(id id, a int) returns one as
           select c.qty * :a + 1 as r, c.day + :a as later from counters c where c.id = :id;
         policy calc: public;
         expose action open as post \"/api/counters\";
         expose action bump as post \"/api/counters/{id}/bump\";
         expose view calc as get \"/api/counters/{id}/calc\";
         page \"/login\" () render \"login.html\";
         page \"/calc/{id}\" (id id, a int) load c = calc(id => :id, a => :a) render \"calc.html\";",
        &[("login.html", "<p>login</p>"), ("calc.html", "<p>r={{c.r}}</p>")],
    )
    .await;
    let json = ("content-type", "application/json");
    let made = send(port, "POST", "/api/counters", &[json], "{\"qty\": 5}").await;
    assert_eq!((made.status, made.body.as_str()), (200, "{\"id\":1}"), "{}", made.head);
    // Le calcul rend sa valeur.
    let ok = send(port, "GET", "/api/counters/1/calc?a=3", &[], "").await;
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert!(ok.body.starts_with("{\"r\":16,\"later\":\""), "{}", ok.body);
    let page = send(port, "GET", "/calc/1?a=3", &[], "").await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains("<p>r=16</p>"), "{}", page.body);
    // Vue : entier, puis date hors bornes.
    for a in ["9223372036854775807", "-9223372036854775808", "4000000"] {
        let r = send(port, "GET", &format!("/api/counters/1/calc?a={a}"), &[], "").await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (400, "{\"error\":{\"code\":\"overflow\"}}"),
            "a={a}"
        );
        let page = send(port, "GET", &format!("/calc/1?a={a}"), &[], "").await;
        assert_eq!(
            (page.status, page.header("x-lingot-error")),
            (400, Some("overflow")),
            "a={a}"
        );
    }
    // Action : rien n'est écrit, la valeur d'avant reste lisible.
    let r = send(
        port,
        "POST",
        "/api/counters/1/bump",
        &[json],
        "{\"n\": 9223372036854775807}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"overflow\"}}")
    );
    // Le `set` passe, le `return` déborde : la mise à jour est défaite.
    let r = send(
        port,
        "POST",
        "/api/counters/1/bump",
        &[json],
        "{\"n\": 9223372036854775000}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"overflow\"}}")
    );
    let r = send(port, "POST", "/api/counters/1/bump", &[json], "{\"n\": 2}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"twice\":4}"));
    let ok = send(port, "GET", "/api/counters/1/calc?a=1", &[], "").await;
    assert!(ok.body.starts_with("{\"r\":8,"), "{}", ok.body);
}

/// Une division par zéro suit la voie du débordement : 400 de code
/// `division_by_zero`, par l'API comme par une page, et rien n'est écrit.
/// Les durées et `extract` passent par le serveur comme tout autre calcul.
#[tokio::test(flavor = "multi_thread")]
async fn division_by_zero_is_a_400() {
    let port = start_source(
        "division",
        "table prices (id id primary key, cents int not null, at timestamp not null);
         action open(cents int, at timestamp) as begin
           let id = insert into prices (cents, at) values (:cents, :at) returning id;
           return :id as id;
         end;
         policy open: public;
         action share(id id, parts int) as begin
           update prices set cents = cents + 1 where id = :id;
           update prices set cents = cents / :parts where id = :id;
           return 100 % :parts as rest;
         end;
         policy share: public unscoped (prices);
         view calc(id id, pct int, per int) returns one as
           select (p.cents * :pct + 50) / :per as discount, p.cents % :per as rest,
                  p.at + :pct * interval '1 minute' as fin, extract(epoch from p.at + interval '1 hour' - p.at) as seconds,
                  extract(hour from p.at) as hour, date(p.at) as day
           from prices p where p.id = :id;
         policy calc: public;
         expose action open as post \"/api/prices\";
         expose action share as post \"/api/prices/{id}/share\";
         expose view calc as get \"/api/prices/{id}/calc\";
         page \"/login\" () render \"login.html\";
         page \"/calc/{id}\" (id id, pct int, per int) load c = calc(id => :id, pct => :pct, per => :per) render \"calc.html\";",
        &[
            ("login.html", "<p>login</p>"),
            ("calc.html", "<p>d={{c.discount}} fin={{c.fin}}</p>"),
        ],
    )
    .await;
    let json = ("content-type", "application/json");
    let made = send(
        port,
        "POST",
        "/api/prices",
        &[json],
        "{\"cents\": 1999, \"at\": \"2026-12-07T09:15:00Z\"}",
    )
    .await;
    assert_eq!((made.status, made.body.as_str()), (200, "{\"id\":1}"), "{}", made.head);
    // arrondi(1999 × 15 / 100) = 300 ; 1999 % 100 = 99 ; 15 minutes plus tard.
    let ok = send(port, "GET", "/api/prices/1/calc?pct=15&per=100", &[], "").await;
    assert_eq!(
        (ok.status, ok.body.as_str()),
        (
            200,
            "{\"discount\":300,\"rest\":99,\"fin\":\"2026-12-07T09:30:00Z\",\"seconds\":3600,\"hour\":9,\"day\":\"2026-12-07\"}"
        )
    );
    let page = send(port, "GET", "/calc/1?pct=15&per=100", &[], "").await;
    assert_eq!(page.status, 200);
    assert!(
        page.body.contains("<p>d=300 fin=2026-12-07T09:30:00Z</p>"),
        "{}",
        page.body
    );
    // Vue : diviseur nul.
    let r = send(port, "GET", "/api/prices/1/calc?pct=15&per=0", &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"division_by_zero\"}}")
    );
    let page = send(port, "GET", "/calc/1?pct=15&per=0", &[], "").await;
    assert_eq!(
        (page.status, page.header("x-lingot-error")),
        (400, Some("division_by_zero"))
    );
    // Action : la première mise à jour est défaite avec la division fautive.
    let r = send(port, "POST", "/api/prices/1/share", &[json], "{\"parts\": 0}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"division_by_zero\"}}")
    );
    let ok = send(port, "GET", "/api/prices/1/calc?pct=0&per=1", &[], "").await;
    assert!(ok.body.starts_with("{\"discount\":50,\"rest\":0,"), "{}", ok.body);
    let r = send(port, "POST", "/api/prices/1/share", &[json], "{\"parts\": 3}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"rest\":1}"));
    // (1999 + 1) / 3 = 666, tronqué.
    let ok = send(port, "GET", "/api/prices/1/calc?pct=0&per=1000", &[], "").await;
    assert!(ok.body.starts_with("{\"discount\":0,\"rest\":666,"), "{}", ok.body);
}

/// Texte calculé et valeur lue dans une action, de bout en bout : le montant
/// s'affiche dans une page et dans l'API, un code saisi est normalisé, un
/// `check` porte sur un nombre lu par `let ... = select`, et un texte trop
/// grand suit la voie du débordement (400 de code `overflow`).
#[tokio::test(flavor = "multi_thread")]
async fn computed_text_and_values_read_in_an_action() {
    let port = start_source(
        "text",
        "table offers (id id primary key, code text not null, cents int not null, at timestamp not null, unique (code));
         table files (id id primary key, offer_id id not null references offers(id) on delete cascade, name text not null);
         action open(code text, cents int, at timestamp) as begin
           let id = insert into offers (code, cents, at) values (upper(trim(:code)), :cents, :at) returning id;
           return :id as id, upper(trim(:code)) as code;
         end;
         policy open: public;
         action attach(code text, name text) as begin
           let offer = select o.id from offers o where o.code = upper(trim(:code));
           check :offer is not null else 'unknown_code';
           let n = select count(*) from files f where f.offer_id = :offer;
           check :n < 3 else 'too_many';
           insert into files (offer_id, name) values (coalesce(:offer, 0), :name);
           let price = select o.cents from offers o where o.id = :offer;
           return :n + 1 as files, :price - (:price * 10 + 50) / 100 as discounted;
         end;
         policy attach: public;
         view shown(code text, pad text = '') returns one as
           select (o.cents / 100) || ',' || lpad(o.cents % 100, 2, '0') || ' €' as amount,
                  'Révision, ' || o.at || ', ' || (o.cents / 100) || ',' || lpad(o.cents % 100, 2, '0') || ' €' as body,
                  o.code || :pad || :pad as padded
           from offers o where o.code = upper(trim(:code));
         policy shown: public;
         expose action open as post \"/api/offers\";
         expose action attach as post \"/api/offers/{code}/files\";
         expose view shown as get \"/api/offers/{code}\";
         page \"/login\" () render \"login.html\";
         page \"/offers/{code}\" (code text) load o = shown(code => :code) render \"offer.html\";",
        &[
            ("login.html", "<p>login</p>"),
            ("offer.html", "<p>{{o.amount}}</p><p>{{o.body}}</p>"),
        ],
    )
    .await;
    let json = ("content-type", "application/json");
    let made = send(
        port,
        "POST",
        "/api/offers",
        &[json],
        "{\"code\": \"  rev-1 \", \"cents\": 1492, \"at\": \"2027-03-02T09:00:00Z\"}",
    )
    .await;
    assert_eq!(
        (made.status, made.body.as_str()),
        (200, "{\"id\":1,\"code\":\"REV-1\"}"),
        "{}",
        made.head
    );
    // Le code se retrouve quelle que soit sa saisie ; le texte calculé sort tel quel en JSON.
    let ok = send(port, "GET", "/api/offers/rev-1", &[], "").await;
    assert_eq!(
        (ok.status, ok.body.as_str()),
        (
            200,
            "{\"amount\":\"14,92 €\",\"body\":\"Révision, 2027-03-02T09:00:00Z, 14,92 €\",\"padded\":\"REV-1\"}"
        )
    );
    // Dans une page, il est échappé comme tout texte.
    let page = send(port, "GET", "/offers/Rev-1", &[], "").await;
    assert_eq!(page.status, 200);
    assert!(
        page.body
            .contains("<p>14,92 €</p><p>Révision, 2027-03-02T09:00:00Z, 14,92 €</p>"),
        "{}",
        page.body
    );
    // Trois pièces au plus : le compte est lu dans la transaction.
    for n in 1..=3 {
        let r = send(port, "POST", "/api/offers/rev-1/files", &[json], "{\"name\": \"a\"}").await;
        assert_eq!(
            (r.status, r.body),
            (200, format!("{{\"files\":{n},\"discounted\":1343}}"))
        );
    }
    let r = send(port, "POST", "/api/offers/rev-1/files", &[json], "{\"name\": \"a\"}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"too_many\"}}")
    );
    let r = send(port, "POST", "/api/offers/nope/files", &[json], "{\"name\": \"a\"}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"unknown_code\"}}")
    );
    // Un texte calculé de plus de 65 536 octets : 400 `overflow`, jamais 500.
    let pad = "x".repeat(32_766);
    let r = send(port, "GET", &format!("/api/offers/rev-1?pad={pad}"), &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, "{\"error\":{\"code\":\"overflow\"}}")
    );
}

/// #17 (29 décembre 2026) : `/_lingot/health` dit 503 et pourquoi quand le
/// stockage ne sert plus, pour qu'un orchestrateur relance le service.
#[tokio::test]
async fn health_says_503_once_the_storage_is_closed() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let program = lingot_web::load_program(&root.join("reference/todo/app")).unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-web-{}-health", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store.clone(), program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    let r = send(port, "GET", "/_lingot/health", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "ok"));
    store.close().unwrap();
    let r = send(port, "GET", "/_lingot/health", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (503, "storage_closed"));
    let _ = std::fs::remove_dir_all(&dir);
}
