//! Décisions du 15 décembre 2026, sur le vrai binaire :
//! - `lingot serve <app> --port N` (et `dev`) écoute sur `N` sans toucher à
//!   `lingot.toml` ;
//! - `[auth] import_password_cost = "reduced"` : `lingot import` le dit, et
//!   sans lui il dit le temps passé à hacher ;
//! - une vue filtrée par `contains` reçoit un index de trigrammes : `lingot
//!   explain` montre la présélection, un fichier de données d'avant demande
//!   `lingot migrate`, et la recherche rend les mêmes lignes après ;
//! - `lingot check` signale un `contains` que l'index ne peut pas servir.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn bin() -> String {
    std::env::var("LINGOT_BIN_UNDER_TEST").unwrap_or_else(|_| env!("CARGO_BIN_EXE_lingot").to_string())
}

struct App {
    dir: PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

const SCHEMA: &str = "
table people (
  id id primary key,
  name text not null,
  town text not null
);
view by_id(id id) returns one as select p.name from people p where p.id = :id;
policy by_id: public;
expose view by_id as get \"/api/people/{id}\";
";

const FIND: &str = "
view find(q text) as
  select p.id, p.name from people p
  where contains(lower(p.name), lower(:q)) or contains(lower(p.town), lower(:q))
  order by p.id limit 50 scan (people);
policy find: public;
expose view find as get \"/api/find\";
";

fn write_app(name: &str, port: u16, auth: &str, source: &str) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-cli-d15-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!(
            "name = \"d15\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n{auth}[data]\npath = \"data/d15.redb\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("app/app.lingot"),
        format!("{source}\npage \"/login\" () render \"login.html\";\n"),
    )
    .unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    App { dir }
}

fn lingot(app: &App, args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(&app.dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn get(port: u16, path: &str) -> Option<(u16, String)> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n"
    )
    .ok()?;
    let mut raw = String::new();
    s.read_to_string(&mut raw).ok()?;
    let (head, body) = raw.split_once("\r\n\r\n")?;
    Some((head.get(9..12)?.parse().ok()?, body.to_string()))
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Lance `lingot <args>` et attend que `port` réponde.
fn serve(app: &App, args: &[&str], port: u16) -> Server {
    let child = Command::new(bin())
        .args(args)
        .current_dir(&app.dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let server = Server(child);
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if get(port, "/login").is_some() {
            return server;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("no server on port {port} for {args:?}");
}

#[test]
fn serve_and_dev_listen_on_the_port_of_the_command_line() {
    let declared = free_port();
    let app = write_app("port", declared, "", SCHEMA);
    for args in [
        vec!["serve", "app", "--port"],
        vec!["serve", "app", "--port="],
        vec!["dev", "app", "--port"],
        vec!["dev", "app", "--host=127.0.0.1", "--port="],
    ] {
        let port = free_port();
        let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let last = args.pop().unwrap();
        if last.ends_with('=') {
            args.push(format!("{last}{port}"));
        } else {
            args.push(last);
            args.push(port.to_string());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let server = serve(&app, &args, port);
        assert_eq!(get(port, "/login").map(|r| r.0), Some(200), "{args:?}");
        assert!(
            get(declared, "/login").is_none(),
            "{args:?} also listens on [server] port"
        );
        drop(server);
    }
    // Une valeur qui n'est pas un port, et une commande qui n'écoute pas.
    for bad in [
        vec!["serve", "app", "--port", "0"],
        vec!["serve", "app", "--port=70000"],
        vec!["serve", "app", "--port=http"],
        vec!["dev", "app", "--port"],
    ] {
        let out = lingot(&app, &bad);
        let said = text(&out);
        assert_eq!(out.status.code(), Some(2), "{bad:?}: {said}");
        assert!(
            said.contains("error[bad_argument]") && said.contains("fix: write `lingot serve <app> --port 8081`"),
            "{said}"
        );
    }
    let out = lingot(&app, &["check", "app", "--port", "8081"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(2), "{said}");
    assert!(
        said.contains("`--port` is an option of `lingot serve` and `lingot dev` only"),
        "{said}"
    );
}

fn write_users(app: &App, n: usize) {
    std::fs::create_dir_all(app.dir.join("in")).unwrap();
    let mut csv = String::from("id,email,password\n");
    for i in 1..=n {
        csv.push_str(&format!("{i},u{i}@example.org,motdepasse-{i}\n"));
    }
    std::fs::write(app.dir.join("in/auth_user.csv"), csv).unwrap();
}

#[test]
fn import_says_how_passwords_were_hashed() {
    let full = write_app("full", free_port(), "", SCHEMA);
    write_users(&full, 3);
    let out = lingot(&full, &["import", "app", "--dir", "in"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("3 passwords hashed at full cost in "), "{said}");
    assert!(!said.contains("reduced"), "{said}");
    assert!(!text(&lingot(&full, &["access", "app"])).contains("import_password_cost"));

    let reduced = write_app("reduced", free_port(), "import_password_cost = \"reduced\"\n", SCHEMA);
    write_users(&reduced, 40);
    let out = lingot(&reduced, &["import", "app", "--dir", "in"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains("40 passwords hashed at the reduced import cost in ")
            && said.contains("hashed again at full cost at the first successful login"),
        "{said}"
    );
    let access = text(&lingot(&reduced, &["access", "app"]));
    assert!(access.contains("[auth] import_password_cost"), "{access}");
    // Le secret ne sort pas : ni mot de passe ni hachage dans la sortie.
    assert!(!said.contains("motdepasse") && !said.contains("argon2id"), "{said}");
}

fn write_people(app: &App, n: usize) {
    std::fs::create_dir_all(app.dir.join("in")).unwrap();
    let mut csv = String::from("id,name,town\n");
    for i in 1..=n {
        let town = if i % 97 == 0 { "Villeneuve-d'Ascq" } else { "Paris" };
        csv.push_str(&format!("{i},Personne {i},{town}\n"));
    }
    std::fs::write(app.dir.join("in/people.csv"), csv).unwrap();
}

#[test]
fn a_data_file_from_before_is_migrated_and_searched_through_the_index() {
    let port = free_port();
    // Avant : la table, sans vue qui cherche.
    let app = write_app("migrate", port, "", SCHEMA);
    write_people(&app, 3000);
    let out = lingot(&app, &["import", "app", "--dir", "in"]);
    assert!(out.status.success(), "{}", text(&out));
    // La vue arrive : `check` ne dit rien, `explain` montre la présélection.
    std::fs::write(
        app.dir.join("app/app.lingot"),
        format!("{SCHEMA}{FIND}\npage \"/login\" () render \"login.html\";\n"),
    )
    .unwrap();
    let checked = text(&lingot(&app, &["check", "app"]));
    assert!(checked.starts_with("ok:") && !checked.contains("contains"), "{checked}");
    let plan = text(&lingot(&app, &["explain", "app", "find"]));
    assert!(
        plan.contains("Preselect by trigrams using i/people/tri(name), i/people/tri(town)"),
        "{plan}"
    );
    // Le fichier d'avant n'a pas l'index : `serve` refuse et nomme la suite.
    let refused = lingot(&app, &["serve", "app"]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("rebuild indexes of people (3000 rows)") && said.contains("lingot migrate"),
        "{said}"
    );
    let dry = text(&lingot(&app, &["migrate", "app", "--dry-run"]));
    assert!(dry.contains("nothing written"), "{dry}");
    let done = lingot(&app, &["migrate", "app"]);
    assert!(done.status.success(), "{}", text(&done));
    let server = serve(&app, &["serve", "app"], port);
    // Rare, absent, court, sans casse ; l'autre colonne.
    let (status, body) = get(port, "/api/find?q=PERSONNE%202999").unwrap();
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("\"Personne 2999\"") && body.matches("\"name\"").count() == 1,
        "{body}"
    );
    let (_, body) = get(port, "/api/find?q=zzzz").unwrap();
    assert_eq!(body.matches("\"name\"").count(), 0, "{body}");
    let (_, body) = get(port, "/api/find?q=ascq").unwrap();
    assert_eq!(body.matches("\"name\"").count(), 30, "{body}");
    assert!(
        body.contains("\"Personne 97\"") && body.contains("\"Personne 2910\""),
        "{body}"
    );
    let (_, body) = get(port, "/api/find?q=e").unwrap();
    assert_eq!(body.matches("\"name\"").count(), 50, "{body}");
    drop(server);
}

#[test]
fn check_notes_a_contains_that_no_index_can_serve() {
    // Le texte cherché est un calcul sur deux colonnes : aucun index de
    // trigrammes ne le sert, et la vue lit toute la table. Depuis le 2 janvier
    // 2027 (#47), deux colonnes jointes par une seule espace sont servies :
    // l'essai emploie donc un autre séparateur.
    let source = format!(
        "{SCHEMA}
view glued(q text) as
  select p.id from people p
  where contains(lower(p.name || ', ' || p.town), lower(:q))
  order by p.id limit 50 scan (people);
policy glued: public;
"
    );
    let app = write_app("note", free_port(), "", &source);
    let out = lingot(&app, &["check", "app"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let note = said
        .lines()
        .find(|l| l.starts_with("note: ") && l.contains("view `glued`"))
        .unwrap_or_else(|| panic!("{said}"));
    assert!(
        note.contains("app.lingot:") && note.contains("read the whole table"),
        "{note}"
    );
    // La ligne à écrire se recopie : elle compile, et la note disparaît.
    let line = "contains(lower(p.name), lower(:q))";
    assert!(note.contains(&format!("`{line}`")), "{note}");
    let fixed = source.replace("contains(lower(p.name || ', ' || p.town), lower(:q))", line);
    std::fs::write(
        app.dir.join("app/app.lingot"),
        format!("{fixed}\npage \"/login\" () render \"login.html\";\n"),
    )
    .unwrap();
    let said = text(&lingot(&app, &["check", "app"]));
    assert!(said.starts_with("ok:") && !said.contains("view `glued`"), "{said}");
    let plan = text(&lingot(&app, &["explain", "app", "glued"]));
    assert!(
        plan.contains("Preselect by trigrams using i/people/tri(name)"),
        "{plan}"
    );
    // Jointes par une espace, les deux colonnes ont leur index.
    let joined = source.replace("', '", "' '");
    std::fs::write(
        app.dir.join("app/app.lingot"),
        format!("{joined}\npage \"/login\" () render \"login.html\";\n"),
    )
    .unwrap();
    let said = text(&lingot(&app, &["check", "app"]));
    assert!(said.starts_with("ok:") && !said.contains("view `glued`"), "{said}");
    let plan = text(&lingot(&app, &["explain", "app", "glued"]));
    assert!(
        plan.contains("Preselect by trigrams using i/people/tri(name,town)"),
        "{plan}"
    );
}
