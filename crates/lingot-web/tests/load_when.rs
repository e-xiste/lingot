//! Retours d'Atlas v0.3 (29 décembre 2026) : `load x = a(...) when (...) or
//! b(...)` choisit la vue par les paramètres de la page. Avant, `or` ne
//! choisissait que par la règle d'accès, et une règle ne dépend pas d'un
//! paramètre seul (E0304) : l'agent chargeait toutes les vues, chacune
//! gardée par un filtre sur le paramètre.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"when\"\n[server]\nport = 8080\n[data]\npath = \"data/w.redb\"\n";

const SOURCE: &str = "
table cities (id id primary key, name text not null, country text not null, population int not null);
view country_cities(country text) as
  select c.id, c.name from cities c where c.country = :country order by c.name, c.id limit 50;
policy country_cities: public;
view big_cities() as
  select c.id, c.name from cities c where c.population >= 1000 order by c.name, c.id limit 50 scan (cities);
policy big_cities: public;
view all_cities() as
  select c.id, c.name from cities c order by c.name, c.id limit 50 scan (cities);
policy all_cities: public;
page \"/\" (country text = null, size text = null)
  load cities = country_cities(country => :country) when (:country is not null)
             or big_cities() when (:size = 'big' or :size in ('large', 'huge'))
             or all_cities()
  render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1><ul>{{#each cities.rows as c}}<li>{{c.name}}</li>{{/each}}</ul></body></html>";

fn names(body: &str) -> Vec<String> {
    body.split("<li>")
        .skip(1)
        .map(|t| t.split("</li>").next().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_load_chooses_its_view_by_the_page_parameters() {
    let dir = std::env::temp_dir().join(format!("lingot-web-load-when-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(
        seed.join("cities.csv"),
        "id,name,country,population\n1,Lyon,FR,1200\n2,Nice,FR,300\n3,Bonn,DE,330\n4,Berlin,DE,3600\n",
    )
    .unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    for (path, want) in [
        ("/", vec!["Berlin", "Bonn", "Lyon", "Nice"]),
        ("/?country=FR", vec!["Lyon", "Nice"]),
        ("/?country=DE&size=big", vec!["Berlin", "Bonn"]),
        ("/?size=big", vec!["Berlin", "Lyon"]),
        ("/?size=huge", vec!["Berlin", "Lyon"]),
        ("/?size=small", vec!["Berlin", "Bonn", "Lyon", "Nice"]),
    ] {
        let (status, body) = get(port, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(names(&body), want, "{path}");
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_when_is_checked() {
    let check = |page: &str| -> String {
        let head = &SOURCE[..SOURCE.find("page \"/\"").unwrap()];
        let s = lingot_check::SourceSet {
            toml: Some(TOML.into()),
            files: vec![("app.lingot".into(), format!("{head}{page}"))],
            templates: vec![("home.html".into(), HOME.into())],
            ..Default::default()
        };
        lingot_check::check(&s)
            .errors
            .iter()
            .map(|e| format!("{} {}", e.code, e.message))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let ok = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) when (:country is not null) or all_cities()\n  render \"home.html\";\n",
    );
    assert_eq!(ok, "");
    // Sans `when`, deux vues `public` : la seconde ne serait jamais essayée.
    let e = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) or all_cities()\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("is `public`"), "{e}");
    let e = check(
        "page \"/\" (country text = null)\n  load cities = all_cities() when (:country is not null)\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("names one view"), "{e}");
    let e = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) when (:country is not null) or all_cities() when (:country is null)\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("the last view"), "{e}");
    let e = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) when (:region is not null) or all_cities()\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("no parameter `region`"), "{e}");
    let e = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) when (:country = 3) or all_cities()\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("literal of that type"), "{e}");
    let e = check(
        "page \"/\" (country text = null)\n  load cities = country_cities(country => :country) when (length(:country) > 1) or all_cities()\n  render \"home.html\";\n",
    );
    assert!(e.contains("E0607") && e.contains("unsupported condition"), "{e}");
}
