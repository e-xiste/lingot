//! Jetons du thème : lecture de `data/aura.tokens` et résolution des
//! références `{a.b.c}` à la compilation.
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

/// Les thèmes connus. Aura seul dans cette tranche.
pub const THEMES: &[&str] = &["aura"];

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

/// Lit le format de `data/aura.tokens` : `<portée> <clé> <valeur>`.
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

/// Le thème Aura d'ExhaustiveUI, tel qu'importé.
pub fn aura() -> Tokens {
    // Données du dépôt, vérifiées par les essais : une erreur ici est un
    // défaut de Lingot, pas de l'application.
    parse(include_str!("../data/aura.tokens")).unwrap_or_default()
}

/// Le thème que sert Lingot : Aura, puis les écarts de Lingot
/// (`data/lingot.tokens` : contrastes et focus, rapport n° 46), qui
/// remplacent les jetons de même portée et de même clé.
pub fn lingot() -> Tokens {
    let text = concat!(
        include_str!("../data/aura.tokens"),
        "\n",
        include_str!("../data/lingot.tokens")
    );
    parse(text).unwrap_or_default()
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
        mode.get(key)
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
        let t = lingot();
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
