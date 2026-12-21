//! Cache des résultats de vues (#27, 21 décembre 2026), par HTTP sur un
//! vrai serveur : un résultat repris n'est jamais un résultat que la base ne
//! donnerait plus. Le seuil de calcul est mis à zéro : toute lecture se
//! garde.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    call_as(port, method, path, body, "").await
}

async fn call_as(port: u16, method: &str, path: &str, body: &str, extra: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\n{extra}content-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

// `max_rows_read` est un réglage du processus : les trois applications de
// ce fichier, servies en parallèle, déclarent la même valeur.
const TOML: &str = "name = \"results\"\n[server]\nport = 8080\nmax_rows_read = 1000\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/r.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";
const SECRET: &str = "s3cret-de-test";

const SOURCE: &str = "
table items (
  id   id primary key,
  name text not null,
  tag  text not null
);
table tags (
  id   id primary key,
  name text not null
);
view hits(q text) returns one as
  select count(*) as n from items i where contains(i.name, :q) scan (items);
policy hits: public;
view tagged(q text) returns one as
  select count(*) as n from tags t where contains(t.name, :q) scan (tags);
policy tagged: public;
view secret_hits(q text) returns one as
  select count(*) as n from items i where contains(i.name, :q);
policy secret_hits: operator;
view fresh(q text) returns one as
  select count(*) as n, now() as at from items i where contains(i.name, :q) scan (items);
policy fresh: public;
action add(name text) as begin insert into items (name, tag) values (:name, 'x'); end;
policy add: public;
action rename(old text, new text) as begin update items set name = :new where name = :old; end;
policy rename: public unscoped (items);
action drop_item(name text) as begin delete from items where name = :name; end;
policy drop_item: public unscoped (items);
action add_tag(name text) as begin insert into tags (name) values (:name); end;
policy add_tag: public;
expose view hits as get \"/api/hits\";
expose view tagged as get \"/api/tagged\";
expose view fresh as get \"/api/fresh\";
expose view secret_hits as get \"/api/secret\";
expose action add as post \"/api/add\";
expose action rename as post \"/api/rename\";
expose action drop_item as post \"/api/drop\";
expose action add_tag as post \"/api/tags\";
";

#[tokio::test]
async fn a_kept_result_is_never_one_the_base_would_no_longer_give() {
    lingot_web::results::set_min_us(0);
    let dir = std::env::temp_dir().join(format!("lingot-web-results-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, false, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let n = |body: &str| {
        body.split("\"n\":")
            .nth(1)
            .map(|t| t.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
    };
    let hits = |q: &'static str| async move {
        let (status, body) = call(port, "GET", &format!("/api/hits?q={q}"), "").await;
        assert_eq!(status, 200, "{body}");
        n(&body).unwrap()
    };
    let post = |path: &'static str, body: &'static str| async move {
        let (status, out) = call(port, "POST", path, body).await;
        assert!(status < 300, "{path} {status} {out}");
    };
    for name in ["salt", "sage", "pepper"] {
        post(
            "/api/add",
            Box::leak(format!("{{\"name\":\"{name}\"}}").into_boxed_str()),
        )
        .await;
    }
    assert_eq!(hits("sa").await, "2");
    let (h0, _) = app.results.counts();
    // Le même appel est repris.
    assert_eq!(hits("sa").await, "2");
    assert_eq!(app.results.counts().0, h0 + 1);
    // Une création, une modification, une suppression : jamais l'ancien
    // compte.
    post("/api/add", "{\"name\":\"sardine\"}").await;
    assert_eq!(hits("sa").await, "3");
    post("/api/rename", "{\"old\":\"pepper\",\"new\":\"saffron\"}").await;
    assert_eq!(hits("sa").await, "4");
    post("/api/drop", "{\"name\":\"salt\"}").await;
    assert_eq!(hits("sa").await, "3");
    // Un autre paramètre est un autre résultat.
    assert_eq!(hits("pe").await, "0");
    // Une écriture dans une autre table ne retire pas le résultat.
    assert_eq!(hits("sa").await, "3");
    let (h1, _) = app.results.counts();
    post("/api/tags", "{\"name\":\"sauce\"}").await;
    assert_eq!(hits("sa").await, "3");
    assert_eq!(app.results.counts().0, h1 + 1);
    let (status, body) = call(port, "GET", "/api/tagged?q=sa", "").await;
    assert_eq!((status, n(&body).as_deref()), (200, Some("1")), "{body}");
    // Une vue `operator` gardée pour l'opérateur reste invisible aux autres
    // appelants (le drapeau de l'appelant lui-même : `lingot-exec`,
    // `result_flags.rs`).
    let op = format!("x-test-token: {SECRET}\r\n");
    for _ in 0..2 {
        let (status, body) = call_as(port, "GET", "/api/secret?q=sa", "", &op).await;
        assert_eq!((status, n(&body).as_deref()), (200, Some("3")), "{body}");
    }
    let (status, body) = call(port, "GET", "/api/secret?q=sa", "").await;
    assert_eq!(status, 404, "{body}");
    // Une vue qui lit l'horloge n'est jamais reprise.
    let (h2, _) = app.results.counts();
    for _ in 0..3 {
        let (status, body) = call(port, "GET", "/api/fresh?q=sa", "").await;
        assert_eq!(status, 200, "{body}");
    }
    assert_eq!(app.results.counts().0, h2);
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

const BUDGET_TOML: &str = "name = \"budget\"\n[server]\nport = 8080\nmax_rows_read = 1000\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/b.redb\"\n";

const BUDGET_SOURCE: &str = "
table items (
  id   id primary key,
  name text not null
);
view first_count() returns one as select count(*) as n from items i where length(i.name) > 1 scan (items);
policy first_count: public;
view second_count() returns one as select count(*) as n from items i where length(i.name) > 2 scan (items);
policy second_count: public;
view echo(c text) returns one as select count(*) as n, length(:c) as len from items i where contains(i.name, :c) scan (items);
policy echo: public;
action fill() as begin insert into items (name) select 'n' || g.value from generate_series(1, 600) g; end;
policy fill: public;
expose action fill as post \"/api/fill\";
expose view echo as get \"/api/echo\";
page \"/\" () load a = first_count() load b = second_count() render \"home.html\";
";

async fn start(
    name: &str,
    toml: &str,
    source: &str,
) -> (Arc<App>, u16, tokio::task::JoinHandle<()>, std::path::PathBuf) {
    lingot_web::results::set_min_us(0);
    let dir = std::env::temp_dir().join(format!("lingot-web-results-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    std::fs::write(
        dir.join("templates/home.html"),
        "<!doctype html><html lang=\"fr\"><head><title>t</title></head><body><h1>t</h1><p>{{a.n}} {{b.n}}</p></body></html>",
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, false, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = app.clone();
    let server = tokio::spawn(async move {
        let _ = lingot_web::serve_on(served, listener).await;
    });
    (app, port, server, dir)
}

/// Rapport n° 77, M2 : une page qui charge deux vues dont la somme dépasse
/// `max_rows_read` répond `too_costly` à chaque tir, même quand la première
/// vue est reprise du cache (ce qu'elle avait lu est rejoué sur le budget
/// de la page).
#[tokio::test]
async fn a_reused_result_still_counts_against_the_budget_of_its_page() {
    let (_app, port, server, dir) = start("budget", BUDGET_TOML, BUDGET_SOURCE).await;
    let (status, body) = call(port, "POST", "/api/fill", "").await;
    assert!(status < 300, "{status} {body}");
    for round in 0..3 {
        let (status, body) = call(port, "GET", "/", "").await;
        assert_eq!(status, 400, "tir {round} : {body}");
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rapport n° 77, M1 : la clé compte dans la place du cache. Des appels
/// distincts portant chacun un paramètre de 60 Kio, jusqu'à une fois et
/// demie la place en clés, la laissent sous sa borne.
#[tokio::test]
async fn long_keys_count_against_the_room_of_the_cache() {
    let (app, port, server, dir) = start("keys", BUDGET_TOML, BUDGET_SOURCE).await;
    let (_, budget) = app.results.bytes();
    let calls = budget * 3 / 2 / (60 * 1024);
    for i in 0..calls {
        let c = format!("{i:05}{}", "x".repeat(60 * 1024 - 5));
        let (status, body) = call(port, "GET", &format!("/api/echo?c={c}"), "").await;
        assert_eq!(status, 200, "{}", &body[..body.len().min(200)]);
    }
    let (bytes, _) = app.results.bytes();
    assert!(bytes <= budget, "{bytes} > {budget}");
    assert!(bytes > budget / 2, "le cache garde encore : {bytes}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
