//! Essais déclarés (`test`, issue #15, 29 décembre 2026) : vérifiés avec le
//! reste de la source, pour qu'un essai faux se voie à `lingot check` et non
//! au premier `lingot test`. Une action, une vue, un argument, un champ
//! attendu ou une valeur liée inconnus sont des erreurs E1001.

use crate::compile::Compiler;
use crate::ir::{self, Action, ParamDef, View};
use lingot_store::value::ColType;
use lingot_syntax::ast::{self, TestCaller, TestExpect, TestStepKind, TestValue};
use lingot_syntax::diag::Span;

/// Ce qu'une valeur liée par `let` offre : ses champs, et pour un objet
/// imbriqué (`author.email`), ses clés.
struct Bound {
    name: String,
    fields: Vec<(String, Vec<String>)>,
}

pub fn compile_tests(
    c: &mut Compiler,
    decls: &[&ast::TestDecl],
    views: &[Option<View>],
    actions: &[Option<Action>],
) -> Vec<ir::Test> {
    let mut out: Vec<ir::Test> = Vec::new();
    for (i, t) in decls.iter().enumerate() {
        let mut ok = true;
        if t.name.trim().is_empty() {
            c.err(
                "E1001",
                t.span,
                "a test has an empty name",
                "name the test by what it proves: `test \"a member cannot read another notebook\" as begin ... end;`",
            );
            ok = false;
        }
        if decls[..i].iter().any(|o| o.name == t.name) {
            c.err(
                "E1001",
                t.span,
                format!("two tests are named \"{}\"", t.name),
                "give each test its own name: `lingot test <app> <name>` runs one by its name",
            );
            ok = false;
        }
        if let Some((dir, span)) = &t.seed
            && (dir.is_empty() || dir.starts_with('/') || dir.split('/').any(|p| p == ".."))
        {
            c.err(
                "E1001",
                *span,
                format!("seed folder \"{dir}\" is not inside the application"),
                "name a folder relative to the folder of the application, without `..`: `seed \"tests/seed\"`",
            );
            ok = false;
        }
        if !t
            .steps
            .iter()
            .any(|s| !matches!(s.kind, TestStepKind::As(_) | TestStepKind::At(_)))
        {
            c.err(
                "E1001",
                t.span,
                format!("test \"{}\" has no step to check", t.name),
                "add a step `do <action>(...)`, `see <view>(...)` or `get \"/path\"` with its `expect`",
            );
            ok = false;
        }
        let mut bound: Vec<Bound> = Vec::new();
        let mut accounts: Vec<String> = Vec::new();
        let mut steps = Vec::new();
        for s in &t.steps {
            match step(c, s, views, actions, &mut bound, &mut accounts) {
                Some(st) => steps.push(st),
                None => ok = false,
            }
        }
        if ok {
            out.push(ir::Test {
                name: t.name.clone(),
                file: c.files.get(t.span.file as usize).cloned().unwrap_or_default(),
                line: t.span.line,
                seed: t.seed.as_ref().map(|(d, _)| d.clone()),
                steps,
                accounts,
            });
        }
    }
    out
}

fn step(
    c: &mut Compiler,
    s: &ast::TestStep,
    views: &[Option<View>],
    actions: &[Option<Action>],
    bound: &mut Vec<Bound>,
    accounts: &mut Vec<String>,
) -> Option<ir::TestStep> {
    let mut ok = true;
    // Ce que l'étape rend : les champs qu'un `let` lie et qu'un `expect
    // (...)` compare. `None` : l'étape ne rend pas de valeur.
    let (kind, fields, what) = match &s.kind {
        TestStepKind::As(caller) => {
            if let TestCaller::Email(e) = caller {
                let e = e.trim().to_lowercase();
                if !e.contains('@') || e.starts_with('@') || e.ends_with('@') {
                    c.err(
                        "E1001",
                        s.span,
                        format!("`{e}` is not an email"),
                        "write `as 'ana@example.com'`: the account is created for the test; or `as anonymous`, `as operator`",
                    );
                    ok = false;
                } else if !accounts.contains(&e) {
                    accounts.push(e);
                }
            }
            (ir::TestKind::As(caller.clone()), None, "as")
        }
        TestStepKind::Do { action, args } => {
            let found = actions
                .iter()
                .flatten()
                .find(|a| a.name == action.name && a.builtin.is_none());
            let Some(a) = found else {
                // Une action qui ne compile pas a déjà son erreur.
                if actions.iter().any(Option::is_none) {
                    return None;
                }
                let names: Vec<&str> = actions
                    .iter()
                    .flatten()
                    .filter(|a| a.builtin.is_none())
                    .map(|a| a.name.as_str())
                    .collect();
                c.err(
                    "E1001",
                    action.span,
                    format!("no declared action `{}`", action.name),
                    if names.is_empty() {
                        "declare the action first; a built-in such as `auth_login` is tested through its page with `get`".to_string()
                    } else {
                        format!("name one of: {}", names.join(", "))
                    },
                );
                return None;
            };
            if let Some(p) = a.params.iter().find(|p| p.ty == ColType::File && p.required) {
                c.err(
                    "E1001",
                    action.span,
                    format!("action `{}` requires the file `{}`: a test sends no file", a.name, p.name),
                    "test this action from its form in a browser, or make the file optional (`= null`) and test the other cases",
                );
                ok = false;
            }
            ok &= args_ok(c, &a.name, "action", &a.params, args, bound);
            let fields = a.returns.iter().map(|(n, _)| (n.clone(), Vec::new())).collect();
            (
                ir::TestKind::Do {
                    action: a.name.clone(),
                    args: args.iter().map(|(n, v)| (n.name.clone(), value(v))).collect(),
                },
                Some(fields),
                "do",
            )
        }
        TestStepKind::See { view, args } => {
            let Some(v) = views.iter().flatten().find(|v| v.name == view.name) else {
                if views.iter().any(Option::is_none) {
                    return None;
                }
                let names: Vec<&str> = views.iter().flatten().map(|v| v.name.as_str()).collect();
                c.err(
                    "E1001",
                    view.span,
                    format!("no view `{}`", view.name),
                    format!("name one of: {}", names.join(", ")),
                );
                return None;
            };
            ok &= args_ok(c, &v.name, "view", &v.params, args, bound);
            let mut fields: Vec<(String, Vec<String>)> = Vec::new();
            for f in &v.out {
                match &f.object {
                    Some(n) => match fields.iter_mut().find(|(k, _)| *k == n.name) {
                        Some((_, keys)) => keys.push(f.name.clone()),
                        None => fields.push((n.name.clone(), vec![f.name.clone()])),
                    },
                    None => fields.push((f.name.clone(), Vec::new())),
                }
            }
            (
                ir::TestKind::See {
                    view: v.name.clone(),
                    args: args.iter().map(|(n, v)| (n.name.clone(), value(v))).collect(),
                },
                Some(fields),
                "see",
            )
        }
        TestStepKind::At(ts) => match lingot_store::value::parse_timestamp(ts) {
            Some(t) => (ir::TestKind::At(t), None, "at"),
            None => {
                c.err(
                    "E1001",
                    s.span,
                    format!("`{ts}` is not a timestamp"),
                    "write it with its offset: `at '2027-03-01T08:00:00Z'`",
                );
                return None;
            }
        },
        TestStepKind::Get { path } => {
            if !path.starts_with('/') {
                c.err(
                    "E1001",
                    s.span,
                    format!("path \"{path}\" does not start with `/`"),
                    "write the path of a page or a route of the application: `get \"/notes\"`",
                );
                ok = false;
            }
            ok &= path_refs_ok(c, s.span, path, bound);
            (ir::TestKind::Get { path: path.clone() }, None, "get")
        }
    };
    let mut expects = Vec::new();
    for e in &s.expects {
        let (span, fit) = match e {
            TestExpect::Ok(sp) | TestExpect::Status(_, sp) => (*sp, true),
            TestExpect::Code(_, sp) => (*sp, what == "do" || what == "see"),
            TestExpect::Rows(_, sp) => (*sp, what == "see"),
            TestExpect::Contains(_, sp) | TestExpect::Lacks(_, sp) => (*sp, what == "get"),
            TestExpect::Fields(items) => (items.first().map_or(s.span, |i| i.1), what == "do" || what == "see"),
        };
        if what == "as" || what == "at" || !fit {
            c.err(
                "E1001",
                span,
                format!("this expectation does not apply to a `{what}` step"),
                "`do` takes `ok`, a status, a `'code'` and `(field = value)`; `see` the same and `rows n`; `get` a status, `contains 'text'` and `lacks 'text'`; `as` and `at` none",
            );
            ok = false;
            continue;
        }
        expects.push(match e {
            TestExpect::Ok(_) => ir::TestExpect::Ok,
            TestExpect::Status(n, _) => ir::TestExpect::Status(*n),
            TestExpect::Code(code, _) => ir::TestExpect::Code(code.clone()),
            TestExpect::Rows(n, _) => ir::TestExpect::Rows(*n),
            TestExpect::Contains(t, _) => ir::TestExpect::Contains(t.clone()),
            TestExpect::Lacks(t, _) => ir::TestExpect::Lacks(t.clone()),
            TestExpect::Fields(items) => {
                let mut list = Vec::new();
                for (path, sp, v) in items {
                    if let Some(fields) = &fields {
                        ok &= field_ok(c, *sp, path, fields, "the result of this step");
                    }
                    ok &= value_ok(c, v, bound);
                    list.push((path.clone(), value(v)));
                }
                ir::TestExpect::Fields(list)
            }
        });
    }
    if let Some(name) = &s.bind {
        match &fields {
            None => {
                c.err(
                    "E1001",
                    name.span,
                    format!("a `{what}` step binds no value"),
                    "bind the result of `do <action>(...)` (its `return`) or `see <view>(...)` (its first row)",
                );
                ok = false;
            }
            Some(f) => {
                if bound.iter().any(|b| b.name == name.name) {
                    c.err(
                        "E1001",
                        name.span,
                        format!("`{}` is already bound in this test", name.name),
                        "give each `let` of a test its own name",
                    );
                    ok = false;
                } else {
                    bound.push(Bound {
                        name: name.name.clone(),
                        fields: f.clone(),
                    });
                }
            }
        }
    }
    ok.then(|| ir::TestStep {
        line: s.span.line,
        col: s.span.col,
        bind: s.bind.as_ref().map(|b| b.name.clone()),
        kind,
        expects,
    })
}

/// Les arguments nomment des paramètres, chacun une fois, avec une valeur de
/// leur type ; chaque paramètre obligatoire est donné.
fn args_ok(
    c: &mut Compiler,
    unit: &str,
    what: &str,
    params: &[ParamDef],
    args: &[(ast::Ident, TestValue)],
    bound: &[Bound],
) -> bool {
    let mut ok = true;
    let signature = || {
        let list: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
        if list.is_empty() {
            format!("`{unit}` takes no parameter")
        } else {
            format!("parameters of `{unit}`: {}", list.join(", "))
        }
    };
    for (i, (name, v)) in args.iter().enumerate() {
        if args[..i].iter().any(|(n, _)| n.name == name.name) {
            c.err(
                "E1001",
                name.span,
                format!("parameter `{}` is given twice", name.name),
                "give each parameter once",
            );
            ok = false;
            continue;
        }
        let Some(p) = params.iter().find(|p| p.name == name.name) else {
            c.err(
                "E1001",
                name.span,
                format!("{what} `{unit}` has no parameter `{}`", name.name),
                signature(),
            );
            ok = false;
            continue;
        };
        ok &= value_ok(c, v, bound);
        if let Some(expected) = mismatch(p, v) {
            c.err(
                "E1001",
                name.span,
                format!("parameter `{}` of `{unit}` is {expected}", p.name),
                format!("give `{}` a value of its type, or `:x.field` bound by `let`", p.name),
            );
            ok = false;
        }
    }
    for p in params.iter().filter(|p| p.required && p.ty != ColType::File) {
        if !args.iter().any(|(n, _)| n.name == p.name) {
            let span = args.first().map_or(Span::new(0, 0, 0), |a| a.0.span);
            c.err(
                "E1001",
                span,
                format!("the required parameter `{}` of `{unit}` is not given", p.name),
                format!("add `{} => <value>` to the call", p.name),
            );
            ok = false;
        }
    }
    ok
}

/// Le type attendu, si le littéral ne lui convient pas. Une valeur liée
/// (`:x.f`) se juge à l'exécution, comme le texte d'un formulaire.
fn mismatch(p: &ParamDef, v: &TestValue) -> Option<String> {
    let fits = match (v, p.ty) {
        (TestValue::Ref { .. }, _) => true,
        (TestValue::Null, _) => !p.required || p.nullable,
        (TestValue::Bool(_), ColType::Bool) => true,
        (TestValue::Int(_), ColType::Int | ColType::Id | ColType::Decimal(_)) => true,
        (TestValue::Dec(_, s), ColType::Decimal(scale)) => *s <= scale,
        (TestValue::Str(_), ColType::Text | ColType::Date | ColType::Timestamp | ColType::Enum(_) | ColType::Json) => {
            true
        }
        _ => false,
    };
    if fits {
        return None;
    }
    Some(match p.ty {
        ColType::Bool => "a `bool`: write `true` or `false`".into(),
        ColType::Int | ColType::Id => "a whole number: write `3`, or `:x.id`".into(),
        ColType::Decimal(s) => format!("a `decimal({s})`: write `12.50`, at most {s} digits after the point"),
        ColType::Text | ColType::Json => "a text: write it in single quotes".into(),
        ColType::Date => "a `date`: write `'2026-12-29'`".into(),
        ColType::Timestamp => "a `timestamp`: write `'2026-12-29T10:00:00Z'`".into(),
        ColType::Enum(_) => "a value of its enum, in single quotes".into(),
        _ if matches!(v, TestValue::Null) => "required: `null` leaves it out".into(),
        _ => "of a type a test cannot write".into(),
    })
}

/// `:x.f` nomme une valeur liée plus haut et l'un de ses champs.
fn value_ok(c: &mut Compiler, v: &TestValue, bound: &[Bound]) -> bool {
    let TestValue::Ref { name, path } = v else {
        return true;
    };
    let Some(b) = bound.iter().find(|b| b.name == name.name) else {
        c.err(
            "E1001",
            name.span,
            format!("`:{}` is not bound", name.name),
            format!(
                "bind it on an earlier step: `let {} = do <action>(...)` or `let {} = see <view>(...)`",
                name.name, name.name
            ),
        );
        return false;
    };
    let fields = b.fields.clone();
    field_ok(c, name.span, path, &fields, &format!("`{}`", name.name))
}

fn field_ok(c: &mut Compiler, span: Span, path: &[String], fields: &[(String, Vec<String>)], of: &str) -> bool {
    let names = || fields.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
    let Some((_, keys)) = fields.iter().find(|(n, _)| *n == path[0]) else {
        c.err(
            "E1001",
            span,
            format!("{of} has no field `{}`", path[0]),
            if fields.is_empty() {
                "it has no field: an action without `return`, or a view without columns".to_string()
            } else {
                format!("name one of: {}", names())
            },
        );
        return false;
    };
    let fit = match path.len() {
        1 => true,
        2 => keys.contains(&path[1]),
        _ => false,
    };
    if !fit {
        let joined = path.join(".");
        c.err(
            "E1001",
            span,
            format!("{of} has no field `{joined}`"),
            if keys.is_empty() {
                format!("`{}` is a plain value: write `{}`", path[0], path[0])
            } else {
                format!("the keys of `{}`: {}", path[0], keys.join(", "))
            },
        );
    }
    fit
}

/// `{x.f}` dans un chemin : une valeur liée et l'un de ses champs.
fn path_refs_ok(c: &mut Compiler, span: Span, path: &str, bound: &[Bound]) -> bool {
    let mut ok = true;
    let mut rest = path;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            c.err(
                "E1001",
                span,
                format!("path \"{path}\" opens `{{` without closing it"),
                "write `{x.field}`, a field of a value bound by `let x = ...`",
            );
            return false;
        };
        let inner = &after[..end];
        let mut parts = inner.split('.');
        let name = parts.next().unwrap_or_default().to_string();
        let fields: Vec<String> = parts.map(str::to_string).collect();
        if fields.is_empty() {
            c.err(
                "E1001",
                span,
                format!("`{{{inner}}}` names no field"),
                format!("write `{{{inner}.<field>}}`"),
            );
            ok = false;
        } else {
            ok &= value_ok(
                c,
                &TestValue::Ref {
                    name: ast::Ident { name, span },
                    path: fields,
                },
                bound,
            );
        }
        rest = &after[end + 1..];
    }
    ok
}

fn value(v: &TestValue) -> ir::TestValue {
    match v {
        TestValue::Null => ir::TestValue::Null,
        TestValue::Bool(b) => ir::TestValue::Bool(*b),
        TestValue::Int(n) => ir::TestValue::Int(*n),
        TestValue::Dec(n, s) => ir::TestValue::Dec(*n, *s),
        TestValue::Str(s) => ir::TestValue::Str(s.clone()),
        TestValue::Ref { name, path } => ir::TestValue::Ref(name.name.clone(), path.clone()),
    }
}
