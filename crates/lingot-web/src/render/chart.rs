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
/// Au-delà, les barres n'ont plus de filet entre elles sous 40 rem.
const DENSE: usize = 24;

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
    /// `null` (rapport n° 69, A-M2) : une catégorie à part, jamais une
    /// ligne retirée.
    Null,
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
    /// Lignes dessinées et lignes rendues par la vue, si le graphique a
    /// coupé (rapport n° 69, A-m1) : la table des données le dit.
    pub cut: Option<(usize, usize)>,
}

/// Une colonne de la table : une valeur de l'axe.
struct Col {
    /// Sa place sur l'axe, de 0 à 1.
    pos: f64,
    /// Hors du dessin : un `data-x` `null` sur un axe continu, qui n'a pas
    /// de place ; la table des données le porte.
    off: bool,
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
/// Une somme de mille `i64` dépasse un `i64` : elle est écrite entière
/// (rapport n° 69, A-m5), jamais saturée.
fn exact(loc: &Locale, v: i128, scale: u8, out: &mut String) {
    loc.wide(v, scale, out);
}

/// Un texte venu des données peut changer de sens d'écriture (arabe,
/// hébreu, U+202E...) : il est isolé, pour ne pas réordonner les chiffres
/// qui le suivent (rapport n° 69, A-m4).
fn turns(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c, '\u{590}'..='\u{8ff}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
    })
}

/// Dans le HTML (légende, table).
fn html_text(s: &str, out: &mut String) {
    if turns(s) {
        out.push_str("<bdi>");
        esc_text(s, out);
        out.push_str("</bdi>");
    } else {
        esc_text(s, out);
    }
}

/// Dans le SVG (`<text>`, `<title>`), où `<bdi>` n'existe pas : les
/// caractères d'isolement U+2068 et U+2069.
fn svg_text(s: &str, out: &mut String) {
    if turns(s) {
        out.push('\u{2068}');
        esc_text(s, out);
        out.push('\u{2069}');
    } else {
        esc_text(s, out);
    }
}

/// Un texte des données sans caractère de contrôle (C0, C1, U+007F) : une
/// tabulation ou un saut de ligne devient une espace.
pub fn clean(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\t' | '\n' | '\r' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Un texte de `data-chart-labels` (déjà échappé), rendu à son écriture
/// brute pour servir de nom à une série ou à une part.
fn plain(label: &str) -> String {
    label
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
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
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        return s.to_string();
    }
    // Pas au milieu d'une séquence (emoji à liaisons, accent combiné).
    let glued = |c: char| matches!(c, '\u{200d}' | '\u{300}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}');
    let mut k = n - 1;
    while k > 0 && (glued(chars[k]) || chars[k - 1] == '\u{200d}') {
        k -= 1;
    }
    if k == 0 {
        k = n - 1;
    }
    let mut out: String = chars[..k].iter().collect();
    out.push('…');
    out
}

/// Paliers où le libellé de rang `i` ne tient pas (`true` : masqué). `n`
/// libellés de `chars` caractères au plus, répartis sur la largeur.
fn hidden(i: usize, n: usize, chars: usize) -> [bool; 4] {
    let w = chars as f64 * CHAR + 14.0;
    let mut out = [false; 4];
    for (t, width) in TIERS.iter().enumerate() {
        let stride = ((n as f64 * w) / width).ceil().max(1.0) as usize;
        out[t] = !i.is_multiple_of(stride);
    }
    out
}

/// L'ancrage d'un libellé de l'axe.
#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    Start,
    Mid,
    End,
}

/// Graduations d'un axe continu.
enum Ticks {
    /// Des nombres à pas constant : (place, libellé) ; ceux qui ne tiennent
    /// pas se masquent un sur deux, un sur trois...
    Even(Vec<(f64, String)>),
    /// Des dates : chaque palier de largeur a ses graduations rondes, dans
    /// un seul style ; (place, libellé, paliers où elle n'en est pas).
    Tiered(Vec<(f64, String, [bool; 4])>),
}
/// Une série regroupée : son nom et ses valeurs exactes (rang de la
/// colonne, somme).
type Folded = (String, Vec<(usize, i128)>);
/// Un sommet d'une courbe : rang de la colonne, abscisse, les deux bornes
/// de la valeur (d'où elle part, où elle arrive), valeur exacte.
type Vertex = (usize, f64, f64, f64, i128);

struct Draw<'a> {
    spec: &'a Spec<'a>,
    cols: Vec<Col>,
    /// Somme par série et par colonne ; `None` : aucun point.
    cells: Vec<Vec<Option<i128>>>,
    /// Noms des séries dessinées (le reste regroupé), et leur couleur.
    names: Vec<String>,
    slots: Vec<usize>,
    /// Au-delà de huit séries : chaque série et ses valeurs exactes (rang de
    /// la colonne, somme), pour la table des données.
    folded: Option<Vec<Folded>>,
    /// Axe continu (dates ou nombres sous une courbe).
    continuous: bool,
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
            svg_text(&self.names[s], out);
            out.push_str(" · ");
        }
        if !self.cols[c].full.is_empty() {
            svg_text(&self.cols[c].full, out);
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
            html_text(name, out);
            out.push_str("</li>");
        }
        out.push_str("</ul>");
    }

    /// La table des données : l'alternative au dessin. Elle porte chaque
    /// valeur exacte : au-delà de huit séries, celles que le dessin regroupe
    /// y sont écrites une à une, par groupes de lignes.
    fn table(&self, out: &mut String) {
        let loc = self.spec.loc;
        let _ = write!(out, "<details class=\"ui-chart-data\"><summary>{}", self.label(2));
        if let Some((drawn, all)) = self.spec.cut {
            out.push_str(" (");
            loc.int(drawn as i64, out);
            out.push_str(" / ");
            loc.int(all as i64, out);
            out.push(')');
        }
        out.push_str("</summary><div><table>");
        let many = !self.spec.series.is_empty();
        if many {
            let _ = write!(out, "<caption>{}</caption>", self.label(1));
        }
        let _ = write!(out, "<thead><tr><th scope=\"col\">{}</th>", self.label(0));
        if let Some(all) = &self.folded {
            let _ = write!(out, "<th scope=\"col\">{}</th></tr></thead>", self.label(1));
            for (name, values) in all {
                out.push_str("<tbody><tr><th colspan=\"2\" scope=\"rowgroup\">");
                html_text(name, out);
                out.push_str("</th></tr>");
                for (c, v) in values {
                    out.push_str("<tr><th scope=\"row\">");
                    html_text(&self.cols[*c].full, out);
                    out.push_str("</th><td>");
                    exact(loc, *v, self.spec.scale, out);
                    out.push_str("</td></tr>");
                }
                out.push_str("</tbody>");
            }
            out.push_str("</table></div></details>");
            return;
        }
        let live: Vec<usize> = (0..self.names.len())
            .filter(|s| self.cells[*s].iter().any(Option::is_some))
            .collect();
        if many {
            for s in &live {
                out.push_str("<th scope=\"col\">");
                html_text(&self.names[*s], out);
                out.push_str("</th>");
            }
        } else {
            let _ = write!(out, "<th scope=\"col\">{}</th>", self.label(1));
        }
        out.push_str("</tr></thead><tbody>");
        for (c, col) in self.cols.iter().enumerate() {
            out.push_str("<tr><th scope=\"row\">");
            html_text(&col.full, out);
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

    /// Les libellés de l'axe horizontal, à la hauteur `y`. `left` : la
    /// largeur de l'axe des valeurs, à gauche du tracé, où le premier
    /// libellé peut s'étendre.
    fn x_labels(&self, y: f64, left: f64, out: &mut String) {
        // (place, libellé, paliers où il est masqué, ancrage).
        let mut all: Vec<(f64, &str, [bool; 4], Anchor)> = Vec::new();
        let edge = |pos: f64| {
            if pos < 0.04 {
                Anchor::Start
            } else if pos > 0.96 {
                Anchor::End
            } else {
                Anchor::Mid
            }
        };
        match &self.ticks {
            Some(Ticks::Tiered(ticks)) => {
                all.extend(
                    ticks
                        .iter()
                        .map(|(pos, label, hide)| (*pos, label.as_str(), *hide, edge(*pos))),
                );
            }
            Some(Ticks::Even(ticks)) => {
                let chars = ticks.iter().map(|t| t.1.chars().count()).max().unwrap_or(1);
                for (i, (pos, label)) in ticks.iter().enumerate() {
                    all.push((*pos, label, hidden(i, ticks.len(), chars), edge(*pos)));
                }
            }
            None => {
                // Des catégories : un libellé est sous sa marque ; là où il
                // sortirait du tracé (rapport n° 69, A-m6), il s'écrit à
                // son bord. Les deux écritures ne se montrent jamais au même
                // palier.
                let chars = self.cols.iter().map(|c| c.short.chars().count()).max().unwrap_or(1);
                for (i, col) in self.cols.iter().enumerate() {
                    let stride = hidden(i, self.cols.len(), chars);
                    let w = col.short.chars().count() as f64 * CHAR;
                    let mut fits = [true; 4];
                    let mut out_left = false;
                    for (t, width) in TIERS.iter().enumerate() {
                        let at = col.pos * width;
                        if at - w / 2.0 < 2.0 - left {
                            fits[t] = false;
                            out_left = true;
                        } else if at + w / 2.0 > width + 2.0 {
                            fits[t] = false;
                        }
                    }
                    let mid: [bool; 4] = std::array::from_fn(|t| stride[t] || !fits[t]);
                    let side: [bool; 4] = std::array::from_fn(|t| stride[t] || fits[t]);
                    all.push((col.pos, &col.short, mid, Anchor::Mid));
                    if out_left {
                        all.push((0.0, &col.short, side, Anchor::Start));
                    } else {
                        all.push((1.0, &col.short, side, Anchor::End));
                    }
                }
            }
        }
        // Garde géométrique : à chaque palier, un libellé qui toucherait le
        // précédent encore montré est masqué (un libellé ancré à un bord
        // s'étend d'un seul côté).
        for (t, width) in TIERS.iter().enumerate() {
            let mut right = f64::NEG_INFINITY;
            for (pos, label, hide, anchor) in all.iter_mut() {
                if hide[t] {
                    continue;
                }
                let w = label.chars().count() as f64 * CHAR;
                let at = *pos * width;
                let from = match anchor {
                    Anchor::Start => at,
                    Anchor::Mid => at - w / 2.0,
                    Anchor::End => at - w,
                };
                if from < right + 8.0 {
                    hide[t] = true;
                } else {
                    right = from + w;
                }
            }
        }
        for (pos, label, hide, anchor) in &all {
            // Masqué à tous les paliers : pas écrit.
            if hide.iter().all(|h| *h) {
                continue;
            }
            let _ = write!(
                out,
                "<text class=\"ui-chart-x{}",
                match anchor {
                    Anchor::Start => " ui-chart-x-start",
                    Anchor::Mid => "",
                    Anchor::End => " ui-chart-x-end",
                }
            );
            for (t, h) in hide.iter().enumerate() {
                if *h {
                    let _ = write!(out, " ui-chart-h{}", t + 1);
                }
            }
            let _ = write!(out, "\" x=\"{}\" y=\"{}\">", pct(*pos), fnum(y));
            svg_text(label, out);
            out.push_str("</text>");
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
        for c in (0..nc).filter(|c| !self.cols[*c].off) {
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
        if sp.kind != ChartKind::Line || sp.zero || min > max {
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
        // Beaucoup de barres : sans filet entre elles, qui les délaverait
        // sur un écran étroit (rapport n° 69, A-m14).
        let dense = if bars && nc > DENSE { " ui-chart-dense" } else { "" };
        let _ = write!(
            out,
            "</svg><svg class=\"ui-chart-plot{dense}\" height=\"{height}\" aria-hidden=\"true\">"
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
                let pts: Vec<Vertex> = tops[s]
                    .iter()
                    .enumerate()
                    .filter(|(c, _)| !self.cols[*c].off)
                    .filter_map(|(c, t)| t.map(|(from, to, raw)| (c, self.cols[c].pos * W, from, to, raw)))
                    .collect();
                if pts.is_empty() {
                    continue;
                }
                // Sur un axe de catégories, une catégorie sans point coupe
                // le tracé (rapport n° 69, A-m9) : relier ses voisines
                // montrerait une valeur qui n'existe pas. Sur un axe
                // continu, une série a ses propres instants : ils se
                // relient. Une aire empilée compte zéro.
                let mut runs: Vec<&[Vertex]> = Vec::new();
                let mut from = 0;
                for k in 1..=pts.len() {
                    if k == pts.len() || (!self.continuous && !stacked && pts[k].0 != pts[k - 1].0 + 1) {
                        runs.push(&pts[from..k]);
                        from = k;
                    }
                }
                for run in runs {
                    let mut d = String::new();
                    for (k, p) in run.iter().enumerate() {
                        let _ = write!(d, "{}{} {}", if k == 0 { "M" } else { "L" }, fnum(p.1), fnum(py(p.3)));
                    }
                    if sp.kind == ChartKind::Area && run.len() > 1 {
                        let mut f = d.clone();
                        for p in run.iter().rev() {
                            let _ = write!(f, "L{} {}", fnum(p.1), fnum(py(p.2)));
                        }
                        let _ = write!(out, "<path class=\"ui-chart-fill ui-chart-s{slot}\" d=\"{f}Z\"/>");
                    }
                    if run.len() > 1 {
                        let _ = write!(out, "<path class=\"ui-chart-path ui-chart-s{slot}\" d=\"{d}\"/>");
                    }
                    // Un point seul reste montré : rien d'autre ne le dit.
                    let hit = if (shown > DOTS || sp.kind == ChartKind::Area) && run.len() > 1 {
                        " ui-chart-hit"
                    } else {
                        ""
                    };
                    for p in run {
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
        }
        // La ligne de base par-dessus les formes : le contour des barres
        // ne la coupe pas.
        let _ = write!(
            out,
            "</svg><line class=\"ui-chart-base\" x1=\"0\" x2=\"100%\" y1=\"{0}\" y2=\"{0}\"/>",
            fnum(py(base))
        );
        self.x_labels(top + plot_h + 18.0, axis_w, out);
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
            // Le libellé et la valeur partagent une ligne : devant une très
            // longue valeur, le libellé se coupe plus court, pour tenir à
            // côté d'elle sur un écran étroit (rapport n° 69, A-m6).
            let mut value = String::new();
            let mut room = usize::MAX;
            if !grouped {
                let total: i128 = (0..ns).filter_map(|s| self.cells[s][c]).sum();
                exact(loc, total, sp.scale, &mut value);
                let taken = value.chars().count() as f64 * 7.3 + 12.0;
                room = (((TIERS[0] + 50.0 - taken) / CHAR) as usize).max(6);
            }
            let _ = write!(out, "<text class=\"ui-chart-label\" x=\"0\" y=\"{}\">", fnum(y + 13.0));
            svg_text(&clip(&self.cols[c].short, room), out);
            out.push_str("</text>");
            if !grouped {
                let _ = write!(
                    out,
                    "<text class=\"ui-chart-value\" x=\"100%\" y=\"{}\">{value}</text>",
                    fnum(y + 13.0)
                );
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
            // Le reste regroupe les plus petites parts (rapport n° 69,
            // A-m3), dans l'ordre de la vue pour celles qui restent.
            let mut by_size: Vec<usize> = (0..parts.len()).collect();
            by_size.sort_by(|a, b| parts[*b].1.cmp(&parts[*a].1).then(a.cmp(b)));
            let mut kept = by_size[..SLOTS - 1].to_vec();
            kept.sort_unstable();
            let all: i128 = parts.iter().map(|p| p.1).sum();
            let mut top: Vec<(String, i128)> = kept.iter().map(|i| parts[*i].clone()).collect();
            let rest = all - top.iter().map(|p| p.1).sum::<i128>();
            let other = match self.label(4) {
                "" => "…".to_string(),
                l => plain(l),
            };
            top.push((other, rest));
            parts = top;
        }
        let total: i128 = parts.iter().map(|p| p.1).sum();
        let donut = sp.kind == ChartKind::Donut;
        let (r, inner) = (48.0f64, 30.0f64);
        out.push_str("<div class=\"ui-chart-round\"><svg viewBox=\"-50 -50 100 100\" aria-hidden=\"true\"><g class=\"ui-chart-slices\">");
        // Jamais « 0 % » pour une part qui existe ni « 100 % » pour une
        // part qui n'est pas tout (rapport n° 69, A-m8).
        let share = |v: i128, out: &mut String| {
            let p = v as f64 * 100.0 / total as f64;
            let mut n = String::new();
            fixed(loc, p, usize::from(p < 10.0 && p.fract() > 0.05), &mut n);
            if p < 0.1 {
                out.push_str("&lt;");
                fixed(loc, 0.1, 1, out);
            } else if v < total && n == "100" {
                out.push_str("&gt;99");
            } else {
                out.push_str(&n);
            }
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
            svg_text(name, out);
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
                "<li><svg width=\"10\" height=\"10\" aria-hidden=\"true\"><rect class=\"ui-chart-s{}\" width=\"10\" height=\"10\" rx=\"2\"/></svg><bdi>",
                i + 1
            );
            esc_text(name, out);
            out.push_str("</bdi> <b>");
            exact(loc, *v, sp.scale, out);
            out.push_str("</b> <small>");
            share(*v, out);
            out.push_str("</small></li>");
        }
        out.push_str("</ul></div>");
        true
    }
}

/// Le nom d'une valeur `null` de `data-x` ou de `data-series` : le sixième
/// texte de `data-chart-labels`, sinon un tiret.
fn no_value(labels: &[&str]) -> String {
    match labels.get(5).copied().unwrap_or("") {
        "" => "—".to_string(),
        l => plain(l),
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
    // Les séries : au-delà de la huitième, les plus petites (par la somme
    // de leurs valeurs absolues) sont regroupées ; celles qui restent
    // gardent l'ordre de la vue (rapport n° 69, A-m3).
    let other = match spec.labels.get(4).copied().unwrap_or("") {
        "" => "…".to_string(),
        l => plain(l),
    };
    // Le rang dessiné de chaque série.
    let mut drawn_as: Vec<usize> = (0..spec.series.len().max(1)).collect();
    let (names, slots): (Vec<String>, Vec<usize>) = if spec.series.is_empty() {
        (vec![String::new()], vec![0])
    } else if spec.series.len() > SLOTS {
        let mut weight = vec![0u128; spec.series.len()];
        for p in points {
            if let Some(w) = weight.get_mut(p.series) {
                *w += u128::from(p.y.unsigned_abs());
            }
        }
        let mut by_size: Vec<usize> = (0..weight.len()).collect();
        by_size.sort_by(|a, b| weight[*b].cmp(&weight[*a]).then(a.cmp(b)));
        let mut kept = by_size[..SLOTS - 1].to_vec();
        kept.sort_unstable();
        drawn_as = vec![SLOTS - 1; weight.len()];
        let mut n: Vec<String> = Vec::with_capacity(SLOTS);
        for (k, i) in kept.iter().enumerate() {
            drawn_as[*i] = k;
            n.push(spec.series[*i].clone());
        }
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
        X::Text(_) | X::Null => None,
        X::Num(n, _) => Some(*n),
        X::Day(d) => Some(i64::from(*d) * 86_400),
        X::Secs(s) => Some(*s),
    };
    let first = points.iter().find_map(|p| p.x.as_ref().filter(|x| **x != X::Null));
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
        // Un `data-x` `null` n'a pas de place sur un axe continu : il est
        // la dernière colonne, hors du dessin, dans la table.
        order.sort_by_key(|i| (*xs[*i] == X::Null, numeric(xs[*i]).unwrap_or(0)));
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
    let (lo, hi) = order
        .iter()
        .filter(|i| *xs[**i] != X::Null)
        .fold((i64::MAX, i64::MIN), |(lo, hi), i| {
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
    let most = if side { 30 } else { 16 };
    let no_value = no_value(&spec.labels);
    let cols: Vec<Col> = order
        .iter()
        .enumerate()
        .map(|(r, i)| {
            let x = xs[*i];
            let (mut short, mut full) = (String::new(), String::new());
            match x {
                X::Text(t) => {
                    full.push_str(t);
                    short = clip(t, most);
                }
                X::Null => {
                    full.push_str(&no_value);
                    short = clip(&no_value, most);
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
            // Un nombre ou une date longs se coupent comme un texte
            // (rapport n° 69, A-m6) : l'infobulle et la table les écrivent
            // entiers.
            let short = clip(&short, most);
            Col {
                pos: if continuous {
                    place(numeric(x).unwrap_or(0))
                } else {
                    (r as f64 + 0.5) / nc as f64
                },
                off: continuous && *x == X::Null,
                short,
                full,
            }
        })
        .collect();
    let mut cells: Vec<Vec<Option<i128>>> = vec![vec![None; nc]; ns];
    for (p, i) in points.iter().zip(&at) {
        let s = drawn_as.get(p.series).copied().unwrap_or(ns - 1);
        let cell = &mut cells[s.min(ns - 1)][rank[*i]];
        *cell = Some(cell.unwrap_or(0) + i128::from(p.y));
    }
    // Au-delà de huit séries, la table garde chaque série : ses sommes par
    // colonne, dans l'ordre de l'axe (rapport n° 69, A-m2). Une liste par
    // point, pas une grille : mille séries de mille valeurs d'axe ne font
    // pas un million de cellules.
    let folded = (spec.series.len() > SLOTS).then(|| {
        let mut sums: HashMap<(usize, usize), i128> = HashMap::new();
        for (p, i) in points.iter().zip(&at) {
            *sums.entry((p.series, rank[*i])).or_insert(0) += i128::from(p.y);
        }
        let mut flat: Vec<((usize, usize), i128)> = sums.into_iter().collect();
        flat.sort_unstable_by_key(|f| f.0);
        let mut all: Vec<(String, Vec<(usize, i128)>)> = Vec::new();
        let mut last = usize::MAX;
        for ((s, c), v) in flat {
            if s != last {
                all.push((spec.series.get(s).cloned().unwrap_or_default(), Vec::new()));
                last = s;
            }
            if let Some(a) = all.last_mut() {
                a.1.push((c, v));
            }
        }
        all
    });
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
            // Chaque palier a ses graduations, dans un seul style : une
            // même date écrite de deux façons (« Oct » au mois, « Oct 1 »
            // à la semaine) fait deux libellés, chacun à ses paliers
            // (rapport n° 69, A-m14).
            let sets: Vec<Vec<(i64, String)>> = TIERS
                .iter()
                .map(|w| time_ticks(loc, lo, hi, (*w / 64.0) as usize))
                .collect();
            let mut all: Vec<(i64, String, [bool; 4])> = Vec::new();
            for (k, set) in sets.iter().enumerate() {
                for (t, label) in set {
                    match all.iter_mut().find(|a| a.0 == *t && a.1 == *label) {
                        Some(a) => a.2[k] = false,
                        None => {
                            let mut hide = [true; 4];
                            hide[k] = false;
                            all.push((*t, label.clone(), hide));
                        }
                    }
                }
            }
            all.sort_by_key(|a| a.0);
            Some(Ticks::Tiered(
                all.into_iter().map(|(t, l, h)| (place(t), l, h)).collect(),
            ))
        }
    };
    let d = Draw {
        spec,
        cols,
        cells,
        names,
        slots,
        folded,
        continuous,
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
            X::Null => 1u8.hash(h),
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
        let rows = self.rows(&s.src, vars);
        let cut = (rows.len() > s.max).then_some((s.max, rows.len()));
        let no_value = no_value(&labels);
        for row in rows.iter().take(s.max) {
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
                        // Une ligne sans valeur d'axe reste une ligne
                        // (rapport n° 69, A-M2).
                        (Value::Null, _) => X::Null,
                        (v, ty) => {
                            let mut t = String::new();
                            lingot_store::value::write_text(v, *ty, self.enums, &mut t);
                            X::Text(clean(&t))
                        }
                    })
                }
            };
            let series_at = match &s.series {
                None => 0,
                Some((src, ty)) => {
                    let v = self.value(src, vars);
                    match &*v {
                        Value::Enum(i) if fixed_series => usize::from(*i),
                        v => {
                            // Une ligne sans série est une série à part,
                            // sous le sixième texte (rapport n° 69, A-M2).
                            let mut t = String::new();
                            if matches!(v, Value::Null) {
                                t.push_str(&no_value);
                            } else {
                                lingot_store::value::write_text(v, *ty, self.enums, &mut t);
                                t = clean(&t);
                            }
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
            cut,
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
            cut: None,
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
        // Rapport n° 69, A-m2 : le dessin regroupe, la table des données
        // garde chaque série et sa valeur exacte.
        let (drawing, table) = out.split_at(out.find("<details").unwrap());
        assert!(drawing.contains("Other</li>") && !drawing.contains("S8") && !out.contains("ui-chart-s9"));
        for name in ["S1", "S8", "S11"] {
            assert!(
                table.contains(&format!(
                    "<tbody><tr><th colspan=\"2\" scope=\"rowgroup\">{name}</th></tr><tr><th scope=\"row\">a</th><td>10</td></tr></tbody>"
                )),
                "{name} in {table}"
            );
        }
        assert!(!table.contains("Other"), "{table}");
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

    fn at(x: X, y: i64, series: usize) -> Point {
        Point { x: Some(x), y, series }
    }

    /// Rapport n° 69, A-M2 : une ligne sans valeur d'axe ou sans série
    /// reste une ligne.
    #[test]
    fn a_null_axis_value_is_a_category_and_never_an_empty_chart() {
        let s = spec(ChartKind::Bar);
        let out = html(&s, &[at(X::Null, 4, 0), at(X::Null, 6, 0), pt("a", 1)]);
        assert!(!out.contains("ui-chart-empty"));
        assert!(
            out.contains("<title>—: 10</title>") && out.contains("<th scope=\"row\">—</th><td>10</td>"),
            "{out}"
        );
        // Le sixième texte la nomme.
        let mut named = spec(ChartKind::Pie);
        named.labels.push("Not set");
        let out = html(&named, &[at(X::Null, 3, 0), pt("a", 1)]);
        assert!(out.contains("<bdi>Not set</bdi> <b>3</b>"), "{out}");
        // Sur un axe continu, elle n'a pas de place : hors du dessin, dans
        // la table. Seule, elle est un point.
        let line = spec(ChartKind::Line);
        let out = html(
            &line,
            &[at(X::Day(20_454), 1, 0), at(X::Day(20_455), 2, 0), at(X::Null, 7, 0)],
        );
        assert_eq!(out.matches("ui-chart-dot").count(), 2, "{out}");
        assert!(out.contains("<th scope=\"row\">—</th><td>7</td>"), "{out}");
        assert!(!out.contains("NaN"));
        let out = html(&line, &[at(X::Null, 7, 0)]);
        assert_eq!(out.matches("ui-chart-dot").count(), 1, "{out}");
    }

    /// A-m5 : la somme de trois `i64::MAX` est écrite entière.
    #[test]
    fn a_sum_wider_than_an_int_is_exact() {
        let s = spec(ChartKind::Bar);
        let out = html(&s, &[pt("k", i64::MAX), pt("k", i64::MAX), pt("k", i64::MAX)]);
        assert!(out.contains("<title>k: 27,670,116,110,564,327,421</title>"), "{out}");
        assert!(out.contains("<td>27,670,116,110,564,327,421</td>"));
        let mut d = spec(ChartKind::Bar);
        d.horizontal = true;
        d.scale = 6;
        let out = html(&d, &[pt("k", i64::MIN), pt("k", -1)]);
        assert!(out.contains(">-9,223,372,036,854.775809</text>"), "{out}");
    }

    /// A-m3 : le reste regroupe les plus petites, pas les dernières.
    #[test]
    fn other_groups_the_smallest_series_and_parts() {
        let mut s = spec(ChartKind::Bar);
        s.series = (0..10).map(|i| format!("S{i}")).collect();
        // S0 et S1 sont les plus petites ; S9 la plus grande, en dernier.
        let pts: Vec<Point> = (0..10).map(|i| at(X::Text("a".into()), i + 1, i as usize)).collect();
        let out = html(&s, &pts);
        let drawing = &out[..out.find("<details").unwrap()];
        assert!(drawing.contains("S9</li>") && drawing.contains("S3</li>"), "{drawing}");
        assert!(!drawing.contains("S0") && !drawing.contains("S1<") && !drawing.contains("S2<"));
        assert!(drawing.contains("<title>Other · a: 6</title>"), "{drawing}");
        // L'ordre de la vue est gardé pour celles qui restent.
        assert!(drawing.find("S3</li>").unwrap() < drawing.find("S9</li>").unwrap());
        // Camembert : neuf parts croissantes, les deux plus petites regroupées.
        let parts: Vec<Point> = (0..9).map(|i| pt(&format!("p{i}"), (i + 1) * 10)).collect();
        let out = html(&spec(ChartKind::Pie), &parts);
        assert!(out.contains("<bdi>Other</bdi> <b>30</b> <small>6.7%</small>"), "{out}");
        assert!(out.contains("<bdi>p8</bdi> <b>90</b> <small>20%</small>"), "{out}");
        // La table garde chaque part.
        assert!(out.contains("<th scope=\"row\">p0</th><td>10</td>"), "{out}");
    }

    /// A-m8 : ni « 0% » pour une part qui existe, ni « 100% » pour une part
    /// qui n'est pas tout.
    #[test]
    fn a_share_is_never_a_false_zero_or_a_false_whole() {
        let out = html(&spec(ChartKind::Pie), &[pt("big", 100_000), pt("one", 1), pt("two", 2)]);
        assert!(
            out.contains("<small>&gt;99%</small>") && out.contains("<small>&lt;0.1%</small>"),
            "{out}"
        );
        assert!(!out.contains("<small>0%") && !out.contains("<small>100%"), "{out}");
        assert!(out.contains("(&lt;0.1%)</title>"), "{out}");
        let whole = html(&spec(ChartKind::Pie), &[pt("all", 5)]);
        assert!(whole.contains("<small>100%</small>"), "{whole}");
    }

    /// A-m4 : un texte qui change de sens d'écriture est isolé ; un
    /// caractère de contrôle n'est pas écrit.
    #[test]
    fn a_label_that_turns_the_writing_direction_is_isolated() {
        let evil = "bidi\u{202e}gnp.exe";
        let out = html(&spec(ChartKind::Pie), &[pt(evil, 3), pt("plain", 1)]);
        assert!(out.contains("<bdi>bidi\u{202e}gnp.exe</bdi> <b>3</b>"), "{out}");
        assert!(out.contains("<title>\u{2068}bidi\u{202e}gnp.exe\u{2069}: 3"), "{out}");
        assert!(
            out.contains("<th scope=\"row\"><bdi>bidi\u{202e}gnp.exe</bdi></th>"),
            "{out}"
        );
        assert!(out.contains("<title>plain: 1"), "{out}");
        let mut s = spec(ChartKind::Bar);
        s.series = vec!["عربى".into(), "b".into()];
        let out = html(&s, &[at(X::Text(evil.into()), 1, 0), at(X::Text("x".into()), 1, 1)]);
        assert!(out.contains("</svg><bdi>عربى</bdi></li>"), "{out}");
        assert!(out.contains("\u{2068}bidi\u{202e}gnp.exe\u{2069}</text>"), "{out}");
        assert_eq!(
            clean("bell\u{7}esc\u{1b}[31m del\u{7f} tab\tnl\n"),
            "bellesc[31m del tab nl "
        );
        // Un emoji à liaisons n'est pas coupé au milieu de sa séquence.
        let family = "👩\u{200d}👩\u{200d}👧\u{200d}👦";
        let cut = clip(&format!("abc{family}"), 6);
        assert_eq!(cut, "abc…");
    }

    /// A-m9 : sur un axe de catégories, une catégorie sans point coupe le
    /// tracé ; sur un axe continu, les instants d'une série se relient.
    #[test]
    fn a_missing_category_cuts_the_line() {
        let mut s = spec(ChartKind::Line);
        s.series = vec!["a".into(), "b".into()];
        let pts = |x: &dyn Fn(i32) -> X| {
            vec![
                at(x(1), 1, 0),
                at(x(1), 5, 1),
                at(x(2), 2, 0),
                at(x(3), 3, 0),
                at(x(4), 4, 0),
                at(x(4), 5, 1),
            ]
        };
        let out = html(&s, &pts(&|i| X::Text(format!("g{i}"))));
        // La série `a` : un trait de quatre points ; `b` : deux points seuls.
        let plot = &out[out.find("ui-chart-body").unwrap()..];
        assert_eq!(
            plot.matches("class=\"ui-chart-path ui-chart-s1\" d=").count(),
            1,
            "{plot}"
        );
        assert!(!plot.contains("class=\"ui-chart-path ui-chart-s2\""), "{plot}");
        assert_eq!(plot.matches("class=\"ui-chart-dot ui-chart-s2\"").count(), 2, "{plot}");
        let out = html(&s, &pts(&|i| X::Day(20_454 + i)));
        let plot = &out[out.find("ui-chart-body").unwrap()..];
        assert!(plot.contains("class=\"ui-chart-path ui-chart-s2\" d=\"M"), "{plot}");
    }

    /// A-m6 : à la plus petite largeur, le premier et le dernier libellé de
    /// catégorie s'écrivent à leur bord ; un nombre long se coupe.
    #[test]
    fn edge_labels_stay_inside_the_plot() {
        let s = spec(ChartKind::Bar);
        let pts: Vec<Point> = (0..8).map(|i| pt(&format!("Category {i}"), 1)).collect();
        let out = html(&s, &pts);
        // Sous la barre là où il tient, au bord gauche à la plus petite
        // largeur : jamais les deux à la fois.
        assert!(
            out.contains("<text class=\"ui-chart-x ui-chart-h1\" x=\"6.25%\" y=\"256\">Category 0</text>"),
            "{out}"
        );
        assert!(
            out.contains(
                "<text class=\"ui-chart-x ui-chart-x-start ui-chart-h2 ui-chart-h3 ui-chart-h4\" x=\"0%\" y=\"256\">Category 0</text>"
            ),
            "{out}"
        );
        let big = html(&s, &[at(X::Num(i64::MAX, 0), 1, 0), at(X::Num(1, 0), 2, 0)]);
        assert!(big.contains(">9,223,372,036,8…</text>"), "{big}");
        assert!(big.contains("<title>9,223,372,036,854,775,807: 1</title>"), "{big}");
        // Barres couchées : le libellé se coupe pour tenir à côté d'une
        // très longue valeur.
        let mut h = spec(ChartKind::Bar);
        h.horizontal = true;
        let out = html(
            &h,
            &[
                pt("A rather long label here", i64::MAX),
                pt("A rather long label here", i64::MAX),
            ],
        );
        assert!(out.contains(">A rath…</text>"), "{out}");
    }

    /// A-m1, A-m14 : la coupe est dite dans la table ; beaucoup de barres
    /// n'ont pas de filet sur un écran étroit ; un axe de dates garde un
    /// seul style par largeur.
    #[test]
    fn the_cut_is_said_and_dense_bars_lose_their_rule() {
        let mut s = spec(ChartKind::Bar);
        s.cut = Some((500, 1_203));
        let out = html(&s, &[pt("a", 1)]);
        assert!(out.contains("<summary>Data (500 / 1,203)</summary>"), "{out}");
        let many: Vec<Point> = (0..60).map(|i| pt(&format!("c{i}"), 1)).collect();
        assert!(html(&spec(ChartKind::Bar), &many).contains("class=\"ui-chart-plot ui-chart-dense\""));
        assert!(!html(&spec(ChartKind::Bar), &many[..10]).contains("ui-chart-dense"));
        // Soixante jours : « Oct 1 » à la semaine, « Oct » au mois, chacun à
        // ses largeurs, jamais ensemble.
        let days: Vec<Point> = (0..60).map(|d| at(X::Day(20_697 + d), 1, 0)).collect();
        let out = html(&spec(ChartKind::Area), &days);
        let labels: Vec<(&str, &str)> = out
            .split("<text class=\"ui-chart-x")
            .skip(1)
            .map(|t| {
                (
                    &t[..t.find('"').unwrap()],
                    &t[t.find('>').unwrap() + 1..t.find("</text>").unwrap()],
                )
            })
            .collect();
        for tier in 1..=4 {
            let h = format!("ui-chart-h{tier}");
            let shown: Vec<&str> = labels.iter().filter(|l| !l.0.contains(&h)).map(|l| l.1).collect();
            let with_day = shown
                .iter()
                .filter(|l| l.chars().any(|c| c.is_ascii_digit()) && !l.contains("20"))
                .count();
            assert!(with_day == 0 || with_day + 1 >= shown.len(), "tier {tier}: {shown:?}");
        }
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
