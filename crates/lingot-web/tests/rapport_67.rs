//! Rapport n° 67 (13 décembre 2026), de bout en bout.
//!
//! M2 : l'attaque du rapport (un compte s'inscrit dans `client_id` sous
//! `unscoped`, puis se met dans `staff_id` par cette colonne) ne se sert
//! plus : la source est refusée à la vérification, avant tout serveur.
//!
//! m2, m3, m4 : une colonne `text` déclarée sous 1 Mio ouvre le corps de la
//! requête ; à la limite + 1, la réponse du mode `dev` nomme la colonne et
//! `max_bytes` (servie, elle ne rend que le code) ; un texte calculé dans la
//! valeur écrite suit la limite de la colonne, un `let` reste à 64 Kio et
//! le dit.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
}

async fn post(port: u16, path: &str, body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    // Le serveur peut refuser avant d'avoir tout lu.
    let _ = s.write_all(body.as_bytes()).await;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    let text = String::from_utf8_lossy(&raw).to_string();
    let head = text.split("\r\n\r\n").next().unwrap_or("");
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0),
        head: lowered.join("\n"),
    }
}

const TOML: &str = "name = \"r67\"\n[server]\nport = 8080\n[data]\npath = \"data/a.redb\"\n";

const DOCS: &str = "
table docs (
  id id primary key,
  title text not null,
  mid text max_bytes 262144,
  plain text
);
action put_mid(title text, mid text) as begin insert into docs (title, mid) values (:title, :mid); end;
policy put_mid: public;
expose action put_mid as post \"/api/mid\";
action put_trim(title text, mid text) as begin insert into docs (title, mid) values (:title, trim(:mid) || '!'); end;
policy put_trim: public;
expose action put_trim as post \"/api/trim\";
action put_plain(title text, plain text) as begin insert into docs (title, plain) values (:title, :plain); end;
policy put_plain: public;
expose action put_plain as post \"/api/plain\";
action put_let(title text, plain text) as begin
  let b = :plain || :plain;
  insert into docs (title, plain) values (:title, :b);
end;
policy put_let: public;
expose action put_let as post \"/api/let\";
";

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

fn dir_of(name: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-r67-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    dir
}

async fn start(name: &str, src: &str, dev: bool) -> Served {
    let dir = dir_of(name, src);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, dev).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

fn doc(field: &str, bytes: usize) -> String {
    format!("{{\"title\":\"t\",\"{field}\":\"{}\"}}", "a".repeat(bytes))
}

#[test]
fn the_attack_of_the_report_does_not_reach_a_server() {
    // `essais/testeur-67/v/d3` : avant, `lingot check` rendait `ok` et, à
    // l'exécution, `client2` prenait le dossier de `staff` (l'ancien
    // référent recevait 403). La source ne se charge plus.
    let src = "
table cases (
  id id primary key,
  staff_id id references auth_user(id) on delete set null,
  client_id id references auth_user(id) on delete set null,
  title text not null
);
predicate manages(case_id id) as exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action rename_case(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy rename_case: manages(:case_id);
action claim(case_id id) as begin update cases set client_id = session.user_id where id = :case_id; end;
policy claim: authenticated unscoped (cases);
action promote() as begin update cases set staff_id = session.user_id where client_id = session.user_id; end;
policy promote: authenticated;
expose action rename_case as post \"/api/rename\";
expose action claim as post \"/api/claim\";
expose action promote as post \"/api/promote\";
";
    let dir = dir_of("attack", src);
    let Err(refused) = lingot_web::load_program(&dir) else {
        panic!("the source is refused")
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        refused.contains("error[E0305]: action `promote` updates rows of `cases`"),
        "{refused}"
    );
    assert!(
        refused.contains("action `claim`") && refused.contains("`unscoped (cases)`"),
        "{refused}"
    );
    assert_eq!(refused.matches("error[").count(), 1, "{refused}");
    // Sans `promote`, la même application se charge : `claim` reste une
    // dérogation déclarée, `staff_id` une preuve.
    let without = src
        .lines()
        .filter(|l| !l.contains("promote"))
        .collect::<Vec<_>>()
        .join("\n");
    let dir = dir_of("attack-less", &without);
    let loaded = lingot_web::load_program(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    loaded.unwrap_or_else(|e| panic!("{e}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_column_declared_under_the_default_receives_what_it_admits() {
    let s = start("mid", DOCS, true).await;
    // 200 Kio : au-delà des 64 Kio d'une requête, sous la limite déclarée.
    assert_eq!(post(s.port, "/api/mid", &doc("mid", 200_000)).await.status, 200);
    // À la limite, puis un octet de plus.
    assert_eq!(post(s.port, "/api/mid", &doc("mid", 262_144)).await.status, 200);
    let over = post(s.port, "/api/mid", &doc("mid", 262_145)).await;
    assert_eq!(over.status, 400, "{}", over.head);
    // m3 : en mode `dev`, la réponse nomme la colonne et la clé à relever.
    let why = over.header("x-lingot-error").unwrap_or("");
    assert!(
        why.starts_with("too_costly; a value of 262145 bytes does not fit the column `docs.mid`, which keeps 262144 bytes at most: raise the limit of the column in the schema, `mid text max_bytes 524288`"),
        "{why}"
    );
    // Une colonne sans `max_bytes` : le corps reste à 64 Kio, et le refus
    // dit la déclaration qui l'ouvre.
    let plain = post(s.port, "/api/plain", &doc("plain", 100_000)).await;
    assert_eq!(plain.status, 413, "{}", plain.head);
    let why = plain.header("x-lingot-error").unwrap_or("");
    assert!(
        why.contains("`max_bytes <n>`")
            && why.contains("a `text` column without `max_bytes` receives 65536 bytes by request"),
        "{why}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_served_application_answers_the_code_alone() {
    // L'appelant d'une application servie ne lit pas le schéma : le code
    // seul, la phrase reste au journal du serveur.
    let s = start("served", DOCS, false).await;
    let over = post(s.port, "/api/mid", &doc("mid", 262_145)).await;
    assert_eq!(over.status, 400, "{}", over.head);
    assert_eq!(over.header("x-lingot-error"), Some("too_costly"));
    let over = post(s.port, "/api/let", &doc("plain", 40_000)).await;
    assert_eq!(over.status, 400, "{}", over.head);
    assert_eq!(over.header("x-lingot-error"), Some("overflow"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computed_text_follows_the_column_it_is_written_into() {
    let s = start("computed", DOCS, true).await;
    // m4 : `trim(:mid) || '!'` vers une colonne de 256 Kio. Avant : 413
    // (le corps ne s'ouvrait pas pour un calcul), puis `overflow` à 64 Kio.
    assert_eq!(post(s.port, "/api/trim", &doc("mid", 200_000)).await.status, 200);
    // La limite de la colonne borne le calcul : 262 144 + `!`.
    let over = post(s.port, "/api/trim", &doc("mid", 262_144)).await;
    assert_eq!(over.status, 400, "{}", over.head);
    let why = over.header("x-lingot-error").unwrap_or("");
    assert!(
        why.starts_with(
            "overflow; a computed text (`||`, `trim`, `upper`, `lpad`) of 262145 bytes or more exceeds 262144 bytes"
        ),
        "{why}"
    );
    // Un `let` reste à 64 Kio, et la réponse dit la borne et les sorties.
    assert_eq!(post(s.port, "/api/let", &doc("plain", 30_000)).await.status, 200);
    let over = post(s.port, "/api/let", &doc("plain", 40_000)).await;
    assert_eq!(over.status, 400, "{}", over.head);
    let why = over.header("x-lingot-error").unwrap_or("");
    assert!(
        why.starts_with("overflow; a computed text") && why.contains("exceeds 65536 bytes"),
        "{why}"
    );
    assert!(
        why.contains("A `let` keeps 65536 bytes: compute in the `values` or the `set`, write the parameter as is, or compute in an extension function"),
        "{why}"
    );
}

/// Issue #11 (24 décembre 2026) : une action relevée par `max_bytes` ne
/// rationne que les corps qui dépassent 64 Kio. Avant, vingt créations
/// simultanées de quelques octets d'un même client donnaient dix-huit
/// `503 busy` (deux places d'envoi par envoyeur).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn small_bodies_to_a_raised_action_are_not_rationed() {
    let s = start("many", DOCS, false).await;
    let port = s.port;
    let calls: Vec<_> = (0..20)
        .map(|_| tokio::spawn(async move { post(port, "/api/mid", &doc("mid", 2_000)).await.status }))
        .collect();
    let mut statuses = Vec::new();
    for c in calls {
        statuses.push(c.await.unwrap());
    }
    assert!(statuses.iter().all(|s| *s == 200), "{statuses:?}");
    // Un corps au-delà de 64 Kio passe toujours, par sa place d'envoi.
    assert_eq!(post(port, "/api/mid", &doc("mid", 200_000)).await.status, 200);
}
