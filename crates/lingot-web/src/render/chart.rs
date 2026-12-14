//! Rendu d'un graphique (`ui="chart"`, 14 décembre 2026).
//!
//! Le serveur écrit tout, en SVG dans la page : axes à graduations rondes,
//! marques, légende, et la table des données (`<details>`), qui est
//! l'alternative lue par un lecteur d'écran et au clavier. Aucun script :
//! chaque marque porte un `<title>` que le survol montre.
//!
//! La largeur est fluide sans que le serveur la connaisse. Les formes sont
//! dans un `<svg>` étiré (`viewBox` de 1 000 de large,
//! `preserveAspectRatio="none"`) et leurs traits ne s'étirent pas
//! (`vector-effect`) ; les textes sont hors de lui, placés en pourcentage,
//! et gardent leur taille. Les libellés de l'axe qui ne tiendraient pas dans
//! une largeur donnée portent `ui-chart-h1` à `ui-chart-h4`, que la feuille
//! masque par requête de conteneur.
//!
//! Tout texte venu des données passe par `esc_text`. Les nombres sont écrits
//! dans la langue du graphique, exacts dans les infobulles et la table,
//! abrégés (`12.5K`) sur l'axe à partir de 10 000.

use super::{Forms, Render};
use crate::text::esc_text;
use lingot_check::i18n::Locale;
use lingot_check::ir::{ChartKind, ChartOp};
use lingot_store::Value;
use lingot_store::value::{ColType, civil_from_days, days_from_civil};
use std::collections::HashMap;
use std::fmt::Write;

/// Largeur du système de coordonnées des formes.
const W: f64 = 1000.0;
/// Largeurs de tracé supposées, en pixels, pour chaque palier de la feuille
/// (moins de 26 rem, 26, 40, 60 rem et plus), axe des valeurs retiré.
const TIERS: [f64; 4] = [200.0, 330.0, 540.0, 840.0];
/// Largeur moyenne d'un caractère d'un libellé (12 px, chiffres tabulaires).
const CHAR: f64 = 6.6;
/// Séries ou parts de couleur distincte.
const SLOTS: usize = lingot_ui::components::CHART_SERIES;
/// Au-delà, les points d'une courbe ne se montrent qu'au survol.
const DOTS: usize = 30;

/// Ce que l'axe montre pour un point.
#[derive(Clone, Debug, PartialEq)]
pub enum X {
    Text(String),
    /// Un nombre et son échelle décimale.
    Num(i64, u8),
    /// Jours depuis 1970.
    Day(i32),
    /// Secondes locales depuis 1970.
    Secs(i64),
}

/// Un point lu : l'axe, la valeur (à l'échelle du graphique), la série.
#[derive(Clone, Debug)]
pub struct Point {
    pub x: Option<X>,
    pub y: i64,
    pub series: usize,
}

/// Un graphique à dessiner.
pub struct Spec<'a> {
    pub kind: ChartKind,
    pub horizontal: bool,
    pub stacked: bool,
    pub zero: bool,
    pub size: u8,
    /// Chiffres après la virgule de la valeur.
    pub scale: u8,
    pub loc: &'a Locale,
    /// Textes déjà échappés : axe, valeur, table, vide, reste.
    pub labels: Vec<&'a str>,
    /// Noms des séries (non échappés) ; vide : une seule série.
    pub series: Vec<String>,
}

/// Une colonne de la table : une valeur de l'axe.
struct Col {
    /// Sa place sur l'axe, de 0 à 1.
    pos: f64,
    short: String,
    full: String,
}

fn fnum(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

fn pct(v: f64) -> String {
    let s = format!("{:.2}", v * 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}%")
}

/// Un nombre à `decimals` chiffres après la virgule, dans la langue.
fn fixed(loc: &Locale, v: f64, decimals: usize, out: &mut String) {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    if v < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('-');
    }
    match int.parse::<i64>() {
        Ok(n) => loc.int(n, out),
        Err(_) => out.push_str(int),
    }
    if !frac.is_empty() {
        out.push_str(loc.decimal);
        out.push_str(frac);
    }
}

/// La valeur exacte, dans la langue.
fn exact(loc: &Locale, v: i128, scale: u8, out: &mut String) {
    let n = v.clamp(i128::from(i64::MIN + 1), i128::from(i64::MAX)) as i64;
    if scale == 0 {
        loc.int(n, out);
    } else {
        loc.decimal(n, scale, out);
    }
}

/// Suffixes des milliers, millions, milliards, billions.
fn units(loc: &Locale) -> [&'static str; 4] {
    match loc.code {
        "en" => ["K", "M", "B", "T"],
        "fr" => ["\u{a0}k", "\u{a0}M", "\u{a0}Md", "\u{a0}Bn"],
        "de" => ["\u{a0}Tsd.", "\u{a0}Mio.", "\u{a0}Mrd.", "\u{a0}Bio."],
        _ => ["\u{a0}k", "\u{a0}M", "\u{a0}G", "\u{a0}T"],
    }
}

/// Une échelle à graduations rondes.
struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
    /// Diviseur et suffixe des libellés abrégés.
    unit: f64,
    suffix: &'static str,
    decimals: usize,
}

impl Scale {
    /// Graduations rondes qui couvrent `min..max`, environ `target` pas ;
    /// le pas n'a pas plus de décimales que la valeur (`digits`).
    fn new(mut min: f64, mut max: f64, target: f64, digits: u8, loc: &Locale) -> Scale {
        if min > max {
            (min, max) = (max, min);
        }
        if min == max {
            // Une seule valeur : de zéro à elle, ou une unité autour.
            if max > 0.0 {
                min = 0.0;
            } else if max < 0.0 {
                max = 0.0;
            } else {
                max = 1.0;
            }
        }
        let raw = (max - min) / target;
        let mag = 10f64.powf(raw.log10().floor());
        let mut step = [1.0, 2.0, 2.5, 5.0, 10.0]
            .into_iter()
            .map(|m| m * mag)
            .find(|s| *s >= raw * 0.999)
            .unwrap_or(10.0 * mag);
        // Le plus petit pas : une unité de la dernière décimale.
        let least = 10f64.powi(-i32::from(digits));
        if step < least {
            step = least;
        }
        if ((step / least).round() - step / least).abs() > 1e-6 {
            step *= 2.0;
        }
        let lo = (min / step + 1e-9).floor() * step;
        let hi = (max / step - 1e-9).ceil() * step;
        let most = lo.abs().max(hi.abs());
        let (unit, suffix) = if most >= 10_000.0 {
            let k = ((most.log10() / 3.0).floor() as usize).clamp(1, 4);
            (10f64.powi(3 * k as i32), units(loc)[k - 1])
        } else {
            (1.0, "")
        };
        let s = step / unit;
        let mut decimals = 0;
        while decimals < 8 && ((s * 10f64.powi(decimals as i32)).round() - s * 10f64.powi(decimals as i32)).abs() > 1e-6
        {
            decimals += 1;
        }
        Scale {
            lo,
            hi,
            step,
            unit,
            suffix,
            decimals,
        }
    }

    fn ticks(&self) -> Vec<f64> {
        let n = ((self.hi - self.lo) / self.step).round() as usize;
        (0..=n.min(40)).map(|i| self.lo + self.step * i as f64).collect()
    }

    fn label(&self, loc: &Locale, v: f64, out: &mut String) {
        fixed(loc, v / self.unit, self.decimals, out);
        if v != 0.0 {
            out.push_str(self.suffix);
        }
    }

    /// La place de `v`, de 0 (bas) à 1 (haut).
    fn at(&self, v: f64) -> f64 {
        ((v - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0)
    }
}

/// Une valeur abrégée seule (`12.5K`), pour le centre d'un anneau.
fn compact(loc: &Locale, v: f64, out: &mut String) {
    let a = v.abs();
    if a < 10_000.0 {
        let d = if a.fract().abs() < 1e-9 { 0 } else { 1 };
        return fixed(loc, v, d, out);
    }
    let k = ((a.log10() / 3.0).floor() as usize).clamp(1, 4);
    let u = v / 10f64.powi(3 * k as i32);
    fixed(loc, u, if u.abs() < 100.0 { 1 } else { 0 }, out);
    out.push_str(units(loc)[k - 1]);
}

/// Le mois en court : ses trois premières lettres, ou son numéro.
fn month(loc: &Locale, m: u32, out: &mut String) {
    let name = loc.months[(m as usize - 1) % 12];
    match (loc.code, m) {
        ("ja" | "zh", _) => {
            let _ = write!(out, "{m}月");
        }
        ("ko", _) => {
            let _ = write!(out, "{m}월");
        }
        ("fr", 6) => out.push_str("juin"),
        ("fr", 7) => out.push_str("juil."),
        _ if name.is_empty() => {
            let _ = write!(out, "{m}");
        }
        _ => out.extend(name.chars().take(3)),
    }
}

/// Le grain des dates d'un axe.
#[derive(Clone, Copy, PartialEq)]
enum Grain {
    Year,
    Month,
    Day,
    Time,
}

/// Un instant (secondes locales) en libellé court, selon le grain ;
/// `year` : l'année est écrite.
fn short_date(loc: &Locale, secs: i64, grain: Grain, year: bool, out: &mut String) {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let asian = matches!(loc.code, "ja" | "zh" | "ko");
    match grain {
        Grain::Year => {
            let _ = write!(out, "{y}");
        }
        Grain::Month => {
            if year && asian {
                let _ = write!(out, "{y}/");
            }
            month(loc, m, out);
            if year && !asian {
                let _ = write!(out, " {y}");
            }
        }
        Grain::Day | Grain::Time => {
            // Le jour avant le mois, sauf là où la langue écrit l'inverse.
            if asian || loc.date.find("{M}") < loc.date.find("{d}") {
                month(loc, m, out);
                let _ = write!(out, "{}{d}", if asian { "" } else { " " });
            } else {
                let _ = write!(out, "{d} ");
                month(loc, m, out);
            }
            if year {
                let _ = write!(out, " {y}");
            }
            if grain == Grain::Time {
                out.push(' ');
                loc.time(secs, out);
            }
        }
    }
}

/// Graduations d'un axe de temps de `a` à `b` (secondes locales), `most` au
/// plus : (instant, libellé).
fn time_ticks(loc: &Locale, a: i64, b: i64, most: usize) -> Vec<(i64, String)> {
    const DAY: i64 = 86_400;
    let span = (b - a).max(1);
    let most = most.max(2) as i64;
    let mut out = Vec::new();
    // Pas fixes, puis pas de calendrier (mois, années).
    let fixed_steps = [3_600, 3 * 3_600, 6 * 3_600, 12 * 3_600, DAY, 2 * DAY, 7 * DAY, 14 * DAY];
    if let Some(step) = fixed_steps.into_iter().find(|s| span / s < most) {
        let mut t = a.div_euclid(step) * step;
        if t < a {
            t += step;
        }
        while t <= b {
            let mut l = String::new();
            if step < DAY && t.rem_euclid(DAY) != 0 {
                loc.time(t, &mut l);
            } else {
                short_date(loc, t, Grain::Day, false, &mut l);
            }
            out.push((t, l));
            t += step;
        }
        return out;
    }
    let months = span / (30 * DAY);
    let step = [1, 3, 6, 12, 24, 60, 120, 240, 600, 1_200, 6_000, 12_000, 60_000]
        .into_iter()
        .find(|s| months / s < most)
        .unwrap_or(120_000);
    let (y, m, _) = civil_from_days(a.div_euclid(DAY));
    let mut k = (y * 12 + i64::from(m) - 1).div_euclid(step) * step;
    let mut first = true;
    loop {
        let (yy, mm) = (k.div_euclid(12), k.rem_euclid(12) as u32 + 1);
        let t = days_from_civil(yy, mm, 1) * DAY;
        if t > b || out.len() > 400 {
            break;
        }
        if t >= a {
            let mut l = String::new();
            if step >= 12 {
                short_date(loc, t, Grain::Year, true, &mut l);
            } else {
                short_date(loc, t, Grain::Month, first || mm == 1, &mut l);
            }
            out.push((t, l));
            first = false;
        }
        k += step;
    }
    out
}

/// Coupe un libellé à `n` caractères.
fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n - 1).collect();
    out.push('…');
    out
}

/// Classes des paliers où le libellé de rang `i` ne tient pas ; `None` :
/// il ne tient à aucun, il n'est pas écrit. `n` libellés de `chars`
/// caractères au plus, répartis sur la largeur.
fn hidden(i: usize, n: usize, chars: usize) -> Option<String> {
    let w = chars as f64 * CHAR + 14.0;
    let mut out = String::new();
    let mut shown = false;
    for (t, width) in TIERS.iter().enumerate() {
        let stride = ((n as f64 * w) / width).ceil().max(1.0) as usize;
        if i.is_multiple_of(stride) {
            shown = true;
        } else {
            let _ = write!(out, " ui-chart-h{}", t + 1);
        }
    }
    shown.then_some(out)
}

/// Graduations d'un axe continu.
enum Ticks {
    /// Des nombres à pas constant : (place, libellé) ; ceux qui ne tiennent
    /// pas se masquent un sur deux, un sur trois...
    Even(Vec<(f64, String)>),
    /// Des dates : chaque palier de largeur a ses graduations rondes ;
    /// (place, libellé, classes des paliers où elle n'en est pas).
    Tiered(Vec<(f64, String, String)>),
}

struct Draw<'a> {
    spec: &'a Spec<'a>,
    cols: Vec<Col>,
    /// Somme par série et par colonne ; `None` : aucun point.
    cells: Vec<Vec<Option<i128>>>,
    /// Noms des séries dessinées (le reste regroupé), et leur couleur.
    names: Vec<String>,
    slots: Vec<usize>,
    /// Graduations de l'axe continu.
    ticks: Option<Ticks>,
    unit: f64,
}

impl Draw<'_> {
    fn label(&self, i: usize) -> &str {
        self.spec.labels.get(i).copied().unwrap_or("")
    }

    fn val(&self, v: i128) -> f64 {
        v as f64 / self.unit
    }

    /// L'infobulle d'une marque : « série · axe : valeur ».
    fn title(&self, s: usize, c: usize, v: i128, out: &mut String) {
        out.push_str("<title>");
        if self.names.len() > 1 || !self.spec.series.is_empty() {
            esc_text(&self.names[s], out);
            out.push_str(" · ");
        }
        if !self.cols[c].full.is_empty() {
            esc_text(&self.cols[c].full, out);
            out.push_str(": ");
        }
        exact(self.spec.loc, v, self.spec.scale, out);
        out.push_str("</title>");
    }

    /// La clé d'une série dans la légende, dessinée comme sa marque.
    fn key(&self, s: usize, out: &mut String) {
        let slot = self.slots[s];
        if matches!(self.spec.kind, ChartKind::Line) {
            let _ = write!(
                out,
                "<svg width=\"22\" height=\"10\" aria-hidden=\"true\"><path class=\"ui-chart-path ui-chart-s{slot}\" d=\"M1 5H21\"/></svg>"
            );
        } else {
            let _ = write!(
                out,
                "<svg width=\"10\" height=\"10\" aria-hidden=\"true\"><rect class=\"ui-chart-s{slot}\" width=\"10\" height=\"10\" rx=\"2\"/></svg>"
            );
        }
    }

    fn legend(&self, out: &mut String) {
        if self.spec.series.is_empty() {
            return;
        }
        out.push_str("<ul class=\"ui-chart-legend\">");
        for (s, name) in self.names.iter().enumerate() {
            if self.cells[s].iter().all(Option::is_none) {
                continue;
            }
            out.push_str("<li>");
            self.key(s, out);
            esc_text(name, out);
            out.push_str("</li>");
        }
        out.push_str("</ul>");
    }

    /// La table des données : l'alternative au dessin.
    fn table(&self, out: &mut String) {
        let loc = self.spec.loc;
        let _ = write!(
            out,
            "<details class=\"ui-chart-data\"><summary>{}</summary><div><table>",
            self.label(2)
        );
        let many = !self.spec.series.is_empty();
        let live: Vec<usize> = (0..self.names.len())
            .filter(|s| self.cells[*s].iter().any(Option::is_some))
            .collect();
        if many {
            let _ = write!(out, "<caption>{}</caption>", self.label(1));
        }
        let _ = write!(out, "<thead><tr><th scope=\"col\">{}</th>", self.label(0));
        if many {
            for s in &live {
                out.push_str("<th scope=\"col\">");
                esc_text(&self.names[*s], out);
                out.push_str("</th>");
            }
        } else {
            let _ = write!(out, "<th scope=\"col\">{}</th>", self.label(1));
        }
        out.push_str("</tr></thead><tbody>");
        for (c, col) in self.cols.iter().enumerate() {
            out.push_str("<tr><th scope=\"row\">");
            esc_text(&col.full, out);
            out.push_str("</th>");
            for s in &live {
                out.push_str("<td>");
                if let Some(v) = self.cells[*s][c] {
                    exact(loc, v, self.spec.scale, out);
                }
                out.push_str("</td>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></div></details>");
    }

    /// Les libellés de l'axe horizontal, à la hauteur `y`.
    fn x_labels(&self, y: f64, out: &mut String) {
        let mut text = |pos: f64, classes: &str, label: &str, edge: bool| {
            let anchor = if edge && pos < 0.04 {
                " ui-chart-x-start"
            } else if edge && pos > 0.96 {
                " ui-chart-x-end"
            } else {
                ""
            };
            let _ = write!(
                out,
                "<text class=\"ui-chart-x{anchor}{classes}\" x=\"{}\" y=\"{}\">",
                pct(pos),
                fnum(y)
            );
            esc_text(label, out);
            out.push_str("</text>");
        };
        // (place, libellé, classes des paliers où il est masqué).
        let mut all: Vec<(f64, &str, String)> = Vec::new();
        let edge = self.ticks.is_some();
        match &self.ticks {
            Some(Ticks::Tiered(ticks)) => {
                all.extend(
                    ticks
                        .iter()
                        .map(|(pos, label, classes)| (*pos, label.as_str(), classes.clone())),
                );
            }
            Some(Ticks::Even(ticks)) => {
                let chars = ticks.iter().map(|t| t.1.chars().count()).max().unwrap_or(1);
                for (i, (pos, label)) in ticks.iter().enumerate() {
                    if let Some(classes) = hidden(i, ticks.len(), chars) {
                        all.push((*pos, label, classes));
                    }
                }
            }
            None => {
                let chars = self.cols.iter().map(|c| c.short.chars().count()).max().unwrap_or(1);
                for (i, col) in self.cols.iter().enumerate() {
                    if let Some(classes) = hidden(i, self.cols.len(), chars) {
                        all.push((col.pos, &col.short, classes));
                    }
                }
            }
        }
        // Garde géométrique : à chaque palier, un libellé qui toucherait le
        // précédent encore montré est masqué (un libellé de bord, ancré à
        // son bord, s'étend d'un seul côté).
        for (t, width) in TIERS.iter().enumerate() {
            let class = format!(" ui-chart-h{}", t + 1);
            let mut right = f64::NEG_INFINITY;
            for (pos, label, classes) in all.iter_mut() {
                if classes.contains(&class) {
                    continue;
                }
                let w = label.chars().count() as f64 * CHAR;
                let at = *pos * width;
                let left = if edge && *pos < 0.04 {
                    at
                } else if edge && *pos > 0.96 {
                    at - w
                } else {
                    at - w / 2.0
                };
                if left < right + 8.0 {
                    classes.push_str(&class);
                } else {
                    right = left + w;
                }
            }
        }
        for (pos, label, classes) in &all {
            // Masqué à tous les paliers : pas écrit.
            if classes.matches("ui-chart-h").count() < TIERS.len() {
                text(*pos, classes, label, edge);
            }
        }
    }

    /// Barres verticales, courbes et aires.
    fn cartesian(&self, out: &mut String) {
        let sp = self.spec;
        let loc = sp.loc;
        let ns = self.names.len();
        let nc = self.cols.len();
        let bars = sp.kind == ChartKind::Bar;
        let stacked = sp.stacked && ns > 1;
        // L'étendue des valeurs : chaque marque, ou chaque pile.
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for c in 0..nc {
            let (mut up, mut down) = (0.0, 0.0);
            for s in 0..ns {
                let Some(v) = self.cells[s][c] else { continue };
                let v = self.val(v);
                if stacked {
                    if v >= 0.0 {
                        up += v;
                    } else {
                        down += v;
                    }
                } else {
                    min = min.min(v);
                    max = max.max(v);
                }
            }
            if stacked {
                min = min.min(down);
                max = max.max(up);
            }
        }
        if sp.kind != ChartKind::Line || sp.zero {
            min = min.min(0.0);
            max = max.max(0.0);
        }
        let plot_h = [150.0, 230.0, 340.0][usize::from(sp.size.min(2))];
        let scale = Scale::new(min, max, [3.0, 5.0, 6.0][usize::from(sp.size.min(2))], sp.scale, loc);
        let top = 8.0;
        let height = plot_h + 30.0;
        let py = |v: f64| top + plot_h * (1.0 - scale.at(v));
        let ticks = scale.ticks();
        let labels: Vec<String> = ticks
            .iter()
            .map(|t| {
                let mut l = String::new();
                scale.label(loc, *t, &mut l);
                l
            })
            .collect();
        let axis_w = (labels.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f64 * CHAR + 12.0).ceil();
        // La ligne de base : zéro, sinon le bas de l'échelle.
        let base = if scale.lo <= 0.0 && scale.hi >= 0.0 {
            0.0
        } else {
            scale.lo
        };

        out.push_str("<div class=\"ui-chart-body\">");
        let _ = write!(
            out,
            "<svg class=\"ui-chart-axis\" width=\"{axis_w}\" height=\"{height}\" aria-hidden=\"true\">"
        );
        for (t, l) in ticks.iter().zip(&labels) {
            let _ = write!(
                out,
                "<text x=\"{}\" y=\"{}\">{l}</text>",
                axis_w - 6.0,
                fnum(py(*t) + 4.0)
            );
        }
        let _ = write!(
            out,
            "</svg><svg class=\"ui-chart-plot\" height=\"{height}\" aria-hidden=\"true\">"
        );
        for t in ticks.iter().filter(|t| (**t - base).abs() >= scale.step * 1e-6) {
            let y = fnum(py(*t));
            let _ = write!(
                out,
                "<line class=\"ui-chart-grid\" x1=\"0\" x2=\"100%\" y1=\"{y}\" y2=\"{y}\"/>"
            );
        }
        let _ = write!(
            out,
            "<svg width=\"100%\" height=\"{height}\" viewBox=\"0 0 1000 {height}\" preserveAspectRatio=\"none\">"
        );
        let y0 = py(base);
        if bars {
            let band = W / nc as f64;
            let group = (band * 0.72).min(90.0);
            for c in 0..nc {
                let cx = self.cols[c].pos * W;
                let (mut up, mut down) = (0.0f64, 0.0f64);
                for s in 0..ns {
                    let Some(raw) = self.cells[s][c] else { continue };
                    let v = self.val(raw);
                    let (x, w, a, b) = if stacked {
                        let from = if v >= 0.0 { up } else { down };
                        if v >= 0.0 {
                            up += v;
                        } else {
                            down += v;
                        }
                        (cx - group / 2.0, group, py(from), py(from + v))
                    } else {
                        let w = group / ns as f64;
                        (cx - group / 2.0 + w * s as f64, w, y0, py(v))
                    };
                    // Une valeur non nulle se voit : trois pixels au moins.
                    let (mut y, mut h) = (a.min(b), (a - b).abs());
                    if v != 0.0 && h < 3.0 {
                        if v > 0.0 {
                            y = a - 3.0;
                        }
                        h = 3.0;
                    }
                    let _ = write!(
                        out,
                        "<rect class=\"ui-chart-s{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\">",
                        self.slots[s],
                        fnum(x),
                        fnum(y),
                        fnum(w),
                        fnum(h)
                    );
                    self.title(s, c, raw, out);
                    out.push_str("</rect>");
                }
            }
        } else {
            // Courbes et aires : le haut de chaque série par colonne.
            let mut floor = vec![0.0f64; nc];
            let mut tops: Vec<Vec<Option<(f64, f64, i128)>>> = Vec::with_capacity(ns);
            for s in 0..ns {
                let mut line = Vec::with_capacity(nc);
                for c in 0..nc {
                    let cell = self.cells[s][c];
                    if stacked {
                        let v = self.val(cell.unwrap_or(0));
                        let from = floor[c];
                        floor[c] += v;
                        line.push(Some((from, from + v, cell.unwrap_or(0))));
                    } else {
                        line.push(cell.map(|raw| (base, self.val(raw), raw)));
                    }
                }
                tops.push(line);
            }
            let shown: usize = self.cells.iter().flatten().filter(|c| c.is_some()).count();
            for s in 0..ns {
                let slot = self.slots[s];
                let pts: Vec<(usize, f64, f64, f64, i128)> = tops[s]
                    .iter()
                    .enumerate()
                    .filter_map(|(c, t)| t.map(|(from, to, raw)| (c, self.cols[c].pos * W, from, to, raw)))
                    .collect();
                if pts.is_empty() {
                    continue;
                }
                let mut d = String::new();
                for (k, p) in pts.iter().enumerate() {
                    let _ = write!(d, "{}{} {}", if k == 0 { "M" } else { "L" }, fnum(p.1), fnum(py(p.3)));
                }
                if sp.kind == ChartKind::Area {
                    let mut f = d.clone();
                    for p in pts.iter().rev() {
                        let _ = write!(f, "L{} {}", fnum(p.1), fnum(py(p.2)));
                    }
                    let _ = write!(out, "<path class=\"ui-chart-fill ui-chart-s{slot}\" d=\"{f}Z\"/>");
                }
                if pts.len() > 1 {
                    let _ = write!(out, "<path class=\"ui-chart-path ui-chart-s{slot}\" d=\"{d}\"/>");
                }
                let hit = if (shown > DOTS || sp.kind == ChartKind::Area) && pts.len() > 1 {
                    " ui-chart-hit"
                } else {
                    ""
                };
                for p in &pts {
                    if stacked && self.cells[s][p.0].is_none() {
                        continue;
                    }
                    let _ = write!(
                        out,
                        "<path class=\"ui-chart-dot{hit} ui-chart-s{slot}\" d=\"M{} {}h0\">",
                        fnum(p.1),
                        fnum(py(p.3))
                    );
                    self.title(s, p.0, p.4, out);
                    out.push_str("</path>");
                }
            }
        }
        // La ligne de base par-dessus les formes : le contour des barres
        // ne la coupe pas.
        let _ = write!(
            out,
            "</svg><line class=\"ui-chart-base\" x1=\"0\" x2=\"100%\" y1=\"{0}\" y2=\"{0}\"/>",
            fnum(py(base))
        );
        self.x_labels(top + plot_h + 18.0, out);
        out.push_str("</svg></div>");
    }

    /// Barres horizontales : le libellé et la valeur au-dessus de la barre,
    /// à toute largeur.
    fn horizontal(&self, out: &mut String) {
        let sp = self.spec;
        let loc = sp.loc;
        let ns = self.names.len();
        let nc = self.cols.len();
        let stacked = sp.stacked && ns > 1;
        let grouped = ns > 1 && !stacked;
        let (mut min, mut max) = (0.0f64, 0.0f64);
        for c in 0..nc {
            let (mut up, mut down) = (0.0, 0.0);
            for s in 0..ns {
                let Some(v) = self.cells[s][c] else { continue };
                let v = self.val(v);
                if v >= 0.0 {
                    up += v;
                } else {
                    down += v;
                }
                if !stacked {
                    min = min.min(v);
                    max = max.max(v);
                }
            }
            if stacked {
                min = min.min(down);
                max = max.max(up);
            }
        }
        let scale = Scale::new(min, max, 4.0, sp.scale, loc);
        let lanes = if grouped { ns } else { 1 };
        let bar_h = [8.0, 10.0, 14.0][usize::from(sp.size.min(2))];
        let row_h = 20.0 + lanes as f64 * (bar_h + 3.0) + 9.0;
        let axis = if grouped { 22.0 } else { 0.0 };
        let height = nc as f64 * row_h + axis;
        let _ = write!(
            out,
            "<svg class=\"ui-chart-plot\" height=\"{}\" aria-hidden=\"true\">",
            fnum(height)
        );
        let zero = scale.at(0.0);
        if grouped {
            for t in scale.ticks() {
                let x = pct(scale.at(t));
                let _ = write!(
                    out,
                    "<line class=\"ui-chart-grid\" x1=\"{x}\" x2=\"{x}\" y1=\"0\" y2=\"{}\"/>",
                    fnum(height - axis)
                );
            }
        }
        for c in 0..nc {
            let y = c as f64 * row_h;
            let _ = write!(out, "<text class=\"ui-chart-label\" x=\"0\" y=\"{}\">", fnum(y + 13.0));
            esc_text(&self.cols[c].short, out);
            out.push_str("</text>");
            if !grouped {
                let total: i128 = (0..ns).filter_map(|s| self.cells[s][c]).sum();
                let _ = write!(
                    out,
                    "<text class=\"ui-chart-value\" x=\"100%\" y=\"{}\">",
                    fnum(y + 13.0)
                );
                exact(loc, total, sp.scale, out);
                out.push_str("</text>");
            }
            let (mut up, mut down) = (0.0f64, 0.0f64);
            for s in 0..ns {
                let Some(raw) = self.cells[s][c] else { continue };
                let v = self.val(raw);
                let (from, lane) = if stacked {
                    let from = if v >= 0.0 { up } else { down };
                    if v >= 0.0 {
                        up += v;
                    } else {
                        down += v;
                    }
                    (from, 0)
                } else {
                    (0.0, if grouped { s } else { 0 })
                };
                let (a, b) = (scale.at(from), scale.at(from + v));
                let (mut x, mut w) = (a.min(b), (a - b).abs());
                if v != 0.0 && w < 0.012 {
                    if v < 0.0 {
                        x = a - 0.012;
                    }
                    w = 0.012;
                }
                let _ = write!(
                    out,
                    "<rect class=\"ui-chart-s{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{bar_h}\" rx=\"2\">",
                    self.slots[s],
                    pct(x),
                    fnum(y + 20.0 + lane as f64 * (bar_h + 3.0)),
                    pct(w),
                );
                self.title(s, c, raw, out);
                out.push_str("</rect>");
            }
        }
        if scale.lo < 0.0 {
            let x = pct(zero);
            let _ = write!(
                out,
                "<line class=\"ui-chart-base\" x1=\"{x}\" x2=\"{x}\" y1=\"0\" y2=\"{}\"/>",
                fnum(height - axis)
            );
        }
        if grouped {
            let ticks = scale.ticks();
            for (i, t) in ticks.iter().enumerate() {
                let pos = scale.at(*t);
                let anchor = if i == 0 {
                    " ui-chart-x-start"
                } else if i + 1 == ticks.len() {
                    " ui-chart-x-end"
                } else {
                    ""
                };
                let _ = write!(
                    out,
                    "<text class=\"ui-chart-x{anchor}\" x=\"{}\" y=\"{}\">",
                    pct(pos),
                    fnum(height - 6.0)
                );
                scale.label(loc, *t, out);
                out.push_str("</text>");
            }
        }
        out.push_str("</svg>");
    }

    /// Camembert et anneau : une part par valeur de l'axe, positive.
    /// Rend `false` s'il n'y a rien à dessiner.
    fn round(&self, out: &mut String) -> bool {
        let sp = self.spec;
        let loc = sp.loc;
        let mut parts: Vec<(String, i128)> = self
            .cols
            .iter()
            .enumerate()
            .filter_map(|(c, col)| self.cells[0][c].filter(|v| *v > 0).map(|v| (col.full.clone(), v)))
            .collect();
        if parts.is_empty() {
            return false;
        }
        if parts.len() > SLOTS {
            let rest: i128 = parts[SLOTS - 1..].iter().map(|p| p.1).sum();
            parts.truncate(SLOTS - 1);
            let other = match self.label(4) {
                "" => "…".to_string(),
                l => l
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&amp;", "&"),
            };
            parts.push((other, rest));
        }
        let total: i128 = parts.iter().map(|p| p.1).sum();
        let donut = sp.kind == ChartKind::Donut;
        let (r, inner) = (48.0f64, 30.0f64);
        out.push_str("<div class=\"ui-chart-round\"><svg viewBox=\"-50 -50 100 100\" aria-hidden=\"true\"><g class=\"ui-chart-slices\">");
        let share = |v: i128, out: &mut String| {
            let p = v as f64 * 100.0 / total as f64;
            fixed(loc, p, usize::from(p < 10.0 && p.fract() > 0.05), out);
            out.push_str(if matches!(loc.code, "fr" | "de" | "es") {
                "\u{a0}%"
            } else {
                "%"
            });
        };
        let mut from = 0.0f64;
        for (i, (name, v)) in parts.iter().enumerate() {
            let to = from + *v as f64 / total as f64;
            let pt = |turn: f64, r: f64| {
                let a = (turn - 0.25) * std::f64::consts::TAU;
                format!("{:.2} {:.2}", r * a.cos(), r * a.sin())
            };
            let slot = i + 1;
            if parts.len() == 1 {
                let _ = write!(
                    out,
                    "<path class=\"ui-chart-s{slot}\" fill-rule=\"evenodd\" d=\"M0 -{r}A{r} {r} 0 1 1 0 {r}A{r} {r} 0 1 1 0 -{r}Z"
                );
                if donut {
                    let _ = write!(
                        out,
                        "M0 -{inner}A{inner} {inner} 0 1 0 0 {inner}A{inner} {inner} 0 1 0 0 -{inner}Z"
                    );
                }
                out.push_str("\">");
            } else {
                let large = u8::from(to - from > 0.5);
                let _ = write!(out, "<path class=\"ui-chart-s{slot}\" d=\"");
                if donut {
                    let _ = write!(
                        out,
                        "M{}A{r} {r} 0 {large} 1 {}L{}A{inner} {inner} 0 {large} 0 {}Z",
                        pt(from, r),
                        pt(to, r),
                        pt(to, inner),
                        pt(from, inner)
                    );
                } else {
                    let _ = write!(out, "M0 0L{}A{r} {r} 0 {large} 1 {}Z", pt(from, r), pt(to, r));
                }
                out.push_str("\">");
            }
            out.push_str("<title>");
            esc_text(name, out);
            out.push_str(": ");
            exact(loc, *v, sp.scale, out);
            out.push_str(" (");
            share(*v, out);
            out.push_str(")</title></path>");
            from = to;
        }
        out.push_str("</g>");
        if donut {
            out.push_str("<text class=\"ui-chart-total\" y=\"3\">");
            compact(loc, self.val(total), out);
            out.push_str("</text>");
        }
        out.push_str("</svg><ul class=\"ui-chart-legend\">");
        for (i, (name, v)) in parts.iter().enumerate() {
            let _ = write!(
                out,
                "<li><svg width=\"10\" height=\"10\" aria-hidden=\"true\"><rect class=\"ui-chart-s{}\" width=\"10\" height=\"10\" rx=\"2\"/></svg><span>",
                i + 1
            );
            esc_text(name, out);
            out.push_str(" <b>");
            exact(loc, *v, sp.scale, out);
            out.push_str("</b> <small>");
            share(*v, out);
            out.push_str("</small></span></li>");
        }
        out.push_str("</ul></div>");
        true
    }
}

/// Un sparkline : une courbe dans la ligne de texte, son dernier point
/// marqué.
fn sparkline(spec: &Spec, points: &[Point], out: &mut String) {
    out.push_str("<svg viewBox=\"0 0 100 24\" preserveAspectRatio=\"none\" aria-hidden=\"true\">");
    let unit = 10f64.powi(i32::from(spec.scale));
    let vals: Vec<f64> = points.iter().map(|p| p.y as f64 / unit).collect();
    if vals.is_empty() {
        out.push_str("<path class=\"ui-chart-path ui-chart-s0\" stroke-opacity=\"0.3\" d=\"M2 12H98\"/></svg>");
        return;
    }
    let mut min = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let mut max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if spec.zero {
        min = min.min(0.0);
        max = max.max(0.0);
    }
    let y = |v: f64| {
        if max > min {
            21.0 - 18.0 * (v - min) / (max - min)
        } else {
            12.0
        }
    };
    let x = |i: usize| {
        if vals.len() > 1 {
            3.0 + 94.0 * i as f64 / (vals.len() - 1) as f64
        } else {
            50.0
        }
    };
    if vals.len() > 1 {
        let mut d = String::new();
        for (i, v) in vals.iter().enumerate() {
            let _ = write!(d, "{}{} {}", if i == 0 { "M" } else { "L" }, fnum(x(i)), fnum(y(*v)));
        }
        let _ = write!(out, "<path class=\"ui-chart-path ui-chart-s0\" d=\"{d}\"/>");
    }
    let last = vals.len() - 1;
    let _ = write!(
        out,
        "<path class=\"ui-chart-dot ui-chart-s0\" d=\"M{} {}h0\"/></svg>",
        fnum(x(last)),
        fnum(y(vals[last]))
    );
}

/// Dessine un graphique : ce qui s'écrit entre sa balise et sa fermeture.
pub fn draw(spec: &Spec, points: &[Point], out: &mut String) {
    if spec.kind == ChartKind::Sparkline {
        return sparkline(spec, points, out);
    }
    let loc = spec.loc;
    let empty = |out: &mut String| {
        let _ = write!(
            out,
            "<p class=\"ui-chart-empty\">{}</p>",
            spec.labels.get(3).copied().unwrap_or("")
        );
    };
    if points.is_empty() {
        return empty(out);
    }
    // Les séries : au-delà de la huitième, le reste est regroupé.
    let other = match spec.labels.get(4).copied().unwrap_or("") {
        "" => "…".to_string(),
        l => l
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&amp;", "&"),
    };
    let (names, slots): (Vec<String>, Vec<usize>) = if spec.series.is_empty() {
        (vec![String::new()], vec![0])
    } else if spec.series.len() > SLOTS {
        let mut n: Vec<String> = spec.series[..SLOTS - 1].to_vec();
        n.push(other);
        (n, (1..=SLOTS).collect())
    } else {
        (spec.series.clone(), (1..=spec.series.len()).collect())
    };
    let ns = names.len();

    // Les colonnes : chaque valeur de l'axe, une fois. Un axe de dates ou
    // de nombres sous une courbe est continu : les colonnes sont triées et
    // placées à leur valeur.
    let numeric = |x: &X| match x {
        X::Text(_) => None,
        X::Num(n, _) => Some(*n),
        X::Day(d) => Some(i64::from(*d) * 86_400),
        X::Secs(s) => Some(*s),
    };
    let first = points.iter().find_map(|p| p.x.as_ref());
    let continuous =
        matches!(spec.kind, ChartKind::Line | ChartKind::Area) && first.is_some_and(|x| numeric(x).is_some());
    let mut index: HashMap<&X, usize> = HashMap::new();
    let mut xs: Vec<&X> = Vec::new();
    let none = X::Text(String::new());
    let mut at: Vec<usize> = Vec::with_capacity(points.len());
    for p in points {
        let x = p.x.as_ref().unwrap_or(&none);
        let n = xs.len();
        let i = *index.entry(x).or_insert(n);
        if i == n {
            xs.push(x);
        }
        at.push(i);
    }
    let mut order: Vec<usize> = (0..xs.len()).collect();
    if continuous {
        order.sort_by_key(|i| numeric(xs[*i]).unwrap_or(0));
    }
    let mut rank = vec![0usize; xs.len()];
    for (r, i) in order.iter().enumerate() {
        rank[*i] = r;
    }
    // Le grain des dates : des premiers du mois, des jours, des heures.
    let secs: Vec<i64> = xs
        .iter()
        .filter_map(|x| match x {
            X::Day(d) => Some(i64::from(*d) * 86_400),
            X::Secs(s) => Some(*s),
            _ => None,
        })
        .collect();
    let grain = if secs.iter().any(|s| s.rem_euclid(86_400) != 0) {
        Grain::Time
    } else if secs.iter().any(|s| civil_from_days(s.div_euclid(86_400)).2 != 1) {
        Grain::Day
    } else if secs.iter().any(|s| civil_from_days(s.div_euclid(86_400)).1 != 1) {
        Grain::Month
    } else {
        Grain::Year
    };
    let years = {
        let mut y = secs.iter().map(|s| civil_from_days(s.div_euclid(86_400)).0);
        let first = y.next();
        y.any(|v| Some(v) != first)
    };
    let (lo, hi) = order.iter().fold((i64::MAX, i64::MIN), |(lo, hi), i| {
        let v = numeric(xs[*i]).unwrap_or(0);
        (lo.min(v), hi.max(v))
    });
    let nc = xs.len();
    let place = |v: i64| {
        if hi > lo {
            0.012 + 0.976 * ((v as f64 - lo as f64) / (hi as f64 - lo as f64))
        } else {
            0.5
        }
    };
    let side = spec.horizontal || matches!(spec.kind, ChartKind::Pie | ChartKind::Donut);
    let cols: Vec<Col> = order
        .iter()
        .enumerate()
        .map(|(r, i)| {
            let x = xs[*i];
            let (mut short, mut full) = (String::new(), String::new());
            match x {
                X::Text(t) => {
                    full.push_str(t);
                    short = clip(t, if side { 30 } else { 16 });
                }
                X::Num(n, scale) => {
                    exact(loc, i128::from(*n), *scale, &mut full);
                    short.clone_from(&full);
                }
                X::Day(d) => {
                    loc.date(*d, &mut full);
                    short_date(
                        loc,
                        i64::from(*d) * 86_400,
                        grain,
                        years && grain != Grain::Year,
                        &mut short,
                    );
                }
                X::Secs(s) => {
                    if grain == Grain::Time {
                        loc.datetime(*s, &mut full);
                    } else {
                        loc.date(s.div_euclid(86_400) as i32, &mut full);
                    }
                    short_date(loc, *s, grain, years && grain != Grain::Year, &mut short);
                }
            }
            Col {
                pos: if continuous {
                    place(numeric(x).unwrap_or(0))
                } else {
                    (r as f64 + 0.5) / nc as f64
                },
                short,
                full,
            }
        })
        .collect();
    let mut cells: Vec<Vec<Option<i128>>> = vec![vec![None; nc]; ns];
    for (p, i) in points.iter().zip(&at) {
        let cell = &mut cells[p.series.min(ns - 1)][rank[*i]];
        *cell = Some(cell.unwrap_or(0) + i128::from(p.y));
    }
    // Graduations d'un axe continu.
    let ticks: Option<Ticks> = match first {
        _ if !continuous || hi == lo => None,
        Some(X::Num(_, scale)) => {
            let unit = 10f64.powi(i32::from(*scale));
            let s = Scale::new(lo as f64 / unit, hi as f64 / unit, 8.0, *scale, loc);
            Some(Ticks::Even(
                s.ticks()
                    .into_iter()
                    .filter(|t| *t * unit >= lo as f64 - 1e-9 && *t * unit <= hi as f64 + 1e-9)
                    .map(|t| {
                        let mut l = String::new();
                        s.label(loc, t, &mut l);
                        (place((t * unit).round() as i64), l)
                    })
                    .collect(),
            ))
        }
        _ => {
            // Du palier le plus large au plus étroit : une graduation
            // garde le libellé du premier palier qui la montre.
            let sets: Vec<Vec<(i64, String)>> = TIERS
                .iter()
                .map(|w| time_ticks(loc, lo, hi, (*w / 64.0) as usize))
                .collect();
            let mut all: Vec<(i64, String, String)> = Vec::new();
            for (t, label) in sets.iter().rev().flatten() {
                if all.iter().any(|a| a.0 == *t) {
                    continue;
                }
                let mut classes = String::new();
                for (k, set) in sets.iter().enumerate() {
                    if !set.iter().any(|x| x.0 == *t) {
                        let _ = write!(classes, " ui-chart-h{}", k + 1);
                    }
                }
                all.push((*t, label.clone(), classes));
            }
            all.sort_by_key(|a| a.0);
            Some(Ticks::Tiered(
                all.into_iter().map(|(t, l, c)| (place(t), l, c)).collect(),
            ))
        }
    };
    let d = Draw {
        spec,
        cols,
        cells,
        names,
        slots,
        ticks,
        unit: 10f64.powi(i32::from(spec.scale)),
    };
    match spec.kind {
        ChartKind::Pie | ChartKind::Donut => {
            if !d.round(out) {
                return empty(out);
            }
        }
        _ if spec.horizontal => {
            d.legend(out);
            d.horizontal(out);
        }
        _ => {
            d.legend(out);
            d.cartesian(out);
        }
    }
    d.table(out);
}

impl std::hash::Hash for X {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        match self {
            X::Text(t) => t.hash(h),
            X::Num(n, _) => n.hash(h),
            X::Day(d) => d.hash(h),
            X::Secs(s) => s.hash(h),
        }
    }
}

impl Eq for X {}

impl<'a> Render<'a> {
    pub(super) fn chart(&self, s: &'a ChartOp, vars: &mut Vec<&'a [Value]>, forms: &mut Forms, out: &mut String) {
        self.ops(&s.open, vars, forms, out);
        let tz = lingot_store::tz::current();
        let tz = tz.as_deref();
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
        let labels: Vec<&str> = texts.split('|').map(str::trim).collect();

        // Les séries : une énumération d'au plus huit valeurs garde une
        // couleur par valeur, présente ou non ; sinon, l'ordre d'arrivée.
        let mut series: Vec<String> = Vec::new();
        let mut fixed_series = false;
        if let Some((_, ColType::Enum(e))) = &s.series
            && let Some(values) = self.enums.get(usize::from(*e))
            && values.len() <= SLOTS
        {
            series.clone_from(values);
            fixed_series = true;
        }
        let mut by_name: HashMap<String, usize> = HashMap::new();
        let mut points: Vec<Point> = Vec::new();
        for row in self.rows(&s.src, vars).iter().take(s.max) {
            vars[s.var] = row;
            let Value::Int(y) = &*self.value(&s.y.0, vars) else {
                continue;
            };
            let x = match &s.x {
                None => None,
                Some((src, ty)) => {
                    let v = self.value(src, vars);
                    Some(match (&*v, ty) {
                        (Value::Int(n), ColType::Decimal(scale)) => X::Num(*n, *scale),
                        (Value::Int(n), _) => X::Num(*n, 0),
                        (Value::Date(d), _) => X::Day(*d),
                        (Value::Ts(t), _) => X::Secs(lingot_store::tz::local_secs(tz, *t)),
                        (Value::Null, _) => continue,
                        (v, ty) => {
                            let mut t = String::new();
                            lingot_store::value::write_text(v, *ty, self.enums, &mut t);
                            X::Text(t)
                        }
                    })
                }
            };
            let series_at = match &s.series {
                None => 0,
                Some((src, ty)) => {
                    let v = self.value(src, vars);
                    match &*v {
                        Value::Null => continue,
                        Value::Enum(i) if fixed_series => usize::from(*i),
                        v => {
                            let mut t = String::new();
                            lingot_store::value::write_text(v, *ty, self.enums, &mut t);
                            let n = series.len();
                            let i = *by_name.entry(t.clone()).or_insert(n);
                            if i == n {
                                series.push(t);
                            }
                            i
                        }
                    }
                }
            };
            points.push(Point {
                x,
                y: *y,
                series: series_at,
            });
        }
        let spec = Spec {
            kind: s.kind,
            horizontal: s.horizontal,
            stacked: s.stacked,
            zero: s.zero,
            size: s.size,
            scale: s.y.1,
            loc,
            labels,
            series: if s.series.is_some() { series } else { Vec::new() },
        };
        draw(&spec, &points, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingot_check::i18n::LOCALES;

    fn loc(code: &str) -> &'static Locale {
        LOCALES.iter().find(|l| l.code == code).unwrap()
    }

    fn spec(kind: ChartKind) -> Spec<'static> {
        Spec {
            kind,
            horizontal: false,
            stacked: false,
            zero: false,
            size: 1,
            scale: 0,
            loc: loc("en"),
            labels: vec!["Month", "Sales", "Data", "No data", "Other"],
            series: Vec::new(),
        }
    }

    fn pt(x: &str, y: i64) -> Point {
        Point {
            x: Some(X::Text(x.into())),
            y,
            series: 0,
        }
    }

    fn html(spec: &Spec, points: &[Point]) -> String {
        let mut out = String::new();
        draw(spec, points, &mut out);
        // Jamais de script, de style en ligne ni d'adresse.
        for bad in ["<script", "style=", "href=", "javascript:", "onload", "<foreignObject"] {
            assert!(!out.contains(bad), "{bad} in {out}");
        }
        out
    }

    /// Les libellés de l'axe des valeurs, dans l'ordre.
    fn axis(out: &str) -> Vec<String> {
        let from = out.find("ui-chart-axis").unwrap();
        let part = &out[from..from + out[from..].find("</svg>").unwrap()];
        part.split("<text ")
            .skip(1)
            .map(|t| t[t.find('>').unwrap() + 1..t.find("</text>").unwrap()].to_string())
            .collect()
    }

    #[test]
    fn the_axis_has_round_ticks() {
        let s = spec(ChartKind::Bar);
        assert_eq!(
            axis(&html(&s, &[pt("a", 7), pt("b", 43)])),
            ["0", "10", "20", "30", "40", "50"]
        );
        assert_eq!(
            axis(&html(&s, &[pt("a", 1_234), pt("b", 7_900)])),
            ["0", "2,000", "4,000", "6,000", "8,000"]
        );
        // À partir de 10 000, abrégé ; un seul style par axe.
        assert_eq!(
            axis(&html(&s, &[pt("a", 18_000), pt("b", 44_200)])),
            ["0", "10K", "20K", "30K", "40K", "50K"]
        );
        assert_eq!(
            axis(&html(&s, &[pt("a", 812_000_000_000), pt("b", 2_715_000_000_000)])),
            ["0", "1T", "2T", "3T"]
        );
        // Une valeur entière ne reçoit pas de demi-graduation.
        assert_eq!(axis(&html(&s, &[pt("a", 1), pt("b", 2)])), ["0", "1", "2"]);
        // Négatif : zéro reste une graduation, et la ligne de base.
        let neg = html(&s, &[pt("a", -30), pt("b", 45)]);
        assert_eq!(axis(&neg), ["-40", "-20", "0", "20", "40", "60"]);
        assert_eq!(neg.matches("ui-chart-base").count(), 1);
        // De très petits nombres : les décimales du pas.
        let mut small = spec(ChartKind::Line);
        small.scale = 6;
        assert_eq!(
            axis(&html(&small, &[pt("a", 12), pt("b", 23)])),
            ["0.000010", "0.000015", "0.000020", "0.000025"]
        );
        // En français : l'espace des milliers, la virgule, le suffixe.
        let mut fr = spec(ChartKind::Bar);
        fr.loc = loc("fr");
        fr.scale = 2;
        let out = html(&fr, &[pt("a", 1_250_050), pt("b", 4_999_900)]);
        assert_eq!(axis(&out)[1], "10\u{a0}k");
        assert!(
            out.contains("a: 12\u{202f}500,50</title>") || out.contains("a: 12\u{a0}500,50</title>"),
            "{out}"
        );
    }

    #[test]
    fn one_value_and_no_value_are_drawn() {
        let s = spec(ChartKind::Bar);
        let empty = html(&s, &[]);
        assert_eq!(empty, "<p class=\"ui-chart-empty\">No data</p>");
        let one = html(&s, &[pt("Only", 42)]);
        assert_eq!(axis(&one), ["0", "10", "20", "30", "40", "50"]);
        assert_eq!(one.matches("<rect").count(), 1);
        assert!(one.contains("<title>Only: 42</title>"));
        // Une valeur nulle seule : une échelle, pas une division par zéro.
        let zero = html(&s, &[pt("Only", 0)]);
        assert_eq!(axis(&zero), ["0", "1"]);
        assert!(!zero.contains("NaN") && !zero.contains("inf"));
        // Une courbe d'un point : le point, sans trait.
        let line = html(&spec(ChartKind::Line), &[pt("Only", 42)]);
        assert_eq!(line.matches("ui-chart-dot").count(), 1);
        assert!(!line.contains("ui-chart-path"));
        // Un camembert sans part positive est vide.
        assert!(html(&spec(ChartKind::Pie), &[pt("a", 0), pt("b", -3)]).contains("ui-chart-empty"));
        let whole = html(&spec(ChartKind::Donut), &[pt("a", 5)]);
        assert!(whole.contains("fill-rule=\"evenodd\"") && whole.contains("100%"));
        // Un sparkline vide, d'un point, de deux.
        let sp = spec(ChartKind::Sparkline);
        assert!(html(&sp, &[]).contains("stroke-opacity"));
        assert!(!html(&sp, &[pt("", 1)]).contains("ui-chart-path"));
        assert!(html(&sp, &[pt("", 1), pt("", 3)]).contains("ui-chart-path"));
    }

    #[test]
    fn every_text_from_the_data_is_escaped() {
        let evil = "<script>alert(1)</script>&\"'";
        for kind in [
            ChartKind::Bar,
            ChartKind::Line,
            ChartKind::Area,
            ChartKind::Pie,
            ChartKind::Donut,
        ] {
            for horizontal in [false, true] {
                let mut s = spec(kind);
                s.horizontal = horizontal && kind == ChartKind::Bar;
                let pie = matches!(kind, ChartKind::Pie | ChartKind::Donut);
                if !pie {
                    s.series = vec![evil.to_string(), "b".into()];
                }
                let pts = [
                    Point {
                        x: Some(X::Text(evil.into())),
                        y: 3,
                        series: 0,
                    },
                    Point {
                        x: Some(X::Text("ok".into())),
                        y: 4,
                        series: usize::from(!pie),
                    },
                ];
                let out = html(&s, &pts);
                assert!(!out.contains("<script"), "{out}");
                assert!(
                    out.contains("&lt;script&gt;alert(1)&lt;/script&gt;&amp;"),
                    "{kind:?} {out}"
                );
                // Balises équilibrées : rien n'a fermé un élément.
                assert_eq!(out.matches("<svg").count(), out.matches("</svg>").count());
                assert_eq!(out.matches("<title>").count(), out.matches("</title>").count());
            }
        }
    }

    #[test]
    fn series_have_a_legend_a_color_each_and_fold_past_eight() {
        let mut s = spec(ChartKind::Bar);
        s.stacked = true;
        s.series = (1..=11).map(|i| format!("S{i}")).collect();
        let pts: Vec<Point> = (0..11)
            .map(|i| Point {
                x: Some(X::Text("a".into())),
                y: 10,
                series: i,
            })
            .collect();
        let out = html(&s, &pts);
        assert_eq!(out.matches("<li>").count(), 8);
        assert!(out.contains("Other</li>") && !out.contains("S8") && !out.contains("ui-chart-s9"));
        // Le reste est sommé : quatre séries de 10.
        assert!(out.contains("<title>Other · a: 40</title>"), "{out}");
        // Une pile : l'échelle couvre la somme.
        assert_eq!(axis(&out).last().unwrap(), "125");
        // Même axe et même série : sommés. Série sans point : hors légende.
        let mut two = spec(ChartKind::Bar);
        two.series = vec!["A".into(), "B".into(), "C".into()];
        let out = html(
            &two,
            &[
                Point {
                    x: Some(X::Text("a".into())),
                    y: 1,
                    series: 0,
                },
                Point {
                    x: Some(X::Text("a".into())),
                    y: 2,
                    series: 0,
                },
                Point {
                    x: Some(X::Text("a".into())),
                    y: 5,
                    series: 2,
                },
            ],
        );
        assert!(out.contains("<title>A · a: 3</title>"));
        assert_eq!(out.matches("<li>").count(), 2);
        // La couleur suit la série, pas son rang parmi les présentes.
        assert!(out.contains("ui-chart-s3") && !out.contains("ui-chart-s2"));
        // Une seule série : la couleur du thème, pas de légende.
        let single = html(&spec(ChartKind::Bar), &[pt("a", 1)]);
        assert!(single.contains("ui-chart-s0") && !single.contains("ui-chart-legend"));
    }

    #[test]
    fn the_table_carries_every_value() {
        let mut s = spec(ChartKind::Line);
        s.series = vec!["North".into(), "South".into()];
        s.scale = 2;
        let pts = [
            Point {
                x: Some(X::Day(20_454)),
                y: 123_456,
                series: 0,
            },
            Point {
                x: Some(X::Day(20_454)),
                y: -50,
                series: 1,
            },
            Point {
                x: Some(X::Day(20_485)),
                y: 99,
                series: 0,
            },
        ];
        let out = html(&s, &pts);
        let table = &out[out.find("<details").unwrap()..];
        assert!(table.starts_with("<details class=\"ui-chart-data\"><summary>Data</summary>"));
        assert!(table.contains("<caption>Sales</caption>"));
        assert!(table.contains("<th scope=\"col\">Month</th><th scope=\"col\">North</th><th scope=\"col\">South</th>"));
        assert!(
            table.contains("<th scope=\"row\">January 1, 2026</th><td>1,234.56</td><td>-0.50</td>"),
            "{table}"
        );
        assert!(
            table.contains("<th scope=\"row\">February 1, 2026</th><td>0.99</td><td></td>"),
            "{table}"
        );
        // Le dessin est masqué aux lecteurs d'écran, la table non.
        assert!(out.contains("<svg class=\"ui-chart-plot\" height=\"260\" aria-hidden=\"true\">"));
        assert!(!table.contains("aria-hidden"));
    }

    #[test]
    fn dates_make_a_continuous_axis_with_round_labels() {
        // Trois mois de jours : des graduations à la semaine, ou au mois quand
        // la place manque.
        let s = spec(ChartKind::Line);
        let pts: Vec<Point> = (0..90)
            .map(|d| Point {
                x: Some(X::Day(20_454 + d)),
                y: i64::from(d),
                series: 0,
            })
            .collect();
        let out = html(&s, &pts);
        for label in [">Jan 1<", ">Feb<", ">Mar 12<"] {
            assert!(out.contains(label), "{label} in {out}");
        }
        // Au-delà de trente points : visibles au survol seulement.
        assert_eq!(out.matches("ui-chart-dot ui-chart-hit").count(), 90);
        // Des dates en désordre sont rangées ; un trou reste un trou sur l'axe.
        let gap = html(
            &s,
            &[
                Point {
                    x: Some(X::Day(20_484)),
                    y: 3,
                    series: 0,
                },
                Point {
                    x: Some(X::Day(20_454)),
                    y: 1,
                    series: 0,
                },
                Point {
                    x: Some(X::Day(20_455)),
                    y: 2,
                    series: 0,
                },
            ],
        );
        let d = &gap[gap.find("d=\"M").unwrap()..];
        let xs: Vec<f64> = d[3..d.find("\"/>").unwrap()]
            .split(['M', 'L'])
            .filter(|p| !p.is_empty())
            .map(|p| p.split(' ').next().unwrap().parse().unwrap())
            .collect();
        assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
        assert!(xs[1] - xs[0] < (xs[2] - xs[1]) / 10.0, "{xs:?}");
        // Des heures : l'heure, et le jour à minuit.
        let hours: Vec<Point> = (0..48)
            .map(|h| Point {
                x: Some(X::Secs(20_454 * 86_400 + h * 3_600)),
                y: h,
                series: 0,
            })
            .collect();
        let out = html(&s, &hours);
        assert!(
            out.contains(">Jan 1<") && out.contains(">12:00 PM<") && out.contains(">Jan 2<"),
            "{out}"
        );
        // Sous des barres, les dates sont des catégories, au mois.
        let bars: Vec<Point> = (0..3)
            .map(|m| Point {
                x: Some(X::Day(days_from_civil(2026, m + 1, 1) as i32)),
                y: 1,
                series: 0,
            })
            .collect();
        let out = html(&spec(ChartKind::Bar), &bars);
        assert!(out.contains(">Jan<") && out.contains(">Mar<"), "{out}");
        let mut fr = spec(ChartKind::Bar);
        fr.loc = loc("fr");
        let bars: Vec<Point> = (5..7)
            .map(|m| Point {
                x: Some(X::Day(days_from_civil(2026, m + 1, 1) as i32)),
                y: 1,
                series: 0,
            })
            .collect();
        let out = html(&fr, &bars);
        assert!(out.contains(">juin<") && out.contains(">juil.<"), "{out}");
    }

    #[test]
    fn labels_that_would_overlap_are_hidden_by_width() {
        // Douze libellés de trois lettres : tous écrits, certains masqués
        // aux petites largeurs, aucun à la plus grande.
        let s = spec(ChartKind::Bar);
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let pts: Vec<Point> = months.iter().map(|m| pt(m, 1)).collect();
        let out = html(&s, &pts);
        assert_eq!(out.matches("class=\"ui-chart-x").count(), 12);
        assert!(out.contains("<text class=\"ui-chart-x\" x=\"4.17%\""), "{out}");
        assert!(out.contains("class=\"ui-chart-x ui-chart-h1 ui-chart-h2\""), "{out}");
        assert!(!out.contains("ui-chart-h4"));
        // Deux cents longs libellés : la plupart ne sont pas écrits du tout.
        let many: Vec<Point> = (0..200).map(|i| pt(&format!("Category number {i}"), 1)).collect();
        let out = html(&s, &many);
        let n = out.matches("class=\"ui-chart-x").count();
        assert!((5..=20).contains(&n), "{n}");
        // Un long libellé est coupé sur l'axe, entier dans l'infobulle.
        assert!(out.contains(">Category number…<") && out.contains("<title>Category number 199: 1</title>"));
    }

    #[test]
    fn horizontal_bars_say_their_value_and_handle_negatives() {
        let mut s = spec(ChartKind::Bar);
        s.horizontal = true;
        let out = html(&s, &[pt("Up", 30), pt("Down", -10)]);
        assert!(out.contains("<text class=\"ui-chart-value\" x=\"100%\" y=\"13\">30</text>"));
        assert!(out.contains(">-10</text>"));
        // La ligne de zéro, et la barre négative à sa gauche.
        assert!(out.contains("ui-chart-base"));
        assert!(out.contains("x=\"0%\" y=\"62\" width=\"25%\""), "{out}");
        assert!(out.contains("x=\"25%\" y=\"20\" width=\"75%\""), "{out}");
    }

    /// Le temps de rendu, relevé pour `docs/08-decisions.md` : affiché par
    /// `cargo test -p lingot-web --release chart_render_time -- --nocapture`.
    #[test]
    fn chart_render_time() {
        let mut s = spec(ChartKind::Line);
        s.series = vec!["A".into(), "B".into()];
        s.scale = 2;
        for n in [10usize, 100, 1_000] {
            let pts: Vec<Point> = (0..n)
                .map(|i| Point {
                    x: Some(X::Day(20_000 + (i / 2) as i32)),
                    y: (i as i64 * 7919) % 100_000,
                    series: i % 2,
                })
                .collect();
            let rounds = 200;
            let start = std::time::Instant::now();
            let mut last = String::new();
            for _ in 0..rounds {
                let mut out = String::new();
                draw(&s, &pts, &mut out);
                last = out;
            }
            let each = start.elapsed() / rounds;
            // Un flux deflate et les 18 octets de l'enveloppe gzip.
            let gzip = miniz_oxide::deflate::compress_to_vec(last.as_bytes(), 6).len() + 18;
            eprintln!(
                "chart line, {n} points: {each:?} per render, {} B of HTML ({gzip} B gzip)",
                last.len()
            );
            // Garde-fou large (version de débogage comprise) : linéaire.
            assert!(each.as_millis() < 250, "{n} points took {each:?}");
        }
    }
}
