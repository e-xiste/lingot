//! Exports CSV : `download "<chemin>" (...) from <vue>(...) as csv` (8
//! décembre 2026).
//!
//! La route sert les lignes d'une vue de liste en CSV (RFC 4180), sous la
//! règle de la vue. L'export lit la vue par paquets de `CHUNK_ROWS` lignes,
//! chacun dans sa propre transaction de lecture, en suivant le curseur de la
//! vue : la mémoire tenue ne dépend pas du nombre de lignes, et aucune
//! lecture n'est retenue pendant qu'un client lent reçoit. Le premier paquet
//! est lu avant la réponse : un refus (connexion, 403, `check`, paramètre)
//! a son statut ordinaire. Ensuite, toute erreur (règle qui refuse
//! désormais, budget, `[server] max_export_rows` dépassé, arrêt du serveur,
//! client muet) **interrompt** la réponse : le navigateur voit un
//! téléchargement échoué, jamais un fichier tronqué qui aurait l'air
//! complet.
//!
//! Forme du fichier : UTF-8 précédé de la marque d'ordre des octets (Excel
//! lit alors l'UTF-8), fins de ligne CRLF, une ligne d'en-têtes. Séparateur
//! `,` et point décimal ; dans une application traduite dont la langue de la
//! requête écrit les décimaux avec une virgule (`fr`, `de`, `es`, `it`, `pt`,
//! `nl`), séparateur `;` et virgule décimale : ce qu'Excel attend dans ces
//! langues quand on ouvre le fichier d'un double clic.
//!
//! Injection de formules : une cellule de texte dont le premier caractère
//! est une tabulation, un retour chariot ou un saut de ligne, ou dont le
//! premier caractère après les blancs est `=`, `+`, `-`, `@` (ou leur forme
//! pleine chasse) reçoit une apostrophe en tête et des guillemets : le
//! tableur l'affiche comme du texte au lieu de l'exécuter.

use crate::app::App;
use lingot_check::ir::{ColType, CsvHeader, Program};
use lingot_exec::{ExecError, ViewResult};
use lingot_store::value::{Value, format_date, format_decimal, write_text};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// Marque d'ordre des octets UTF-8 : sans elle, Excel lit le fichier dans
/// la page de code du poste et les accents deviennent illisibles.
pub const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Lignes lues par paquet. Un paquet tient quelques centaines de Kio de CSV.
pub const CHUNK_ROWS: u64 = 1000;

/// Paquets prêts d'avance pour un client : au-delà, la lecture attend que
/// le client reçoive.
pub const CHANNEL_CHUNKS: usize = 2;

/// Délai laissé au client pour prendre un paquet prêt ; passé ce délai,
/// l'export est interrompu.
pub const SEND_IDLE: Duration = Duration::from_secs(30);

/// Mise en forme d'un fichier : séparateur et virgule décimale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub sep: u8,
    pub decimal_comma: bool,
}

impl Format {
    /// RFC 4180 : virgule, point décimal.
    pub const RFC: Format = Format {
        sep: b',',
        decimal_comma: false,
    };

    /// La forme d'une langue dont le séparateur décimal est `decimal`.
    pub fn for_decimal(decimal: &str) -> Format {
        if decimal == "," {
            Format {
                sep: b';',
                decimal_comma: true,
            }
        } else {
            Format::RFC
        }
    }
}

/// Le texte serait lu comme une formule par un tableur (OWASP, « CSV
/// Injection », plus strict : saut de ligne, blancs en tête et formes
/// pleine chasse compris).
///
/// Rapport n° 80, M2 : un signe ASCII suivi seulement d'un nombre (chiffres,
/// espaces, point, virgule : `-2`, `+33 6 12 34 56 78`, `-1,5`) n'appelle
/// rien ; un tableur le lit comme un nombre ou un texte. Il reste tel quel,
/// pour qu'un programme relise la valeur rangée.
pub fn formula_risk(s: &str) -> bool {
    if s.starts_with(['\t', '\r', '\n']) {
        return true;
    }
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix(['+', '-'])
        && rest.starts_with(|c: char| c.is_ascii_digit())
        && rest.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '.' | ','))
    {
        return false;
    }
    t.starts_with(['=', '+', '-', '@', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}'])
}

/// Une cellule de texte : entre guillemets si elle porte le séparateur, un
/// guillemet ou une fin de ligne, ou si elle commence comme une formule (et
/// alors précédée d'une apostrophe) ; `""` pour un guillemet.
pub fn text_cell(s: &str, f: Format, out: &mut Vec<u8>) {
    let risky = formula_risk(s);
    let quoted = risky || s.bytes().any(|b| b == f.sep || matches!(b, b'"' | b'\r' | b'\n'));
    if !quoted {
        out.extend_from_slice(s.as_bytes());
        return;
    }
    out.push(b'"');
    if risky {
        out.push(b'\'');
    }
    for b in s.bytes() {
        if b == b'"' {
            out.push(b'"');
        }
        out.push(b);
    }
    out.push(b'"');
}

/// Une cellule d'après la valeur et son type. Nombres, dates et booléens
/// n'ont ni séparateur ni guillemet à échapper ; un `timestamp` s'écrit à
/// l'heure de `[server] timezone`, à la seconde (`2026-12-08 14:05:09`),
/// forme qu'un tableur reconnaît comme une date et une heure.
pub fn value_cell(
    v: &Value,
    ty: ColType,
    f: Format,
    enums: &[Vec<String>],
    tz: Option<&lingot_store::tz::Tz>,
    s: &mut String,
    out: &mut Vec<u8>,
) {
    s.clear();
    match v {
        Value::Null | Value::List(_) | Value::File(_) => return,
        Value::Text(t) => return text_cell(t, f, out),
        Value::Enum(_) => {
            write_text(v, ty, enums, s);
            return text_cell(s, f, out);
        }
        Value::Int(n) => match ty {
            ColType::Decimal(scale) => {
                format_decimal(*n, scale, s);
                if f.decimal_comma {
                    *s = s.replace('.', ",");
                }
            }
            _ => write_text(v, ty, enums, s),
        },
        Value::Ts(t) => {
            let secs = lingot_store::tz::local_secs(tz, *t);
            format_date(secs.div_euclid(86_400) as i32, s);
            let r = secs.rem_euclid(86_400);
            s.push_str(&format!(" {:02}:{:02}:{:02}", r / 3600, r % 3600 / 60, r % 60));
        }
        Value::Id(_) | Value::Bool(_) | Value::Date(_) => write_text(v, ty, enums, s),
    }
    out.extend_from_slice(s.as_bytes());
}

/// Une ligne de cellules, terminée par CRLF.
pub fn write_row(
    row: &[Value],
    types: &[ColType],
    f: Format,
    enums: &[Vec<String>],
    tz: Option<&lingot_store::tz::Tz>,
    s: &mut String,
    out: &mut Vec<u8>,
) {
    for (i, v) in row.iter().enumerate() {
        if i > 0 {
            out.push(f.sep);
        }
        value_cell(v, types.get(i).copied().unwrap_or(ColType::Text), f, enums, tz, s, out);
    }
    out.extend_from_slice(b"\r\n");
}

/// La marque d'ordre des octets (sauf `as csv plain`) et la ligne
/// d'en-têtes : le nom de chaque colonne, ou son message dans la langue de
/// la requête.
pub fn head(program: &Program, headers: &[CsvHeader], lang: usize, f: Format, bom: bool) -> Vec<u8> {
    let mut out = if bom { BOM.to_vec() } else { Vec::new() };
    for (i, h) in headers.iter().enumerate() {
        if i > 0 {
            out.push(f.sep);
        }
        match (h, &program.i18n) {
            (CsvHeader::Name(n), _) => text_cell(n, f, &mut out),
            (CsvHeader::Message(k), Some(i18n)) => {
                let text = crate::lang::message(i18n, lang, *k, &[], &[]);
                text_cell(&text, f, &mut out);
            }
            (CsvHeader::Message(_), None) => {}
        }
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// Les paquets d'un export, côté réponse ; un `Err` l'interrompt.
pub type Chunks = mpsc::Receiver<Result<hyper::body::Bytes, crate::live::Cut>>;
/// Les paquets d'un export, côté lecture.
pub type ChunkSender = mpsc::Sender<Result<hyper::body::Bytes, crate::live::Cut>>;

/// Le flux d'un export, porté par la réponse de `App::handle` jusqu'au
/// serveur (`live::full`), qui en fait le corps.
#[derive(Clone)]
pub struct Streamed(Arc<Mutex<Option<Chunks>>>);

impl Streamed {
    pub fn new(rx: Chunks) -> Streamed {
        Streamed(Arc::new(Mutex::new(Some(rx))))
    }

    pub fn take(&self) -> Option<Chunks> {
        self.0.lock().ok()?.take()
    }
}

/// La ligne de journal d'un export en flux (rapport n° 68, m7) : écrite une
/// seule fois, à la fin du flux, avec sa durée entière et, s'il a été coupé,
/// le code de la coupure. Avant, la réponse laissait une ligne « 200 » dès
/// ses en-têtes, puis la coupure une seconde ligne sans méthode ni statut.
/// `App::handle` y dépose la ligne de la requête ; la tâche de l'export dit
/// comment il a fini. Le second des deux écrit.
#[derive(Clone, Default)]
pub struct Later(Arc<Mutex<LaterState>>);

#[derive(Default)]
struct LaterState {
    entry: Option<(crate::monitor::journal::Entry, std::time::Instant)>,
    /// L'export est fini : le code de sa coupure, s'il a été coupé.
    end: Option<Option<String>>,
}

impl Later {
    /// La ligne de la requête, gardée jusqu'à la fin du flux.
    pub fn hold(&self, app: &App, entry: crate::monitor::journal::Entry) {
        let Ok(mut s) = self.0.lock() else { return };
        match s.end.take() {
            Some(code) => emit(app, entry, std::time::Instant::now(), code),
            None => s.entry = Some((entry, std::time::Instant::now())),
        }
    }

    /// Le flux est fini ; `code` : il a été coupé.
    fn finish(&self, app: &App, code: Option<String>) {
        let Ok(mut s) = self.0.lock() else { return };
        match s.entry.take() {
            Some((entry, held)) => emit(app, entry, held, code),
            None => s.end = Some(code),
        }
    }
}

fn emit(app: &App, mut e: crate::monitor::journal::Entry, held: std::time::Instant, code: Option<String>) {
    e.total_us = e.total_us.saturating_add(held.elapsed().as_micros() as u64);
    if let Some(code) = code {
        e.level = crate::monitor::journal::Level::Warn;
        e.code = code;
        e.msg = "CSV export interrupted: the response was cut off and the browser shows a failed download".into();
    }
    if app.monitor.journal.admit(e.level, e.at) {
        app.monitor.journal.send_admitted(e);
    }
}

/// Dit la fin de l'export quand la tâche s'arrête, par quelque sortie que ce
/// soit.
struct Finish {
    app: Arc<App>,
    later: Later,
    code: Option<String>,
}

impl Drop for Finish {
    fn drop(&mut self) {
        self.later.finish(&self.app, self.code.take());
    }
}

/// Lit les paquets suivants et les remet au client, un paquet d'avance au
/// plus (`CHANNEL_CHUNKS`). Toute erreur interrompt la réponse ; un client
/// parti arrête la lecture. La place `slot` est rendue à la fin.
pub fn spawn(app: Arc<App>, mut job: Job, max: u64, tx: ChunkSender, slot: Slot, later: Later) {
    // Le navigateur de la requête suit chaque paquet (rapport n° 82, M2) :
    // ni la tâche ni le fil bloquant n'héritent de la variable de tâche.
    let visitor = lingot_exec::current_visitor();
    tokio::spawn(async move {
        let _slot = slot;
        let mut end = Finish {
            app: app.clone(),
            later,
            code: None,
        };
        loop {
            if app.stopping() {
                let _ = tx.try_send(Err(crate::live::Cut));
                end.code = Some("export_stopped".into());
                return;
            }
            let worker = app.clone();
            let visitor = visitor.clone();
            let read = tokio::task::spawn_blocking(move || {
                let _visitor = lingot_exec::enter_visitor(visitor);
                let r = job.next(&worker, max);
                (job, r)
            })
            .await;
            let r;
            (job, r) = match read {
                Ok(x) => x,
                Err(_) => {
                    let _ = tx.try_send(Err(crate::live::Cut));
                    end.code = Some("export_failed".into());
                    return;
                }
            };
            let chunk = match r {
                Ok(Some(c)) => c,
                // Tout est lu : lâcher l'émetteur termine la réponse.
                Ok(None) => return,
                Err(stop) => {
                    let code = match &stop {
                        Stop::TooLarge => "export_too_large".to_string(),
                        Stop::View(ExecError::Failed(c)) => c.clone(),
                        Stop::View(ExecError::Bound(c, _)) => (*c).to_string(),
                        Stop::View(ExecError::Forbidden | ExecError::NotFound | ExecError::Unauthenticated) => {
                            "policy".into()
                        }
                        Stop::View(_) => "export_failed".into(),
                    };
                    let _ = tokio::time::timeout(SEND_IDLE, tx.send(Err(crate::live::Cut))).await;
                    end.code = Some(code);
                    return;
                }
            };
            match tokio::time::timeout(SEND_IDLE, tx.send(Ok(chunk.into()))).await {
                Ok(Ok(())) => {}
                // Client parti : rien à dire.
                Ok(Err(_)) => return,
                Err(_) => {
                    end.code = Some("export_idle".into());
                    return;
                }
            }
        }
    });
}

/// Qui tient une place d'export : un compte, sinon une adresse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    User(u64),
    Addr(IpAddr),
}

/// Places d'export : `[server] max_exports` en tout,
/// `max_exports_per_client` par appelant (compte, sinon adresse) ; au-delà,
/// 503 `busy`.
#[derive(Default)]
pub struct Exports {
    running: Mutex<(usize, HashMap<Who, u32>)>,
}

/// Une place prise, rendue quand elle est lâchée (fin de l'export, client
/// parti, erreur).
pub struct Slot {
    app: Arc<App>,
    who: Who,
}

impl Exports {
    pub fn take(app: &Arc<App>, who: Who) -> Option<Slot> {
        let (all, each) = {
            let live = app.live();
            let c = &live.program.config;
            (c.max_exports, c.max_exports_per_client)
        };
        let mut g = app.exports.running.lock().ok()?;
        let (total, by) = &mut *g;
        let n = by.get(&who).copied().unwrap_or(0);
        if *total >= all || n as usize >= each {
            return None;
        }
        *total += 1;
        by.insert(who, n + 1);
        Some(Slot { app: app.clone(), who })
    }

    /// Exports en cours.
    pub fn running(&self) -> usize {
        self.running.lock().map_or(0, |g| g.0)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut g) = self.app.exports.running.lock() {
            let (total, by) = &mut *g;
            *total = total.saturating_sub(1);
            match by.get_mut(&self.who) {
                Some(n) if *n > 1 => *n -= 1,
                _ => {
                    by.remove(&self.who);
                }
            }
        }
    }
}

/// Un export en cours : la vue, ses arguments, l'appelant et où il en est.
pub struct Job {
    pub live: Arc<crate::app::Live>,
    /// Rang de la route dans `Program::downloads`.
    pub route: usize,
    pub args: Vec<Value>,
    pub user: Option<u64>,
    /// Langue de la requête (rang dans `I18n::langs`), pour les en-têtes.
    pub lang: usize,
    pub format: Format,
    /// Curseur du paquet suivant ; `None` : rien à lire.
    pub cursor: Option<String>,
    /// Le paquet suivant est le premier.
    pub first: bool,
    /// Lignes envoyées.
    pub sent: u64,
    /// L'adresse du client : sans compte, elle porte le débit des appels
    /// d'extension que la vue fait par ligne.
    pub peer: std::net::IpAddr,
    /// Carburant qu'il reste à l'export pour ces appels : tous ses paquets
    /// partagent `[extensions] fuel`, la borne d'une action.
    pub ext_left: u64,
    /// `sort => :sort` (issue #38) : la clé du tri choisi, vérifiée avant le
    /// premier paquet.
    pub sort: Option<String>,
}

/// Erreur d'un paquet : celle de la vue, ou la borne des lignes dépassée.
#[derive(Debug)]
pub enum Stop {
    View(ExecError),
    TooLarge,
}

impl Job {
    /// Lit le paquet suivant, dans sa propre transaction, et le rend en
    /// CSV ; `None` quand tout est lu. La règle et les `check` de la vue
    /// sont jugés à chaque paquet.
    pub fn next(&mut self, app: &App, max: u64) -> Result<Option<Vec<u8>>, Stop> {
        if !self.first && self.cursor.is_none() {
            return Ok(None);
        }
        let program = &self.live.program;
        let dl = &program.downloads[self.route];
        let Some(csv) = dl.csv.as_ref() else {
            return Ok(None);
        };
        let declared = &program.views[dl.view];
        let view = declared.sorted(self.sort.as_deref()).unwrap_or(declared);
        let r = app.read(program).map_err(|e| Stop::View(ExecError::Store(e)))?;
        let now = app.clock.at(lingot_store::value::now_micros());
        // `max n` (issue #38) : la coupe déclarée ; le fichier finit à la
        // n-ième ligne, complet.
        let cap = csv.max.map(|m| m.min(max));
        // Une ligne de plus que la borne : savoir qu'il y en a trop.
        let size = match cap {
            Some(m) => CHUNK_ROWS.min(m.saturating_sub(self.sent)).max(1),
            None => CHUNK_ROWS.min(max.saturating_sub(self.sent) + 1),
        };
        let budget = (self.ext_left, program.config.ext.fuel);
        let (read, spent) = app.metered(program, self.user, false, Some(self.peer), Some(budget), || {
            lingot_exec::run_view_export(
                &program.schema,
                &r,
                view,
                &self.args,
                self.user,
                self.cursor.as_deref(),
                size,
                now,
            )
        });
        self.ext_left = self.ext_left.saturating_sub(spent);
        let ViewResult {
            mut rows, next_cursor, ..
        } = read.map_err(Stop::View)?;
        drop(r);
        let mut cut = false;
        if let Some(m) = cap {
            let room = m.saturating_sub(self.sent) as usize;
            if rows.len() >= room {
                rows.truncate(room);
                cut = true;
            }
        } else if self.sent + rows.len() as u64 > max {
            return Err(Stop::TooLarge);
        }
        let next = if view.paged() && !cut { next_cursor } else { None };
        let mut out = Vec::with_capacity(rows.len() * 64 + 16);
        if csv.json {
            // `{"rows":[` au premier paquet, `]}` au dernier.
            if self.first {
                out.extend_from_slice(b"{\"rows\":[");
            }
            let mut s = String::new();
            for (i, row) in rows.iter().enumerate() {
                if self.sent > 0 || i > 0 {
                    s.push(',');
                }
                lingot_exec::bind::json_object(row, &view.out, &self.live.enums, &mut s);
            }
            out.extend_from_slice(s.as_bytes());
            if next.is_none() {
                out.extend_from_slice(b"]}");
            }
        } else {
            let tz = lingot_store::tz::current();
            if self.first {
                out = head(program, &csv.headers, self.lang, self.format, !csv.plain);
            }
            let mut s = String::new();
            for row in &rows {
                write_row(
                    row,
                    &csv.types,
                    self.format,
                    &self.live.enums,
                    tz.as_deref(),
                    &mut s,
                    &mut out,
                );
            }
        }
        self.first = false;
        self.sent += rows.len() as u64;
        self.cursor = next;
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(s: &str, f: Format) -> String {
        let mut out = Vec::new();
        text_cell(s, f, &mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn formulas_are_neutralised() {
        for s in [
            "=1+1",
            "+SUM(A1)",
            "-2+3",
            "@cmd",
            "\tx",
            "\rx",
            "\nx",
            "  =HYPERLINK(\"http://x\")",
            "\u{a0}=1",
            "\u{FF1D}1+1",
            "\u{FF0B}1",
            "\u{FF0D}1",
            "\u{FF20}x",
            "=cmd|' /C calc'!A0",
            "+1+cmd",
            "-1)",
            "+33(0)6",
            "- 2",
            "-",
            "+\u{0663}",
        ] {
            assert!(formula_risk(s), "{s:?}");
            let c = cell(s, Format::RFC);
            assert!(c.starts_with("\"'"), "{s:?} -> {c:?}");
            assert!(c.ends_with('"'), "{c:?}");
        }
        for s in [
            "",
            "a=b",
            "x-1",
            "café",
            "1+1",
            "'quoted",
            " a",
            "-2",
            "+33 6 12 34 56 78",
            "-1,5",
            "+0.25",
            "  -40",
        ] {
            assert!(!formula_risk(s), "{s:?}");
        }
        assert_eq!(cell("=1+1", Format::RFC), "\"'=1+1\"");
        assert_eq!(cell("-2", Format::RFC), "-2");
        // Le guillemet est doublé après l'apostrophe.
        assert_eq!(cell("=\"a\"", Format::RFC), "\"'=\"\"a\"\"\"");
    }

    #[test]
    fn quotes_separators_and_line_ends_are_quoted() {
        assert_eq!(cell("plain text", Format::RFC), "plain text");
        assert_eq!(cell("a,b", Format::RFC), "\"a,b\"");
        assert_eq!(cell("a;b", Format::RFC), "a;b");
        let semi = Format::for_decimal(",");
        assert_eq!(cell("a;b", semi), "\"a;b\"");
        assert_eq!(cell("a,b", semi), "a,b");
        assert_eq!(cell("say \"hi\"", Format::RFC), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("l1\nl2", Format::RFC), "\"l1\nl2\"");
        assert_eq!(cell("l1\r\nl2", Format::RFC), "\"l1\r\nl2\"");
        assert_eq!(cell("élève ☕ 漢字", Format::RFC), "élève ☕ 漢字");
    }

    #[test]
    fn values_follow_their_type_and_the_language() {
        let enums = [vec!["in".to_string(), "=out".to_string()]];
        let one = |v: Value, ty: ColType, f: Format| {
            let mut out = Vec::new();
            value_cell(&v, ty, f, &enums, None, &mut String::new(), &mut out);
            String::from_utf8(out).unwrap()
        };
        let fr = Format::for_decimal(",");
        assert_eq!(one(Value::Int(-1250), ColType::Decimal(2), Format::RFC), "-12.50");
        assert_eq!(one(Value::Int(-1250), ColType::Decimal(2), fr), "-12,50");
        assert_eq!(one(Value::Int(-7), ColType::Int, fr), "-7");
        assert_eq!(one(Value::Id(42), ColType::Id, fr), "42");
        assert_eq!(one(Value::Bool(true), ColType::Bool, fr), "true");
        assert_eq!(one(Value::Null, ColType::Text, fr), "");
        assert_eq!(one(Value::Date(20_431), ColType::Date, fr), "2025-12-09");
        // 2026-12-08T13:05:09.5Z, sans fuseau : UTC, à la seconde.
        assert_eq!(
            one(Value::Ts(1_796_735_109_500_000), ColType::Timestamp, fr),
            "2026-12-08 13:05:09"
        );
        assert_eq!(one(Value::Enum(0), ColType::Enum(0), fr), "in");
        // Une valeur d'énumération passe par la même protection.
        assert_eq!(one(Value::Enum(1), ColType::Enum(0), fr), "\"'=out\"");
        // Règle changée le 23 décembre 2026 (rapport n° 80, M2) : un nombre
        // signé n'est plus précédé d'une apostrophe ; une formule l'est.
        assert_eq!(one(Value::text("-5"), ColType::Json, fr), "-5");
        assert_eq!(one(Value::text("-5+1"), ColType::Json, fr), "\"'-5+1\"");
        assert_eq!(
            one(Value::text("{\"a\":1}"), ColType::Json, Format::RFC),
            "\"{\"\"a\"\":1}\""
        );
    }

    #[test]
    fn rows_end_with_crlf() {
        let mut out = Vec::new();
        write_row(
            &[Value::Id(1), Value::text("a,b"), Value::Null],
            &[ColType::Id, ColType::Text, ColType::Int],
            Format::RFC,
            &[],
            None,
            &mut String::new(),
            &mut out,
        );
        assert_eq!(out, b"1,\"a,b\",\r\n");
    }
}
