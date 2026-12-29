//! 13 décembre 2026 : la limite d'une colonne `text` se relève par
//! `max_bytes <n>` dans le schéma. Ce que la vérification accepte, ce
//! qu'elle refuse (E0209), ce que le corps d'une requête y gagne (E0130),
//! et ce que `lingot access` en dit.

use lingot_check::{SourceSet, check, report};

const TOML: &str = "name = \"txt\"\n[data]\npath = \"data/t.redb\"\n";

fn app(toml: &str, source: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), source.to_string())],
        ..Default::default()
    }
}

fn notes(body: &str) -> String {
    format!(
        "
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null default '',
  {body}
);
action paste(body text) as begin
  insert into notes (body) values (:body);
end;
policy paste: authenticated;
action tidy(id id, body text) as begin
  update notes set body = trim(:body) where id = :id and owner = session.user_id;
end;
policy tidy: authenticated;
action retitle(id id, title text) as begin
  update notes set title = :title where id = :id and owner = session.user_id;
end;
policy retitle: authenticated;
"
    )
}

fn ok(toml: &str, source: &str) -> lingot_check::ir::Program {
    let r = check(&app(toml, source));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// L'unique erreur de `source` : (code, message, correction).
fn refused(toml: &str, source: &str) -> (String, String, String) {
    let r = check(&app(toml, source));
    assert_eq!(r.errors.len(), 1, "{:#?}", r.errors);
    let e = &r.errors[0];
    assert!(e.line > 0 && !e.fix.is_empty(), "{e:#?}");
    (e.code.to_string(), e.message.clone(), e.fix.clone())
}

#[test]
fn a_text_column_declares_a_higher_limit() {
    // Avant ou après les autres contraintes.
    for body in [
        "body text max_bytes 4194304 not null",
        "body text not null max_bytes 4194304",
        "body text not null default '' max_bytes 4194304",
    ] {
        let p = ok(TOML, &notes(body));
        let t = p.schema.tables.iter().find(|t| t.name == "notes").unwrap();
        let c = t.cols.iter().find(|c| c.name == "body").unwrap();
        assert_eq!((c.max_bytes, c.text_limit()), (Some(4 << 20), 4 << 20), "{body}");
        let title = t.cols.iter().find(|c| c.name == "title").unwrap();
        assert_eq!((title.max_bytes, title.text_limit()), (None, 1 << 20));
    }
    // Les deux bornes admises : un octet au-dessus du défaut, le plafond.
    ok(TOML, &notes("body text not null max_bytes 1048577"));
    ok(
        "name = \"txt\"\n[data]\npath = \"data/t.redb\"\n[uploads]\nmax_request_bytes = 51380224\n",
        &notes("body text not null max_bytes 16777216"),
    );
}

#[test]
fn the_limit_is_not_a_migration() {
    // Relever ou baisser ne change ni le modèle ni l'empreinte du schéma :
    // c'est une règle d'écriture, les lignes présentes ne bougent pas.
    let a = ok(TOML, &notes("body text not null"));
    let b = ok(TOML, &notes("body text not null max_bytes 4194304"));
    let model = |p: &lingot_check::ir::Program| lingot_store::migrate::Model::of(&p.schema);
    assert_eq!(model(&a), model(&b));
}

#[test]
fn max_bytes_is_refused_where_it_means_nothing() {
    // Sur un autre type.
    for (decl, ty) in [
        ("body text not null,\n  n int max_bytes 2000000", "n"),
        ("body text not null,\n  doc json max_bytes 2000000", "doc"),
        ("body text not null,\n  f file max_bytes 2000000", "f"),
    ] {
        let (code, msg, fix) = refused(TOML, &notes(decl));
        assert_eq!(code, "E0209");
        assert_eq!(msg, format!("`max_bytes` on column `{ty}`, which is not a `text`"));
        assert!(
            fix.contains("remove `max_bytes`") && fix.contains("`[uploads] max_file_bytes`"),
            "{fix}"
        );
    }
    // Qui n'ouvre rien : la limite n'est pas une validation. Rapport n° 67
    // (m2) : le seuil est le corps d'une requête (64 Kio), plus le défaut
    // de la colonne (1 Mio). Entre les deux, `max_bytes` ouvre le corps.
    for n in ["0", "2000", "65536"] {
        let (code, msg, fix) = refused(TOML, &notes(&format!("body text not null max_bytes {n}")));
        assert_eq!(code, "E0209");
        assert_eq!(
            msg,
            format!(
                "`max_bytes {n}` on column `body` opens nothing: the body of a request already carries 65536 bytes"
            )
        );
        assert!(
            fix.contains("between 65537 and 16777216") && fix.contains("check length(:body) <= 2000 else 'too_long';"),
            "{fix}"
        );
    }
    ok(TOML, &notes("body text not null max_bytes 1048576"));
    // Au-dessus du plafond : la voie `file` est nommée.
    let (code, msg, fix) = refused(TOML, &notes("body text not null max_bytes 16777217"));
    assert_eq!(code, "E0209");
    assert_eq!(
        msg,
        "`max_bytes 16777217` on column `body` is above what a `text` column can keep: 16777216 bytes (16 MiB)"
    );
    assert!(
        fix.contains("`max_bytes 16777216` at most") && fix.contains("a `file` column"),
        "{fix}"
    );
}

#[test]
fn max_bytes_wants_a_number_and_comes_once() {
    for decl in [
        "body text not null max_bytes",
        "body text not null max_bytes '4MiB'",
        "body text not null max_bytes -1",
    ] {
        let r = check(&app(TOML, &notes(decl)));
        assert!(!r.errors.is_empty(), "{decl}");
        assert!(r.errors.iter().all(|e| !e.fix.is_empty()), "{:#?}", r.errors);
    }
}

#[test]
fn the_body_of_a_request_follows_the_column_it_fills() {
    let p = ok(TOML, &notes("body text not null max_bytes 4194304"));
    let body = |name: &str| {
        let a = p.actions.iter().find(|a| a.name == name).unwrap();
        (a.text_room(&p.schema), a.body_bytes(&p.schema))
    };
    // Le paramètre écrit tel quel : 64 Kio, plus trois fois la colonne.
    assert_eq!(body("paste"), (4 << 20, 65_536 + 3 * (4 << 20)));
    // Rapport n° 67 (m4) : pris dans le calcul de la valeur écrite, le
    // paramètre ouvre le corps de même (le texte calculé suit la colonne).
    assert_eq!(body("tidy"), (4 << 20, 65_536 + 3 * (4 << 20)));
    // Écrit dans une colonne ordinaire : la borne de toujours.
    assert_eq!(body("retitle"), (0, 65_536));
    // Sans colonne relevée, rien ne change pour personne.
    let p = ok(TOML, &notes("body text not null"));
    assert!(p.actions.iter().all(|a| a.body_bytes(&p.schema) == 65_536));
}

#[test]
fn a_request_bound_under_the_column_is_refused_and_names_the_key() {
    // Le plafond d'une requête (32 Mio par défaut) passe sous le corps
    // d'une action qui remplit une colonne de 16 Mio : sans cette erreur,
    // une valeur admise par la colonne serait refusée en chemin.
    let (code, msg, fix) = refused(TOML, &notes("body text not null max_bytes 16777216"));
    assert_eq!(code, "E0130");
    assert!(
        msg.contains("action `paste` fills `text` columns raised by `max_bytes` (16777216 bytes)")
            && msg.contains("50397184 bytes")
            && msg.contains("`[uploads] max_request_bytes` = 33554432"),
        "{msg}"
    );
    assert!(fix.contains("max_request_bytes = "), "{fix}");
    // La clé relevée comme le dit la correction : accepté.
    let n: usize = fix
        .split("max_request_bytes = ")
        .nth(1)
        .and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|x| x.parse().ok())
        .unwrap_or_else(|| panic!("{fix}"));
    assert!(n >= 50_397_184, "{fix}");
    ok(
        &format!("{TOML}[uploads]\nmax_request_bytes = {n}\n"),
        &notes("body text not null max_bytes 16777216"),
    );
    // Abaissée par l'application sous une colonne de 4 Mio : même refus.
    let (code, msg, _) = refused(
        &format!("{TOML}[uploads]\nmax_file_bytes = 1048576\nmax_request_bytes = 2097152\n"),
        &notes("body text not null max_bytes 4194304"),
    );
    assert_eq!(code, "E0130");
    assert!(msg.contains("action `paste`") && msg.contains("2097152"), "{msg}");
}

#[test]
fn lingot_access_lists_the_raised_columns() {
    let plain = ok(TOML, &notes("body text not null"));
    assert!(report::raised_columns(&plain).is_empty());
    assert!(!report::access_text(&plain).contains("column limits"));
    assert!(!report::access_json(&plain).contains("max_bytes"));

    let p = ok(TOML, &notes("body text not null max_bytes 4194304"));
    assert_eq!(report::raised_columns(&p), [("notes.body".to_string(), 4 << 20)]);
    let text = report::access_text(&p);
    assert!(
        text.contains("column limits (schema, `text` columns declared with `max_bytes`; a row is read and written whole)\n  notes.body max_bytes = 4194304 (default 1048576)\n"),
        "{text}"
    );
    let json = report::access_json(&p);
    assert!(
        json.contains("{\"name\":\"notes.body max_bytes\",\"kind\":\"setting\",\"value\":4194304,\"default\":1048576}"),
        "{json}"
    );
}

#[test]
fn a_table_with_history_keeps_the_limit_in_its_copy() {
    let src = notes("body text not null max_bytes 4194304").replace("\n);", "\n) with history;");
    let p = ok(TOML, &src);
    let h = p
        .schema
        .tables
        .iter()
        .find(|t| lingot_store::schema::history_base(&t.name) == Some("notes"))
        .expect("the history table");
    let c = h.cols.iter().find(|c| c.name == "body").unwrap();
    assert_eq!(c.text_limit(), 4 << 20);
    // La copie n'est pas une seconde ligne du rapport.
    assert_eq!(report::raised_columns(&p).len(), 1);
}

#[test]
fn a_parameter_passed_through_a_let_still_opens_the_body() {
    // Retours de Notes v0.3 (29 décembre 2026) : `let b = trim(:body)` puis
    // `values (:b)` laissait le corps à 64 Kio, et 20 000 « é » envoyés par
    // un formulaire (120 000 octets encodés) répondaient 413. Le `let`
    // compte désormais, pour la limite de la colonne bornée à ce qu'un
    // `let` tient (65 536 octets).
    let extra = "
action clean(body text, title text) as begin
  let b = trim(:body);
  let c = lower(:b);
  insert into notes (body, title) values (:c, :title);
end;
policy clean: authenticated;
";
    let p = ok(
        TOML,
        &format!("{}{extra}", notes("body text not null max_bytes 4194304")),
    );
    let a = p.actions.iter().find(|a| a.name == "clean").unwrap();
    assert_eq!(a.text_room(&p.schema), 65_536);
    assert_eq!(a.body_bytes(&p.schema), 65_536 + 3 * 65_536);
}
