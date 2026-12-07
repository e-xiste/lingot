//! `request.error_field`, `request.input.<nom>` et mises en page d'erreur à
//! la compilation (7 décembre 2026) : un nom cité doit être un champ d'un
//! formulaire de la page, un mot de passe ou un fichier n'est jamais
//! réécrit ; le champ fautif de chaque code d'erreur est calculé une fois.

use lingot_check::ir::{Action, Op, Program};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"shelf\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n";

const SOURCE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  shelf_id id,
  title text not null,
  code text,
  pages int not null,
  unique (owner, title),
  unique (shelf_id, code, pages)
);
view shelf() as
  select b.id, b.title from books b where b.owner = session.user_id order by b.id limit 50;
policy shelf: authenticated;
action add_book(title text, pages int, code text = null, scan file = null) as
begin
  check length(:title) between 1 and 60 else 'title_length';
  check :pages between 1 and 5000 else 'pages_range';
  check :pages <> length(:title) else 'odd_pair';
  check length(:title) < 50 else 'shared';
  check :pages < 4000 else 'shared';
  insert into books (title, pages, code) values (:title, :pages, :code);
end;
policy add_book: authenticated;
action register(email text, password text) as
begin
  let uid = auth_signup(:email, :password);
end;
policy register: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load books = shelf() render \"home.html\" layout \"base.html\";
page \"/plain\" () render \"plain.html\";
";

const BASE: &str = "<html><body><nav>{{#if session.user_id}}<form lingot-action=\"auth_logout\"><button>out</button></form>{{/if}}</nav>{{> content}}</body></html>";
const LOGIN: &str = "<form lingot-action=\"register\"><input name=\"email\" value=\"{{request.input.email}}\"><input type=\"password\" name=\"password\"></form>";
const PLAIN: &str = "<p>plain</p>";

fn app(home: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("login.html".into(), LOGIN.into()),
            ("home.html".into(), home.into()),
            ("plain.html".into(), PLAIN.into()),
        ],
        ..Default::default()
    }
}

const FORM: &str = "<form lingot-action=\"add_book\"><input name=\"title\" value=\"{{request.input.title}}\"><input name=\"pages\"><input name=\"code\"><input type=\"file\" name=\"scan\"></form>";

fn program(home: &str) -> Program {
    let res = check(&app(home));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn errors(home: &str) -> Vec<(String, String, String)> {
    let res = check(&app(home));
    assert!(res.program.is_none());
    res.errors
        .iter()
        .map(|e| {
            assert!(!e.fix.is_empty(), "{e:?}");
            (e.code.to_string(), e.message.clone(), e.fix.clone())
        })
        .collect()
}

fn action<'p>(p: &'p Program, name: &str) -> &'p Action {
    p.actions.iter().find(|a| a.name == name).unwrap()
}

#[test]
fn error_field_and_input_compile_against_the_forms_of_the_page() {
    let home = format!(
        "{{{{#if request.error_field == 'pages'}}}}<p>pages</p>{{{{/if}}}}<p>{{{{request.error_field}}}}</p>{FORM}"
    );
    let p = program(&home);
    let a = action(&p, "add_book");
    assert_eq!(a.field_of("title_length"), Some("title"));
    assert_eq!(a.field_of("pages_range"), Some("pages"));
    // Deux paramètres, ou deux champs pour un même code : aucun.
    assert_eq!(a.field_of("odd_pair"), None);
    assert_eq!(a.field_of("shared"), None);
    // `unique (owner, title)` désigne `title` ; `unique (shelf_id, code,
    // pages)` écrit `code` et `pages` : ambigu, et le code n'a plus de champ.
    assert_eq!(a.field_of("unique_violation"), None);
    // Un fichier ne se réécrit pas.
    let scan = a.params.iter().position(|x| x.name == "scan").unwrap();
    assert!(!a.echoes(scan) && a.echoes(0));
    // `auth_signup` : l'adresse et le mot de passe, jamais réécrit.
    let r = action(&p, "register");
    assert_eq!(r.field_of("email_taken"), Some("email"));
    assert_eq!(r.field_of("password_too_short"), Some("password"));
    assert!(r.echoes(0) && !r.echoes(1));
    let login = action(&p, "auth_signup");
    assert_eq!(login.field_of("email_invalid"), Some("email"));
    assert!(!login.echoes(1));
}

#[test]
fn a_unique_constraint_on_one_written_field_names_it() {
    let source = SOURCE.replace(",\n  unique (shelf_id, code, pages)", "");
    let set = SourceSet {
        files: vec![("app.lingot".into(), source)],
        ..app(FORM)
    };
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(action(&p, "add_book").field_of("unique_violation"), Some("title"));
}

#[test]
fn unknown_or_secret_fields_are_refused() {
    let e = errors(&format!("<p>{{{{request.input.nope}}}}</p>{FORM}"));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0505");
    assert!(e[0].1.contains("no form of this page has a field `nope`"), "{e:#?}");
    assert!(e[0].2.contains("code, pages, scan, title"), "{e:#?}");

    let e = errors(&format!(
        "{{{{#if request.error_field == 'titel'}}}}<p>x</p>{{{{/if}}}}{FORM}"
    ));
    assert_eq!(e[0].0, "E0505");
    assert!(e[0].1.contains("compared with 'titel'"), "{e:#?}");

    let e = errors(&format!("<p>{{{{request.input.scan}}}}</p>{FORM}"));
    assert_eq!(e[0].0, "E0505");
    assert!(e[0].1.contains("is a password or a file"), "{e:#?}");

    // Un mot de passe : refusé même si le formulaire est dans une autre
    // partie de la page.
    let set = SourceSet {
        templates: vec![
            ("base.html".into(), BASE.into()),
            (
                "login.html".into(),
                LOGIN.replace(
                    "value=\"{{request.input.email}}\"",
                    "value=\"{{request.input.password}}\"",
                ),
            ),
            ("home.html".into(), FORM.into()),
            ("plain.html".into(), PLAIN.into()),
        ],
        ..app(FORM)
    };
    let res = check(&set);
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].message.contains("`request.input.password` is a password"));

    // Une page sans formulaire n'a pas de champ.
    let set = SourceSet {
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("login.html".into(), LOGIN.into()),
            ("home.html".into(), FORM.into()),
            (
                "plain.html".into(),
                "<p>{{request.error_field}}{{request.input.title}}</p>".into(),
            ),
        ],
        ..app(FORM)
    };
    let res = check(&set);
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].fix.contains("fields: none"), "{:#?}", res.errors);
}

#[test]
fn each_layout_gets_one_error_layout_and_the_login_page_names_the_fallback() {
    let p = program(FORM);
    assert_eq!(p.error_layouts.len(), 1);
    let el = &p.error_layouts[0];
    assert_eq!(el.file, "base.html");
    assert!(el.loads.is_empty());
    let slots = el.template.iter().filter(|o| matches!(o, Op::Slot)).count();
    assert_eq!(slots, 1, "{:?}", el.template);
    for page in &p.pages {
        let expected = if page.path == "/plain" { None } else { Some(0) };
        assert_eq!(page.error_layout, expected, "{}", page.path);
    }
    assert_eq!(p.fallback_layout, Some(0));
}
