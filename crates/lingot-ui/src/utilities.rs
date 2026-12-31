//! Utilitaires de Tailwind 4 : un sous-ensemble fermé (8 décembre 2026).
//!
//! Les noms, les valeurs et l'ordre des règles sont ceux de Tailwind CSS
//! 4.3.5 (MIT, Tailwind Labs) : `scripts/import-tailwind.mjs` les a demandés
//! au vrai compilateur de Tailwind, une fois, et les a écrits dans
//! `data/tailwind-*`. Les points de rupture (`sm` 40rem, `md` 48rem, `lg`
//! 64rem), la variante `dark:` par `prefers-color-scheme` et l'ordre des
//! variantes ont été vérifiés sur la sortie du compilateur et dans la
//! documentation de Tailwind (tailwindcss.com, « Responsive design »,
//! « Dark mode »).
//!
//! Écarts voulus avec Tailwind :
//! - pas de modificateur d'opacité (`/50`), de valeur arbitraire (`[…]`),
//!   d'`!important` ni de valeur négative ;
//! - variantes : `sm:` `md:` `lg:` `hover:` `focus-visible:` `dark:`
//!   `print:`, combinables ; les conditions d'une classe sont réunies en une
//!   seule requête `@media … and …` au lieu d'être imbriquées ;
//! - les variables `--tw-*` reçoivent leur valeur initiale par un bloc
//!   universel (`tw_init`) au lieu des `@property`.

use crate::theme::Mode;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

const UTILITIES: &str = include_str!("../data/tailwind-utilities.txt");
const THEME: &str = include_str!("../data/tailwind-theme.txt");
const PREFLIGHT: &str = include_str!("../data/tailwind-preflight.css");

/// Une classe de la table : sa règle (`&` à la place du sélecteur) et les
/// variables `--tw-*` qu'elle emploie.
struct Entry {
    rule: &'static str,
    tw: Vec<&'static str>,
}

struct Table {
    /// Dans l'ordre de Tailwind.
    names: Vec<&'static str>,
    entries: Vec<Entry>,
    index: HashMap<&'static str, usize>,
    tw_init: HashMap<&'static str, &'static str>,
    theme: HashMap<&'static str, &'static str>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table {
            names: Vec::new(),
            entries: Vec::new(),
            index: HashMap::new(),
            tw_init: HashMap::new(),
            theme: HashMap::new(),
        };
        for line in UTILITIES.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let mut cols = line.split('\t');
            let (a, b, c) = (
                cols.next().unwrap_or(""),
                cols.next().unwrap_or(""),
                cols.next().unwrap_or(""),
            );
            if a == "@tw" {
                t.tw_init.insert(b, c);
                continue;
            }
            t.index.insert(a, t.names.len());
            t.names.push(a);
            t.entries.push(Entry {
                rule: b,
                tw: c.split(' ').filter(|v| !v.is_empty()).collect(),
            });
        }
        for line in THEME.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            if let Some((k, v)) = line.split_once('\t') {
                t.theme.insert(k, v);
            }
        }
        t
    })
}

/// Variantes admises, dans l'ordre où Tailwind les enregistre : leur bit
/// dans le masque qui trie les règles (constaté sur la sortie de Tailwind
/// 4.3.5 : `hover`, `focus-visible`, `sm`, `md`, `lg`, `dark`, `print`).
pub const VARIANTS: &[&str] = &["hover", "focus-visible", "sm", "md", "lg", "dark", "print"];

/// Palettes de Tailwind 4 absentes du thème Aura d'ExhaustiveUI.
const MISSING_PALETTES: &[&str] = &["mauve", "olive", "mist", "taupe"];

const SUBSET: &str = "Lingot keeps a closed subset of the Tailwind 4 utilities, with Tailwind's names and values";

/// Rend `Err((message, fix))` en anglais si la classe sort du sous-ensemble.
/// `dark` : la variante `dark:` est admise (thème `auto`).
pub fn check(class: &str, dark: bool) -> Result<(), (String, String)> {
    parse(class, dark).map(|_| ())
}

/// (masque des variantes, rang de la classe de base).
fn parse(class: &str, dark: bool) -> Result<(u32, usize), (String, String)> {
    let t = table();
    let err = |msg: String, fix: String| Err((msg, fix));
    // Le nom tel que le message le recopie (rapport n° 46, M1 et B5).
    let shown = crate::shown(class);
    if class.is_empty() {
        return err("empty class name".into(), "remove the extra spaces".into());
    }
    if class.contains('[') || class.contains(']') {
        return err(
            format!("class `{shown}` uses an arbitrary value `[...]`"),
            format!("{SUBSET}: arbitrary values are not in it; pick a value of the scale (`p-4`, `w-64`, `text-sm`)"),
        );
    }
    if class.starts_with('!') || class.ends_with('!') {
        let plain = class.trim_matches('!');
        return err(
            format!("class `{shown}` asks for `!important`"),
            format!("{SUBSET}: `!important` is not in it; write `{plain}`, and put it on the element that needs it"),
        );
    }
    let mut parts: Vec<&str> = class.split(':').collect();
    let base = parts.pop().unwrap_or("");
    let mut mask = 0u32;
    for v in &parts {
        let Some(bit) = VARIANTS.iter().position(|k| k == v) else {
            let fix = match *v {
                "focus" | "focus-within" => format!(
                    "write `focus-visible:{}`: {SUBSET}; its variants are `sm:`, `md:`, `lg:`, `hover:`, `focus-visible:`, `dark:` and `print:`",
                    crate::shown(base)
                ),
                "xl" | "2xl" | "xs" | "max-sm" | "max-md" | "max-lg" => {
                    format!("use the breakpoints `sm:` (40rem), `md:` (48rem) or `lg:` (64rem): {SUBSET}")
                }
                _ => format!(
                    "{SUBSET}; its variants are `sm:`, `md:`, `lg:`, `hover:`, `focus-visible:`, `dark:` and `print:`"
                ),
            };
            return err(
                format!(
                    "variant `{}:` of class `{shown}` is not in Lingot's subset of Tailwind 4",
                    crate::shown(v)
                ),
                fix,
            );
        };
        if mask & (1 << bit) != 0 {
            return err(
                format!("class `{shown}` repeats the variant `{v}:`"),
                format!("write `{v}:` once"),
            );
        }
        if *v == "dark" && !dark {
            return err(
                format!("class `{shown}` uses `dark:`, but the theme follows a single color scheme"),
                "set `[ui] dark = \"auto\"` in `lingot.toml` to follow the visitor's preference, or remove the `dark:` classes".into(),
            );
        }
        mask |= 1 << bit;
    }
    if let Some(&i) = t.index.get(base) {
        return Ok((mask, i));
    }
    let prefix: String = parts.iter().map(|v| format!("{v}:")).collect();
    if base.is_empty() {
        return err(
            format!("class `{shown}` has no utility after its variant"),
            "write a utility after the variant, for example `md:flex`".into(),
        );
    }
    if let Some((head, tail)) = base.split_once('/')
        && t.index.contains_key(head)
    {
        // Rapport n° 50, B7 : `/n` après une classe sans couleur n'est pas
        // une opacité.
        if !is_color(head) {
            return err(
                format!("class `{shown}` has `/{tail}` after `{head}`, which takes no fraction"),
                format!(
                    "{SUBSET}: fractions are widths of their own (`w-1/2`, `w-2/3`); write `{prefix}{head}`, or another step of its scale"
                ),
            );
        }
        return err(
            format!("class `{shown}` uses the opacity modifier `/{tail}`"),
            format!(
                "{SUBSET}: opacity modifiers are not in it; write `{prefix}{head}`, or pick a lighter or darker shade"
            ),
        );
    }
    if base.starts_with('-') && t.index.contains_key(&base[1..]) {
        return err(
            format!("class `{shown}` is a negative value"),
            format!(
                "{SUBSET}: negative values are not in it; lay the elements out with `gap-*`, `flex` or `grid` instead"
            ),
        );
    }
    if let Some(p) = MISSING_PALETTES.iter().find(|p| base.split('-').any(|s| s == **p)) {
        return err(
            format!("class `{shown}` names the palette `{p}`, which the Aura theme does not have"),
            format!(
                "use one of the palettes of the theme: {}; or `primary-*` and `surface-*`",
                palettes()
            ),
        );
    }
    let fix = match suggest(base) {
        Some(s) => format!("did you mean `{prefix}{s}`? {SUBSET}"),
        None => {
            format!("{SUBSET}; write the style with the utilities of that list, or with a component (`ui=\"...\"`)")
        }
    };
    err(
        format!("class `{shown}` is not in Lingot's subset of the Tailwind 4 utilities"),
        fix,
    )
}

/// Une classe de couleur : un de ses segments nomme une couleur.
fn is_color(class: &str) -> bool {
    const WORDS: &[&str] = &[
        "slate",
        "gray",
        "zinc",
        "neutral",
        "stone",
        "red",
        "orange",
        "amber",
        "yellow",
        "lime",
        "green",
        "emerald",
        "teal",
        "cyan",
        "sky",
        "blue",
        "indigo",
        "violet",
        "purple",
        "fuchsia",
        "pink",
        "rose",
        "primary",
        "surface",
        "white",
        "black",
        "transparent",
        "current",
        "inherit",
    ];
    class.split('-').any(|s| WORDS.contains(&s))
}

fn palettes() -> String {
    "`slate`, `gray`, `zinc`, `neutral`, `stone`, `red`, `orange`, `amber`, `yellow`, `lime`, `green`, `emerald`, `teal`, `cyan`, `sky`, `blue`, `indigo`, `violet`, `purple`, `fuchsia`, `pink`, `rose`".into()
}

/// Longueur au-delà de laquelle aucune classe voisine n'est cherchée.
const MAX_NAME_CHARS: usize = 48;

/// La classe connue la plus proche, si elle l'est assez.
fn suggest(base: &str) -> Option<&'static str> {
    // Rapport n° 46, M1 : la distance ne se calcule que pour un nom de
    // longueur voisine ; aucun utilitaire ne dépasse 40 caractères.
    let len = base.chars().count();
    if len > MAX_NAME_CHARS {
        return None;
    }
    // Rapport n° 50, B7 : la casse d'abord (`P-4` → `p-4`, pas `m-4`).
    let lower = base.to_ascii_lowercase();
    if let Some((n, _)) = table().index.get_key_value(lower.as_str()) {
        return Some(*n);
    }
    let base = lower.as_str();
    let limit = (len / 3).clamp(1, 3);
    table()
        .names
        .iter()
        .filter(|n| n.len().abs_diff(len) <= limit)
        .map(|n| (distance(base, n), *n))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, n)| (*d, n.len()))
        .map(|(_, n)| n)
}

/// Distance d'édition (Levenshtein).
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != *cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

pub struct Output {
    /// Règles, dans l'ordre de Tailwind, sans `@layer`, compactes.
    pub css: String,
    /// Variables du thème lues par ces règles (`--spacing`,
    /// `--color-red-500`, `--text-sm--line-height`…), et celles que lisent
    /// les valeurs de `theme_value` de ces variables.
    pub vars: BTreeSet<String>,
    /// Bloc `*,::before,::after,::backdrop{--tw-…:…}` des variables `--tw-*`
    /// employées (à la place des `@property`), vide si aucune. À placer avant
    /// `css` : certaines règles (`:where(...)`) ont la même spécificité nulle.
    pub tw_init: String,
}

/// Échappe un nom de classe pour un sélecteur CSS.
fn escape(class: &str) -> String {
    let mut out = String::with_capacity(class.len() + 4);
    for c in class.chars() {
        if !(c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Requête `@media` d'un masque de variantes, vide sans condition.
fn media(mask: u32) -> String {
    let mut conds: Vec<&str> = Vec::new();
    let has = |v: &str| mask & (1 << VARIANTS.iter().position(|k| *k == v).unwrap_or(0)) != 0;
    if has("print") {
        conds.push("print");
    }
    if has("lg") {
        conds.push("(width>=64rem)");
    } else if has("md") {
        conds.push("(width>=48rem)");
    } else if has("sm") {
        conds.push("(width>=40rem)");
    }
    if has("dark") {
        conds.push("(prefers-color-scheme:dark)");
    }
    if has("hover") {
        conds.push("(hover:hover)");
    }
    conds.join(" and ")
}

/// Les variables `var(--x` d'un texte, hors `--tw-*`.
fn theme_vars(text: &str, into: &mut BTreeSet<String>) {
    for (at, _) in text.match_indices("var(--") {
        let rest = &text[at + 4..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if !name.starts_with("--tw-")
            && into.insert(name.to_string())
            && let Some(v) = theme_value(name)
        {
            theme_vars(v, into);
        }
    }
}

/// Classes déjà vérifiées par `check` ; une classe inconnue est ignorée.
///
/// `mode` : une feuille claire laisse les classes `dark:`, une feuille
/// sombre les applique sans condition (#46).
pub fn generate(classes: &BTreeSet<String>, mode: Mode) -> Output {
    let t = table();
    let dark = 1u32 << VARIANTS.iter().position(|v| *v == "dark").unwrap_or(0);
    let mut items: Vec<(u32, usize, &str)> = classes
        .iter()
        .filter_map(|c| parse(c, true).ok().map(|(m, i)| (m, i, c.as_str())))
        .filter(|(m, _, _)| mode != Mode::Light || m & dark == 0)
        .collect();
    items.sort();
    let mut css = String::new();
    let mut vars = BTreeSet::new();
    let mut tw: BTreeSet<&str> = BTreeSet::new();
    let mut open: Option<String> = None;
    for (mask, i, class) in items {
        let e = &t.entries[i];
        let mut sel = format!(".{}", escape(class));
        if mask & 1 != 0 {
            sel.push_str(":hover");
        }
        if mask & 2 != 0 {
            sel.push_str(":focus-visible");
        }
        let rule = e.rule.replace('&', &sel);
        theme_vars(&rule, &mut vars);
        tw.extend(e.tw.iter().copied());
        let q = media(if mode == Mode::Dark { mask & !dark } else { mask });
        if open.as_deref() != Some(q.as_str()) {
            if open.as_deref().is_some_and(|o| !o.is_empty()) {
                css.push('}');
            }
            if !q.is_empty() {
                css.push_str("@media ");
                css.push_str(&q);
                css.push('{');
            }
            open = Some(q);
        }
        css.push_str(&rule);
    }
    if open.as_deref().is_some_and(|o| !o.is_empty()) {
        css.push('}');
    }
    let tw_init = if tw.is_empty() {
        String::new()
    } else {
        let decls: Vec<String> = tw
            .iter()
            .map(|v| format!("{v}:{}", t.tw_init.get(v).copied().unwrap_or("initial")))
            .collect();
        format!("*,::before,::after,::backdrop{{{}}}", decls.join(";"))
    };
    Output { css, vars, tw_init }
}

/// Valeur Tailwind d'une variable de thème qui n'est pas une couleur de
/// palette (plus `--color-white`, `--color-black`) ; `None` sinon.
pub fn theme_value(var: &str) -> Option<&'static str> {
    table().theme.get(var).copied()
}

/// Les classes du sous-ensemble, dans l'ordre de Tailwind.
pub fn names() -> impl Iterator<Item = &'static str> {
    table().names.iter().copied()
}

/// Échelle des espacements et des tailles (`p-*`, `gap-*`, `w-*`...).
pub const SPACING: &[&str] = &[
    "0", "0.5", "1", "1.5", "2", "2.5", "3", "3.5", "4", "5", "6", "7", "8", "9", "10", "11", "12", "14", "16", "20",
    "24", "28", "32", "36", "40", "44", "48", "52", "56", "60", "64", "72", "80", "96",
];

/// Abréviations de [`families`] : (lettre, valeurs).
pub fn family_tokens() -> [(&'static str, &'static [&'static str]); 3] {
    [
        ("S", SPACING),
        ("C", crate::theme::PALETTES),
        ("N", crate::theme::SHADES),
    ]
}

/// Le sous-ensemble en familles (9 décembre 2026, catalogue des agents) :
/// une ligne `{a,b}-{x,y}` par groupe de préfixes qui prennent les mêmes
/// valeurs, `S`, `C` et `N` pour l'échelle des espacements, les palettes et
/// les nuances, `a..b` pour une suite d'entiers ; puis les mots sans valeur.
/// Calculé sur la table : il ne peut pas diverger (un test le redéplie et
/// retrouve exactement les noms).
pub fn families() -> String {
    let palettes = crate::theme::PALETTES;
    // Une classe de couleur dont la palette varie seule, pour les 22
    // palettes : `bg-C-500`.
    let pattern = |n: &str| -> Option<String> {
        let segs: Vec<&str> = n.split('-').collect();
        let i = segs.iter().position(|s| palettes.contains(s))?;
        let mut p = segs.clone();
        p[i] = "C";
        Some(p.join("-"))
    };
    let mut count: HashMap<String, usize> = HashMap::new();
    for n in names() {
        if let Some(p) = pattern(n) {
            *count.entry(p).or_default() += 1;
        }
    }
    let mut items: Vec<String> = Vec::new();
    for n in names() {
        let item = match pattern(n) {
            Some(p) if count[&p] == palettes.len() => p,
            _ => n.to_string(),
        };
        if !items.contains(&item) {
            items.push(item);
        }
    }
    // Préfixe et valeurs, dans l'ordre de la table.
    let mut words: Vec<String> = Vec::new();
    let mut stems: Vec<(String, Vec<String>)> = Vec::new();
    for item in items {
        match item.rsplit_once('-') {
            Some((stem, value)) => match stems.iter_mut().find(|s| s.0 == stem) {
                Some(s) => s.1.push(value.to_string()),
                None => stems.push((stem.to_string(), vec![value.to_string()])),
            },
            None => words.push(item),
        }
    }
    let mut groups: Vec<(Vec<String>, String)> = Vec::new();
    for (stem, values) in stems {
        let v = compress_values(&values);
        match groups.iter_mut().find(|g| g.1 == v) {
            Some(g) => g.0.push(stem),
            None => groups.push((vec![stem], v)),
        }
    }
    let mut out = String::new();
    for (stems, values) in groups {
        let head = if stems.len() == 1 {
            stems[0].clone()
        } else {
            format!("{{{}}}", stems.join(","))
        };
        let tail = if values.contains(',') {
            format!("{{{values}}}")
        } else {
            values
        };
        out.push_str(&format!("{head}-{tail}\n"));
    }
    out.push_str(&words.join(" "));
    out.push('\n');
    out
}

/// Valeurs d'un préfixe : abréviations `S`, `N`, suites `a..b`.
fn compress_values(values: &[String]) -> String {
    let mut rest: Vec<String> = values.to_vec();
    let mut out: Vec<String> = Vec::new();
    for (letter, list) in family_tokens() {
        if letter != "C" && list.iter().all(|v| rest.iter().any(|r| r == v)) {
            rest.retain(|r| !list.contains(&r.as_str()));
            out.push(letter.to_string());
        }
    }
    // Suites d'entiers consécutifs, trois au moins.
    let mut i = 0;
    while i < rest.len() {
        let start = i;
        while let (Ok(a), Some(Ok(b))) = (rest[i].parse::<u32>(), rest.get(i + 1).map(|s| s.parse::<u32>())) {
            if b != a + 1 {
                break;
            }
            i += 1;
        }
        if i - start >= 2 {
            out.push(format!("{}..{}", rest[start], rest[i]));
        } else {
            out.extend(rest[start..=i].iter().cloned());
        }
        i += 1;
    }
    out.join(",")
}

/// La feuille preflight de Tailwind 4 (couche `base`), telle que le
/// compilateur de Tailwind l'écrit, compactée, avec son en-tête de licence.
pub fn preflight() -> &'static str {
    PREFLIGHT
}

/// Variables de thème que lit le preflight et que `theme_value` connaît
/// (les autres ont une valeur de repli dans la feuille).
pub fn preflight_vars() -> &'static [&'static str] {
    &[
        "--default-font-family",
        "--default-mono-font-family",
        "--font-mono",
        "--font-sans",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Redéplie `families()` : `{a,b}` donne chaque branche, `S`, `C`, `N`
    /// leurs valeurs, `a..b` la suite.
    fn unfold(text: &str) -> BTreeSet<String> {
        let tokens = family_tokens();
        let alts = |s: &str| -> Vec<String> {
            let inner = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(s);
            let mut out = Vec::new();
            for a in inner.split(',') {
                if let Some((lo, hi)) = a.split_once("..") {
                    let (lo, hi): (u32, u32) = (lo.parse().unwrap(), hi.parse().unwrap());
                    out.extend((lo..=hi).map(|n| n.to_string()));
                } else if let Some((_, list)) = tokens.iter().find(|t| t.0 == a) {
                    out.extend(list.iter().map(|v| v.to_string()));
                } else {
                    out.push(a.to_string());
                }
            }
            out
        };
        let mut out = BTreeSet::new();
        for line in text.lines() {
            if line.contains(' ') || !line.contains('-') {
                out.extend(line.split(' ').map(str::to_string));
                continue;
            }
            let (head, tail) = match line.rfind("-{") {
                Some(i) if line.ends_with('}') => (&line[..i], &line[i + 1..]),
                _ => line.rsplit_once('-').unwrap(),
            };
            for h in alts(head) {
                for v in alts(tail) {
                    let mut names = vec![String::new()];
                    for seg in format!("{h}-{v}").split('-') {
                        let choices: Vec<&str> = if seg == "C" {
                            crate::theme::PALETTES.to_vec()
                        } else {
                            vec![seg]
                        };
                        names = names
                            .iter()
                            .flat_map(|n| {
                                choices.iter().map(move |c| {
                                    if n.is_empty() {
                                        c.to_string()
                                    } else {
                                        format!("{n}-{c}")
                                    }
                                })
                            })
                            .collect();
                    }
                    out.extend(names);
                }
            }
        }
        out
    }

    /// Les familles redonnent exactement les noms de la table, en
    /// quelques kilooctets.
    #[test]
    fn families_unfold_to_the_subset() {
        let text = families();
        let all: BTreeSet<String> = names().map(str::to_string).collect();
        assert_eq!(all.len(), 2466);
        let unfolded = unfold(&text);
        let missing: Vec<&String> = all.difference(&unfolded).collect();
        let extra: Vec<&String> = unfolded.difference(&all).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "missing {missing:?}, extra {extra:?}"
        );
        assert!(text.len() < 4_000, "{} bytes:\n{text}", text.len());
    }

    fn build(list: &[&str]) -> Output {
        let set: BTreeSet<String> = list.iter().map(|s| s.to_string()).collect();
        for c in &set {
            check(c, true).unwrap_or_else(|e| panic!("{c}: {e:?}"));
        }
        generate(&set, Mode::Auto)
    }

    #[test]
    fn known_classes_pass() {
        for c in [
            "flex",
            "p-4",
            "p-0.5",
            "w-1/2",
            "max-w-2xl",
            "text-sm",
            "bg-red-500",
            "text-primary",
            "bg-surface-0",
            "border-primary-emphasis",
            "ring-2",
            "shadow-md",
            "rounded-lg",
            "sr-only",
            "space-y-2",
            "md:hover:bg-primary-600",
            "print:hidden",
            "focus-visible:ring-2",
            "grid-cols-12",
            "col-span-full",
            "line-clamp-3",
            "mx-auto",
        ] {
            check(c, true).unwrap_or_else(|e| panic!("{c}: {e:?}"));
        }
    }

    #[test]
    fn unknown_classes_are_refused_with_a_suggestion() {
        let (msg, fix) = check("bg-red-550", true).unwrap_err();
        assert!(msg.contains("bg-red-550"));
        assert!(
            fix.contains("did you mean `bg-red-50`") || fix.contains("did you mean `bg-red-500`"),
            "{fix}"
        );
        let (_, fix) = check("md:flx", true).unwrap_err();
        assert!(fix.contains("`md:flex`"), "{fix}");
        let (_, fix) = check("itmes-center", true).unwrap_err();
        assert!(fix.contains("`items-center`"), "{fix}");
        assert!(
            check("totally-unknown-thing", true)
                .unwrap_err()
                .1
                .contains("closed subset")
        );
        assert!(check("", true).is_err());
    }

    #[test]
    fn dedicated_messages() {
        assert!(check("bg-red-500/50", true).unwrap_err().0.contains("opacity modifier"));
        assert!(check("w-[13px]", true).unwrap_err().0.contains("arbitrary"));
        assert!(check("!p-4", true).unwrap_err().0.contains("!important"));
        assert!(check("-mt-2", true).unwrap_err().0.contains("negative"));
        assert!(check("focus:p-4", true).unwrap_err().1.contains("focus-visible:p-4"));
        assert!(check("xl:p-4", true).unwrap_err().1.contains("`lg:`"));
        assert!(check("bg-mauve-500", true).unwrap_err().0.contains("mauve"));
        assert!(check("hover:hover:p-4", true).unwrap_err().0.contains("repeats"));
        let (msg, fix) = check("dark:bg-surface-900", false).unwrap_err();
        assert!(msg.contains("dark:"));
        assert!(fix.contains("[ui] dark = \"auto\""));
        assert!(check("dark:bg-surface-900", true).is_ok());
        assert!(check("md:", true).is_err());
    }

    #[test]
    fn rules_follow_tailwind_order() {
        let o = build(&["md:p-4", "p-2"]);
        assert_eq!(
            o.css,
            ".p-2{padding:calc(var(--spacing) * 2)}@media (width>=48rem){.md\\:p-4{padding:calc(var(--spacing) * 4)}}"
        );
        // Tailwind 4.3.5 : hover, focus-visible, sm, md, md:hover, lg, dark, print.
        let o = build(&[
            "print:p-1",
            "dark:p-1",
            "lg:p-1",
            "md:hover:p-1",
            "md:p-1",
            "sm:p-1",
            "focus-visible:p-1",
            "hover:p-1",
            "p-1",
        ]);
        let order: Vec<usize> = [
            ".p-1{",
            ".hover\\:p-1:hover",
            ".focus-visible\\:p-1:focus-visible",
            ".sm\\:p-1{",
            ".md\\:p-1{",
            ".md\\:hover\\:p-1:hover",
            ".lg\\:p-1",
            ".dark\\:p-1",
            ".print\\:p-1",
        ]
        .iter()
        .map(|s| o.css.find(s).unwrap_or_else(|| panic!("{s} in {}", o.css)))
        .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{}", o.css);
        assert!(
            o.css
                .contains("@media (width>=48rem) and (hover:hover){.md\\:hover\\:p-1:hover")
        );
        assert!(o.css.contains("@media (hover:hover){.hover\\:p-1:hover"));
        assert!(o.css.contains("@media print{.print\\:p-1"));
        assert!(o.css.contains("@media (prefers-color-scheme:dark){.dark\\:p-1"));
    }

    #[test]
    fn selectors_are_escaped() {
        let o = build(&["w-1/2", "p-0.5", "sm:space-y-2"]);
        assert!(o.css.contains(".w-1\\/2{width:calc(1 / 2 * 100%)}"), "{}", o.css);
        assert!(o.css.contains(".p-0\\.5{"));
        assert!(
            o.css.contains(":where(.sm\\:space-y-2 > :not(:last-child))"),
            "{}",
            o.css
        );
    }

    #[test]
    fn theme_variables_are_collected() {
        let o = build(&["p-4", "text-sm", "bg-red-500", "max-w-2xl", "font-sans", "bg-primary"]);
        for v in [
            "--spacing",
            "--text-sm",
            "--text-sm--line-height",
            "--color-red-500",
            "--container-2xl",
            "--font-sans",
            "--color-primary",
        ] {
            assert!(o.vars.contains(v), "{v} missing from {:?}", o.vars);
        }
        assert!(!o.vars.iter().any(|v| v.starts_with("--tw-")));
        assert_eq!(theme_value("--spacing"), Some("0.25rem"));
        assert_eq!(theme_value("--radius-lg"), Some("0.5rem"));
        assert_eq!(theme_value("--color-white"), Some("#fff"));
        assert_eq!(theme_value("--color-red-500"), None);
    }

    #[test]
    fn tw_variables_get_their_initial_value() {
        assert_eq!(build(&["p-4"]).tw_init, "");
        let o = build(&["border", "shadow-md"]);
        assert!(o.tw_init.starts_with("*,::before,::after,::backdrop{"));
        assert!(o.tw_init.contains("--tw-border-style:solid"));
        assert!(o.tw_init.contains("--tw-shadow:0 0 #0000"));
        assert!(o.tw_init.contains("--tw-shadow-color:initial"));
    }

    #[test]
    fn nested_rules_are_flattened() {
        let o = build(&["outline-hidden"]);
        assert!(
            o.css
                .contains("@media (forced-colors: active){.outline-hidden{outline:2px solid transparent"),
            "{}",
            o.css
        );
    }

    #[test]
    fn data_is_consistent() {
        let t = table();
        assert!(t.names.len() > 2000);
        for (n, e) in t.names.iter().zip(&t.entries) {
            assert!(
                e.rule.starts_with('&') || e.rule.starts_with(":where(&"),
                "{n}: {}",
                e.rule
            );
            assert!(!e.rule.contains("--theme("), "{n}");
            for v in &e.tw {
                assert!(t.tw_init.contains_key(v), "{n}: {v}");
            }
        }
        // Les variables du preflight que le thème connaît.
        let mut seen = BTreeSet::new();
        theme_vars(preflight(), &mut seen);
        let known: Vec<&str> = seen
            .iter()
            .map(String::as_str)
            .filter(|v| theme_value(v).is_some())
            .collect();
        assert_eq!(known, preflight_vars());
        assert!(preflight().starts_with("/*! tailwindcss v4.3.5 | MIT License"));
        assert!(!preflight().contains("--theme("));
    }
}
