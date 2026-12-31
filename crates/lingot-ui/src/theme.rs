//! Jetons du thème : lecture de `data/<préréglage>.tokens` (Aura, Lara,
//! Material, Nora) et résolution des références `{a.b.c}` à la compilation.
//!
//! Trois couches, comme dans ExhaustiveUI : les primitives (palettes,
//! rayons), le sémantique (commun aux deux modes, ou propre au mode clair ou
//! sombre) et les jetons des composants (préfixés par leur nom). Une
//! référence se cherche d'abord dans le mode, puis dans le commun, puis dans
//! les primitives.
//!
//! Les jetons qui ont un nom dans Tailwind 4 ne sont jamais recopiés : ils
//! deviennent une variable CSS (`{red.500}` → `var(--color-red-500)`,
//! `{primary.color}` → `var(--color-primary)`, `{border.radius.md}` →
//! `var(--radius-md)`), émise seulement si elle sert.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Le mode de couleur d'une valeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scheme {
    Light,
    Dark,
}

/// Les palettes de couleurs d'Aura, dans l'ordre de Tailwind.
pub const PALETTES: &[&str] = &[
    "red", "orange", "amber", "yellow", "lime", "green", "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet",
    "purple", "fuchsia", "pink", "rose", "slate", "gray", "zinc", "neutral", "stone",
];

/// Les nuances d'une palette.
pub const SHADES: &[&str] = &[
    "50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "950",
];

/// Les thèmes connus : les quatre préréglages d'ExhaustiveUI (Lara, Material
/// et Nora depuis la tranche 4, 9 décembre 2026).
pub const THEMES: &[&str] = &["aura", "lara", "material", "nora"];

/// Jetons importés d'un préréglage, et écarts de Lingot propres à lui.
fn sources(theme: &str) -> Option<(&'static str, &'static str)> {
    Some(match theme {
        "aura" => (include_str!("../data/aura.tokens"), ""),
        "lara" => (
            include_str!("../data/lara.tokens"),
            include_str!("../data/lingot-lara.tokens"),
        ),
        "material" => (
            include_str!("../data/material.tokens"),
            include_str!("../data/lingot-material.tokens"),
        ),
        "nora" => (
            include_str!("../data/nora.tokens"),
            include_str!("../data/lingot-nora.tokens"),
        ),
        _ => return None,
    })
}

/// Une référence qui ne se résout pas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenError {
    /// `{a.b}` ne nomme aucun jeton ; avec le jeton qui le cite.
    Unknown { token: String, from: String },
    /// La chaîne de références revient sur elle-même.
    Cycle(Vec<String>),
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenError::Unknown { token, from } => {
                write!(f, "token `{from}` refers to `{{{token}}}`, which does not exist")
            }
            TokenError::Cycle(chain) => write!(f, "token references loop: {}", chain.join(" -> ")),
        }
    }
}

/// Les jetons d'un thème.
#[derive(Clone, Debug, Default)]
pub struct Tokens {
    prim: HashMap<String, String>,
    common: HashMap<String, String>,
    light: HashMap<String, String>,
    dark: HashMap<String, String>,
}

/// Lit le format de `data/<préréglage>.tokens` : `<portée> <clé> <valeur>`.
pub fn parse(text: &str) -> Result<Tokens, String> {
    let mut t = Tokens::default();
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.splitn(3, ' ');
        let (Some(scope), Some(key), Some(value)) = (it.next(), it.next(), it.next()) else {
            return Err(format!("line {}: expected `<scope> <key> <value>`", n + 1));
        };
        let map = match scope {
            "p" => &mut t.prim,
            "c" => &mut t.common,
            "l" => &mut t.light,
            "d" => &mut t.dark,
            _ => return Err(format!("line {}: unknown scope `{scope}`", n + 1)),
        };
        map.insert(key.to_string(), value.to_string());
    }
    Ok(t)
}

/// Un préréglage d'ExhaustiveUI, tel qu'importé (vide si le nom est
/// inconnu : `lingot check` a déjà refusé ce nom).
pub fn preset(theme: &str) -> Tokens {
    // Données du dépôt, vérifiées par les essais : une erreur ici est un
    // défaut de Lingot, pas de l'application.
    sources(theme)
        .and_then(|(text, _)| parse(text).ok())
        .unwrap_or_default()
}

/// Le thème Aura d'ExhaustiveUI, tel qu'importé.
pub fn aura() -> Tokens {
    preset("aura")
}

/// Le thème que sert Lingot : le préréglage, puis les écarts de Lingot
/// communs à tous (`data/lingot.tokens` : contrastes et focus, rapport
/// n° 46), puis ceux du préréglage (`data/lingot-<nom>.tokens`, tranche 4) ;
/// une ligne remplace le jeton de même portée et de même clé.
pub fn lingot(theme: &str) -> Tokens {
    let Some((text, own)) = sources(theme) else {
        return Tokens::default();
    };
    let text = format!("{text}\n{}\n{own}", include_str!("../data/lingot.tokens"));
    parse(&text).unwrap_or_default()
}

/// Variable CSS de Tailwind 4 qui porte ce jeton, s'il en a une.
pub fn tailwind_var(token: &str) -> Option<String> {
    let named = match token {
        "primary.color" => Some("--color-primary"),
        "primary.hover.color" => Some("--color-primary-emphasis"),
        "primary.active.color" => Some("--color-primary-emphasis-alt"),
        "primary.contrast.color" => Some("--color-primary-contrast"),
        _ => None,
    };
    if let Some(n) = named {
        return Some(n.to_string());
    }
    let (head, shade) = token.split_once('.')?;
    if (PALETTES.contains(&head) || head == "primary") && SHADES.contains(&shade) {
        return Some(format!("--color-{head}-{shade}"));
    }
    if head == "surface" && (shade == "0" || SHADES.contains(&shade)) {
        return Some(format!("--color-surface-{shade}"));
    }
    if let Some(size) = token.strip_prefix("border.radius.")
        && matches!(size, "xs" | "sm" | "md" | "lg" | "xl")
    {
        return Some(format!("--radius-{size}"));
    }
    None
}

/// Le jeton que porte une variable de Tailwind 4 (l'inverse de
/// [`tailwind_var`]), pour en donner la valeur.
pub fn var_token(var: &str) -> Option<String> {
    let named = match var {
        "--color-primary" => Some("primary.color"),
        "--color-primary-emphasis" => Some("primary.hover.color"),
        "--color-primary-emphasis-alt" => Some("primary.active.color"),
        "--color-primary-contrast" => Some("primary.contrast.color"),
        _ => None,
    };
    if let Some(n) = named {
        return Some(n.to_string());
    }
    if let Some(size) = var.strip_prefix("--radius-") {
        let t = format!("border.radius.{size}");
        return tailwind_var(&t).map(|_| t);
    }
    let rest = var.strip_prefix("--color-")?;
    let (head, shade) = rest.rsplit_once('-')?;
    let t = format!("{head}.{shade}");
    tailwind_var(&t).map(|_| t)
}

/// Résolution des jetons pour une application : thème, couleur primaire.
pub struct Resolver<'a> {
    tokens: &'a Tokens,
    /// Palette de la couleur primaire (`emerald` pour Aura).
    primary: String,
}

impl<'a> Resolver<'a> {
    pub fn new(tokens: &'a Tokens, primary: &str) -> Self {
        Resolver {
            tokens,
            primary: primary.to_string(),
        }
    }

    /// Valeur écrite d'un jeton dans un mode, avant résolution.
    fn raw(&self, key: &str, scheme: Scheme) -> Option<String> {
        if let Some(shade) = key.strip_prefix("primary.")
            && SHADES.contains(&shade)
        {
            return Some(format!("{{{}.{shade}}}", self.primary));
        }
        let mode = match scheme {
            Scheme::Light => &self.tokens.light,
            Scheme::Dark => &self.tokens.dark,
        };
        // Un écart de Lingot propre à une palette (`primary.color@amber`,
        // tranche 4) passe avant le jeton commun à toutes.
        let own = format!("{key}@{}", self.primary);
        mode.get(&own)
            .or_else(|| self.tokens.common.get(&own))
            .or_else(|| mode.get(key))
            .or_else(|| self.tokens.common.get(key))
            .or_else(|| self.tokens.prim.get(key))
            .cloned()
    }

    /// Le jeton existe-t-il dans ce mode ?
    pub fn exists(&self, key: &str, scheme: Scheme) -> bool {
        self.raw(key, scheme).is_some()
    }

    /// Valeur entièrement résolue, sans variable : ce que vaut le jeton.
    pub fn literal(&self, key: &str, scheme: Scheme) -> Result<String, TokenError> {
        let mut stack = Vec::new();
        self.expand_ref(key, scheme, &mut stack, false, &mut BTreeSet::new(), "")
    }

    /// Valeur où les jetons nommés par Tailwind restent des variables
    /// (`var(--color-surface-300)`) ; `vars` reçoit celles-ci.
    pub fn linked(&self, key: &str, scheme: Scheme, vars: &mut BTreeSet<String>) -> Result<String, TokenError> {
        let mut stack = Vec::new();
        self.expand_ref(key, scheme, &mut stack, true, vars, "")
    }

    fn expand_ref(
        &self,
        key: &str,
        scheme: Scheme,
        stack: &mut Vec<String>,
        link: bool,
        vars: &mut BTreeSet<String>,
        from: &str,
    ) -> Result<String, TokenError> {
        if link
            && !stack.is_empty()
            && let Some(var) = tailwind_var(key)
        {
            vars.insert(var.clone());
            return Ok(format!("var({var})"));
        }
        if stack.iter().any(|k| k == key) {
            let mut chain = stack.clone();
            chain.push(key.to_string());
            return Err(TokenError::Cycle(chain));
        }
        let Some(raw) = self.raw(key, scheme) else {
            return Err(TokenError::Unknown {
                token: key.to_string(),
                from: from.to_string(),
            });
        };
        stack.push(key.to_string());
        let out = self.expand_value(&raw, scheme, stack, link, vars);
        stack.pop();
        out
    }

    /// Remplace chaque `{ref}` d'une valeur.
    fn expand_value(
        &self,
        raw: &str,
        scheme: Scheme,
        stack: &mut Vec<String>,
        link: bool,
        vars: &mut BTreeSet<String>,
    ) -> Result<String, TokenError> {
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                out.push_str(&rest[open..]);
                return Ok(out);
            };
            let from = stack.last().cloned().unwrap_or_default();
            out.push_str(&self.expand_ref(&after[..close], scheme, stack, link, vars, &from)?);
            rest = &after[close + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

/// Ce que vaut chaque jeton employé, par mode : la table des variables
/// d'une feuille. Une valeur identique dans les deux modes s'écrit telle
/// quelle à sa place ; une valeur qui change devient une variable `--ui-*`
/// (ou la variable de Tailwind du jeton), définie une fois par mode.
#[derive(Debug, Default)]
pub struct Vars {
    /// `--nom` → (valeur claire, valeur sombre).
    pub defs: BTreeMap<String, (String, String)>,
    /// Variables de Tailwind lues (`--color-…`, `--radius-…`).
    pub tailwind: BTreeSet<String>,
}

/// Les modes de couleur d'une application (`[ui] dark`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Clair et sombre selon `prefers-color-scheme`.
    Auto,
    Light,
    Dark,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "auto" => Some(Mode::Auto),
            "light" => Some(Mode::Light),
            "dark" => Some(Mode::Dark),
            _ => None,
        }
    }

    /// Les modes dont les valeurs comptent.
    fn schemes(self) -> (Scheme, Scheme) {
        match self {
            Mode::Auto => (Scheme::Light, Scheme::Dark),
            Mode::Light => (Scheme::Light, Scheme::Light),
            Mode::Dark => (Scheme::Dark, Scheme::Dark),
        }
    }
}

/// Un thème offert au visiteur (`[ui] themes`, #46) : un préréglage, seul
/// (il suit alors `[ui] dark`) ou fixé en clair ou en sombre, `aura-light`,
/// `aura-dark`. `None` : nom inconnu.
pub fn offered(name: &str) -> Option<(&str, Option<Mode>)> {
    let (base, mode) = match name.rsplit_once('-') {
        Some((base, "light")) => (base, Some(Mode::Light)),
        Some((base, "dark")) => (base, Some(Mode::Dark)),
        _ => (name, None),
    };
    THEMES.contains(&base).then_some((base, mode))
}

impl Resolver<'_> {
    /// La valeur à écrire à la place de `dt('key')` dans le CSS d'un
    /// composant. Une chaîne de jetons qui ne fait que renvoyer à un autre,
    /// la même dans les deux modes, est suivie : `inputtext.border.color`
    /// et `select.border.color` partagent `--ui-form-field-border-color`.
    pub fn dt(&self, key: &str, mode: Mode, vars: &mut Vars) -> Result<String, TokenError> {
        let (a, b) = mode.schemes();
        let mut key = key.to_string();
        let mut seen: Vec<String> = Vec::new();
        loop {
            if let Some(var) = tailwind_var(&key) {
                vars.tailwind.insert(var.clone());
                return Ok(format!("var({var})"));
            }
            if seen.contains(&key) {
                seen.push(key);
                return Err(TokenError::Cycle(seen));
            }
            let (ra, rb) = (self.raw(&key, a), self.raw(&key, b));
            let from = seen.last().cloned().unwrap_or_default();
            let (Some(ra), Some(rb)) = (ra, rb) else {
                return Err(TokenError::Unknown { token: key, from });
            };
            seen.push(key.clone());
            let single = |r: &str| {
                r.strip_prefix('{')
                    .and_then(|x| x.strip_suffix('}'))
                    .filter(|x| !x.contains(['{', '}']))
                    .map(str::to_string)
            };
            match (single(&ra), single(&rb)) {
                (Some(x), Some(y)) if x == y => {
                    key = x;
                    continue;
                }
                _ => {}
            }
            let mut used = BTreeSet::new();
            let va = self.linked(&key, a, &mut used)?;
            let vb = self.linked(&key, b, &mut used)?;
            vars.tailwind.extend(used);
            if va == vb {
                return Ok(va);
            }
            let name = format!("--ui-{}", key.replace('.', "-"));
            vars.defs.insert(name.clone(), (va, vb));
            return Ok(format!("var({name})"));
        }
    }

    /// Valeur d'une variable de Tailwind tirée du thème, par mode : un
    /// littéral (`#047857`).
    pub fn tailwind_value(&self, var: &str, scheme: Scheme) -> Option<Result<String, TokenError>> {
        let token = var_token(var)?;
        Some(self.literal(&token, scheme))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> Tokens {
        parse(text).unwrap()
    }

    #[test]
    fn the_bundled_theme_parses_and_resolves() {
        let t = aura();
        let r = Resolver::new(&t, "emerald");
        assert_eq!(r.literal("primary.color", Scheme::Light).unwrap(), "#047857");
        assert_eq!(r.literal("primary.color", Scheme::Dark).unwrap(), "#34d399");
        assert_eq!(r.literal("form.field.border.color", Scheme::Light).unwrap(), "#cbd5e1");
        assert_eq!(r.literal("form.field.border.color", Scheme::Dark).unwrap(), "#52525b");
        // Chaque jeton du fichier se résout dans les deux modes.
        for map in [&t.common, &t.light, &t.dark] {
            for key in map.keys() {
                for s in [Scheme::Light, Scheme::Dark] {
                    if r.exists(key, s) {
                        r.literal(key, s).unwrap_or_else(|e| panic!("{key}: {e}"));
                    }
                }
            }
        }
    }

    #[test]
    fn the_primary_palette_is_chosen_by_the_application() {
        let t = aura();
        let r = Resolver::new(&t, "indigo");
        assert_eq!(r.literal("primary.500", Scheme::Light).unwrap(), "#6366f1");
        assert_eq!(
            r.literal("button.primary.background", Scheme::Light).unwrap(),
            "#4338ca"
        );
    }

    #[test]
    fn an_unknown_reference_is_named() {
        let t = tokens("c a.b {c.d}\n");
        let r = Resolver::new(&t, "emerald");
        assert_eq!(
            r.literal("a.b", Scheme::Light),
            Err(TokenError::Unknown {
                token: "c.d".into(),
                from: "a.b".into()
            })
        );
    }

    #[test]
    fn a_reference_cycle_is_found() {
        let t = tokens("c a {b}\nc b 1px {c}\nl c {a}\n");
        let r = Resolver::new(&t, "emerald");
        match r.literal("a", Scheme::Light) {
            Err(TokenError::Cycle(chain)) => assert_eq!(chain, vec!["a", "b", "c", "a"]),
            other => panic!("{other:?}"),
        }
        // En mode sombre, `c` n'existe pas : la boucle n'a pas lieu.
        assert!(matches!(r.literal("a", Scheme::Dark), Err(TokenError::Unknown { .. })));
        let mut vars = Vars::default();
        assert!(matches!(r.dt("a", Mode::Light, &mut vars), Err(TokenError::Cycle(_))));
    }

    #[test]
    fn tailwind_names_stay_variables() {
        let t = aura();
        let r = Resolver::new(&t, "emerald");
        let mut vars = Vars::default();
        // Même référence dans les deux modes : la variable de Tailwind.
        assert_eq!(
            r.dt("button.primary.background", Mode::Auto, &mut vars).unwrap(),
            "var(--color-primary)"
        );
        // Valeur propre à chaque mode : une variable partagée, nommée
        // d'après le premier jeton qui diverge.
        assert_eq!(
            r.dt("inputtext.border.color", Mode::Auto, &mut vars).unwrap(),
            "var(--ui-form-field-border-color)"
        );
        assert_eq!(
            r.dt("select.border.color", Mode::Auto, &mut vars).unwrap(),
            "var(--ui-form-field-border-color)"
        );
        assert_eq!(
            vars.defs["--ui-form-field-border-color"],
            (
                "var(--color-surface-300)".to_string(),
                "var(--color-surface-600)".to_string()
            )
        );
        assert!(vars.tailwind.contains("--color-surface-600"));
        // Constante : écrite telle quelle.
        assert_eq!(r.dt("button.gap", Mode::Auto, &mut vars).unwrap(), "0.5rem");
        assert_eq!(
            r.dt("button.border.radius", Mode::Auto, &mut vars).unwrap(),
            "var(--radius-md)"
        );
        // Un seul mode : rien ne varie.
        let mut light = Vars::default();
        assert_eq!(
            r.dt("inputtext.border.color", Mode::Light, &mut light).unwrap(),
            "var(--color-surface-300)"
        );
        assert!(light.defs.is_empty());
    }

    /// Luminance relative (WCAG 2) d'une couleur `#rrggbb`.
    fn luminance(hex: &str) -> f64 {
        let c = |i: usize| {
            let v = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(1) + 0.7152 * c(3) + 0.0722 * c(5)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn lingot_raises_the_contours_to_three_to_one() {
        // Rapport n° 46, M5 : contours des champs, piste de l'interrupteur
        // éteint, contour invalide et anneau de focus, contre le fond de la
        // page et celui d'un champ, dans les deux modes, pour chaque
        // couleur primaire.
        let t = lingot("aura");
        for primary in PALETTES {
            let r = Resolver::new(&t, primary);
            for s in [Scheme::Light, Scheme::Dark] {
                let lit = |k: &str| r.literal(k, s).unwrap();
                let grounds = [lit("content.background"), lit("form.field.background")];
                for key in [
                    "form.field.border.color",
                    "toggleswitch.background",
                    "form.field.invalid.border.color",
                    "form.field.focus.ring.color",
                ] {
                    for g in &grounds {
                        let ratio = contrast(&lit(key), g);
                        assert!(ratio >= 3.0, "{primary} {s:?} {key} on {g}: {ratio:.2}");
                    }
                }
            }
        }
        // Le focus d'un champ garde un anneau (B7).
        let r = Resolver::new(&t, "indigo");
        assert_eq!(r.literal("form.field.focus.ring.width", Scheme::Light).unwrap(), "2px");
        assert_eq!(r.literal("form.field.focus.ring.style", Scheme::Dark).unwrap(), "solid");
    }

    /// Couleur `[r, g, b, a]` (0 à 1) d'une valeur résolue : `#rgb`,
    /// `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()`, `transparent` et
    /// `color-mix(in srgb, X, transparent N%)`, les formes que les
    /// préréglages emploient pour une couleur.
    fn rgba(v: &str) -> Option<[f64; 4]> {
        let v = v.trim();
        if v == "transparent" {
            return Some([0.0, 0.0, 0.0, 0.0]);
        }
        if let Some(h) = v.strip_prefix('#') {
            let h: String = if h.len() == 3 {
                h.chars().flat_map(|c| [c, c]).collect()
            } else {
                h.into()
            };
            let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|x| f64::from(x) / 255.0);
            let a = if h.len() == 8 { n(6)? } else { 1.0 };
            return Some([n(0)?, n(2)?, n(4)?, a]);
        }
        if let Some(inner) = v.strip_prefix("color-mix(in srgb,").and_then(|x| x.strip_suffix(')')) {
            let (color, rest) = inner.rsplit_once(',')?;
            let pct: f64 = rest
                .trim()
                .strip_prefix("transparent")?
                .trim()
                .strip_suffix('%')?
                .parse()
                .ok()?;
            let mut c = rgba(color)?;
            c[3] *= 1.0 - pct / 100.0;
            return Some(c);
        }
        let inner = v
            .strip_prefix("rgba(")
            .or_else(|| v.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let p: Vec<f64> = inner.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        Some([p[0] / 255.0, p[1] / 255.0, p[2] / 255.0, *p.get(3).unwrap_or(&1.0)])
    }

    /// `top` posé sur `ground` (opaque).
    fn over(top: [f64; 4], ground: [f64; 4]) -> [f64; 4] {
        let a = top[3];
        [0, 1, 2]
            .map(|i| top[i] * a + ground[i] * (1.0 - a))
            .into_iter()
            .chain([1.0])
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }

    fn lum(c: [f64; 4]) -> f64 {
        let f = |v: f64| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }

    fn ratio(a: [f64; 4], b: [f64; 4]) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Les jetons de couleur que lisent les feuilles de Lingot.
    fn read_by_sheets() -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        for text in [
            include_str!("../data/native.css"),
            include_str!("../data/rich.css"),
            include_str!("../data/data.css"),
            include_str!("../data/datepicker.css"),
            include_str!("../data/editor.css"),
            include_str!("../data/base.css"),
            include_str!("../data/exhaustive/button.css"),
            include_str!("../data/exhaustive/inputtext.css"),
            include_str!("../data/exhaustive/textarea.css"),
            include_str!("../data/exhaustive/tag.css"),
            include_str!("../data/exhaustive/badge.css"),
            include_str!("../data/exhaustive/avatar.css"),
        ] {
            let mut rest = text;
            while let Some(at) = rest.find("dt('") {
                let tail = &rest[at + 4..];
                let end = tail.find('\'').unwrap_or(0);
                keys.insert(tail[..end].to_string());
                rest = &tail[end..];
            }
        }
        keys
    }

    /// Les paires (texte, fond) d'un thème que les feuilles affichent au
    /// repos ou au focus : chaque `X.color` lu dont `X.background` existe
    /// (sinon le fond du contenu), les variantes `outlined` et `text` des
    /// boutons, le texte atténué, l'indication d'un champ. Survol, appui et
    /// état désactivé sont exclus : le WCAG 1.4.3 ne vise ni les états
    /// passagers ni les contrôles inactifs (rapport n° 46, B8).
    fn text_pairs(t: &Tokens) -> Vec<(String, String)> {
        let read = read_by_sheets();
        let known = |k: &str| t.common.contains_key(k) || t.light.contains_key(k) || t.dark.contains_key(k);
        let mut pairs = vec![
            ("text.color".to_string(), "content.background".to_string()),
            ("text.muted.color".into(), "content.background".into()),
            ("form.field.placeholder.color".into(), "form.field.background".into()),
            ("form.field.color".into(), "form.field.background".into()),
        ];
        // États choisis (pas des appuis) : l'onglet ouvert, l'en-tête
        // d'accordéon ouvert, l'étape courante, la colonne triée.
        for (fg, bg) in [
            ("tabs.tab.active.color", "tabs.tab.background"),
            ("accordion.header.active.color", "accordion.header.active.background"),
            ("steps.item.label.active.color", "content.background"),
            ("steps.item.number.active.color", "steps.item.number.active.background"),
            (
                "datatable.header.cell.selected.color",
                "datatable.header.cell.selected.background",
            ),
        ] {
            if known(fg) && known(bg) {
                pairs.push((fg.into(), bg.into()));
            }
        }
        for key in &read {
            let Some(base) = key.strip_suffix(".color") else {
                continue;
            };
            if [
                ".hover",
                ".active",
                ".disabled",
                ".border",
                ".icon",
                ".shadow",
                "ring",
                "separator",
                "mask",
            ]
            .iter()
            .any(|x| base.contains(x))
            {
                continue;
            }
            let bg = format!("{base}.background");
            if known(&bg) {
                pairs.push((key.clone(), bg));
            } else if base.starts_with("button.outlined.")
                || base.starts_with("button.text.")
                || base.starts_with("button.link")
            {
                pairs.push((key.clone(), "content.background".into()));
            }
        }
        pairs.sort();
        pairs.dedup();
        pairs
    }

    /// Ratios sous le seuil, pour un thème : (palette, mode, texte, fond,
    /// ratio).
    fn aa_failures(theme: &str) -> Vec<String> {
        let t = lingot(theme);
        let mut out = Vec::new();
        let pairs = text_pairs(&t);
        for primary in PALETTES {
            let r = Resolver::new(&t, primary);
            for s in [Scheme::Light, Scheme::Dark] {
                let color = |k: &str| r.literal(k, s).ok().and_then(|v| rgba(&v));
                let page = color("content.background").unwrap();
                for (fg, bg) in &pairs {
                    let (Some(f), Some(b)) = (color(fg), color(bg)) else {
                        continue;
                    };
                    let ground = over(b, page);
                    let x = ratio(over(f, ground), ground);
                    if x < 4.5 {
                        out.push(format!("{theme} {primary} {s:?} {fg} on {bg}: {x:.2}"));
                    }
                }
                let field = over(color("form.field.background").unwrap(), page);
                for key in [
                    "form.field.border.color",
                    "toggleswitch.background",
                    "form.field.invalid.border.color",
                    "form.field.focus.ring.color",
                ] {
                    let c = color(key).unwrap();
                    for g in [page, field] {
                        let x = ratio(over(c, g), g);
                        if x < 3.0 {
                            out.push(format!("{theme} {primary} {s:?} {key} (non-text): {x:.2}"));
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn every_theme_keeps_aa_contrast() {
        // Tranche 4 (9 décembre 2026) : texte 4,5:1, contours 3:1, en clair
        // et en sombre, pour chaque préréglage et chaque couleur primaire.
        let mut all = Vec::new();
        for theme in THEMES {
            assert!(!text_pairs(&lingot(theme)).is_empty());
            all.extend(aa_failures(theme));
        }
        assert!(all.is_empty(), "{} pairs under AA:\n{}", all.len(), all.join("\n"));
    }

    #[test]
    fn every_theme_resolves_every_token_it_reads() {
        for theme in THEMES {
            let t = lingot(theme);
            let r = Resolver::new(&t, "indigo");
            for key in read_by_sheets() {
                if key == "..." {
                    continue;
                }
                for s in [Scheme::Light, Scheme::Dark] {
                    r.literal(&key, s).unwrap_or_else(|e| panic!("{theme} {key}: {e}"));
                }
            }
        }
    }

    #[test]
    fn tailwind_variables_map_back_to_tokens() {
        assert_eq!(var_token("--color-red-500").as_deref(), Some("red.500"));
        assert_eq!(var_token("--color-surface-0").as_deref(), Some("surface.0"));
        assert_eq!(var_token("--color-primary").as_deref(), Some("primary.color"));
        assert_eq!(var_token("--radius-md").as_deref(), Some("border.radius.md"));
        assert_eq!(var_token("--radius-2xl"), None);
        assert_eq!(var_token("--color-white"), None);
        let t = aura();
        let r = Resolver::new(&t, "emerald");
        assert_eq!(
            r.tailwind_value("--color-surface-0", Scheme::Dark).unwrap().unwrap(),
            "#ffffff"
        );
        assert_eq!(r.tailwind_value("--radius-md", Scheme::Light).unwrap().unwrap(), "6px");
    }
}
