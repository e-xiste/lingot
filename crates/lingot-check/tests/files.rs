//! Fichiers téléversés : type `file`, `file_name`, `file_size`, `file_type`,
//! vue de téléchargement, `download`, champ de formulaire. Chaque usage hors
//! de ces formes est une erreur avec sa correction.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r.redb\"\n[operator]\ntoken_env = \"T\"\nheader = \"X-T\"\n";

/// L'exemple cible de la tranche, entier.
const SOURCE: &str = "
table bookings (
  id id primary key,
  client id not null references auth_user(id) on delete cascade,
  label text not null
);
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));

predicate owns_booking(booking_id id) as
  exists (select 1 from bookings b where b.id = :booking_id and b.client = session.user_id);
predicate can_see_booking(booking_id id) as
  exists (select 1 from bookings b where b.id = :booking_id and b.client = session.user_id)
  or exists (select 1 from staff s where s.user_id = session.user_id);

table attachments (
  id id primary key,
  booking_id id not null references bookings(id) on delete cascade,
  doc file not null,
  created_at timestamp not null default now()
);

action attach(booking_id id, doc file) as
begin
  check file_type(:doc) in ('pdf', 'png', 'jpeg') else 'file_type';
  check length(file_name(:doc)) between 1 and 100 else 'file_name';
  let n = select count(*) from attachments a where a.booking_id = :booking_id;
  check :n < 3 else 'too_many';
  insert into attachments (booking_id, doc) values (:booking_id, :doc);
end;
policy attach: owns_booking(:booking_id);

view booking_attachments(booking_id id) as
  select a.id, file_name(a.doc) as name, file_size(a.doc) as bytes, file_type(a.doc) as kind
  from attachments a where a.booking_id = :booking_id order by a.id limit 10;
policy booking_attachments: can_see_booking(:booking_id);

view attachment_file(id id) returns one as
  select a.doc from attachments a where a.id = :id;
policy attachment_file: exists (select 1 from attachments a where a.id = :id and can_see_booking(a.booking_id));

download \"/attachments/{id}\" (id id) from attachment_file(id => :id);

view booking(id id) returns one as select b.id, b.label from bookings b where b.id = :id and b.client = session.user_id;
policy booking: authenticated;
page \"/login\" () render \"login.html\";
page \"/bookings/{id}\" (id id)
  load booking = booking(id => :id)
  load files = booking_attachments(booking_id => :id)
  render \"booking.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
const BOOKING: &str =
    "{{#each files.rows as f}}<a href=\"/attachments/{{f.id}}\">{{f.name}}</a> {{f.bytes}} {{f.kind}}{{/each}}
<form lingot-action=\"attach\">
  <input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\">
  <input type=\"file\" name=\"doc\">
  <button>Joindre</button>
</form>";

fn app(extra: &str, booking: &str, toml: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{extra}"))],
        templates: vec![
            ("login.html".into(), LOGIN.into()),
            ("booking.html".into(), booking.into()),
        ],
        ..Default::default()
    }
}

fn program(extra: &str) -> Program {
    let res = check(&app(extra, BOOKING, TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

/// Codes rendus ; chaque erreur a un message, une position et une correction.
fn errors(extra: &str, booking: &str, toml: &str) -> Vec<(&'static str, String)> {
    let res = check(&app(extra, booking, toml));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.iter().map(|e| (e.code, e.message.clone())).collect()
}

#[track_caller]
fn refused(code: &str, extra: &str) {
    let got = errors(extra, BOOKING, TOML);
    assert!(
        got.iter().any(|e| e.0 == code),
        "expected {code} for:\n{extra}\n-> {got:#?}"
    );
}

#[test]
fn the_target_example_compiles() {
    let p = program("");
    let t = &p.schema.tables[p.schema.table("attachments").unwrap()];
    assert_eq!(t.cols[2].ty, ColType::File);
    assert_eq!(t.layout.file_cols(), &[2]);
    // Aucun index ne porte sur la colonne `file`.
    assert!(t.indexes.iter().all(|ix| ix.cols.iter().all(|k| k.ty != ColType::File)));

    let attach = &p.actions[p.action("attach").unwrap()];
    assert_eq!(attach.file_params(), 1);
    assert_eq!(attach.params[1].ty, ColType::File);
    for code in [
        "file_type",
        "file_name",
        "too_many",
        "file_too_large",
        "file_empty",
        "invalid_param",
    ] {
        assert!(attach.error_codes.iter().any(|c| c == code), "{code}");
    }
    // Une action sans fichier ne gagne aucun code.
    let login = &p.actions[p.action("auth_login").unwrap()];
    assert!(!login.error_codes.iter().any(|c| c == "file_empty"));

    let list = &p.views[p.view("booking_attachments").unwrap()];
    assert!(!list.is_file());
    let tys: Vec<&Ty> = list.out.iter().map(|f| &f.ty).collect();
    assert_eq!(
        tys,
        [
            &Ty::Scalar(ColType::Id),
            &Ty::Scalar(ColType::Text),
            &Ty::Scalar(ColType::Int),
            &Ty::Scalar(ColType::Text)
        ]
    );
    let file = &p.views[p.view("attachment_file").unwrap()];
    assert!(file.is_file() && file.returns_one);

    assert_eq!(p.downloads.len(), 1);
    let d = &p.downloads[0];
    assert_eq!(d.path, "/attachments/{id}");
    assert_eq!(d.view, p.view("attachment_file").unwrap());
    assert_eq!(d.args, [ArgSrc::Param(0)]);
    assert_eq!(d.segs, [Seg::Lit("attachments".into()), Seg::Param(0)]);
    assert_eq!(p.config.max_file_bytes, 2 << 20);
}

/// Le formulaire d'une action à fichier est en `multipart/form-data` ; les
/// autres formulaires ne changent pas.
#[test]
fn the_form_gets_its_encoding() {
    fn forms(ops: &[Op], out: &mut Vec<(usize, String)>) {
        for op in ops {
            match op {
                Op::Form { action, attrs, .. } => {
                    let text: String = attrs
                        .iter()
                        .map(|a| match a {
                            Op::Text(t) => t.as_str(),
                            _ => "",
                        })
                        .collect();
                    out.push((*action, text));
                }
                Op::If { then, els, .. } => {
                    forms(then, out);
                    forms(els, out);
                }
                Op::Each { body, els, .. } => {
                    forms(body, out);
                    forms(els, out);
                }
                _ => {}
            }
        }
    }
    let p = program("");
    let mut found = Vec::new();
    for page in &p.pages {
        forms(&page.template, &mut found);
    }
    let attach = p.action("attach").unwrap();
    let login = p.action("auth_login").unwrap();
    assert!(
        found.contains(&(attach, " enctype=\"multipart/form-data\"".to_string())),
        "{found:?}"
    );
    assert!(found.contains(&(login, String::new())), "{found:?}");
}

#[test]
fn uploads_section_of_the_configuration() {
    let with = |line: &str| format!("{TOML}[uploads]\n{line}\n");
    let res = check(&app("", BOOKING, &with("max_file_bytes = 1")));
    assert_eq!(res.program.unwrap().config.max_file_bytes, 1);
    let res = check(&app("", BOOKING, &with("max_file_bytes = 33554432")));
    assert_eq!(res.program.unwrap().config.max_file_bytes, 32 << 20);
    for bad in [
        "max_file_bytes = 0",
        // Plafond relevé de 32 Mio à 4 Gio le 10 décembre 2026 (magasin
        // d'objets, fichier reçu en flux) : changement de règle délibéré.
        "max_file_bytes = 4294967297",
        "max_file_bytes = \"2MB\"",
        "max_file_bytes = -1",
        "max_files = 3",
    ] {
        let got = errors("", BOOKING, &with(bad));
        assert!(got.iter().any(|e| e.0 == "E0130"), "{bad}: {got:?}");
    }
}

/// Point 1 : un `file` n'est ni un défaut, ni une clé, ni une valeur qu'on
/// compare, trie, calcule ou passe à une vue, une page ou un prédicat.
#[test]
fn a_file_is_not_a_value_like_the_others() {
    refused("E0219", "table t (id id primary key, doc file default null);");
    refused("E0219", "table t (id id primary key, doc file not null default 'x');");
    refused(
        "E0219",
        "table t (id id primary key, owner id not null, doc file, unique (owner, doc));",
    );
    refused(
        "E0205",
        "table t (id id primary key, doc file references bookings(id) on delete cascade);",
    );
    refused("E0209", "table t (id id primary key, doc file primary key);");
    refused(
        "E0219",
        "view v(doc file) as select b.id from bookings b where b.client = session.user_id limit 1; policy v: authenticated;",
    );
    refused("E0219", "predicate p(doc file) as file_size(:doc) > 0;");
    refused("E0219", "page \"/x\" (doc file = null) render \"login.html\";");
    refused(
        "E0219",
        "download \"/x\" (doc file = null) from attachment_file(id => 1);",
    );
    // Comparaison, tri, `||`, groupement, agrégat, `coalesce`, `case`.
    let view = |body: &str| format!("view v(booking_id id) as {body}; policy v: can_see_booking(:booking_id);");
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : `f is [not] null`
    // se lit (« y a-t-il un fichier ? ») ; il était refusé (E0219).
    program(&view(
        "select a.id from attachments a where a.booking_id = :booking_id and a.doc is not null limit 5",
    ));
    for body in [
        "select a.id from attachments a where a.booking_id = :booking_id and a.doc = a.doc limit 5",
        "select a.id from attachments a where a.booking_id = :booking_id order by a.doc limit 5",
        "select a.id, 'x' || a.doc as label from attachments a where a.booking_id = :booking_id limit 5",
        "select count(a.doc) as n from attachments a where a.booking_id = :booking_id limit 5",
        "select max(a.doc) as n from attachments a where a.booking_id = :booking_id limit 5",
        "select count(*) as n from attachments a where a.booking_id = :booking_id group by a.doc limit 5",
        "select a.id, coalesce(a.doc, a.doc) as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, case when a.id = 1 then a.doc end as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, length(a.doc) as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, file_name(file_name(a.doc)) as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, file_size(a.id) as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, file_type(null) as d from attachments a where a.booking_id = :booking_id limit 5",
        "select a.id, file_name(a.doc, a.doc) as d from attachments a where a.booking_id = :booking_id limit 5",
    ] {
        let got = errors(&view(body), BOOKING, TOML);
        assert!(
            got.iter().any(|e| matches!(e.0, "E0219" | "E0205" | "E0204")),
            "{body}\n-> {got:#?}"
        );
    }
    // Un prédicat ne reçoit pas un fichier en argument.
    refused(
        "E0219",
        "predicate big(n int) as :n > 3; action a(booking_id id, doc file) as begin check big(:doc) else 'x'; end; policy a: owns_booking(:booking_id);",
    );
    // Plus de quatre fichiers par action.
    refused(
        "E0219",
        "action many(a file, b file, c file, d file, e file) as begin check file_size(:a) > 0 else 'x'; end; policy many: authenticated;",
    );
    // Un type nommé `file` ne se redéclare pas.
    refused("E0207", "enum file ('a', 'b');");
    refused("E0207", "predicate file_name(n int) as :n > 3;");
}

/// Point 3 : une colonne `file` ne se projette que seule, dans une vue
/// `returns one` ; cette vue ne se charge ni ne s'expose.
#[test]
fn a_file_is_projected_alone_for_a_download() {
    let pol = "policy v: exists (select 1 from attachments a where a.id = :id and can_see_booking(a.booking_id));";
    for body in [
        // Avec une autre colonne.
        "view v(id id) returns one as select a.id, a.doc from attachments a where a.id = :id;",
        // Sans `returns one`.
        "view v(id id) as select a.doc from attachments a where a.id = :id limit 1;",
        "view v(id id) as select a.doc from attachments a where a.id = :id order by a.id page 5;",
        // Sous un alias calculé, dans un `array`, dans un sous-select.
        "view v(id id) returns one as select coalesce(a.doc, a.doc) as doc from attachments a where a.id = :id;",
        "view v(id id) returns one as select b.id, array(select a.doc from attachments a where a.booking_id = b.id limit 3) as docs from bookings b where b.id = :id;",
    ] {
        let got = errors(&format!("{body} {pol}"), BOOKING, TOML);
        assert!(got.iter().any(|e| e.0 == "E0219"), "{body}\n-> {got:#?}");
    }
    // Un alias ne change rien à une colonne seule.
    program(&format!(
        "view v(id id) returns one as select a.doc as contenu from attachments a where a.id = :id; {pol}"
    ));
    // Ni chargée par une page, ni exposée.
    refused(
        "E0219",
        "page \"/a/{id}\" (id id) load f = attachment_file(id => :id) render \"login.html\";",
    );
    refused("E0603", "expose view attachment_file as get \"/api/attachments/{id}\";");
    // Une action ne rend jamais un fichier, ni ne le lit dans une variable.
    let action = |body: &str| {
        format!("action a(booking_id id, doc file = null) as begin {body} end; policy a: owns_booking(:booking_id);")
    };
    for body in [
        "return :doc as doc;",
        "let d = :doc;",
        "let d = select a.doc from attachments a where a.id = :booking_id;",
        "let d = insert into attachments (booking_id, doc) values (:booking_id, :doc) returning doc;",
        "check :doc = :doc else 'x';",
        "return file_name(:doc) || :doc as n;",
    ] {
        let got = errors(&action(body), BOOKING, TOML);
        assert!(got.iter().any(|e| e.0 == "E0219"), "{body}\n-> {got:#?}");
    }
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : `:doc is not null`
    // se lit dans une action ; il était refusé (E0219).
    program(&action("check :doc is not null else 'x';"));
    // Les trois fonctions, elles, se lisent partout dans une action.
    program(&action(
        "check file_size(:doc) is null or file_size(:doc) < 1000 else 'big'; let n = file_name(:doc); return :n as name, file_size(:doc) as bytes, file_type(:doc) as kind;",
    ));
}

/// Point 7 : un contenu appartient à une ligne. Il vient d'un paramètre de
/// l'action, jamais de la colonne d'une autre ligne.
#[test]
fn a_file_is_stored_from_a_parameter_only() {
    let action = |body: &str| {
        format!("action a(booking_id id, id id, doc file) as begin {body} end; policy a: owns_booking(:booking_id);")
    };
    for body in [
        // `insert ... select` d'une colonne `file`.
        "insert into attachments (booking_id, doc) select a.booking_id, a.doc from attachments a where a.id = :id;",
        "insert into attachments (booking_id, doc) select a.booking_id, :doc from attachments a where a.id = :id;",
        // La colonne d'une ligne recopiée sur elle-même ou calculée.
        "update attachments set doc = doc where id = :id and booking_id = :booking_id;",
        "update attachments set doc = coalesce(:doc, doc) where id = :id and booking_id = :booking_id;",
        "insert into attachments (booking_id, doc) values (:booking_id, coalesce(:doc, :doc));",
    ] {
        let got = errors(&action(body), BOOKING, TOML);
        assert!(got.iter().any(|e| e.0 == "E0219"), "{body}\n-> {got:#?}");
    }
    // Un texte n'est pas un fichier, un fichier n'est pas un texte.
    for body in [
        "insert into attachments (booking_id, doc) values (:booking_id, 'abc');",
        "insert into bookings (client, label) values (session.user_id, :doc);",
        // `null` dans une colonne `not null`.
        "update attachments set doc = null where id = :id and booking_id = :booking_id;",
    ] {
        let got = errors(&action(body), BOOKING, TOML);
        assert!(
            got.iter().any(|e| matches!(e.0, "E0205" | "E0219")),
            "{body}\n-> {got:#?}"
        );
    }
    // Remplacer, ou retirer d'une colonne nullable.
    program(&format!(
        "table notes (id id primary key, booking_id id not null references bookings(id) on delete cascade, scan file);
         {}",
        action(
            "update attachments set doc = :doc where id = :id and booking_id = :booking_id;
             update notes set scan = null where id = :id and booking_id = :booking_id;
             update notes set scan = :doc where id = :id and booking_id = :booking_id;
             insert into notes (booking_id) values (:booking_id);"
        )
    ));
}

/// Point 4 : `download`.
#[test]
fn download_declarations_are_checked() {
    for (code, decl) in [
        (
            "E0605",
            "download \"/api/files/{id}\" (id id) from attachment_file(id => :id);",
        ),
        (
            "E0605",
            "download \"/static/{id}\" (id id) from attachment_file(id => :id);",
        ),
        (
            "E0605",
            "download \"/_lingot/{id}\" (id id) from attachment_file(id => :id);",
        ),
        (
            "E0605",
            "download \"files/{id}\" (id id) from attachment_file(id => :id);",
        ),
        ("E0605", "download \"/files/{id}\" () from attachment_file(id => 1);"),
        (
            "E0605",
            "download \"/files/{id}\" (id id = 1) from attachment_file(id => :id);",
        ),
        // La vue ne rend pas un fichier.
        ("E0605", "download \"/files/{id}\" (id id) from booking(id => :id);"),
        ("E0211", "download \"/files/{id}\" (id id) from nope(id => :id);"),
        // Arguments : mêmes règles qu'un `load`.
        ("E0212", "download \"/files/{id}\" (id id) from attachment_file();"),
        (
            "E0212",
            "download \"/files/{id}\" (id id) from attachment_file(nope => :id);",
        ),
        (
            "E0203",
            "download \"/files/{id}\" (id id) from attachment_file(id => :other);",
        ),
        (
            "E0205",
            "download \"/files/{id}\" (id text) from attachment_file(id => :id);",
        ),
        // Conflits de routes, avec une page ou un autre téléchargement.
        (
            "E0602",
            "download \"/bookings/{x}\" (x id) from attachment_file(id => :x);",
        ),
        (
            "E0602",
            "download \"/attachments/{x}\" (x id) from attachment_file(id => :x);",
        ),
        ("E0101", "download \"/files/{id}\" (id id) attachment_file(id => :id);"),
        ("E0101", "download \"/files/{id}\" (id id) from attachment_file(:id);"),
        // Une vue `operator` n'a pas d'utilisateur.
        (
            "E0306",
            "view any_file(id id) returns one as select a.doc from attachments a where a.id = :id; policy any_file: operator; download \"/ops/{id}\" (id id) from any_file(id => :id);",
        ),
    ] {
        refused(code, decl);
    }
    // Un second chemin pour la même vue, avec un argument littéral.
    let p = program("download \"/first\" () from attachment_file(id => 1);");
    assert_eq!(p.downloads.len(), 2);
    assert_eq!(p.downloads[1].args, [ArgSrc::Const(Value::Id(1))]);
}

/// Point 5 : une action à fichier ne s'appelle que par un formulaire, dont
/// le champ est un `<input type="file">`, et réciproquement.
#[test]
fn a_file_action_is_called_by_a_form_only() {
    refused(
        "E0603",
        "expose action attach as post \"/api/bookings/{booking_id}/files\";",
    );
    refused(
        "E0604",
        "action purge(doc file = null) as begin delete from attachments; end; policy purge: operator; schedule purge every interval '1 hour';",
    );
    let form = |inner: &str| {
        format!(
            "<form lingot-action=\"attach\"><input type=\"hidden\" name=\"booking_id\" value=\"{{{{booking.id}}}}\">{inner}</form>"
        )
    };
    for (code, inner) in [
        // Champ absent, champ qui n'est pas un champ fichier.
        ("E0504", ""),
        ("E0507", "<input name=\"doc\">"),
        ("E0507", "<input type=\"text\" name=\"doc\">"),
        ("E0507", "<textarea name=\"doc\"></textarea>"),
        ("E0507", "<input type=\"{{booking.label}}\" name=\"doc\">"),
        // Deux champs, ou plusieurs fichiers dans un champ.
        (
            "E0507",
            "<input type=\"file\" name=\"doc\"><input type=\"file\" name=\"doc\">",
        ),
        ("E0507", "<input type=\"file\" name=\"doc\" multiple>"),
        // Un champ fichier pour un paramètre qui n'en est pas un.
        (
            "E0507",
            "<input type=\"file\" name=\"doc\"><input type=\"file\" name=\"booking_id\">",
        ),
        (
            "E0503",
            "<input type=\"file\" name=\"doc\"><input type=\"file\" name=\"other\">",
        ),
    ] {
        let got = errors("", &form(inner), TOML);
        assert!(got.iter().any(|e| e.0 == code), "{inner}\n-> {got:#?}");
    }
    // L'encodage est celui que Lingot écrit.
    let got = errors(
        "",
        "<form lingot-action=\"attach\" enctype=\"text/plain\"><input type=\"hidden\" name=\"booking_id\" value=\"1\"><input type=\"file\" name=\"doc\"></form>",
        TOML,
    );
    assert!(got.iter().any(|e| e.0 == "E0507"), "{got:#?}");
    let got = errors(
        "",
        &form("<input type=\"file\" name=\"doc\"><button formenctype=\"text/plain\">ok</button>"),
        TOML,
    );
    assert!(got.iter().any(|e| e.0 == "E0507"), "{got:#?}");
    // `TYPE=FILE` en majuscules est le même champ.
    let res = check(&app("", &form("<input TYPE=\"FILE\" name=\"doc\">"), TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Point 9 : le contrôle des écritures ne change pas. Un `file` ne désigne
/// aucune ligne : il ne couvre rien.
#[test]
fn the_write_check_is_unchanged() {
    refused(
        "E0305",
        "action swap(id id, doc file) as begin update attachments set doc = :doc where id = :id; end; policy swap: authenticated;",
    );
    refused(
        "E0305",
        "action drop_file(id id) as begin delete from attachments where id = :id; end; policy drop_file: authenticated;",
    );
    program(
        "action swap(id id, doc file) as begin update attachments set doc = :doc where id = :id; end; policy swap: authenticated unscoped (attachments);
         action drop_file(booking_id id) as begin delete from attachments where booking_id = :booking_id; end; policy drop_file: owns_booking(:booking_id);",
    );
}

/// Le plan nomme les fonctions d'un filtre.
#[test]
fn explain_shows_the_file_functions() {
    let p = program(
        "view big(booking_id id) as select a.id from attachments a where a.booking_id = :booking_id and file_size(a.doc) > 10 and file_type(a.doc) = 'pdf' and file_name(a.doc) <> '' limit 5; policy big: can_see_booking(:booking_id);",
    );
    let plan = lingot_check::report::explain(&p, "big").unwrap().plan.join("\n");
    for f in [
        "file_name(attachments.doc)",
        "file_size(attachments.doc)",
        "file_type(attachments.doc)",
    ] {
        assert!(plan.contains(f), "{plan}");
    }
}
