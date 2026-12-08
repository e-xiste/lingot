//! Les cinq voies d'écriture du rapport n° 32, de bout en bout, avec de vrais
//! comptes créés par `auth_signup` : hors `operator`, une ingestion
//! `json_each` ne rattache rien à une ligne d'autrui et ne lit rien d'une
//! ligne d'autrui. Chaque voie est refusée à la compilation ; sa forme
//! corrigée, servie, n'écrit rien chez l'autre compte.
//!
//! 1. jointure par colonne `unique` (`slug`) sans lien (H1) ;
//! 2. la même jointure pour copier le nom privé d'une liste (H1) ;
//! 3. lien par la clé `parent` qu'Ann a elle-même choisie (M2) ;
//! 4. table de membres à rôle : une lectrice (M3) ;
//! 5. clé d'une liste écrite dans `notes.book_id references books` (M1).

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
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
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

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"flux32\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SCHEMA: &str = "
enum member_role ('reader', 'editor');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null,
  slug text not null,
  parent id references lists(id) on delete set null,
  unique (slug)
);
table items (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
table boards (id id primary key, name text not null);
table board_members (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role member_role not null,
  unique (board_id, user_id)
);
table cards (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  title text not null
);
table books (id id primary key, owner id references auth_user(id) on delete set null, name text not null);
table notes (id id primary key, book_id id not null references books(id) on delete cascade, title text not null);
table copies (id id primary key, owner id not null references auth_user(id) on delete cascade, src text, found id);

action new_list(name text, slug text, parent id = null) as
begin
  let l = insert into lists (owner, name, slug, parent) values (session.user_id, :name, :slug, :parent) returning id;
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action new_book(name text) as
begin
  let b = insert into books (owner, name) values (session.user_id, :name) returning id;
  return :b as id;
end;
policy new_book: authenticated;
expose action new_book as post \"/api/books\";

-- Le tableau appartient à qui le crée : il en est l'éditeur.
action new_board(name text) as
begin
  let b = insert into boards (name) values (:name) returning id;
  insert into board_members (board_id, user_id, role) values (:b, session.user_id, 'editor');
  return :b as id;
end;
policy new_board: authenticated;
expose action new_board as post \"/api/boards\";

action invite(board_id id, who id, role member_role) as
begin
  insert into board_members (board_id, user_id, role) values (:board_id, :who, :role)
    on conflict (board_id, user_id) do update set role = excluded.role;
end;
policy invite: exists (select 1 from board_members m where m.board_id = :board_id and m.user_id = session.user_id and m.role = 'editor') unscoped (board_members);
expose action invite as post \"/api/invite\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view items_all() as select i.list_id, i.title from items i order by i.id limit 100;
policy items_all: operator;
expose view items_all as get \"/_test/items\";
view cards_all() as select c.board_id, c.title from cards c order by c.id limit 100;
policy cards_all: operator;
expose view cards_all as get \"/_test/cards\";
view notes_all() as select n.book_id, n.title from notes n order by n.id limit 100;
policy notes_all: operator;
expose view notes_all as get \"/_test/notes\";
view copies_all() as select c.src, c.found from copies c order by c.id limit 100;
policy copies_all: operator;
expose view copies_all as get \"/_test/copies\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// Les cinq voies du rapport, telles que le testeur les a écrites (aux noms
/// près) : chacune doit être refusée à la compilation.
const ATTACKS: [(&str, &str, &str); 5] = [
    (
        "E0409",
        "names rows of `lists` by `slug`",
        "action by_slug(doc json) as
begin
  insert into items (list_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join lists x on x.slug = json_text(e.value, '/slug');
end;
policy by_slug: authenticated;",
    ),
    (
        "E0409",
        "names rows of `lists` by `slug`",
        "action exfil(doc json) as
begin
  insert into copies (owner, src, found)
    select session.user_id, x.name, x.id
    from json_each(:doc, '') e
    join lists x on x.slug = json_text(e.value, '/slug');
end;
policy exfil: authenticated;",
    ),
    (
        "E0409",
        "names rows of `lists` by `json_id`",
        "action by_parent(doc json) as
begin
  insert into items (list_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join lists x on x.id = json_id(e.value, '/list_id')
    join lists mine on mine.id = json_id(e.value, '/via')
    where mine.owner = session.user_id and mine.parent = x.id;
end;
policy by_parent: authenticated;",
    ),
    (
        "E0409",
        "names rows of `boards` by `json_id`",
        "action by_member(doc json) as
begin
  insert into cards (board_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join boards x on x.id = json_id(e.value, '/board_id')
    join board_members m on m.board_id = x.id and m.user_id = session.user_id;
end;
policy by_member: authenticated;",
    ),
    (
        "E0205",
        "is the key of a row of `lists`, but the column references `books`",
        "action cross(doc json) as
begin
  insert into notes (book_id, title)
    select x.id, 'cross'
    from json_each(:doc, '') e
    join lists x on x.id = json_id(e.value, '')
    where x.owner = session.user_id;
end;
policy cross: authenticated;",
    ),
];

/// Les mêmes voies, corrigées comme le proposent les erreurs : servies.
const FIXED: &str = "
action by_slug(doc json) as
begin
  insert into items (list_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join lists x on x.slug = json_text(e.value, '/slug')
    where x.owner = session.user_id;
end;
policy by_slug: authenticated;
expose action by_slug as post \"/api/by_slug\";

action exfil(doc json) as
begin
  insert into copies (owner, src, found)
    select session.user_id, x.name, x.id
    from json_each(:doc, '') e
    join lists x on x.slug = json_text(e.value, '/slug')
    where x.owner = session.user_id;
end;
policy exfil: authenticated;
expose action exfil as post \"/api/exfil\";

action by_parent(doc json) as
begin
  insert into items (list_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join lists x on x.id = json_id(e.value, '/list_id')
    join lists mine on mine.id = json_id(e.value, '/via')
    where mine.owner = session.user_id and mine.parent = x.id and x.owner = session.user_id;
end;
policy by_parent: authenticated;
expose action by_parent as post \"/api/by_parent\";

action by_member(doc json) as
begin
  insert into cards (board_id, title)
    select x.id, coalesce(json_text(e.value, '/title'), '')
    from json_each(:doc, '/items') e
    join boards x on x.id = json_id(e.value, '/board_id')
    where exists (select 1 from board_members b where b.board_id = x.id and b.user_id = session.user_id and b.role in ('editor'));
end;
-- Rapport n° 33, H1 (changement de règle délibéré, 7 décembre 2026) : l'`exists`
-- d'appartenance ne liait plus ; l'action déclarait `unscoped (boards)`.
-- Tables d'autorité (même jour, changement délibéré) : `board_members` n'est
-- écrite que par le créateur du tableau (`new_board`) et par un éditeur
-- (`invite`) ; ses colonnes sont de confiance, l'`exists` lie à nouveau et la
-- dérogation serait inutile (E0305).
policy by_member: authenticated;
expose action by_member as post \"/api/by_member\";

action cross(doc json) as
begin
  insert into notes (book_id, title)
    select x.id, 'cross'
    from json_each(:doc, '') e
    join books x on x.id = json_id(e.value, '')
    where x.owner = session.user_id;
end;
policy cross: authenticated;
expose action cross as post \"/api/cross\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
];

fn source_set(src: &str) -> lingot_check::SourceSet {
    lingot_check::SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src.to_string())],
        templates: TEMPLATES.iter().map(|(n, h)| (n.to_string(), h.to_string())).collect(),
        ..Default::default()
    }
}

#[test]
fn the_five_ways_of_report_32_do_not_compile() {
    let base = lingot_check::check(&source_set(SCHEMA));
    assert!(base.errors.is_empty(), "{:#?}", base.errors);
    for (code, part, attack) in ATTACKS {
        let res = lingot_check::check(&source_set(&format!("{SCHEMA}\n{attack}")));
        assert!(res.program.is_none(), "{attack}");
        assert!(
            res.errors.iter().any(|e| e.code == code && e.message.contains(part)),
            "{attack}\n{:#?}",
            res.errors
        );
    }
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-json-id-32-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), format!("{SCHEMA}\n{FIXED}")).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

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
    let back = page.replace('/', "%2F");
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

/// Crée un vrai compte par le formulaire et rend l'en-tête `Authorization`
/// d'un jeton d'API.
async fn account(port: u16, name: &str) -> String {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=feed").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    format!("Bearer {}", shown.text_of("t").expect("a token"))
}

fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

async fn post(port: u16, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, "POST", path, &[JSON, ("authorization", bearer)], body).await
}

async fn made(port: u16, bearer: &str, path: &str, body: &str) -> u64 {
    let r = post(port, bearer, path, body).await;
    assert_eq!(r.status, 200, "{path}: {}", r.body);
    id_of(&r.body)
}

async fn seen(port: u16, path: &str) -> String {
    let r = send(port, "GET", path, &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

#[tokio::test]
async fn the_corrected_ways_write_nothing_into_another_users_rows() {
    let s = start("five").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let bob = account(port, "bob").await;
    let carol = account(port, "carol").await;
    let a_list = made(port, &ann, "/api/lists", "{\"name\":\"a\",\"slug\":\"ann-list\"}").await;
    let b_list = made(
        port,
        &bob,
        "/api/lists",
        "{\"name\":\"secret B\",\"slug\":\"bob-secret\"}",
    )
    .await;
    // Ann pointe sa propre liste vers celle de Bob (un `insert` non contrôlé).
    let via = made(
        port,
        &ann,
        "/api/lists",
        &format!("{{\"name\":\"via\",\"slug\":\"ann-via\",\"parent\":{b_list}}}"),
    )
    .await;
    let b_book = made(port, &bob, "/api/books", "{\"name\":\"carnet B\"}").await;
    let b_board = made(port, &bob, "/api/boards", "{\"name\":\"tableau B\"}").await;
    let carol_id = id_of(
        &send(port, "GET", "/api/me", &[("authorization", &carol)], "")
            .await
            .body,
    );
    let r = post(
        port,
        &bob,
        "/api/invite",
        &format!("{{\"board_id\":{b_board},\"who\":{carol_id},\"role\":\"reader\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // 1. Le slug de la liste de Bob.
    let r = post(
        port,
        &ann,
        "/api/by_slug",
        "{\"doc\":{\"items\":[{\"slug\":\"bob-secret\",\"title\":\"A->B by slug\"},{\"slug\":\"ann-list\",\"title\":\"own\"}]}}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // 3. Par la clé `parent` de sa propre liste.
    let r = post(
        port,
        &ann,
        "/api/by_parent",
        &format!("{{\"doc\":{{\"items\":[{{\"list_id\":{b_list},\"via\":{via},\"title\":\"A->B via parent\"}}]}}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let items = seen(port, "/_test/items").await;
    assert!(!items.contains("A->B"), "{items}");
    assert!(
        items.contains(&format!("\"list_id\":{a_list},\"title\":\"own\"")),
        "{items}"
    );
    assert!(!items.contains(&format!("\"list_id\":{b_list}")), "{items}");

    // 2. Copier le nom privé de la liste de Bob.
    let r = post(port, &ann, "/api/exfil", "{\"doc\":[{\"slug\":\"bob-secret\"}]}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let copies = seen(port, "/_test/copies").await;
    assert!(!copies.contains("secret B"), "{copies}");
    assert_eq!(copies.matches("\"src\"").count(), 0, "{copies}");

    // 4. Une lectrice n'ajoute rien au tableau de Bob ; éditrice, si.
    let doc = format!("{{\"doc\":{{\"items\":[{{\"board_id\":{b_board},\"title\":\"C reader -> B\"}}]}}}}");
    let r = post(port, &carol, "/api/by_member", &doc).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &ann, "/api/by_member", &doc).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let cards = seen(port, "/_test/cards").await;
    assert_eq!(cards.matches("\"title\"").count(), 0, "{cards}");
    let r = post(
        port,
        &bob,
        "/api/invite",
        &format!("{{\"board_id\":{b_board},\"who\":{carol_id},\"role\":\"editor\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &carol, "/api/by_member", &doc).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let cards = seen(port, "/_test/cards").await;
    assert_eq!(cards.matches("\"title\"").count(), 1, "{cards}");

    // 5. Le numéro d'une liste d'Ann, qui est aussi celui du carnet de Bob.
    assert_eq!(a_list, b_book, "keys are numbered per table");
    let r = post(port, &ann, "/api/cross", &format!("{{\"doc\":[{a_list}]}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let notes = seen(port, "/_test/notes").await;
    assert!(!notes.contains("cross"), "{notes}");
}
