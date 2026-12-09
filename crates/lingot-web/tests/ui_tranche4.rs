//! Composants d'interface, tranche 4 (9 décembre 2026) : la page
//! précédente d'une pagination à curseurs.
//!
//! Garanties prouvées ici, pour l'ordre écrit et chaque tri déclaré, avec un
//! filtre et des lignes cachées entre chaque ligne visible :
//! - aller jusqu'au bout puis revenir rend exactement les mêmes pages, sans
//!   doublon ni trou, et seulement les lignes visibles ;
//! - la première page n'a pas de lien précédent ; revenir dessus la rend
//!   pleine ;
//! - un curseur « avant » forgé, altéré, ou donné pour une autre lecture
//!   (autre tri, autre filtre, autre vue) rend 400 `invalid_cursor`, après
//!   la règle d'accès.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    body: String,
}

async fn get(port: u16, path: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Resp {
        status: head[9..12].parse().unwrap(),
        body: body.to_string(),
    }
}

const TOML: &str = "name = \"back\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/b.redb\"\n[ui]\nprimary = \"indigo\"\n";

// Les lignes cachées (`public = false`) s'intercalent entre les visibles
// dans chaque ordre : titre, score, clé primaire.
const SOURCE: &str = "
table items (id id primary key, title text not null, score int not null, public bool not null);
view items_list(q text = null) as
  select i.id, i.title, i.score from items i
  where i.public = true and (:q is null or contains(lower(i.title), lower(:q)))
  order by i.title, i.id
  page 5 max 20 sort (title, score)
  scan (items);
policy items_list: public;
view items_by_id() as
  select i.id, i.title from items i
  where i.public = true
  order by i.id
  page 4
  scan (items);
policy items_by_id: public;
view others(q text = null) as
  select i.id, i.title, i.score from items i
  where i.public = true and (:q is null or contains(lower(i.title), lower(:q)))
  order by i.title, i.id
  page 5 sort (title)
  scan (items);
policy others: authenticated;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (q text = null, sort text = null, cursor text = null, limit int = null)
  load items = items_list(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render \"home.html\" layout \"base.html\";
page \"/ids\" (cursor text = null)
  load items = items_by_id(cursor => :cursor)
  render \"ids.html\" layout \"base.html\";
page \"/others\" (q text = null, sort text = null, cursor text = null)
  load items = others(q => :q, sort => :sort, cursor => :cursor)
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Items</h1>
<table ui=\"datatable\">
  <thead><tr><th ui=\"sort title\">Title</th><th>Score</th></tr></thead>
  <tbody>{{#each items.rows as r}}<tr><td>[{{r.title}}]</td><td>{{r.score}}</td></tr>{{/each}}</tbody>
</table>
<nav ui=\"paginator items\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"prev\">Previous</a><a rel=\"next\">Next</a></nav>";

const IDS: &str = "<h1>Ids</h1><ul>{{#each items.rows as r}}<li>[{{r.title}}]</li>{{/each}}</ul>
<nav ui=\"paginator items\" aria-label=\"Pages\"><a rel=\"prev\">Previous</a><a rel=\"next\">Next</a></nav>";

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

/// Visibles : 23 lignes (`Item 00` à `Item 22`). Après chacune, deux lignes
/// cachées de titre et de score voisins.
const VISIBLE: usize = 23;

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-t4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>B</title></head><body>{{> content}}</body></html>";
    for (file, html) in [
        ("base.html", base),
        ("login.html", "<h1>In</h1>"),
        ("home.html", HOME),
        ("ids.html", IDS),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut csv = String::from("id,title,score,public\n");
    let mut id = 0;
    for n in 0..VISIBLE {
        // Le score décroît quand le titre croît : les deux tris diffèrent.
        let score = 1000 - 10 * n as i64;
        id += 1;
        csv.push_str(&format!("{id},Item {n:02},{score},true\n"));
        id += 1;
        csv.push_str(&format!("{id},Item {n:02} hidden,{},false\n", score + 1));
        id += 1;
        csv.push_str(&format!("{id},Item {n:02} secret,{},false\n", score - 1));
    }
    std::fs::write(seed.join("items.csv"), csv).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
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

/// `href` du lien `rel`, ou `None` s'il est désactivé.
fn href(body: &str, rel: &str) -> Option<String> {
    let at = body.find(&format!("<a rel=\"{rel}\""))?;
    let tag = &body[at..at + body[at..].find('>')?];
    if tag.contains("aria-disabled=\"true\"") {
        assert!(!tag.contains("href"), "{tag}");
        return None;
    }
    let h = tag.find("href=\"")? + 6;
    Some(tag[h..h + tag[h..].find('"')?].replace("&amp;", "&"))
}

/// Les titres montrés, dans l'ordre.
fn titles(body: &str) -> Vec<String> {
    body.split('[')
        .skip(1)
        .filter_map(|s| s.split_once(']').map(|(t, _)| t.to_string()))
        .collect()
}

fn cursor_of(href: &str) -> String {
    href.split("cursor=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string()
}

/// Aller jusqu'au bout par « suivante », puis revenir par « précédente » :
/// mêmes pages, dans l'ordre inverse.
async fn round_trip(port: u16, first: &str, expected: &[String]) {
    let r = get(port, first).await;
    assert_eq!(r.status, 200, "{first}: {}", r.body);
    assert_eq!(href(&r.body, "prev"), None, "the first page has no previous page");
    let mut pages = vec![titles(&r.body)];
    let mut next = href(&r.body, "next");
    let mut last = r.body;
    while let Some(h) = next {
        let r = get(port, &h).await;
        assert_eq!(r.status, 200, "{h}: {}", r.body);
        assert!(href(&r.body, "prev").is_some(), "{h}: a later page has a previous page");
        pages.push(titles(&r.body));
        next = href(&r.body, "next");
        last = r.body;
        assert!(pages.len() <= 30, "no end");
    }
    let all: Vec<String> = pages.concat();
    assert_eq!(all, expected, "{first}: forward, no hole, no duplicate, nothing hidden");
    // Retour.
    let mut back = vec![titles(&last)];
    let mut prev = href(&last, "prev");
    while let Some(h) = prev {
        let r = get(port, &h).await;
        assert_eq!(r.status, 200, "{h}: {}", r.body);
        back.push(titles(&r.body));
        prev = href(&r.body, "prev");
        // Depuis une page atteinte à rebours, « suivante » mène où l'on était.
        if let Some(n) = href(&r.body, "next") {
            let again = get(port, &n).await;
            assert_eq!(titles(&again.body), back[back.len() - 2], "{n}");
        }
        assert!(back.len() <= 30, "no start");
    }
    back.reverse();
    assert_eq!(back, pages, "{first}: back, the same pages");
    assert!(all.iter().all(|t| !t.contains("hidden") && !t.contains("secret")));
}

fn visible(order: &str) -> Vec<String> {
    let mut v: Vec<(String, i64)> = (0..VISIBLE)
        .map(|n| (format!("Item {n:02}"), 1000 - 10 * n as i64))
        .collect();
    match order {
        "score" => v.sort_by_key(|x| x.1),
        "-score" => v.sort_by_key(|x| -x.1),
        "-title" => v.reverse(),
        _ => {}
    }
    v.into_iter().map(|x| x.0).collect()
}

#[tokio::test]
async fn back_and_forth_gives_the_same_pages_in_every_order() {
    let s = start("trip").await;
    for sort in ["", "title", "-title", "score", "-score"] {
        let path = if sort.is_empty() {
            "/".to_string()
        } else {
            format!("/?sort={sort}")
        };
        round_trip(s.port, &path, &visible(sort)).await;
        // Une autre taille de page.
        let sep = if sort.is_empty() { "?" } else { "&" };
        round_trip(s.port, &format!("{path}{sep}limit=3"), &visible(sort)).await;
    }
    // Avec un filtre : `Item 1x` seulement.
    let tens: Vec<String> = (10..20).map(|n| format!("Item {n}")).collect();
    round_trip(s.port, "/?q=item%201", &tens).await;
    // Une vue sans `order by` : l'ordre de la clé primaire.
    let r = get(s.port, "/ids").await;
    assert_eq!(href(&r.body, "prev"), None);
    let mut pages = vec![titles(&r.body)];
    let mut next = href(&r.body, "next");
    let mut last = r.body;
    while let Some(h) = next {
        let r = get(s.port, &h).await;
        pages.push(titles(&r.body));
        next = href(&r.body, "next");
        last = r.body;
    }
    assert_eq!(pages.concat(), visible(""));
    let mut back = vec![titles(&last)];
    let mut prev = href(&last, "prev");
    while let Some(h) = prev {
        let r = get(s.port, &h).await;
        back.push(titles(&r.body));
        prev = href(&r.body, "prev");
    }
    back.reverse();
    assert_eq!(back, pages);
}

#[tokio::test]
async fn going_back_to_the_start_shows_a_full_first_page() {
    let s = start("start").await;
    // Page 2 lue en taille 5, puis « précédente » en taille 3 : on revient
    // au début, et la première page est pleine (3 lignes), sans précédente.
    let r = get(s.port, "/?sort=score").await;
    let next = href(&r.body, "next").unwrap();
    let r = get(s.port, &next).await;
    let c = href(&r.body, "prev").unwrap();
    let c = cursor_of(&c);
    let r = get(s.port, &format!("/?sort=score&limit=3&cursor={c}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(titles(&r.body), visible("score")[2..5].to_vec());
    // Avec une page de 4, il reste une ligne avant : début atteint, la
    // première page pleine est rendue.
    let r = get(s.port, &format!("/?sort=score&limit=4&cursor={c}")).await;
    assert_eq!(titles(&r.body), visible("score")[1..5].to_vec());
    assert!(href(&r.body, "prev").is_some());
    let back = href(&r.body, "prev").unwrap();
    let r = get(s.port, &back).await;
    assert_eq!(titles(&r.body), visible("score")[0..4].to_vec());
    assert_eq!(href(&r.body, "prev"), None);
}

#[tokio::test]
async fn a_forged_or_misused_previous_cursor_is_refused() {
    let s = start("forged").await;
    let r = get(s.port, "/?q=item").await;
    let r = get(s.port, &href(&r.body, "next").unwrap()).await;
    let prev = href(&r.body, "prev").unwrap();
    let c = cursor_of(&prev);
    let next_c = cursor_of(&href(&r.body, "next").unwrap());
    assert_ne!(c, next_c);
    assert_eq!(get(s.port, &prev).await.status, 200);
    let raw = lingot_exec::auth::b64_decode(&c).unwrap();
    let key = lingot_exec::auth::b64_encode(&raw[..raw.len() - 16]);
    for path in [
        // Autre filtre, autre tri, sans filtre.
        format!("/?q=ite&cursor={c}"),
        format!("/?q=item&sort=score&cursor={c}"),
        format!("/?q=item&sort=-title&cursor={c}"),
        format!("/?cursor={c}"),
        // Un octet changé, tronqué, la clé nue, la marque interne écrite à la
        // main devant une clé ou devant le curseur lui-même.
        format!(
            "/?q=item&cursor={}{}",
            &c[..c.len() - 1],
            if c.ends_with('A') { 'B' } else { 'A' }
        ),
        format!("/?q=item&cursor={}", &c[..c.len() - 2]),
        format!("/?q=item&cursor={key}"),
        format!("/?q=item&cursor=~{key}"),
        format!("/?q=item&cursor=%7E{key}"),
        format!("/?q=item&cursor=~{c}"),
        // Le curseur d'une autre vue.
        format!("/ids?cursor={c}"),
    ] {
        let r = get(s.port, &path).await;
        assert_eq!(r.status, 400, "{path}: {}", r.body);
        assert!(r.body.contains("invalid_cursor"), "{path}: {}", r.body);
    }
    // La règle d'accès passe d'abord : un anonyme est renvoyé à la connexion,
    // quel que soit le curseur.
    let r = get(s.port, &format!("/others?q=item&cursor={c}")).await;
    assert_eq!(r.status, 303, "{}", r.body);
}

#[test]
fn a_previous_link_is_checked() {
    use lingot_check::{SourceSet, check};
    let run = |src: &str, home: &str| {
        check(&SourceSet {
            toml: Some(TOML.into()),
            files: vec![("app.lingot".into(), src.into())],
            templates: vec![
                ("base.html".into(), "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>B</title></head><body>{{> content}}</body></html>".into()),
                ("home.html".into(), home.into()),
                ("ids.html".into(), IDS.into()),
                ("login.html".into(), "<h1>In</h1>".into()),
            ],
            ..Default::default()
        })
    };
    assert!(run(SOURCE, HOME).errors.is_empty(), "{:#?}", run(SOURCE, HOME).errors);
    let twice = HOME.replace("<a rel=\"next\">", "<a rel=\"prev\">Back</a><a rel=\"next\">");
    let e = run(SOURCE, &twice);
    assert!(
        e.errors
            .iter()
            .any(|e| e.code == "E0517" && e.message.contains("two `<a rel=\"prev\">`")),
        "{:#?}",
        e.errors
    );
    let previous = HOME.replace("rel=\"prev\"", "rel=\"previous\"");
    let e = run(SOURCE, &previous);
    let found = e
        .errors
        .iter()
        .find(|e| e.message.contains("rel=\"previous\""))
        .unwrap();
    assert!(
        found.fix.contains("rel=\\\"prev\\\"") || found.fix.contains("`rel=\"prev\"`"),
        "{}",
        found.fix
    );
    // Une vue de recherche n'a pas de page précédente.
    let search = SOURCE.to_string()
        + "
view found(q text) as
  select i.id, i.title, i.score from items i
  where matches(i.title, :q)
  order by i.id desc
  page 5;
policy found: public;
page \"/find\" (q text, cursor text = null)
  load items = found(q => :q, cursor => :cursor)
  render \"find.html\" layout \"base.html\";
";
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), search)],
        templates: vec![
            ("base.html".into(), "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>B</title></head><body>{{> content}}</body></html>".into()),
            ("home.html".into(), HOME.into()),
            ("ids.html".into(), IDS.into()),
            ("find.html".into(), IDS.into()),
            ("login.html".into(), "<h1>In</h1>".into()),
        ],
        ..Default::default()
    });
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0522")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.message.contains("previous page"), "{}", e.message);
    assert!(!e.fix.is_empty());
}
