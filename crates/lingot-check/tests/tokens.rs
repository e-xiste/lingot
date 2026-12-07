//! Révocation des jetons d'API : l'action intégrée `auth_revoke_tokens` et
//! l'appel `auth_revoke_tokens(<compte>, <libellé>);` dans une action. Ce que
//! le vérificateur admet, et ce qu'il refuse.

use lingot_check::ir::*;
use lingot_check::report::{access, access_json, access_text};
use lingot_check::{SourceSet, check};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"jetons\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/jetons.redb\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
table members (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  admin bool not null default false,
  unique (user_id)
);
predicate is_admin() as
  exists (select 1 from members m where m.user_id = session.user_id and m.admin);
view me() returns one as select u.email from auth_user u where u.id = session.user_id;
policy me: authenticated;
page \"/login\" () render \"login.html\";
page \"/settings\" () render \"settings.html\";
";

const SETTINGS: &str = "{{#if request.result.revoked}}<p>{{request.result.revoked}}</p>{{/if}}<form lingot-action=\"auth_revoke_tokens\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>";

fn source(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![
            ("login.html".into(), "<p>login</p>".into()),
            ("settings.html".into(), SETTINGS.into()),
        ],
        ..Default::default()
    }
}

fn program(extra: &str) -> Program {
    let res = check(&source(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// Le seul code que donne une source, avec son message et sa correction.
fn one(extra: &str) -> (&'static str, String) {
    let errs: Vec<Diagnostic> = check(&source(extra)).errors;
    assert_eq!(errs.len(), 1, "{extra}\n{errs:#?}");
    let e = &errs[0];
    assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    (e.code, format!("{} | {}", e.message, e.fix))
}

fn action<'a>(p: &'a Program, name: &str) -> &'a Action {
    &p.actions[p.action(name).unwrap()]
}

/// L'action intégrée : un libellé facultatif, `revoked` rendu, règle
/// `authenticated`. Un formulaire la poste, une route l'expose.
#[test]
fn the_builtin_action_takes_an_optional_label() {
    let p = program(
        "expose action auth_revoke_tokens as delete \"/api/tokens\";
         expose action auth_revoke_tokens as post \"/api/tokens/revoke\";",
    );
    let a = action(&p, "auth_revoke_tokens");
    assert_eq!(a.builtin, Some(Builtin::RevokeTokens));
    assert_eq!(a.policy, Policy::Authenticated);
    assert_eq!(a.params.len(), 1);
    let label = &a.params[0];
    assert!(label.name == "label" && label.ty == ColType::Text && !label.required && label.nullable);
    assert_eq!(label.default, Value::Null);
    assert_eq!(a.returns, [("revoked".to_string(), ColType::Int)]);
    assert!(a.auth.is_empty() && a.secrets.is_empty());
    // Postée par le gabarit, exposée deux fois.
    let target = p.action("auth_revoke_tokens").unwrap();
    assert!(p.form_routes()[target]);
    assert_eq!(p.apis.iter().filter(|r| !r.is_view && r.target == target).count(), 2);
    assert!(p.apis.iter().all(|r| !r.operator));
}

/// L'appel dans une action, écrit comme `auth_set_password` : le compte, puis
/// le libellé (`null` : tous). Même contrôle du compte, même dérogation.
#[test]
fn the_call_is_a_statement_like_set_password() {
    let p = program(
        "action revoke_mine(label text = null) as begin auth_revoke_tokens(session.user_id, :label); end;
         policy revoke_mine: authenticated;
         action revoke_all() as begin auth_revoke_tokens(session.user_id, null); return 1 as done; end;
         policy revoke_all: authenticated;
         action revoke_ci(uid id) as begin auth_revoke_tokens(:uid, 'ci'); auth_revoke_tokens(:uid, 'cd'); end;
         policy revoke_ci: :uid = session.user_id;
         action expel(member_id id) as
         begin
           let uid = select m.user_id from members m where m.id = :member_id;
           auth_revoke_tokens(:uid, null);
         end;
         policy expel: is_admin() unscoped (auth_user);
         action ops_revoke(uid id, label text = null) as begin auth_revoke_tokens(:uid, lower(:label)); end;
         policy ops_revoke: operator;
         action change(password text) as
         begin
           auth_set_password(session.user_id, :password);
           auth_revoke_tokens(session.user_id, null);
         end;
         policy change: authenticated;
         expose action revoke_mine as post \"/api/revoke\";
         expose action ops_revoke as post \"/api/ops/revoke\";",
    );
    let mine = action(&p, "revoke_mine");
    assert!(matches!(mine.stmts[0], CStmt::RevokeTokens { .. }));
    assert!(mine.auth.revoke_tokens && !mine.auth.is_empty() && !mine.auth.takes_password());
    assert_eq!(mine.auth.names(), ["auth_revoke_tokens"]);
    assert!(mine.secrets.is_empty() && mine.unscoped.is_empty());
    assert!(mine.error_codes.iter().any(|c| c == "not_found"));
    // Plusieurs appels dans une action : rien n'est préparé hors de la
    // transaction, rien ne les limite.
    assert_eq!(
        action(&p, "revoke_ci")
            .stmts
            .iter()
            .filter(|s| matches!(s, CStmt::RevokeTokens { .. }))
            .count(),
        2
    );
    assert_eq!(action(&p, "expel").unscoped, [0]);
    let change = action(&p, "change");
    assert_eq!(change.auth.names(), ["auth_set_password", "auth_revoke_tokens"]);
    assert_eq!(change.secrets, [0]);
}

#[test]
fn the_call_has_one_form() {
    let wrap = |body: &str| format!("action a(label text, n int) as begin {body} end; policy a: authenticated;");
    for (body, code, needle) in [
        (
            "auth_revoke_tokens(session.user_id);",
            "E0217",
            "takes 2 arguments, found 1",
        ),
        (
            "auth_revoke_tokens();",
            "E0217",
            "auth_revoke_tokens(session.user_id, null);",
        ),
        (
            "auth_revoke_tokens(session.user_id, :label, :label);",
            "E0217",
            "takes 2 arguments, found 3",
        ),
        // Ni valeur rendue, ni fonction.
        (
            "let k = auth_revoke_tokens(session.user_id, :label);",
            "E0217",
            "gives no value to a `let`",
        ),
        (
            "check auth_revoke_tokens(session.user_id, :label) > 0 else 'none';",
            "E0217",
            "not a function",
        ),
        // Types : un compte, puis un texte ou `null`.
        (
            "auth_revoke_tokens(:label, :label);",
            "E0205",
            "expected `id`, found `text`",
        ),
        (
            "auth_revoke_tokens(session.user_id, :n);",
            "E0205",
            "expected `text`, found `int`",
        ),
        // Aucun argument ne lit une table.
        (
            "auth_revoke_tokens(session.user_id, case when exists (select 1 from members m where m.user_id = session.user_id) then 'a' else :label end);",
            "E0217",
            "cannot be a query",
        ),
    ] {
        let (got, text) = one(&wrap(body));
        assert!(got == code && text.contains(needle), "{body}\n{got} {text}");
    }
}

/// E0305 : le compte est celui de l'appelant, un paramètre que la règle
/// compare à `session.user_id`, ou il se nomme sous `unscoped (auth_user)`.
#[test]
fn the_account_is_controlled_by_the_policy() {
    let (code, text) = one("action steal(uid id) as begin auth_revoke_tokens(:uid, null); end;
         policy steal: authenticated;");
    assert!(
        code == "E0305"
            && text.contains("revokes the API tokens of an account")
            && text.contains("auth_revoke_tokens(session.user_id, :label);")
            && text.contains("policy steal: authenticated unscoped (auth_user);"),
        "{text}"
    );
    // Un rôle ne désigne pas le compte : la dérogation s'écrit.
    let (code, _) = one("action expel(uid id) as begin auth_revoke_tokens(:uid, null); end;
         policy expel: is_admin();");
    assert_eq!(code, "E0305");
    // Une valeur lue ne désigne pas un compte.
    let (code, _) = one("action a(member_id id) as
         begin
           let uid = select m.user_id from members m where m.id = :member_id and m.user_id = session.user_id;
           auth_revoke_tokens(:uid, null);
         end;
         policy a: authenticated;");
    assert_eq!(code, "E0305");
    // Pas de dérogation de précaution.
    let (code, text) = one("action mine() as begin auth_revoke_tokens(session.user_id, null); end;
         policy mine: authenticated unscoped (auth_user);");
    assert!(code == "E0305" && text.contains("remove it from `unscoped`"), "{text}");
}

#[test]
fn what_the_builtin_action_refuses() {
    // Sa règle est fixée.
    let (code, text) = one("policy auth_revoke_tokens: public;");
    assert!(code == "E0303" && text.contains("already has its policy"), "{text}");
    // Le préfixe reste réservé.
    let errs = check(&source(
        "action auth_revoke_tokens(label text) as begin return 1 as revoked; end;",
    ))
    .errors;
    assert_eq!(errs[0].code, "E0104", "{errs:#?}");
    // Une action s'expose par `post`, `put` ou `delete`.
    let (code, _) = one("expose action auth_revoke_tokens as get \"/api/tokens\";");
    assert_eq!(code, "E0603");
    // Elle répond par sa propre valeur.
    let (code, text) = one("expose action auth_revoke_tokens as post \"/api/tokens\" returns me();");
    assert!(code == "E0606" && text.contains("built-in action"), "{text}");
    // Les autres actions `auth_*` intégrées ne s'exposent toujours pas.
    for name in ["auth_create_token", "auth_logout", "auth_login", "auth_signup"] {
        let (code, text) = one(&format!("expose action {name} as post \"/api/x\";"));
        assert!(
            code == "E0603" && text.contains(&format!("built-in action `{name}` cannot be exposed")),
            "{text}"
        );
    }
    // Ni planifiée, elle ni une action qui révoque.
    let (code, _) = one("schedule auth_revoke_tokens every interval '1 hour';");
    assert_eq!(code, "E0604");
    let (code, text) = one("action sweep(uid id = 1) as begin auth_revoke_tokens(:uid, null); end;
         policy sweep: operator;
         schedule sweep every interval '1 hour';");
    assert!(
        code == "E0604" && text.contains("calls `auth_revoke_tokens`: a schedule has no account to give"),
        "{text}"
    );
}

/// Un mot de passe ne devient pas un libellé (E0218).
#[test]
fn a_password_is_not_a_label() {
    let (code, text) = one(
        "action a(password text) as begin auth_revoke_tokens(session.user_id, :password); end;
         policy a: authenticated;",
    );
    assert!(code == "E0218" && text.contains("is a password"), "{text}");
}

/// `lingot access` : l'action intégrée figure comme les autres, une action
/// qui révoque porte la ligne `auth:`.
#[test]
fn access_lists_the_revocation() {
    let p = program(
        "action expel(uid id) as begin auth_revoke_tokens(:uid, null); end;
         policy expel: is_admin() unscoped (auth_user);
         expose action auth_revoke_tokens as delete \"/api/tokens\";",
    );
    let entries = access(&p);
    let entry = |n: &str| entries.iter().find(|e| e.name == n).unwrap();
    assert_eq!(entry("expel").auth, ["auth_revoke_tokens"]);
    // Les jetons ne sont dans aucune table que la source lit.
    assert!(entry("expel").writes.is_empty());
    assert_eq!(entry("expel").unscoped, ["auth_user"]);
    assert!(entry("auth_revoke_tokens").auth.is_empty() && entry("auth_revoke_tokens").writes.is_empty());
    let text = access_text(&p);
    assert!(
        text.contains(
            "action auth_revoke_tokens\n  policy: authenticated\n  routes: form post /_action/auth_revoke_tokens, api delete /api/tokens\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  auth:   auth_revoke_tokens (revokes API tokens of an account)\n"),
        "{text}"
    );
    let json = access_json(&p);
    assert!(
        json.contains("\"name\":\"expel\",\"kind\":\"action\",\"policy\":\"is_admin() unscoped (auth_user)\",\"reads\":[\"members\"],\"writes\":[],\"auth\":[\"auth_revoke_tokens\"],\"unscoped\":[\"auth_user\"],"),
        "{json}"
    );
}
