//! Le direct ciblé, de bout en bout sur un vrai serveur : un flux
//! `GET /_lingot/live?page=<chemin>` n'est prévenu que des écritures dans les
//! tables que sa page lit, à un rythme borné, sans jamais perdre le dernier
//! signal.
//!
//! Les écritures passent par le fil d'écriture (`call`), comme le ferait une
//! requête ; les flux sont de vraies connexions HTTP. Un « navigateur »
//! (`Tab`) relit la page à chaque signal, comme le script servi par Lingot.

use lingot_exec::{AuthInput, ExecError};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::live::QUIET;
use lingot_web::writer::{Write, Written};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Application ----

const TOML: &str = "name = \"live\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/live.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SECRET: &str = "s3cret-de-test";

/// La page des mentions, que le rechargement d'un test fait lire ailleurs.
const LIKES_PAGE: &str = "page \"/likes\" () load l = like_list() render \"list.html\";";

const SOURCE: &str = "
table authors (id id primary key, name text not null);
table posts (id id primary key, author id references authors(id) on delete set null, body text not null);
table comments (id id primary key, post_id id not null references posts(id) on delete cascade, body text not null);
table likes (id id primary key, n int not null, unique (n));
table settings (id id primary key, k text not null);
table members (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table follows (id id primary key, follower int not null, followee id not null, unique (followee, follower));
table feed (
  id id primary key,
  owner int not null,
  post_id id not null references posts(id) on delete cascade,
  unique (owner, post_id)
);
predicate is_member() as exists (select 1 from members m where m.user_id = session.user_id);

action add_author(name text) as
begin
  let id = insert into authors (name) values (:name) returning id;
  return :id as id;
end;
policy add_author: operator;

action add_post(author id = null) as
begin
  let id = insert into posts (author, body) values (:author, 'hello') returning id;
  return :id as id;
end;
policy add_post: operator;

action add_comment(post_id id) as
begin
  insert into comments (post_id, body) values (:post_id, 'first');
end;
policy add_comment: operator;

action del_post(id id) as
begin
  delete from posts where id = :id;
end;
policy del_post: operator;

action del_author(id id) as
begin
  delete from authors where id = :id;
end;
policy del_author: operator;

action like(n int) as
begin
  insert into likes (n) values (:n) on conflict do nothing;
end;
policy like: operator;

action relike(id id) as
begin
  update likes set n = 0 - n where id = :id;
end;
policy relike: operator;

action refused(n int) as
begin
  insert into likes (n) values (:n);
  check :n < 0 else 'refused';
end;
policy refused: operator;

action add_setting(k text) as
begin
  insert into settings (k) values (:k);
end;
policy add_setting: operator;

action add_member(user id) as
begin
  insert into members (user_id) values (:user);
end;
policy add_member: operator;

action drop_member(user id) as
begin
  delete from members where user_id = :user;
end;
policy drop_member: operator;

action seed_follows(who id, base int) as
begin
  insert into follows (follower, followee) select :base + g.value, :who from generate_series(1, 1000) g;
end;
policy seed_follows: operator;

action publish(who id) as
begin
  let post_id = insert into posts (body) values ('fan-out') returning id;
  insert into feed (owner, post_id)
    select f.follower, :post_id from follows f where f.followee = :who
    on conflict do nothing
    in batches;
  return :post_id as id;
end;
policy publish: operator;

view post_list() as select p.id, p.body as name from posts p order by p.id limit 100 scan (posts);
policy post_list: public;
view author_list() as select a.id, a.name from authors a order by a.id limit 100 scan (authors);
policy author_list: public;
view comment_list() as select c.id, c.body as name from comments c order by c.id limit 100 scan (comments);
policy comment_list: public;
view like_list() as select l.id, l.n as name from likes l order by l.id limit 100 scan (likes);
policy like_list: public;
view secret() as select s.id, s.k as name from settings s order by s.id limit 100 scan (settings);
policy secret: is_member();
view feed_of(owner int) as select f.id, f.post_id as name from feed f where f.owner = :owner order by f.post_id limit 5;
policy feed_of: public;

page \"/posts\" () load l = post_list() render \"list.html\";
page \"/authors\" () load l = author_list() render \"list.html\";
page \"/comments\" () load l = comment_list() render \"list.html\";
page \"/likes\" () load l = like_list() render \"list.html\";
page \"/secret\" () load l = secret() render \"list.html\";
page \"/feed/{owner}\" (owner int) load l = feed_of(owner => :owner) render \"list.html\";
page \"/login\" () render \"login.html\";
";

fn write_app(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-live-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    assert!(SOURCE.contains(LIKES_PAGE));
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    std::fs::write(
        dir.join("templates/list.html"),
        "<ul lingot-live>{{#each l.rows as x}}<li>{{x.name}}</li>{{/each}}</ul>",
    )
    .unwrap();
    dir
}

struct Served {
    port: u16,
    app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn open(dir: &Path) -> Arc<App> {
    let program = lingot_web::load_program(dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    // Mode `dev` : la source se recharge.
    App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap()
}

async fn start(name: &str) -> Served {
    let dir = write_app(name);
    let app = open(&dir);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

// ---- Outils ----

/// Une écriture par le fil d'écriture ; rend ce qu'il en dit.
async fn write(app: &Arc<App>, write: Write) -> Result<Written, ExecError> {
    app.writer.send(app.live().program.clone(), write).await
}

async fn try_call(app: &Arc<App>, name: &str, params: Vec<Value>) -> Result<Written, ExecError> {
    let program = app.live().program.clone();
    let action = program.action(name).unwrap_or_else(|| panic!("no action {name}"));
    let action = Write::Action {
        action,
        params,
        user: None,
        operator: true,
        auth: AuthInput::default(),
        then: None,
    };
    app.writer.send(program, action).await
}

/// Exécute une action comme l'opérateur.
async fn call(app: &Arc<App>, name: &str, params: Vec<Value>) -> Written {
    try_call(app, name, params)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn id_of(w: &Written) -> u64 {
    match w.values[0] {
        Value::Id(n) => n,
        ref other => panic!("not an id: {other:?}"),
    }
}

/// Les tables écrites, par leur nom, dans l'ordre du schéma.
fn tables(app: &App, w: &Written) -> Vec<String> {
    let program = app.live().program.clone();
    w.tables
        .iter()
        .map(|&t| program.schema.tables[t].name.clone())
        .collect()
}

async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

/// Un flux du direct ouvert pour une page.
struct Stream {
    tcp: tokio::net::TcpStream,
    seen: String,
}

impl Stream {
    /// `query` : `?page=%2Fposts`. `cookie` : la session du visiteur.
    async fn open(port: u16, query: &str, cookie: Option<&str>) -> Stream {
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let cookie = cookie.map_or(String::new(), |c| format!("cookie: {c}\r\n"));
        tcp.write_all(
            format!("GET /_lingot/live{query} HTTP/1.1\r\nhost: localhost:{port}\r\n{cookie}\r\n").as_bytes(),
        )
        .await
        .unwrap();
        let mut s = Stream {
            tcp,
            seen: String::new(),
        };
        let began = Instant::now();
        while !s.seen.contains("retry: 2000") {
            assert!(began.elapsed() < Duration::from_secs(5), "no stream: {:?}", s.seen);
            s.read(Duration::from_millis(50)).await;
        }
        assert!(s.seen.to_lowercase().contains("content-type: text/event-stream"));
        s
    }

    /// Le flux de la page servie à `path`.
    async fn of(port: u16, path: &str) -> Stream {
        Stream::open(port, &format!("?page={}", path.replace('/', "%2F")), None).await
    }

    /// Le flux de la page servie à `path`, pour le visiteur de cette session.
    async fn of_user(port: u16, path: &str, cookie: &str) -> Stream {
        Stream::open(port, &format!("?page={}", path.replace('/', "%2F")), Some(cookie)).await
    }

    /// Lit ce qui arrive pendant `d` au plus ; rend dès qu'un morceau est lu.
    async fn read(&mut self, d: Duration) {
        let mut buf = [0u8; 1024];
        if let Ok(n) = tokio::time::timeout(d, self.tcp.read(&mut buf)).await {
            let n = n.unwrap();
            assert!(n > 0, "closed: {:?}", self.seen);
            self.seen.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    }

    /// Signaux reçus depuis l'ouverture.
    fn signals(&self) -> usize {
        self.seen.matches("data: 1").count()
    }

    /// Écoute pendant `d` ; rend le nombre de signaux reçus depuis l'ouverture.
    async fn listen(&mut self, d: Duration) -> usize {
        let until = Instant::now() + d;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            self.read(left).await;
        }
        self.signals()
    }

    /// Attend le `n`-ième signal.
    async fn wait(&mut self, n: usize) {
        let began = Instant::now();
        while self.signals() < n {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "signal {n} never came: {:?}",
                self.seen
            );
            self.read(Duration::from_millis(100)).await;
        }
    }
}

/// Un onglet : relit sa page à chaque signal, comme le script du direct.
struct Tab {
    stream: Stream,
    port: u16,
    path: String,
    /// Relectures faites.
    reads: usize,
    /// Dernier corps lu.
    body: String,
    /// Instant du dernier signal reçu.
    last: Option<Instant>,
}

impl Tab {
    async fn open(port: u16, path: &str) -> Tab {
        Tab {
            stream: Stream::of(port, path).await,
            port,
            path: path.to_string(),
            reads: 0,
            body: String::new(),
            last: None,
        }
    }

    /// Vit pendant `d` : relit la page à chaque signal reçu.
    async fn run(&mut self, d: Duration) {
        let until = Instant::now() + d;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            self.stream.read(left).await;
            if self.stream.signals() > self.reads {
                self.reads = self.stream.signals();
                self.last = Some(Instant::now());
                let (status, body) = get(self.port, &self.path, &[("x-lingot-live", "1")]).await;
                assert_eq!(status, 200, "{body}");
                self.body = body;
            }
        }
    }

    fn items(&self) -> usize {
        self.body.matches("<li>").count()
    }
}

/// Assez pour qu'un signal levé arrive, trop peu pour le délai du direct.
const SOON: Duration = Duration::from_millis(400);
/// Le délai du direct, et de quoi laisser arriver le signal retenu.
const AFTER_QUIET: Duration = Duration::from_millis(QUIET.as_millis() as u64 + 500);

// ---- 1. Les tables écrites, relevées dans la transaction ----

#[tokio::test(flavor = "multi_thread")]
async fn the_writer_reports_the_tables_really_written() {
    let app = open(&write_app("written"));
    let none: [&str; 0] = [];
    let author = call(&app, "add_author", vec![Value::text("ana")]).await;
    assert_eq!(tables(&app, &author), ["authors"]);
    let author = id_of(&author);
    let post = call(&app, "add_post", vec![Value::Id(author)]).await;
    assert_eq!(tables(&app, &post), ["posts"]);
    let post = id_of(&post);
    let w = call(&app, "add_comment", vec![Value::Id(post)]).await;
    assert_eq!(tables(&app, &w), ["comments"]);
    let bare = id_of(&call(&app, "add_post", vec![Value::Null]).await);

    // Action sans ligne touchée : `update` et `delete` dont le `where` ne
    // trouve rien, insertion ignorée par `on conflict do nothing`.
    let w = call(&app, "relike", vec![Value::Id(999)]).await;
    assert_eq!(tables(&app, &w), none);
    let w = call(&app, "del_post", vec![Value::Id(999)]).await;
    assert_eq!(tables(&app, &w), none);
    let w = call(&app, "like", vec![Value::Int(1)]).await;
    assert_eq!(tables(&app, &w), ["likes"]);
    let w = call(&app, "like", vec![Value::Int(1)]).await;
    assert_eq!(tables(&app, &w), none);
    // Action refusée après avoir écrit : défaite, rien.
    assert!(try_call(&app, "refused", vec![Value::Int(5)]).await.is_err());
    let w = call(&app, "like", vec![Value::Int(1)]).await;
    assert_eq!(tables(&app, &w), none, "the refused write left nothing behind");

    // Suppression sans dépendance : la seule table de la ligne.
    let w = call(&app, "del_post", vec![Value::Id(bare)]).await;
    assert_eq!(tables(&app, &w), ["posts"]);
    // `set null` : la table enfant est écrite.
    let w = call(&app, "del_author", vec![Value::Id(author)]).await;
    assert_eq!(tables(&app, &w), ["authors", "posts"]);
    // Cascade : la table enfant est écrite.
    let w = call(&app, "del_post", vec![Value::Id(post)]).await;
    assert_eq!(tables(&app, &w), ["posts", "comments"]);

    // `auth_signup` écrit `auth_user` ; une session, un jeton : aucune table.
    let signup = Write::Signup {
        email: "ana@example.org".into(),
        hash: "x".into(),
    };
    let w = write(&app, signup).await.unwrap();
    assert_eq!(tables(&app, &w), ["auth_user"]);
    let session = w.session.clone().unwrap();
    let w = write(&app, Write::OpenSession { user: 1 }).await.unwrap();
    assert_eq!(tables(&app, &w), none);
    let close = Write::CloseSession {
        token: session,
        user: Some(1),
    };
    let w = write(&app, close).await.unwrap();
    assert_eq!(tables(&app, &w), none);
    // Une session fermée : aucune table, mais le compte est nommé.
    assert_eq!(w.signed_out, [1]);
    let token = Write::CreateToken {
        user: 1,
        label: "ci".into(),
    };
    let w = write(&app, token).await.unwrap();
    assert_eq!(tables(&app, &w), none);
    // L'heure de la source : aucune table, mais tout le monde est prévenu.
    let w = write(&app, Write::ClockSet { at: None }).await.unwrap();
    assert!(w.everything && w.tables.is_empty());

    // Une diffusion par lots : le message dans l'action, le fil dans ses lots.
    call(&app, "seed_follows", vec![Value::Id(7), Value::Int(0)]).await;
    call(&app, "seed_follows", vec![Value::Id(7), Value::Int(1000)]).await;
    let w = call(&app, "publish", vec![Value::Id(7)]).await;
    assert_eq!(tables(&app, &w), ["posts", "feed"]);
    let job = lingot_exec::batches::recent(&app.store.read().unwrap(), 10).unwrap()[0].id;
    let w = write(&app, Write::Batch { id: job }).await.unwrap();
    assert_eq!(tables(&app, &w), ["feed"]);
}

// ---- 2. Deux pages, deux tables ----

#[tokio::test(flavor = "multi_thread")]
async fn a_write_tells_only_the_pages_that_read_its_table() {
    let s = start("two-pages").await;
    let (port, app) = (s.port, &s.app);
    let mut posts = Stream::of(port, "/posts").await;
    let mut likes = Stream::of(port, "/likes").await;
    // Sans page, ou pour un chemin qui n'est pas une page : plus de flux
    // « toute écriture » (rapport n° 24). Ce serveur est en mode `dev` : le
    // flux s'ouvre, et ne reçoit que les rechargements.
    let mut bare = Stream::open(port, "", None).await;
    let mut lost = Stream::of(port, "/nope").await;

    call(app, "like", vec![Value::Int(1)]).await;
    likes.wait(1).await;
    assert_eq!(posts.listen(SOON).await, 0, "{:?}", posts.seen);

    call(app, "add_post", vec![Value::Null]).await;
    posts.wait(1).await;
    assert_eq!(likes.listen(AFTER_QUIET).await, 1, "{:?}", likes.seen);

    // Une action qui ne touche aucune ligne ne prévient personne.
    call(app, "relike", vec![Value::Id(999)]).await;
    call(app, "like", vec![Value::Int(1)]).await;
    assert_eq!((likes.listen(AFTER_QUIET).await, posts.listen(SOON).await), (1, 1));
    // Ni un compte créé, ni une session ouverte : ces pages ne lisent pas
    // `auth_user`.
    let signup = Write::Signup {
        email: "ana@example.org".into(),
        hash: "x".into(),
    };
    write(app, signup).await.unwrap();
    write(app, Write::OpenSession { user: 1 }).await.unwrap();
    assert_eq!((likes.listen(AFTER_QUIET).await, posts.listen(SOON).await), (1, 1));
    assert_eq!((bare.listen(SOON).await, lost.listen(SOON).await), (0, 0));
}

// ---- 3. Cascade et `set null` ----

#[tokio::test(flavor = "multi_thread")]
async fn a_cascade_tells_the_page_of_the_child_table() {
    let s = start("cascade").await;
    let (port, app) = (s.port, &s.app);
    let author = id_of(&call(app, "add_author", vec![Value::text("ana")]).await);
    let post = id_of(&call(app, "add_post", vec![Value::Id(author)]).await);
    call(app, "add_comment", vec![Value::Id(post)]).await;
    let bare = id_of(&call(app, "add_post", vec![Value::Null]).await);
    let kept = id_of(&call(app, "add_post", vec![Value::Id(author)]).await);

    let mut comments = Stream::of(port, "/comments").await;
    let mut posts = Stream::of(port, "/posts").await;
    let mut authors = Stream::of(port, "/authors").await;
    let mut likes = Stream::of(port, "/likes").await;

    // Un message sans commentaire : la page des commentaires n'a rien à relire.
    call(app, "del_post", vec![Value::Id(bare)]).await;
    posts.wait(1).await;
    assert_eq!(comments.listen(SOON).await, 0, "{:?}", comments.seen);
    // Un message commenté : ses commentaires partent en cascade.
    call(app, "del_post", vec![Value::Id(post)]).await;
    comments.wait(1).await;
    posts.wait(2).await;
    let (_, body) = get(port, "/comments", &[]).await;
    assert!(!body.contains("<li>"), "{body}");

    // `set null` : supprimer l'auteur récrit le message qui reste.
    assert_eq!(authors.listen(SOON).await, 0);
    call(app, "del_author", vec![Value::Id(author)]).await;
    authors.wait(1).await;
    posts.wait(3).await;
    let _ = kept;
    assert_eq!(comments.listen(AFTER_QUIET).await, 1, "{:?}", comments.seen);
    assert_eq!(likes.listen(SOON).await, 0, "{:?}", likes.seen);
}

// ---- 4. Une page que seule sa règle d'accès relie à la table écrite ----

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_told_when_the_table_of_its_access_rule_changes() {
    let s = start("rule").await;
    let (port, app) = (s.port, &s.app);
    let signup = Write::Signup {
        email: "ana@example.org".into(),
        hash: "x".into(),
    };
    let session = write(app, signup).await.unwrap().session.unwrap();
    let cookie = format!("lingot_session={session}");
    call(app, "add_setting", vec![Value::text("k")]).await;
    call(app, "add_member", vec![Value::Id(1)]).await;
    let (status, body) = get(port, "/secret", &[("cookie", &cookie)]).await;
    assert_eq!((status, body.contains("<li>k</li>")), (200, true), "{body}");

    // La requête de la vue ne lit que `settings` ; sa règle lit `members`.
    // La page exige une session : son flux aussi.
    let mut secret = Stream::of_user(port, "/secret", &cookie).await;
    let mut posts = Stream::of(port, "/posts").await;
    call(app, "drop_member", vec![Value::Id(1)]).await;
    secret.wait(1).await;
    // La relecture ne montre plus rien : le droit retiré ne reste pas affiché.
    let (status, body) = get(port, "/secret", &[("cookie", &cookie), ("x-lingot-live", "1")]).await;
    assert!(status != 200 && !body.contains("<li>k</li>"), "{status} {body}");
    // La table que la requête lit prévient toujours.
    call(app, "add_setting", vec![Value::text("k2")]).await;
    secret.wait(2).await;
    // La page dépend de l'appelant, mais ne lit pas `auth_user` : le compte
    // créé par un autre ne la prévient pas (rapport n° 24).
    let signup = Write::Signup {
        email: "bob@example.org".into(),
        hash: "x".into(),
    };
    write(app, signup).await.unwrap();
    assert_eq!(secret.listen(AFTER_QUIET).await, 2, "{:?}", secret.seen);
    assert_eq!(posts.listen(SOON).await, 0, "{:?}", posts.seen);
}

// ---- 5. Rafale : nombre de signaux borné, le dernier jamais perdu ----

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_of_50_writes_makes_few_signals_and_the_last_one_is_not_lost() {
    let s = start("burst").await;
    let (port, app) = (s.port, s.app.clone());
    let mut tab = Tab::open(port, "/likes").await;
    let mut posts = Stream::of(port, "/posts").await;
    let began = Instant::now();
    let burst = tokio::spawn(async move {
        for n in 1..=50 {
            call(&app, "like", vec![Value::Int(n)]).await;
        }
        // L'instant où la dernière écriture est validée et répondue.
        Instant::now()
    });
    // L'onglet vit pendant la rafale, puis le temps du délai.
    while !burst.is_finished() {
        tab.run(Duration::from_millis(20)).await;
    }
    let last_write = burst.await.unwrap();
    let lasted = last_write - began;
    tab.run(AFTER_QUIET).await;
    // Borné : un signal d'entrée, puis un par délai au plus.
    let most = 2 + (lasted.as_millis() / QUIET.as_millis()) as usize;
    assert!(
        (1..=most).contains(&tab.reads),
        "{} signals for a burst of {lasted:?}",
        tab.reads
    );
    // Le dernier signal suit la dernière écriture : la page voit l'état final.
    assert_eq!(tab.items(), 50, "{}", tab.body);
    // Plus rien ensuite : pas de signal en retard, pas de relecture de trop.
    let reads = tab.reads;
    tab.run(AFTER_QUIET).await;
    assert_eq!(tab.reads, reads);
    assert_eq!(posts.listen(SOON).await, 0, "{:?}", posts.seen);
}

// ---- 6. Lots (`in batches`) : nombre de signaux borné, état final vu ----

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fan_out_in_batches_makes_few_signals_and_the_final_state_is_seen() {
    let s = start("batches").await;
    let (port, app) = (s.port, &s.app);
    const FOLLOWERS: i64 = 8_000;
    for k in 0..FOLLOWERS / 1000 {
        call(app, "seed_follows", vec![Value::Id(7), Value::Int(k * 1000)]).await;
    }
    // Le dernier abonné servi : son fil ne reçoit le message qu'au dernier lot.
    let mut tab = Tab::open(port, &format!("/feed/{FOLLOWERS}")).await;
    let mut likes = Stream::of(port, "/likes").await;
    let mut posts = Stream::of(port, "/posts").await;
    let began = Instant::now();
    let post = id_of(&call(app, "publish", vec![Value::Id(7)]).await);
    let pending = |app: &App| lingot_exec::batches::pending(&app.store.read().unwrap()).unwrap();
    while pending(app) > 0 {
        assert!(began.elapsed() < Duration::from_secs(60), "batch jobs still pending");
        tab.run(Duration::from_millis(10)).await;
    }
    let lasted = began.elapsed();
    tab.run(AFTER_QUIET).await;
    let job = &lingot_exec::batches::recent(&app.store.read().unwrap(), 10).unwrap()[0];
    assert!(job.batches >= 4, "{} batches", job.batches);
    let most = 2 + (lasted.as_millis() / QUIET.as_millis()) as usize;
    assert!(
        (1..=most).contains(&tab.reads),
        "{} signals for {} batches in {lasted:?}",
        tab.reads,
        job.batches
    );
    // L'état final : le message est dans le fil du dernier abonné.
    assert_eq!(tab.body.matches(&format!("<li>{post}</li>")).count(), 1, "{}", tab.body);
    // La page des messages : une fois, pour le message ; celle des mentions : jamais.
    assert_eq!(posts.listen(SOON).await, 1, "{:?}", posts.seen);
    assert_eq!(likes.listen(SOON).await, 0, "{:?}", likes.seen);
}

// ---- 7. Rechargement de la source (`dev`) ----

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_follows_its_page_through_a_reload() {
    let s = start("reload").await;
    let (port, app) = (s.port, &s.app);
    let mut likes = Stream::of(port, "/likes").await;
    let mut posts = Stream::of(port, "/posts").await;
    call(app, "like", vec![Value::Int(1)]).await;
    likes.wait(1).await;
    likes.listen(AFTER_QUIET).await;

    // La page `/likes` lit maintenant les messages, plus les mentions.
    let changed = SOURCE.replace(LIKES_PAGE, &LIKES_PAGE.replace("like_list()", "post_list()"));
    std::fs::write(s.dir.join("app.lingot"), changed).unwrap();
    lingot_web::reload(app, &s.dir).unwrap();
    // Le rechargement prévient tout le monde.
    likes.wait(2).await;
    posts.wait(1).await;
    likes.listen(AFTER_QUIET).await;
    let told = likes.signals();

    // Le flux ouvert avant le rechargement suit les nouvelles tables de sa
    // page : il n'est pas muet pour `posts`, et ne l'est plus à tort...
    call(app, "add_post", vec![Value::Null]).await;
    likes.wait(told + 1).await;
    let (_, body) = get(port, "/likes", &[]).await;
    assert!(body.contains("<li>hello</li>"), "{body}");
    likes.listen(AFTER_QUIET).await;
    // ... ni prévenu pour la table qu'elle ne lit plus.
    let told = likes.signals();
    call(app, "like", vec![Value::Int(2)]).await;
    assert_eq!(likes.listen(AFTER_QUIET).await, told, "{:?}", likes.seen);

    // Une table née du rechargement, lue par une page née avec elle.
    let more = "table pins (id id primary key, n int not null);
action pin(n int) as begin insert into pins (n) values (:n); end;
policy pin: operator;
view pin_list() as select p.id, p.n as name from pins p order by p.id limit 100 scan (pins);
policy pin_list: public;
page \"/pins\" () load l = pin_list() render \"list.html\";
";
    // Ouvert avant que la page existe (mode `dev`) : aucune écriture, puis
    // les tables de la page.
    let mut pins = Stream::of(port, "/pins").await;
    call(app, "like", vec![Value::Int(9)]).await;
    assert_eq!(pins.listen(SOON).await, 0, "{:?}", pins.seen);
    std::fs::write(s.dir.join("app.lingot"), format!("{SOURCE}{more}")).unwrap();
    lingot_web::reload(app, &s.dir).unwrap();
    pins.wait(1).await;
    pins.listen(AFTER_QUIET).await;
    let told = pins.signals();
    call(app, "like", vec![Value::Int(3)]).await;
    assert_eq!(pins.listen(SOON).await, told, "{:?}", pins.seen);
    call(app, "pin", vec![Value::Int(1)]).await;
    pins.wait(told + 1).await;
}
