//! `lingot test` (issue #15, 29 décembre 2026) : joue les essais déclarés
//! dans la source. Chaque essai a sa base neuve, dans un dossier temporaire
//! effacé à la fin ; les comptes nommés par ses `as '<email>'` y sont créés
//! avant la première étape. Une action passe par le chemin de `lingot try`
//! (règle, `check`, contraintes) ; une vue par sa règle et ses `check` ; un
//! `get` par le serveur lui-même, sur un port de la boucle locale, avec la
//! session du compte courant.

use super::*;
use lingot_check::ir::{Test, TestExpect, TestKind, TestValue};
use lingot_syntax::ast::TestCaller;
use lingot_syntax::json::Json;
use std::path::{Path, PathBuf};

/// Ce qu'un essai a donné.
#[derive(Debug)]
pub struct Outcome {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub micros: u64,
    /// `None` : l'essai passe.
    pub failure: Option<Failure>,
}

/// La première étape qui n'a pas rendu ce qu'elle attendait.
#[derive(Debug)]
pub struct Failure {
    pub line: u32,
    pub col: u32,
    /// L'étape, en abrégé : `do create_note`, `get /notes/3`.
    pub step: String,
    pub expected: String,
    pub got: String,
}

/// Joue les essais du programme dont le nom contient `filter` (tous sans
/// filtre), l'un après l'autre.
pub fn run_tests(app_dir: &Path, program: &Program, filter: Option<&str>) -> Result<Vec<Outcome>, String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("lingot: cannot start the runtime: {e}"))?;
    rt.block_on(async {
        let mut out = Vec::new();
        for (i, t) in program.tests.iter().enumerate() {
            if filter.is_some_and(|f| !t.name.contains(f)) {
                continue;
            }
            let started = Instant::now();
            let failure = match run_one(app_dir, program, t, i).await {
                Ok(f) => f,
                Err(e) => Some(Failure {
                    line: t.line,
                    col: 1,
                    step: "setup".into(),
                    expected: "a fresh data file".into(),
                    got: e,
                }),
            };
            out.push(Outcome {
                name: t.name.clone(),
                file: t.file.clone(),
                line: t.line,
                micros: started.elapsed().as_micros() as u64,
                failure,
            });
        }
        Ok(out)
    })
}

/// Le dossier temporaire d'un essai, effacé quand il est lâché.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn run_one(app_dir: &Path, program: &Program, t: &Test, i: usize) -> Result<Option<Failure>, String> {
    // Un numéro propre à chaque essai joué : deux exécutions dans un même
    // processus (essais Rust en parallèle) n'ouvrent jamais la même base.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = Scratch(std::env::temp_dir().join(format!("lingot-test-{}-{n}-{i}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).map_err(|e| format!("cannot create {}: {e}", dir.0.display()))?;
    let store =
        Arc::new(Store::open(&dir.0.join("test.redb"), &program.schema.trees, 16 << 20).map_err(|e| e.to_string())?);
    crate::sync_schema(&store, program, false)?;
    if let Some(seed) = &t.seed {
        let folder = app_dir.join(seed);
        let hash = |pw: &[String]| {
            pw.iter()
                .map(|p| lingot_exec::auth::hash_password_for_import(p))
                .collect()
        };
        lingot_store::import::import_dir_limited(
            &store,
            &program.schema,
            &folder,
            &hash,
            program.config.max_file_bytes,
        )
        .map_err(|e| format!("seed \"{seed}\" ({}): {e}", folder.display()))?;
    }
    let schema = &program.schema;
    let now = now_micros();
    let mut users: Vec<(String, u64)> = Vec::new();
    for email in &t.accounts {
        let id = store
            .write(true, |w| -> Result<u64, ExecError> {
                match lingot_exec::auth::find_user(w, schema, email)? {
                    Some(id) => Ok(id),
                    // Personne ne s'y connecte : la session est posée par
                    // l'essai, le mot de passe n'a pas à être haché.
                    None => lingot_exec::auth::create_user(w, schema, email, "-", now / 1_000_000),
                }
            })
            .map_err(|e| format!("account {email}: {}", exec_message(&e)))?;
        users.push((email.clone(), id));
    }
    // Un `schedule` ne part pas pendant un essai : le serveur démarré pour
    // un `get` le lancerait au bout de son intervalle, et l'essai ne
    // donnerait plus le même résultat d'une fois sur l'autre.
    let mut quiet = program.clone();
    quiet.schedules.clear();
    let app = App::with_operator(store.clone(), quiet, None, true, None)?;
    let mut run = Run {
        app: app.clone(),
        users,
        caller: TestCaller::Anonymous,
        binds: Vec::new(),
        server: None,
        sessions: Vec::new(),
    };
    let mut failure = None;
    for s in &t.steps {
        if let Err(f) = run.step(s).await {
            failure = Some(f);
            break;
        }
    }
    if let Some((_, h)) = run.server.take() {
        h.abort();
    }
    drop(run);
    app.writer.stop().await;
    drop(app);
    let _ = store.close();
    drop(store);
    Ok(failure)
}

struct Run {
    app: Arc<App>,
    users: Vec<(String, u64)>,
    caller: TestCaller,
    binds: Vec<(String, Json)>,
    server: Option<(u16, tokio::task::JoinHandle<std::io::Result<()>>)>,
    sessions: Vec<(u64, String)>,
}

/// Ce qu'une étape `do` ou `see` a rendu.
struct Answer {
    status: u16,
    code: Option<String>,
    why: Option<String>,
    /// `do` : l'objet de `return` ; `see` : la liste des lignes.
    value: Json,
}

impl Run {
    fn user(&self) -> Option<u64> {
        match &self.caller {
            TestCaller::Email(e) => {
                let e = e.trim().to_lowercase();
                self.users.iter().find(|(m, _)| *m == e).map(|(_, id)| *id)
            }
            _ => None,
        }
    }

    async fn step(&mut self, s: &lingot_check::ir::TestStep) -> Result<(), Failure> {
        let fail = |step: &str, expected: String, got: String| Failure {
            line: s.line,
            col: s.col,
            step: step.to_string(),
            expected,
            got,
        };
        match &s.kind {
            TestKind::As(c) => {
                self.caller = c.clone();
                Ok(())
            }
            TestKind::At(t) => {
                self.app.clock.set(Some(*t));
                Ok(())
            }
            TestKind::Do { action, args } => {
                let shown = format!("do {action}");
                let pairs = self.pairs(args).map_err(|e| fail(&shown, "bound values".into(), e))?;
                let a = self.call(action, &pairs).await;
                self.judge(s, &shown, &a, false)?;
                if let Some(b) = &s.bind {
                    self.binds.push((b.clone(), a.value));
                }
                Ok(())
            }
            TestKind::See { view, args } => {
                let shown = format!("see {view}");
                let pairs = self.pairs(args).map_err(|e| fail(&shown, "bound values".into(), e))?;
                let a = self.see(view, &pairs);
                self.judge(s, &shown, &a, true)?;
                if let Some(b) = &s.bind {
                    let first = match &a.value {
                        Json::Arr(rows) => rows.first().cloned().unwrap_or(Json::Null),
                        _ => Json::Null,
                    };
                    self.binds.push((b.clone(), first));
                }
                Ok(())
            }
            TestKind::Get { path } => {
                let path = self.fill(path).map_err(|e| fail("get", "bound values".into(), e))?;
                let shown = format!("get {path}");
                let (status, body) = self.get(&path).await.map_err(|e| fail(&shown, "an answer".into(), e))?;
                let mut want_status = 200;
                for e in &s.expects {
                    match e {
                        TestExpect::Status(n) => want_status = *n,
                        TestExpect::Ok => want_status = 200,
                        _ => {}
                    }
                }
                if status != want_status {
                    return Err(fail(
                        &shown,
                        format!("status {want_status}"),
                        format!("status {status}{}", excerpt(&body)),
                    ));
                }
                for e in &s.expects {
                    match e {
                        TestExpect::Contains(t) if !holds(&body, t) => {
                            return Err(fail(
                                &shown,
                                format!("a page containing '{t}'"),
                                format!("status {status}, text absent{}", excerpt(&body)),
                            ));
                        }
                        TestExpect::Lacks(t) if holds(&body, t) => {
                            return Err(fail(
                                &shown,
                                format!("a page without '{t}'"),
                                format!("status {status}, the text is there"),
                            ));
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }
    }

    /// Juge les attentes d'un `do` ou d'un `see`. Sans attente de statut ni
    /// de code, l'étape doit réussir.
    fn judge(&self, s: &lingot_check::ir::TestStep, shown: &str, a: &Answer, rows: bool) -> Result<(), Failure> {
        let fail = |expected: String, got: String| Failure {
            line: s.line,
            col: s.col,
            step: shown.to_string(),
            expected,
            got,
        };
        let refusal = || match (&a.code, &a.why) {
            (Some(c), Some(w)) if !w.is_empty() => format!("{} '{c}': {w}", a.status),
            (Some(c), _) => format!("{} '{c}'", a.status),
            _ => format!("{}", a.status),
        };
        let mut outcome_given = false;
        for e in &s.expects {
            match e {
                TestExpect::Ok => {
                    outcome_given = true;
                    if a.status != 200 {
                        return Err(fail("ok".into(), refusal()));
                    }
                }
                TestExpect::Status(n) => {
                    outcome_given = true;
                    if a.status != *n {
                        return Err(fail(
                            format!("status {n}"),
                            if a.status == 200 { "200 ok".into() } else { refusal() },
                        ));
                    }
                }
                TestExpect::Code(c) => {
                    outcome_given = true;
                    if a.code.as_deref() != Some(c.as_str()) {
                        return Err(fail(
                            format!("code '{c}'"),
                            if a.status == 200 { "200 ok".into() } else { refusal() },
                        ));
                    }
                }
                _ => {}
            }
        }
        if !outcome_given && a.status != 200 {
            return Err(fail("ok".into(), refusal()));
        }
        for e in &s.expects {
            match e {
                TestExpect::Rows(n) => {
                    let got = match &a.value {
                        Json::Arr(r) => r.len() as u64,
                        _ => 0,
                    };
                    if got != *n {
                        return Err(fail(format!("{n} row(s)"), format!("{got} row(s)")));
                    }
                }
                TestExpect::Fields(items) => {
                    let target = if rows {
                        match &a.value {
                            Json::Arr(r) if !r.is_empty() => &r[0],
                            _ => return Err(fail("a first row".into(), "no row".into())),
                        }
                    } else {
                        &a.value
                    };
                    for (path, v) in items {
                        let want = self.resolve(v).map_err(|e| fail("bound values".into(), e))?;
                        let got = walk(target, path);
                        if !same(&want, got.unwrap_or(&Json::Null)) {
                            return Err(fail(
                                format!("{} = {}", path.join("."), show(&want)),
                                format!("{} = {}", path.join("."), got.map_or("absent".to_string(), show)),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn resolve(&self, v: &TestValue) -> Result<Json, String> {
        Ok(match v {
            TestValue::Null => Json::Null,
            TestValue::Bool(b) => Json::Bool(*b),
            TestValue::Int(n) => Json::Num(n.to_string()),
            TestValue::Dec(n, s) => Json::Num(decimal_text(*n, *s)),
            TestValue::Str(s) => Json::Str(s.clone()),
            TestValue::Ref(name, path) => {
                let Some((_, root)) = self.binds.iter().rev().find(|(n, _)| n == name) else {
                    return Err(format!("`{name}` is not bound (its step failed?)"));
                };
                match walk(root, path) {
                    Some(j) => j.clone(),
                    None => return Err(format!("`{name}.{}` is absent from {}", path.join("."), show(root))),
                }
            }
        })
    }

    /// Les arguments en paires de formulaire ; `null` laisse le paramètre
    /// absent.
    fn pairs(&self, args: &[(String, TestValue)]) -> Result<Vec<(String, String)>, String> {
        let mut out = Vec::new();
        for (name, v) in args {
            if let Some(text) = form_text(&self.resolve(v)?) {
                out.push((name.clone(), text));
            }
        }
        Ok(out)
    }

    /// `{x.f}` dans un chemin, encodé pour-cent.
    fn fill(&self, path: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut rest = path;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let end = after.find('}').unwrap_or(after.len());
            let mut parts = after[..end].split('.');
            let name = parts.next().unwrap_or_default().to_string();
            let fields: Vec<String> = parts.map(str::to_string).collect();
            let v = self.resolve(&TestValue::Ref(name, fields))?;
            for b in form_text(&v).unwrap_or_default().bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            rest = after.get(end + 1..).unwrap_or("");
        }
        out.push_str(rest);
        Ok(out)
    }

    async fn call(&self, action: &str, pairs: &[(String, String)]) -> Answer {
        let live = self.app.live();
        let Some(idx) = live
            .program
            .actions
            .iter()
            .position(|a| a.name == action && a.builtin.is_none())
        else {
            return Answer {
                status: 404,
                code: Some("unknown_action".into()),
                why: None,
                value: Json::Null,
            };
        };
        let operator = self.caller == TestCaller::Operator;
        let resp = self
            .app
            .try_pairs(&live, idx, pairs, self.user(), operator, IpAddr::from([127, 0, 0, 1]))
            .await;
        let status = resp.status().as_u16();
        let body = resp
            .into_body()
            .collect()
            .await
            .map(|b| b.to_bytes())
            .unwrap_or_default();
        let doc = lingot_syntax::json::parse(&body).unwrap_or(Json::Null);
        Answer {
            status,
            code: doc.get("code").and_then(Json::as_str).map(str::to_string),
            why: doc.get("why").and_then(Json::as_str).map(str::to_string),
            value: doc.get("returns").cloned().unwrap_or(Json::Null),
        }
    }

    fn see(&self, view: &str, pairs: &[(String, String)]) -> Answer {
        let live = self.app.live();
        let program = &live.program;
        let refuse = |status: u16, code: &str, why: String| Answer {
            status,
            code: Some(code.to_string()),
            why: Some(why),
            value: Json::Null,
        };
        let Some(v) = program.views.iter().find(|v| v.name == view) else {
            return refuse(404, "unknown_view", String::new());
        };
        let mut args = Vec::with_capacity(v.params.len());
        for def in &v.params {
            match param_from_text(def, last(pairs, &def.name), &live.enums, false) {
                Ok(x) => args.push(x),
                Err(b) => return refuse(400, "invalid_param", format!("`{}`: expected {}", b.param, b.expected)),
            }
        }
        let r = match self.app.read(program) {
            Ok(r) => r,
            Err(e) => return refuse(500, "internal", e.to_string()),
        };
        let now = self.app.clock.at(now_micros());
        let found = if self.caller == TestCaller::Operator {
            lingot_exec::eval::run_view_operator(&program.schema, &r, v, &args, None, now)
        } else {
            run_view(&program.schema, &r, v, &args, self.user(), None, now)
        };
        match found {
            Ok(res) => {
                let mut out = String::new();
                lingot_exec::bind::json_rows(&res.rows, &v.out, &live.enums, &mut out);
                Answer {
                    status: 200,
                    code: None,
                    why: None,
                    value: lingot_syntax::json::parse(out.as_bytes()).unwrap_or(Json::Arr(Vec::new())),
                }
            }
            // Une vue `returns one` sans ligne : 404, comme sa route.
            Err(ExecError::Failed(code)) if v.checks.iter().any(|k| k.code == code) => refuse(
                v.status_of(&code),
                &code,
                format!("a `check` of view `{}` refused", v.name),
            ),
            Err(e) => refuse(exec_status(&e).as_u16(), exec_code(&e), exec_message(&e)),
        }
    }

    async fn get(&mut self, path: &str) -> Result<(u16, String), String> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if self.server.is_none() {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|e| format!("cannot listen on the loopback: {e}"))?;
            let port = listener.local_addr().map_err(|e| e.to_string())?.port();
            let h = tokio::spawn(crate::serve_on(self.app.clone(), listener));
            self.server = Some((port, h));
        }
        let port = self.server.as_ref().map_or(0, |s| s.0);
        let mut cookie = String::new();
        if let Some(user) = self.user() {
            let token = match self.sessions.iter().find(|(u, _)| *u == user) {
                Some((_, t)) => t.clone(),
                None => {
                    let now = now_micros();
                    let t = self
                        .app
                        .store
                        .write(true, |w| lingot_exec::auth::create_session(w, user, now))
                        .map_err(|e| exec_message(&e))?;
                    self.sessions.push((user, t.clone()));
                    t
                }
            };
            cookie = format!("Cookie: {SESSION_COOKIE}={token}\r\n");
        }
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| e.to_string())?;
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\n{cookie}Connection: close\r\n\r\n");
        s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        tokio::time::timeout(Duration::from_secs(30), s.read_to_end(&mut raw))
            .await
            .map_err(|_| "no answer within 30 s".to_string())?
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let status = head.get(9..12).and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut body = body.to_string();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            body = unchunk(&body);
        }
        if (300..400).contains(&status)
            && let Some(loc) = head.lines().find_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.eq_ignore_ascii_case("location"))
                    .map(|(_, v)| v.trim().to_string())
            })
        {
            body = format!("Location: {loc}");
        }
        Ok((status, body))
    }
}

/// Le texte d'une valeur JSON comme champ de formulaire ; `None` pour `null`.
fn form_text(v: &Json) -> Option<String> {
    match v {
        Json::Null => None,
        Json::Bool(b) => Some(if *b { "true" } else { "false" }.into()),
        Json::Num(n) => Some(n.clone()),
        Json::Str(s) => Some(s.clone()),
        other => Some(show(other)),
    }
}

fn walk<'a>(root: &'a Json, path: &[String]) -> Option<&'a Json> {
    let mut cur = root;
    for p in path {
        cur = cur.get(p)?;
    }
    Some(cur)
}

/// Égalité de deux valeurs JSON ; deux nombres sont égaux s'ils valent la
/// même chose (`12.5` et `12.50`).
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Num(x), Json::Num(y)) => norm(x) == norm(y),
        (Json::Arr(x), Json::Arr(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Json::Obj(x), Json::Obj(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && same(v, v2)))
        }
        _ => a == b,
    }
}

fn norm(n: &str) -> String {
    let (neg, digits) = match n.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, n),
    };
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let int = int.trim_start_matches('0');
    let frac = frac.trim_end_matches('0');
    let body = match (int.is_empty(), frac.is_empty()) {
        (true, true) => return "0".into(),
        (_, true) => int.to_string(),
        (true, false) => format!("0.{frac}"),
        (false, false) => format!("{int}.{frac}"),
    };
    if neg { format!("-{body}") } else { body }
}

fn decimal_text(n: i64, scale: u8) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let s = scale as usize;
    let padded = if digits.len() <= s {
        format!("{}{digits}", "0".repeat(s + 1 - digits.len()))
    } else {
        digits
    };
    let (int, frac) = padded.split_at(padded.len() - s);
    format!("{}{int}.{frac}", if neg { "-" } else { "" })
}

/// Forme compacte d'une valeur, pour un message.
fn show(v: &Json) -> String {
    match v {
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Num(n) => n.clone(),
        Json::Str(s) => json_str(s),
        Json::Arr(items) => format!("[{}]", items.iter().map(show).collect::<Vec<_>>().join(",")),
        Json::Obj(items) => format!(
            "{{{}}}",
            items
                .iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), show(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// Le texte est dans la page, tel quel ou échappé comme le fait un gabarit.
fn holds(body: &str, t: &str) -> bool {
    if body.contains(t) {
        return true;
    }
    let escaped = t
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    body.contains(&escaped)
}

/// Le début de la réponse, pour un message : le texte visible d'une page
/// (`<head>`, styles, scripts et balises ôtés, blancs réduits).
fn excerpt(body: &str) -> String {
    let t = if body.trim_start().starts_with('<') {
        let mut kept = body.to_string();
        for tag in ["head", "style", "script"] {
            kept = drop_element(&kept, tag);
        }
        let mut text = String::new();
        let mut inside = false;
        for c in kept.chars() {
            match c {
                '<' => inside = true,
                '>' if inside => {
                    inside = false;
                    text.push(' ');
                }
                _ if !inside => text.push(c),
                _ => {}
            }
        }
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        body.trim().to_string()
    };
    let t = t.as_str();
    if t.is_empty() {
        return String::new();
    }
    let cut: String = t.chars().take(300).collect();
    format!(": {cut}{}", if cut.len() < t.len() { "..." } else { "" })
}

/// Le texte sans les éléments `<tag ...>...</tag>`.
fn drop_element(html: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find(&open) {
        // `<head` ne désigne pas `<header>`.
        if !rest[i + open.len()..].starts_with(['>', ' ', '\t', '\n', '\r', '/']) {
            out.push_str(&rest[..i + open.len()]);
            rest = &rest[i + open.len()..];
            continue;
        }
        out.push_str(&rest[..i]);
        rest = match rest[i..].find(&close) {
            Some(j) => &rest[i + j + close.len()..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

fn unchunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size, after)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if n == 0 || after.len() < n {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].strip_prefix("\r\n").unwrap_or(&after[n..]);
    }
    out
}
