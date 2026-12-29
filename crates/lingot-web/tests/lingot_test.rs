//! `lingot test` (issue #15, 29 décembre 2026) : les essais déclarés dans la
//! source, joués chacun sur une base neuve.

use lingot_web::app::testing::run_tests;
use std::path::PathBuf;

const TOML: &str = "name = \"t\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n[auth]\nlogin_page = \"/login\"\n[operator]\nheader = \"X-Op\"\ntoken_env = \"T_OP\"\n";

const SOURCE: &str = "
table boards (id id primary key, owner id not null references auth_user(id) on delete cascade, name text not null, price decimal(2) not null default 0, created_at timestamp not null default now());
table cards (id id primary key, board_id id not null references boards(id) on delete cascade, title text not null);
table colors (id id primary key, name text not null, unique (name));

predicate owns(b id) as exists (select 1 from boards x where x.id = :b and x.owner = session.user_id);

action create_board(name text, price decimal(2) = 0) as
begin
  check length(trim(:name)) between 1 and 40 else 'invalid_name';
  let id = insert into boards (owner, name, price) values (session.user_id, trim(:name), :price) returning id;
  return :id as id, :name as name;
end;
policy create_board: authenticated;

action add_card(board_id id, title text) as
begin
  let id = insert into cards (board_id, title) values (:board_id, :title) returning id;
  return :id as id;
end;
policy add_card: owns(:board_id) else not_found;

action purge_cards() as
begin
  delete from cards where id > 0;
end;
policy purge_cards: operator;

view board(id id) returns one as
  select b.id, b.name, b.price, b.created_at, u.email as owner.email from boards b join auth_user u on u.id = b.owner where b.id = :id;
policy board: owns(:id) else not_found;

view cards_of(board_id id) as
  select c.id, c.title from cards c where c.board_id = :board_id order by c.id limit 50;
policy cards_of: owns(:board_id) else not_found;

view colors_all() as select c.id, c.name from colors c order by c.name limit 20 scan (colors);
policy colors_all: public;

page \"/login\" () render \"login.html\";
page \"/boards/{id}\" (id id) load b = board(id => :id) load cards = cards_of(board_id => :id) render \"board.html\";
";

const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><title>l</title></head><body><h1>Log in</h1></body></html>";
const BOARD: &str = "<!doctype html><html lang=\"en\"><head><title>b</title><style>h1{}</style></head><body><header>x</header><h1>{{b.name}}</h1><ul>{{#each cards.rows as c}}<li>{{c.title}}</li>{{/each}}</ul></body></html>";

fn app(name: &str, tests: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-test-decl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("seed")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("tests.lingot"), tests).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::write(dir.join("templates/board.html"), BOARD).unwrap();
    std::fs::write(dir.join("seed/colors.csv"), "id,name\n1,red\n2,blue\n").unwrap();
    dir
}

fn check_errors(name: &str, tests: &str) -> Vec<String> {
    let dir = app(name, tests);
    let res = lingot_check::check_dir(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    res.errors.iter().map(|e| format!("{} {}", e.code, e.message)).collect()
}

const PASSING: &str = r#"
test "an owner works on a board and a stranger sees nothing" as
begin
  as 'ana@example.com';
  let b = do create_board(name => ' Courses ', price => 12.5) expect ok expect (name = ' Courses ');
  see board(id => :b.id) expect (name = 'Courses', price = 12.50, owner.email = 'ana@example.com');
  let c = do add_card(board_id => :b.id, title => 'Pain & lait');
  see cards_of(board_id => :b.id) expect rows 1 (title = 'Pain & lait', id = :c.id);
  get "/boards/{b.id}" expect 200 contains 'Courses' contains 'Pain & lait' lacks 'Beurre';
  do create_board(name => '') expect 400 'invalid_name';
  as 'bob@example.com';
  do add_card(board_id => :b.id, title => 'x') expect 404;
  see board(id => :b.id) expect 'not_found';
  get "/boards/{b.id}" expect 404;
  as anonymous;
  do create_board(name => 'x') expect 401;
  get "/boards/{b.id}" expect 303 contains '/login';
  as operator;
  do purge_cards() expect ok;
  as 'ana@example.com';
  see cards_of(board_id => :b.id) expect rows 0;
end;

test "each test starts from a fresh data file, with its seed" seed "seed" as
begin
  as 'ana@example.com';
  see colors_all() expect rows 2 (name = 'blue');
  let b = do create_board(name => 'Seul');
  see board(id => :b.id) expect (id = 1);
end;

test "a second test sees no row of the first" as
begin
  see colors_all() expect rows 0;
end;
"#;

/// Les deux essais qui jouent des `test` passent l'un après l'autre : le
/// premier compte les dossiers temporaires restés après lui.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn declared_tests_run_on_a_fresh_data_file_each() {
    let _one = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = app("pass", PASSING);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(program.tests.len(), 3);
    assert_eq!(program.tests[0].accounts, ["ana@example.com", "bob@example.com"]);
    let out = run_tests(&dir, &program, None).unwrap();
    for o in &out {
        assert!(o.failure.is_none(), "{}: {:?}", o.name, o.failure);
    }
    assert_eq!(out.len(), 3);
    // Le filtre retient les essais dont le nom contient le texte.
    let one = run_tests(&dir, &program, Some("fresh data")).unwrap();
    assert_eq!(one.len(), 1);
    // Aucun dossier temporaire ne reste.
    let left = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("lingot-test-{}-", std::process::id()))
        })
        .count();
    assert_eq!(left, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failing_step_says_where_what_was_expected_and_what_came() {
    let _one = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tests = r#"
test "wrong field" as
begin
  as 'ana@example.com';
  let b = do create_board(name => 'Courses');
  see board(id => :b.id) expect (name = 'Autre');
  do create_board(name => 'never reached');
end;

test "wrong outcome" as
begin
  as 'bob@example.com';
  do create_board(name => '');
end;

test "wrong page" as
begin
  as 'ana@example.com';
  let b = do create_board(name => 'Courses');
  get "/boards/{b.id}" expect 200 contains 'Marché';
end;

test "wrong status of a page" as
begin
  get "/boards/1" expect 200;
end;
"#;
    let dir = app("fail", tests);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let out = run_tests(&dir, &program, None).unwrap();
    let f = out[0].failure.as_ref().expect("wrong field fails");
    assert_eq!((f.line, f.col), (6, 3));
    assert_eq!(f.step, "see board");
    assert_eq!(f.expected, "name = \"Autre\"");
    assert_eq!(f.got, "name = \"Courses\"");
    let f = out[1].failure.as_ref().expect("wrong outcome fails");
    assert_eq!(f.expected, "ok");
    assert!(f.got.starts_with("400 'invalid_name'"), "{}", f.got);
    let f = out[2].failure.as_ref().expect("wrong page fails");
    assert_eq!(f.step, "get /boards/1");
    assert!(f.got.contains("text absent: x Courses"), "{}", f.got);
    let f = out[3].failure.as_ref().expect("an anonymous page fails");
    assert!(f.got.starts_with("status 303"), "{}", f.got);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wrong_test_is_an_error_of_lingot_check() {
    let errs = check_errors(
        "e1",
        r#"
test "t" as
begin
  as 'ana';
  do create_bord(name => 'a');
  do create_board(nam => 'a');
  do create_board(name => 3, price => 1.234);
  let b = do create_board(name => 'a');
  see board(id => :x.id);
  see board(id => :b.idd) expect (nme = 1) expect contains 'a';
  get "boards" expect rows 1;
  let g = get "/login";
  let b = do create_board(name => 'b');
end;

test "t" as
begin
  as 'ana@example.com';
end;
"#,
    );
    let want = [
        "E1001 `ana` is not an email",
        "E1001 no declared action `create_bord`",
        "E1001 action `create_board` has no parameter `nam`",
        "E1001 the required parameter `name` of `create_board` is not given",
        "E1001 parameter `name` of `create_board` is a text: write it in single quotes",
        "E1001 parameter `price` of `create_board` is a `decimal(2)`: write `12.50`, at most 2 digits after the point",
        "E1001 `:x` is not bound",
        "E1001 `b` has no field `idd`",
        "E1001 the result of this step has no field `nme`",
        "E1001 this expectation does not apply to a `see` step",
        "E1001 path \"boards\" does not start with `/`",
        "E1001 this expectation does not apply to a `get` step",
        "E1001 a `get` step binds no value",
        "E1001 `b` is already bound in this test",
        "E1001 two tests are named \"t\"",
        "E1001 test \"t\" has no step to check",
    ];
    for w in want {
        assert!(errs.iter().any(|e| e == w), "missing `{w}` in {errs:#?}");
    }
    assert_eq!(errs.len(), want.len(), "{errs:#?}");
}

#[test]
fn a_test_is_parsed_with_its_syntax_errors_named() {
    let errs = check_errors("e2", "test \"t\" as begin as 'a@b.c'; do x() expect maybe; end;");
    assert!(
        errs.iter()
            .any(|e| e.starts_with("E0101 unexpected `maybe`, expected an expectation")),
        "{errs:#?}"
    );
    let errs = check_errors("e3", "test \"t\" as begin get \"/\" expect 999; end;");
    assert!(errs.iter().any(|e| e == "E1001 999 is not an HTTP status"), "{errs:#?}");
    let errs = check_errors("e4", "test \"t\" seed \"../data\" as begin get \"/login\"; end;");
    assert!(
        errs.iter()
            .any(|e| e == "E1001 seed folder \"../data\" is not inside the application"),
        "{errs:#?}"
    );
}

#[test]
fn at_fixes_the_clock_of_the_test() {
    let _one = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tests = r#"
test "a board made at a fixed instant carries it" as
begin
  as 'ana@example.com';
  at '2027-03-01T08:00:00Z';
  let b = do create_board(name => 'Mars');
  see board(id => :b.id) expect (created_at = '2027-03-01T08:00:00Z');
  at '2026-01-02T00:00:00+01:00';
  let c = do create_board(name => 'Janvier');
  see board(id => :c.id) expect (created_at = '2026-01-01T23:00:00Z');
end;
"#;
    let dir = app("at", tests);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let out = run_tests(&dir, &program, None).unwrap();
    assert!(out[0].failure.is_none(), "{:?}", out[0].failure);
    let _ = std::fs::remove_dir_all(&dir);
    let errs = check_errors("at-bad", "test \"t\" as begin at 'demain'; get \"/login\"; end;");
    assert!(
        errs.iter().any(|e| e == "E1001 `demain` is not a timestamp"),
        "{errs:#?}"
    );
}
