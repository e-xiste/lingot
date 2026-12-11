//! Rapport du testeur n° 65 (12 décembre 2026) : ce que le serveur écrit et
//! lit après les corrections du n° 64. Étapes faites en liens et étapes à
//! venir en texte (N1), `timestamp` strict dans la requête d'une route
//! d'API (N3), valeur d'un champ de date ou d'heure (N4), et l'agenda :
//! heure de fin au recul d'heure, « +N » nommé, quatrième couloir, événement
//! sans fin en fin de soirée, durée sous la minute.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

// Paris : UTC+1 en janvier, UTC+2 en juillet, recul d'heure le 31 octobre
// 2027 à 01:00Z.
const TOML: &str = "name = \"plan\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table meetings (id id primary key, title text not null, starts_at timestamp not null, ends_at timestamp);
view agenda() as
  select m.id, m.title, m.starts_at, m.ends_at from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
view after(t timestamp) as
  select m.id, m.title, m.starts_at from meetings m where m.starts_at >= :t
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy after: public;
expose view after as get \"/api/after\";
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (day date = null, view text = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
page \"/nine\" (day date = null, view text = null)
  load meetings = agenda()
  render \"nine.html\" layout \"base.html\";
page \"/cart\" () render \"steps.html\" layout \"base.html\";
page \"/pay\" () render \"steps.html\" layout \"base.html\";
page \"/done\" () render \"steps.html\" layout \"base.html\";
page \"/edit\" (at timestamp = null, on date = null, raw text = null) render \"edit.html\" layout \"base.html\";
";

fn agenda(labels: &str) -> String {
    format!(
        "<h1>Agenda</h1>
<div ui=\"scheduler\" lang=\"fr\" aria-label=\"Agenda\" data-scheduler-date=\"{{{{params.day}}}}\" data-scheduler-view=\"{{{{params.view}}}}\" data-scheduler-labels=\"{labels}\">
{{{{#each meetings.rows as m}}}}<a href=\"/m/{{{{m.id}}}}\" data-start=\"{{{{m.starts_at}}}}\" data-end=\"{{{{m.ends_at}}}}\">{{{{m.title}}}}</a>{{{{/each}}}}
</div>"
    )
}

const SEVEN: &str = "Avant|Après|Aujourd'hui|Jour|Semaine|Mois|Rien";

// N1 : un parcours écrit une fois, étapes faites en liens, étape à venir en
// texte.
const STEPS: &str = "<h1>Steps</h1>
<ol ui=\"steps\"><li><a href=\"/cart\">Cart</a></li><li><a href=\"/pay\">Pay</a></li><li>Done</li></ol>";

// N4 : le type du champ décide de la forme de la valeur.
const EDIT: &str = "<h1>Edit</h1>
<form method=\"get\" action=\"/edit\">
<label>A <input id=\"a\" type=\"datetime-local\" name=\"at\" value=\"{{params.at}}\"></label>
<label>B <input id=\"b\" value=\"{{params.at}}\" type=\"date\"></label>
<label>C <input id=\"c\" type=\"time\" value=\"{{params.at}}\"></label>
<label>D <input id=\"d\" type=\"date\" name=\"on\" value=\"{{params.on}}\"></label>
<label>E <input id=\"e\" type=\"datetime-local\" value=\"{{params.raw}}\"></label>
<label>F <input id=\"f\" type=\"text\" value=\"{{params.at}}\"></label>
<button>Go</button></form>";

// Heures de Paris entre parenthèses.
const ROWS: &str = "id,title,starts_at,ends_at
1,Recul,2027-10-31T00:40:00Z,2027-10-31T01:20:00Z
2,Une minute,2027-10-31T00:59:00Z,2027-10-31T01:00:00Z
3,Avant,2027-10-31T00:30:00Z,2027-10-31T00:45:00Z
4,Ensuite,2027-10-31T01:30:00Z,2027-10-31T01:45:00Z
10,Tard,2027-01-16T22:45:00Z,
11,Bref,2027-01-12T12:00:00Z,2027-01-12T12:00:30Z
12,Minuit pile,2027-01-12T22:59:59Z,2027-01-12T23:00:01Z
20,Long 0,2027-01-15T08:00:00Z,2027-01-15T16:00:00Z
21,Long 1,2027-01-15T08:00:00Z,2027-01-15T16:00:00Z
22,Long 2,2027-01-15T08:00:00Z,2027-01-15T16:00:00Z
23,Quatre,2027-01-15T08:00:00Z,2027-01-15T09:00:00Z
24,Soir 0,2027-01-15T14:00:00Z,2027-01-15T15:00:00Z
25,Soir 1,2027-01-15T14:00:00Z,2027-01-15T15:00:00Z
";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r65-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>P</title></head><body>{{> content}}</body></html>";
    for (file, html) in [
        ("base.html", base.to_string()),
        ("login.html", "<h1>In</h1>".to_string()),
        ("home.html", agenda(SEVEN)),
        ("nine.html", agenda(&format!("{SEVEN}|Tout n'est pas montré|de plus"))),
        ("steps.html", STEPS.to_string()),
        ("edit.html", EDIT.to_string()),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("meetings.csv"), ROWS).unwrap();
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

/// Le texte entre `from` et le `to` qui suit.
fn cut<'a>(body: &'a str, from: &str, to: &str) -> &'a str {
    let i = body.find(from).unwrap_or_else(|| panic!("no {from} in {body}"));
    let rest = &body[i..];
    &rest[..rest.find(to).map_or(rest.len(), |j| j + to.len())]
}

/// La colonne d'un jour.
fn day<'a>(body: &'a str, date: &str) -> &'a str {
    cut(body, &format!("<time datetime=\"{date}\">"), "class=\"ui-scheduler-col")
}

/// L'élément `<li>` de l'événement nommé.
fn event<'a>(col: &'a str, title: &str) -> &'a str {
    let end = col
        .find(&format!(">{title}</a>"))
        .unwrap_or_else(|| panic!("no {title} in {col}"));
    &col[col[..end].rfind("<li").unwrap()..end]
}

/// La balise du champ `id`.
fn field<'a>(body: &'a str, id: &str) -> &'a str {
    cut(body, &format!("<input id=\"{id}\""), ">")
}

/// N1 : la page servie marque son étape, une seule ; une page dont l'étape
/// n'a pas de lien n'en marque aucune.
#[tokio::test(flavor = "multi_thread")]
async fn done_steps_as_links_and_coming_steps_as_text_mark_the_page_served() {
    let s = start("n1").await;
    let (status, body) = get(s.port, "/pay").await;
    assert_eq!(status, 200);
    assert!(
        body.contains(
            "<li><a href=\"/cart\">Cart</a></li><li><a href=\"/pay\" aria-current=\"step\">Pay</a></li><li>Done</li>"
        ),
        "{body}"
    );
    let (_, body) = get(s.port, "/cart").await;
    assert!(
        body.contains("<a href=\"/cart\" aria-current=\"step\">Cart</a>"),
        "{body}"
    );
    assert_eq!(body.matches("aria-current").count(), 1);
    let (_, body) = get(s.port, "/done").await;
    assert_eq!(body.matches("aria-current").count(), 0, "{body}");
}

/// N3 : la forme sans fuseau n'est lue que là où un formulaire HTML
/// l'envoie. La requête d'une route d'API est stricte, comme son corps.
#[tokio::test(flavor = "multi_thread")]
async fn the_query_of_an_api_route_reads_rfc_3339_only() {
    let s = start("n3").await;
    let (status, body) = get(s.port, "/api/after?t=2027-03-02T10:00").await;
    assert_eq!(status, 400, "{body}");
    assert!(
        body.contains("\"param\":\"t\",\"expected\":\"timestamp (RFC 3339), required\""),
        "{body}"
    );
    let (status, _) = get(s.port, "/api/after?t=2027-03-02T10:00:00").await;
    assert_eq!(status, 400);
    for strict in ["2027-03-02T09:00:00Z", "2027-03-02T10:00:00%2B01:00"] {
        let (status, body) = get(s.port, &format!("/api/after?t={strict}")).await;
        assert_eq!(status, 200, "{strict}: {body}");
    }
    // La requête d'une page, elle, est ce qu'un formulaire `get` envoie.
    let (status, _) = get(s.port, "/edit?at=2027-03-02T10:00").await;
    assert_eq!(status, 200);
}

/// N4 : un `timestamp` s'écrit dans la valeur d'un champ sous la forme que
/// ce champ lit, à l'heure de l'application ; ce qu'il renvoie redonne le
/// même instant.
#[tokio::test(flavor = "multi_thread")]
async fn a_date_or_time_field_is_prefilled_in_the_form_it_reads() {
    let s = start("n4").await;
    for (sent, local, date, time) in [
        // Hiver, été, secondes, millièmes.
        ("2027-03-02T09:00:00Z", "2027-03-02T10:00", "2027-03-02", "10:00"),
        ("2027-07-14T19:30:00Z", "2027-07-14T21:30", "2027-07-14", "21:30"),
        ("2027-03-02T23:30:05Z", "2027-03-03T00:30:05", "2027-03-03", "00:30:05"),
        (
            "2027-03-02T09:00:00.25Z",
            "2027-03-02T10:00:00.250",
            "2027-03-02",
            "10:00:00.250",
        ),
        // Avant et après l'avance d'heure du 28 mars 2027 (01:00Z).
        ("2027-03-28T00:59:00Z", "2027-03-28T01:59", "2027-03-28", "01:59"),
        ("2027-03-28T01:00:00Z", "2027-03-28T03:00", "2027-03-28", "03:00"),
        // Avant le recul d'heure du 31 octobre 2027 (01:00Z).
        ("2027-10-30T23:30:00Z", "2027-10-31T01:30", "2027-10-31", "01:30"),
        ("2027-10-31T00:30:00Z", "2027-10-31T02:30", "2027-10-31", "02:30"),
        ("2027-10-31T02:00:00Z", "2027-10-31T03:00", "2027-10-31", "03:00"),
    ] {
        let (status, body) = get(s.port, &format!("/edit?at={sent}")).await;
        assert_eq!(status, 200, "{sent}");
        assert!(
            field(&body, "a").contains(&format!(" value=\"{local}\"")),
            "{sent}: {}",
            field(&body, "a")
        );
        assert!(
            field(&body, "b").contains(&format!(" value=\"{date}\"")),
            "{}",
            field(&body, "b")
        );
        assert!(
            field(&body, "c").contains(&format!(" value=\"{time}\"")),
            "{}",
            field(&body, "c")
        );
        // Un autre champ garde l'écriture du type.
        let utc = sent.replace(".25Z", ".250000Z");
        assert!(
            field(&body, "f").contains(&format!(" value=\"{utc}\"")),
            "{}",
            field(&body, "f")
        );
        // Aller-retour : la valeur écrite, renvoyée telle quelle, est lue
        // comme le même instant.
        let (_, again) = get(s.port, &format!("/edit?at={local}")).await;
        assert!(
            field(&again, "f").contains(&format!(" value=\"{utc}\"")),
            "{local}: {}",
            field(&again, "f")
        );
    }
    // Limite écrite : la seconde des deux 02:30 du 31 octobre s'écrit comme
    // la première, et revient donc une heure plus tôt.
    let (_, body) = get(s.port, "/edit?at=2027-10-31T01:30:00Z").await;
    assert!(field(&body, "a").contains(" value=\"2027-10-31T02:30\""));
    let (_, again) = get(s.port, "/edit?at=2027-10-31T02:30").await;
    assert!(field(&again, "f").contains(" value=\"2027-10-31T00:30:00Z\""));
    // Une `date` reste `AAAA-MM-JJ` ; un texte reste ce qu'il est ; rien :
    // un champ vide.
    let (_, body) = get(s.port, "/edit?on=2027-03-02&raw=2027-03-02T10:00").await;
    assert!(field(&body, "d").contains(" value=\"2027-03-02\""));
    assert!(field(&body, "e").contains(" value=\"2027-03-02T10:00\""));
    assert!(field(&body, "a").contains(" value=\"\""), "{}", field(&body, "a"));
}

/// n1 : au recul d'heure, la fin écrite est l'heure murale de la donnée,
/// même plus petite que le début ; l'ordre est celui des instants, et
/// `datetime` dit le décalage.
#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_an_event_across_the_hour_set_back_is_its_wall_clock() {
    let s = start("n1b").await;
    let (_, body) = get(s.port, "/?day=2027-10-31&view=day").await;
    let col = day(&body, "2027-10-31");
    assert!(
        event(col, "Recul").contains("<time datetime=\"2027-10-31T02:40+02:00\">02:40 UTC+2 – 02:20 UTC+1</time>"),
        "{col}"
    );
    assert!(
        event(col, "Une minute").contains(">02:59 UTC+2 – 02:00 UTC+1</time>"),
        "{col}"
    );
    // 02:30 UTC+2 précède 02:30 UTC+1 d'une heure.
    let (first, second) = (col.find(">Avant</a>").unwrap(), col.find(">Ensuite</a>").unwrap());
    assert!(first < second, "{col}");
    assert!(
        event(col, "Avant").contains("datetime=\"2027-10-31T02:30+02:00\">02:30 UTC+2 – 02:45 UTC+2<"),
        "{col}"
    );
    assert!(
        event(col, "Ensuite").contains("datetime=\"2027-10-31T02:30+01:00\">02:30 UTC+1 – 02:45 UTC+1<"),
        "{col}"
    );
}

/// n5, n6 : un événement sans fin en fin de soirée reste dans son jour ; une
/// durée sous la minute n'écrit pas deux fois la même heure.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_made_up_after_midnight_nor_written_twice() {
    let s = start("n5").await;
    let (_, body) = get(s.port, "/?day=2027-01-16&view=week").await;
    assert!(
        event(day(&body, "2027-01-16"), "Tard").contains(">23:45 – 00:00</time>"),
        "{body}"
    );
    assert!(!day(&body, "2027-01-17").contains("Tard"), "no piece the next day");
    assert!(event(day(&body, "2027-01-12"), "Bref").contains(">13:00</time>"));
    assert!(event(day(&body, "2027-01-12"), "Minuit pile").contains(">23:59 – 00:00</time>"));
    assert!(event(day(&body, "2027-01-13"), "Minuit pile").contains(">00:00</time>"));
    // Le mois de même.
    let (_, body) = get(s.port, "/?day=2027-01-16&view=month").await;
    assert!(!day(&body, "2027-01-17").contains("Tard"));
}

/// n3, n4 : « +N » ne prend le quatrième couloir que là où plus de quatre
/// événements sont de front ; il dit son nombre et son jour.
#[tokio::test(flavor = "multi_thread")]
async fn the_fourth_lane_keeps_an_event_that_fits_and_more_is_named() {
    let s = start("n4b").await;
    let (_, body) = get(s.port, "/?day=2027-01-15&view=week").await;
    let fri = day(&body, "2027-01-15");
    assert!(!event(fri, "Quatre").contains("ui-scheduler-over"), "{fri}");
    assert!(event(fri, "Soir 0").contains("ui-scheduler-over"), "{fri}");
    assert!(event(fri, "Soir 1").contains("ui-scheduler-over"), "{fri}");
    assert_eq!(fri.matches("ui-scheduler-more").count(), 1, "{fri}");
    assert!(
        fri.contains("<li class=\"ui-scheduler-event ui-scheduler-more\" data-s=\"60\" data-n=\"04\"><a href=\"/?day=2027-01-15&amp;view=day\" aria-label=\"+2, 15 janvier 2027\">+2</a></li>"),
        "{fri}"
    );
    // Le neuvième texte, facultatif, suit le nombre.
    let (_, body) = get(s.port, "/nine?day=2027-01-15&view=week").await;
    assert!(
        body.contains(" aria-label=\"+2 de plus, 15 janvier 2027\">+2</a>"),
        "{body}"
    );
}
