//! Interface riche, tranche 2 (10 décembre 2026), de bout en bout par HTTP :
//! `{{markdown x}}` rend un HTML échappé, à balises fermées ; l'aperçu
//! d'un champ Markdown (`POST /_lingot/ui/markdown`) n'existe que si une
//! page en a un, exige l'en-tête du module et borne le texte ; une cellule
//! de tableau éditable est un `ui="form"` comme un autre.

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
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if method == "POST" {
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
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = String::from_utf8_lossy(raw.get(split + 4..).unwrap_or_default()).to_string();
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
        body,
    }
}

const TOML: &str =
    "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/n.redb\"\n[ui]\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null, body text not null default '', version int not null default 0);
view all_notes() as select n.id, n.title, n.body, n.version from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action add_note(title text, body text = '') as
begin
  insert into notes (title, body) values (:title, :body);
end;
policy add_note: public;
action rename_note(id id, version int, title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set title = :title, version = :version + 1 where id = :id;
end;
policy rename_note: public unscoped (notes);
page \"/\" () load notes = all_notes() render \"home.html\" layout \"base.html\";
page \"/grid\" () load notes = all_notes() render \"grid.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body>{{> content}}</body></html>";
const TEXTS: &str = "data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\"";
const LABELS: &str = "Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview";

fn home(markdown_field: bool) -> String {
    let field = if markdown_field {
        format!(
            "<form ui=\"form\" lingot-action=\"add_note\" {TEXTS}><label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>\
<label ui=\"label\">Text <textarea ui=\"textarea markdown\" name=\"body\" data-markdown-labels=\"{LABELS}\"></textarea></label><button ui=\"button\">Add</button></form>"
        )
    } else {
        String::new()
    };
    format!("<h1>Notes</h1>{field}{{{{#each notes.rows as n}}}}<article>{{{{markdown n.body}}}}</article>{{{{/each}}}}")
}

// Rapport n° 57, m9 (10 décembre 2026) : une grille éditable a un nom.
fn grid() -> String {
    format!(
        "<h1>Grid</h1><table ui=\"datatable editable\" aria-label=\"Notes\"><thead><tr><th id=\"h\">Title</th></tr></thead><tbody>{{{{#each notes.rows as n}}}}<tr>\
<td><form ui=\"form\" lingot-action=\"rename_note\" {TEXTS} data-form-kept=\"Yours:\" data-form-conflict=\"Changed elsewhere.\"><input type=\"hidden\" name=\"id\" value=\"{{{{n.id}}}}\"><input type=\"hidden\" name=\"version\" value=\"{{{{n.version}}}}\">\
<input ui=\"input\" name=\"title\" value=\"{{{{n.title}}}}\" aria-labelledby=\"h\"><small ui=\"error\">2 to 40.</small><button ui=\"button\">Save</button></form></td>\
</tr>{{{{/each}}}}</tbody></table>"
    )
}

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

fn write_app(dir: &std::path::Path, home: &str) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in [
        ("base.html", BASE.to_string()),
        ("home.html", home.to_string()),
        ("grid.html", grid()),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
}

/// `rows` : les notes, `(titre, texte)`, importées avant le démarrage.
async fn start(name: &str, markdown_field: bool, rows: &[(&str, &str)]) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-riche2-{}-{name}", std::process::id()));
    write_app(&dir, &home(markdown_field));
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    if !rows.is_empty() {
        let mut csv = String::from("id,title,body,version\n");
        for (i, (t, b)) in rows.iter().enumerate() {
            csv.push_str(&format!(
                "{},\"{}\",\"{}\",0\n",
                i + 1,
                t.replace('"', "\"\""),
                b.replace('"', "\"\"")
            ));
        }
        let folder = dir.join("seed");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notes.csv"), csv).unwrap();
        lingot_store::import::import_dir(&store, &program.schema, &folder, &|p: &[String]| p.to_vec()).unwrap();
    }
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

/// Ce que `{{markdown}}` peut écrire : les balises de
/// `lingot_ui::markdown::TAGS` (et le `<div class="markdown">` autour),
/// avec `href` sûr et `rel` pour seuls attributs ; tout le reste est du
/// texte échappé.
fn safe(html: &str) {
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        let end = rest[i..].find('>').map(|e| i + e).expect("unclosed tag");
        let tag = &rest[i + 1..end];
        let tag = tag.strip_prefix('/').unwrap_or(tag);
        let (name, attrs) = tag.split_once(' ').unwrap_or((tag, ""));
        assert!(
            lingot_ui::markdown::TAGS.contains(&name) || name == "div",
            "<{name}> in {html}"
        );
        if name == "a" && !attrs.is_empty() {
            let href = attrs
                .strip_prefix("href=\"")
                .and_then(|a| a.strip_suffix("\" rel=\"nofollow ugc\""))
                .expect(attrs);
            assert!(
                !href.contains('"') && !href.to_lowercase().starts_with("javascript"),
                "{href}"
            );
            assert!(
                href.starts_with("https://") || !href.contains(':') || href.find(':') > href.find(['/', '?', '#']),
                "{href}"
            );
        } else {
            assert!(attrs.is_empty() || attrs == "class=\"markdown\"", "{attrs} in {html}");
        }
        rest = &rest[end + 1..];
    }
}

#[tokio::test]
async fn markdown_renders_closed_html_whatever_the_text() {
    let s = start(
        "render",
        false,
        &[(
            "attacks",
            "## Title\n\n**bold** and [ok](https://example.org/a?b=1)\n\n<script>alert(1)</script>\n\n[x](javascript:alert(1)) [y](JaVaScRiPt:alert(1)) [z](//evil.example)\n\n<img src=x onerror=alert(1)>\n\n[a](https://x\" onclick=\"alert(1))\n\n- one\n- two",
        )],
    )
    .await;
    let r = send(s.port, "GET", "/", &[], "").await;
    assert_eq!(r.status, 200);
    let start = r.body.find("<article>").unwrap() + "<article>".len();
    let end = r.body.rfind("</article>").unwrap();
    safe(&r.body[start..end]);
    assert!(r.body.contains("<div class=\"markdown\"><h2>Title</h2>"), "{}", r.body);
    assert!(r.body.contains("<strong>bold</strong>"));
    assert!(
        r.body
            .contains("<a href=\"https://example.org/a?b=1\" rel=\"nofollow ugc\">ok</a>")
    );
    assert!(r.body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(r.body.contains("<ul><li>one</li><li>two</li></ul>"), "{}", r.body);
    // Sans champ Markdown sur aucune page, ni module ni aperçu.
    assert!(!r.body.contains("markdown.js") && !r.body.contains("/_lingot/ui/markdown"));
    let p = send(
        s.port,
        "POST",
        "/_lingot/ui/markdown",
        &[("x-lingot-markdown", "1")],
        "**a**",
    )
    .await;
    assert_eq!(p.status, 404);
}

#[tokio::test]
async fn the_preview_is_the_same_rendering_asked_by_the_module_only() {
    let s = start("preview", true, &[]).await;
    let h = [("x-lingot-markdown", "1"), ("content-type", "text/plain")];
    let r = send(
        s.port,
        "POST",
        "/_lingot/ui/markdown",
        &h,
        "## Hi\n\n*a* <script>x</script> [l](javascript:x)",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        r.body,
        lingot_ui::markdown::to_html("## Hi\n\n*a* <script>x</script> [l](javascript:x)")
    );
    assert!(r.body.starts_with("<h2>Hi</h2>"));
    safe(&r.body);
    assert_eq!(r.header("content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    let csp = r.header("content-security-policy").unwrap();
    assert!(csp.contains("default-src 'none'") && csp.contains("sandbox"), "{csp}");
    // Un formulaire d'un autre site ne pose pas l'en-tête.
    let r = send(
        s.port,
        "POST",
        "/_lingot/ui/markdown",
        &[("content-type", "text/plain")],
        "**a**",
    )
    .await;
    assert_eq!(r.status, 400);
    // 64 Kio au plus.
    let big = "a".repeat(64 * 1024 + 1);
    let r = send(s.port, "POST", "/_lingot/ui/markdown", &h, &big).await;
    assert_eq!(r.status, 413);
    // Le module est servi sur la page qui a le champ.
    let page = send(s.port, "GET", "/", &[], "").await;
    assert!(page.body.contains("ui-textarea-markdown"), "{}", page.body);
    assert!(page.body.contains("<script type=\"module\""), "{}", page.body);
}

#[tokio::test]
async fn an_editable_table_is_a_grid_of_cell_forms() {
    let s = start("grid", false, &[("First", "")]).await;
    let r = send(s.port, "GET", "/grid", &[], "").await;
    assert_eq!(r.status, 200);
    assert!(
        r.body.contains("class=\"ui-datatable ui-datatable-editable\""),
        "{}",
        r.body
    );
    assert!(r.body.contains("<td><form"), "{}", r.body);
    assert!(r.body.contains("<script type=\"module\""), "{}", r.body);
}
