//! Suites de l'essai du réseau social réduit, de bout en bout sur une vraie
//! base : une page atteinte par la clé unique d'une table jointe
//! (`/u/{handle}`), paginée par curseur.
//!
//! Une application propre à ce fichier ; chaque test monte sa base par
//! `start("<nom unique>")`. Les données sont écrites par des actions de
//! l'opérateur, les vues sont publiques : aucun compte n'est nécessaire.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Outils HTTP ----

/// Une requête brute : statut et corps.
async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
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
    (head[9..12].parse().unwrap(), body.to_string())
}

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

async fn get(port: u16, path: &str) -> (u16, String) {
    send(port, "GET", path, &[], "").await
}

/// Appel d'une route de l'opérateur ; rend le corps d'une réponse 200.
async fn op(port: u16, method: &str, path: &str, body: &str) -> String {
    let (status, out) = send(port, method, path, &[OP, JSON], body).await;
    assert_eq!(status, 200, "{method} {path} {body}: {out}");
    out
}

/// La valeur `id` d'une réponse `{"id":n}`.
fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .map(|s| s.trim_end_matches('}'))
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no id in {body}"))
}

/// `next_cursor` d'une réponse, `None` s'il vaut `null`.
fn next_cursor(body: &str) -> Option<String> {
    if body.ends_with("\"next_cursor\":null}") {
        return None;
    }
    let at = body.find("\"next_cursor\":\"").unwrap_or_else(|| panic!("{body}")) + 15;
    Some(body[at..].split('"').next().unwrap().to_string())
}

/// Les `id` des lignes d'une réponse `{"rows":[{"id":n,...},...],...}`.
fn row_ids(body: &str) -> Vec<u64> {
    body.split("{\"id\":")
        .skip(1)
        .map(|s| s.split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap())
        .collect()
}

// ---- Application ----

const TOML: &str = "name = \"social\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/social.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table profiles (
  id id primary key,
  handle text not null,
  org text not null,
  slug text not null,
  unique (handle), unique (org, slug)
);
table posts (
  id id primary key,
  author_id id not null references profiles(id) on delete cascade,
  body text not null,
  rank int not null
);

action add_profile(handle text, org text, slug text) as
begin
  let id = insert into profiles (handle, org, slug) values (:handle, :org, :slug) returning id;
  return :id as id;
end;
policy add_profile: operator;
expose action add_profile as post \"/_test/profiles\";

action add_post(author_id id, body text, rank int) as
begin
  let id = insert into posts (author_id, body, rank) values (:author_id, :body, :rank) returning id;
  return :id as id;
end;
policy add_post: operator;
expose action add_post as post \"/_test/posts\";

action drop_profile(id id) as
begin
  delete from profiles where id = :id;
  return :id as id;
end;
policy drop_profile: operator;
expose action drop_profile as delete \"/_test/profiles/{id}\";

view user_posts(handle text) as
  select p.id, p.body
  from posts p join profiles a on a.id = p.author_id
  where a.handle = :handle
  order by p.rank desc, p.id
  page 2 max 3;
policy user_posts: public;
expose view user_posts as get \"/api/u/{handle}/posts\";
page \"/u/{handle}\" (handle text, cursor text = null)
  load p = user_posts(handle => :handle, cursor => :cursor)
  render \"user.html\";

view org_posts(org text, slug text) as
  select p.id, a.handle
  from posts p join profiles a on a.id = p.author_id
  where a.org = :org and a.slug = :slug
  order by p.rank desc, p.id
  page 2;
policy org_posts: public;
expose view org_posts as get \"/api/o/{org}/{slug}/posts\";

page \"/login\" () render \"login.html\";
";

const TEMPLATES: [(&str, &str); 2] = [
    ("login.html", "<p>login</p>"),
    (
        "user.html",
        "<p>{{#each p.rows as x}}[{{x.id}} {{x.body}}]{{/each}}{{#if p.next_cursor}}<a href=\"/u/{{params.handle}}?cursor={{p.next_cursor}}\">suite</a>{{/if}}</p>",
    ),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    _dir: PathBuf,
    _server: tokio::task::JoinHandle<std::io::Result<()>>,
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-social-{}-{name}", std::process::id()));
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

async fn profile(port: u16, handle: &str, org: &str, slug: &str) -> u64 {
    id_of(
        &op(
            port,
            "POST",
            "/_test/profiles",
            &format!("{{\"handle\":\"{handle}\",\"org\":\"{org}\",\"slug\":\"{slug}\"}}"),
        )
        .await,
    )
}

async fn post(port: u16, author: u64, body: &str, rank: i64) -> u64 {
    id_of(
        &op(
            port,
            "POST",
            "/_test/posts",
            &format!("{{\"author_id\":{author},\"body\":\"{body}\",\"rank\":{rank}}}"),
        )
        .await,
    )
}

/// Suit les curseurs d'une route jusqu'à la dernière page : les `id` de
/// chaque page.
async fn pages(port: u16, path: &str) -> Vec<Vec<u64>> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let url = match &cursor {
            Some(c) => format!("{path}?cursor={c}"),
            None => path.to_string(),
        };
        let (status, body) = get(port, &url).await;
        assert_eq!(status, 200, "{url}: {body}");
        out.push(row_ids(&body));
        cursor = next_cursor(&body);
        if cursor.is_none() {
            return out;
        }
        assert!(out.len() < 20, "the cursor loops: {out:?}");
    }
}

// ---- 1. Clé unique d'une table jointe ----

#[tokio::test(flavor = "multi_thread")]
async fn a_page_reached_by_a_handle_is_paged_by_cursor() {
    let s = start("handle").await;
    let port = s.port;
    let ana = profile(port, "ana", "acme", "ana").await;
    let bob = profile(port, "bob", "acme", "bob").await;
    // Cinq messages d'Ana, mêlés à ceux de Bob ; deux de même rang.
    let a1 = post(port, ana, "un", 10).await;
    let b1 = post(port, bob, "b-un", 50).await;
    let a2 = post(port, ana, "deux", 30).await;
    let a3 = post(port, ana, "trois", 20).await;
    let b2 = post(port, bob, "b-deux", 5).await;
    let a4 = post(port, ana, "quatre", 30).await;
    let a5 = post(port, ana, "cinq", 40).await;

    // Rang décroissant, puis `id` : trois pages de deux, sans doublon ni
    // message de Bob.
    assert_eq!(
        pages(port, "/api/u/ana/posts").await,
        [vec![a5, a2], vec![a4, a3], vec![a1]]
    );
    assert_eq!(pages(port, "/api/u/bob/posts").await, [vec![b1, b2]]);
    // La forme exacte de la première page.
    let (status, body) = get(port, "/api/u/ana/posts").await;
    let after = next_cursor(&body).unwrap();
    assert_eq!(
        (status, body),
        (
            200,
            format!(
                "{{\"rows\":[{{\"id\":{a5},\"body\":\"cinq\"}},{{\"id\":{a2},\"body\":\"deux\"}}],\"next_cursor\":\"{after}\"}}"
            )
        )
    );
    // `limit` choisit la taille de page, et le curseur se suit avec.
    let (_, body) = get(port, "/api/u/ana/posts?limit=3").await;
    assert_eq!(row_ids(&body), [a5, a2, a4]);
    let (_, body) = get(
        port,
        &format!("/api/u/ana/posts?limit=3&cursor={}", next_cursor(&body).unwrap()),
    )
    .await;
    assert_eq!((row_ids(&body), next_cursor(&body)), (vec![a3, a1], None));
    // Une page exactement pleine en fin de liste n'annonce pas de suite.
    assert_eq!(pages(port, "/api/u/bob/posts").await.last().map(Vec::len), Some(2));

    // Clé absente : une liste vide, pas une erreur.
    assert_eq!(
        get(port, "/api/u/personne/posts").await,
        (200, "{\"rows\":[],\"next_cursor\":null}".to_string())
    );
    // Un profil sans message.
    profile(port, "eve", "acme", "eve").await;
    assert_eq!(
        get(port, "/api/u/eve/posts").await,
        (200, "{\"rows\":[],\"next_cursor\":null}".to_string())
    );
    // Sensible à la casse, comme `=`.
    assert_eq!(
        get(port, "/api/u/Ana/posts").await.1,
        "{\"rows\":[],\"next_cursor\":null}"
    );

    // Le curseur d'Ana ne vaut pas pour Bob : il sort de son parcours.
    let bad = (400, "{\"error\":{\"code\":\"invalid_cursor\"}}".to_string());
    assert_eq!(get(port, &format!("/api/u/bob/posts?cursor={after}")).await, bad);
    assert_eq!(get(port, "/api/u/ana/posts?cursor=!!").await, bad);

    // La page HTML suit le même curseur.
    let (status, html) = get(port, "/u/ana").await;
    assert_eq!(status, 200, "{html}");
    assert!(
        html.starts_with(&format!("<p>[{a5} cinq][{a2} deux]<a href=\"/u/ana?cursor=")),
        "{html}"
    );
    let next = html.split("href=\"").nth(1).unwrap().split('"').next().unwrap();
    let (_, html) = get(port, next).await;
    assert!(html.starts_with(&format!("<p>[{a4} quatre][{a3} trois]<a ")), "{html}");
    assert_eq!(get(port, "/u/personne").await, (200, "<p></p>".to_string()));

    // Un message écrit entre deux pages prend sa place dans la suite.
    let a6 = post(port, ana, "six", 15).await;
    let (_, body) = get(port, &format!("/api/u/ana/posts?cursor={after}")).await;
    assert_eq!(row_ids(&body), [a4, a3]);
    let (_, body) = get(
        port,
        &format!("/api/u/ana/posts?cursor={}", next_cursor(&body).unwrap()),
    )
    .await;
    assert_eq!((row_ids(&body), next_cursor(&body)), (vec![a6, a1], None));

    // Le profil disparaît (et ses messages, par cascade) : la liste est
    // vide, même reprise à un ancien curseur.
    op(port, "DELETE", &format!("/_test/profiles/{ana}"), "").await;
    let empty = (200, "{\"rows\":[],\"next_cursor\":null}".to_string());
    assert_eq!(get(port, "/api/u/ana/posts").await, empty);
    assert_eq!(get(port, &format!("/api/u/ana/posts?cursor={after}")).await, empty);
    assert_eq!(pages(port, "/api/u/bob/posts").await, [vec![b1, b2]]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_reached_by_a_two_column_key_is_paged_by_cursor() {
    let s = start("two-columns").await;
    let port = s.port;
    // Le même `slug` dans deux organisations, la même organisation pour deux
    // profils : seul le couple désigne un profil.
    let ana = profile(port, "ana", "acme", "blog").await;
    let bob = profile(port, "bob", "other", "blog").await;
    let eve = profile(port, "eve", "acme", "news").await;
    let mut of_ana = Vec::new();
    for rank in 1..=5 {
        of_ana.push(post(port, ana, "a", rank).await);
        post(port, bob, "b", rank).await;
    }
    let e1 = post(port, eve, "e", 1).await;
    of_ana.reverse();
    assert_eq!(
        pages(port, "/api/o/acme/blog/posts").await,
        [of_ana[..2].to_vec(), of_ana[2..4].to_vec(), of_ana[4..].to_vec()]
    );
    assert_eq!(pages(port, "/api/o/acme/news/posts").await, [vec![e1]]);
    let (_, body) = get(port, "/api/o/acme/news/posts").await;
    assert_eq!(
        body,
        format!("{{\"rows\":[{{\"id\":{e1},\"handle\":\"eve\"}}],\"next_cursor\":null}}")
    );
    // Une moitié de clé juste ne trouve rien.
    for path in ["/api/o/acme/absent/posts", "/api/o/absent/blog/posts"] {
        assert_eq!(
            get(port, path).await,
            (200, "{\"rows\":[],\"next_cursor\":null}".to_string())
        );
    }
}
