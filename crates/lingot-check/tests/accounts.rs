//! Comptes et suites d'une action : `case`, `let nom = <expr>`,
//! `random_token()`, appels `auth_*` dans une action, `redirect`, statut d'un
//! code d'erreur. Ce que le vérificateur admet, et ce qu'il refuse.

use lingot_check::ir::*;
use lingot_check::report::{access, access_json, access_text, explain};
use lingot_check::{SourceSet, check};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
enum role ('client', 'staff');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  name text not null,
  role role not null default 'client',
  unique (user_id)
);
table password_resets (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  token text not null,
  expires_at timestamp not null,
  unique (token)
);
table outbox (id id primary key, kind text not null, recipient text not null, body text not null);
table items (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  n int not null,
  d int not null,
  label text not null default '',
  kind role
);
page \"/login\" () render \"login.html\";
";

/// L'exemple de la documentation : inscription avec profil, connexion avec
/// redirection par rôle, mot de passe oublié.
const ACCOUNTS: &str = "
action register(email text, password text, name text) as
begin
  check length(trim(:name)) between 1 and 80 else 'name_length';
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id, name) values (:uid, trim(:name));
  return '/welcome' as redirect;
end;
policy register: public;

action sign_in(email text, password text) as
begin
  let uid = auth_login(:email, :password);
  let role = select p.role from profiles p where p.user_id = :uid;
  return case when :role = 'staff' then '/staff' else '/account' end as redirect;
end;
policy sign_in: public;

action forgot_password(email text) as
begin
  let token = random_token();
  insert into password_resets (user_id, token, expires_at)
    select u.id, :token, now() + interval '30 minutes' from auth_user u where u.email = lower(trim(:email));
  insert into outbox (kind, recipient, body)
    select 'password_reset', u.email, '/reset?token=' || :token from auth_user u where u.email = lower(trim(:email));
end;
policy forgot_password: public;

action reset_password(token text, password text) as
begin
  let uid = select r.user_id from password_resets r where r.token = :token and r.expires_at > now();
  check :uid is not null else 'invalid_token' status 404;
  delete from password_resets where user_id = :uid;
  auth_set_password(:uid, :password);
  return '/login' as redirect;
end;
policy reset_password: public unscoped (password_resets, auth_user);
";

fn source(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

fn program(extra: &str) -> Program {
    let res = check(&source(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// Les erreurs d'une source fautive ; chacune a un code, une position, un
/// message et une correction.
fn errors(extra: &str) -> Vec<Diagnostic> {
    let res = check(&source(extra));
    assert!(!res.errors.is_empty(), "no error for:\n{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
}

/// Le seul code que donne une source, et le texte de sa correction.
fn one(extra: &str) -> (&'static str, String) {
    let errs = errors(extra);
    assert_eq!(errs.len(), 1, "{extra}\n{errs:#?}");
    (errs[0].code, format!("{} | {}", errs[0].message, errs[0].fix))
}

fn action<'a>(p: &'a Program, name: &str) -> &'a Action {
    &p.actions[p.action(name).unwrap()]
}

#[test]
fn the_documented_example_compiles() {
    let p = program(ACCOUNTS);
    let register = action(&p, "register");
    // email = 0, password = 1.
    assert_eq!(register.auth.signup, Some((0, 1)));
    assert_eq!(register.secrets, [1]);
    assert!(matches!(register.stmts[1], CStmt::Signup { .. }));
    for code in ["email_invalid", "email_taken", "password_too_short", "invalid_redirect"] {
        assert!(register.error_codes.iter().any(|c| c == code), "{code}");
    }
    assert_eq!(register.redirect(), Some(0));
    let sign_in = action(&p, "sign_in");
    assert_eq!(sign_in.auth.login, Some((0, 1)));
    assert!(sign_in.error_codes.iter().any(|c| c == "rate_limited"));
    let forgot = action(&p, "forgot_password");
    assert!(matches!(forgot.stmts[0], CStmt::LetToken { .. }) && forgot.auth.is_empty());
    let reset = action(&p, "reset_password");
    assert_eq!(reset.auth.set_password, Some(1));
    assert_eq!(reset.secrets, [1]);
    assert_eq!(reset.statuses, [("invalid_token".to_string(), 404)]);
    assert_eq!(
        (reset.status_of("invalid_token"), reset.status_of("not_found")),
        (404, 400)
    );
    assert!(reset.error_codes.iter().any(|c| c == "not_found"));
    // Les actions intégrées restent ce qu'elles étaient.
    let builtin = action(&p, "auth_login");
    assert!(builtin.builtin == Some(Builtin::Login) && builtin.auth.is_empty() && builtin.secrets.is_empty());
}

/// `lingot access` signale les actions qui touchent aux comptes.
#[test]
fn access_reports_account_calls() {
    let p = program(ACCOUNTS);
    let entries = access(&p);
    let auth_of = |n: &str| entries.iter().find(|e| e.name == n).unwrap().auth.clone();
    assert_eq!(auth_of("register"), ["auth_signup"]);
    assert_eq!(auth_of("sign_in"), ["auth_login"]);
    assert_eq!(auth_of("reset_password"), ["auth_set_password"]);
    assert!(auth_of("forgot_password").is_empty() && auth_of("auth_login").is_empty());
    let register = entries.iter().find(|e| e.name == "register").unwrap();
    assert_eq!(register.writes, ["auth_user", "profiles"]);
    let text = access_text(&p);
    assert!(
        text.contains("action register\n  policy: public\n  writes: auth_user, profiles\n  auth:   auth_signup (creates an account and opens its session)\n"),
        "{text}"
    );
    assert!(text.contains("  auth:   auth_login (opens a session)\n"), "{text}");
    assert!(
        text.contains("  auth:   auth_set_password (changes a password and closes the account's sessions)\n"),
        "{text}"
    );
    let json = access_json(&p);
    assert!(json.contains("\"name\":\"reset_password\",\"kind\":\"action\",\"policy\":\"public unscoped (password_resets, auth_user)\",\"reads\":[\"password_resets\"],\"writes\":[\"auth_user\",\"password_resets\"],\"auth\":[\"auth_set_password\"],\"unscoped\":[\"password_resets\",\"auth_user\"],\"routes\":"), "{json}");
    // Sans appel, pas de champ.
    assert!(json.contains("\"name\":\"forgot_password\",\"kind\":\"action\",\"policy\":\"public\",\"reads\":[\"auth_user\"],\"writes\":[\"outbox\",\"password_resets\"],\"routes\":"), "{json}");
}

#[test]
fn case_is_typed_branch_by_branch() {
    let p = program(
        "view v(a int = 0) as
           select case when i.n > :a then 'big' when i.n = :a then 'same' else 'small' end as size,
                  case when i.d <> 0 then i.n / i.d end as ratio,
                  case when i.n > 0 then null else i.label end as label,
                  case when i.kind = 'staff' then 1 else 0 end as staff,
                  sum(case when i.n > 0 then 1 else 0 end) as positives,
                  case when count(*) > 0 then 'some' else 'none' end as any_row
           from items i where i.owner = session.user_id and i.label = case when :a > 0 then 'x' else 'y' end
           group by i.n, i.d, i.label, i.kind limit 10;
         policy v: authenticated;
         action a(n int, kind role = null) as begin
           insert into items (owner, n, d, kind) values (session.user_id, :n, 1, case when :n > 9 then 'staff' else :kind end);
           update items set label = case when :n > 9 then 'many' else 'few' end,
                            kind = case when :n > 9 then 'staff' end
             where owner = session.user_id and n = case when :n < 0 then 0 else :n end;
           check case when :n > 0 then true else false end else 'negative';
           return case when :n = 0 then null else 100 / :n end as share;
         end;
         policy a: authenticated;",
    );
    let v = &p.views[p.view("v").unwrap()];
    let types: Vec<&Ty> = v.out.iter().map(|f| &f.ty).collect();
    assert_eq!(
        types,
        [
            &Ty::Scalar(ColType::Text),
            &Ty::Scalar(ColType::Int),
            &Ty::Scalar(ColType::Text),
            &Ty::Scalar(ColType::Int),
            &Ty::Scalar(ColType::Int),
            &Ty::Scalar(ColType::Text)
        ]
    );
    let a = action(&p, "a");
    assert_eq!(a.returns, [("share".to_string(), ColType::Int)]);
    // Un littéral prend le type des autres branches : ici l'énumération.
    let CStmt::InsertValues { values, .. } = &a.stmts[0] else {
        panic!()
    };
    assert!(
        matches!(&values[5], InsertValue::Expr(CExpr::Case(whens, _)) if whens[0].1 == CExpr::Const(Value::Enum(1))),
        "{:?}",
        values[5]
    );
    // Sans `else`, la valeur peut être nulle : refusée pour une colonne `not null`.
    let (code, text) = one(
        "action a(n int) as begin update items set label = case when :n > 9 then 'many' end where owner = session.user_id; end; policy a: authenticated;",
    );
    assert!(code == "E0205" && text.contains("may be null"), "{text}");
    for (expr, needle) in [
        (
            "case when i.n > 0 then 'a' else 1 end",
            "different types: `text` and `int`",
        ),
        (
            "case when i.n > 0 then i.n when i.n < 0 then i.label end",
            "different types: `int` and `text`",
        ),
        ("case when i.n > 0 then null end", "it has no type"),
        ("case when i.n then 1 else 2 end", "`when` condition must be a boolean"),
        (
            "case when i.n > 0 then i.kind else 'boss' end",
            "'boss' is not a value of enum `role`",
        ),
    ] {
        let (code, text) = one(&format!(
            "view v() as select {expr} as x from items i where i.owner = session.user_id limit 1; policy v: authenticated;"
        ));
        assert!(code == "E0205" && text.contains(needle), "{expr}: {text}");
    }
}

/// Un `case` est un calcul : constante de requête s'il ne lit aucune colonne
/// de la table, filtre sinon ; il ne borne jamais un accès à lui seul et ne
/// désigne jamais une ligne.
#[test]
fn case_in_a_plan() {
    let p = program(
        "view by_id(a id, b id) returns one as
           select i.n from items i where i.id = case when :a = :b then :a else :b end;
         policy by_id: public;
         view filtered(a int) as
           select i.n from items i where i.owner = session.user_id and case when i.d = 0 then 0 else i.n / i.d end > :a limit 5;
         policy filtered: authenticated;",
    );
    let plan = explain(&p, "by_id").unwrap().plan.join("\n");
    assert_eq!(
        plan,
        "Policy public\nPointGet items where id = case when :a = :b then :a else :b end"
    );
    let plan = explain(&p, "filtered").unwrap().plan.join("\n");
    assert!(
        plan.contains("Filter case when items.d = 0 then 0 else items.n / items.d end > :a"),
        "{plan}"
    );
    // Seul, un `case` sans paramètre ne borne rien.
    let (code, _) = one(
        "view v() as select i.n from items i where i.label = case when 1 = 1 then 'a' else 'b' end limit 5; policy v: public;",
    );
    assert_eq!(code, "E0401");
    // E0305 : un `case` ne désigne pas la ligne, même s'il rend `session.user_id`.
    let (code, _) = one(
        "action a(id id) as begin delete from items where owner = case when 1 = 1 then session.user_id else :id end; end; policy a: authenticated;",
    );
    assert_eq!(code, "E0305");
    // E0304 : ni la règle qui ne lit la session que dans un `case`.
    let (code, _) = one(
        "view v() as select i.n from items i where i.owner = session.user_id limit 5;
         policy v: case when session.user_id is null then false else true end;",
    );
    assert_eq!(code, "E0304");
}

#[test]
fn let_computes_a_value_without_a_query() {
    let p = program(
        "action a(n int, label text = null) as begin
           let twice = :n * 2;
           let shown = coalesce(:label, 'none') || ' x' || :twice;
           let me = session.user_id;
           let big = case when :twice > 10 then true else false end;
           let day = today() + :n;
           check :big = false else 'too_big';
           insert into items (owner, n, d, label) values (session.user_id, :twice, 1, :shown);
           return :twice as twice, :shown as shown, :day as day, :me as me;
         end;
         policy a: authenticated;",
    );
    let a = action(&p, "a");
    assert_eq!(a.nlets, 5);
    assert_eq!(
        a.returns,
        [
            ("twice".to_string(), ColType::Int),
            ("shown".to_string(), ColType::Text),
            ("day".to_string(), ColType::Date),
            ("me".to_string(), ColType::Id)
        ]
    );
    assert!(matches!(a.stmts[0], CStmt::Let { param: 2, .. }));
    for (stmt, code, needle) in [
        (
            "let x = exists (select 1 from items i where i.id = :n);",
            "E0216",
            "cannot read a table",
        ),
        ("let x = null;", "E0205", "no type"),
        ("let x = interval '1 hour';", "E0205", "cannot hold an `interval`"),
        ("let n = 1;", "E0207", "already a parameter"),
        ("let x = count(*);", "E0214", "not allowed here"),
        ("let x = :x + 1;", "E0203", "unknown parameter `:x`"),
        ("let x = i.n;", "E0201", "unknown table alias"),
    ] {
        let (got, text) = one(&format!("action a(n id) as begin {stmt} end; policy a: public;"));
        assert!(got == code && text.contains(needle), "{stmt}: {got} {text}");
    }
    // Une valeur calculée ne désigne jamais une ligne (E0305), même recopiée
    // d'un paramètre que la règle contrôle.
    let (code, _) = one(
        "predicate mine(i id) as exists (select 1 from items x where x.id = :i and x.owner = session.user_id);
         action a(id id) as begin let same = :id; delete from items where id = :same; end;
         policy a: mine(:id);",
    );
    assert_eq!(code, "E0305");
}

#[test]
fn random_token_only_in_a_let() {
    let p = program(
        "action a() as begin let t = random_token(); insert into outbox (kind, recipient, body) values ('k', 'r', :t); return :t as token; end; policy a: public;",
    );
    let a = action(&p, "a");
    assert!(matches!(a.stmts[0], CStmt::LetToken { param: 0 }));
    assert_eq!(a.returns, [("token".to_string(), ColType::Text)]);
    for (src, code) in [
        (
            "view v() as select random_token() as t from items i where i.owner = session.user_id limit 1; policy v: authenticated;",
            "E0217",
        ),
        (
            "view v() as select i.n from items i where i.owner = session.user_id and i.label = random_token() limit 1; policy v: authenticated;",
            "E0217",
        ),
        (
            "action a() as begin insert into outbox (kind, recipient, body) values ('k', 'r', random_token()); end; policy a: public;",
            "E0217",
        ),
        (
            "action a() as begin let t = 'x' || random_token(); end; policy a: public;",
            "E0217",
        ),
        (
            "action a() as begin let t = lower(random_token()); end; policy a: public;",
            "E0217",
        ),
        (
            "action a() as begin check random_token() = 'x' else 'no'; end; policy a: public;",
            "E0217",
        ),
        (
            "action a() as begin return random_token() as t; end; policy a: public;",
            "E0217",
        ),
        (
            "action a(n int) as begin let t = random_token(:n); end; policy a: public;",
            "E0204",
        ),
        (
            "table t2 (id id primary key, token text not null default random_token());",
            "E0215",
        ),
        ("predicate random_token(a id) as :a = session.user_id;", "E0207"),
    ] {
        let errs = errors(src);
        // Une valeur refusée peut entraîner une seconde erreur sur l'instruction.
        let e = errs
            .iter()
            .find(|e| e.code == code)
            .unwrap_or_else(|| panic!("{src}\n{errs:#?}"));
        if code == "E0217" {
            assert!(e.fix.contains("let token = random_token();"), "{errs:#?}");
        }
    }
}

#[test]
fn account_calls_have_one_form() {
    let wrap = |params: &str, body: &str| format!("action a({params}) as begin {body} end; policy a: public;");
    let ep = "email text, password text";
    for (params, body, code, needle) in [
        // Le mot de passe et l'adresse : des paramètres, passés tels quels.
        (
            ep,
            "let u = auth_signup(:email, trim(:password));",
            "E0217",
            "passed as is",
        ),
        (
            ep,
            "let u = auth_signup(lower(:email), :password);",
            "E0217",
            "passed as is",
        ),
        (ep, "let u = auth_login(:email, 'secret');", "E0217", "passed as is"),
        (
            "email text, password int",
            "let u = auth_login(:email, :password);",
            "E0217",
            "`text` parameter",
        ),
        (
            ep,
            "let p = 'x' || :email; let u = auth_login(:email, :p);",
            "E0217",
            "`let` variable",
        ),
        (
            ep,
            "let u = select x.user_id from profiles x where x.id = 1; auth_set_password(:u, 'secret12');",
            "E0217",
            "passed as is",
        ),
        // Un appel au plus.
        (
            ep,
            "let u = auth_signup(:email, :password); let v = auth_login(:email, :password);",
            "E0217",
            "at most once",
        ),
        (
            ep,
            "let u = auth_login(:email, :password); let v = auth_login(:email, :password);",
            "E0217",
            "at most once",
        ),
        (
            ep,
            "auth_set_password(session.user_id, :password); auth_set_password(session.user_id, :password);",
            "E0217",
            "at most once",
        ),
        // Formes.
        (
            ep,
            "auth_signup(:email, :password);",
            "E0217",
            "let uid = auth_signup(:email, :password);",
        ),
        (
            ep,
            "auth_login(:email, :password);",
            "E0217",
            "let uid = auth_login(:email, :password);",
        ),
        (ep, "let u = auth_login(:email);", "E0217", "takes 2 arguments"),
        (
            ep,
            "let u = auth_set_password(session.user_id, :password);",
            "E0217",
            "gives no value",
        ),
        (ep, "auth_set_password(:password);", "E0217", "takes 2 arguments"),
        (
            ep,
            "auth_set_password(:email, :password);",
            "E0205",
            "expected `id`, found `text`",
        ),
        (ep, "auth_set_password(1 + 1, :password);", "E0205", "expected `id`"),
        ("", "auth_logout();", "E0217", "lingot-action=\\\"auth_logout\\\""),
        ("", "auth_create_token('x');", "E0217", "built-in action"),
        (
            "",
            "auth_delete_user(session.user_id);",
            "E0217",
            "unknown account call",
        ),
        // Jamais dans une expression.
        (
            ep,
            "check auth_login(:email, :password) is not null else 'no';",
            "E0217",
            "not a function",
        ),
        (
            ep,
            "let u = coalesce(auth_login(:email, :password), 0);",
            "E0217",
            "not a function",
        ),
    ] {
        let src = wrap(params, body);
        let errs = errors(&src);
        let first = &errs[0];
        let text = format!("{} | {}", first.message, first.fix).replace('"', "\\\"");
        assert!(first.code == code && text.contains(needle), "{body}\n{errs:#?}");
        assert!(
            errs.iter().all(|e| ["E0217", "E0205", "E0218"].contains(&e.code)),
            "{errs:#?}"
        );
    }
    // Hors d'une action : ni vue, ni règle.
    let errs = errors(
        "view v(e text, p text) as select auth_login(:e, :p) as u from items i where i.owner = session.user_id limit 1; policy v: authenticated;",
    );
    assert_eq!(errs[0].code, "E0217");
    // `auth_set_password` accepte la session, un paramètre, une variable.
    program(
        "action a(password text) as begin auth_set_password(session.user_id, :password); end; policy a: authenticated;
         action b(uid id, new_one text) as begin auth_set_password(:uid, :new_one); end; policy b: public unscoped (auth_user);",
    );
    // Connexion puis changement de mot de passe : deux secrets, une action.
    let p = program(
        "action change(email text, old text, password text) as begin
           let uid = auth_login(:email, :old);
           auth_set_password(:uid, :password);
         end;
         policy change: public unscoped (auth_user);",
    );
    let a = action(&p, "change");
    assert_eq!(
        (a.auth.login, a.auth.set_password, a.secrets.clone()),
        (Some((0, 1)), Some(2), vec![1, 2])
    );
}

/// Une action qui touche aux comptes ne se planifie pas ; celle qui ouvre une
/// session ne s'expose pas par l'API.
#[test]
fn account_actions_are_neither_scheduled_nor_opened_by_the_api() {
    let (code, text) = one(
        "action purge(password text = '') as begin auth_set_password(1, :password); end;
         policy purge: operator;
         schedule purge every interval '1 hour';",
    );
    assert!(code == "E0604" && text.contains("calls `auth_set_password`"), "{text}");
    for call in ["auth_signup", "auth_login"] {
        let (code, text) = one(&format!(
            "action enter(email text, password text) as begin let u = {call}(:email, :password); end;
             policy enter: public;
             expose action enter as post \"/api/enter\";"
        ));
        assert!(code == "E0603" && text.contains("opens a session"), "{text}");
    }
    // Changer un mot de passe par l'API reste possible.
    program(
        "action reset(uid id, password text) as begin auth_set_password(:uid, :password); end;
         policy reset: operator;
         expose action reset as post \"/api/ops/reset\";",
    );
}

/// Un mot de passe ne sort pas des appels `auth_*` : ni rendu, ni écrit, ni
/// comparé, ni recopié. Seul `check length(...)` le lit.
#[test]
fn a_password_never_leaves_the_account_calls() {
    let ok = "action a(email text, password text) as begin
        check length(:password) >= 12 else 'password_too_weak';
        check length(:password) between 12 and 200 and length(:email) > 3 else 'bad';
        let uid = auth_signup(:email, :password);
      end;
      policy a: public;";
    program(ok);
    let wrap = |body: &str| {
        format!(
            "action a(email text, password text) as begin let uid = auth_signup(:email, :password); {body} end; policy a: public;"
        )
    };
    for body in [
        "return :password as p;",
        "return length(:password) as n;",
        "insert into outbox (kind, recipient, body) values ('k', :email, :password);",
        "insert into outbox (kind, recipient, body) select 'k', u.email, :password from auth_user u where u.id = :uid;",
        "insert into outbox (kind, recipient, body) select 'k', u.email, 'x' from auth_user u where u.email = :password;",
        "update profiles set name = :password where user_id = :uid;",
        "update profiles set name = 'x' where user_id = :uid and name = :password;",
        "delete from profiles where user_id = :uid and name = :password;",
        "let copy = :password;",
        "let copy = 'pw: ' || :password;",
        "let n = select count(*) from profiles p where p.user_id = :uid and p.name = :password;",
        "check :password <> :email else 'same';",
        "check lower(:password) = :password else 'case';",
        "check length(trim(:password)) > 3 else 'short';",
        "check exists (select 1 from profiles p where p.user_id = :uid and p.name = :password) else 'no';",
        "return case when :password = 'x' then 1 else 0 end as weak;",
    ] {
        let errs = errors(&wrap(body));
        assert!(errs.iter().any(|e| e.code == "E0218"), "{body}\n{errs:#?}");
        let e = errs.iter().find(|e| e.code == "E0218").unwrap();
        assert!(
            e.message.contains(":password") && e.fix.contains("check length(:password)"),
            "{e:?}"
        );
    }
    // Le mot de passe à la place de l'adresse : il serait écrit dans `auth_user`.
    let errs = errors(
        "action a(email text, password text) as begin let uid = auth_signup(:password, :email); end; policy a: public;",
    );
    assert!(errs.iter().any(|e| e.code == "E0218"), "{errs:#?}");
    // Tout paramètre passé comme mot de passe est secret, quel que soit son nom.
    let (code, text) = one(
        "action a(email text, secret text) as begin let uid = auth_login(:email, :secret); return :secret as s; end; policy a: public;",
    );
    assert!(code == "E0218" && text.contains(":secret"), "{text}");
    // Un paramètre nommé `password` l'est aussi, sans aucun appel.
    let (code, _) = one(
        "action a(password text) as begin insert into outbox (kind, recipient, body) values ('k', 'r', :password); end; policy a: public;",
    );
    assert_eq!(code, "E0218");
    // Ni dans la règle.
    let errs = errors(
        "action a(password text) as begin auth_set_password(session.user_id, :password); end;
         policy a: exists (select 1 from profiles p where p.user_id = session.user_id and p.name = :password);",
    );
    assert!(errs.iter().any(|e| e.code == "E0218"), "{errs:#?}");
    // Les paramètres secrets ne sont pas journalisés : leurs indices sont dans le programme.
    let p = program(ok);
    assert_eq!(action(&p, "a").secrets, [1]);
}

/// E0305 : le compte créé par `auth_signup` est une ligne que l'action vient
/// de créer ; celui d'`auth_login` existait avant elle et ne désigne rien.
#[test]
fn only_the_created_account_designates_a_row() {
    let with = |call: &str, write: &str| {
        format!(
            "action a(email text, password text) as begin let uid = {call}(:email, :password); {write} end; policy a: authenticated;"
        )
    };
    for write in [
        "update profiles set name = 'x' where user_id = :uid;",
        "delete from profiles where user_id = :uid;",
        "auth_set_password(:uid, :password);",
    ] {
        program(&with("auth_signup", write));
        let (code, _) = one(&with("auth_login", write));
        assert_eq!(code, "E0305", "{write}");
    }
    // Le compte dont on change le mot de passe est couvert comme une écriture.
    let (code, text) = one(
        "action a(uid id, password text) as begin auth_set_password(:uid, :password); end; policy a: authenticated;",
    );
    assert!(
        code == "E0305" && text.contains("auth_set_password(session.user_id, :password);"),
        "{text}"
    );
    let (code, _) = one("action a(token text, password text) as begin
           let uid = select r.user_id from password_resets r where r.token = :token;
           auth_set_password(:uid, :password);
         end;
         policy a: authenticated;");
    assert_eq!(code, "E0305");
    // Un compte ne se contrôle que par l'identité (rapport n° 7 du testeur) :
    // une table qui relie deux utilisateurs ne donne pas le compte de l'autre.
    let (code, _) = one(
        "predicate is_me(u id) as exists (select 1 from profiles p where p.user_id = :u and p.user_id = session.user_id);
         action a(uid id, password text) as begin auth_set_password(:uid, :password); end;
         policy a: is_me(:uid);",
    );
    assert_eq!(code, "E0305");
    program(
        "action a(uid id, password text) as begin auth_set_password(:uid, :password); end;
         policy a: :uid = session.user_id;",
    );
    // Seule une action `operator` répond d'elle-même, comme pour un `update`.
    program("action a(uid id, password text) as begin auth_set_password(:uid, :password); end; policy a: operator;");
}

#[test]
fn a_code_has_one_status() {
    let p = program(
        "action a(n int) as begin
           check :n > 0 else 'negative' status 422;
           check :n < 100 else 'too_big' status 409;
           check :n <> 50 else 'too_big' status 409;
           check :n <> 7 else 'unlucky';
           check :n <> 8 else 'unlucky' status 400;
         end;
         policy a: public;",
    );
    let a = action(&p, "a");
    assert_eq!(
        a.statuses,
        [("negative".to_string(), 422), ("too_big".to_string(), 409)]
    );
    assert_eq!(
        (a.status_of("negative"), a.status_of("unlucky"), a.status_of("overflow")),
        (422, 400, 400)
    );
    for body in [
        "check :n > 0 else 'x' status 409; check :n < 9 else 'x' status 404;",
        "check :n > 0 else 'x'; check :n < 9 else 'x' status 404;",
        "check :n > 0 else 'x' status 404; check :n < 9 else 'x';",
    ] {
        let (code, text) = one(&format!("action a(n int) as begin {body} end; policy a: public;"));
        assert!(
            code == "E0216" && text.contains("has two statuses") && text.contains("status 4"),
            "{text}"
        );
    }
    let (code, text) = one("action a(n int) as begin check :n > 0 else 'x' status 500; end; policy a: public;");
    assert!(
        code == "E0101" && text.contains("400 (the default), 403, 404, 409 or 422"),
        "{text}"
    );
}

#[test]
fn redirect_is_a_text_and_may_join_an_id() {
    let p = program(
        "action a(n int) as begin
           let id = insert into items (owner, n, d) values (session.user_id, :n, 1) returning id;
           return :id as id, '/items/' || :id as redirect;
         end;
         policy a: authenticated;
         action b(to text = null) as begin return :to as redirect; end;
         policy b: public;",
    );
    let a = action(&p, "a");
    assert_eq!(a.redirect(), Some(1));
    assert!(a.error_codes.iter().any(|c| c == "invalid_redirect"));
    assert_eq!(action(&p, "b").redirect(), Some(0));
    for (ret, needle) in [
        ("return :id as redirect;", "must be a `text`, found `id`"),
        ("return 1 as redirect;", "must be a `text`, found `int`"),
        ("return :id is not null as redirect;", "must be a `text`, found `bool`"),
    ] {
        let (code, text) = one(&format!(
            "action a() as begin let id = insert into items (owner, n, d) values (session.user_id, 1, 1) returning id; {ret} end; policy a: authenticated;"
        ));
        assert!(code == "E0205" && text.contains(needle), "{text}");
    }
    // Ailleurs que dans `redirect`, un `id` ne se joint toujours pas à un texte.
    let (code, text) = one(
        "action a() as begin let id = insert into items (owner, n, d) values (session.user_id, 1, 1) returning id; return '/items/' || :id as path; end; policy a: authenticated;",
    );
    assert!(code == "E0205" && text.contains("as redirect"), "{text}");
}
