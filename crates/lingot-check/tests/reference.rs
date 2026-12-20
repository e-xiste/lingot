//! La Todo de référence passe la vérification (critère du jalon 3).

use lingot_check::ir::*;
use lingot_check::{check_dir, report};
use std::path::PathBuf;

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/todo/app")
}

fn program() -> Program {
    let res = check_dir(&app_dir()).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

#[test]
fn reference_checks_without_error() {
    let p = program();
    assert_eq!(p.views.len(), 8);
    // Cinq actions intégrées depuis `auth_revoke_tokens`.
    assert_eq!(p.actions.len(), 5 + 11);
    assert_eq!(p.pages.len(), 8);
    assert_eq!(p.apis.len(), 3);
    assert_eq!(p.config.port, 8080);
}

#[test]
fn indexes_are_deduced_and_deduplicated() {
    let p = program();
    let mut trees: Vec<&str> = p
        .schema
        .trees
        .iter()
        .map(|s| s.as_str())
        .filter(|t| t.starts_with("i/") || t.starts_with("u/"))
        .collect();
    trees.sort();
    assert_eq!(
        trees,
        [
            "i/members/user_id",
            "i/task_tags/tag_id",
            "i/tasks/list_id+done+due",
            "i/tasks/list_id+due",
            // Index compté du tableau de bord (issue #29, 20 décembre 2026).
            "i/tasks/n(list_id+done+due)",
            "u/auth_user/email",
            "u/members/list_id+user_id",
            "u/tags/list_id+name",
            "u/task_tags/task_id+tag_id",
        ]
    );
}

#[test]
fn list_tasks_is_paged_on_its_index() {
    let p = program();
    let v = &p.views[p.view("list_tasks").unwrap()];
    assert_eq!(v.query.page, Some(50));
    assert!(v.query.sort.is_empty(), "the index serves the order");
    assert!(matches!(v.query.steps[0].access, Access::Range { .. }));
    assert_eq!(
        v.out.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["id", "title", "done", "due", "priority", "tags"]
    );
    assert!(matches!(&v.out[5].ty, Ty::List(f) if f.len() == 2));
}

#[test]
fn point_lookups_are_bounded() {
    let p = program();
    let e = report::explain(&p, "list_detail").unwrap();
    assert_eq!(e.rows_read_bound, Some(2));
    assert!(e.plan.iter().any(|l| l.starts_with("PointGet lists")));
    assert!(report::explain(&p, "nope").is_none());
}

#[test]
fn access_report_lists_policies_and_tables() {
    let p = program();
    let a = report::access(&p);
    let del = a.iter().find(|e| e.name == "delete_list").unwrap();
    assert_eq!(del.policy, "owns_list(:list_id)");
    assert_eq!(del.writes, ["lists", "members", "tags", "task_tags", "tasks"]);
    let lt = a.iter().find(|e| e.name == "list_tasks").unwrap();
    assert_eq!(lt.reads, ["members", "tags", "task_tags", "tasks"]);
    assert!(a.iter().all(|e| !e.policy.is_empty()));
    let json = report::access_json(&p);
    assert!(json.starts_with("[{\"name\":\"dashboard\",\"kind\":\"view\",\"policy\":\"authenticated\""));
}

#[test]
fn check_is_fast() {
    let dir = app_dir();
    let src = lingot_check::SourceSet::load(&dir).unwrap();
    let start = std::time::Instant::now();
    for _ in 0..10 {
        assert!(lingot_check::check(&src).program.is_some());
    }
    let per_run = start.elapsed() / 10;
    // Critère : moins de 100 ms sur la référence (mesuré en release dans le
    // journal de bord ; borne large ici pour les builds de test).
    assert!(per_run.as_millis() < 100, "check took {per_run:?}");
}
