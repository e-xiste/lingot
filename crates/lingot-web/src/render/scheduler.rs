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
use lingot_store::value::{civil_from_days, days_from_civil, format_date};
use std::fmt::Write;

const DAY: i64 = 86_400;
const QUARTER: i64 = 900;
const VIEWS: [&str; 3] = ["day", "week", "month"];

/// Un événement lu : sa ligne, son début et sa fin en secondes locales, et
/// la classe de sa couleur (0 : celle du thème).
struct Event<'a> {
    row: &'a [Value],
    from: i64,
    to: i64,
    whole: bool,
    color: u8,
}

/// Le morceau d'un événement dans un jour : secondes depuis minuit.
struct Piece {
    event: usize,
    from: i64,
    to: i64,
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
        // vue écrite dans `ui` et aujourd'hui. Les dates sont bornées, pour
        // que les liens restent des dates que la page sait lire.
        let view = match s.view.as_ref().map(|v| &self.params[v.0]) {
            Some(Value::Text(t)) => VIEWS
                .iter()
                .position(|v| *v == &**t)
                .unwrap_or(usize::from(s.default_view)),
            _ => usize::from(s.default_view),
        };
        let day = match s.date.as_ref().map(|d| &self.params[d.0]) {
            Some(Value::Date(d)) => i64::from(*d),
            _ => today,
        }
        .clamp(days_from_civil(1, 1, 1) + 62, days_from_civil(9999, 12, 1) - 62);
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
        let iso = |d: i64| {
            let mut t = String::new();
            format_date(d as i32, &mut t);
            t
        };

        // Les événements de la période.
        let mut events: Vec<Event<'a>> = Vec::new();
        for row in self.rows(&s.src, vars) {
            vars[s.var] = row;
            let (start, whole) = match &*self.value(&s.start.0, vars) {
                Value::Ts(t) => (lingot_store::tz::local_secs(tz, *t), false),
                Value::Date(d) => (i64::from(*d) * DAY, true),
                _ => continue,
            };
            let end = match s.end.as_ref().map(|e| self.value(&e.0, vars)).as_deref() {
                Some(Value::Ts(t)) => lingot_store::tz::local_secs(tz, *t),
                // Une date de fin est comprise : le jour entier.
                Some(Value::Date(d)) => (i64::from(*d) + 1) * DAY,
                // Sans fin : une heure, ou le jour.
                _ if whole => start + DAY,
                _ => start + 3_600,
            };
            let end = end.max(start + if whole { DAY } else { QUARTER });
            if end <= from * DAY || start >= to * DAY {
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
                from: start,
                to: end,
                whole,
                color,
            });
        }
        events.sort_by_key(|e| (e.from, std::cmp::Reverse(e.to)));

        // Par jour : les journées entières, et les morceaux à heures.
        let days: Vec<i64> = (from..to).collect();
        let mut whole: Vec<Vec<usize>> = vec![Vec::new(); days.len()];
        let mut timed: Vec<Vec<Piece>> = days.iter().map(|_| Vec::new()).collect();
        for (k, d) in days.iter().enumerate() {
            let (a, b) = (d * DAY, (d + 1) * DAY);
            for (i, e) in events.iter().enumerate() {
                if e.to <= a || e.from >= b {
                    continue;
                }
                if e.whole || (e.from <= a && e.to >= b) {
                    whole[k].push(i);
                } else {
                    timed[k].push(Piece {
                        event: i,
                        from: e.from.max(a) - a,
                        to: e.to.min(b) - a,
                    });
                }
            }
        }
        // La plage d'heures montrée : de 8 h à 18 h, élargie aux événements.
        let pieces = || timed.iter().flatten();
        let first_hour = pieces().map(|p| p.from / 3_600).min().unwrap_or(8).min(8);
        let last_hour = pieces()
            .map(|p| (p.to + 3_599) / 3_600)
            .max()
            .unwrap_or(18)
            .clamp(18, 24);

        // La balise, avec la classe de la vue.
        self.ops(&s.open, vars, forms, out);
        let _ = write!(out, " ui-scheduler-{}", VIEWS[view]);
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
            out.push_str("<div class=\"ui-scheduler-nav\"><a rel=\"prev\"");
            link(&[], &[(name, iso(prev))], out);
            let _ = write!(out, " aria-label=\"{}\"></a><a", label(0));
            link(&[name], &[], out);
            let _ = write!(out, ">{}</a><a rel=\"next\"", label(2));
            link(&[], &[(name, iso(next))], out);
            let _ = write!(out, " aria-label=\"{}\"></a></div>", label(1));
        }
        out.push_str("<h2 class=\"ui-scheduler-title\">");
        match view {
            0 => {
                let _ = write!(out, "{} ", loc.weekday(weekday(day) as usize));
                loc.date(day as i32, out);
            }
            1 => {
                loc.date(from as i32, out);
                out.push_str(" – ");
                loc.date(to as i32 - 1, out);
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
            if view == 2 && civil_from_days(*d).1 != m {
                out.push_str(" ui-scheduler-out");
            }
            out.push('"');
            if *d == today {
                out.push_str(" aria-current=\"date\"");
            }
            out.push_str("><h3 class=\"ui-scheduler-date\">");
            // Vers la vue du jour, quand la page porte la vue et le jour.
            let to_day = match (&s.date, &s.view) {
                (Some((_, date)), Some((_, v))) if view > 0 => Some((date, v)),
                _ => None,
            };
            if let Some((date, v)) = to_day {
                out.push_str("<a");
                link(&[], &[(date, iso(*d)), (v, "day".to_string())], out);
                out.push('>');
            }
            let _ = write!(
                out,
                "<time datetime=\"{}\"><abbr>{}</abbr> <b>{}</b></time>",
                iso(*d),
                loc.weekday(weekday(*d) as usize),
                civil_from_days(*d).2
            );
            if to_day.is_some() {
                out.push_str("</a>");
            }
            out.push_str("</h3>");
            // Journées entières : la ligne existe toujours dans la grille
            // des heures, pour que les colonnes s'alignent.
            if view < 2 || !whole[k].is_empty() {
                out.push_str("<ul class=\"ui-scheduler-allday\">");
                for &i in &whole[k] {
                    out.push_str("<li class=\"ui-scheduler-event");
                    color(i, out);
                    out.push_str("\">");
                    body(i, vars, forms, out);
                    out.push_str("</li>");
                }
                out.push_str("</ul>");
            }
            if view == 2 && timed[k].is_empty() {
                out.push_str("</div>");
                continue;
            }
            // Chevauchements : le nombre de colonnes qu'il faut, et les
            // événements qui, seuls à leurs heures, prennent la largeur.
            let day_pieces = &timed[k];
            let mut lanes: Vec<i64> = Vec::new();
            for p in day_pieces {
                match lanes.iter_mut().find(|end| **end <= p.from) {
                    Some(end) => *end = p.to,
                    None => lanes.push(p.to),
                }
            }
            out.push_str("<ol class=\"ui-scheduler-events\"");
            if view < 2 && (2..=4).contains(&lanes.len()) {
                let _ = write!(out, " data-cols=\"{}\"", lanes.len());
            }
            out.push('>');
            for (n, p) in day_pieces.iter().enumerate() {
                let alone = !day_pieces
                    .iter()
                    .enumerate()
                    .any(|(o, q)| o != n && q.from < p.to && p.from < q.to);
                out.push_str("<li class=\"ui-scheduler-event");
                color(p.event, out);
                if alone && lanes.len() > 1 {
                    out.push_str(" ui-scheduler-wide");
                }
                let total = (last_hour - first_hour) * 4;
                let at = ((p.from - first_hour * 3_600) / QUARTER).clamp(0, total - 1);
                let span = ((p.to - p.from + QUARTER - 1) / QUARTER).clamp(2, (total - at).max(2));
                if view < 2 && span < 4 {
                    out.push_str(" ui-scheduler-short");
                }
                out.push('"');
                if view < 2 {
                    let _ = write!(out, " data-s=\"{at:02}\" data-n=\"{span:02}\"");
                }
                let _ = write!(
                    out,
                    "><time datetime=\"{}T{:02}:{:02}\">",
                    iso(*d),
                    p.from / 3_600,
                    p.from % 3_600 / 60
                );
                loc.time(p.from, out);
                if view < 2 {
                    out.push_str(" – ");
                    loc.time(p.to, out);
                }
                out.push_str("</time> ");
                body(p.event, vars, forms, out);
                out.push_str("</li>");
            }
            out.push_str("</ol></div>");
        }
        out.push_str("</div>");
        if events.is_empty() {
            let _ = write!(out, "<p class=\"ui-scheduler-empty\">{}</p>", label(6));
        }
    }
}
