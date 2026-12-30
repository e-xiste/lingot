//! `sitemap <vue>` (30 décembre 2026, demande du site zockerfux) : le
//! sitemap liste les pages à paramètre d'après une vue publique, à jour à
//! chaque lecture, sans ce que la vue ne rend pas.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"sm\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n[seo]\norigin = \"https://www.example.de\"\nsitemap = true\n";

const SOURCE: &str = "
table games (id id primary key, slug text not null, unique (slug));
table guides (
  id id primary key,
  game_id id not null references games(id) on delete cascade,
  slug text not null,
  done bool not null,
  updated date not null,
  unique (game_id, slug)
);
view listed() as
  select s.slug as spiel, g.slug, g.updated as lastmod
  from guides g join games s on s.id = g.game_id
  where g.done = true
  order by g.id limit 1000 scan (guides);
policy listed: public;
view guide(spiel text, slug text) returns one as
  select g.slug from guides g join games s on s.id = g.game_id where s.slug = :spiel and g.slug = :slug;
policy guide: public;
view recent() as select g.slug from guides g order by g.id limit 20 scan (guides);
policy recent: public;
action put(spiel text, slug text, done bool, updated date) as
begin
  insert into games (slug) values (:spiel) on conflict do nothing;
  insert into guides (game_id, slug, done, updated)
    select s.id, :slug, :done, :updated from games s where s.slug = :spiel;
end;
policy put: public;
expose action put as post \"/api/guides\" status 201;
page \"/\" () load r = recent() cache interval '10 minutes' render \"home.html\";
page \"/spiele/{spiel}/{slug}/\" (spiel text, slug text)
  load g = guide(spiel => :spiel, slug => :slug)
  cache interval '10 minutes' sitemap listed render \"guide.html\";
";

fn write_app(dir: &std::path::Path, source: &str) {
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    std::fs::write(
        dir.join("templates/home.html"),
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Home</title></head><body><h1>Home</h1>{{#each r.rows as x}}<p>{{x.slug}}</p>{{/each}}</body></html>",
    )
    .unwrap();
    std::fs::write(
        dir.join("templates/guide.html"),
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Guide</title></head><body><h1>{{g.slug}}</h1></body></html>",
    )
    .unwrap();
}

#[tokio::test]
async fn the_sitemap_lists_what_the_view_gives_at_each_read() {
    let dir = std::env::temp_dir().join(format!("lingot-web-sitemap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_app(&dir, SOURCE);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let (st, body) = send(port, "GET", "/sitemap.xml", "").await;
    assert_eq!(st, 200, "{body}");
    assert!(body.contains("<loc>https://www.example.de/</loc>"), "{body}");
    assert!(!body.contains("/spiele/"), "{body}");

    for (spiel, slug, done, updated) in [
        ("elden-ring", "bosse", true, "2026-12-01"),
        ("elden-ring", "entwurf", false, "2026-12-02"),
        ("zelda", "größe & mehr", true, "2026-12-30"),
    ] {
        let (st, b) = send(
            port,
            "POST",
            "/api/guides",
            &format!("{{\"spiel\":\"{spiel}\",\"slug\":\"{slug}\",\"done\":{done},\"updated\":\"{updated}\"}}"),
        )
        .await;
        assert_eq!(st, 201, "{b}");
    }
    // Sans redémarrage : les deux guides terminés, pas le brouillon.
    let (st, body) = send(port, "GET", "/sitemap.xml", "").await;
    assert_eq!(st, 200, "{body}");
    assert!(
        body.contains(
            "<url><loc>https://www.example.de/spiele/elden-ring/bosse/</loc><lastmod>2026-12-01</lastmod></url>"
        ),
        "{body}"
    );
    assert!(
        body.contains(
            "<loc>https://www.example.de/spiele/zelda/gr%C3%B6%C3%9Fe%20%26%20mehr/</loc><lastmod>2026-12-30</lastmod>"
        ),
        "{body}"
    );
    assert!(!body.contains("entwurf"), "{body}");
    // Une seule langue (30 décembre 2026) : le `canonical` de la page, fait
    // de la route, sans `hreflang` ni chaîne de requête.
    let (st, page) = send(port, "GET", "/spiele/zelda/gr%C3%B6%C3%9Fe%20%26%20mehr/?utm=x", "").await;
    assert_eq!(st, 200, "{page}");
    assert!(
        page.contains(
            "<link rel=\"canonical\" href=\"https://www.example.de/spiele/zelda/gr%C3%B6%C3%9Fe%20%26%20mehr/\">"
        ),
        "{page}"
    );
    assert!(!page.contains("hreflang"), "{page}");
    assert!(body.trim_end().ends_with("</urlset>"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sitemap_view_is_checked() {
    let errs = |toml: &str, src: &str| -> String {
        let s = lingot_check::SourceSet {
            toml: Some(toml.into()),
            files: vec![("app.lingot".into(), src.into())],
            templates: vec![
                ("home.html".into(), "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>H</title></head><body><h1>H</h1></body></html>".into()),
                ("guide.html".into(), "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>G</title></head><body><h1>{{g.slug}}</h1></body></html>".into()),
            ],
            ..Default::default()
        };
        lingot_check::check(&s)
            .errors
            .iter()
            .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(errs(TOML, SOURCE), "");
    let cases = [
        ("sitemap listed", "sitemap nothing", "no view of that name"),
        (
            "where g.done = true",
            "where g.done = true and g.slug <> :x",
            "takes parameters",
        ),
        (
            "policy listed: public;",
            "policy listed: authenticated;",
            "is not `public`",
        ),
        (
            "select s.slug as spiel, g.slug,",
            "select s.slug as game, g.slug,",
            "no column `spiel`",
        ),
        (
            "g.updated as lastmod",
            "g.slug as lastmod",
            "`lastmod` must be a `date`",
        ),
    ];
    for (from, to, want) in cases {
        let src = SOURCE.replace(from, to).replace(
            "view listed() as",
            if to.contains(":x") {
                "view listed(x text) as"
            } else {
                "view listed() as"
            },
        );
        let e = errs(TOML, &src);
        assert!(e.contains("E0525") && e.contains(want), "{to}: {e}");
    }
    let e = errs(&TOML.replace("sitemap = true\n", ""), SOURCE);
    assert!(e.contains("E0525") && e.contains("sitemap = true"), "{e}");
    let e = errs(
        TOML,
        &SOURCE.replace(
            "page \"/\" () load r = recent() cache interval '10 minutes' render",
            "page \"/\" () load r = recent() cache interval '10 minutes' sitemap listed render",
        ),
    );
    assert!(e.contains("E0525") && e.contains("no path parameter"), "{e}");
}

/// Avec `[seo] origin`, Lingot écrit le `canonical` : un lien écrit à la
/// main en ferait deux.
#[test]
fn a_hand_written_canonical_is_refused_with_an_origin() {
    let home = "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>H</title><link rel=\"canonical\" href=\"https://www.example.de/\"></head><body><h1>H</h1></body></html>";
    let src = |toml: &str| {
        lingot_check::SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("home.html".into(), home.into()),
            ("guide.html".into(), "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>G</title></head><body><h1>{{g.slug}}</h1></body></html>".into()),
        ],
        ..Default::default()
    }
    };
    let errs: Vec<String> = lingot_check::check(&src(TOML))
        .errors
        .iter()
        .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
        .collect();
    assert!(
        errs.iter()
            .any(|e| e.starts_with("E0501") && e.contains("canonical") && e.contains("[seo] origin")),
        "{errs:?}"
    );
    // Sans `[seo]`, le lien de l'application reste le sien.
    let plain = "name = \"sm\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n";
    let mut s = src(plain);
    s.files[0].1 = s.files[0].1.replace(" sitemap listed", "");
    let errs: Vec<String> = lingot_check::check(&s)
        .errors
        .iter()
        .map(|e| format!("{} {}", e.code, e.message))
        .collect();
    assert!(errs.is_empty(), "{errs:?}");
}
