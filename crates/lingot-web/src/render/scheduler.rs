//! Rendu d'un agenda (`ui="scheduler"`, tranche 6, 12 décembre 2026).
//!
//! Le serveur écrit tout : l'en-tête et ses liens (période d'avant et
//! d'après, aujourd'hui, vues), une colonne par jour, et pour chaque
//! événement sa place dans la grille des heures (`data-s`, le quart d'heure
//! de début dans la plage montrée ; `data-n`, la durée en quarts d'heure).
//! La feuille range côte à côte ceux qui se chevauchent, et replie le tout
//! en liste quand la place manque. Aucun script.
//!
//! Les heures sont celles du fuseau de l'application ; un événement qui
//! passe minuit est coupé par jour, et celui qui couvre un jour entier (ou
//! dont le début est une `date`) va dans la ligne des journées entières.

use super::{Forms, Render};
use lingot_check::ir::{QueryValue, SchedulerOp};
use lingot_store::Value;
use lingot_store::value::{DATE_MAX, DATE_MIN, civil_from_days, days_from_civil, format_date};
use std::fmt::Write;

const DAY: i64 = 86_400;
const QUARTER: i64 = 900;
const VIEWS: [&str; 3] = ["day", "week", "month"];

/// Couloirs dessinés côte à côte dans un jour, au plus (rapport n° 64, M2).
const LANES: usize = 4;

/// Un événement lu : sa ligne, son début et sa fin en secondes locales
/// (celles de la donnée : rien n'est allongé, rapport n° 64, M1), et la
/// classe de sa couleur (0 : celle du thème).
struct Event<'a> {
    row: &'a [Value],
    from: i64,
    to: i64,
    whole: bool,
    /// L'instant du début (microsecondes) : deux événements à la même heure
    /// murale, de part et d'autre d'un recul d'heure, gardent leur ordre.
    at: i64,
    /// L'heure murale de sa fin, quand elle précède celle du début (recul
    /// d'heure : 02:40 UTC+2 à 02:20 UTC+1). `to` reste le début, pour le
    /// dessin ; l'heure écrite est celle-ci (rapport n° 65, n1).
    back: Option<i64>,
    /// Un instant : pas de fin, une fin égale au début, ou avant lui.
    instant: bool,
    /// Décalage du fuseau à écrire après l'heure de début et de fin, quand
    /// cette heure locale existe deux fois (recul d'heure).
    marks: (Option<i32>, Option<i32>),
    color: u8,
}

/// Le morceau d'un événement dans un jour : secondes depuis minuit, puis
/// sa place dessinée (quart d'heure de début, nombre de quarts d'heure) et
/// son couloir (`None` : au-delà de ceux qu'on dessine).
struct Piece {
    event: usize,
    from: i64,
    to: i64,
    row: i64,
    span: i64,
    lane: Option<usize>,
}

/// `UTC+2`, `UTC−3:30` : le décalage d'une heure locale ambiguë.
fn offset(secs: i32, out: &mut String) {
    let (sign, abs) = if secs < 0 { ('−', -secs) } else { ('+', secs) };
    let _ = write!(out, " UTC{sign}{}", abs / 3_600);
    if abs % 3_600 != 0 {
        let _ = write!(out, ":{:02}", abs % 3_600 / 60);
    }
}

impl<'a> Render<'a> {
    pub(super) fn scheduler(
        &self,
        s: &'a SchedulerOp,
        vars: &mut Vec<&'a [Value]>,
        forms: &mut Forms,
        out: &mut String,
    ) {
        let tz = lingot_store::tz::current();
        let tz = tz.as_deref();
        let today = i64::from(lingot_store::tz::day_of(tz, lingot_store::value::now_micros()));
        let locale = s.locale.or_else(|| {
            let i18n = self.program.i18n.as_ref()?;
            Some(i18n.langs[self.lang.min(i18n.langs.len() - 1)].locale)
        });
        let loc = &lingot_check::i18n::LOCALES[locale.unwrap_or(0)];
        let mut texts = String::new();
        self.ops(&s.labels, vars, forms, &mut texts);
        // Les textes viennent d'un attribut du gabarit : `&` y est déjà
        // écrit en entité, mais `<` et un guillemet peuvent y être en clair.
        let texts = texts.replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let texts: Vec<&str> = texts.split('|').map(str::trim).collect();
        let label = |i: usize| texts.get(i).copied().unwrap_or("");

        // La vue et le jour montrés : les paramètres de la page, sinon la
        // vue écrite dans `ui` et aujourd'hui. Tout jour que le type `date`
        // sait écrire se montre (rapport n° 64, m1) : aux bornes, le lien
        // qui en sortirait n'est pas écrit.
        let view = match s.view.as_ref().map(|v| &self.params[v.0]) {
            Some(Value::Text(t)) => VIEWS
                .iter()
                .position(|v| *v == &**t)
                .unwrap_or(usize::from(s.default_view)),
            _ => usize::from(s.default_view),
        };
        let (min_day, max_day) = (i64::from(DATE_MIN), i64::from(DATE_MAX));
        let day = match s.date.as_ref().map(|d| &self.params[d.0]) {
            Some(Value::Date(d)) => i64::from(*d),
            _ => today,
        }
        .clamp(min_day, max_day);
        // Lundi : 0. Le 1er janvier 1970 était un jeudi.
        let weekday = |d: i64| (d + 3).rem_euclid(7);
        let week_start = |d: i64| d - (weekday(d) + i64::from(s.sunday)).rem_euclid(7);
        let (y, m, _) = civil_from_days(day);
        let (from, to, prev, next) = match view {
            0 => (day, day + 1, day - 1, day + 1),
            1 => (week_start(day), week_start(day) + 7, day - 7, day + 7),
            _ => {
                let first = days_from_civil(y, m, 1);
                let after = if m == 12 {
                    days_from_civil(y + 1, 1, 1)
                } else {
                    days_from_civil(y, m + 1, 1)
                };
                let before = if m == 1 {
                    days_from_civil(y - 1, 12, 1)
                } else {
                    days_from_civil(y, m - 1, 1)
                };
                (week_start(first), week_start(after - 1) + 7, before, after)
            }
        };
        let in_range = |d: i64| (min_day..=max_day).contains(&d);
        let iso = |d: i64| {
            let mut t = String::new();
            format_date(d as i32, &mut t);
            t
        };

        // Les événements de la période. Une heure locale qui existe deux
        // fois (recul d'heure) porte son décalage (rapport n° 64, m3).
        let twice = |micros: i64| {
            let t = tz?;
            let secs = micros.div_euclid(1_000_000);
            let o = t.offset_at(secs);
            (t.offset_at(secs + 3_600) < o || t.offset_at(secs - 3_600) > o).then_some(o)
        };
        let rows = self.rows(&s.src, vars);
        let mut events: Vec<Event<'a>> = Vec::new();
        for row in rows {
            vars[s.var] = row;
            let start = self.value(&s.start.0, vars);
            let end = s.end.as_ref().map(|e| self.value(&e.0, vars));
            let (from_s, whole) = match &*start {
                Value::Ts(t) => (lingot_store::tz::local_secs(tz, *t), false),
                Value::Date(d) => (i64::from(*d) * DAY, true),
                _ => continue,
            };
            let mut marks = (None, None);
            let mut back = None;
            let (to_s, instant) = match (end.as_deref(), &*start) {
                // Un jour entier : jusqu'à la fin de son dernier jour.
                (Some(Value::Date(d)), _) if whole => (((i64::from(*d) + 1) * DAY).max(from_s + DAY), false),
                (Some(Value::Ts(t)), _) if whole => (lingot_store::tz::local_secs(tz, *t).max(from_s + DAY), false),
                (_, _) if whole => (from_s + DAY, false),
                (Some(Value::Ts(e)), Value::Ts(b)) => {
                    // Une fin qui n'est pas après le début : un instant, à
                    // son début. La donnée n'est jamais allongée.
                    if e <= b {
                        (from_s, true)
                    } else {
                        marks = (twice(*b), twice(*e));
                        let wall = lingot_store::tz::local_secs(tz, *e);
                        back = (wall < from_s).then_some(wall);
                        (wall.max(from_s), false)
                    }
                }
                // Une date de fin est comprise : jusqu'à la fin de ce jour.
                (Some(Value::Date(d)), _) => {
                    let e = (i64::from(*d) + 1) * DAY;
                    (e.max(from_s), e <= from_s)
                }
                // Sans fin : une heure, sans sortir de son jour (rapport
                // n° 65, n5 : rien n'est fabriqué le lendemain).
                _ => ((from_s + 3_600).min((from_s.div_euclid(DAY) + 1) * DAY), false),
            };
            if instant && let Value::Ts(b) = &*start {
                marks.0 = twice(*b);
            }
            // Un instant est dans le jour de son heure.
            if to_s.max(from_s + 1) <= from * DAY || from_s >= to * DAY {
                continue;
            }
            let color = match s.category.as_ref().map(|c| self.value(c, vars)).as_deref() {
                Some(Value::Enum(i)) => *i % 6 + 1,
                Some(Value::Text(t)) if !t.is_empty() => {
                    (t.bytes()
                        .fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
                        % 6) as u8
                        + 1
                }
                _ => 0,
            };
            events.push(Event {
                row,
                from: from_s,
                to: to_s,
                whole,
                at: match &*start {
                    Value::Ts(t) => *t,
                    _ => from_s.saturating_mul(1_000_000),
                },
                back,
                instant,
                marks,
                color,
            });
        }
        events.sort_by_key(|e| (e.from, e.at, std::cmp::Reverse(e.to)));

        // Par jour : les journées entières, et les morceaux à heures.
        let days: Vec<i64> = (from..to).collect();
        let mut whole: Vec<Vec<usize>> = vec![Vec::new(); days.len()];
        let mut timed: Vec<Vec<Piece>> = days.iter().map(|_| Vec::new()).collect();
        for (k, d) in days.iter().enumerate() {
            let (a, b) = (d * DAY, (d + 1) * DAY);
            for (i, e) in events.iter().enumerate() {
                if e.to.max(e.from + 1) <= a || e.from >= b {
                    continue;
                }
                if e.whole || (e.from <= a && e.to >= b) {
                    whole[k].push(i);
                } else {
                    timed[k].push(Piece {
                        event: i,
                        from: e.from.max(a) - a,
                        to: e.to.min(b) - a,
                        row: 0,
                        span: 0,
                        lane: None,
                    });
                }
            }
        }
        // La plage d'heures montrée : de 8 h à 18 h, élargie aux événements
        // (un bloc dessiné fait au moins une demi-heure).
        let pieces = || timed.iter().flatten();
        let first_hour = pieces().map(|p| p.from / 3_600).min().unwrap_or(8).min(8);
        let last_hour = pieces()
            .map(|p| (p.to.max(p.from + 2 * QUARTER) + 3_599) / 3_600)
            .max()
            .unwrap_or(18)
            .clamp(18, 24);
        // La place dessinée de chacun, au quart d'heure : le minimum d'une
        // demi-heure ne vaut que pour le dessin (rapport n° 64, M1). Puis
        // les couloirs : chacun va dans le premier qui est libre à sa place
        // dessinée, comme la grille de la feuille les range.
        let total = (last_hour - first_hour) * 4;
        let mut most = 0;
        for day_pieces in &mut timed {
            let mut lanes: Vec<i64> = Vec::new();
            for p in day_pieces.iter_mut() {
                p.row = ((p.from - first_hour * 3_600) / QUARTER).clamp(0, total - 2);
                let end = (p.to - first_hour * 3_600 + QUARTER - 1) / QUARTER;
                p.span = (end - p.row).clamp(2, total - p.row);
                let lane = match lanes.iter().position(|end| *end <= p.row) {
                    Some(l) => l,
                    None => {
                        lanes.push(0);
                        lanes.len() - 1
                    }
                };
                lanes[lane] = p.row + p.span;
                p.lane = Some(lane);
            }
            most = most.max(lanes.len());
        }
        // Plus de couloirs qu'on n'en dessine (rapport n° 64, M2). Le jour
        // se montre en liste ; la semaine garde trois couloirs, et un lien
        // « +N » vers le jour à la place des autres. Sans paramètres de
        // page, ce lien n'a pas d'adresse : la semaine se montre en liste.
        let to_day = match (&s.date, &s.view) {
            (Some((_, date)), Some((_, v))) if view > 0 => Some((date, v)),
            _ => None,
        };
        let list = view < 2 && most > LANES && (view == 0 || to_day.is_none());
        let grid = view < 2 && !list;
        // Par jour : le nombre de colonnes, et les « +N » (place, nombre).
        let mut cols: Vec<usize> = vec![1; days.len()];
        let mut more: Vec<Vec<(i64, i64, usize)>> = vec![Vec::new(); days.len()];
        if grid {
            for (k, day_pieces) in timed.iter_mut().enumerate() {
                let n = day_pieces.iter().filter_map(|p| p.lane).max().map_or(0, |l| l + 1);
                cols[k] = n;
                if n <= LANES {
                    continue;
                }
                cols[k] = LANES;
                // Quatre couloirs ; ceux qui n'y tiennent pas sont masqués,
                // et « +N » prend le quatrième là où ils sont, avec ce
                // qu'il y recouvre. Ailleurs dans le jour, le quatrième
                // couloir garde son événement (rapport n° 65, n4).
                let mut lanes = [0i64; LANES];
                for p in day_pieces.iter_mut() {
                    p.lane = lanes.iter().position(|end| *end <= p.row);
                    if let Some(l) = p.lane {
                        lanes[l] = p.row + p.span;
                    }
                }
                loop {
                    more[k].clear();
                    for p in day_pieces.iter().filter(|p| p.lane.is_none()) {
                        match more[k].last_mut() {
                            // Ceux qui se touchent partagent un « +N ».
                            Some((at, span, n)) if *at + *span >= p.row => {
                                *span = (*span).max(p.row + p.span - *at);
                                *n += 1;
                            }
                            _ => more[k].push((p.row, p.span, 1)),
                        }
                    }
                    let under = day_pieces.iter_mut().find(|p| {
                        p.lane == Some(LANES - 1)
                            && more[k]
                                .iter()
                                .any(|(at, span, _)| p.row < at + span && *at < p.row + p.span)
                    });
                    match under {
                        Some(p) => p.lane = None,
                        None => break,
                    }
                }
            }
        }

        // La balise, avec la classe de la vue.
        self.ops(&s.open, vars, forms, out);
        let _ = write!(out, " ui-scheduler-{}", VIEWS[view]);
        if list {
            out.push_str(" ui-scheduler-list");
        }
        self.ops(&s.rest, vars, forms, out);

        // L'en-tête.
        let link = |drop: &[&str], set: &[(&str, String)], out: &mut String| {
            let drop: Vec<String> = drop.iter().map(|d| d.to_string()).collect();
            let set: Vec<(String, QueryValue)> = set
                .iter()
                .map(|(k, v)| (k.to_string(), QueryValue::Text(v.clone())))
                .collect();
            out.push_str(" href=\"");
            self.query(&drop, &set, out);
            out.push('"');
        };
        out.push_str("<div class=\"ui-scheduler-header\">");
        if let Some((_, name)) = &s.date {
            // Hors des dates que le type sait écrire : pas d'adresse.
            let step = |to: i64, rel: &str, text: &str, out: &mut String| {
                let _ = write!(out, "<a rel=\"{rel}\"");
                if in_range(to) {
                    link(&[], &[(name, iso(to))], out);
                } else {
                    out.push_str(" aria-disabled=\"true\"");
                }
                let _ = write!(out, " aria-label=\"{text}\"></a>");
            };
            out.push_str("<div class=\"ui-scheduler-nav\">");
            step(prev, "prev", label(0), out);
            out.push_str("<a");
            link(&[name], &[], out);
            let _ = write!(out, ">{}</a>", label(2));
            step(next, "next", label(1), out);
            out.push_str("</div>");
        }
        out.push_str("<h2 class=\"ui-scheduler-title\">");
        match view {
            0 => {
                let _ = write!(out, "{} ", loc.weekday(weekday(day) as usize));
                loc.date(day as i32, out);
            }
            1 => {
                loc.date(from.max(min_day) as i32, out);
                out.push_str(" – ");
                loc.date((to - 1).min(max_day) as i32, out);
            }
            _ => loc.month_year(day as i32, out),
        }
        out.push_str("</h2>");
        if let Some((_, name)) = &s.view {
            out.push_str("<div class=\"ui-scheduler-views\">");
            for (i, v) in VIEWS.iter().enumerate() {
                out.push_str("<a");
                link(&[], &[(name, v.to_string())], out);
                if i == view {
                    out.push_str(" aria-current=\"true\"");
                }
                let _ = write!(out, ">{}</a>", label(3 + i));
            }
            out.push_str("</div>");
        }
        out.push_str("</div><div class=\"ui-scheduler-grid\">");
        if view < 2 {
            out.push_str("<ol class=\"ui-scheduler-hours\" aria-hidden=\"true\">");
            for h in first_hour..last_hour {
                out.push_str("<li>");
                loc.time(h * 3_600, out);
                out.push_str("</li>");
            }
            out.push_str("</ol>");
        }
        let body = |i: usize, vars: &mut Vec<&'a [Value]>, forms: &mut Forms, out: &mut String| {
            vars[s.var] = events[i].row;
            self.ops(&s.body, vars, forms, out);
        };
        let color = |i: usize, out: &mut String| {
            if events[i].color > 0 {
                let _ = write!(out, " ui-scheduler-c{}", events[i].color);
            }
        };
        for (k, d) in days.iter().enumerate() {
            out.push_str("<div class=\"ui-scheduler-col");
            if *d == today {
                out.push_str(" ui-scheduler-today");
            }
            if !in_range(*d) || (view == 2 && civil_from_days(*d).1 != m) {
                out.push_str(" ui-scheduler-out");
            }
            out.push_str("\">");
            // Un jour que le type `date` ne sait pas écrire : sa case, vide.
            if !in_range(*d) {
                out.push_str("</div>");
                continue;
            }
            // Aujourd'hui est dit par le lien du jour, sinon par son titre :
            // un `<div>` sans rôle ne l'annonce pas (rapport n° 64, m6).
            let current = if *d == today { " aria-current=\"date\"" } else { "" };
            let day_link = to_day.map(|(date, v)| [(date.as_str(), iso(*d)), (v.as_str(), "day".to_string())]);
            out.push_str("<h3 class=\"ui-scheduler-date\"");
            if let Some(set) = &day_link {
                out.push_str("><a");
                link(&[], set, out);
                out.push_str(current);
                out.push('>');
            } else {
                out.push_str(current);
                out.push('>');
            }
            let _ = write!(
                out,
                "<time datetime=\"{}\"><abbr>{}</abbr> <b>{}</b></time>",
                iso(*d),
                loc.weekday(weekday(*d) as usize),
                civil_from_days(*d).2
            );
            if day_link.is_some() {
                out.push_str("</a>");
            }
            out.push_str("</h3>");
            // Journées entières. Leurs jours sont écrits, lus et non
            // montrés : rien d'autre ne dit qu'il n'y a pas d'heure.
            if !whole[k].is_empty() {
                out.push_str("<ul class=\"ui-scheduler-allday\">");
                for &i in &whole[k] {
                    let e = &events[i];
                    out.push_str("<li class=\"ui-scheduler-event");
                    color(i, out);
                    let (first, last) = (e.from.div_euclid(DAY), (e.to - 1).div_euclid(DAY));
                    out.push_str("\"><span>");
                    loc.date(first as i32, out);
                    if last > first {
                        out.push_str(" – ");
                        loc.date(last as i32, out);
                    }
                    out.push_str("</span> ");
                    body(i, vars, forms, out);
                    out.push_str("</li>");
                }
                out.push_str("</ul>");
            }
            let day_pieces = &timed[k];
            if day_pieces.is_empty() {
                // La grille garde ses traits d'heure ; une liste vide n'a
                // rien à dire à un lecteur d'écran.
                if grid {
                    out.push_str("<ol class=\"ui-scheduler-events\" aria-hidden=\"true\"></ol>");
                }
                out.push_str("</div>");
                continue;
            }
            out.push_str("<ol class=\"ui-scheduler-events\"");
            if grid && cols[k] > 1 {
                let _ = write!(out, " data-cols=\"{}\"", cols[k]);
            }
            out.push('>');
            for (n, p) in day_pieces.iter().enumerate() {
                let e = &events[p.event];
                out.push_str("<li class=\"ui-scheduler-event");
                color(p.event, out);
                if grid {
                    let alone = !day_pieces
                        .iter()
                        .enumerate()
                        .any(|(o, q)| o != n && q.lane.is_some() && q.row < p.row + p.span && p.row < q.row + q.span);
                    if p.lane.is_none() {
                        out.push_str(" ui-scheduler-over");
                    } else if alone && cols[k] > 1 {
                        out.push_str(" ui-scheduler-wide");
                    }
                    if p.span < 4 {
                        out.push_str(" ui-scheduler-short");
                    }
                    let _ = write!(out, "\" data-s=\"{:02}\" data-n=\"{:02}", p.row, p.span);
                }
                let _ = write!(
                    out,
                    "\"><time datetime=\"{}T{:02}:{:02}",
                    iso(*d),
                    p.from / 3_600,
                    p.from % 3_600 / 60
                );
                // Les heures écrites sont celles de la ligne.
                let (a, b) = (d * DAY + p.from, d * DAY + p.to);
                let starts = (a == e.from).then_some(e.marks.0).flatten();
                let ends = (b == e.to).then_some(e.marks.1).flatten();
                // Une heure qui existe deux fois dit laquelle, pour une
                // machine aussi (rapport n° 65, n1).
                if let Some(o) = starts {
                    let _ = write!(
                        out,
                        "{}{:02}:{:02}",
                        if o < 0 { '-' } else { '+' },
                        o.abs() / 3_600,
                        o.abs() % 3_600 / 60
                    );
                }
                out.push_str("\">");
                loc.time(p.from, out);
                if let Some(o) = starts {
                    offset(o, out);
                }
                // La fin écrite : l'heure murale de la donnée, même quand
                // elle recule (n1). À la même minute que le début, elle
                // n'est pas répétée (n6).
                let end = match e.back {
                    Some(w) if b == e.to => w.rem_euclid(DAY),
                    _ => p.to,
                };
                if view < 2 && !e.instant && (end / 60 != p.from / 60 || ends != starts) {
                    out.push_str(" – ");
                    loc.time(end, out);
                    if let Some(o) = ends {
                        offset(o, out);
                    }
                }
                out.push_str("</time> ");
                body(p.event, vars, forms, out);
                out.push_str("</li>");
            }
            if let Some(set) = &day_link {
                for (at, span, n) in &more[k] {
                    let _ = write!(
                        out,
                        "<li class=\"ui-scheduler-event ui-scheduler-more\" data-s=\"{at:02}\" data-n=\"{span:02}\"><a"
                    );
                    link(&[], set, out);
                    // Son nom dit le nombre et le jour (rapport n° 65, n3) ;
                    // le neuvième texte, facultatif, dit « de plus ».
                    let _ = write!(out, " aria-label=\"+{n}");
                    if !label(8).is_empty() {
                        let _ = write!(out, " {}", label(8));
                    }
                    out.push_str(", ");
                    loc.date(*d as i32, out);
                    let _ = write!(out, "\">+{n}</a></li>");
                }
            }
            out.push_str("</ol></div>");
        }
        out.push_str("</div>");
        if events.is_empty() {
            let _ = write!(out, "<p class=\"ui-scheduler-empty\">{}</p>", label(6));
        }
        // La vue a rendu autant de lignes que sa borne : d'autres événements
        // peuvent manquer, et la page le dit (rapport n° 64, m2).
        let cut = matches!(&s.src, lingot_check::ir::Src::LoadRows { load } if matches!(&self.loads[*load], super::LoadData::Rows(_, Some(_), _)));
        if cut || s.limit.is_some_and(|l| rows.len() >= l) {
            let text = match label(7) {
                "" => "…",
                t => t,
            };
            let _ = write!(out, "<p class=\"ui-scheduler-empty\" role=\"status\">{text}</p>");
        }
    }
}
