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

// ---- 2. `on delete set null` ----

use lingot_check::ir::Program;
use lingot_store::migrate::{Model, recorded_model};
use lingot_store::schema::TREE_META;
use lingot_store::{OnDelete, Reader, Schema, Value, WriteError, delete_row, insert_row, update_row};
use lingot_web::SchemaMode;
use std::collections::BTreeSet;
use std::ops::Bound;
use std::time::Duration;

/// Un forum : des fils rangés dans un sujet, qui se répondent. `topic` est
/// ce qui suit le type de `threads.topic_id`.
fn forum(topic: &str) -> String {
    format!(
        "
table topics (id id primary key, name text not null);
table threads (
  id id primary key,
  title text not null,
  topic_id id {topic},
  parent_id id references threads(id) on delete set null,
  unique (topic_id, title)
);

action add_topic(name text) as
begin
  let id = insert into topics (name) values (:name) returning id;
  return :id as id;
end;
policy add_topic: operator;
expose action add_topic as post \"/_test/topics\";

action add_thread(title text, topic_id id = null, parent_id id = null) as
begin
  let id = insert into threads (title, topic_id, parent_id) values (:title, :topic_id, :parent_id) returning id;
  return :id as id;
end;
policy add_thread: operator;
expose action add_thread as post \"/_test/threads\";

action drop_topic(id id) as begin delete from topics where id = :id; return :id as id; end;
policy drop_topic: operator;
expose action drop_topic as delete \"/_test/topics/{{id}}\";

action drop_thread(id id) as begin delete from threads where id = :id; return :id as id; end;
policy drop_thread: operator;
expose action drop_thread as delete \"/_test/threads/{{id}}\";

action self_parent(id id) as begin update threads set parent_id = :id where id = :id; return :id as id; end;
policy self_parent: operator;
expose action self_parent as put \"/_test/threads/{{id}}/self\";

view threads_of(topic_id id) as
  select t.id, t.title from threads t where t.topic_id = :topic_id order by t.id limit 50;
policy threads_of: operator;
expose view threads_of as get \"/_test/topics/{{topic_id}}/threads\" rows only;

view replies_of(parent_id id) as
  select t.id, t.title from threads t where t.parent_id = :parent_id order by t.id limit 50;
policy replies_of: operator;
expose view replies_of as get \"/_test/threads/{{parent_id}}/replies\" rows only;

view all_threads() as
  select t.id, t.topic_id, t.parent_id from threads t order by t.id limit 50;
policy all_threads: operator;
expose view all_threads as get \"/_test/threads\" rows only;

page \"/login\" () render \"login.html\";
"
    )
}

const SET_NULL: &str = "references topics(id) on delete set null";
const CASCADE: &str = "references topics(id) on delete cascade";

/// Un dossier d'application dont la source change d'un démarrage à l'autre,
/// sur la même base.
struct Base {
    dir: PathBuf,
}

struct Running {
    port: u16,
    app: Arc<App>,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Base {
    fn new(name: &str) -> Base {
        let dir = std::env::temp_dir().join(format!("lingot-web-social-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
        std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
        Base { dir }
    }

    fn load(&self, source: &str) -> Program {
        std::fs::write(self.dir.join("app.lingot"), source).unwrap();
        lingot_web::load_program(&self.dir).unwrap_or_else(|e| panic!("{e}"))
    }

    fn open(&self, program: &Program) -> Store {
        Store::open(&self.dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap()
    }

    /// `lingot serve` : démarre sans migrer, ou refuse.
    async fn serve(&self, source: &str) -> Result<Running, String> {
        let program = self.load(source);
        let store = Arc::new(self.open(&program));
        lingot_web::sync_schema(&store, &program, false)?;
        let app = App::with_operator(store.clone(), program, None, false, Some(SECRET.to_string())).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
        Ok(Running {
            port,
            app,
            store,
            server,
        })
    }

    /// `lingot migrate` : le plan appliqué.
    fn migrate(&self, source: &str) -> Vec<String> {
        let program = self.load(source);
        let store = self.open(&program);
        lingot_web::migrate_schema(&store, &program, SchemaMode::Apply)
            .unwrap_or_else(|e| panic!("{e}"))
            .plan
    }

    /// Le comportement enregistré dans la base pour `threads.topic_id`.
    fn recorded(&self, source: &str) -> Option<OnDelete> {
        let program = self.load(source);
        let store = self.open(&program);
        let model = recorded_model(&store).unwrap().unwrap();
        let t = model.tables.iter().find(|t| t.name == "threads").unwrap();
        t.cols.iter().find(|c| c.name == "topic_id").unwrap().on_delete
    }
}

impl Running {
    /// Arrête le serveur et rend la base : le magasin est fermé au retour.
    async fn stop(self) {
        self.server.abort();
        let _ = self.server.await;
        drop(self.app);
        for _ in 0..500 {
            if Arc::strong_count(&self.store) == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the store is still in use");
    }
}

async fn topic(port: u16, name: &str) -> u64 {
    id_of(&op(port, "POST", "/_test/topics", &format!("{{\"name\":\"{name}\"}}")).await)
}

async fn thread(port: u16, title: &str, topic: Option<u64>, parent: Option<u64>) -> u64 {
    let mut body = format!("{{\"title\":\"{title}\"");
    if let Some(t) = topic {
        body.push_str(&format!(",\"topic_id\":{t}"));
    }
    if let Some(p) = parent {
        body.push_str(&format!(",\"parent_id\":{p}"));
    }
    body.push('}');
    id_of(&op(port, "POST", "/_test/threads", &body).await)
}

/// (id, topic_id, parent_id) de chaque fil, par `id`.
async fn threads(port: u16) -> Vec<(u64, Option<u64>, Option<u64>)> {
    let (status, body) = send(port, "GET", "/_test/threads", &[OP], "").await;
    assert_eq!(status, 200, "{body}");
    let field = |row: &str, key: &str| -> Option<u64> {
        let at = row.find(key).unwrap_or_else(|| panic!("{row}")) + key.len();
        row[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|s| s.parse().ok())
    };
    body.split("{\"id\":")
        .skip(1)
        .map(|row| {
            let row = format!("\"id\":{row}");
            (
                field(&row, "\"id\":").unwrap(),
                field(&row, "\"topic_id\":"),
                field(&row, "\"parent_id\":"),
            )
        })
        .collect()
}

async fn rows_of(port: u16, path: &str) -> Vec<u64> {
    let (status, body) = send(port, "GET", path, &[OP], "").await;
    assert_eq!(status, 200, "{path}: {body}");
    row_ids(&body)
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_row_sets_the_referencing_columns_to_null() {
    let base = Base::new("set-null");
    let s = base.serve(&forum(SET_NULL)).await.unwrap();
    let port = s.port;
    let t1 = topic(port, "rust").await;
    let t2 = topic(port, "sql").await;
    let a = thread(port, "a", Some(t1), None).await;
    let b = thread(port, "b", Some(t1), None).await;
    let c = thread(port, "c", Some(t2), None).await;
    let r = thread(port, "r", Some(t1), Some(a)).await;
    // Le même titre dans deux sujets : `unique (topic_id, title)` l'admet.
    let same1 = thread(port, "same", Some(t1), None).await;
    let same2 = thread(port, "same", Some(t2), None).await;
    assert_eq!(
        rows_of(port, &format!("/_test/topics/{t1}/threads")).await,
        [a, b, r, same1]
    );

    // Le sujet disparaît : ses fils restent, sans sujet.
    op(port, "DELETE", &format!("/_test/topics/{t1}"), "").await;
    assert_eq!(
        threads(port).await,
        [
            (a, None, None),
            (b, None, None),
            (c, Some(t2), None),
            (r, None, Some(a)),
            (same1, None, None),
            (same2, Some(t2), None),
        ]
    );
    // L'index de la colonne a suivi : une vue filtrée sur elle ne trouve
    // plus ces fils, et ceux de l'autre sujet n'ont pas bougé.
    assert_eq!(rows_of(port, &format!("/_test/topics/{t1}/threads")).await, [0u64; 0]);
    assert_eq!(rows_of(port, &format!("/_test/topics/{t2}/threads")).await, [c, same2]);
    // Un identifiant n'est jamais réattribué : rien ne se rattache au
    // sujet suivant.
    let t3 = topic(port, "go").await;
    assert_ne!(t3, t1);
    assert_eq!(rows_of(port, &format!("/_test/topics/{t3}/threads")).await, [0u64; 0]);
    // Deux fils de même titre sans sujet : `null` ne se heurte pas à
    // `unique`.
    op(port, "DELETE", &format!("/_test/topics/{t2}"), "").await;
    assert_eq!(threads(port).await[4..], [(same1, None, None), (same2, None, None)]);

    // Une table qui se référence : la réponse perd son parent.
    assert_eq!(rows_of(port, &format!("/_test/threads/{a}/replies")).await, [r]);
    op(port, "DELETE", &format!("/_test/threads/{a}"), "").await;
    assert_eq!(rows_of(port, &format!("/_test/threads/{a}/replies")).await, [0u64; 0]);
    assert_eq!(
        threads(port).await[..3],
        [(b, None, None), (c, None, None), (r, None, None)]
    );
    // Un fil qui est son propre parent se supprime comme un autre.
    op(port, "PUT", &format!("/_test/threads/{b}/self"), "").await;
    assert_eq!(threads(port).await[0], (b, None, Some(b)));
    op(port, "DELETE", &format!("/_test/threads/{b}"), "").await;
    assert_eq!(rows_of(port, &format!("/_test/threads/{b}/replies")).await, [0u64; 0]);
    assert_eq!(threads(port).await.len(), 4);
    // Supprimer une ligne que rien ne référence ne touche rien d'autre.
    op(port, "DELETE", &format!("/_test/topics/{t3}"), "").await;
    assert_eq!(threads(port).await.len(), 4);
    s.stop().await;
}

/// Les index de chaque table contiennent exactement les clés de ses lignes.
fn assert_indexes_consistent(r: &impl Reader, s: &Schema) {
    for t in &s.tables {
        let mut rows = Vec::new();
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            let id = u64::from_be_bytes(k.try_into().unwrap());
            rows.push((id, t.layout.decode(v, id)));
            Ok(true)
        })
        .unwrap();
        for idx in &t.indexes {
            let mut want = BTreeSet::new();
            let mut key = Vec::new();
            for (id, vals) in &rows {
                if lingot_store::rows::index_key(idx, vals, *id, &mut key) {
                    want.insert(key.clone());
                }
            }
            let mut got = BTreeSet::new();
            r.scan(idx.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
                got.insert(k.to_vec());
                Ok(true)
            })
            .unwrap();
            assert_eq!(got, want, "index {} of {}", idx.name, t.name);
        }
    }
}

#[test]
fn set_null_keeps_every_index_exact() {
    let base = Base::new("set-null-indexes");
    let program = base.load(&forum(SET_NULL));
    let store = base.open(&program);
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let s = &program.schema;
    let (topics, th) = (s.table("topics").unwrap(), s.table("threads").unwrap());
    let id = |v: Option<u64>| v.map_or(Value::Null, Value::Id);
    store
        .write(true, |w| -> Result<(), WriteError> {
            let topic = |name: &str| insert_row(w, s, topics, &mut [Value::Null, Value::text(name)], false);
            let thread = |title: &str, topic: Option<u64>, parent: Option<u64>| {
                insert_row(
                    w,
                    s,
                    th,
                    &mut [Value::Null, Value::text(title), id(topic), id(parent)],
                    false,
                )
            };
            let row = |tid: u64| {
                let mut buf = Vec::new();
                assert!(w.get(s.tables[th].tree, &tid.to_be_bytes(), &mut buf).unwrap());
                s.tables[th].layout.decode(&buf, tid)
            };
            let t1 = topic("rust")?.unwrap();
            let t2 = topic("sql")?.unwrap();
            let mut of_t1 = Vec::new();
            for n in 0..50 {
                of_t1.push(thread(&format!("t{n}"), Some(t1), None)?.unwrap());
            }
            let kept = thread("kept", Some(t2), Some(of_t1[0]))?.unwrap();
            // Un fil qui est son propre parent, dans le sujet supprimé.
            let own = of_t1[1];
            let old = row(own);
            let mut new = old.clone();
            new[3] = Value::Id(own);
            update_row(w, s, th, own, &old, &new)?;
            assert_indexes_consistent(w, s);

            assert!(delete_row(w, s, topics, t1)?);
            assert_indexes_consistent(w, s);
            for tid in &of_t1 {
                assert_eq!(row(*tid)[2], Value::Null);
            }
            assert_eq!(row(kept)[2..], [Value::Id(t2), Value::Id(of_t1[0])]);
            // Le parent disparaît, puis le fil qui se référence lui-même.
            assert!(delete_row(w, s, th, of_t1[0])?);
            assert_eq!(row(kept)[3], Value::Null);
            assert!(delete_row(w, s, th, own)?);
            assert_indexes_consistent(w, s);
            // Une suppression défaite rend les colonnes et leurs index.
            let m = w.mark();
            assert!(delete_row(w, s, topics, t2)?);
            assert_eq!(row(kept)[2], Value::Null);
            w.rollback_to(m)?;
            assert_eq!(row(kept)[2], Value::Id(t2));
            assert_indexes_consistent(w, s);
            Ok(())
        })
        .unwrap();
    assert_indexes_consistent(&store.read().unwrap(), s);
}

#[tokio::test(flavor = "multi_thread")]
async fn cascade_becomes_set_null_and_back_without_a_migration() {
    let base = Base::new("set-null-migration");
    let (cascade, set_null) = (forum(CASCADE), forum(SET_NULL));
    let s = base.serve(&cascade).await.unwrap();
    let t1 = topic(s.port, "rust").await;
    let a = thread(s.port, "a", Some(t1), None).await;
    let b = thread(s.port, "b", Some(t1), None).await;
    s.stop().await;
    assert_eq!(base.recorded(&cascade), Some(OnDelete::Cascade));

    // Aucune ligne ne change de forme : rien à migrer, `lingot serve`
    // démarre avec la nouvelle source et note le nouveau comportement.
    let s = base.serve(&set_null).await.unwrap_or_else(|e| panic!("{e}"));
    s.stop().await;
    assert_eq!(base.recorded(&set_null), Some(OnDelete::SetNull));
    assert_eq!(base.migrate(&set_null), [""; 0]);
    let s = base.serve(&set_null).await.unwrap();
    op(s.port, "DELETE", &format!("/_test/topics/{t1}"), "").await;
    assert_eq!(threads(s.port).await, [(a, None, None), (b, None, None)]);
    let t2 = topic(s.port, "sql").await;
    let c = thread(s.port, "c", Some(t2), None).await;
    s.stop().await;

    // Retour à `cascade` : de même, et la suppression emporte de nouveau
    // les fils du sujet ; ceux qui n'en ont plus restent.
    assert_eq!(base.migrate(&cascade), [""; 0]);
    assert_eq!(base.recorded(&cascade), Some(OnDelete::Cascade));
    let s = base.serve(&cascade).await.unwrap();
    assert_eq!(rows_of(s.port, &format!("/_test/topics/{t2}/threads")).await, [c]);
    op(s.port, "DELETE", &format!("/_test/topics/{t2}"), "").await;
    assert_eq!(threads(s.port).await, [(a, None, None), (b, None, None)]);
    s.stop().await;

    // `restrict` se note aussi.
    let restrict = forum("references topics(id) on delete restrict");
    assert_eq!(base.migrate(&restrict), [""; 0]);
    assert_eq!(base.recorded(&restrict), Some(OnDelete::Restrict));

    // Un modèle enregistré avant que le comportement n'y figure se relit ;
    // la même source le complète au démarrage suivant.
    {
        let program = base.load(&restrict);
        let store = base.open(&program);
        let text = Model::of(&program.schema).to_text();
        let legacy: String = text
            .lines()
            .filter(|l| !l.starts_with("    on delete "))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_ne!(legacy, text);
        store
            .write(true, |w| w.put(TREE_META, b"schema:model", legacy.as_bytes()))
            .unwrap();
    }
    assert_eq!(base.recorded(&restrict), None);
    let s = base.serve(&restrict).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(threads(s.port).await.len(), 2);
    s.stop().await;
    assert_eq!(base.recorded(&restrict), Some(OnDelete::Restrict));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_not_null_cascade_becomes_set_null_by_dropping_not_null() {
    let base = Base::new("set-null-not-null");
    // Sur cette source, l'action exige le sujet.
    let strict = forum("not null references topics(id) on delete cascade")
        .replace("topic_id id = null, parent_id", "topic_id id, parent_id");
    let s = base.serve(&strict).await.unwrap();
    let t1 = topic(s.port, "rust").await;
    let a = thread(s.port, "a", Some(t1), None).await;
    s.stop().await;
    // La colonne doit d'abord pouvoir être nulle : c'est `not null` qui se
    // migre (les clés d'index d'une colonne nullable ont une autre forme),
    // pas le comportement à la suppression.
    let set_null = forum(SET_NULL);
    let e = base.serve(&set_null).await.err().unwrap();
    assert!(e.contains("drop not null threads.topic_id"), "{e}");
    assert_eq!(
        base.migrate(&set_null),
        ["drop not null threads.topic_id", "rebuild indexes of threads (1 row)"]
    );
    let s = base.serve(&set_null).await.unwrap();
    op(s.port, "DELETE", &format!("/_test/topics/{t1}"), "").await;
    assert_eq!(threads(s.port).await, [(a, None, None)]);
    s.stop().await;
}

// ---- 3. `starts_with(texte, préfixe)` ----

/// Des mots, parfois sans texte, rangés par langue.
const LEXICON: &str = "
table words (id id primary key, w text, lang text not null);

action add_word(lang text, w text = null) as
begin
  let id = insert into words (w, lang) values (:w, :lang) returning id;
  return :id as id;
end;
policy add_word: operator;
expose action add_word as post \"/_test/words\";

view find(q text) as
  select x.id from words x where starts_with(x.w, :q) order by x.w, x.id limit 100 scan (words);
policy find: public;
expose view find as get \"/api/find\" rows only;

view find_desc(q text) as
  select x.id from words x where starts_with(x.w, :q) order by x.w desc, x.id limit 100 scan (words);
policy find_desc: public;
expose view find_desc as get \"/api/find-desc\" rows only;

view find_in(lang text, q text) as
  select x.id from words x where x.lang = :lang and starts_with(x.w, :q) order by x.w, x.id limit 100;
policy find_in: public;
expose view find_in as get \"/api/find-in\" rows only;

view find_paged(lang text, q text) as
  select x.id from words x where x.lang = :lang and starts_with(x.w, :q) order by x.w, x.id page 3;
policy find_paged: public;
expose view find_paged as get \"/api/find-paged\";

view find_any(q text = null) as
  select x.id from words x where starts_with(x.w, coalesce(:q, '')) order by x.w, x.id limit 100 scan (words);
policy find_any: public;
expose view find_any as get \"/api/find-any\" rows only;

view find_maybe(q text = null) as
  select x.id from words x where starts_with(x.w, :q) order by x.w, x.id limit 100 scan (words);
policy find_maybe: public;
expose view find_maybe as get \"/api/find-maybe\" rows only;

view find_slow(q text) as
  select x.id from words x where starts_with(x.w || '', :q) order by x.w, x.id limit 100 scan (words);
policy find_slow: public;
expose view find_slow as get \"/api/find-slow\" rows only;

view flags(lang text, q text = null) as
  select x.id, starts_with(x.w, :q) as hit, starts_with(x.w, '') as any, starts_with(x.w, 'a') as a_word
  from words x where x.lang = :lang order by x.id limit 100;
policy flags: public;
expose view flags as get \"/api/flags\" rows only;

page \"/login\" () render \"login.html\";
";

/// Encode un texte pour une chaîne de requête.
fn pct(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

const MAX: char = '\u{10FFFF}';

#[tokio::test(flavor = "multi_thread")]
async fn starts_with_reads_exactly_the_matching_rows() {
    let base = Base::new("starts-with");
    let s = base.serve(LEXICON).await.unwrap_or_else(|e| panic!("{e}"));
    let port = s.port;
    let max = MAX.to_string();
    let texts: Vec<String> = [
        "a",
        "ab",
        "abc",
        "abd",
        "ac",
        "b",
        "A",
        "Ab",
        "aB",
        "é",
        "éa",
        "éb",
        "e",
        "ez",
        "f",
        "日本",
        "日本語",
        "日",
    ]
    .into_iter()
    .map(str::to_string)
    .chain([
        format!("a{max}"),
        format!("a{max}b"),
        format!("a{max}{max}"),
        max.clone(),
        format!("{max}a"),
        format!("{max}{max}"),
    ])
    .collect();
    // (id, texte, langue) ; chaque texte dans deux langues, et deux mots
    // sans texte.
    let mut words: Vec<(u64, Option<String>, &str)> = Vec::new();
    for lang in ["fr", "en"] {
        for t in &texts {
            let body = format!("{{\"lang\":\"{lang}\",\"w\":\"{t}\"}}");
            words.push((
                id_of(&op(port, "POST", "/_test/words", &body).await),
                Some(t.clone()),
                lang,
            ));
        }
        let body = format!("{{\"lang\":\"{lang}\"}}");
        words.push((id_of(&op(port, "POST", "/_test/words", &body).await), None, lang));
    }
    // Ce que la vue doit rendre : les mots qui commencent par `q`, dans
    // l'ordre des octets (celui de l'index), puis par `id`.
    let expected = |q: &str, lang: Option<&str>, desc: bool| -> Vec<u64> {
        let mut hits: Vec<(&String, u64)> = words
            .iter()
            .filter(|(_, _, l)| lang.is_none_or(|x| x == *l))
            .filter_map(|(id, w, _)| w.as_ref().filter(|w| w.starts_with(q)).map(|w| (w, *id)))
            .collect();
        hits.sort_by(|a, b| {
            let by_text = if desc { b.0.cmp(a.0) } else { a.0.cmp(b.0) };
            by_text.then(a.1.cmp(&b.1))
        });
        hits.into_iter().map(|h| h.1).collect()
    };
    let ids = |path: String| async move {
        let (status, body) = get(port, &path).await;
        assert_eq!(status, 200, "{path}: {body}");
        row_ids(&body)
    };
    let prefixes: Vec<String> = [
        "a",
        "ab",
        "abc",
        "abcd",
        "A",
        "Ab",
        "é",
        "éa",
        "e",
        "f",
        "g",
        "É",
        "日",
        "日本",
        "日本語!",
        "\u{e9}\u{301}",
    ]
    .into_iter()
    .map(str::to_string)
    .chain([
        format!("a{max}"),
        format!("a{max}{max}"),
        format!("a{max}{max}{max}"),
        max.clone(),
        format!("{max}{max}"),
        format!("{max}b"),
    ])
    .collect();
    for q in &prefixes {
        let e = pct(q);
        let want = expected(q, None, false);
        assert_eq!(ids(format!("/api/find?q={e}")).await, want, "{q:?}");
        assert_eq!(
            ids(format!("/api/find-desc?q={e}")).await,
            expected(q, None, true),
            "{q:?}"
        );
        assert_eq!(ids(format!("/api/find-any?q={e}")).await, want, "{q:?}");
        // Le simple test, sans l'index, rend la même chose.
        assert_eq!(ids(format!("/api/find-slow?q={e}")).await, want, "{q:?}");
        for lang in ["fr", "en", "de"] {
            let want = expected(q, Some(lang), false);
            assert_eq!(
                ids(format!("/api/find-in?lang={lang}&q={e}")).await,
                want,
                "{lang} {q:?}"
            );
            // Paginée : les mêmes lignes, page après page.
            let pages = pages_q(port, &format!("/api/find-paged?lang={lang}&q={e}")).await;
            assert_eq!(pages.concat(), want, "{lang} {q:?}");
            assert!(pages.iter().all(|p| p.len() <= 3), "{pages:?}");
        }
    }
    // Quelques résultats écrits en clair : la casse compte, un accent n'est
    // pas sa lettre nue, le plus grand caractère ne déborde pas sur `b`.
    let fr = |t: &str| {
        words
            .iter()
            .find(|w| w.1.as_deref() == Some(t) && w.2 == "fr")
            .unwrap()
            .0
    };
    assert_eq!(
        ids(format!("/api/find-in?lang=fr&q={}", pct("ab"))).await,
        [fr("ab"), fr("abc"), fr("abd")]
    );
    assert_eq!(
        ids(format!("/api/find-in?lang=fr&q={}", pct("é"))).await,
        [fr("é"), fr("éa"), fr("éb")]
    );
    assert_eq!(ids("/api/find-in?lang=fr&q=e".to_string()).await, [fr("e"), fr("ez")]);
    assert_eq!(ids("/api/find-in?lang=fr&q=A".to_string()).await, [fr("A"), fr("Ab")]);
    let amax = format!("a{max}");
    assert_eq!(
        ids(format!("/api/find-in?lang=fr&q={}", pct(&amax))).await,
        [fr(&amax), fr(&format!("a{max}b")), fr(&format!("a{max}{max}"))]
    );
    assert_eq!(
        ids(format!("/api/find-in?lang=fr&q={}", pct(&max))).await,
        [fr(&max), fr(&format!("{max}a")), fr(&format!("{max}{max}"))]
    );

    // Préfixe vide : tout texte non nul, jamais un mot sans texte.
    let all = expected("", None, false);
    assert_eq!(all.len(), 2 * texts.len());
    assert_eq!(ids("/api/find-any".to_string()).await, all);
    // Préfixe nul (un paramètre vide ou absent vaut `null`) : aucune ligne.
    for path in ["/api/find-maybe", "/api/find-maybe?q="] {
        assert_eq!(get(port, path).await, (200, "{\"rows\":[]}".to_string()), "{path}");
    }

    // En projection : vrai, faux, ou `null` dès qu'un côté est nul.
    let (_, body) = get(port, &format!("/api/flags?lang=fr&q={}", pct("ab"))).await;
    let null_word = words.iter().find(|w| w.1.is_none() && w.2 == "fr").unwrap().0;
    for (t, hit, a_word) in [
        ("ab", true, true),
        ("abc", true, true),
        ("a", false, true),
        ("b", false, false),
    ] {
        let row = format!("{{\"id\":{},\"hit\":{hit},\"any\":true,\"a_word\":{a_word}}}", fr(t));
        assert!(body.contains(&row), "{row}: {body}");
    }
    let row = format!("{{\"id\":{null_word},\"hit\":null,\"any\":null,\"a_word\":null}}");
    assert!(body.contains(&row), "{row}: {body}");
    let (_, body) = get(port, "/api/flags?lang=fr").await;
    let row = format!("{{\"id\":{},\"hit\":null,\"any\":true,\"a_word\":true}}", fr("ab"));
    assert!(body.contains(&row), "{row}: {body}");
    s.stop().await;
}

/// Comme `pages`, pour un chemin qui porte déjà une chaîne de requête.
async fn pages_q(port: u16, path: &str) -> Vec<Vec<u64>> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let url = match &cursor {
            Some(c) => format!("{path}&cursor={c}"),
            None => path.to_string(),
        };
        let (status, body) = get(port, &url).await;
        assert_eq!(status, 200, "{url}: {body}");
        out.push(row_ids(&body));
        cursor = next_cursor(&body);
        if cursor.is_none() {
            return out;
        }
        assert!(out.len() < 50, "the cursor loops: {out:?}");
    }
}

/// Une ligne qui se référence elle-même en `cascade`, ou deux lignes qui se
/// référencent l'une l'autre, se suppriment sans relancer leur propre
/// suppression (la récursion ne finissait pas).
#[test]
fn a_cascade_through_a_cycle_ends() {
    let base = Base::new("cascade-cycle");
    let program = base.load(
        "table nodes (id id primary key, name text not null, parent_id id references nodes(id) on delete cascade);",
    );
    let store = base.open(&program);
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let s = &program.schema;
    let n = s.table("nodes").unwrap();
    store
        .write(true, |w| -> Result<(), WriteError> {
            let node = |name: &str| insert_row(w, s, n, &mut [Value::Null, Value::text(name), Value::Null], false);
            let link = |id: u64, parent: u64| {
                let mut buf = Vec::new();
                assert!(w.get(s.tables[n].tree, &id.to_be_bytes(), &mut buf).unwrap());
                let old = s.tables[n].layout.decode(&buf, id);
                let mut new = old.clone();
                new[2] = Value::Id(parent);
                update_row(w, s, n, id, &old, &new)
            };
            let count = || {
                let mut c = 0;
                w.scan(s.tables[n].tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
                    c += 1;
                    Ok(true)
                })
                .unwrap();
                c
            };
            let own = node("own")?.unwrap();
            link(own, own)?;
            let (a, b, leaf, other) = (
                node("a")?.unwrap(),
                node("b")?.unwrap(),
                node("leaf")?.unwrap(),
                node("other")?.unwrap(),
            );
            link(a, b)?;
            link(b, a)?;
            link(leaf, a)?;
            assert!(delete_row(w, s, n, own)?);
            assert_eq!(count(), 4);
            assert_indexes_consistent(w, s);
            assert!(delete_row(w, s, n, a)?);
            assert_eq!(count(), 1);
            assert!(!delete_row(w, s, n, b)?);
            assert_indexes_consistent(w, s);
            // Une chaîne droite de 30 000 lignes : la pile ne s'y enfonce pas.
            let mut last = other;
            for _ in 0..30_000 {
                let next = node("link")?.unwrap();
                link(next, last)?;
                last = next;
            }
            assert!(delete_row(w, s, n, other)?);
            assert_eq!(count(), 0);
            assert_indexes_consistent(w, s);
            // Au-delà du plafond de lignes dépendantes : refus.
            let root = node("root")?.unwrap();
            for _ in 0..=lingot_store::rows::CASCADE_MAX {
                let c = node("c")?.unwrap();
                link(c, root)?;
            }
            assert_eq!(delete_row(w, s, n, root), Err(WriteError::TooCostly));
            Ok(())
        })
        .unwrap();
}

/// Un texte trié de 5 000 caractères en fin de page : son curseur, long
/// d'autant, est accepté et la liste se lit jusqu'au bout (il était refusé
/// au-delà de 4 096 caractères, et la liste s'arrêtait là pour tous).
#[tokio::test]
async fn a_cursor_after_a_long_text_still_pages() {
    let base = Base::new("long-cursor");
    let s = base.serve(LEXICON).await.unwrap_or_else(|e| panic!("{e}"));
    let port = s.port;
    let mut ids = Vec::new();
    for n in 0..9 {
        let w = format!("k{}{n}", "x".repeat(5_000));
        let body = format!("{{\"lang\":\"zz\",\"w\":\"{w}\"}}");
        ids.push(id_of(&op(port, "POST", "/_test/words", &body).await));
    }
    let got = pages_q(port, "/api/find-paged?lang=zz&q=k").await;
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(got.concat(), ids);
    s.server.abort();
}
