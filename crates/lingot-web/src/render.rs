//! Rendu d'une page : exécution des instructions du gabarit compilé. Le
//! contexte d'échappement de chaque sortie a été fixé à la compilation.

use crate::text::{esc_attr, esc_text, parse_pairs, pct_encode};
use lingot_check::ir::*;
use lingot_store::value::write_text;
use std::borrow::Cow;

pub mod chart;
mod scheduler;

/// Résultat d'un `load`.
pub enum LoadData {
    One(Vec<Value>),
    /// Lignes, curseur suivant, curseur de la page précédente (signés).
    Rows(Vec<Vec<Value>>, Option<String>, Option<String>),
}

pub struct Render<'a> {
    pub program: &'a Program,
    pub enums: &'a [Vec<String>],
    pub loads: &'a [LoadData],
    pub params: &'a [Value],
    pub user: Option<u64>,
    pub path: &'a str,
    /// Chemin et chaîne de requête de la page : où revenir après une action.
    pub back: &'a str,
    /// Chaîne de requête de la page, entière (rapport n° 49, B7) : les liens
    /// de tri et de pagination en recopient les paramètres déclarés, même
    /// au-delà des 2 048 octets de `back`.
    pub query: &'a str,
    /// Paramètres déclarés de la page, et rangs de ceux écartés par leur
    /// `else 'code'` : les liens de tri et de pagination ne recopient que
    /// les premiers, moins les seconds (rapport n° 48, B4). `None` : tous.
    pub page_params: Option<(&'a [ParamDef], &'a [usize])>,
    /// Segments de la route reconnue (rapport n° 51, M2) : d'eux, et des
    /// valeurs de `params`, se rebâtit l'adresse de la page dans une autre
    /// langue. Vide sur une page d'erreur.
    pub segs: &'a [Seg],
    /// Paramètre de la page qui porte le numéro d'une liste numérotée
    /// (`Page::canonical_page`) : gardé dans le `canonical` au-delà de 1.
    pub canonical_page: Option<usize>,
    pub error: Option<&'a str>,
    pub result: &'a [(String, String)],
    /// `request.error_field` : le paramètre en cause du dernier échec.
    pub error_field: Option<&'a str>,
    /// `request.retry_after` : secondes avant la prochaine place, après un
    /// `rate_limited` d'un débit déclaré.
    pub retry_after: Option<i64>,
    /// Action du dernier échec, et rang du formulaire envoyé parmi ceux de
    /// cette action (`_form`, 1 s'il manquait) : seuls les champs `ui` de
    /// ce formulaire-là sont marqués (rapport n° 46, H1).
    pub error_form: Option<(&'a str, u32)>,
    /// `request.input.<nom>` : les valeurs saisies lors du dernier échec.
    pub input: &'a [(String, String)],
    /// HTML de l'erreur placé par [`Op::Slot`] (bâti par le serveur, déjà
    /// échappé). Vide hors d'une page d'erreur.
    pub slot: &'a str,
    pub csrf: &'a str,
    /// Langue de la requête : rang dans `program.i18n.langs` (0 sans
    /// traductions).
    pub lang: usize,
    /// Thème de la requête (tranche 4) : rang dans
    /// `Stylesheet::offered` (0 : `[ui] theme`).
    pub theme: usize,
}

static NULL: Value = Value::Null;

/// Un chargement en JSON, sous la forme de l'API : un objet pour une vue
/// `returns one`, sinon `{"rows": [...], "next_cursor": ...}`.
pub fn load_json(load: &LoadData, fields: &[Field], one: bool, enums: &[Vec<String>]) -> String {
    let mut out = String::with_capacity(1024);
    match load {
        LoadData::One(row) => lingot_exec::bind::json_object(row, fields, enums, &mut out),
        // Rapport n° 60, m6 : le chargement `returns one` d'une mise en
        // page, sans ligne (visiteur sans session) : `null`, pas une liste.
        LoadData::Rows(..) if one => out.push_str("null"),
        LoadData::Rows(rows, next, _) => {
            out.push_str("{\"rows\":");
            lingot_exec::bind::json_rows(rows, fields, enums, &mut out);
            out.push_str(",\"next_cursor\":");
            match next {
                Some(c) => out.push_str(&lingot_syntax::diag::json_str(c)),
                None => out.push_str("null"),
            }
            out.push('}');
        }
    }
    out
}

/// Formulaires d'action rendus jusqu'ici : combien par action, et le
/// dernier ouvert (action, rang), auquel appartiennent les champs qui le
/// suivent (un formulaire HTML n'en contient pas d'autre).
#[derive(Default)]
struct Forms {
    count: Vec<u32>,
    open: Option<(usize, u32)>,
    /// Liens d'un `ui="steps"` vers l'adresse servie, jusqu'à sa fin : où
    /// écrire la marque, et combien de paramètres le lien nomme.
    steps: Vec<(usize, usize)>,
}

impl<'a> Render<'a> {
    pub fn page(&self, page: &'a Page) -> String {
        self.template(&page.template, page.nvars)
    }

    /// Rendu d'un gabarit compilé : une page, ou une mise en page d'erreur.
    pub fn template(&self, template: &'a [Op], nvars: usize) -> String {
        let mut out = String::with_capacity(8192);
        let mut vars: Vec<&'a [Value]> = vec![&[]; nvars];
        let mut forms = Forms::default();
        self.ops(template, &mut vars, &mut forms, &mut out);
        out
    }

    fn value(&self, src: &'a Src, vars: &[&'a [Value]]) -> Cow<'a, Value> {
        match src {
            Src::LoadField { load, field } => match &self.loads[*load] {
                LoadData::One(row) => Cow::Borrowed(&row[*field]),
                LoadData::Rows(..) => Cow::Borrowed(&NULL),
            },
            Src::LoadRows { .. } => Cow::Borrowed(&NULL),
            Src::LoadCursor { load } => match &self.loads[*load] {
                LoadData::Rows(_, Some(c), _) => Cow::Owned(Value::text(c)),
                _ => Cow::Borrowed(&NULL),
            },
            Src::LoadPrev { load } => match &self.loads[*load] {
                LoadData::Rows(_, _, Some(c)) => Cow::Owned(Value::text(c)),
                _ => Cow::Borrowed(&NULL),
            },
            Src::LoadNextPage { load, param, max } => match (&self.loads[*load], self.params.get(*param)) {
                (LoadData::Rows(_, Some(_), _), Some(Value::Int(n))) if *n >= 1 && (*n as u64) < *max => {
                    Cow::Owned(Value::Int(n + 1))
                }
                _ => Cow::Borrowed(&NULL),
            },
            Src::LoadPrevPage { param } => match self.params.get(*param) {
                Some(Value::Int(n)) if *n > 1 => Cow::Owned(Value::Int(n - 1)),
                _ => Cow::Borrowed(&NULL),
            },
            Src::VarField { var, field } => Cow::Borrowed(vars[*var].get(*field).unwrap_or(&NULL)),
            Src::Param(i) => Cow::Borrowed(&self.params[*i]),
            Src::SessionUser => Cow::Owned(self.user.map_or(Value::Null, Value::Id)),
            Src::RequestPath => Cow::Owned(Value::text(self.path)),
            Src::RequestTheme => Cow::Owned(
                self.program
                    .stylesheet
                    .as_ref()
                    .and_then(|s| s.offered().nth(self.theme))
                    .map_or(Value::Null, Value::text),
            ),
            Src::RequestTarget => Cow::Owned(Value::text(self.back)),
            // Rapport n° 52, B7 : la section, premier segment de la route.
            // Rapport n° 53, m9 : un segment littéral, écrit dans la source ;
            // une route qui commence par un paramètre (`/{slug}`) n'a pas de
            // section, jamais la valeur choisie par le visiteur.
            Src::RequestSection => match self.segs.first() {
                Some(Seg::Lit(l)) => Cow::Owned(Value::text(l)),
                _ => Cow::Owned(Value::text("")),
            },
            // Rapport n° 52, B5 : l'adresse du `canonical`, faite de la
            // route reconnue, jamais de l'en-tête `Host`.
            Src::RequestUrl => match &self.program.config.seo {
                Some(seo) => {
                    let mut url = seo.origin.clone();
                    self.lang_prefix(self.lang, &mut url);
                    url.push_str(&self.bare_path());
                    Cow::Owned(Value::text(&url))
                }
                None => Cow::Borrowed(&NULL),
            },
            Src::RequestLang => Cow::Owned(
                self.program
                    .i18n
                    .as_ref()
                    .and_then(|i| i.langs.get(self.lang))
                    .map_or(Value::Null, |l| Value::text(&l.code)),
            ),
            Src::RequestError => Cow::Owned(self.error.map_or(Value::Null, Value::text)),
            Src::RequestErrorField => Cow::Owned(self.error_field.map_or(Value::Null, Value::text)),
            Src::RequestRetryAfter => Cow::Owned(self.retry_after.map_or(Value::Null, Value::Int)),
            Src::RequestInput(name) => Cow::Owned(
                self.input
                    .iter()
                    .find(|(k, _)| k == name)
                    .map_or(Value::Null, |(_, v)| Value::text(v)),
            ),
            Src::RequestResult(name) => Cow::Owned(
                self.result
                    .iter()
                    .find(|(k, _)| k == name)
                    .map_or(Value::Null, |(_, v)| Value::text(v)),
            ),
        }
    }

    fn rows(&self, src: &'a Src, vars: &[&'a [Value]]) -> &'a [Vec<Value>] {
        match src {
            Src::LoadRows { load } => match &self.loads[*load] {
                LoadData::Rows(rows, ..) => rows,
                LoadData::One(_) => &[],
            },
            Src::VarField { var, field } => match vars[*var].get(*field) {
                Some(Value::List(rows)) => rows,
                _ => &[],
            },
            Src::LoadField { load, field } => match &self.loads[*load] {
                LoadData::One(row) => match &row[*field] {
                    Value::List(rows) => rows,
                    _ => &[],
                },
                LoadData::Rows(..) => &[],
            },
            _ => &[],
        }
    }

    fn truthy(&self, src: &'a Src, vars: &[&'a [Value]]) -> bool {
        if matches!(src, Src::LoadRows { .. }) {
            return !self.rows(src, vars).is_empty();
        }
        match &*self.value(src, vars) {
            // Banc n° 1 (10 décembre 2026) : le nombre zéro est faux, comme
            // dans Handlebars (`{{#if me.unread}}` n'affiche pas « 0 »).
            Value::Null | Value::Bool(false) | Value::Int(0) => false,
            Value::Text(t) => !t.is_empty(),
            Value::List(l) => !l.is_empty(),
            _ => true,
        }
    }

    fn cond(&self, c: &'a Cond, vars: &[&'a [Value]], forms: &Forms) -> bool {
        match c {
            Cond::FailedForm => match (self.error_form, forms.open) {
                (Some((action, k)), Some((a, n))) => self.program.actions[a].name == action && k == n,
                _ => false,
            },
            Cond::Truthy(s) => self.truthy(s, vars),
            Cond::Eq(s, v) => *self.value(s, vars) == *v,
            Cond::EqSrc(a, b) => {
                let (x, y) = (self.value(a, vars), self.value(b, vars));
                !x.is_null() && *x == *y
            }
            Cond::Ord(s, op, v) => self.value(s, vars).compare(v).is_some_and(|o| op.holds(o)),
            Cond::OrdSrc(a, op, b) => self
                .value(a, vars)
                .compare(&self.value(b, vars))
                .is_some_and(|o| op.holds(o)),
            Cond::Const(b) => *b,
            Cond::Not(a) => !self.cond(a, vars, forms),
            Cond::And(a, b) => self.cond(a, vars, forms) && self.cond(b, vars, forms),
            Cond::Or(a, b) => self.cond(a, vars, forms) || self.cond(b, vars, forms),
        }
    }

    /// Tranche 3 : le chemin de la page et sa chaîne de requête, sans les
    /// paramètres `drop` ni ceux que `set` récrit, ni les valeurs vides
    /// (`null` pour la page), puis `set`. Chaque nom et chaque valeur est
    /// décodé puis encodé en pourcent : rien d'autre que `[A-Za-z0-9-._~%=&]`
    /// n'est écrit dans l'attribut.
    fn query(&self, drop: &[String], set: &[(String, QueryValue)], out: &mut String) {
        // Le chemin de la page, puis la requête. Rapport n° 48, B4 : quand
        // l'adresse entière est trop longue pour `back` (2 048 octets), le
        // chemin de la page reste, seule la requête est perdue ; et seuls
        // les paramètres que la page déclare sont recopiés.
        // Rapport n° 49, B7 : la requête vient de la page elle-même, pas de
        // `back` (borné à 2 048 octets) ; seuls ses paramètres déclarés
        // reviennent, décodés puis réencodés.
        let path = match self.back.split_once('?') {
            Some((p, _)) => p,
            None if crate::text::safe_local(self.path) => self.path,
            None => self.back,
        };
        esc_attr(path, out);
        let mut first = true;
        self.declared_pairs(drop, set, &mut first, out);
        let mut pair = |k: &str, v: &str, out: &mut String| {
            out.push_str(if first { "?" } else { "&amp;" });
            first = false;
            pct_encode(k, out);
            out.push('=');
            pct_encode(v, out);
        };
        for (k, v) in set {
            match v {
                QueryValue::Text(t) => pair(k, t, out),
                QueryValue::Cursor(load) => {
                    if let LoadData::Rows(_, Some(c), _) = &self.loads[*load] {
                        pair(k, c, out);
                    }
                }
                QueryValue::Before(load) => {
                    if let LoadData::Rows(_, _, Some(c)) = &self.loads[*load] {
                        pair(k, c, out);
                    }
                }
            }
        }
    }

    /// Langue dans le chemin : `/<code>` de la langue `lang`, rien pour la
    /// première.
    fn lang_prefix(&self, lang: usize, out: &mut String) {
        let cfg = &self.program.config;
        if cfg.lang_path
            && lang > 0
            && let Some(code) = cfg.languages.get(lang)
        {
            out.push('/');
            out.push_str(code);
        }
    }

    /// Le chemin de la page sans le préfixe de sa langue (`/en/docs` donne
    /// `/docs`, `/en/` donne `/`), rebâti depuis la route reconnue (rapport
    /// n° 51, M2) : ses segments littéraux, et la valeur de chaque paramètre
    /// de chemin réencodée. Jamais le chemin brut de la requête, qui peut
    /// porter `//` ou `\`. Une page d'erreur n'a pas de route : `/`.
    /// Le lien d'une étape mène-t-il à l'adresse servie : chaque paramètre
    /// de sa requête vaut celui de la page (sa valeur par défaut comprise).
    /// Rend le nombre de paramètres comparés (rapport n° 64, M3).
    fn step_score(&self, query: &str) -> Option<usize> {
        let pairs = parse_pairs(&query.replace("&amp;", "&"))?;
        let asked = parse_pairs(self.query).unwrap_or_default();
        for (k, v) in &pairs {
            let declared = self
                .page_params
                .and_then(|(ps, _)| ps.iter().position(|p| p.name == *k).map(|i| (i, ps[i].ty)));
            let have = match declared {
                Some((i, ty)) => {
                    let mut text = String::new();
                    match self.params.get(i) {
                        Some(Value::Null) | None => {}
                        Some(value) => write_text(value, ty, self.enums, &mut text),
                    }
                    text
                }
                None => asked
                    .iter()
                    .rev()
                    .find(|a| a.0 == *k)
                    .map(|a| a.1.clone())
                    .unwrap_or_default(),
            };
            if have != *v {
                return None;
            }
        }
        Some(pairs.len())
    }

    fn bare_path(&self) -> String {
        let mut out = String::new();
        for seg in self.segs {
            out.push('/');
            match seg {
                Seg::Lit(l) => out.push_str(l),
                Seg::Param(i) => {
                    let mut text = String::new();
                    if let (Some(v), Some((defs, _))) = (self.params.get(*i), self.page_params) {
                        write_text(v, defs[*i].ty, self.enums, &mut text);
                    }
                    // `.` et `..` seuls ne sont pas des segments : encodés.
                    if text.bytes().all(|b| b == b'.') {
                        for _ in 0..text.len() {
                            out.push_str("%2E");
                        }
                    } else {
                        pct_encode(&text, &mut out);
                    }
                }
            }
        }
        if out.is_empty() {
            out.push('/');
        }
        out
    }

    /// Les paramètres déclarés de la chaîne de requête de la page, décodés
    /// puis réencodés, sans ceux écartés par leur `else`, ni ceux de `drop`
    /// et `set`, ni les valeurs vides. Rapport n° 51, m7 : un paramètre que
    /// la page ne déclare pas n'est jamais recopié.
    fn declared_pairs(&self, drop: &[String], set: &[(String, QueryValue)], first: &mut bool, out: &mut String) {
        let Some((ps, dropped)) = self.page_params else { return };
        for (k, v) in parse_pairs(self.query).unwrap_or_default() {
            if v.is_empty()
                || drop.contains(&k)
                || set.iter().any(|s| s.0 == k)
                || ps.iter().position(|p| p.name == k).is_none_or(|i| dropped.contains(&i))
            {
                continue;
            }
            out.push_str(if *first { "?" } else { "&amp;" });
            *first = false;
            pct_encode(&k, out);
            out.push('=');
            pct_encode(&v, out);
        }
    }

    /// `<link rel="canonical">` et les `<link rel="alternate" hreflang>` de
    /// la page, `x-default` (la première langue) compris, en adresses
    /// absolues sur `[seo] origin`. Rien sur une page d'erreur.
    fn head_links(&self, out: &mut String) {
        let cfg = &self.program.config;
        let (Some(seo), true) = (cfg.seo.as_ref(), self.page_params.is_some()) else {
            return;
        };
        let bare = self.bare_path();
        let bare = bare.as_str();
        let link = |rel: &str, lang: Option<(usize, &str)>, out: &mut String| {
            out.push_str("<link rel=\"");
            out.push_str(rel);
            out.push('"');
            if let Some((_, code)) = lang {
                out.push_str(" hreflang=\"");
                out.push_str(code);
                out.push('"');
            }
            out.push_str(" href=\"");
            out.push_str(&seo.origin);
            self.lang_prefix(lang.map_or(self.lang, |l| l.0), out);
            esc_attr(bare, out);
            out.push_str("\">");
        };
        // La page N d'une liste numérotée (30 décembre 2026) : son
        // `canonical`, et lui seul, garde `?page=N` au-delà de 1 ; un tri ou
        // un filtre désigne l'adresse nue.
        let numbered = self.canonical_page.and_then(|i| match self.params.get(i) {
            Some(Value::Int(n)) if *n > 1 => Some(*n),
            _ => None,
        });
        match numbered {
            // Le paramètre s'appelle toujours `page` (E0212).
            Some(n) => {
                out.push_str("<link rel=\"canonical\" href=\"");
                out.push_str(&seo.origin);
                self.lang_prefix(self.lang, out);
                esc_attr(bare, out);
                out.push_str("?page=");
                out.push_str(&n.to_string());
                out.push_str("\">");
            }
            None => link("canonical", None, out),
        }
        // Une seule langue, ou la langue hors du chemin : le `canonical`
        // seul (30 décembre 2026).
        if !cfg.lang_path {
            return;
        }
        for (i, code) in cfg.languages.iter().enumerate() {
            link("alternate", Some((i, code)), out);
        }
        link("alternate", Some((0, "x-default")), out);
    }

    fn ops(&self, ops: &'a [Op], vars: &mut Vec<&'a [Value]>, forms: &mut Forms, out: &mut String) {
        for op in ops {
            match op {
                Op::Text(t) => out.push_str(t),
                Op::Out { src, ty, ctx } => {
                    let v = self.value(src, vars);
                    match (&*v, ctx) {
                        (Value::Null, _) => {}
                        (Value::Text(t), EscCtx::Text | EscCtx::Field) => esc_text(t, out),
                        (Value::Text(t), EscCtx::Attr) => esc_attr(t, out),
                        (Value::Text(t), EscCtx::Url) => pct_encode(t, out),
                        // `{{markdown x}}` : HTML d'une liste fermée de
                        // balises, chaque caractère du texte échappé.
                        (Value::Text(t), EscCtx::Markdown) => lingot_ui::markdown::render(t, out),
                        (Value::Text(t), EscCtx::MarkdownEditorial) => lingot_ui::markdown::render_editorial(t, out),
                        // L'image d'une page (30 décembre 2026) : un chemin
                        // de même origine, derrière `[seo] origin` ; toute
                        // autre valeur n'écrit rien (jamais une adresse
                        // choisie ailleurs, ni `https://site@autre`).
                        (Value::Text(t), EscCtx::OriginPath) => {
                            if let Some(seo) = &self.program.config.seo
                                && lingot_syntax::template::local_path_ok(t)
                            {
                                esc_attr(&seo.origin, out);
                                esc_attr(t, out);
                            }
                        }
                        (_, EscCtx::OriginPath) => {}
                        // `{{#jsonld}}` : du texte JSON dans un `<script>`.
                        (Value::Text(t), EscCtx::Json) => esc_json(t, out),
                        (v, EscCtx::Json) => {
                            let mut s = String::new();
                            write_text(v, *ty, self.enums, &mut s);
                            esc_json(&s, out);
                        }
                        (v, EscCtx::Url) => {
                            let mut s = String::new();
                            write_text(v, *ty, self.enums, &mut s);
                            pct_encode(&s, out);
                        }
                        // Nombres, booléens, dates, valeurs d'énumération :
                        // leur forme texte n'a aucun caractère à échapper.
                        (v, _) => write_text(v, *ty, self.enums, out),
                    }
                }
                Op::Fmt { src, kind } => {
                    let v = self.value(src, vars);
                    match (kind, &*v) {
                        (FmtOp::Date(locale), Value::Date(_) | Value::Ts(_)) => {
                            let at = locale.or_else(|| {
                                let i18n = self.program.i18n.as_ref()?;
                                Some(i18n.langs[self.lang.min(i18n.langs.len() - 1)].locale)
                            });
                            let loc = &lingot_check::i18n::LOCALES[at.unwrap_or(0)];
                            match &*v {
                                Value::Date(d) => loc.date(*d, out),
                                Value::Ts(t) => {
                                    let tz = lingot_store::tz::current();
                                    loc.datetime(lingot_store::tz::local_secs(tz.as_deref(), *t), out)
                                }
                                _ => {}
                            }
                        }
                        (FmtOp::Money { currency, locale }, Value::Int(n)) => {
                            let at = locale.or_else(|| {
                                let i18n = self.program.i18n.as_ref()?;
                                Some(i18n.langs[self.lang.min(i18n.langs.len() - 1)].locale)
                            });
                            let loc = &lingot_check::i18n::LOCALES[at.unwrap_or(0)];
                            loc.money(*n, &lingot_check::i18n::CURRENCIES[*currency], out);
                        }
                        (FmtOp::Number { locale, scale }, Value::Int(n)) => {
                            let at = locale.or_else(|| {
                                let i18n = self.program.i18n.as_ref()?;
                                Some(i18n.langs[self.lang.min(i18n.langs.len() - 1)].locale)
                            });
                            let loc = &lingot_check::i18n::LOCALES[at.unwrap_or(0)];
                            match scale {
                                Some(s) => loc.decimal(*n, *s, out),
                                None => loc.int(*n, out),
                            }
                        }
                        (FmtOp::Input(kind), Value::Ts(t)) => {
                            let tz = lingot_store::tz::current();
                            input_value(*kind, lingot_store::tz::local_secs(tz.as_deref(), *t), *t, out);
                        }
                        (FmtOp::Links { tag, mention }, Value::Text(t)) => {
                            crate::text::links(t, tag.as_deref(), mention.as_deref(), out)
                        }
                        _ => {}
                    }
                }
                Op::If { cond, then, els } => {
                    if self.cond(cond, vars, forms) {
                        self.ops(then, vars, forms, out);
                    } else {
                        self.ops(els, vars, forms, out);
                    }
                }
                Op::Each { src, var, body, els } => {
                    let rows = self.rows(src, vars);
                    if rows.is_empty() {
                        self.ops(els, vars, forms, out);
                    }
                    for row in rows {
                        vars[*var] = row;
                        self.ops(body, vars, forms, out);
                    }
                }
                Op::Slot => out.push_str(self.slot),
                Op::Msg { key, args, ctx } => {
                    let Some(i18n) = &self.program.i18n else { continue };
                    // Écrit et échappé directement dans la page (après le
                    // rapport n° 43). Paramètres texte isolés (FSI, PDI) dans
                    // le contenu d'un élément ; pas dans un attribut, dont la
                    // valeur peut être celle d'un champ envoyé, ni dans
                    // `<textarea>`, `<option>` ou `<title>` (rapport n° 44).
                    let arg_at = |i: usize| (self.value(&args[i].0, vars), args[i].1);
                    let w = |esc: crate::lang::Escape, isolate: bool, out: &mut String| {
                        crate::lang::write_message(
                            i18n,
                            self.lang,
                            *key,
                            args.len(),
                            arg_at,
                            self.enums,
                            esc,
                            isolate,
                            out,
                        )
                    };
                    match ctx {
                        EscCtx::Text | EscCtx::Markdown | EscCtx::MarkdownEditorial => w(esc_text, true, out),
                        EscCtx::Field => w(esc_text, false, out),
                        EscCtx::Attr | EscCtx::OriginPath => w(esc_attr, false, out),
                        EscCtx::Json => w(esc_json, false, out),
                        // Refusé à la compilation (E0227) ; encodé quand même.
                        EscCtx::Url => {
                            let mut text = String::new();
                            w(|t, out| out.push_str(t), false, &mut text);
                            pct_encode(&text, out);
                        }
                    }
                }
                Op::Query { drop, set } => self.query(drop, set, out),
                Op::SeoOrigin => {
                    if let Some(seo) = &self.program.config.seo {
                        esc_attr(&seo.origin, out);
                    }
                }
                Op::LangPrefix => self.lang_prefix(self.lang, out),
                // Rapport n° 51, M2 : l'adresse de la page dans cette langue,
                // faite de la route reconnue et de ses paramètres déclarés ;
                // sur une page d'erreur, la racine de la langue.
                Op::LangHref(i) => {
                    self.lang_prefix(*i, out);
                    if self.page_params.is_none() {
                        out.push('/');
                    } else {
                        esc_attr(&self.bare_path(), out);
                        self.declared_pairs(&[], &[], &mut true, out);
                    }
                }
                Op::HeadLinks => self.head_links(out),
                Op::Current { href, step } => {
                    let mut to = String::new();
                    self.ops(href, vars, forms, &mut to);
                    let to = to.split('#').next().unwrap_or("");
                    let (path, query) = to.split_once('?').unwrap_or((to, ""));
                    if path.is_empty() || path != self.bare_path() {
                        continue;
                    }
                    if !*step {
                        out.push_str(" aria-current=\"page\"");
                    } else if let Some(score) = self.step_score(query) {
                        // Jugé à la fin des étapes : une seule est courante.
                        forms.steps.push((out.len(), score));
                    }
                }
                // Rapport n° 64, M3 : parmi les liens vers l'adresse servie,
                // celui qui en nomme le plus de paramètres, le premier à
                // égalité.
                Op::StepsEnd => {
                    let best = forms.steps.iter().rev().max_by_key(|s| s.1).map(|s| s.0);
                    forms.steps.clear();
                    if let Some(at) = best.filter(|at| *at <= out.len() && out.is_char_boundary(*at)) {
                        out.insert_str(at, " aria-current=\"step\"");
                    }
                }
                // Tranche 6 : la note lue, arrondie à la demi-étoile, de 0
                // à 5 étoiles.
                Op::Stars { src, scale } => {
                    if let Value::Int(n) = &*self.value(src, vars) {
                        let unit = 10i128.pow(u32::from(*scale));
                        let halves = (i128::from(*n) * 4 + unit).div_euclid(unit * 2).clamp(0, 10);
                        out.push_str(&halves.to_string());
                    }
                    // `null` : aucune note, écrite vide et non zéro (rapport
                    // n° 64, m19).
                }
                Op::Scheduler(s) => self.scheduler(s, vars, forms, out),
                Op::Chart(s) => self.chart(s, vars, forms, out),
                // Hôte d'un module client : ses données, en JSON comme les
                // rend l'API, échappées pour un attribut ; le jeton CSRF
                // s'il appelle des actions.
                Op::Module { data, actions, .. } => {
                    if let Some(d) = data {
                        out.push_str(" data-lingot-json=\"");
                        esc_attr(&load_json(&self.loads[d.load], &d.fields, d.one, self.enums), out);
                        out.push('"');
                    }
                    if !actions.is_empty() {
                        out.push_str(" data-lingot-csrf=\"");
                        out.push_str(self.csrf);
                        out.push('"');
                    }
                }
                Op::Form {
                    action,
                    attrs,
                    then,
                    keyed,
                } => {
                    out.push_str("<form method=\"post\" action=\"/_action/");
                    out.push_str(&self.program.actions[*action].name);
                    out.push('"');
                    self.ops(attrs, vars, forms, out);
                    out.push_str("><input type=\"hidden\" name=\"_csrf\" value=\"");
                    out.push_str(self.csrf);
                    out.push_str("\"><input type=\"hidden\" name=\"_back\" value=\"");
                    esc_attr(self.back, out);
                    out.push_str("\">");
                    if let Some(then) = then {
                        // Le littéral vient du gabarit (déjà du HTML d'attribut),
                        // les valeurs interpolées sont encodées en pourcent.
                        out.push_str("<input type=\"hidden\" name=\"_then\" value=\"");
                        self.ops(then, vars, forms, out);
                        out.push_str("\">");
                    }
                    // Rang de ce formulaire parmi ceux de son action : il
                    // désigne, après un échec, le seul formulaire à marquer.
                    if forms.count.len() <= *action {
                        forms.count.resize(*action + 1, 0);
                    }
                    forms.count[*action] += 1;
                    let n = forms.count[*action];
                    forms.open = Some((*action, n));
                    if *keyed {
                        out.push_str("<input type=\"hidden\" name=\"_form\" value=\"");
                        out.push_str(&n.to_string());
                        out.push_str("\">");
                    }
                }
            }
        }
    }
}

/// La valeur d'un champ `datetime-local`, `date` ou `time` pour un instant
/// (rapport n° 65, N4). `local` : sa seconde locale ; `micros` : l'instant.
/// Les secondes ne s'écrivent que si elles ne sont pas nulles, les
/// millièmes de même : un champ rempli à la minute revient à la minute.
pub(crate) fn input_value(kind: lingot_check::ir::InputKind, local: i64, micros: i64, out: &mut String) {
    use lingot_check::ir::InputKind;
    use std::fmt::Write;
    let (day, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    if kind != InputKind::Time {
        lingot_store::value::write_text(&Value::Date(day as i32), ColType::Date, &[], out);
    }
    if kind == InputKind::Date {
        return;
    }
    if kind == InputKind::DateTime {
        out.push('T');
    }
    let _ = write!(out, "{:02}:{:02}", secs / 3_600, secs / 60 % 60);
    let ms = micros.rem_euclid(1_000_000) / 1_000;
    if secs % 60 != 0 || ms != 0 {
        let _ = write!(out, ":{:02}", secs % 60);
    }
    if ms != 0 {
        let _ = write!(out, ".{ms:03}");
    }
}

/// Le texte d'une chaîne JSON dans un `<script>` (`{{#jsonld}}`, 30 décembre
/// 2026) : `"` et `\\` échappés, les caractères de contrôle en `\\uXXXX`, et
/// `<`, `>`, `&`, U+2028, U+2029 aussi, pour que ni `</script>` ni `<!--`
/// ne puissent fermer l'élément.
pub fn esc_json(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod json_tests {
    #[test]
    fn json_text_cannot_leave_its_string_or_the_script() {
        let mut out = String::new();
        super::esc_json("a\"b\\c</script><!--&\u{2028}\n\u{1}", &mut out);
        assert_eq!(
            out,
            "a\\\"b\\\\c\\u003c/script\\u003e\\u003c!--\\u0026\\u2028\\n\\u0001"
        );
    }
}
