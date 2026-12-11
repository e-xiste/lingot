//! Banc n° 2 (11 décembre 2026), par HTTP sur un vrai serveur : ce que les
//! gabarits rendent. `{{else if}}`, un attribut booléen posé par
//! `{{#if c}}checked{{/if}}`, une classe de l'application déclarée dans
//! `static/app.css`, et le fragment rendu à un bouton d'action écrit dans
//! une zone `lingot-live`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!(
            "content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n",
            body.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), head.to_string(), body.to_string())
}

const TOML: &str = "name = \"banc\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/b.redb\"\n[ui]\ntheme = \"aura\"\n";

const SOURCE: &str = "
table picks (id id primary key, name text not null, liked bool not null default false);
view nums() as select g.value as n from generate_series(0, 3) g limit 4;
policy nums: public;
view picks() as select p.id, p.name, p.liked from picks p order by p.id limit 20 scan (picks);
policy picks: public;
action add(name text) as begin insert into picks (name) values (:name); end;
policy add: public;
action like(id id) as begin update picks set liked = true where id = :id; end;
policy like: public unscoped (picks);
action unlike(id id) as begin update picks set liked = false where id = :id; end;
policy unlike: public unscoped (picks);
page \"/\" (lang text = null)
  load nums = nums() load picks = picks() render \"home.html\";
";

const TEMPLATES: [(&str, &str); 2] = [
    (
        "home.html",
        "<!doctype html><html lang=\"fr\"><head><title>t</title><link rel=\"stylesheet\" href=\"/static/app.css\"></head><body><h1>t</h1>\
<ul id=\"n\">{{#each nums.rows as r}}<li>{{#if r.n == 0}}zero{{else if r.n == 1}}one{{else if r.n == 2}}two{{else}}many{{/if}}</li>{{/each}}</ul>\
<form method=\"get\" action=\"/\"><select name=\"lang\" aria-label=\"Langue\">\
<option value=\"fr\" {{#if params.lang == 'fr'}}selected{{/if}}>Français</option>\
<option value=\"en\" {{#if params.lang == 'en'}}selected{{/if}} {{#if params.lang == 'fr'}}disabled{{/if}}>English</option></select>\
<input type=\"checkbox\" name=\"x\" aria-label=\"X\" {{#if params.lang}}checked{{/if}}><button>ok</button></form>\
<figure class=\"chart mt-4\"><figcaption>c</figcaption></figure>\
<form lingot-action=\"add\"><input name=\"name\" aria-label=\"Nom\"><button>Ajouter</button></form>\
<ul lingot-live>{{#each picks.rows as p}}{{> pick}}{{/each}}</ul>\
</body></html>",
    ),
    (
        "_pick.html",
        "<li>{{p.name}} <span aria-current=\"{{p.liked}}\">.</span> {{#if p.liked}}<form ui=\"form\" lingot-action=\"unlike\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><button ui=\"button\" aria-pressed=\"true\">Aimé</button></form>\
{{else}}<form ui=\"form\" lingot-action=\"like\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><button ui=\"button\" aria-pressed=\"false\">Aimer</button></form>{{/if}}</li>",
    ),
];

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
    let dir = std::env::temp_dir().join(format!("lingot-web-banc2-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("static")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("static/app.css"), ".chart { min-height: 4rem; }\n").unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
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

fn hidden(body: &str, name: &str) -> String {
    let key = format!("name=\"{name}\" value=\"");
    let at = body.find(&key).unwrap_or_else(|| panic!("no field {name}: {body}")) + key.len();
    body[at..].split('"').next().unwrap().to_string()
}

fn cookie(head: &str) -> String {
    head.lines()
        .filter_map(|l| l.strip_prefix("set-cookie: "))
        .map(|c| c.split(';').next().unwrap().to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

#[tokio::test]
async fn else_if_and_conditional_boolean_attributes_render() {
    let s = start("pages").await;
    let (status, _, body) = send(s.port, "GET", "/", &[], "").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("<li>zero</li><li>one</li><li>two</li><li>many</li>"),
        "{body}"
    );
    // Sans `lang` : aucun attribut posé, la balise reste bien formée.
    assert!(body.contains("<option value=\"fr\">Français</option>"), "{body}");
    assert!(body.contains("<option value=\"en\">English</option>"), "{body}");
    assert!(
        body.contains("<input type=\"checkbox\" name=\"x\" aria-label=\"X\">"),
        "{body}"
    );
    // La classe de l'application est rendue telle qu'écrite.
    assert!(body.contains("<figure class=\"chart mt-4\">"), "{body}");
    let (_, _, body) = send(s.port, "GET", "/?lang=fr", &[], "").await;
    assert!(
        body.contains("<option value=\"fr\" selected>Français</option>"),
        "{body}"
    );
    assert!(
        body.contains("<option value=\"en\" disabled>English</option>"),
        "{body}"
    );
    assert!(
        body.contains("<input type=\"checkbox\" name=\"x\" aria-label=\"X\" checked>"),
        "{body}"
    );
    let (_, _, body) = send(s.port, "GET", "/?lang=en", &[], "").await;
    assert!(
        body.contains("<option value=\"en\" selected>English</option>"),
        "{body}"
    );
}

#[tokio::test]
async fn an_action_button_in_a_live_zone_gets_its_zone_back() {
    let s = start("zone").await;
    let (_, head, body) = send(s.port, "GET", "/", &[], "").await;
    let jar = cookie(&head);
    let csrf = hidden(&body, "_csrf");
    for name in ["Un", "Deux"] {
        let (status, _, _) = send(
            s.port,
            "POST",
            "/_action/add",
            &[("cookie", &jar)],
            &format!("_csrf={csrf}&name={name}"),
        )
        .await;
        assert_eq!(status, 303);
    }
    // Le module `form` envoie le formulaire de la deuxième ligne : la
    // réponse porte la zone relue, où ce formulaire a changé d'action.
    let (status, head, body) = send(
        s.port,
        "POST",
        "/_action/like",
        &[("cookie", &jar), ("x-lingot-form", "like 2")],
        &format!("_csrf={csrf}&_back=/&id=2"),
    )
    .await;
    assert_eq!(status, 200, "{head}\n{body}");
    assert!(head.contains("x-lingot-fragment: 1"), "{head}");
    assert!(head.contains("x-lingot-location: /"), "{head}");
    // Plus de formulaire `like` pour cette ligne : vide, la zone suffit.
    assert!(
        body.starts_with(
            "<template data-part=\"form\" data-count=\"1\"></template><template data-part=\"live\"><ul lingot-live>"
        ),
        "{body}"
    );
    assert!(body.contains("action=\"/_action/unlike\""), "{body}");
    assert!(
        body.contains("aria-pressed=\"true\" class=\"ui-button\">Aimé</button>"),
        "{body}"
    );
    // Un `bool` interpolé dans une valeur d'attribut : `true` ou `false`.
    assert!(
        body.contains("Un <span aria-current=\"false\">.</span>")
            && body.contains("Deux <span aria-current=\"true\">.</span>"),
        "{body}"
    );
    // La première ligne garde son formulaire `like`.
    assert_eq!(body.matches("action=\"/_action/like\"").count(), 1, "{body}");
    // Sans l'en-tête (sans JavaScript) : l'envoi ordinaire, 303.
    let (status, head, _) = send(
        s.port,
        "POST",
        "/_action/unlike",
        &[("cookie", &jar)],
        &format!("_csrf={csrf}&_back=/&id=2"),
    )
    .await;
    assert_eq!(status, 303, "{head}");
    assert!(head.contains("location: /"), "{head}");
}
