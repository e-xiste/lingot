//! Troisième tranche, à l'exécution : concaténation `||` et ses conversions,
//! `upper`, `trim`, `lpad`, taille d'un texte calculé, borne d'index par une
//! expression de texte, et lecture d'une valeur dans une action
//! (`let nom = select ...`).
//!
//! Le fuseau de Paris est posé pour tout le fichier : la forme texte d'un
//! `timestamp` reste en UTC, celle de l'API JSON.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::ExecError;
use lingot_store::Store;
use lingot_store::tz::{self, Tz};
use lingot_store::value::{parse_date, parse_timestamp};

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n";

const SOURCE: &str = "
enum kind ('revision', 'repair');
table services (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  code text not null,
  label text,
  cents int not null,
  max_uses int not null default 1,
  uses int not null default 0,
  kind kind not null default 'revision',
  day date,
  at timestamp,
  unique (code)
);
table files (
  id id primary key,
  service_id id not null references services(id) on delete cascade,
  name text not null,
  unique (service_id, name)
);
table messages (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  body text not null
);
action add(code text, cents int, label text = null, kind kind = 'revision', day date = null, at timestamp = null,
           max_uses int = 1) as
begin
  let id = insert into services (owner, code, label, cents, kind, day, at, max_uses)
           values (session.user_id, upper(trim(:code)), :label, :cents, :kind, :day, :at, :max_uses) returning id;
  return :id as id, upper(trim(:code)) as code;
end;
policy add: authenticated;
view shown(id id, n int = null) returns one as
  select (s.cents / 100) || ',' || lpad(s.cents % 100, 2, '0') || ' €' as amount,
         s.code || '/' || s.cents as with_int, '' || s.day as day, '' || s.at as at, s.kind || '' as kind,
         s.label || '!' as with_null_column, s.code || :n as with_null_param,
         s.cents + 1 || '' as sum_first, 'n' || s.cents * 2 as product_first,
         s.code || '-' || s.cents = 'A-' || s.cents as compared,
         upper(s.label) as up, trim(s.label) as tr, length(s.label) as len, length(trim(s.label)) as trimmed_len
  from services s where s.id = :id and s.owner = session.user_id;
policy shown: authenticated;
view padded(id id) returns one as
  select lpad(s.code, 5, '.') as short, lpad(s.code, 1, '.') as longer, lpad(s.label, 3, 'é') as accents,
         lpad(s.cents, 6, '0') as number, lpad(s.cents, 2, '0') as wide_number, lpad(s.label, 100, ' ') as hundred
  from services s where s.id = :id and s.owner = session.user_id;
policy padded: authenticated;
view by_code(code text) returns one as
  select s.id, s.label from services s where s.code = upper(trim(:code)) and s.owner = session.user_id;
policy by_code: authenticated;
view grow(id id, a text, b text) returns one as
  select :a || :b as joined, upper(:a) as up, trim(:a) as tr, lpad(:a, 3, 'x') as pad
  from services s where s.id = :id and s.owner = session.user_id;
policy grow: authenticated;
action notify(service_id id) as
begin
  let body = select s.kind || ', ' || s.at || ', ' || (s.cents / 100) || ',' || lpad(s.cents % 100, 2, '0') || ' €'
             from services s where s.id = :service_id;
  check :body is not null else 'not_found';
  let id = insert into messages (owner, body) values (session.user_id, coalesce(:body, '')) returning id;
  return :body as body, :id as id;
end;
policy notify: authenticated;
action attach(service_id id, name text) as
begin
  let n = select count(*) from files f where f.service_id = :service_id;
  check :n < 3 else 'too_many';
  insert into files (service_id, name) values (:service_id, lpad(:n + 1, 2, '0') || '-' || trim(:name));
  let after = select count(*) from files f where f.service_id = :service_id;
  let last = select max(f.name) from files f where f.service_id = :service_id;
  return :n as before, :after as after, :last as last;
end;
policy attach: authenticated;
action redeem(code text, percent int) as
begin
  let max = select s.max_uses from services s where s.code = upper(trim(:code));
  let uses = select s.uses from services s where s.code = upper(trim(:code));
  let price = select s.cents from services s where s.code = upper(trim(:code));
  check :max is not null else 'unknown_code';
  check :uses < :max else 'used_up';
  update services set uses = uses + 1 where code = upper(trim(:code)) and owner = session.user_id;
  let now_used = select s.uses from services s where s.code = upper(trim(:code));
  return :price - (:price * :percent + 50) / 100 as due, :now_used as uses;
end;
policy redeem: authenticated;
action totals(service_id id) as
begin
  let n = select count(*) from files f where f.service_id = :service_id;
  let named = select count(f.name) filter (where f.name <> '01-a') from files f where f.service_id = :service_id;
  let total = select sum(s.cents) from services s where s.owner = session.user_id;
  let safe = select coalesce(sum(s.cents), 0) from services s where s.owner = session.user_id;
  let cheapest = select min(s.cents) from services s where s.owner = session.user_id;
  let price = select s.cents from services s where s.id = :service_id;
  let owned = select s.cents from services s where s.id = :service_id and s.owner = session.user_id;
  let service = select s.code from files f join services s on s.id = f.service_id
                where f.service_id = :service_id and f.name = '01-a';
  return :n as n, :named as named, :total as total, :safe as safe, :cheapest as cheapest, :price as price,
         :owned as owned, :service as service;
end;
policy totals: authenticated;
action grow_label(id id, times int) as
begin
  insert into messages (owner, body) values (session.user_id, 'marker');
  update services set label = label || label where id = :id and owner = session.user_id;
  let size = select length(s.label) from services s where s.id = :id;
  check :size <= :times else 'stop';
end;
policy grow_label: authenticated;
view my_messages() as
  select m.id, m.body from messages m where m.owner = session.user_id order by m.id limit 100;
policy my_messages: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    tz::set(Tz::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap());
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@x.io");
    (app, user)
}

fn int(n: i64) -> Value {
    Value::Int(n)
}

fn overflow() -> ExecError {
    failed("overflow")
}

/// Paramètres de `add`, dans l'ordre.
struct Service<'a> {
    code: &'a str,
    cents: i64,
    label: Value,
    kind: u8,
    day: Value,
    at: Value,
    max_uses: i64,
}

impl Default for Service<'_> {
    fn default() -> Self {
        Service {
            code: "A",
            cents: 1492,
            label: Value::Null,
            kind: 0,
            day: Value::Null,
            at: Value::Null,
            max_uses: 1,
        }
    }
}

fn add(app: &App, user: u64, s: Service) -> u64 {
    let out = app
        .act(
            "add",
            &[
                text(s.code),
                int(s.cents),
                s.label,
                Value::Enum(s.kind),
                s.day,
                s.at,
                int(s.max_uses),
            ],
            Some(user),
        )
        .unwrap();
    match out.as_slice() {
        [Value::Id(n), _] => *n,
        other => panic!("{other:?}"),
    }
}

fn shown(app: &App, user: u64, service: u64, n: Value) -> Vec<Value> {
    app.view("shown", &[id(service), n], user).unwrap().remove(0)
}

#[test]
fn an_amount_in_cents_reads_as_euros() {
    let (app, user) = app("text-amount");
    for (i, (cents, want)) in [
        (1492, "14,92 €"),
        (5, "0,05 €"),
        (125_000, "1250,00 €"),
        (0, "0,00 €"),
        (100, "1,00 €"),
        (99, "0,99 €"),
        (1_000_000_007, "10000000,07 €"),
    ]
    .into_iter()
    .enumerate()
    {
        let s = add(
            &app,
            user,
            Service {
                code: &format!("c{i}"),
                cents,
                ..Default::default()
            },
        );
        assert_eq!(shown(&app, user, s, Value::Null)[0], text(want), "{cents}");
    }
}

#[test]
fn every_conversion_and_null() {
    let (app, user) = app("text-conversions");
    let s = add(
        &app,
        user,
        Service {
            code: " a ",
            cents: -1492,
            label: text("\u{a0}\tÉcole d'été ß \u{3000}"),
            kind: 1,
            day: Value::Date(parse_date("2027-03-02").unwrap()),
            // 10 h à Paris : le texte reste en UTC, comme dans l'API JSON.
            at: Value::Ts(parse_timestamp("2027-03-02T10:00:00+01:00").unwrap()),
            ..Default::default()
        },
    );
    let row = shown(&app, user, s, int(7));
    assert_eq!(
        row[1..],
        [
            text("A/-1492"),              // text || int, négatif compris
            text("2027-03-02"),           // date : AAAA-MM-JJ
            text("2027-03-02T09:00:00Z"), // timestamp : RFC 3339, UTC
            text("repair"),               // énumération : sa valeur
            text("\u{a0}\tÉcole d'été ß \u{3000}!"),
            text("A7"),
            text("-1491"),     // `+` lie plus fort que `||`
            text("n-2984"),    // `*` aussi, à droite
            Value::Bool(true), // `||` lie plus fort que `=`
            // Majuscules Unicode : `ß` devient `SS`.
            text("\u{a0}\tÉCOLE D'ÉTÉ SS \u{3000}"),
            // Espaces blancs Unicode retirés aux deux bouts, pas au milieu.
            text("École d'été ß"),
            // `length` compte des caractères, pas des octets.
            int(17),
            int(13),
        ]
    );
    // Un instant avec des microsecondes les garde, comme dans l'API JSON.
    let precise = add(
        &app,
        user,
        Service {
            code: "p",
            at: Value::Ts(parse_timestamp("2027-03-02T09:00:00.25Z").unwrap()),
            ..Default::default()
        },
    );
    assert_eq!(
        shown(&app, user, precise, Value::Null)[3],
        text("2027-03-02T09:00:00.250000Z")
    );
    // `null` se propage : colonne nulle, paramètre nul, fonctions comprises.
    let bare = add(
        &app,
        user,
        Service {
            code: "b",
            ..Default::default()
        },
    );
    let row = shown(&app, user, bare, Value::Null);
    assert_eq!(row[2], Value::Null); // '' || date nulle
    assert_eq!(row[3], Value::Null); // '' || timestamp nul
    assert_eq!(row[5], Value::Null); // label nul || '!'
    assert_eq!(row[6], Value::Null); // code || :n nul
    assert_eq!(row[10..], [Value::Null, Value::Null, Value::Null, Value::Null]);
    assert_eq!(row[0], text("14,92 €"));
}

#[test]
fn lpad_pads_and_never_truncates() {
    let (app, user) = app("text-lpad");
    let s = add(
        &app,
        user,
        Service {
            code: "abc",
            cents: 42,
            label: text("né"),
            ..Default::default()
        },
    );
    let row = app.view("padded", &[id(s)], user).unwrap().remove(0);
    assert_eq!(
        row,
        vec![
            text("..ABC"),  // court : complété à gauche
            text("ABC"),    // plus long : rendu tel quel, jamais tronqué
            text("éné"),    // compte des caractères, pas des octets
            text("000042"), // un `int` est converti d'abord
            text("42"),     // exactement la largeur : inchangé
            text(&format!("{}né", " ".repeat(98))),
        ]
    );
    // Négatif : le signe est un caractère comme un autre.
    let neg = add(
        &app,
        user,
        Service {
            code: "n",
            cents: -5,
            ..Default::default()
        },
    );
    let row = app.view("padded", &[id(neg)], user).unwrap().remove(0);
    assert_eq!(row[3..5], [text("0000-5"), text("-5")]);
    // Nul : nul.
    assert_eq!(row[2], Value::Null);
    // Reste d'un montant négatif : `%` garde le signe, `lpad` ne le cache pas.
    assert_eq!(shown(&app, user, neg, Value::Null)[0], text("0,-5 €"));
}

#[test]
fn a_computed_text_over_the_size_limit_is_an_overflow() {
    let (app, user) = app("text-size");
    let s = add(&app, user, Service::default());
    let grow = |a: &str, b: &str| app.view("grow", &[id(s), text(a), text(b)], user);
    let half = "é".repeat(TEXT_MAX_BYTES / 4); // deux octets par caractère
    // Exactement la limite : admis.
    let row = grow(&half, &half).unwrap().remove(0);
    assert!(matches!(&row[0], Value::Text(t) if t.len() == TEXT_MAX_BYTES));
    // Un octet de plus : `overflow`, dans une concaténation.
    assert_eq!(grow(&half, &format!("{half}x")), Err(overflow()));
    assert_eq!(grow(&format!("{half}x"), &half), Err(overflow()));
    // `upper` peut allonger un texte (`ß` devient `SS`).
    let sharp = "ß".repeat(TEXT_MAX_BYTES / 2);
    assert!(grow(&sharp, "").is_ok());
    assert_eq!(grow(&format!("{sharp}ß"), ""), Err(overflow()));
    // `trim` et `lpad` d'un texte déjà trop grand.
    let big = "x".repeat(TEXT_MAX_BYTES + 1);
    assert_eq!(grow(&big, ""), Err(overflow()));
    assert!(grow(&big[1..], "").is_ok());
    // Dans une action : tout est défait, y compris l'insertion qui précède.
    let labelled = add(
        &app,
        user,
        Service {
            code: "big",
            label: text(&"x".repeat(TEXT_MAX_BYTES / 2)),
            ..Default::default()
        },
    );
    // Rapport n° 67 (m4) : le texte calculé dans le `set` suit la limite de
    // la colonne où il s'écrit (1 Mio au défaut), plus les 64 Kio d'un
    // calcul libre : 32 Kio doublent cinq fois, la sixième déborde.
    for _ in 0..5 {
        app.act("grow_label", &[id(labelled), int(1 << 30)], Some(user))
            .unwrap();
    }
    let before = app.fingerprint();
    assert_eq!(
        app.act("grow_label", &[id(labelled), int(1 << 30)], Some(user)),
        Err(overflow())
    );
    assert!(before == app.fingerprint(), "the overflowing action wrote something");
    assert_eq!(app.view("my_messages", &[], user).unwrap().len(), 5);
}

#[test]
fn a_text_expression_bounds_the_unique_index() {
    let (app, user) = app("text-bound");
    for i in 0..20 {
        add(
            &app,
            user,
            Service {
                code: &format!("c{i}"),
                label: text(&format!("label {i}")),
                ..Default::default()
            },
        );
    }
    // Le code est normalisé à l'écriture comme à la lecture : une ligne lue.
    let r = app.view_at("by_code", &[text("  c7\t")], Some(user), None).unwrap();
    assert_eq!(r.rows[0][1], text("label 7"));
    assert_eq!(r.rows_read, 1);
    // Aucune ligne : aucune lecture.
    assert_eq!(
        app.view_at("by_code", &[text("zz")], Some(user), None),
        Err(ExecError::NotFound)
    );
    // Deux codes égaux après normalisation : la contrainte `unique` les voit.
    assert_eq!(
        app.act(
            "add",
            &[
                text(" C7 "),
                int(1),
                Value::Null,
                Value::Enum(0),
                Value::Null,
                Value::Null,
                int(1)
            ],
            Some(user)
        ),
        Err(failed("unique_violation"))
    );
}

#[test]
fn let_select_reads_aggregates_rows_and_missing_rows() {
    let (app, user) = app("let-read");
    let other = app.user("b@x.io");
    let totals = |service: u64, who: u64| app.act("totals", &[id(service)], Some(who)).unwrap();
    // Sans ligne : `count` vaut 0, `sum`, `min` et une ligne absente valent `null`.
    assert_eq!(
        totals(999, user),
        vec![
            int(0),
            int(0),
            Value::Null,
            int(0),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null
        ]
    );
    let a = add(&app, user, Service::default());
    let b = add(
        &app,
        user,
        Service {
            code: "b",
            cents: 8,
            ..Default::default()
        },
    );
    app.act("attach", &[id(a), text("a")], Some(user)).unwrap();
    app.act("attach", &[id(a), text("b")], Some(user)).unwrap();
    assert_eq!(
        totals(a, user),
        vec![
            int(2),    // count(*)
            int(1),    // count(c) filter (where ...)
            int(1500), // sum
            int(1500), // coalesce(sum, 0)
            int(8),    // min
            int(1492), // valeur d'une ligne, par `id`
            int(1492), // la même, filtrée par le propriétaire
            text("A"), // par une contrainte `unique`, à travers une jointure
        ]
    );
    // Un autre utilisateur : ses agrégats sont vides, la ligne filtrée est absente.
    let row = totals(a, other);
    assert_eq!(row[2..5], [Value::Null, int(0), Value::Null]);
    assert_eq!(row[5..7], [int(1492), Value::Null]);
    let _ = b;
}

#[test]
fn let_select_sees_the_writes_of_its_own_action() {
    let (app, user) = app("let-writes");
    let s = add(&app, user, Service::default());
    // Avant l'insertion : n ; après : n + 1, et le nom que l'action vient d'écrire.
    assert_eq!(
        app.act("attach", &[id(s), text(" plan.pdf ")], Some(user)),
        Ok(vec![int(0), int(1), text("01-plan.pdf")])
    );
    assert_eq!(
        app.act("attach", &[id(s), text("photo")], Some(user)),
        Ok(vec![int(1), int(2), text("02-photo")])
    );
    assert_eq!(
        app.act("attach", &[id(s), text("devis")], Some(user)),
        Ok(vec![int(2), int(3), text("03-devis")])
    );
    // Au-delà de trois pièces : refusé par le `check` sur la valeur lue, rien n'est écrit.
    let before = app.fingerprint();
    assert_eq!(
        app.act("attach", &[id(s), text("de trop")], Some(user)),
        Err(failed("too_many"))
    );
    assert!(before == app.fingerprint());
    // Une autre ligne a son propre compte.
    let t = add(
        &app,
        user,
        Service {
            code: "t",
            ..Default::default()
        },
    );
    assert_eq!(
        app.act("attach", &[id(t), text("x")], Some(user)),
        Ok(vec![int(0), int(1), text("01-x")])
    );
}

#[test]
fn a_maximum_read_from_a_row_and_a_computed_discount() {
    let (app, user) = app("let-redeem");
    add(
        &app,
        user,
        Service {
            code: "promo",
            cents: 1999,
            max_uses: 2,
            ..Default::default()
        },
    );
    // Prix copié de la ligne, remise de 15 % arrondie : 1999 - 300.
    let redeem = |code: &str| app.act("redeem", &[text(code), int(15)], Some(user));
    assert_eq!(redeem(" promo "), Ok(vec![int(1699), int(1)]));
    assert_eq!(redeem("PROMO"), Ok(vec![int(1699), int(2)]));
    // Le maximum lu dans la ligne est atteint.
    let before = app.fingerprint();
    assert_eq!(redeem("promo"), Err(failed("used_up")));
    // Code inconnu : la valeur lue est `null`, le `check` le dit.
    assert_eq!(redeem("nope"), Err(failed("unknown_code")));
    assert!(before == app.fingerprint());
}

#[test]
fn a_message_body_is_composed_from_a_row() {
    let (app, user) = app("let-message");
    let s = add(
        &app,
        user,
        Service {
            at: Value::Ts(parse_timestamp("2027-03-02T09:00:00Z").unwrap()),
            ..Default::default()
        },
    );
    let out = app.act("notify", &[id(s)], Some(user)).unwrap();
    assert_eq!(out[0], text("revision, 2027-03-02T09:00:00Z, 14,92 €"));
    assert_eq!(
        app.view("my_messages", &[], user).unwrap(),
        vec![vec![out[1].clone(), text("revision, 2027-03-02T09:00:00Z, 14,92 €")]]
    );
    // Une partie nulle (pas d'instant) : le corps est nul, le `check` arrête.
    let undated = add(
        &app,
        user,
        Service {
            code: "u",
            ..Default::default()
        },
    );
    assert_eq!(app.act("notify", &[id(undated)], Some(user)), Err(failed("not_found")));
    assert_eq!(app.act("notify", &[id(999)], Some(user)), Err(failed("not_found")));
    assert_eq!(app.view("my_messages", &[], user).unwrap().len(), 1);
}
