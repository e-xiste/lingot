//! Chaque action de la référence : réussite, chaque code d'erreur, refus
//! d'accès ; une action en échec n'écrit rien (critère du jalon 6).

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_exec::{ExecError, auth, run_action};

const OWNER: u8 = 0;
const WRITE: u8 = 1;
const READ: u8 = 2;
const NORMAL: u8 = 1;
const HIGH: u8 = 2;

struct Fx {
    app: App,
    owner: u64,
    writer: u64,
    reader: u64,
    stranger: u64,
    list: u64,
    task: u64,
}

fn fixture(name: &str) -> Fx {
    let app = App::new(name);
    let owner = app.user("owner@x.io");
    let writer = app.user("writer@x.io");
    let reader = app.user("reader@x.io");
    let stranger = app.user("stranger@x.io");
    let list = one_id(app.act("create_list", &[text("Courses")], Some(owner)));
    app.act(
        "share_list",
        &[id(list), text("writer@x.io"), Value::Enum(WRITE)],
        Some(owner),
    )
    .unwrap();
    app.act(
        "share_list",
        &[id(list), text("Reader@X.io"), Value::Enum(READ)],
        Some(owner),
    )
    .unwrap();
    let task = one_id(app.act(
        "create_task",
        &[id(list), text("Lait"), Value::Null, Value::Enum(NORMAL)],
        Some(owner),
    ));
    Fx {
        app,
        owner,
        writer,
        reader,
        stranger,
        list,
        task,
    }
}

fn one_id(r: Result<Vec<Value>, ExecError>) -> u64 {
    match r.unwrap().as_slice() {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

impl Fx {
    /// L'action échoue avec `want` et n'écrit rien.
    fn refused(&self, action: &str, params: &[Value], user: Option<u64>, want: ExecError) {
        let before = self.app.fingerprint();
        assert_eq!(self.app.act(action, params, user), Err(want), "{action} by {user:?}");
        assert!(before == self.app.fingerprint(), "{action} wrote something");
    }

    fn tasks(&self) -> Vec<Vec<Value>> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let p = self
                .app
                .view_at(
                    "list_tasks",
                    &[id(self.list), Value::Null, Value::Null],
                    Some(self.owner),
                    cursor.as_deref(),
                )
                .unwrap();
            all.extend(p.rows);
            match p.next_cursor {
                Some(c) => cursor = Some(c),
                None => return all,
            }
        }
    }

    fn members(&self) -> Vec<Vec<Value>> {
        self.app.view("list_members", &[id(self.list)], self.owner).unwrap()
    }
}

#[test]
fn create_list() {
    let f = fixture("create_list");
    let l2 = one_id(f.app.act("create_list", &[text("Travail")], Some(f.stranger)));
    assert_eq!(
        f.app.view("my_lists", &[], f.stranger).unwrap(),
        [vec![id(l2), text("Travail"), Value::Enum(OWNER)]]
    );
    assert_eq!(
        one_id(f.app.act("create_list", &[text(&"x".repeat(100))], Some(f.stranger))),
        l2 + 1
    );
    f.refused("create_list", &[text("")], Some(f.owner), failed("name_length"));
    f.refused(
        "create_list",
        &[text(&"é".repeat(101))],
        Some(f.owner),
        failed("name_length"),
    );
    f.refused("create_list", &[text("x")], None, ExecError::Unauthenticated);
}

#[test]
fn rename_list() {
    let f = fixture("rename_list");
    f.app
        .act("rename_list", &[id(f.list), text("Marché")], Some(f.owner))
        .unwrap();
    assert_eq!(
        f.app.view("list_detail", &[id(f.list)], f.reader).unwrap(),
        [vec![id(f.list), text("Marché"), Value::Enum(READ)]]
    );
    f.refused(
        "rename_list",
        &[id(f.list), text("")],
        Some(f.owner),
        failed("name_length"),
    );
    for u in [f.writer, f.reader, f.stranger] {
        f.refused("rename_list", &[id(f.list), text("x")], Some(u), ExecError::Forbidden);
    }
    f.refused(
        "rename_list",
        &[id(f.list), text("x")],
        None,
        ExecError::Unauthenticated,
    );
    f.refused(
        "rename_list",
        &[id(9999), text("x")],
        Some(f.owner),
        ExecError::Forbidden,
    );
}

#[test]
fn delete_list_cascades() {
    let f = fixture("delete_list");
    f.app
        .act("add_tag", &[id(f.task), text("frais")], Some(f.owner))
        .unwrap();
    for u in [f.writer, f.reader, f.stranger] {
        f.refused("delete_list", &[id(f.list)], Some(u), ExecError::Forbidden);
    }
    f.app.act("delete_list", &[id(f.list)], Some(f.owner)).unwrap();
    for u in [f.owner, f.writer, f.reader] {
        assert!(f.app.view("my_lists", &[], u).unwrap().is_empty());
        assert_eq!(f.app.view("task_detail", &[id(f.task)], u), Err(ExecError::Forbidden));
    }
    // Plus aucune ligne dans les tables de l'application, ni dans leurs index.
    for (name, items) in f.app.fingerprint() {
        if name.contains("lists") || name.contains("members") || name.contains("tasks") || name.contains("tags") {
            assert!(items.is_empty(), "{name} still has {} entries", items.len());
        }
    }
    f.refused("delete_list", &[id(f.list)], Some(f.owner), ExecError::Forbidden);
}

#[test]
fn share_and_unshare() {
    let f = fixture("share");
    let m = f.members();
    assert_eq!(m.len(), 3);
    assert_eq!(m[0][1..], [text("owner@x.io"), Value::Enum(OWNER)]);
    assert_eq!(m[1][1..], [text("reader@x.io"), Value::Enum(READ)]);
    assert_eq!(m[2][1..], [text("writer@x.io"), Value::Enum(WRITE)]);
    let p = |email: &str, role: u8| [id(f.list), text(email), Value::Enum(role)];
    f.refused(
        "share_list",
        &p("stranger@x.io", OWNER),
        Some(f.owner),
        failed("invalid_role"),
    );
    f.refused(
        "share_list",
        &p("nobody@x.io", READ),
        Some(f.owner),
        failed("user_not_found"),
    );
    f.refused(
        "share_list",
        &p("WRITER@x.io", READ),
        Some(f.owner),
        failed("already_member"),
    );
    f.refused(
        "share_list",
        &p("owner@x.io", READ),
        Some(f.owner),
        failed("already_member"),
    );
    for u in [f.writer, f.reader, f.stranger] {
        f.refused("share_list", &p("stranger@x.io", READ), Some(u), ExecError::Forbidden);
    }
    f.refused(
        "share_list",
        &p("stranger@x.io", READ),
        None,
        ExecError::Unauthenticated,
    );

    let (owner_row, reader_row) = (m[0][0].clone(), m[1][0].clone());
    for u in [f.writer, f.reader, f.stranger] {
        f.refused(
            "unshare_list",
            std::slice::from_ref(&reader_row),
            Some(u),
            ExecError::Forbidden,
        );
    }
    f.refused("unshare_list", &[id(9999)], Some(f.owner), ExecError::Forbidden);
    // Le propriétaire ne se retire pas : l'action réussit sans rien supprimer.
    f.app.act("unshare_list", &[owner_row], Some(f.owner)).unwrap();
    assert_eq!(f.members().len(), 3);
    f.app.act("unshare_list", &[reader_row], Some(f.owner)).unwrap();
    assert_eq!(f.members().len(), 2);
    assert_eq!(
        f.app.view("list_detail", &[id(f.list)], f.reader),
        Err(ExecError::Forbidden)
    );
    assert!(f.app.view("my_lists", &[], f.reader).unwrap().is_empty());
}

#[test]
fn create_task() {
    let f = fixture("create_task");
    let due = Value::Date(today() + 3);
    let t = one_id(f.app.act(
        "create_task",
        &[id(f.list), text("Pain"), due.clone(), Value::Enum(HIGH)],
        Some(f.writer),
    ));
    let rows = f.tasks();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        [
            id(t),
            text("Pain"),
            Value::Bool(false),
            due,
            Value::Enum(HIGH),
            Value::List(vec![])
        ],
        "dated first"
    );
    assert_eq!(
        rows[1][..5],
        [
            id(f.task),
            text("Lait"),
            Value::Bool(false),
            Value::Null,
            Value::Enum(NORMAL)
        ]
    );
    let p = |title: &str| [id(f.list), text(title), Value::Null, Value::Enum(NORMAL)];
    one_id(f.app.act("create_task", &p(&"x".repeat(200)), Some(f.owner)));
    f.refused("create_task", &p(""), Some(f.owner), failed("title_length"));
    f.refused(
        "create_task",
        &p(&"x".repeat(201)),
        Some(f.owner),
        failed("title_length"),
    );
    f.refused("create_task", &p("x"), Some(f.reader), ExecError::Forbidden);
    f.refused("create_task", &p("x"), Some(f.stranger), ExecError::Forbidden);
    f.refused("create_task", &p("x"), None, ExecError::Unauthenticated);
    f.refused(
        "create_task",
        &[id(9999), text("x"), Value::Null, Value::Enum(NORMAL)],
        Some(f.owner),
        ExecError::Forbidden,
    );
}

#[test]
fn update_done_delete_task() {
    let f = fixture("update_task");
    let due = Value::Date(today());
    f.app
        .act(
            "update_task",
            &[id(f.task), text("Lait entier"), due.clone(), Value::Enum(HIGH)],
            Some(f.writer),
        )
        .unwrap();
    assert_eq!(
        f.tasks()[0][..5],
        [
            id(f.task),
            text("Lait entier"),
            Value::Bool(false),
            due,
            Value::Enum(HIGH)
        ]
    );
    f.app
        .act(
            "update_task",
            &[id(f.task), text("Lait"), Value::Null, Value::Enum(NORMAL)],
            Some(f.owner),
        )
        .unwrap();
    assert_eq!(f.tasks()[0][3], Value::Null, "due date removed");
    let p = |title: &str| [id(f.task), text(title), Value::Null, Value::Enum(NORMAL)];
    f.refused("update_task", &p(""), Some(f.owner), failed("title_length"));
    f.refused(
        "update_task",
        &p(&"x".repeat(201)),
        Some(f.owner),
        failed("title_length"),
    );
    for u in [f.reader, f.stranger] {
        f.refused("update_task", &p("x"), Some(u), ExecError::Forbidden);
        f.refused(
            "set_task_done",
            &[id(f.task), Value::Bool(true)],
            Some(u),
            ExecError::Forbidden,
        );
        f.refused("delete_task", &[id(f.task)], Some(u), ExecError::Forbidden);
    }
    f.refused("update_task", &p("x"), None, ExecError::Unauthenticated);
    f.refused(
        "set_task_done",
        &[id(f.task), Value::Bool(true)],
        None,
        ExecError::Unauthenticated,
    );
    f.refused("delete_task", &[id(f.task)], None, ExecError::Unauthenticated);

    f.app
        .act("set_task_done", &[id(f.task), Value::Bool(true)], Some(f.writer))
        .unwrap();
    assert_eq!(f.tasks()[0][2], Value::Bool(true));
    let dash = f.app.view("dashboard", &[], f.owner).unwrap();
    assert_eq!(dash[0][3..], [Value::Int(0), Value::Int(0), Value::Int(1)]);
    f.app
        .act("set_task_done", &[id(f.task), Value::Bool(false)], Some(f.owner))
        .unwrap();
    assert_eq!(
        f.app.view("dashboard", &[], f.owner).unwrap()[0][3..],
        [Value::Int(1), Value::Int(0), Value::Int(0)]
    );

    f.app.act("delete_task", &[id(f.task)], Some(f.writer)).unwrap();
    assert!(f.tasks().is_empty());
    f.refused("delete_task", &[id(f.task)], Some(f.owner), ExecError::Forbidden);
}

#[test]
fn tags() {
    let f = fixture("tags");
    let t2 = one_id(f.app.act(
        "create_task",
        &[id(f.list), text("Pain"), Value::Null, Value::Enum(NORMAL)],
        Some(f.owner),
    ));
    f.app
        .act("add_tag", &[id(f.task), text("frais")], Some(f.writer))
        .unwrap();
    f.app.act("add_tag", &[id(t2), text("frais")], Some(f.owner)).unwrap();
    f.app.act("add_tag", &[id(t2), text("frais")], Some(f.owner)).unwrap();
    f.app.act("add_tag", &[id(t2), text("bio")], Some(f.owner)).unwrap();
    let tags = f.app.view("list_tags", &[id(f.list)], f.reader).unwrap();
    assert_eq!(
        tags.iter().map(|t| t[1].clone()).collect::<Vec<_>>(),
        [text("bio"), text("frais")],
        "one tag per name"
    );
    let (bio, frais) = (tags[0][0].clone(), tags[1][0].clone());
    let detail = f.app.view("task_detail", &[id(t2)], f.reader).unwrap();
    assert_eq!(
        detail[0][8],
        Value::List(vec![vec![bio.clone(), text("bio")], vec![frais.clone(), text("frais")]])
    );
    // Filtre par étiquette.
    let by_tag = f
        .app
        .view("list_tasks", &[id(f.list), Value::Null, bio.clone()], f.reader)
        .unwrap();
    assert_eq!(by_tag.iter().map(|t| t[0].clone()).collect::<Vec<_>>(), [id(t2)]);

    f.refused("add_tag", &[id(f.task), text("")], Some(f.owner), failed("tag_length"));
    f.refused(
        "add_tag",
        &[id(f.task), text(&"x".repeat(51))],
        Some(f.owner),
        failed("tag_length"),
    );
    f.app
        .act("add_tag", &[id(f.task), text(&"x".repeat(50))], Some(f.owner))
        .unwrap();
    for u in [f.reader, f.stranger] {
        f.refused("add_tag", &[id(f.task), text("x")], Some(u), ExecError::Forbidden);
        f.refused("remove_tag", &[id(t2), bio.clone()], Some(u), ExecError::Forbidden);
    }
    f.refused("add_tag", &[id(f.task), text("x")], None, ExecError::Unauthenticated);
    f.refused("remove_tag", &[id(t2), bio.clone()], None, ExecError::Unauthenticated);

    f.app.act("remove_tag", &[id(t2), bio], Some(f.writer)).unwrap();
    let detail = f.app.view("task_detail", &[id(t2)], f.owner).unwrap();
    assert_eq!(detail[0][8], Value::List(vec![vec![frais, text("frais")]]));
    // L'étiquette reste dans la liste, pour les filtres.
    assert_eq!(f.app.view("list_tags", &[id(f.list)], f.owner).unwrap().len(), 3);
}

/// Une étiquette d'une autre liste ne s'attache pas : `add_tag` crée la sienne.
#[test]
fn tags_stay_in_their_list() {
    let f = fixture("tags_scope");
    let other = one_id(f.app.act("create_list", &[text("Autre")], Some(f.stranger)));
    let ot = one_id(f.app.act(
        "create_task",
        &[id(other), text("x"), Value::Null, Value::Enum(NORMAL)],
        Some(f.stranger),
    ));
    f.app
        .act("add_tag", &[id(ot), text("frais")], Some(f.stranger))
        .unwrap();
    f.app
        .act("add_tag", &[id(f.task), text("frais")], Some(f.owner))
        .unwrap();
    let mine = f.app.view("list_tags", &[id(f.list)], f.owner).unwrap();
    let theirs = f.app.view("list_tags", &[id(other)], f.stranger).unwrap();
    assert_eq!((mine.len(), theirs.len()), (1, 1));
    assert_ne!(mine[0][0], theirs[0][0]);
}

/// Plusieurs actions dans une même transaction : celle qui échoue est
/// défaite, les autres restent (commit groupé).
#[test]
fn failed_action_in_a_batch_leaves_the_others() {
    let f = fixture("batch");
    let a = &f.app.p.actions[f.app.p.action("create_task").unwrap()];
    let s = &f.app.p.schema;
    let p = |title: &str| vec![id(f.list), text(title), Value::Null, Value::Enum(NORMAL)];
    let results = f
        .app
        .store
        .write(true, |w| -> Result<_, ExecError> {
            Ok([
                run_action(s, w, a, p("un"), Some(f.owner), now()),
                run_action(s, w, a, p(""), Some(f.owner), now()),
                run_action(s, w, a, p("deux"), Some(f.reader), now()),
                run_action(s, w, a, p("trois"), Some(f.writer), now()),
            ])
        })
        .unwrap();
    assert!(results[0].is_ok() && results[3].is_ok());
    assert_eq!(results[1], Err(failed("title_length")));
    assert_eq!(results[2], Err(ExecError::Forbidden));
    let titles: Vec<Value> = f.tasks().iter().map(|t| t[1].clone()).collect();
    assert_eq!(titles, [text("Lait"), text("un"), text("trois")]);
}

#[test]
fn journal_records_successful_actions_only() {
    use lingot_store::Reader;
    use lingot_store::schema::TREE_JOURNAL;
    let f = fixture("journal");
    let read = || {
        let r = f.app.store.read().unwrap();
        let mut lines = Vec::new();
        r.scan(
            TREE_JOURNAL,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            &mut |_, v| {
                lines.push(String::from_utf8(v.to_vec()).unwrap());
                Ok(true)
            },
        )
        .unwrap();
        lines
    };
    let lines = read();
    assert_eq!(lines.len(), 4, "{lines:#?}");
    assert!(
        lines[0].ends_with(&format!("\t{}\tcreate_list\tname=Courses", f.owner)),
        "{}",
        lines[0]
    );
    assert!(
        lines[3].ends_with("\tcreate_task\tlist_id=1\ttitle=Lait\tdue=\\N\tpriority=normal"),
        "{}",
        lines[3]
    );
    f.refused(
        "create_task",
        &[id(f.list), text(""), Value::Null, Value::Enum(NORMAL)],
        Some(f.owner),
        failed("title_length"),
    );
    assert_eq!(read().len(), 4);
}

#[test]
fn auth_accounts_sessions_tokens() {
    let app = App::new("auth");
    let s = &app.p.schema;
    assert_eq!(
        auth::check_signup(" Ana@Example.org ", "12345678", 8),
        Ok("ana@example.org".to_string())
    );
    assert_eq!(auth::check_signup("ana", "12345678", 8), Err(failed("email_invalid")));
    assert_eq!(
        auth::check_signup("ana@example.org", "1234567", 8),
        Err(failed("password_too_short"))
    );

    let hash = auth::hash_password("12345678");
    let (uid, session) = app
        .store
        .write(true, |w| -> Result<_, ExecError> {
            let uid = auth::create_user(w, s, "ana@example.org", &hash, now())?;
            Ok((uid, auth::create_session(w, uid, now())?))
        })
        .unwrap();
    let before = app.fingerprint();
    let again = app
        .store
        .write(true, |w| auth::create_user(w, s, "ana@example.org", &hash, now()));
    assert_eq!(again, Err(failed("email_taken")));
    assert!(before == app.fingerprint());

    let r = app.store.read().unwrap();
    assert_eq!(auth::find_user(&r, s, "ana@example.org"), Ok(Some(uid)));
    assert_eq!(auth::find_user(&r, s, "bob@example.org"), Ok(None));
    let stored = auth::password_hash(&r, uid).unwrap().unwrap();
    assert!(auth::verify_password("12345678", &stored) && !auth::verify_password("123456789", &stored));
    assert_eq!(auth::session_user(&r, &session, now()), Ok(Some(uid)));
    assert_eq!(
        auth::session_user(&r, &session, now() + auth::SESSION_MICROS + 1),
        Ok(None),
        "expired"
    );
    assert_eq!(
        auth::session_user(&r, &session.replace(|c: char| c.is_ascii_alphanumeric(), "A"), now()),
        Ok(None)
    );
    assert_eq!(auth::session_user(&r, "", now()), Ok(None));
    drop(r);

    let token = app.store.write(true, |w| auth::create_token(w, uid, "ci")).unwrap();
    let r = app.store.read().unwrap();
    assert_eq!(auth::token_user(&r, &token), Ok(Some(uid)));
    assert_eq!(auth::token_user(&r, &session), Ok(None), "a session id is not a token");
    assert_eq!(auth::token_user(&r, "lgt_nope"), Ok(None));
    drop(r);
    // Ni la session ni le jeton ne sont stockés en clair.
    for (name, items) in app.fingerprint() {
        for (k, v) in items {
            for secret in [session.as_bytes(), token.as_bytes(), b"12345678".as_slice()] {
                assert!(
                    !k.windows(secret.len()).any(|w| w == secret) && !v.windows(secret.len()).any(|w| w == secret),
                    "{name}"
                );
            }
        }
    }
    app.store.write(true, |w| auth::delete_session(w, &session)).unwrap();
    assert_eq!(
        auth::session_user(&app.store.read().unwrap(), &session, now()),
        Ok(None)
    );
    // La table intégrée se lit depuis une vue, sans le hachage.
    let me = app.user("owner@x.io");
    let l = app.act("create_list", &[text("L")], Some(me)).unwrap();
    assert_eq!(
        app.view("list_members", &[l[0].clone()], me).unwrap()[0][1],
        text("owner@x.io")
    );
}
