//! Analyse des gabarits : HTML avec un sous-ensemble de Handlebars.
//!
//! L'analyseur suit l'état du HTML pour connaître, à la compilation, le
//! contexte d'échappement de chaque interpolation (texte, attribut, URL) et
//! refuser celles qui sont dangereuses (`<script>`, `<style>`, `on*`).
//! Les blocs (`#if`, `#each`, `else`, inclusions) ne sont admis qu'entre les
//! balises : une balise HTML est donc toujours lue d'un seul tenant.

use crate::diag::{Diagnostic, Span};

/// Contexte d'échappement d'une sortie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscCtx {
    /// Contenu d'élément.
    Text,
    /// Contenu d'un élément dont le texte est une valeur : `<textarea>` et
    /// `<option>` (envoyés par le formulaire), `<title>`. Échappé comme du
    /// contenu ; un message n'y isole pas ses paramètres (FSI, PDI), qui
    /// deviendraient des données au prochain envoi (rapport n° 44, B6).
    Field,
    /// Valeur d'attribut entre guillemets.
    Attr,
    /// Valeur d'attribut d'URL : encodage en pourcent.
    Url,
    /// `{{markdown x}}` (interface riche, tranche 2, 10 décembre 2026) : le
    /// texte, lu comme du Markdown restreint, rendu en HTML garanti échappé
    /// par `lingot_ui::markdown`.
    Markdown,
    /// Valeur d'une meta d'image (`og:image`, `twitter:image`, 30 décembre
    /// 2026) : un chemin de même origine (`/…`, jamais `//`), écrit derrière
    /// `[seo] origin` ; toute autre valeur n'écrit rien.
    OriginPath,
    /// Valeur dans une chaîne JSON d'un bloc `{{#jsonld}}` (30 décembre
    /// 2026, #44) : échappée pour une chaîne JSON dans un `<script>`, `<`,
    /// `>`, `&`, U+2028 et U+2029 compris (`\uXXXX`).
    Json,
    /// `{{markdown x editorial}}` (30 décembre 2026) : le même rendu, plus
    /// des liens suivis, des images de même origine et des tableaux. Le
    /// gabarit déclare que le texte vient de la rédaction, pas d'un visiteur.
    MarkdownEditorial,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TExpr {
    Path(Vec<String>, Span),
    Str(String),
    Int(i64),
    Bool(bool),
    Null,
    Eq(Box<TExpr>, Box<TExpr>),
    Ne(Box<TExpr>, Box<TExpr>),
    And(Box<TExpr>, Box<TExpr>),
    Or(Box<TExpr>, Box<TExpr>),
    Not(Box<TExpr>),
    /// Comparaison d'ordre (banc n° 1, 10 décembre 2026) : `a < b`,
    /// `a <= b`, `a > b`, `a >= b`, entre nombres ou dates.
    Ord(OrdOp, Box<TExpr>, Box<TExpr>),
}

/// Opérateur d'une comparaison d'ordre de gabarit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrdOp {
    Lt,
    Le,
    Gt,
    Ge,
}

impl OrdOp {
    pub fn text(self) -> &'static str {
        match self {
            OrdOp::Lt => "<",
            OrdOp::Le => "<=",
            OrdOp::Gt => ">",
            OrdOp::Ge => ">=",
        }
    }

    /// L'ordre trouvé satisfait-il l'opérateur ?
    pub fn holds(self, o: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering::*;
        match self {
            OrdOp::Lt => o == Less,
            OrdOp::Le => o != Greater,
            OrdOp::Gt => o == Greater,
            OrdOp::Ge => o != Less,
        }
    }
}

/// Sortie mise en forme par Lingot (banc n° 1, 10 décembre 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fmt {
    /// `{{date chemin}}` ou `{{date chemin 'fr'}}` : une `date` ou un
    /// `timestamp` en forme longue, dans la langue de la requête ou celle
    /// nommée.
    Date(Option<String>),
    /// `{{money chemin 'EUR'}}` ou `{{money chemin 'EUR' 'fr'}}` (15 décembre
    /// 2026) : un `int` compté dans la plus petite unité de la devise (des
    /// centimes), écrit comme un montant dans la langue de la requête ou
    /// celle nommée.
    Money { currency: String, lang: Option<String> },
    /// `{{number chemin}}` ou `{{number chemin 'fr'}}` (26 décembre 2026) :
    /// un `int` ou un `decimal` groupé par milliers dans la langue de la
    /// requête ou celle nommée (`12 345`, `12,345`, `3 141,59`).
    Number(Option<String>),
    /// `{{links chemin tag='/tag/' mention='/u/'}}` : le texte échappé,
    /// `#mot` et `@nom` devenus des liens vers ces préfixes.
    Links {
        tag: Option<String>,
        mention: Option<String>,
    },
    /// `value="{{x}}"` d'un `<input type="datetime-local">`, `"date"` ou
    /// `"time"` (rapport n° 65, N4) : un `timestamp` s'y écrit sous la forme
    /// que le champ lit, dans le fuseau de l'application. Posé par
    /// l'analyseur, jamais écrit par l'auteur.
    Input(InputKind),
}

/// Le champ d'une valeur `Fmt::Input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// `AAAA-MM-JJTHH:MM`.
    DateTime,
    /// `AAAA-MM-JJ`.
    Date,
    /// `HH:MM`.
    Time,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TNode {
    Text(String),
    Out {
        path: Vec<String>,
        ctx: EscCtx,
        span: Span,
    },
    If {
        cond: TExpr,
        then: Vec<TNode>,
        els: Vec<TNode>,
        span: Span,
        /// Condition posée par Lingot sur un champ `ui` ou son message
        /// `ui="error"` : vraie seulement dans le formulaire qui a échoué
        /// (même action, même rang sur la page ; rapport n° 46, H1).
        failed_form: bool,
    },
    Each {
        list: Vec<String>,
        var: String,
        body: Vec<TNode>,
        els: Vec<TNode>,
        span: Span,
    },
    Include {
        name: String,
        /// `{{> nom var=source}}` (banc n° 1) : dans le gabarit inclus,
        /// `var` désigne `source`, un chargement `returns one` ou une
        /// variable de boucle.
        args: Vec<(String, String)>,
        span: Span,
    },
    /// Sortie mise en forme : `{{date x}}`, `{{links x ...}}`.
    Fmt {
        path: Vec<String>,
        kind: Fmt,
        span: Span,
    },
    /// Message d'un catalogue : `{{t 'clé' nom=chemin ...}}`. Sortie
    /// échappée selon `ctx` (texte ou attribut, jamais une URL).
    Msg {
        key: String,
        /// (nom du paramètre, chemin de la valeur), dans l'ordre écrit.
        args: Vec<(String, Vec<String>)>,
        ctx: EscCtx,
        span: Span,
    },
    /// Balise ouvrante d'un formulaire `lingot-action`. Le runtime écrit la
    /// méthode, la cible, puis les champs cachés (CSRF, retour, suite).
    Form {
        form: usize,
        attrs: Vec<TNode>,
        then: Option<Vec<TNode>>,
    },
    /// Tranche 3 (9 décembre 2026) : condition sur la liste `list` du
    /// gabarit (tableau triable, pagination), résolue par le vérificateur
    /// sur les paramètres de la page et le résultat du chargement.
    ListIf {
        list: usize,
        test: ListTest,
        then: Vec<TNode>,
        els: Vec<TNode>,
    },
    /// Adresse d'un lien de la liste `list` : la chaîne de requête de la
    /// page, sans curseur, et le tri ou la page demandés.
    ListHref {
        list: usize,
        link: ListLink,
    },
    /// Langue dans le chemin (`[i18n] path = true`, 9 décembre 2026) :
    /// place, au début de l'adresse d'un lien local, du préfixe de la
    /// langue de la requête (`/en`, rien pour la langue par défaut). Les
    /// segments du chemin lié (`None` : interpolé) : le vérificateur ne
    /// garde le préfixe que pour l'adresse d'une page.
    LangPrefix {
        segs: Vec<Option<String>>,
    },
    /// Langue dans le chemin : un lien `/_lingot/lang/<code>` devient
    /// l'adresse de la page courante dans cette langue.
    LangHref {
        code: String,
    },
    /// Langue dans le chemin : liens `canonical` et `alternate hreflang`,
    /// placés par le vérificateur avant `</head>`.
    HeadLinks,
    /// `[seo] origin` (30 décembre 2026) : écrit devant le chemin local
    /// d'une meta d'image (`og:image`, `twitter:image`), qui devient une
    /// adresse absolue. Le vérificateur exige `[seo]`.
    SeoOrigin {
        span: Span,
    },
    /// Onglet de navigation (`<nav ui="tabs">`, banc n° 1) : écrit
    /// ` aria-current="page"` quand `href`, sans sa chaîne de requête, est
    /// le chemin de la page servie.
    Current {
        href: Vec<TNode>,
        /// Tranche 6 : un lien d'un `ui="steps"`, marqué `step`.
        step: bool,
    },
    /// Fin d'un `ui="steps"` que Lingot marque (rapport n° 64, M3) : parmi
    /// ses liens vers l'adresse servie, un seul devient l'étape courante.
    StepsEnd,
    /// Juste avant `StepsEnd` : la position de ces étapes, pour le
    /// vérificateur, qui connaît les pages (rapport n° 65, n8).
    StepsAt {
        span: Span,
    },
    /// Tranche 6 (12 décembre 2026) : la valeur de `data-stars` d'une note
    /// lue (`<span ui="rating" data-rating="{{x}}">`), en demi-étoiles de 0
    /// à 10, d'après un `int` ou un `decimal`.
    Stars {
        path: Vec<String>,
        span: Span,
    },
    /// Tranche 6 : un agenda (`ui="scheduler"`), écrit au rendu.
    Scheduler(Box<Scheduler>),
    /// Un graphique (`ui="chart"`, 14 décembre 2026), écrit au rendu.
    Chart(Box<Chart>),
    /// Rapport n° 60, M5 : `<meta name="viewport">`, placé par le
    /// vérificateur avant `</head>` d'un gabarit qui n'écrit pas le sien ;
    /// omis pour une page dont le gabarit l'écrit (`{{#head}}`).
    Viewport,
    /// `{{#head}} ... {{/head}}` (rapport n° 51) : `<title>`, `<meta>` et
    /// `<link>` d'une page. Dans une mise en page, ceux par défaut ; dans le
    /// gabarit d'une page, ceux qui les remplacent. Au premier niveau du
    /// gabarit, une fois au plus.
    Head {
        body: Vec<TNode>,
        span: Span,
    },
    /// Hôte d'un module client (`lingot-module`, 10 décembre 2026) : à la
    /// fin de sa balise, Lingot écrit en JSON le chargement nommé par
    /// `lingot-data` (`data-lingot-json`) et, si `lingot-actions` nomme des
    /// actions, le jeton CSRF (`data-lingot-csrf`).
    Module {
        data: Option<String>,
        actions: Vec<String>,
        span: Span,
    },
}

/// Un agenda (`ui="scheduler"`, tranche 6) : sa balise, la liste de ses
/// événements et ce que le serveur lit de chacun. Lingot écrit l'en-tête,
/// les jours et la place des événements ; `body` est le lien d'un événement.
#[derive(Clone, Debug, PartialEq)]
pub struct Scheduler {
    /// La balise jusqu'à `class="ui-scheduler`, puis sa fin (`>` compris) :
    /// la classe de la vue montrée s'écrit entre les deux.
    pub open: Vec<TNode>,
    pub rest: Vec<TNode>,
    pub list: Vec<String>,
    pub var: String,
    pub body: Vec<TNode>,
    /// `data-start`, `data-end`, `data-category` du lien.
    pub start: (Vec<String>, Span),
    pub end: Option<(Vec<String>, Span)>,
    pub category: Option<(Vec<String>, Span)>,
    /// `data-scheduler-date` et `data-scheduler-view` : des paramètres de
    /// la page.
    pub date: Option<(Vec<String>, Span)>,
    pub view: Option<(Vec<String>, Span)>,
    /// `data-scheduler-labels` : un texte littéral ou un message.
    pub labels: Vec<TNode>,
    /// La vue écrite dans `ui` (`week` par défaut), `sunday`, et `lang`.
    pub default_view: &'static str,
    pub sunday: bool,
    pub lang: Option<String>,
    pub span: Span,
}

/// Le type d'un graphique (`ui="chart <type>"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Pie,
    Donut,
    Sparkline,
}

impl ChartKind {
    pub fn name(self) -> &'static str {
        match self {
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
            ChartKind::Area => "area",
            ChartKind::Pie => "pie",
            ChartKind::Donut => "donut",
            ChartKind::Sparkline => "sparkline",
        }
    }
}

/// Un graphique (`ui="chart"`, 14 décembre 2026) : sa balise, la liste de
/// ses points et ce que le serveur lit de chacun (`<data data-x data-y
/// data-series>`). Lingot écrit le SVG, la légende et la table des données.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    /// La balise entière (`>` compris).
    pub open: Vec<TNode>,
    pub list: Vec<String>,
    pub var: String,
    /// `data-x`, `data-y`, `data-series` du point.
    pub x: Option<(Vec<String>, Span)>,
    pub y: (Vec<String>, Span),
    pub series: Option<(Vec<String>, Span)>,
    /// `data-chart-labels` : un texte littéral ou un message ; vide pour
    /// un sparkline.
    pub labels: Vec<TNode>,
    pub kind: ChartKind,
    pub horizontal: bool,
    pub stacked: bool,
    pub zero: bool,
    /// 0 : `small`, 1, 2 : `large`.
    pub size: u8,
    /// `data-chart-max` : le nombre de points admis, s'il est déclaré.
    pub max: Option<(usize, Span)>,
    pub lang: Option<String>,
    pub span: Span,
}

/// Un hôte `lingot-module` d'un gabarit (10 décembre 2026), jugé par le
/// vérificateur : le fichier `client/<nom>.js` existe (E0540), `data` est un
/// chargement de la page (E0542), chaque action est déclarée (E0543).
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleUse {
    pub name: String,
    pub data: Option<String>,
    pub actions: Vec<String>,
    pub span: Span,
}

/// Ce qu'une condition de liste teste.
#[derive(Clone, Debug, PartialEq)]
pub enum ListTest {
    /// Le tri en cours est cette clé (`name`, `-name`).
    Sorted(String),
    /// La page montrée n'est pas la première : un curseur est donné.
    NotFirst,
    /// Une page suivante existe.
    HasNext,
    /// Une page précédente existe (tranche 4).
    HasPrev,
}

/// Où mène un lien de liste.
#[derive(Clone, Debug, PartialEq)]
pub enum ListLink {
    /// Trier par cette clé, depuis la première page.
    Sort(String),
    /// La première page, tri et filtres gardés.
    First,
    /// La page suivante.
    Next,
    /// La page précédente (tranche 4), lue à rebours depuis la première
    /// ligne montrée.
    Prev,
}

/// Un tableau triable (`ui="datatable"`) ou une pagination
/// (`ui="paginator <load>"`), lié à un chargement de la page.
#[derive(Clone, Debug, PartialEq)]
pub struct ListUse {
    /// Le chargement : nommé par la pagination, ou lu dans le premier
    /// `{{#each <load>.rows}}` du tableau.
    pub load: Option<String>,
    pub pager: bool,
    /// Colonnes des en-têtes `ui="sort <colonne>"` du tableau.
    pub keys: Vec<(String, Span)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    pub name: String,
    pub span: Span,
    pub checkbox: bool,
    /// `<input type="file">` : le champ d'un paramètre `file`.
    pub file: bool,
    /// `<input type="password">` (ou d'un `type` qui n'est pas littéral) :
    /// son paramètre est secret, jamais mis dans le cookie du message ni
    /// réécrit dans la page.
    pub password: bool,
    /// `<select multiple>` (interface riche, tranche 3) : le champ envoie
    /// plusieurs valeurs, que son paramètre reçoit en liste `json`.
    pub multiple: bool,
    /// `<select ui="reference <vue>">` : la vue de recherche ; son
    /// paramètre est un `id`.
    pub reference: Option<String>,
    /// `<input ui="inputotp">` (rapport n° 64, m16) : son paramètre est un
    /// `text`, un code pouvant commencer par 0.
    pub otp: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormInfo {
    pub action: String,
    pub span: Span,
    pub fields: Vec<FormField>,
    /// Le formulaire porte un champ `ui` nommé : Lingot y ajoute le champ
    /// caché `_form`, son rang parmi les formulaires de la même action sur
    /// la page, pour ne marquer que lui quand l'envoi échoue.
    pub keyed: bool,
    /// `ui="form"` (interface riche, tranche 1) : envoyé sans rechargement
    /// par le module `form` ; ses messages `ui="error"` sont aussi rendus
    /// cachés, pour la validation à la sortie des champs.
    pub enhanced: bool,
    /// `ui="form autosave"` : enregistré seul après une pause de saisie.
    pub autosave: bool,
    /// Le formulaire porte `data-form-kept` et `data-form-conflict` : les
    /// textes d'un conflit de version (rapport n° 56, M3). Le vérificateur
    /// les exige quand l'action vérifie une version, et les refuse sinon.
    pub kept: bool,
    pub conflict: bool,
    /// Le formulaire a un champ à remplir (ni caché, ni bouton). Sans un
    /// tel champ (11 décembre 2026) : un bouton d'action, admis dans une
    /// zone `lingot-live` (rien de saisi à perdre) et sans texte requis.
    pub typed: bool,
    /// Le formulaire est écrit dans une zone `lingot-live` de ce gabarit.
    pub live: bool,
    /// `ui="form"` sans l'un de ses textes : le message et la correction de
    /// E0518, dus dès que le formulaire a un champ à remplir. Rapport n° 62,
    /// M3 : ce champ peut venir d'un gabarit inclus (le vérificateur le
    /// rattache) ou d'un champ lié par `form="id"`.
    pub texts_due: Option<(String, String)>,
}

/// Un champ écrit hors de tout formulaire de son gabarit (rapport n° 62,
/// M3) : inclus dans le formulaire d'un autre gabarit, il lui appartient.
#[derive(Clone, Debug, PartialEq)]
pub struct LooseField {
    /// Le champ, s'il porte un `name`.
    pub field: Option<FormField>,
    /// Un champ à remplir (ni caché, ni bouton).
    pub typed: bool,
    pub span: Span,
    /// `ui="password"` ou `ui="inputotp"` (rapport n° 65, n11) : un secret
    /// ne part que par un formulaire d'action.
    pub secret: Option<&'static str>,
}

/// Ce qu'un `ui="form"` qui vient de recevoir un champ à remplir enfreint :
/// E0517 dans une zone `lingot-live`, E0518 sans l'un de ses textes. Le
/// même jugement qu'à la fermeture du formulaire, pour un champ venu d'un
/// gabarit inclus ou lié par `form="id"` (rapport n° 62, M3).
pub fn typed_form_fault(form: &FormInfo) -> Option<(&'static str, String, String)> {
    if !form.enhanced || !form.typed {
        return None;
    }
    if form.live {
        return Some(("E0517", LIVE_FORM_MSG.to_string(), LIVE_FORM_FIX.to_string()));
    }
    form.texts_due.clone().map(|(msg, fix)| ("E0518", msg, fix))
}

const LIVE_FORM_MSG: &str = "a `ui=\"form\"` inside a `lingot-live` zone has a field to fill";
const LIVE_FORM_FIX: &str = "put the form outside the zone: a live zone is rewritten when its data changes, and the text being typed would be lost; the zones of the page are refreshed after each sending anyway. Only a form of hidden fields and buttons (a like, a delete) stays in a zone";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Template {
    pub nodes: Vec<TNode>,
    pub forms: Vec<FormInfo>,
    /// Fichiers statiques nommés par une URL `/static/<nom>` : (nom, position).
    pub statics: Vec<(String, Span)>,
    /// URL locales des `<img src>` : segments du chemin (avant `?` et `#`),
    /// `None` pour un segment qui contient une interpolation ; avec la
    /// position de l'attribut. Le vérificateur refuse celles qui désignent
    /// un `download` servi en pièce jointe (E0513).
    pub images: Vec<(Vec<Option<String>>, Span)>,
    /// Fournisseurs d'identité nommés par un lien de connexion
    /// `/_lingot/oidc/<nom>/start` : (nom, position). Le vérificateur exige
    /// une section `[oidc.<nom>]` (E0514).
    pub oidc: Vec<(String, Span)>,
    /// Clés de messages appelées par `{{t '...'}}` : (clé, position).
    pub messages: Vec<(String, Span)>,
    /// Langues nommées par un lien `/_lingot/lang/<code>` : (code,
    /// position). Le vérificateur exige une langue déclarée (E0515).
    pub langs: Vec<(String, Span)>,
    /// Thèmes nommés par un lien `/_lingot/theme/<nom>` (tranche 4) : (nom,
    /// position). Le vérificateur exige un thème offert par `[ui]`.
    pub themes: Vec<(String, Span)>,
    /// Chaque balise `<html>` : porte-t-elle exactement
    /// `lang="{{request.lang}}"` ? Exigé d'une application qui déclare
    /// `[i18n]` (E0515).
    pub html: Vec<(bool, Span)>,
    /// Texte humain écrit en dur (contenu d'élément, ou valeur littérale
    /// d'un attribut lu par une personne : `alt`, `title`, `placeholder`,
    /// `aria-label`, `label`) : (extrait, position). Refusé dans une
    /// application à plusieurs langues (E0516).
    pub texts: Vec<(String, Span)>,
    /// Rapport n° 53 : texte écrit en dur dans le `content` d'une balise
    /// de partage ou d'une description (`<meta name="description">`,
    /// `og:title`...) : (nom de la balise, extrait, position). Refusé comme
    /// `texts` (E0516), avec une correction qui nomme la clé à créer.
    pub meta_texts: Vec<(String, String, Span)>,
    /// Rapport n° 53, m1 : la forme des attributs que deux versions par
    /// langue d'un gabarit doivent partager, normalisée depuis l'analyse
    /// (casse, guillemets, blancs et entités ne comptent plus) : chaque
    /// adresse (`href`, `src`, `srcset`, `poster`, `data`, `action`,
    /// `formaction`), chaque `lingot-*`, et chaque `{{valeur}}` d'un
    /// attribut, avec son élément et son attribut. L'ancre d'une adresse
    /// et les liens de langue n'y sont pas : ils se traduisent.
    pub shape: Vec<String>,
    /// Texte montré par une feuille de style d'un autre endroit (rapport
    /// n° 44, B9) : (clé, extrait, position). La clé `attr:data-x` pour la
    /// valeur littérale d'un attribut `data-*`, `var:--x` pour la chaîne
    /// d'une propriété personnalisée. Jugé (E0516) si une propriété montrée
    /// de l'application lit cette clé (`css_reads`, `css_links`).
    pub deferred_texts: Vec<(String, String, Span)>,
    /// Clés lues par une propriété CSS montrée (`content: attr(data-x)`,
    /// `content: var(--x)`).
    pub css_reads: Vec<String>,
    /// Propriété personnalisée qui en lit une autre, ou un attribut :
    /// (`var:--a`, `var:--b` ou `attr:data-x`).
    pub css_links: Vec<(String, String)>,
    /// Position du premier attribut `lingot-live` de ce gabarit, s'il porte
    /// une zone.
    pub live: Option<Span>,
    /// Positions des inclusions (`{{> nom}}`) écrites dans une zone
    /// `lingot-live` de ce gabarit : ce qu'elles incluent ne peut pas
    /// porter de zone (E0512, jugé là où les inclusions sont résolues).
    pub live_includes: Vec<Span>,
    /// L'analyse a rendu une erreur : les nœuds sont incomplets, et ce qui
    /// y manque ne se signale pas une seconde fois.
    pub broken: bool,
    /// Composants `ui="..."` du gabarit, vérifiés ici (E0517) ;
    /// l'application doit déclarer `[ui]` (jugé par le vérificateur).
    pub ui: Vec<UiUse>,
    /// Classes écrites dans un attribut `class` littéral : (classe,
    /// position de l'attribut). Jugées dans une application `[ui]` (E0519).
    pub classes: Vec<(String, Span)>,
    /// Attributs `class` qui portent une interpolation (E0519 dans une
    /// application `[ui]`).
    pub dynamic_classes: Vec<Span>,
    /// Ce que les règles de référencement lisent (E0520).
    pub seo: Seo,
    /// Rapport n° 47 : `id` littéraux du gabarit et ce qui les porte, et
    /// cibles des boutons (`commandfor`, `popovertarget`) ; jugés sur la
    /// page entière (mise en page et inclusions comprises).
    pub ids: Vec<IdUse>,
    pub targets: Vec<TargetUse>,
    /// Listes filtrées (`select filter`) : refusées sous une inclusion
    /// écrite dans une zone `lingot-live`.
    pub filters: Vec<Span>,
    /// Interface riche, tranche 3 : les vues des champs
    /// `ui="reference <vue>"`, jugées par le vérificateur (E0524).
    pub references: Vec<(String, Span)>,
    /// Attributs `style` et éléments `<style>` : refusés dans une
    /// application `[ui]` (E0501), dont la politique les ignore.
    pub styles: Vec<Span>,
    /// Tranche 3 : tableaux triables et paginations, jugés contre les
    /// chargements de la page (E0522).
    pub lists: Vec<ListUse>,
    /// Blocs de code coloré (`{{#code lingot}}`, 9 décembre 2026) : leurs
    /// positions. Une application `[ui]` en reçoit alors le style.
    pub code: Vec<Span>,
    /// Blocs `{{#jsonld}}` (30 décembre 2026) : leurs positions.
    pub jsonld: Vec<Span>,
    /// `{{markdown x}}` (10 décembre 2026) : leurs positions. Une
    /// application `[ui]` reçoit alors le style du texte rendu.
    pub markdown: Vec<Span>,
    /// Champs `ui="textarea markdown"` : leurs positions (rapport n° 57,
    /// m5 : nommés comme tels sous une inclusion dans une zone).
    pub markdown_fields: Vec<Span>,
    /// Rapport n° 57, M2 : inclusions écrites là où un bloc ne peut pas
    /// aller (`<p>`, `<table>`, `<ul>`...), avec ce qui les entoure. Ce
    /// qu'elles apportent ne peut pas porter de `{{markdown}}` (E0120, jugé
    /// là où les inclusions sont résolues).
    pub text_includes: Vec<(Span, String)>,
    /// Le bloc `{{#head}}`, s'il est écrit hors de tout élément (rapport
    /// n° 52, m1) : admis dans une page, refusé dans une mise en page, dont
    /// le bloc est enfant direct de `<head>`.
    pub head_outside: Option<Span>,
    /// Hôtes `lingot-module` du gabarit (10 décembre 2026).
    pub modules: Vec<ModuleUse>,
    /// Rapport n° 60, m4 : les `data-lat` et `data-lon` qui lisent une
    /// valeur (`{{s.lat}}`) : position de l'interpolation et attribut. Le
    /// vérificateur exige un nombre (E0546).
    pub coords: Vec<(Span, &'static str)>,
    /// Rapport n° 60, m2 : cibles littérales hors de l'application d'un
    /// formulaire (`action`, `formaction`), et présence d'une balise
    /// `<base>` : la politique d'une page à module client en tient compte.
    pub form_targets: Vec<String>,
    pub base_tag: bool,
    /// Rapport n° 62, M3. Champs écrits hors de tout formulaire du gabarit.
    pub loose_fields: Vec<LooseField>,
    /// Inclusions écrites dans un formulaire d'action : (gabarit inclus,
    /// rang du formulaire, position).
    pub form_includes: Vec<(String, usize, Span)>,
    /// Inclusions écrites hors de tout formulaire d'action.
    pub loose_includes: Vec<String>,
}

/// Un `id` littéral d'un gabarit.
#[derive(Clone, Debug, PartialEq)]
pub struct IdUse {
    pub id: String,
    /// Nom de l'élément, en minuscules.
    pub element: String,
    /// Composant `ui` de l'élément.
    pub component: Option<&'static str>,
    /// L'élément est un `popover` : un composant qui en pose un, ou
    /// l'attribut écrit sur un élément sans composant.
    pub popover: bool,
    /// Notification `sticky` : elle doit avoir son bouton de fermeture.
    pub sticky: bool,
    pub span: Span,
}

/// Une cible nommée par un bouton.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetUse {
    pub id: String,
    /// La commande (`show-modal`...), ou `None` pour `popovertarget`.
    pub command: Option<&'static str>,
    pub span: Span,
}

/// Un attribut `ui` lu et développé.
#[derive(Clone, Debug, PartialEq)]
pub struct UiUse {
    pub component: &'static str,
    pub classes: Vec<&'static str>,
    pub span: Span,
}

/// Faits d'un gabarit pour les règles de référencement d'une page
/// (`<title>`, `<h1>`, images, `<html lang>`), jugées sur la page entière :
/// mise en page, gabarit et inclusions.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Seo {
    /// Un élément `<title>`.
    pub title: bool,
    /// Un élément `<h1>`.
    pub h1: bool,
    /// Une balise fermante `</head>` : la feuille de l'application s'insère
    /// juste avant.
    pub head_end: bool,
    /// Un `<meta name="viewport">` écrit (rapport n° 60, M5) : sans lui,
    /// Lingot pose le sien avant `</head>`.
    pub viewport: bool,
    /// Chaque `<html>` : porte-t-il un attribut `lang` ?
    pub html: Vec<(bool, Span)>,
    /// Chaque `<img>` à qui manque `alt`, `width` ou `height` : (attributs
    /// absents, position).
    pub images: Vec<(Vec<&'static str>, Span)>,
    /// Chaque `<link rel="canonical">` écrit à la main (30 décembre 2026) :
    /// refusé quand `[seo] origin` existe, Lingot écrivant alors le sien.
    pub canonical: Vec<Span>,
}

/// Un champ de formulaire `ui` : il lui faut un libellé (E0518).
#[derive(Clone, Debug)]
struct Control {
    span: Span,
    /// `id` littéral, cherché parmi les `<label for>` du gabarit.
    id: Option<String>,
    /// Rang du `<label>` qui l'entoure (le plus proche), dans `labels`.
    in_label: Option<usize>,
    /// `aria-label` non vide (ou interpolé).
    aria_label: bool,
    /// `aria-labelledby` : sa valeur littérale (`Some(None)` si elle ne
    /// l'est pas). Chaque `id` nommé doit exister dans le gabarit.
    labelledby: Option<Option<String>>,
    /// Formulaire `lingot-action` et nom du champ : son message d'erreur.
    field: Option<(usize, String)>,
    /// `id` du message `ui="error"` qui le décrit.
    described: Option<String>,
    /// Son composant (`input`, `progress`, `meter`...), pour le message.
    component: &'static str,
}

/// Élément `ui="error"` ouvert : affiché seulement si l'envoi a échoué sur
/// son champ.
#[derive(Clone, Debug)]
struct ErrorZone {
    element: String,
    /// Dans un formulaire `ui="form"` : l'`id` du message, retiré de sa
    /// copie cachée, rendue quand l'envoi n'a pas échoué sur le champ.
    hidden: Option<String>,
    open: usize,
    /// Indice, dans les nœuds du bloc, de sa balise ouvrante.
    start: usize,
    depth: usize,
    cond: TExpr,
    span: Span,
}

/// Balise réécrite par une liste de la tranche 3.
enum ListTag {
    /// `<table ui="datatable">` : enveloppée d'un `<div>` qui défile.
    Table,
    /// `<th ui="sort <clé>">` : `aria-sort` et le lien de tri.
    Sort(usize, String, Span),
    /// `<a rel="first|next">` d'une pagination.
    PageLink(usize, ListLink),
    /// `<td ui="empty">` : son contenu dans une boîte collée au bord visible
    /// du tableau, qui défile (rapport n° 48, M2).
    EmptyCell,
}

/// Marque provisoire de l'`aria-describedby` d'un champ, remplacée à la fin
/// de l'analyse (le message d'erreur vient après le champ).
const DESCRIBED_MARK: char = '\u{1}';

/// Segments du chemin d'une URL locale (`/a/{{x}}?q`) : `None` pour un
/// segment qui porte une interpolation. Une valeur interpolée est encodée en
/// pourcent : elle ne peut pas écrire `/`, `?` ni `#`. `None` en entier pour
/// une URL qui n'est pas un chemin local.
fn url_segments(value: &[TNode]) -> Option<Vec<Option<String>>> {
    let first = match value.first() {
        Some(TNode::Text(t)) => t.as_str(),
        _ => return None,
    };
    if !first.starts_with('/') || first.starts_with("//") || first.starts_with("/\\") {
        return None;
    }
    let mut segs: Vec<Option<String>> = Vec::new();
    let mut cur = Some(String::new());
    let mut started = false;
    'nodes: for n in value {
        match n {
            TNode::Text(t) => {
                for c in t.chars() {
                    match c {
                        '?' | '#' => break 'nodes,
                        '/' => {
                            if started {
                                segs.push(cur.take());
                            }
                            started = true;
                            cur = Some(String::new());
                        }
                        c => {
                            if let Some(s) = cur.as_mut() {
                                s.push(c);
                            }
                        }
                    }
                }
            }
            _ => cur = None,
        }
    }
    segs.push(cur);
    Some(segs)
}

/// Rapport n° 51, m3 : la forme normale (RFC 3986, § 6.2.2) du chemin
/// littéral d'une adresse locale, avant de juger si elle mène à une page :
/// un `%XX` d'un caractère non réservé (`A-Z a-z 0-9 - . _ ~`) est décodé,
/// puis les segments `.` et `..` sont retirés. Le navigateur lit l'adresse
/// ainsi ; `/./docs`, `/p/../docs` et `/%64ocs` mènent tous à `/docs`, et
/// reçoivent donc le préfixe de langue. Après une interpolation, un segment
/// `.` ou `..` retirerait une valeur inconnue : refusé (`Err`). Rien ne
/// change pour une adresse qui n'est pas un chemin local, ni après `?`.
fn normalize_link(value: &mut [TNode]) -> Result<(), &'static str> {
    match value.first() {
        Some(TNode::Text(t)) if t.starts_with('/') && !t.starts_with("//") && !t.starts_with("/\\") => {}
        _ => return Ok(()),
    }
    let len = value.len();
    for (k, node) in value.iter_mut().enumerate() {
        let TNode::Text(t) = node else { continue };
        let end = t.find(['?', '#']).unwrap_or(t.len());
        // Le chemin finit dans ce nœud : son dernier segment est complet.
        let last = end < t.len() || k + 1 == len;
        let (path, rest) = t.split_at(end);
        let path = decode_unreserved(path);
        let path = if k == 0 {
            remove_dots(&path, last)
        } else {
            let pieces: Vec<&str> = path.split('/').collect();
            // Le premier morceau continue le segment interpolé ; le dernier
            // n'est complet que si le chemin finit ici.
            let n = pieces.len();
            let dot = pieces
                .iter()
                .enumerate()
                .skip(1)
                .any(|(i, p)| (i + 1 < n || last) && matches!(*p, "." | ".."));
            if dot {
                return Err("has a `.` or `..` segment after an interpolation");
            }
            path
        };
        let stop = end < t.len();
        let joined = format!("{path}{rest}");
        *t = joined;
        if stop {
            break;
        }
    }
    Ok(())
}

/// `%XX` d'un caractère non réservé, décodé ; tout autre `%XX` gardé tel
/// quel (en majuscules ou non, comme écrit).
fn decode_unreserved(path: &str) -> String {
    let b = path.as_bytes();
    let mut out = String::with_capacity(path.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16))
        {
            let c = (h * 16 + l) as u8;
            if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') {
                out.push(c as char);
                i += 3;
                continue;
            }
        }
        let ch = path[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Retire les segments `.` et `..` d'un chemin qui commence par `/`
/// (RFC 3986, § 5.2.4). `complete` : le dernier segment est entier (sinon
/// il continue dans une interpolation, et n'est pas un segment point).
fn remove_dots(path: &str, complete: bool) -> String {
    let segs: Vec<&str> = path[1..].split('/').collect();
    let n = segs.len();
    let mut out: Vec<&str> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let is_last = i + 1 == n;
        match *s {
            "." if !is_last || complete => {
                if is_last {
                    out.push("");
                }
            }
            ".." if !is_last || complete => {
                out.pop();
                if is_last {
                    out.push("");
                }
            }
            s => out.push(s),
        }
    }
    format!("/{}", out.join("/"))
}

/// Le code d'un lien de langue écrit en entier, `/_lingot/lang/<code>`.
fn lang_link(value: &[TNode]) -> Option<String> {
    match value {
        [TNode::Text(t)] => t
            .strip_prefix("/_lingot/lang/")
            .filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_lowercase()))
            .map(String::from),
        _ => None,
    }
}

/// Les segments d'un lien local qui peut mener à une page : ni
/// `/_action/`, ni `/_lingot/`, ni `/static/`, ni `/api/`. `/` n'a aucun
/// segment.
fn page_link(value: &[TNode]) -> Option<Vec<Option<String>>> {
    let segs = url_segments(value)?;
    if let Some(Some(first)) = segs.first()
        && matches!(first.as_str(), "_action" | "_lingot" | "static" | "api")
    {
        return None;
    }
    if segs.len() == 1 && segs[0].as_deref() == Some("") {
        return Some(Vec::new());
    }
    Some(segs)
}

/// Rapport n° 53, m6 : `<meta>` dont le `content` est une adresse, qu'un
/// réseau ou un moteur suit ou montre.
const ADDRESS_META: &[&str] = &[
    "og:url",
    "og:image",
    "og:image:url",
    "og:image:secure_url",
    "og:video",
    "og:video:url",
    "og:video:secure_url",
    "og:audio",
    "og:audio:url",
    "og:audio:secure_url",
    "twitter:url",
    "twitter:image",
    "twitter:image:src",
    "twitter:player",
    "twitter:player:stream",
];

/// Le `content` d'une meta d'adresse : `{{request.url}}` seul, ou une
/// adresse absolue `https://<hôte>` écrite en dur, sans blanc.
/// Metas d'image (30 décembre 2026) : leur `content` peut être un fichier
/// du site, rendu absolu sur `[seo] origin`.
pub const IMAGE_META: &[&str] = &["og:image", "og:image:url", "og:image:secure_url", "twitter:image"];

/// Un chemin de même origine : `/…`, jamais `//` ni `/\\`, sans blanc,
/// caractère de contrôle, guillemet, `<`, `>` ni `\\`.
pub fn local_path_ok(v: &str) -> bool {
    v.starts_with('/')
        && !v.starts_with("//")
        && v.len() <= 2048
        && !v
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '"' | '\'' | '<' | '>' | '`'))
}

fn address_content_ok(value: &[TNode]) -> bool {
    match value {
        [TNode::Out { path, .. }] => path.len() == 2 && path[0] == "request" && path[1] == "url",
        [TNode::Text(t)] => decode_attr(t).is_some_and(|v| {
            let low = v.to_ascii_lowercase();
            low.strip_prefix("https://")
                .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
                && !v.chars().any(|c| c.is_whitespace() || c.is_control())
        }),
        _ => false,
    }
}

/// Rapport n° 53, m1 : la forme d'un attribut que les versions par langue
/// d'un gabarit partagent. `None` pour un attribut qui n'en a pas (texte
/// qui se traduit, lien de langue, ancre seule).
fn shape_of(element: &str, attr: &str, value: &[TNode]) -> Option<String> {
    let interpolated = value.iter().any(|n| !matches!(n, TNode::Text(_)));
    if URL_ATTRS.contains(&attr) || attr.starts_with("lingot-") {
        let mut v = String::new();
        for n in value {
            match n {
                TNode::Text(t) => v.push_str(&decode_attr(t).unwrap_or_else(|| t.clone())),
                TNode::Out { path, .. } => v.push_str(&format!("{{{{{}}}}}", path.join("."))),
                TNode::Msg { key, .. } => v.push_str(&format!("{{{{t '{key}'}}}}")),
                _ => v.push_str("{{…}}"),
            }
        }
        // Le navigateur retire les blancs autour d'une adresse ; une ancre
        // se traduit avec son titre ; un lien de langue nomme l'autre.
        let v = v.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        let v = match v.split_once('#') {
            Some((before, _)) if URL_ATTRS.contains(&attr) => before.to_string(),
            _ => v,
        };
        if v.is_empty() && URL_ATTRS.contains(&attr) || v.starts_with("/_lingot/lang/") {
            return None;
        }
        return Some(format!("<{element} {attr}=\"{v}\">"));
    }
    // Rapport n° 54, m3 : un composant et ses options ne se traduisent pas
    // (`ui="form autosave"` envoie sans rechargement et enregistre seul) ;
    // la valeur, littérale, compte, aux blancs près.
    if attr == "ui" && !interpolated {
        let v: String = value
            .iter()
            .filter_map(|n| match n {
                TNode::Text(t) => Some(decode_attr(t).unwrap_or_else(|| t.clone())),
                _ => None,
            })
            .collect();
        let v = v.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        return Some(format!("<{element} ui=\"{v}\">"));
    }
    if !interpolated {
        return None;
    }
    // Ailleurs, seules les valeurs lues comptent : le texte autour se
    // traduit, un `{{t}}` aussi.
    let outs: Vec<String> = value
        .iter()
        .filter_map(|n| match n {
            TNode::Out { path, .. } => Some(format!("{{{{{}}}}}", path.join("."))),
            _ => None,
        })
        .collect();
    (!outs.is_empty()).then(|| format!("<{element} {attr}=\"{}\">", outs.join(" ")))
}

const URL_ATTRS: &[&str] = &[
    "href",
    "src",
    "action",
    "formaction",
    "poster",
    "cite",
    "data",
    "xlink:href",
    "ping",
    "srcset",
    "imagesrcset",
    "background",
    "manifest",
    "codebase",
    "longdesc",
    "usemap",
    "lingot-then",
];

/// Éléments qui peuvent porter `lingot-module`.
const MODULE_HOSTS: &[&str] = &["div", "section", "article", "aside", "figure", "span"];

/// La seule forme d'un hôte de module client.
const MODULE_FORM_FIX: &str = "write the host as `<div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_point\">fallback content</div>`: a literal module name (the file `client/chart.js`), optionally a load of the page and the actions the module calls, on a `<div>`, `<section>`, `<article>`, `<aside>`, `<figure>` or `<span>` with a closing tag, outside `{{#if}}` and `{{#each}}`, not on a `ui` component and not inside a `lingot-live` zone (put `lingot-live` on the host itself to have the module called when the page changes)";

/// Ce qu'une carte contient.
/// Rapport n° 60, m4 : ce qu'une coordonnée d'un lieu accepte.
pub const COORD_FIX: &str = "a coordinate is one number in degrees, written with a dot, or one value that is a number: `data-lat=\"48.8566\" data-lon=\"2.3522\"` (latitude from -90 to 90, longitude from -180 to 180), or `data-lat=\"{{p.lat}}\" data-lon=\"{{p.lon}}\"` with `lat` and `lon` columns of type `decimal(6)`; the map draws no marker for another value";

/// Une coordonnée littérale : un nombre décimal ordinaire (`-12.5`), sans
/// exposant, ni `inf`, ni `nan`.
fn coord_text(s: &str) -> Option<f64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let plain = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && digits.bytes().filter(|b| *b == b'.').count() <= 1
        && digits.bytes().any(|b| b.is_ascii_digit());
    if plain { s.parse().ok() } else { None }
}

const MAP_PLACES_FIX: &str = "write the places as links inside the map, in its own template: `<div ui=\"map\" ...><ul>{{#each places.rows as p}}<li><a href=\"/places/{{p.id}}\" data-lat=\"{{p.lat}}\" data-lon=\"{{p.lon}}\">{{p.name}}</a></li>{{/each}}</ul></div>`; each `<a href data-lat data-lon>` is a marker, and the list shows alone without JavaScript";

/// Éléments dont le contenu est du texte (phrasé) : un `<pre>` n'y va pas.
const INLINE_HOSTS: &[&str] = &[
    "p", "pre", "code", "span", "a", "button", "label", "summary", "h1", "h2", "h3", "h4", "h5", "h6", "em", "strong",
    "b", "i", "small", "kbd", "samp", "var", "q", "abbr", "cite", "dfn", "mark", "sub", "sup", "time", "u", "s", "dt",
    "legend", "caption", "svg", "math",
];

/// Longueur maximale d'un bloc `{{#code}}`.
const MAX_CODE_BYTES: usize = 64 * 1024;

struct Abort;
type TResult<T> = Result<T, Abort>;

struct P<'a> {
    /// La langue est dans le chemin (`[i18n] path = true`).
    lang_path: bool,
    src: &'a str,
    b: &'a [u8],
    i: usize,
    line: u32,
    col: u32,
    file: u32,
    file_name: &'a str,
    errs: Vec<Diagnostic>,
    forms: Vec<FormInfo>,
    statics: Vec<(String, Span)>,
    images: Vec<(Vec<Option<String>>, Span)>,
    oidc: Vec<(String, Span)>,
    messages: Vec<(String, Span)>,
    langs: Vec<(String, Span)>,
    themes: Vec<(String, Span)>,
    html: Vec<(bool, Span)>,
    texts: Vec<(String, Span)>,
    meta_texts: Vec<(String, String, Span)>,
    shape: Vec<String>,
    deferred_texts: Vec<(String, String, Span)>,
    css_reads: Vec<String>,
    css_links: Vec<(String, String)>,
    /// Élément ouvert dont le contenu est une valeur (`textarea`,
    /// `option`, `title`) : les messages y prennent `EscCtx::Field`.
    field: Option<String>,
    open_form: Option<usize>,
    depth: usize,
    /// Zone `lingot-live` ouverte : nom de son élément et nombre
    /// d'éléments de ce nom encore ouverts.
    live: Option<(String, usize)>,
    /// Hôtes `lingot-module` lus (10 décembre 2026).
    modules: Vec<ModuleUse>,
    coords: Vec<(Span, &'static str)>,
    form_targets: Vec<String>,
    base_tag: bool,
    loose_fields: Vec<LooseField>,
    form_includes: Vec<(String, usize, Span)>,
    loose_includes: Vec<String>,
    /// `id` littéral de chaque `<form>` du gabarit, et son rang s'il
    /// appelle une action.
    form_ids: Vec<(String, Option<usize>)>,
    /// Champs liés à un formulaire par `form="id"` : résolus en fin de
    /// gabarit.
    form_refs: Vec<(String, LooseField)>,
    /// Carte `ui="map"` ouverte : sa position, le nombre de `<div>` encore
    /// ouverts (elle comprise) et le nombre de lieux lus.
    map: Option<(Span, usize, usize)>,
    /// Première zone du gabarit, et inclusions écrites dans une zone.
    first_live: Option<Span>,
    live_includes: Vec<Span>,
    ui: Vec<UiUse>,
    classes: Vec<(String, Span)>,
    dynamic_classes: Vec<Span>,
    seo: Seo,
    /// `<label>` ouverts : (rang dans `labels`, indice de sa balise dans
    /// les nœuds du bloc, profondeur du bloc).
    label_stack: Vec<(usize, usize, usize)>,
    /// Chaque `<label>` lu : porte-t-il un texte (ou une sortie) ? Jugé à
    /// sa fermeture ; vrai s'il se ferme dans un autre bloc.
    labels: Vec<bool>,
    /// Valeurs littérales des `<label for>`, avec le rang du libellé.
    label_fors: Vec<(String, usize)>,
    /// `id` littéraux du gabarit (cibles d'`aria-labelledby`).
    ids: Vec<String>,
    /// Le dernier champ du formulaire ouvert n'a pas de composant `ui` :
    /// son nom d'élément (un `ui="error"` qui le suit est refusé).
    plain_field: Option<String>,
    /// `<head>` ouvert, et `<template>` ouverts.
    in_head: bool,
    /// Dans un bloc `{{#head}}` ; un bloc déjà lu dans ce gabarit.
    in_head_block: bool,
    /// Éléments ouverts qui n'admettent pas un `<pre>` (`<p>`, `<a>`,
    /// `<code>`...) : un bloc `{{#code}}` y est refusé.
    inline_open: usize,
    /// Blocs `{{#code}}` lus.
    code: Vec<Span>,
    jsonld: Vec<Span>,
    /// `{{markdown x}}` lus.
    markdown: Vec<Span>,
    markdown_fields: Vec<Span>,
    text_includes: Vec<(Span, String)>,
    /// Une inclusion écrite dans le tableau éditable ouvert (rapport n° 57,
    /// m6) : nommée si le tableau n'a pas de cellule éditable.
    edit_table_include: Option<String>,
    head_block_seen: bool,
    /// Éléments ouverts, du plus extérieur au plus intérieur (sans les
    /// éléments vides) ; une balise fermante retire jusqu'à son élément.
    open_elems: Vec<String>,
    /// Le `{{#head}}` du gabarit, écrit hors de tout élément.
    head_outside: Option<Span>,
    /// `<meta>` en cours : position d'une interpolation dans son `content`,
    /// permise pour `name="description"` seulement (jugé à la fin de la
    /// balise, `name` pouvant suivre `content`).
    meta_content: Option<Span>,
    template_depth: usize,
    controls: Vec<Control>,
    /// Dernier champ `ui` du formulaire ouvert : celui que décrit un
    /// `ui="error"` qui le suit.
    last_control: Option<usize>,
    error_zone: Option<ErrorZone>,
    /// Zone d'erreur fermée par la dernière balise lue, à envelopper.
    error_done: Option<ErrorZone>,
    /// `<button>` et `<a>` ouverts : une icône seule dans l'un d'eux exige
    /// un libellé (E0518, tranche 2).
    interactive: Vec<Interactive>,
    /// Rapport n° 47 : onglets ouverts (M7), `<summary>` attendu en premier
    /// enfant d'un `<details>` (B15), `id` et cibles (M8), `aria-labelledby`
    /// des boutons et des dialogues (B6), listes filtrées et styles.
    tabs: Vec<Tabs>,
    summary_due: Option<Span>,
    id_uses: Vec<IdUse>,
    targets: Vec<TargetUse>,
    labelledby_refs: Vec<(Option<String>, Span)>,
    filters: Vec<Span>,
    references: Vec<(String, Span)>,
    styles: Vec<Span>,
    lists: Vec<ListUse>,
    /// Tableaux `ui="datatable"` ouverts : (liste, `<table>` ouverts dedans,
    /// profondeur des blocs).
    tables: Vec<(usize, usize, usize, usize)>,
    /// `{{#each}}` ouverts (rapport n° 48) : un en-tête triable répété par
    /// une liste est refusé.
    each_depth: usize,
    /// Dans le corps d'un `{{#each}}`, hors de son `{{else}}` (rapport
    /// n° 50, B4) : un état vide y serait répété à chaque ligne.
    in_each_body: bool,
    /// `<td ui="empty">` ouverts : (`<td>` ouverts dedans, profondeur des
    /// blocs).
    empty_cells: Vec<(usize, usize)>,
    /// Interface riche, tranche 2 (10 décembre 2026) : le tableau
    /// `ui="datatable editable"` ouvert : (rang dans `tables`, cellules
    /// éditables lues, position).
    edit_table: Option<(usize, usize, Span)>,
    /// Formulaire d'une cellule éditable ouvert : (noms des champs
    /// visibles, sans nom compris (`""`), un bouton d'envoi vu, position).
    /// Deux champs de même nom dans `{{#if}}` et `{{else}}` (une case
    /// cochée ou non) éditent une seule colonne.
    cell_form: Option<(Vec<String>, bool, Span)>,
    /// `ui="form"` ouvert (11 décembre 2026) : sa position et, s'il lui
    /// manque un texte requis, le message et la correction. Jugé à la
    /// fermeture : un formulaire sans champ à remplir n'en a pas besoin.
    form_due: Option<(Span, Option<(String, String)>)>,
    /// `{{else if c}}` vient d'être lu (11 décembre 2026) : la branche
    /// `else` qui s'ouvre ne contient qu'un `{{#if c}}`, fermé par le même
    /// `{{/if}}`.
    else_if: Option<(TExpr, Span)>,
    /// Branches `{{else if}}` ouvertes (voir `MAX_ELSE_IF`).
    links: usize,
    /// Squelette ouvert : son élément (rapport n° 48, B6).
    skeleton: Option<String>,
    /// Rapport n° 49, B1 : éléments ouverts qui portent un `id` littéral
    /// (cible possible d'`aria-labelledby`) : (`id`, élément, ouverts de
    /// même nom dedans, contenu vu). Un contenu : texte, sortie, message ou
    /// élément enfant.
    id_open: Vec<(String, String, usize, bool)>,
    /// Rapport n° 49, B4 : champs sans `ui` écrits dans un `<label>` : (rang
    /// du libellé, position). Un `<label>` nomme un seul champ, avec ou
    /// sans composant.
    plain_labelled: Vec<(usize, Span)>,
    /// `id` des éléments fermés sans contenu : ils ne nomment rien.
    empty_ids: Vec<String>,
    /// En-tête triable ouvert : (liste, colonne, profondeur des blocs, rang
    /// de son contenu dans les nœuds, position).
    sort_th: Option<(usize, String, usize, usize, Span)>,
    /// Pagination ouverte : (liste, `<nav>` ouverts dedans, `first` vu,
    /// `next` vu, position, profondeur des blocs, `prev` vu).
    pager: Option<(usize, usize, bool, bool, Span, usize, bool)>,
    /// Composants qui marquent l'élément courant (`breadcrumb`, `steps`) :
    /// (composant, élément, ouverts dedans, `aria-current` vu, position).
    currents: Vec<Current>,
    /// Tranche 6 : l'agenda ouvert.
    sched: Option<Sched>,
    /// Le graphique ouvert (14 décembre 2026).
    chart: Option<ChartOpen>,
    /// Tranche 5 (10 décembre 2026) : composants qui contiennent d'autres
    /// éléments (groupes, libellés flottants...), du plus extérieur au plus
    /// intérieur.
    boxes: Vec<UiBox>,
    /// Rapport n° 60, m22 : un `ui="scrolltop"` déjà lu dans le gabarit.
    scrolltop: bool,
    /// Tranche 5 : tableaux `datatable stack` ouverts, par leur rang dans
    /// `tables`.
    stack_tables: Vec<usize>,
    /// Tranche 5 : le champ qui s'ouvre est celui d'un `floatlabel`, Lingot
    /// lui pose `placeholder=" "`.
    placeholder_due: bool,
}

/// Un composant de la tranche 5 qui contient d'autres éléments, jugé à sa
/// fermeture.
#[derive(Clone, Debug)]
struct UiBox {
    comp: &'static str,
    /// `open_elems.len()` à son ouverture, lui compris : un enfant direct
    /// s'ouvre au rang suivant.
    level: usize,
    /// Premier enfant attendu (`legend`, `header`).
    first_due: Option<&'static str>,
    /// Champs lus dedans.
    fields: usize,
    /// Une icône (`iconfield`), une pastille (`overlaybadge`), le texte
    /// d'un libellé flottant après son champ.
    icon: bool,
    badge: bool,
    text_after: bool,
    span: Span,
    /// Rapport n° 60 : profondeur des blocs à son ouverture ; un enfant
    /// compté dans un `{{#if}}` ou un `{{#each}}` rend les comptes
    /// incertains (`loose`).
    depth: usize,
    loose: bool,
    /// Un contenu (texte ou élément) ; un texte écrit directement dedans.
    content: bool,
    stray: bool,
    /// Son élément est un `<a>` (pastille lien).
    link: bool,
    /// `selectbutton` : libellés, nature des champs (bouton radio ou
    /// case), `name` littéral des boutons radio, boutons `checked`.
    labels: usize,
    radio: Option<bool>,
    radio_name: Option<String>,
    checked: usize,
    /// `<span>` d'un libellé flottant, pastilles d'un `overlaybadge`.
    spans: usize,
    badges: usize,
    /// `timeline` : éléments lus dans l'événement courant, `<time>` vu.
    li_children: usize,
}

/// Un composant qui marque l'élément courant (`breadcrumb`, `steps`,
/// `sidenav`) : rapport n° 48, M5.
#[derive(Clone, Debug)]
struct Current {
    comp: &'static str,
    /// Son élément, et ceux de même nom ouverts dedans.
    elem: String,
    nest: usize,
    /// `aria-current` vu.
    seen: bool,
    span: Span,
    /// Profondeur des blocs à son ouverture : `aria-current` y est écrit,
    /// hors de tout `{{#if}}` et `{{#each}}`.
    depth: usize,
    /// Un `<ol>` vu (fil d'Ariane).
    ol: bool,
    /// Tranche 6 : liens d'un `ui="steps"`, que Lingot marque quand leur
    /// `href` est la page servie.
    links: usize,
    /// Rapport n° 64 : l'adresse littérale de chaque lien que Lingot
    /// marque (`None` : elle porte une valeur de la page).
    hrefs: Vec<Option<String>>,
    /// Rapport n° 65 : le texte d'une adresse qui ne lit que des
    /// paramètres de la page (`/t?view={{params.view}}`).
    dyn_hrefs: Vec<String>,
    /// Rang de sa balise dans les nœuds (`usize::MAX` : pas encore posé).
    at: usize,
}

/// Un `ui="scheduler"` ouvert (tranche 6).
#[derive(Clone, Debug)]
struct Sched {
    span: Span,
    /// Rang de sa balise dans les nœuds, et sa fin.
    at: usize,
    tag_end: usize,
    /// `open_elems.len()` à son ouverture, lui compris.
    level: usize,
    depth: usize,
    each: usize,
    date: Option<(Vec<String>, Span)>,
    view: Option<(Vec<String>, Span)>,
    labels: Vec<TNode>,
    default_view: &'static str,
    sunday: bool,
    lang: Option<String>,
    /// Le lien d'un événement : début, fin, catégorie.
    #[allow(clippy::type_complexity)]
    event: Option<(
        (Vec<String>, Span),
        Option<(Vec<String>, Span)>,
        Option<(Vec<String>, Span)>,
    )>,
}

/// Un `ui="chart"` ouvert (14 décembre 2026).
#[derive(Clone, Debug)]
struct ChartOpen {
    span: Span,
    at: usize,
    tag_end: usize,
    level: usize,
    depth: usize,
    each: usize,
    labels: Vec<TNode>,
    kind: ChartKind,
    horizontal: bool,
    stacked: bool,
    zero: bool,
    size: u8,
    max: Option<(usize, Span)>,
    lang: Option<String>,
    /// Le point : `data-x`, `data-y`, `data-series`.
    point: Option<(SchedPath, (Vec<String>, Span), SchedPath)>,
    /// Boucles ouvertes dans le graphique, et la moitié `{{else}}` de l'une
    /// d'elles en cours de lecture (rapport n° 69, A-m11) : le message
    /// nomme ce qui est écrit.
    loops: usize,
    in_else: bool,
}

/// Un chemin lu sur un agenda (`{{params.day}}`, `{{m.starts_at}}`), s'il est écrit.
type SchedPath = Option<(Vec<String>, Span)>;

/// Attributs que Lingot lit sans les réécrire (tranche 6).
const T6_ATTRS: &[&str] = &[
    "data-scheduler-date",
    "data-scheduler-view",
    "data-scheduler-labels",
    "data-start",
    "data-end",
    "data-category",
    "data-rating",
    // Graphiques (14 décembre 2026).
    "data-chart-labels",
    "data-chart-max",
    "data-x",
    "data-y",
    "data-series",
];

const CHART_FIX: &str = "write the chart as one loop over its points, each an empty `<data>`: `<figure ui=\"chart bar\" lang=\"en\" aria-label=\"Sales by month\" data-chart-labels=\"Month|Sales|Data|No data\">{{#each sales.rows as s}}<data data-x=\"{{s.month}}\" data-y=\"{{s.amount}}\"></data>{{/each}}</figure>`; Lingot draws the axes, the marks, the legend and the table of the data";

const ELSE_IN_CHART_FIX: &str = "remove the `{{else}}` half: Lingot draws the empty chart itself, and says so with the fourth text of `data-chart-labels`";

const SCHED_FIX: &str = "write the agenda as one loop over its events, each a link: `<div ui=\"scheduler\" aria-label=\"Team agenda\" data-scheduler-date=\"{{params.day}}\" data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\">{{#each meetings.rows as m}}<a href=\"/meetings/{{m.id}}\" data-start=\"{{m.starts_at}}\" data-end=\"{{m.ends_at}}\">{{m.title}}</a>{{/each}}</div>`; Lingot writes the header, the days and the place of each event";

const RATING_FIX: &str = "write one `<label>` per star, in order, each holding a plain radio button of the same `name` whose `value` is its rank, then its text: `<fieldset ui=\"rating\"><legend>Your rating</legend><label><input type=\"radio\" name=\"score\" value=\"1\"> 1 star</label><label><input type=\"radio\" name=\"score\" value=\"2\"> 2 stars</label>...</fieldset>`; the sheet draws the stars, the text is what a screen reader says";

const PROFILE_FIX: &str = "write, in this order, an optional cover `<img>`, the avatar, a `<div>` with the name in a heading, then, if wanted, a `<div>` of actions and a `<dl>` of counters: `<header ui=\"profile\"><img src=\"/cover.jpg\" alt=\"\"><span ui=\"avatar\">AL</span><div><h1>Ada Lovelace</h1><p>Mathematician</p></div><div><a ui=\"button\" href=\"/follow\">Follow</a></div><dl><div><dt>Posts</dt><dd>128</dd></div></dl></header>`";

/// Un `<div ui="tabs">` (ou `<nav ui="tabs">`) ouvert : ses enfants directs
/// sont des `<details>` de même `name` (des liens pour un `<nav>`).
#[derive(Clone, Debug)]
struct Tabs {
    span: Span,
    nav: bool,
    /// Éléments ouverts sous lui, sans lui.
    open: usize,
    name: Option<String>,
    count: usize,
    opened: usize,
    current: bool,
}

/// `<meta name>` et `<meta property>` dont le `content` est un texte de la
/// page (rapport n° 51, puis n° 52, B5) : une interpolation y est admise
/// (`{{t 'clé'}}`, une valeur, `{{request.url}}`), et un texte écrit en dur
/// s'y traduit (E0516).
const SHOWN_META_NAMES: &[&str] = &[
    "description",
    "twitter:title",
    "twitter:description",
    "twitter:image:alt",
];
const SHOWN_META_PROPERTIES: &[&str] = &["og:title", "og:description", "og:url", "og:site_name", "og:image:alt"];

/// Éléments vides du HTML : sans balise fermante.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
];

/// Un `<button>` ou un `<a>` ouvert.
#[derive(Clone, Debug)]
struct Interactive {
    name: String,
    span: Span,
    /// `aria-label` non vide ou `aria-labelledby`.
    labelled: bool,
    /// Un texte, une sortie, un `alt` ou une icône nommée.
    text: bool,
    /// Une icône `ui="icon"`.
    icon: bool,
    /// Icônes `ui="icon"` dedans, et un autre contenu visible (avatar,
    /// image) : un bouton n'est carré que pour une icône seule (rapport
    /// n° 48, M3).
    icons: usize,
    extra: bool,
    /// Un lien de pagination : il porte un texte (rapport n° 48, M6).
    page_link: bool,
    /// Un texte visible (hors infobulle et `sr-only`).
    shown: bool,
    /// Dans une infobulle ou un `sr-only` : nombre de `<span>` ouverts.
    quiet: usize,
    /// `ui="button"` : (rang de sa balise dans les nœuds du bloc,
    /// profondeur du bloc, rang dans `ui`) ; il reçoit
    /// `ui-button-icon-only` s'il ne montre qu'une icône.
    button: Option<(usize, usize, usize)>,
    /// Éléments ouverts sous lui (une infobulle est un enfant direct).
    inner: usize,
    /// Sous un élément `hidden` ou `aria-hidden` : `inner` à son ouverture.
    /// Son texte ne nomme pas le bouton (rapport n° 47, B6).
    mute: Option<usize>,
    /// Rapport n° 60, M8 : un élément qui doit porter un nom sans être un
    /// bouton ni un lien (libellé d'un choix, légende, en-tête d'un
    /// panneau), ou le lien `scrolltop` : (ce qu'il est, son composant).
    need: Option<(&'static str, &'static str)>,
}

/// Commandes d'invocation qu'un bouton peut porter (`command`) : celles du
/// navigateur, sans JavaScript.
const COMMANDS: &[&str] = &[
    "show-modal",
    "close",
    "request-close",
    "toggle-popover",
    "show-popover",
    "hide-popover",
];

/// Imbrication maximale des blocs, et taille maximale d'une condition.
/// Attributs booléens qu'un `{{#if c}}attr{{/if}}` pose dans une balise, et
/// les éléments qui les portent. Liste fermée : aucun n'ouvre une adresse,
/// un script ni un style ; `multiple`, `hidden`, `open` n'y sont pas (ils
/// changent ce que Lingot vérifie de la balise).
const BOOL_ATTRS: &[(&str, &[&str])] = &[
    ("checked", &["input"]),
    ("selected", &["option"]),
    (
        "disabled",
        &[
            "input", "select", "textarea", "button", "option", "optgroup", "fieldset",
        ],
    ),
    ("required", &["input", "select", "textarea"]),
    ("readonly", &["input", "textarea"]),
];
const BOOL_ATTR_FIX: &str = "inside a tag, `{{#if <condition>}}checked{{/if}}` sets one boolean attribute alone, `checked`, `selected`, `disabled`, `required` or `readonly`: `<input type=\"checkbox\" name=\"done\" {{#if row.done}}checked{{/if}}>`; for a valued attribute interpolate the value (`aria-pressed=\"{{row.liked}}\"`); for anything else wrap whole elements in `{{#if}}`";

const MAX_BLOCK_DEPTH: usize = 32;
/// Branches `{{else if}}` ouvertes à la fois (rapport n° 62, m8) : une
/// chaîne à plat n'est pas une imbrication, elle a sa propre borne.
const MAX_ELSE_IF: usize = 64;
const MAX_COND_TOKENS: usize = 200;

/// Fin d'une suite de nœuds.
#[derive(Debug, PartialEq)]
enum Stop {
    Eof,
    Else,
    Close(String),
}

/// Analyse un gabarit.
pub fn parse_template(file: u32, file_name: &str, src: &str) -> (Template, Vec<Diagnostic>) {
    parse_template_with(file, file_name, src, false)
}

/// Comme [`parse_template`] ; `lang_path` : l'application met la langue
/// dans le chemin (`[i18n] path = true`). Les liens vers une page
/// reçoivent alors [`TNode::LangPrefix`], et les liens de langue
/// deviennent [`TNode::LangHref`]. Sans elle, rien ne change.
pub fn parse_template_with(file: u32, file_name: &str, src: &str, lang_path: bool) -> (Template, Vec<Diagnostic>) {
    // Rapport n° 46, B4 : un caractère de contrôle n'a rien à faire dans un
    // gabarit (U+0001 sert aussi de marque interne).
    if let Some((at, c)) = src
        .char_indices()
        .find(|(_, c)| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
    {
        let before = &src[..at];
        let line = before.matches('\n').count() as u32 + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) as u32 + 1;
        let diag = Diagnostic::new(
            "E0501",
            file_name,
            Span::new(file, line, col),
            format!("control character U+{:04X} in a template", c as u32),
            "remove it: a template is text; write a visible character, or `&#...;` for a symbol",
        );
        return (
            Template {
                broken: true,
                ..Template::default()
            },
            vec![diag],
        );
    }
    let mut p = P {
        src,
        b: src.as_bytes(),
        i: 0,
        line: 1,
        col: 1,
        file,
        file_name,
        errs: Vec::new(),
        forms: Vec::new(),
        statics: Vec::new(),
        images: Vec::new(),
        oidc: Vec::new(),
        messages: Vec::new(),
        langs: Vec::new(),
        themes: Vec::new(),
        html: Vec::new(),
        texts: Vec::new(),
        meta_texts: Vec::new(),
        shape: Vec::new(),
        deferred_texts: Vec::new(),
        css_reads: Vec::new(),
        css_links: Vec::new(),
        field: None,
        open_form: None,
        depth: 0,
        live: None,
        first_live: None,
        live_includes: Vec::new(),
        ui: Vec::new(),
        classes: Vec::new(),
        dynamic_classes: Vec::new(),
        seo: Seo::default(),
        label_stack: Vec::new(),
        labels: Vec::new(),
        label_fors: Vec::new(),
        ids: Vec::new(),
        plain_field: None,
        in_head: false,
        in_head_block: false,
        inline_open: 0,
        code: Vec::new(),
        jsonld: Vec::new(),
        markdown: Vec::new(),
        markdown_fields: Vec::new(),
        text_includes: Vec::new(),
        edit_table_include: None,
        head_block_seen: false,
        open_elems: Vec::new(),
        head_outside: None,
        meta_content: None,
        template_depth: 0,
        controls: Vec::new(),
        last_control: None,
        error_zone: None,
        error_done: None,
        interactive: Vec::new(),
        tabs: Vec::new(),
        summary_due: None,
        id_uses: Vec::new(),
        targets: Vec::new(),
        labelledby_refs: Vec::new(),
        filters: Vec::new(),
        references: Vec::new(),
        modules: Vec::new(),
        coords: Vec::new(),
        form_targets: Vec::new(),
        base_tag: false,
        loose_fields: Vec::new(),
        form_includes: Vec::new(),
        loose_includes: Vec::new(),
        form_ids: Vec::new(),
        form_refs: Vec::new(),
        map: None,
        styles: Vec::new(),
        lists: Vec::new(),
        tables: Vec::new(),
        sort_th: None,
        pager: None,
        currents: Vec::new(),
        sched: None,
        chart: None,
        boxes: Vec::new(),
        scrolltop: false,
        stack_tables: Vec::new(),
        placeholder_due: false,
        each_depth: 0,
        in_each_body: false,
        empty_cells: Vec::new(),
        edit_table: None,
        cell_form: None,
        form_due: None,
        else_if: None,
        links: 0,
        skeleton: None,
        id_open: Vec::new(),
        plain_labelled: Vec::new(),
        empty_ids: Vec::new(),
        lang_path,
    };
    let nodes = match p.nodes() {
        Ok((nodes, Stop::Eof)) => nodes,
        Ok((nodes, stop)) => {
            let sp = p.span();
            let what = match stop {
                Stop::Else => "{{else}}".to_string(),
                Stop::Close(n) => format!("{{{{/{n}}}}}"),
                Stop::Eof => unreachable!(),
            };
            p.errs.push(Diagnostic::new(
                "E0120",
                file_name,
                sp,
                format!("`{what}` has no matching opening block"),
                "remove it, or open the block first with `{{#if ...}}` or `{{#each ... as name}}`",
            ));
            nodes
        }
        Err(Abort) => Vec::new(),
    };
    let mut nodes = nodes;
    p.bind_form_refs();
    p.finish_controls(&mut nodes);
    (
        Template {
            nodes,
            forms: p.forms,
            statics: p.statics,
            images: p.images,
            oidc: p.oidc,
            messages: p.messages,
            langs: p.langs,
            themes: p.themes,
            html: p.html,
            texts: p.texts,
            meta_texts: p.meta_texts,
            shape: p.shape,
            deferred_texts: p.deferred_texts,
            css_reads: p.css_reads,
            css_links: p.css_links,
            live: p.first_live,
            live_includes: p.live_includes,
            broken: !p.errs.is_empty(),
            ui: p.ui,
            classes: p.classes,
            dynamic_classes: p.dynamic_classes,
            seo: p.seo,
            ids: p.id_uses,
            targets: p.targets,
            filters: p.filters,
            references: p.references,
            modules: p.modules,
            coords: p.coords,
            form_targets: p.form_targets,
            base_tag: p.base_tag,
            loose_fields: p.loose_fields,
            form_includes: p.form_includes,
            loose_includes: p.loose_includes,
            styles: p.styles,
            lists: p.lists,
            code: p.code,
            jsonld: p.jsonld,
            markdown: p.markdown,
            markdown_fields: p.markdown_fields,
            text_includes: p.text_includes,
            head_outside: p.head_outside,
        },
        p.errs,
    )
}

impl<'a> P<'a> {
    /// Rapport n° 62, M3 : rattache chaque champ lié par `form="id"` au
    /// formulaire de ce gabarit qui porte cet `id`, et rejuge ce formulaire
    /// (E0517 dans une zone, E0518 sans ses textes).
    fn bind_form_refs(&mut self) {
        for (id, loose) in std::mem::take(&mut self.form_refs) {
            let fi = match self.form_ids.iter().find(|f| f.0 == id) {
                None => {
                    self.errs.push(Diagnostic::new(
                        "E0507",
                        self.file_name,
                        loose.span,
                        format!("`form=\"{id}\"` names no `<form id=\"{id}\">` of this template"),
                        "write the field inside its `<form>`, or in the template that holds the form with this literal `id`: Lingot checks a form with its fields, and follows `form=` inside one template",
                    ));
                    continue;
                }
                // Un formulaire de recherche (`method=\"get\"`) : rien à juger.
                Some((_, None)) => continue,
                Some((_, Some(fi))) => *fi,
            };
            let form = &mut self.forms[fi];
            form.fields.extend(loose.field);
            if !loose.typed || form.typed {
                continue;
            }
            form.typed = true;
            if let Some((code, msg, fix)) = typed_form_fault(form) {
                let d = Diagnostic::new(code, self.file_name, loose.span, msg, fix);
                self.errs.push(d);
            }
        }
    }

    fn span(&self) -> Span {
        Span::new(self.file, self.line, self.col)
    }

    fn at(&self, s: &str) -> bool {
        self.src[self.i..].starts_with(s)
    }

    fn at_ci(&self, s: &str) -> bool {
        let end = self.i + s.len();
        end <= self.b.len() && self.b[self.i..end].eq_ignore_ascii_case(s.as_bytes())
    }

    fn eof(&self) -> bool {
        self.i >= self.b.len()
    }

    /// Avance d'un caractère et le rend.
    fn next(&mut self) -> char {
        let c = self.src[self.i..].chars().next().unwrap();
        self.i += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        c
    }

    fn skip(&mut self, n: usize) {
        let end = self.i + n;
        while self.i < end {
            self.next();
        }
    }

    fn skip_ws(&mut self) {
        while !self.eof() && self.b[self.i].is_ascii_whitespace() {
            self.next();
        }
    }

    fn fail<T>(
        &mut self,
        code: &'static str,
        span: Span,
        msg: impl Into<String>,
        fix: impl Into<String>,
    ) -> TResult<T> {
        self.errs.push(Diagnostic::new(code, self.file_name, span, msg, fix));
        Err(Abort)
    }

    /// Lit des nœuds jusqu'à la fin, un `{{else}}` ou une fermeture de bloc.
    fn nodes(&mut self) -> TResult<(Vec<TNode>, Stop)> {
        // Rapport n° 62, m8 : la branche d'un `{{else if}}` continue son
        // `{{#if}}`, elle n'imbrique rien.
        if let Some((_, span)) = &self.else_if {
            let span = *span;
            self.links += 1;
            if self.links > MAX_ELSE_IF {
                return self.fail(
                    "E0106",
                    span,
                    format!("more than {MAX_ELSE_IF} `{{{{else if}}}}` branches are open at once"),
                    "choose the value in the view and print it (a column `case when ... then ... end`), or move part of the branches to a partial and include it with `{{> name}}`",
                );
            }
            let r = self.nodes_inner();
            self.links -= 1;
            return r;
        }
        self.depth += 1;
        if self.depth > MAX_BLOCK_DEPTH {
            let span = self.span();
            return self.fail(
                "E0106",
                span,
                format!("blocks nested more than {MAX_BLOCK_DEPTH} levels deep"),
                "move the inner blocks to a partial and include it with `{{> name}}`",
            );
        }
        let r = self.nodes_inner();
        self.depth -= 1;
        r
    }

    /// Un bloc `{{#if}}` dont la condition vient d'être lue : ses branches,
    /// jusqu'à son `{{/if}}`.
    fn if_block(&mut self, cond: TExpr, span: Span) -> TResult<TNode> {
        // Un texte dans un `{{#if}}` sans `{{else}}` ne nomme
        // pas toujours le bouton qui l'entoure ; avec un
        // `{{else}}` qui en a un aussi, si (rapport n° 47, B6).
        let k = self.interactive.len();
        let before = self.take_text(k);
        let (then, stop) = self.nodes()?;
        let in_then = self.take_text(k);
        let mut in_else = None;
        let els = match stop {
            Stop::Else => {
                let (els, stop2) = self.nodes()?;
                self.expect_close(stop2, "if", span)?;
                in_else = self.take_text(k);
                els
            }
            other => {
                self.expect_close(other, "if", span)?;
                Vec::new()
            }
        };
        if let Some(b) = before
            && let Some(i) = self.interactive.get_mut(k - 1)
        {
            i.text = b || in_then == Some(true) && in_else == Some(true);
        }
        Ok(TNode::If {
            cond,
            then,
            els,
            span,
            failed_form: false,
        })
    }

    fn nodes_inner(&mut self) -> TResult<(Vec<TNode>, Stop)> {
        let mut out: Vec<TNode> = Vec::new();
        let mut text = String::new();
        // Texte lu par une personne depuis la dernière balise ou sortie
        // (sans les commentaires) et sa position : relevé s'il porte des
        // mots (E0516, jugé par le vérificateur).
        let mut human = String::new();
        let mut human_at: Option<Span> = None;
        macro_rules! flush {
            () => {
                if let Some(at) = human_at.take() {
                    if let Some(excerpt) = words(&human) {
                        self.texts.push((excerpt, at));
                    }
                    human.clear();
                }
                if !text.is_empty() {
                    out.push(TNode::Text(std::mem::take(&mut text)));
                }
            };
        }
        // `{{else if c}}` : cette branche `else` est un `{{#if c}}` seul, qui
        // lit le `{{/if}}` commun.
        if let Some((cond, span)) = self.else_if.take() {
            let node = self.if_block(cond, span)?;
            self.zone_closed_here()?;
            return Ok((vec![node], Stop::Close("if".to_string())));
        }
        loop {
            if self.eof() {
                flush!();
                self.zone_closed_here()?;
                return Ok((out, Stop::Eof));
            }
            if self.at("{{") {
                let span = self.span();
                let tag = self.mustache()?;
                if self.in_head_block
                    && self.field.is_none()
                    && matches!(tag, Tag::Out(_) | Tag::Msg(..) | Tag::Markdown(..) | Tag::Fmt(..))
                {
                    return self.fail(
                        "E0506",
                        span,
                        "text in `{{#head}}`",
                        "write the value inside `<title>` or in the `content` of a `<meta>`: `{{#head}}<title>{{post.title}}</title>{{/head}}`; a text outside them ends `<head>` for the browser",
                    );
                }
                match tag {
                    Tag::Out(path) => {
                        flush!();
                        self.loose_in_tabs(span)?;
                        self.in_skeleton(span)?;
                        self.mark_text();
                        out.push(TNode::Out {
                            path,
                            ctx: EscCtx::Text,
                            span,
                        });
                    }
                    Tag::If(cond) => {
                        flush!();
                        let node = self.if_block(cond, span)?;
                        out.push(node);
                    }
                    Tag::Each(list, var) => {
                        flush!();
                        // Tranche 3 : le premier `{{#each <load>.rows}}` d'un
                        // tableau nomme le chargement qu'il montre.
                        if let Some(&(li, _, _, _)) = self.tables.last()
                            && self.lists[li].load.is_none()
                            && list.len() == 2
                            && list[1] == "rows"
                        {
                            self.lists[li].load = Some(list[0].clone());
                        }
                        // Une liste peut être vide : son texte ne nomme rien.
                        let k = self.interactive.len();
                        let before = self.take_text(k);
                        if let Some(c) = &mut self.chart {
                            c.loops += 1;
                        }
                        self.each_depth += 1;
                        let outer_body = std::mem::replace(&mut self.in_each_body, true);
                        let body = self.nodes();
                        self.each_depth -= 1;
                        self.in_each_body = false;
                        let (body, stop) = match body {
                            Ok(b) => b,
                            Err(e) => {
                                self.in_each_body = outer_body;
                                return Err(e);
                            }
                        };
                        if let Some(b) = before
                            && let Some(i) = self.interactive.get_mut(k - 1)
                        {
                            i.text = b;
                        }
                        let els = match stop {
                            Stop::Else => {
                                if let Some((_, at)) = self.else_if.take() {
                                    return self.fail(
                                        "E0501",
                                        at,
                                        "`{{else if ...}}` in an `{{#each}}`",
                                        "the `{{else}}` of a loop is shown when the list is empty and takes no condition: write `{{else}}{{#if ...}} ... {{/if}}{{/each}}`; `{{else if}}` continues an `{{#if}}`",
                                    );
                                }
                                if let Some(c) = &mut self.chart {
                                    c.in_else = true;
                                }
                                let (els, stop2) = self.nodes()?;
                                if let Some(c) = &mut self.chart {
                                    c.in_else = false;
                                }
                                self.expect_close(stop2, "each", span)?;
                                els
                            }
                            other => {
                                self.expect_close(other, "each", span)?;
                                Vec::new()
                            }
                        };
                        self.in_each_body = outer_body;
                        out.push(TNode::Each {
                            list,
                            var,
                            body,
                            els,
                            span,
                        });
                    }
                    Tag::Msg(key, args) => {
                        flush!();
                        self.loose_in_tabs(span)?;
                        self.in_skeleton(span)?;
                        self.mark_text();
                        self.messages.push((key.clone(), span));
                        let ctx = if self.field.is_some() {
                            EscCtx::Field
                        } else {
                            EscCtx::Text
                        };
                        out.push(TNode::Msg { key, args, ctx, span });
                    }
                    Tag::Fmt(path, kind) => {
                        flush!();
                        // `{{links}}` écrit des liens : pas dans un lien, un
                        // bouton ou un champ. `{{date}}` : pas dans un champ.
                        let in_field = self.field.is_some().then(|| "a form field".to_string());
                        let refused = match &kind {
                            Fmt::Links { .. } => in_field.or_else(|| {
                                self.open_elems
                                    .iter()
                                    .find(|e| {
                                        matches!(e.as_str(), "a" | "button" | "title" | "option" | "summary" | "label")
                                    })
                                    .map(|e| format!("`<{e}>`"))
                            }),
                            Fmt::Date(_) | Fmt::Money { .. } | Fmt::Number(_) => in_field,
                            Fmt::Input(_) => None,
                        };
                        if let Some(what) = refused {
                            let name = match kind {
                                Fmt::Date(_) => "date",
                                Fmt::Number(_) => "number",
                                Fmt::Money { .. } => "money",
                                _ => "links",
                            };
                            return self.fail(
                                "E0120",
                                span,
                                format!("`{{{{{name}}}}}` inside {what}"),
                                format!("write `{{{{{name} ...}}}}` in the content of an element such as `<p>` or `<time>`; here, print the raw value with `{{{{{}}}}}`", path.join(".")),
                            );
                        }
                        self.loose_in_tabs(span)?;
                        self.in_skeleton(span)?;
                        self.mark_text();
                        out.push(TNode::Fmt { path, kind, span });
                    }
                    Tag::Include(name, args) => {
                        flush!();
                        if self.in_head_block {
                            return self.fail(
                                "E0506",
                                span,
                                format!("inclusion `{{{{> {name}}}}}` in `{{{{#head}}}}`"),
                                "write the `<title>`, `<meta>` and `<link>` of the block in place: a `{{#head}}` block includes nothing",
                            );
                        }
                        // Rapport n° 49, M5 : la structure d'un composant
                        // (élément courant, liens d'une pagination, squelette
                        // vide, texte d'un en-tête triable, panneaux d'onglets)
                        // se juge là où il est écrit ; une inclusion y
                        // apporterait ce que la règle ne voit pas.
                        if let Some((comp, what)) = self.include_host() {
                            return self.fail(
                                "E0517",
                                span,
                                format!("inclusion `{{{{> {name}}}}}` inside `ui=\"{comp}\"`"),
                                format!(
                                    "write the content of `ui=\"{comp}\"` in this template, or move the whole component into `_{name}.html`: Lingot checks {what} where the component is written, not across an inclusion"
                                ),
                            );
                        }
                        if self.live.is_some() {
                            self.live_includes.push(span);
                        }
                        if let Some(what) = self.no_block_here() {
                            self.text_includes.push((span, what));
                        }
                        if self.edit_table.is_some() {
                            self.edit_table_include.get_or_insert_with(|| name.clone());
                        }
                        // Rapport n° 62, M3 : les champs du gabarit inclus
                        // sont ceux du formulaire ouvert ici.
                        match self.open_form {
                            Some(fi) => self.form_includes.push((name.clone(), fi, span)),
                            None => self.loose_includes.push(name.clone()),
                        }
                        out.push(TNode::Include { name, args, span });
                    }
                    Tag::Head => {
                        flush!();
                        // Rapport n° 51 : au premier niveau, une fois, hors
                        // d'un élément ouvert du corps.
                        // Rapport n° 52, m1 : hors de tout élément (une
                        // page), ou enfant direct de `<head>` (une mise en
                        // page) ; jamais dans le corps, où un moteur de
                        // recherche ne lit ni titre ni description.
                        let placed = match self.open_elems.last() {
                            None => true,
                            Some(e) => e == "head",
                        };
                        if self.depth != 1 || self.head_block_seen || self.field.is_some() || !placed {
                            return self.fail(
                                "E0506",
                                span,
                                if self.head_block_seen {
                                    "a second `{{#head}}` block in this template".to_string()
                                } else if self.depth != 1 || self.field.is_some() {
                                    "`{{#head}}` inside a block or an element".to_string()
                                } else {
                                    format!(
                                        "`{{{{#head}}}}` inside `<{}>`",
                                        self.open_elems.last().map_or("", |e| e.as_str())
                                    )
                                },
                                "write one `{{#head}} ... {{/head}}` at the top level of the template, outside `{{#if}}` and `{{#each}}`: in the layout, directly inside `<head>`, with the default `<title>`; in a page template, outside any element, with the `<title>` and `<meta name=\"description\">` of that page",
                            );
                        }
                        if self.open_elems.is_empty() {
                            self.head_outside = Some(span);
                        }
                        self.head_block_seen = true;
                        let outer = std::mem::replace(&mut self.in_head, true);
                        self.in_head_block = true;
                        let body = self.nodes();
                        self.in_head_block = false;
                        self.in_head = outer;
                        let (body, stop) = body?;
                        self.expect_close(stop, "head", span)?;
                        out.push(TNode::Head { body, span });
                    }
                    Tag::Code(html) => {
                        flush!();
                        // Un `<pre>` : là où un bloc peut aller, hors de la
                        // tête, d'un champ et d'un élément de texte.
                        let inside = if self.in_head || self.in_head_block {
                            Some("`<head>`")
                        } else if self.field.is_some() {
                            Some("`<title>`, `<textarea>` or `<option>`")
                        } else if self.inline_open > 0 {
                            Some(
                                "an element that holds only text (`<p>`, `<a>`, `<code>`, `<span>`, `<button>`, a heading...)",
                            )
                        } else {
                            None
                        };
                        if let Some(what) = inside {
                            return self.fail(
                                "E0120",
                                span,
                                format!("`{{{{#code}}}}` inside {what}"),
                                "a code block is a `<pre>`: close the element first, `<p>Run:</p>{{#code sh}}lingot check app{{/code}}`; for a word of code in a sentence, write `<code>lingot check</code>`",
                            );
                        }
                        self.loose_in_tabs(span)?;
                        self.in_skeleton(span)?;
                        self.mark_text();
                        self.code.push(span);
                        out.push(TNode::Text(html));
                    }
                    Tag::JsonLd(nodes) => {
                        flush!();
                        // Un `<script>` de données : dans `<head>`, un
                        // `{{#head}}` ou le corps, jamais dans un champ.
                        if self.field.is_some() {
                            return self.fail(
                                "E0120",
                                span,
                                "`{{#jsonld}}` inside `<title>`, `<textarea>` or `<option>`",
                                "write the block in `<head>`, in the `{{#head}}` of a page, or in the body: `{{#head}}<title>...</title>{{#jsonld}}{\"@context\": \"https://schema.org\", ...}{{/jsonld}}{{/head}}`",
                            );
                        }
                        self.jsonld.push(span);
                        out.extend(nodes);
                    }
                    Tag::Markdown(path, editorial) => {
                        flush!();
                        // Des blocs (`<p>`, `<ul>`, `<h2>`...) : là où un
                        // `<div>` peut aller, comme un bloc de code.
                        if let Some(what) = self.no_block_here() {
                            return self.fail(
                                "E0120",
                                span,
                                format!("`{{{{markdown}}}}` inside {what}"),
                                "the Markdown renders paragraphs, lists and headings inside a `<div>`: write it where a `<div>` goes, `<article>{{markdown note.body}}</article>`; to show the text in a field, write `{{note.body}}`",
                            );
                        }
                        self.loose_in_tabs(span)?;
                        self.in_skeleton(span)?;
                        self.mark_text();
                        self.markdown.push(span);
                        out.push(TNode::Text("<div class=\"markdown\">".into()));
                        out.push(TNode::Out {
                            path,
                            ctx: if editorial {
                                EscCtx::MarkdownEditorial
                            } else {
                                EscCtx::Markdown
                            },
                            span,
                        });
                        out.push(TNode::Text("</div>".into()));
                    }
                    Tag::Else => {
                        flush!();
                        self.zone_closed_here()?;
                        return Ok((out, Stop::Else));
                    }
                    Tag::Close(name) => {
                        flush!();
                        self.zone_closed_here()?;
                        return Ok((out, Stop::Close(name)));
                    }
                }
            } else if self.at("<!--") {
                let span = self.span();
                let Some(end) = self.src[self.i..].find("-->") else {
                    return self.fail(
                        "E0120",
                        span,
                        "unterminated HTML comment",
                        "close the comment with `-->`",
                    );
                };
                let body = &self.src[self.i..self.i + end + 3];
                if body.contains("{{") {
                    return self.fail(
                        "E0501",
                        span,
                        "interpolation inside an HTML comment",
                        "remove the `{{...}}` from the comment, or remove the comment",
                    );
                }
                text.push_str(body);
                self.skip(end + 3);
            } else if self.b[self.i] == b'<'
                && self
                    .b
                    .get(self.i + 1)
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'/' || *c == b'!')
            {
                flush!();
                self.tag(&mut out)?;
                if let Some(z) = self.error_done.take() {
                    // Le message d'erreur d'un champ n'existe que si l'envoi
                    // a échoué sur ce champ.
                    let then = out.split_off(z.start.min(out.len()));
                    if !has_content(&then) {
                        return self.fail(
                            "E0518",
                            z.span,
                            "an empty `ui=\"error\"` element",
                            "write the message inside the element, as text or `{{t '...'}}`: `<small ui=\"error\">...</small>`",
                        );
                    }
                    // Dans un `ui="form"`, le message reste dans la page,
                    // caché et sans `id`, quand l'envoi n'a pas échoué sur
                    // son champ : le module le montre à la sortie du champ.
                    let els = match &z.hidden {
                        Some(id) => hidden_copy(&then, id),
                        None => Vec::new(),
                    };
                    out.push(TNode::If {
                        cond: z.cond,
                        then,
                        els,
                        span: z.span,
                        failed_form: true,
                    });
                }
            } else {
                // Rapport n° 52, m1 : dans `{{#head}}`, hors du texte d'un
                // `<title>`, seuls des blancs. Un texte ferme `<head>` pour
                // le navigateur : la suite (description, `canonical`)
                // tomberait dans le corps.
                if self.in_head_block && self.field.is_none() && !self.b[self.i].is_ascii_whitespace() {
                    let at = self.span();
                    return self.fail(
                        "E0506",
                        at,
                        "text in `{{#head}}`",
                        "a `{{#head}}` block holds only `<title>`, `<meta>` and `<link>`, with blanks between them: the browser ends `<head>` at the first text and moves the rest into the body; put the text inside `<title>`, or after the block",
                    );
                }
                if human_at.is_none() {
                    human_at = Some(self.span());
                }
                let at = self.span();
                // Rapport n° 49, B1 : une référence d'un caractère invisible
                // (`&nbsp;`, `&#x200B;`) n'est pas un texte.
                if let Some(n) = invisible_ref(&self.src[self.i..]) {
                    let r = &self.src[self.i..self.i + n];
                    human.push_str(r);
                    text.push_str(r);
                    self.skip(n);
                    continue;
                }
                let c = self.next();
                if !invisible(c) {
                    self.loose_in_tabs(at)?;
                    self.in_skeleton(at)?;
                    self.mark_text();
                }
                human.push(c);
                text.push(c);
            }
        }
    }

    /// `{{#if c}}attr{{/if}}` dans une balise (11 décembre 2026) : la
    /// condition et l'attribut, un booléen de [`BOOL_ATTRS`] admis sur
    /// l'élément `el`, écrit seul et sans valeur. La balise rendue porte
    /// l'attribut quand la condition est vraie ; aucune donnée n'y entre.
    fn bool_attr(&mut self, el: &str, at: Span) -> TResult<(TExpr, String)> {
        let Tag::If(cond) = self.mustache()? else {
            return self.fail(
                "E0501",
                at,
                "interpolation inside a tag, outside a quoted attribute value",
                BOOL_ATTR_FIX,
            );
        };
        self.skip_ws();
        let start = self.i;
        while !self.eof() && (self.b[self.i].is_ascii_alphanumeric() || self.b[self.i] == b'-') {
            self.next();
        }
        let attr = self.src[start..self.i].to_ascii_lowercase();
        self.skip_ws();
        let closed = self.at("{{") && !self.at("{{{") && matches!(self.mustache(), Ok(Tag::Close(n)) if n == "if");
        let on = BOOL_ATTRS.iter().find(|b| b.0 == attr).map(|b| b.1);
        if !closed || on.is_none() {
            return self.fail(
                "E0501",
                at,
                if attr.is_empty() || on.is_some() {
                    "`{{#if}}` inside a tag does not hold one boolean attribute alone".to_string()
                } else {
                    format!("`{{{{#if}}}}` inside a tag around `{attr}`, which is not a boolean attribute it can set")
                },
                BOOL_ATTR_FIX,
            );
        }
        if on.is_some_and(|els| !els.contains(&el)) {
            return self.fail(
                "E0501",
                at,
                format!("`{attr}` on `<{el}>`"),
                format!(
                    "`{attr}` belongs on {}: move the `{{{{#if}}}}` there, or wrap the whole `<{el}>` in `{{{{#if}}}}`",
                    on.unwrap_or_default()
                        .iter()
                        .map(|e| format!("`<{e}>`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        Ok((cond, attr))
    }

    fn expect_close(&mut self, stop: Stop, block: &str, open: Span) -> TResult<()> {
        match stop {
            Stop::Close(n) if n == block => Ok(()),
            Stop::Close(n) => {
                let sp = self.span();
                self.fail(
                    "E0120",
                    sp,
                    format!("`{{{{/{n}}}}}` closes a `{{{{#{block}}}}}` block"),
                    format!("write `{{{{/{block}}}}}`"),
                )
            }
            _ => self.fail(
                "E0120",
                open,
                format!("`{{{{#{block}}}}}` is never closed"),
                format!("add `{{{{/{block}}}}}` after the block"),
            ),
        }
    }

    /// Lit une balise HTML entière (ouvrante, fermante ou déclaration).
    fn tag(&mut self, out: &mut Vec<TNode>) -> TResult<()> {
        let tag_span = self.span();
        let entry_len = out.len();
        let mut text = String::new();
        text.push(self.next()); // '<'
        if self.b[self.i] == b'!' {
            // <!doctype ...>
            while !self.eof() && self.b[self.i] != b'>' {
                if self.at("{{") {
                    return self.fail(
                        "E0501",
                        tag_span,
                        "interpolation inside a declaration",
                        "remove the `{{...}}`",
                    );
                }
                text.push(self.next());
            }
            if !self.eof() {
                text.push(self.next());
            }
            out.push(TNode::Text(text));
            return Ok(());
        }
        let closing = self.b[self.i] == b'/';
        if closing {
            text.push(self.next());
        }
        let name_start = self.i;
        while !self.eof() && (self.b[self.i].is_ascii_alphanumeric() || self.b[self.i] == b'-') {
            self.next();
        }
        let name = self.src[name_start..self.i].to_ascii_lowercase();
        text.push_str(&self.src[name_start..self.i]);
        if closing {
            while !self.eof() && self.b[self.i] != b'>' {
                if self.at("{{") {
                    return self.fail(
                        "E0501",
                        tag_span,
                        "interpolation inside a closing tag",
                        "remove the `{{...}}`",
                    );
                }
                text.push(self.next());
            }
            if self.eof() {
                // Rapport n° 47, B8 : `</svg` en fin de fichier.
                return self.fail(
                    "E0120",
                    tag_span,
                    format!("tag `</{name}` is never closed"),
                    "close the tag with `>`",
                );
            }
            text.push(self.next());
            if let Some(k) = self.open_elems.iter().rposition(|e| *e == name) {
                self.open_elems.truncate(k);
            }
            while self.boxes.last().is_some_and(|b| b.level > self.open_elems.len()) {
                if let Some(b) = self.boxes.pop() {
                    self.box_closed(b)?;
                }
            }
            if let Some(e) = self.id_open.last_mut()
                && e.1 == name
            {
                if e.2 > 0 {
                    e.2 -= 1;
                } else if let Some((id, _, _, content)) = self.id_open.pop()
                    && !content
                {
                    self.empty_ids.push(id);
                }
            }
            if name == "form" {
                // 11 décembre 2026 : un `ui="form"` qui a un champ à remplir
                // vit hors d'une zone `lingot-live` et porte ses textes ; un
                // bouton d'action (champs cachés et boutons) est admis dans
                // une zone, sans texte.
                let due = self.form_due.take();
                if let Some(fi) = self.open_form {
                    self.forms[fi].live = self.live.is_some();
                    self.forms[fi].texts_due = due.as_ref().and_then(|d| d.1.clone());
                }
                if let (Some(fi), Some((sp, missing))) = (self.open_form, due)
                    && self.forms[fi].typed
                {
                    if self.live.is_some() {
                        return self.fail("E0517", sp, LIVE_FORM_MSG, LIVE_FORM_FIX);
                    }
                    if let Some((msg, fix)) = missing {
                        return self.fail("E0518", sp, msg, fix);
                    }
                }
                self.open_form = None;
                self.last_control = None;
                // Interface riche, tranche 2 : la cellule éditable modifie
                // une colonne, et s'envoie sans script par son bouton.
                if let Some((names, button, sp)) = self.cell_form.take() {
                    if names.len() != 1 || names[0].is_empty() {
                        return self.fail(
                            "E0517",
                            sp,
                            if names.is_empty() {
                                "the form of an editable cell has no visible field".to_string()
                            } else {
                                format!("the form of an editable cell edits {} columns", names.len())
                            },
                            "an editable cell edits one column: keep one visible field with `ui` (`input`, `select`, `checkbox`, `switch`, `textarea`) and hidden fields for the key of the row (`id`, `version`); another column has its own cell and form",
                        );
                    }
                    if !button {
                        return self.fail(
                            "E0517",
                            sp,
                            "the form of an editable cell has no button",
                            "write its button, `<button ui=\"button small\">Save</button>`: without JavaScript the cell is an ordinary form, sent by it; the table hides it when it edits like a spreadsheet",
                        );
                    }
                    if let Some(t) = &mut self.edit_table {
                        t.1 += 1;
                    }
                }
            }
            if INLINE_HOSTS.contains(&name.as_str()) {
                self.inline_open = self.inline_open.saturating_sub(1);
            }
            // Tranche 3 : fins d'un en-tête triable, d'un tableau, d'une
            // pagination, d'un fil d'Ariane ou d'étapes.
            if let Some(extra) = self.list_close(&name, tag_span, out)? {
                out.push(TNode::Text(text));
                out.push(TNode::Text(extra));
                return Ok(());
            }
            if self.summary_due.is_some() && name == "details" {
                let sp = self.summary_due.take().unwrap_or(tag_span);
                return self.fail(
                    "E0517",
                    sp,
                    "a `<details>` without `<summary>`",
                    "write its title first, `<details><summary>Shipping</summary>...</details>`: without it the browser shows \"Details\", in English, whatever the language of the page",
                );
            }
            if let Some(t) = self.tabs.last_mut() {
                if t.open > 0 {
                    t.open -= 1;
                } else if name == if t.nav { "nav" } else { "div" } {
                    let t = self.tabs.pop().unwrap_or_else(|| unreachable!());
                    self.tabs_done(&t)?;
                }
            }
            if name == "span"
                && let Some(i) = self.interactive.last_mut()
                && i.quiet > 0
            {
                i.quiet -= 1;
            }
            if let Some(i) = self.interactive.last_mut()
                && i.name != name
                && i.inner > 0
            {
                i.inner -= 1;
                if i.mute == Some(i.inner) {
                    i.mute = None;
                }
            }
            if self.interactive.last().is_some_and(|i| {
                i.name == name && (i.need.is_some() || matches!(name.as_str(), "button" | "a" | "summary"))
            }) && let Some(i) = self.interactive.pop()
            {
                // Rapport n° 60, M8 : un nom, pas seulement une icône.
                // (Le lien `scrolltop` à icône seule garde le message des
                // boutons à icône, tenu par un essai de la tranche 5.)
                let own = i.need.is_some_and(|n| n.0 != "scrolltop" || !i.icon) || name == "summary" && !i.icon;
                if !i.text && !i.labelled && own {
                    return self.unnamed(i.need, &name, i.icon, i.span);
                }
                // Un bouton qui ne montre qu'une icône est carré.
                if i.icon
                    && i.icons == 1
                    && !i.extra
                    && !i.shown
                    && let Some((at, depth, k)) = i.button
                    && depth == self.depth
                    && let Some(TNode::Text(t)) = out.get_mut(at)
                    && let Some(c) = t.find("class=\"ui-button")
                {
                    t.insert_str(c + "class=\"ui-button".len(), " ui-button-icon-only");
                    if let Some(u) = self.ui.get_mut(k) {
                        u.classes.push("ui-button-icon-only");
                    }
                }
                if i.icon && !i.text && !i.labelled {
                    return self.fail(
                        "E0518",
                        i.span,
                        format!("a `<{name}>` that holds only an icon has no name"),
                        format!(
                            "name it for people who do not see the icon: a tooltip inside it (`<span ui=\"tooltip\">Delete</span>`), hidden text (`<span class=\"sr-only\">Delete</span>`), or `aria-label=\"Delete\"` on the `<{name}>`"
                        ),
                    );
                }
                if i.page_link && !i.text && !i.labelled {
                    return self.fail(
                        "E0518",
                        i.span,
                        "a link of a paginator has no text",
                        "write its text inside, in the language of the page: `<a rel=\"next\">Next</a>` (or hidden text, `<span class=\"sr-only\">Next page</span>`, beside an icon)",
                    );
                }
                if (i.text || i.labelled)
                    && let Some(parent) = self.interactive.last_mut()
                {
                    parent.text = true;
                }
            }
            if name == "label"
                && let Some((k, start, depth)) = self.label_stack.pop()
            {
                // Un libellé vide ne nomme pas son champ (rapport n° 46, M2).
                self.labels[k] = depth != self.depth || out.get(start..).is_none_or(has_content);
            }
            // Le vrai `</head>` : pas celui qu'on lit dans le texte d'un
            // `<title>` ou d'un `<textarea>` (rapport n° 46, B3).
            if name == "head" && self.field.is_none() {
                self.seo.head_end = true;
                self.in_head = false;
            }
            if name == "template" {
                self.template_depth = self.template_depth.saturating_sub(1);
            }
            if let Some(z) = &mut self.error_zone
                && z.element == name
            {
                z.open -= 1;
                if z.open == 0 {
                    let z = self.error_zone.take();
                    if let Some(z) = &z
                        && z.depth != self.depth
                    {
                        return self.fail(
                            "E0518",
                            tag_span,
                            format!("`</{name}>` closes a `ui=\"error\"` element in another block"),
                            "open and close the `ui=\"error\"` element in the same block, outside `{{#if}}` and `{{#each}}`: Lingot shows it only when the form failed on its field",
                        );
                    }
                    self.error_done = z;
                }
            }
            // `</option>` est facultatif : `</select>`, `</datalist>` ou
            // `</optgroup>` ferment aussi l'option ouverte.
            if matches!(
                name.as_str(),
                "textarea" | "option" | "title" | "select" | "datalist" | "optgroup"
            ) {
                self.field = None;
            }
            if let Some((zone, open)) = &mut self.live
                && *zone == name
            {
                *open -= 1;
                if *open == 0 {
                    self.live = None;
                }
            }
            if self.sched.as_ref().is_some_and(|s| self.open_elems.len() < s.level)
                && let Some(s) = self.sched.take()
            {
                self.sched_close(s, out)?;
            }
            if self.chart.as_ref().is_some_and(|s| self.open_elems.len() < s.level)
                && let Some(s) = self.chart.take()
            {
                self.chart_close(s, out)?;
            }
            if name == "div"
                && let Some((sp, open, places)) = &mut self.map
            {
                *open -= 1;
                if *open == 0 {
                    let (sp, places) = (*sp, *places);
                    self.map = None;
                    if places == 0 {
                        return self.fail("E0546", sp, "a `ui=\"map\"` holds no place", MAP_PLACES_FIX);
                    }
                }
            }
            out.push(TNode::Text(text));
            return Ok(());
        }
        if let Some((zone, open)) = &mut self.live
            && *zone == name
        {
            *open += 1;
        }
        if let Some(z) = &mut self.error_zone
            && z.element == name
        {
            z.open += 1;
        }
        if self.in_head_block && !matches!(name.as_str(), "title" | "meta" | "link") {
            return self.fail(
                "E0506",
                tag_span,
                format!("`<{name}>` in `{{{{#head}}}}`"),
                "a `{{#head}}` block holds `<title>`, `<meta>` and `<link>` only: `{{#head}}<title>{{t 'docs.title'}}</title><meta name=\"description\" content=\"{{t 'docs.summary'}}\">{{/head}}`",
            );
        }
        if name == "script" {
            return self.fail(
                "E0501",
                tag_span,
                "`<script>` is not allowed in a template: inline script is refused",
                "remove the `<script>` element; use forms with `lingot-action`, links, and `lingot-live` on an element to keep it up to date; for behavior of your own, write a client module: the file `client/chart.js` and a host `<div lingot-module=\"chart\">`, served by Lingot",
            );
        }
        // Attributs. `parts` reçoit le texte de la balise et ses sorties.
        let mut parts: Vec<TNode> = Vec::new();
        // Valeur du `href` d'un `<a>` : pour l'onglet courant (banc n° 1).
        let mut tab_href: Option<Vec<TNode>> = None;
        let mut lingot_action: Option<(String, Span)> = None;
        let mut lingot_then: Option<Vec<TNode>> = None;
        let mut field_name: Option<(String, Span)> = None;
        let mut form_attr: Option<(String, Span)> = None;
        let mut is_checkbox = false;
        let mut is_file = false;
        // `type="password"`, ou un `type` qui n'est pas littéral : peut-être
        // un mot de passe, jamais réécrit.
        let mut is_password = false;
        let mut has_multiple: Option<Span> = None;
        // Attribut que Lingot fixe lui-même dans un formulaire d'action.
        let mut fixed_by_lingot: Option<(String, Span)> = None;
        let mut has_method_or_action: Option<Span> = None;
        // Rang dans `parts` du préfixe de langue posé sur le `href` d'un
        // `<link>` (rapport n° 51, m3) : gardé pour `rel` `prev`, `next` et
        // `alternate` seulement, jugé à la fin de la balise (`rel` peut
        // suivre `href`).
        let mut link_prefix_at: Option<usize> = None;
        // Premier attribut `type` d'un `<input>` : un second est refusé.
        let mut type_seen = false;
        // `<html lang="...">` : la valeur est-elle `{{request.lang}}` ?
        let mut html_lang: Option<bool> = None;
        // `<input value="...">` littéral qui porte des mots, et le type du
        // champ (décodé, en minuscules) : texte en dur si c'est un bouton.
        let mut input_value: Option<(String, Span)> = None;
        let mut input_type: Option<String> = None;
        let mut value_at: Option<usize> = None;
        // `ui="..."` : (valeur littérale, position).
        let mut ui_attr: Option<(String, Span)> = None;
        // Rang, dans `parts`, du début de l'attribut `class`.
        let mut class_at: Option<usize> = None;
        // Attributs présents, en minuscules, et `id` littéral.
        let mut seen_attrs: Vec<String> = Vec::new();
        let mut id_value: Option<String> = None;
        // `aria-label` non vide, `aria-labelledby` littéral (rapport n° 46, M2).
        let mut aria_label = false;
        let mut labelledby: Option<Option<String>> = None;
        // `aria-current` et sa valeur littérale (rapport n° 48, M5).
        let mut aria_current: Option<Option<String>> = None;
        // `min` et `max` (valeur littérale, `Some(None)` si interpolée) : les
        // bornes d'un calendrier (rapport n° 48, B3).
        let mut bounds: (Option<Option<String>>, Option<Option<String>>) = (None, None);
        // `value`, de même : la date d'un calendrier (rapport n° 49, B4).
        let mut date_value: Option<Option<String>> = None;
        // `data-calendar-label` (tranche 4) : présent, et son texte non vide.
        let mut calendar_label: Option<bool> = None;
        // Tranche 5 : chaque attribut, sa valeur littérale et s'il est rempli.
        let mut attr_vals: Vec<(String, Option<String>, bool)> = Vec::new();
        // `data-markdown-labels` (interface riche, tranche 2) : (non vide,
        // valeur littérale décodée).
        let mut markdown_labels: Option<(bool, Option<String>)> = None;
        // Interface riche, tranche 3 : les textes d'un sélecteur
        // (`data-multiselect-labels`, `data-reference-labels`), de même.
        let mut picker_labels: Option<(&'static str, bool, Option<String>)> = None;
        // Carte (10 décembre 2026) : `data-map-labels` (non vide, valeur
        // littérale), `data-map-view` (valeur littérale), `data-lat` et
        // `data-lon` d'un lieu.
        let mut map_labels: Option<(bool, Option<String>)> = None;
        // Tranche 6 : `data-scheduler-*`, `data-start`, `data-end`,
        // `data-category`, `data-rating` (nom, valeur, position).
        let mut t6: Vec<(&'static str, Vec<TNode>, Span)> = Vec::new();
        // `data-password-labels` fait d'un seul message `{{t}}`.
        let mut password_msg = false;
        let mut map_view: Option<(Option<String>, Span)> = None;
        let mut place: (Option<Span>, Option<Span>) = (None, None);
        // Rapport n° 60, m4 : une coordonnée fautive (attribut, pourquoi).
        let mut bad_coord: Option<(Span, String)> = None;
        // Module client (10 décembre 2026) : `lingot-module`, `lingot-data`
        // et `lingot-actions`, littéraux.
        let mut module_attrs: [Option<(String, Span)>; 3] = [None, None, None];
        // Textes d'un `ui="form"` (interface riche) : (attribut, non vide).
        let mut form_texts: Vec<(String, bool)> = Vec::new();
        // `class` écrits sur la balise, et `class` sans valeur (B2).
        let mut class_count = 0usize;
        // Classes de cette balise : à partir de ce rang dans `self.classes`.
        let classes_from = self.classes.len();
        let mut class_bare = false;
        // `<html lang>` non vide ; `width` et `height` d'une image valides (M4).
        let mut lang_filled = false;
        let mut bad_dims: Vec<&'static str> = Vec::new();
        // Commandes d'invocation d'un bouton (tranche 2) : `command`
        // (valeur décodée, position), `commandfor` (sa valeur).
        let mut command: Option<(Option<String>, Span)> = None;
        let mut commandfor: Option<(Vec<TNode>, Span)> = None;
        let mut alt_filled = false;
        // Rapport n° 47 : `popovertarget` littéral, `aria-label` fait d'une
        // seule sortie (une icône nommée par une donnée vide redevient
        // décorative).
        let mut popovertarget: Option<(String, Span)> = None;
        let mut aria_label_path: Option<Vec<String>> = None;
        // Tranche 3 : `rel` littéral d'un lien de pagination.
        let mut rel_value: Option<String> = None;
        let mut self_closed = false;
        // Attributs booléens posés par `{{#if c}}attr{{/if}}` : comptés à
        // part, la balise est jugée sans eux.
        let mut cond_attrs: Vec<String> = Vec::new();
        // Rapport n° 52, B5 : `<meta property>` littéral, et le texte
        // littéral d'un `content` (montré par un réseau ou un moteur).
        let mut meta_property: Option<String> = None;
        let mut meta_text: Option<(String, Span)> = None;
        // Rapport n° 53, m6 : la valeur du `content`, jugée pour une meta
        // d'adresse (`og:url`, `og:image`...).
        let mut meta_value: Option<Vec<TNode>> = None;
        // Rang du `content` d'une `<meta>` dans `parts` (30 décembre 2026).
        let mut content_at: Option<usize> = None;
        loop {
            let ws_start = self.i;
            self.skip_ws();
            let ws = &self.src[ws_start..self.i];
            if self.eof() {
                return self.fail(
                    "E0120",
                    tag_span,
                    format!("tag `<{name}` is never closed"),
                    "close the tag with `>`",
                );
            }
            if self.b[self.i] == b'>' {
                self.next();
                break;
            }
            if self.at("/>") {
                self.skip(2);
                parts.push(TNode::Text(" /".into()));
                self_closed = true;
                break;
            }
            if self.at("{{") {
                let sp = self.span();
                // 11 décembre 2026 : `{{#if c}}checked{{/if}}`, un attribut
                // booléen littéral posé selon une condition. Rien d'autre
                // n'entre dans une balise : ni valeur, ni nom calculé.
                let rest = self.src[self.i + 2..].trim_start();
                if rest.starts_with("#if") {
                    let attr = self.bool_attr(&name, sp)?;
                    if seen_attrs.iter().chain(&cond_attrs).any(|a| *a == attr.1) {
                        return self.fail(
                            "E0501",
                            sp,
                            format!("attribute `{}` is written twice", attr.1),
                            format!("keep the conditional one alone: `{{{{#if ...}}}}{}{{{{/if}}}}`", attr.1),
                        );
                    }
                    cond_attrs.push(attr.1.clone());
                    parts.push(TNode::If {
                        cond: attr.0,
                        then: vec![TNode::Text(format!(" {}", attr.1))],
                        els: Vec::new(),
                        span: sp,
                        failed_form: false,
                    });
                    continue;
                }
                return self.fail(
                    "E0501",
                    sp,
                    "interpolation inside a tag, outside a quoted attribute value",
                    format!("interpolate only in element content or inside a quoted attribute value: `attr=\"{{{{value}}}}\"`; {BOOL_ATTR_FIX}"),
                );
            }
            let attr_span = self.span();
            let a_start = self.i;
            while !self.eof() && !self.b[self.i].is_ascii_whitespace() && !matches!(self.b[self.i], b'=' | b'>' | b'/')
            {
                if self.at("{{") {
                    return self.fail(
                        "E0501",
                        attr_span,
                        "interpolation in an attribute name",
                        "attribute names are literal; interpolate inside the quoted value",
                    );
                }
                self.next();
            }
            if self.i == a_start {
                // Rapport n° 53, m1 : `href = "/x"` ; le navigateur lit
                // `href="/x"`, Lingot lirait un attribut sans valeur.
                if self.b[self.i] == b'=' {
                    return self.fail(
                        "E0501",
                        attr_span,
                        "space before `=` in an attribute",
                        "write the attribute without spaces around `=`: `href=\"/docs\"`",
                    );
                }
                // `/` isolé
                self.next();
                continue;
            }
            let attr_raw = &self.src[a_start..self.i];
            let attr = attr_raw.to_ascii_lowercase();
            let mut value: Vec<TNode> = Vec::new();
            let mut has_value = false;
            let mut quote = '"';
            if !self.eof() && self.b[self.i] == b'=' {
                self.next();
                has_value = true;
                if self.eof() {
                    return self.fail(
                        "E0120",
                        attr_span,
                        "attribute value is missing",
                        "write `attr=\"value\"`",
                    );
                }
                if self.b[self.i].is_ascii_whitespace() {
                    return self.fail(
                        "E0501",
                        attr_span,
                        format!("space after `=` in attribute `{attr}`"),
                        format!("write the attribute without spaces around `=`: `{attr}=\"value\"`"),
                    );
                }
                let q = self.b[self.i];
                if q == b'"' || q == b'\'' {
                    quote = q as char;
                    self.next();
                    let ctx = if URL_ATTRS.contains(&attr.as_str()) {
                        EscCtx::Url
                    } else {
                        EscCtx::Attr
                    };
                    let mut lit = String::new();
                    loop {
                        if self.eof() {
                            return self.fail(
                                "E0120",
                                attr_span,
                                format!("value of attribute `{attr}` is never closed"),
                                format!("close the value with `{quote}`"),
                            );
                        }
                        if self.b[self.i] == q {
                            self.next();
                            break;
                        }
                        if self.at("{{") {
                            let sp = self.span();
                            if attr.starts_with("on") || attr == "style" || attr == "srcdoc" {
                                return self.fail(
                                    "E0501",
                                    sp,
                                    format!("interpolation in attribute `{attr}`"),
                                    "interpolation is forbidden in `on*`, `style` and `srcdoc` attributes; put the value in a `data-*` attribute or in element content",
                                );
                            }
                            if SVG_URL_ATTRS.contains(&attr.as_str()) {
                                // Rapport n° 44, B7 : `fill="url(...)"` charge
                                // une ressource choisie par la donnée.
                                return self.fail(
                                    "E0501",
                                    sp,
                                    format!("interpolation in the presentation attribute `{attr}`"),
                                    format!("`{attr}` accepts `url(...)`, which loads a resource chosen by the data: keep the value literal (`{attr}=\"#336\"`, `{attr}=\"url(#shade)\"`), or choose between literal values with `{{{{#if}}}}`"),
                                );
                            }
                            // Rapport n° 51 : le `content` d'une description
                            // se traduit ; jugé à la fin de la balise
                            // (`name` peut suivre `content`).
                            if name == "meta" && attr == "content" {
                                self.meta_content.get_or_insert(sp);
                            } else if name == "meta" || name == "base" {
                                return self.fail(
                                    "E0501",
                                    sp,
                                    format!("interpolation in a `<{name}>` tag"),
                                    format!("`<{name}>` can redirect or re-root the page: keep its attributes literal"),
                                );
                            }
                            if SVG_ANIMATIONS.contains(&name.as_str()) {
                                // Après le rapport n° 43 : `<set attributeName="href"
                                // to="...">` change l'adresse d'un lien SVG.
                                return self.fail(
                                    "E0501",
                                    sp,
                                    format!("interpolation in the SVG animation element `<{name}>`"),
                                    "an SVG animation can rewrite any attribute of its parent, links included: keep its attributes literal; to vary a value, write it on the animated element itself (`attr=\"{{value}}\"`), or choose between whole elements with `{{#if}}`",
                                );
                            }
                            match self.mustache()? {
                                Tag::Out(path) => {
                                    if !lit.is_empty() {
                                        value.push(TNode::Text(std::mem::take(&mut lit)));
                                    }
                                    value.push(TNode::Out { path, ctx, span: sp });
                                }
                                Tag::Msg(..) if ctx == EscCtx::Url => {
                                    return self.fail(
                                        "E0227",
                                        sp,
                                        format!("message `{{{{t ...}}}}` in the URL attribute `{attr}`"),
                                        "a message is text for people, not part of an address: keep the URL literal (`/path/{{value}}`) and put the message in the element content or in `title`",
                                    );
                                }
                                Tag::Fmt(path, _) => {
                                    return self.fail(
                                        "E0501",
                                        sp,
                                        format!("`{{{{date}}}}`, `{{{{money}}}}` or `{{{{links}}}}` in the attribute `{attr}`"),
                                        format!("a formatted value is written in the content of an element; in an attribute, write the raw value: `{{{{{}}}}}` (`<time datetime=\"{{{{x}}}}\">{{{{date x}}}}</time>`)", path.join(".")),
                                    );
                                }
                                Tag::Markdown(..) => {
                                    return self.fail(
                                        "E0501",
                                        sp,
                                        format!("`{{{{markdown}}}}` in the attribute `{attr}`"),
                                        "the Markdown renders HTML elements, never an attribute value: write `{{note.body}}` here, or `{{markdown note.body}}` in the content of an element",
                                    );
                                }
                                Tag::Msg(key, args) => {
                                    if !lit.is_empty() {
                                        value.push(TNode::Text(std::mem::take(&mut lit)));
                                    }
                                    self.messages.push((key.clone(), sp));
                                    value.push(TNode::Msg {
                                        key,
                                        args,
                                        ctx,
                                        span: sp,
                                    });
                                }
                                _ => {
                                    return self.fail(
                                        "E0501",
                                        sp,
                                        "block tag inside an attribute value",
                                        "only `{{path}}` is allowed in an attribute value; wrap the whole element in `{{#if}}` or `{{#each}}`",
                                    );
                                }
                            }
                        } else {
                            lit.push(self.next());
                        }
                    }
                    if !lit.is_empty() {
                        value.push(TNode::Text(lit));
                    }
                } else {
                    let v_start = self.i;
                    while !self.eof() && !self.b[self.i].is_ascii_whitespace() && self.b[self.i] != b'>' {
                        if self.at("{{") {
                            let sp = self.span();
                            return self.fail(
                                "E0501",
                                sp,
                                format!("interpolation in the unquoted value of attribute `{attr}`"),
                                format!("quote the value: `{attr}=\"{{{{...}}}}\"`"),
                            );
                        }
                        self.next();
                    }
                    value.push(TNode::Text(self.src[v_start..self.i].to_string()));
                }
            }
            // Rapport n° 44, B9 : ce qu'une feuille de style peut montrer.
            // Une valeur littérale d'attribut `data-*` (lue par
            // `content: attr(data-x)`), une déclaration de `style`.
            if let [TNode::Text(t)] = value.as_slice() {
                if attr.starts_with("data-")
                    && let Some(excerpt) = words(t)
                {
                    self.deferred_texts.push((format!("attr:{attr}"), excerpt, attr_span));
                }
                if attr == "style" {
                    self.css(t, attr_span);
                }
            }
            if TEXT_ATTRS.contains(&attr.as_str()) || (name == "input" && attr == "value") {
                for n in &value {
                    if let TNode::Text(t) = n
                        && let Some(excerpt) = words(t)
                    {
                        if attr == "value" {
                            // Lu par une personne sur un bouton seulement :
                            // jugé à la fin de la balise, quand `type` est connu.
                            input_value = Some((excerpt, attr_span));
                        } else {
                            self.texts.push((excerpt, attr_span));
                        }
                        break;
                    }
                }
            }
            if name == "html" && attr == "lang" {
                html_lang = Some(matches!(
                    value.as_slice(),
                    [TNode::Out { path, .. }] if path.len() == 2 && path[0] == "request" && path[1] == "lang"
                ));
            }
            let literal_value: Option<String> = match value.as_slice() {
                [] => Some(String::new()),
                [TNode::Text(t)] => Some(t.clone()),
                _ => None,
            };
            // Rapport n° 52, Mo1 : tout attribut répété est refusé, sur tout
            // élément. Le navigateur garde le premier et ignore les autres :
            // Lingot jugerait sinon la balise sur un autre attribut que celui
            // que lit le navigateur (`<meta name="referrer" name="description">`).
            // `type` d'un `<input>` et `class` ont leur propre message.
            if (seen_attrs.contains(&attr) || cond_attrs.contains(&attr))
                && !(attr == "class" || attr == "type" && name == "input")
            {
                return self.fail(
                    "E0501",
                    attr_span,
                    format!("attribute `{attr}` is written twice"),
                    format!("keep one `{attr}` on `<{name}>`: the browser reads only the first and ignores the others"),
                );
            }
            seen_attrs.push(attr.clone());
            if let Some(form) = shape_of(&name, &attr, &value) {
                self.shape.push(form);
            }
            if name == "meta" && attr == "content" {
                meta_value = Some(value.clone());
            }
            if attr == "style" {
                self.styles.push(attr_span);
            }
            if attr == "command" {
                command = Some((
                    literal_value
                        .as_deref()
                        .and_then(decode_attr)
                        .map(|v| v.trim().to_ascii_lowercase()),
                    attr_span,
                ));
            }
            if attr == "commandfor" {
                commandfor = Some((value.clone(), attr_span));
            }
            if name == "meta" && attr == "property" {
                meta_property = literal_value
                    .as_deref()
                    .and_then(decode_attr)
                    .map(|v| v.trim().to_ascii_lowercase());
            }
            if name == "meta"
                && attr == "content"
                && let Some(excerpt) = literal_value.as_deref().and_then(words)
            {
                meta_text = Some((excerpt, attr_span));
            }
            if attr == "rel" {
                rel_value = literal_value
                    .as_deref()
                    .and_then(decode_attr)
                    .map(|v| v.trim().to_ascii_lowercase());
            }
            if attr == "popovertarget" {
                let Some(v) = literal_value.as_deref().and_then(decode_attr) else {
                    return self.fail(
                        "E0501",
                        attr_span,
                        "`popovertarget` holds an interpolation",
                        "name the `id` of the menu or popover literally, `popovertarget=\"account\"`: Lingot checks that the page has it",
                    );
                };
                popovertarget = Some((v.trim().to_string(), attr_span));
            }
            if attr == "aria-label"
                && let [TNode::Out { path, .. }] = value.as_slice()
            {
                aria_label_path = Some(path.clone());
            }
            if attr == "alt" && has_value {
                alt_filled = match literal_value.as_deref() {
                    Some(v) => decode_attr(v)
                        .unwrap_or_else(|| v.to_string())
                        .trim()
                        .chars()
                        .next()
                        .is_some(),
                    None => true,
                };
            }
            if attr == "ui" {
                // Composant d'interface : développé à la fin de la balise,
                // jamais réécrit tel quel.
                let decoded = literal_value.as_deref().and_then(decode_attr);
                let Some(v) = decoded else {
                    return self.fail(
                        "E0517",
                        attr_span,
                        "the `ui` attribute must be literal",
                        "write the component and its options literally, `ui=\"button outlined\"`; to choose between two looks, write two elements in `{{#if}}` and `{{else}}`",
                    );
                };
                if ui_attr.is_some() {
                    return self.fail(
                        "E0517",
                        attr_span,
                        "two `ui` attributes on one element",
                        "keep one: `ui=\"<component> <option>...\"`",
                    );
                }
                ui_attr = Some((v, attr_span));
                continue;
            }
            // Tranche 6 : attributs lus par Lingot, jamais réécrits.
            if let Some(k) = T6_ATTRS.iter().position(|a| attr == *a) {
                t6.push((T6_ATTRS[k], value.clone(), attr_span));
                continue;
            }
            // Rapport n° 64, m4 : une faute de frappe n'est pas sans effet.
            if attr.starts_with("data-scheduler") {
                return self.fail(
                    "E0548",
                    attr_span,
                    format!("`{attr}` is not an attribute of an agenda"),
                    "an agenda reads `data-scheduler-date`, `data-scheduler-view` and `data-scheduler-labels`: write one of them, or remove the attribute",
                );
            }
            if attr.starts_with("data-chart") {
                return self.fail(
                    "E0549",
                    attr_span,
                    format!("`{attr}` is not an attribute of a chart"),
                    "a chart reads `data-chart-labels` and `data-chart-max`, and `data-x`, `data-y`, `data-series` on its `<data>`: write one of them, or remove the attribute",
                );
            }
            if attr == "data-password-labels" {
                password_msg = matches!(value.as_slice(), [TNode::Msg { .. }]);
            }
            if attr == "id" {
                id_value = literal_value.as_deref().and_then(decode_attr);
                if let Some(id) = &id_value {
                    self.ids.push(id.trim().to_string());
                }
            }
            if attr == "for"
                && name == "label"
                && let Some(v) = literal_value.as_deref().and_then(decode_attr)
            {
                self.label_fors.push((v.trim().to_string(), self.labels.len()));
            }
            // Un texte : littéral non blanc, ou interpolé.
            // Rapport n° 49, B1 : `&nbsp;` et l'espace sans largeur ne
            // nomment rien.
            let filled = || match literal_value.as_deref() {
                Some(v) => !blank_text(v),
                None => true,
            };
            // Tranche 5 : (nom, valeur littérale décodée, texte non vide).
            attr_vals.push((
                attr.clone(),
                literal_value.as_deref().and_then(decode_attr),
                has_value && filled(),
            ));
            if attr == "aria-label" {
                aria_label = has_value && filled();
            }
            if attr == "aria-labelledby" {
                labelledby = Some(literal_value.as_deref().and_then(decode_attr));
            }
            if attr == "data-calendar-label" {
                calendar_label = Some(has_value && filled());
            }
            if attr == "data-markdown-labels" {
                // Rapport n° 57 : les parties se comptent sur le texte écrit
                // (une référence `&nbsp;` ne le rend plus illisible, m3) ;
                // une valeur non littérale n'est admise que si c'est un
                // message, `{{t '...'}}`, compté au rendu (m4).
                let raw = match value.as_slice() {
                    [] => Some(String::new()),
                    [TNode::Text(t)] => Some(t.clone()),
                    [TNode::Msg { .. }] => None,
                    _ => Some(String::from("\u{0}")),
                };
                markdown_labels = Some((has_value && filled(), raw));
            }
            if attr == "data-map-labels" {
                let raw = match value.as_slice() {
                    [] => Some(String::new()),
                    [TNode::Text(t)] => Some(decode_attr(t).unwrap_or_else(|| t.clone())),
                    [TNode::Msg { .. }] => None,
                    _ => Some(String::from("\u{0}")),
                };
                map_labels = Some((has_value && filled(), raw));
            }
            if attr == "data-map-view" {
                map_view = Some((literal_value.as_deref().and_then(decode_attr), attr_span));
            }
            if attr == "data-lat" {
                place.0 = Some(attr_span);
            }
            if attr == "data-lon" {
                place.1 = Some(attr_span);
            }
            if let Some((which, max)) = [("data-lat", 90.0), ("data-lon", 180.0)]
                .into_iter()
                .find(|(a, _)| attr == *a)
            {
                match value.as_slice() {
                    [TNode::Out { span, .. }] => self.coords.push((*span, which)),
                    [] | [TNode::Text(_)] => {
                        let text = literal_value.as_deref().and_then(decode_attr).unwrap_or_default();
                        let ok = coord_text(text.trim()).is_some_and(|n| n.abs() <= max);
                        if !ok && bad_coord.is_none() {
                            bad_coord = Some((
                                attr_span,
                                format!("`{which}=\"{text}\"` is not a number between -{max} and {max}"),
                            ));
                        }
                    }
                    _ => {
                        bad_coord.get_or_insert((attr_span, format!("`{which}` mixes text and values")));
                    }
                }
            }
            if matches!(
                attr.as_str(),
                "data-lingot-json"
                    | "data-lingot-csrf"
                    | "data-lingot-module"
                    | "data-map-tiles"
                    | "data-map-attribution"
            ) {
                return self.fail(
                    "E0544",
                    attr_span,
                    format!("`{attr}` is written by Lingot"),
                    format!("remove `{attr}`: Lingot sets it on the host of a module (`lingot-module`, `lingot-data`, `lingot-actions`) and on the script of a map (`[map]` of `lingot.toml`)"),
                );
            }
            for (i, which) in ["lingot-module", "lingot-data", "lingot-actions"]
                .into_iter()
                .enumerate()
            {
                if attr == which {
                    let Some(v) = literal_value.as_deref().and_then(decode_attr) else {
                        return self.fail(
                            "E0544",
                            attr_span,
                            format!("`{which}` must be literal"),
                            MODULE_FORM_FIX,
                        );
                    };
                    module_attrs[i] = Some((v.trim().to_string(), attr_span));
                }
            }
            for which in ["data-multiselect-labels", "data-reference-labels"] {
                if attr == which {
                    picker_labels = Some((
                        which,
                        has_value && filled(),
                        literal_value.as_deref().and_then(decode_attr),
                    ));
                }
            }
            if FORM_TEXTS.contains(&attr.as_str()) {
                form_texts.push((attr.clone(), has_value && filled()));
            }
            if attr == "aria-current" {
                aria_current = Some(literal_value.as_deref().and_then(decode_attr));
            }
            if matches!(attr.as_str(), "min" | "max" | "value") {
                let v = literal_value.as_deref().and_then(decode_attr);
                match attr.as_str() {
                    "min" => bounds.0 = Some(v),
                    "max" => bounds.1 = Some(v),
                    _ => date_value = Some(v),
                }
            }
            if attr == "class" {
                class_count += 1;
                class_bare |= !has_value;
            }
            if name == "html" && attr == "lang" {
                lang_filled = has_value && filled();
            }
            if name == "img" && (attr == "width" || attr == "height") {
                let ok = match literal_value.as_deref() {
                    _ if !has_value => false,
                    Some(v) => {
                        let v = decode_attr(v).unwrap_or_else(|| v.to_string());
                        let v = v.trim();
                        !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.bytes().any(|b| b != b'0')
                    }
                    None => true,
                };
                if !ok {
                    bad_dims.push(if attr == "width" { "width" } else { "height" });
                }
            }
            if attr == "attributename" && SVG_ANIMATIONS.contains(&name.as_str()) {
                let target = literal_value
                    .as_deref()
                    .and_then(decode_attr)
                    .map(|t| t.trim().to_ascii_lowercase());
                let bad = match target.as_deref() {
                    None => true,
                    Some(t) => {
                        URL_ATTRS.contains(&t)
                            || t.ends_with(":href")
                            || t.starts_with("on")
                            || matches!(t, "style" | "srcdoc" | "target" | "attributename")
                    }
                };
                if bad {
                    return self.fail(
                        "E0501",
                        attr_span,
                        format!("`<{name}>` animates an address, an event or a style attribute"),
                        "an SVG animation must not rewrite `href`, `xlink:href`, `on*`, `style` or `target`: write the link or the value on the element itself",
                    );
                }
            }
            if attr.starts_with("on") && attr.len() > 2 {
                return self.fail(
                    "E0501",
                    attr_span,
                    format!("event attribute `{attr}` is not allowed: inline script is refused"),
                    "remove the attribute; use a form with `lingot-action` or a link; a client module (`client/chart.js`, `<div lingot-module=\"chart\">`) listens to events with `addEventListener`",
                );
            }
            if URL_ATTRS.contains(&attr.as_str()) && has_value && !(name == "form" && attr == "action") {
                self.check_url(&attr, &value, attr_span)?;
                if name == "img"
                    && attr == "src"
                    && let Some(segs) = url_segments(&value)
                {
                    self.images.push((segs, attr_span));
                }
            }
            if attr == "lingot-live" {
                let fault = if has_value {
                    Some((
                        "`lingot-live` takes no value",
                        "write the bare attribute: `<ul lingot-live>`",
                    ))
                } else if self.depth > 1 {
                    Some((
                        "`lingot-live` inside `{{#if}}` or `{{#each}}`",
                        "a page has the same live zones whatever its data: put `lingot-live` on an element outside the block, around it",
                    ))
                } else if self.live.is_some() {
                    Some((
                        "`lingot-live` inside another live zone",
                        "keep the outer zone only: it already refreshes everything it contains",
                    ))
                } else {
                    None
                };
                if let Some((msg, fix)) = fault {
                    return self.fail("E0512", attr_span, msg, fix);
                }
                self.live = Some((name.clone(), 1));
                self.first_live.get_or_insert(attr_span);
            }
            match attr.as_str() {
                "lingot-action" => {
                    let Some(v) = literal_value else {
                        return self.fail(
                            "E0507",
                            attr_span,
                            "`lingot-action` must be a literal action name",
                            "write `lingot-action=\"action_name\"` and pass values with form fields",
                        );
                    };
                    if name != "form" {
                        return self.fail(
                            "E0507",
                            attr_span,
                            format!("`lingot-action` on `<{name}>`"),
                            "put `lingot-action` on a `<form>` element",
                        );
                    }
                    lingot_action = Some((v, attr_span));
                    continue;
                }
                "lingot-then" => {
                    let mut value = value;
                    if self.lang_path && normalize_link(&mut value).is_err() {
                        return self.fail(
                            "E0502",
                            attr_span,
                            "literal URL in attribute `lingot-then` has a `.` or `..` segment after an interpolation",
                            "write the path without `.` or `..` segments: `/p/{{value}}/edit`, not `/p/{{value}}/../edit`",
                        );
                    }
                    if self.lang_path
                        && let Some(segs) = page_link(&value)
                    {
                        value.insert(0, TNode::LangPrefix { segs });
                    }
                    lingot_then = Some(value);
                    continue;
                }
                "method" | "action" if name == "form" => {
                    has_method_or_action = Some(attr_span);
                    if attr == "method" && literal_value.as_deref().is_some_and(|m| !m.eq_ignore_ascii_case("get")) {
                        return self.fail(
                            "E0507",
                            attr_span,
                            "a form that writes must call an action",
                            "replace `method` and `action` with `lingot-action=\"action_name\"`; the compiler adds method, target and CSRF token",
                        );
                    }
                    if attr == "action" {
                        self.check_url(&attr, &value, attr_span)?;
                    }
                }
                "form" if matches!(name.as_str(), "input" | "select" | "textarea" | "button") => {
                    let Some(v) = literal_value.as_deref().and_then(decode_attr) else {
                        return self.fail(
                            "E0507",
                            attr_span,
                            "the `form` attribute of a field must be literal: Lingot must know which form sends it",
                            "write the `id` of the form as a literal, `form=\"new-note\"`, or write the field inside its `<form>`",
                        );
                    };
                    form_attr = Some((v.trim().to_string(), attr_span));
                }
                "name" => {
                    let Some(v) = literal_value.clone() else {
                        return self.fail(
                            "E0503",
                            attr_span,
                            "field `name` must be literal",
                            "write a literal `name` that matches an action parameter; put variable data in `value`",
                        );
                    };
                    field_name = Some((v, attr_span));
                }
                "type" => {
                    // Après le rapport n° 35 : la valeur est lue comme le
                    // navigateur la lit (références HTML décodées, casse
                    // ignorée). Un navigateur garde le premier `type` : un
                    // second est refusé, comme un `type` calculé, pour qu'un
                    // champ masqué ne passe jamais pour un champ ordinaire.
                    if name == "input" {
                        if type_seen {
                            return self.fail(
                                "E0507",
                                attr_span,
                                "`<input>` has two `type` attributes: the browser keeps the first one, Lingot cannot tell which field it is",
                                "keep a single `type` attribute on the `<input>`",
                            );
                        }
                        if literal_value.is_none() {
                            return self.fail(
                                "E0507",
                                attr_span,
                                "the `type` of an `<input>` must be literal: Lingot must know whether the field is a password or a file",
                                "write the type as a literal (`type=\"text\"`, `type=\"password\"`); for two kinds of field, write two `<input>` in `{{#if}}` and `{{else}}`",
                            );
                        }
                        type_seen = true;
                    }
                    let decoded: Option<Option<String>> = literal_value.as_deref().map(decode_attr);
                    let is = |want: &str| {
                        decoded
                            .as_ref()
                            .is_some_and(|t| t.as_deref().is_some_and(|t| t.trim().eq_ignore_ascii_case(want)))
                    };
                    if name == "input" {
                        input_type = decoded.clone().flatten().map(|t| t.trim().to_ascii_lowercase());
                    }
                    is_checkbox = is("checkbox");
                    is_file = name == "input" && is("file");
                    // Une référence que Lingot ne sait pas décoder : peut-être
                    // un mot de passe (option stricte).
                    is_password = name == "input" && (is("password") || decoded.as_ref().is_none_or(|t| t.is_none()));
                }
                "multiple" => has_multiple = Some(attr_span),
                "enctype" | "formenctype" => fixed_by_lingot = Some((attr.clone(), attr_span)),
                // Rapport n° 51, m6 : un bouton qui change la méthode du
                // formulaire. Hors d'un formulaire `lingot-action`, seul
                // `get` est permis (un envoi qui écrit passe par une
                // action) ; dans un tel formulaire, rien : il poste déjà, et
                // `get` mettrait son jeton CSRF dans l'adresse.
                "formmethod" => {
                    let get = literal_value.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("get"));
                    if self.open_form.is_some() || !get {
                        return self.fail(
                            "E0507",
                            attr_span,
                            if self.open_form.is_some() {
                                "`formmethod` in a `lingot-action` form".to_string()
                            } else {
                                "`formmethod` other than `get`: a form that writes must call an action".to_string()
                            },
                            "remove `formmethod`; to write, use `<form lingot-action=\"action_name\">` with its own button: the compiler sets the method, the target and the CSRF token",
                        );
                    }
                }
                _ => {}
            }
            if attr == "class" && has_value {
                class_at = Some(parts.len());
                if value.iter().all(|n| matches!(n, TNode::Text(_))) {
                    for n in &value {
                        if let TNode::Text(t) = n {
                            let t = decode_attr(t).unwrap_or_else(|| t.clone());
                            for c in t.split_ascii_whitespace() {
                                self.classes.push((c.to_string(), attr_span));
                            }
                        }
                    }
                } else {
                    self.dynamic_classes.push(attr_span);
                }
            }
            // Réémission de l'attribut tel qu'écrit.
            let mut lead = if ws.is_empty() { " ".to_string() } else { ws.to_string() };
            lead.push_str(attr_raw);
            if has_value {
                lead.push('=');
                lead.push(quote);
                parts.push(TNode::Text(lead));
                // Langue dans le chemin : un lien vers une page garde la
                // langue de la requête ; un lien de langue mène à la même
                // page dans l'autre langue.
                let link_attr = matches!(
                    (name.as_str(), attr.as_str()),
                    ("a" | "area" | "link", "href") | ("form", "action") | ("button" | "input", "formaction")
                );
                let mut value = value;
                if self.lang_path && link_attr {
                    if let Some(code) = lang_link(&value) {
                        parts.push(TNode::LangHref { code });
                        parts.push(TNode::Text(quote.to_string()));
                        continue;
                    }
                    // Rapport n° 51, m3 : la forme normale d'abord (`/./docs`,
                    // `/p/../docs`, `/%64ocs` sont `/docs` pour le navigateur).
                    if let Err(msg) = normalize_link(&mut value) {
                        return self.fail(
                            "E0502",
                            attr_span,
                            format!("literal URL in attribute `{attr}` {msg}"),
                            "write the path without `.` or `..` segments after an interpolation: `/p/{{value}}/edit`, not `/p/{{value}}/../edit`",
                        );
                    }
                    if let Some(segs) = page_link(&value) {
                        if name == "link" {
                            link_prefix_at = Some(parts.len());
                        }
                        parts.push(TNode::LangPrefix { segs });
                    }
                }
                if name == "a" && attr == "href" {
                    tab_href = Some(value.clone());
                }
                if name == "input"
                    && attr == "value"
                    && matches!(value.as_slice(), [TNode::Out { ctx: EscCtx::Attr, .. }])
                {
                    value_at = Some(parts.len());
                }
                if name == "meta" && attr == "content" {
                    content_at = Some(parts.len());
                }
                parts.extend(value);
                parts.push(TNode::Text(quote.to_string()));
            } else {
                parts.push(TNode::Text(lead));
            }
        }
        // Éléments ouverts (rapport n° 52, m1) : un `{{#head}}` est hors de
        // tout élément, ou enfant direct de `<head>`.
        if !self_closed && !VOID.contains(&name.as_str()) {
            self.open_elems.push(name.clone());
            if name == "div"
                && let Some(m) = &mut self.map
            {
                m.1 += 1;
            }
        }
        // Rapport n° 52, m2 : avec la langue dans le chemin, Lingot écrit
        // `canonical` et `hreflang` ; les écrire aussi en ferait deux.
        if name == "link"
            && rel_value
                .as_deref()
                .unwrap_or("")
                .split_ascii_whitespace()
                .any(|t| t == "canonical")
        {
            self.seo.canonical.push(tag_span);
        }
        if self.lang_path && name == "link" {
            let toks: Vec<&str> = rel_value.as_deref().unwrap_or("").split_ascii_whitespace().collect();
            let canonical = toks.contains(&"canonical");
            if canonical || toks.contains(&"alternate") && seen_attrs.iter().any(|a| a == "hreflang") {
                return self.fail(
                    "E0501",
                    tag_span,
                    if canonical {
                        "`<link rel=\"canonical\">` written by hand: Lingot writes it"
                    } else {
                        "`<link rel=\"alternate\" hreflang>` written by hand: Lingot writes it"
                    },
                    "remove the `<link>`: with `[i18n] path = true`, Lingot writes before `</head>` the `canonical` link of the page and one `alternate hreflang` per language, absolute on `[seo] origin`",
                );
            }
        }
        if name == "html" {
            self.html.push((html_lang == Some(true), tag_span));
            self.seo.html.push((lang_filled, tag_span));
        }
        // Après le rapport n° 46 (M4) : `width` et `height` sont des entiers
        // positifs ; un `<input type="image">` a aussi un `alt`.
        if name == "img" {
            let missing: Vec<&'static str> = ["alt", "width", "height"]
                .into_iter()
                .filter(|a| !seen_attrs.iter().any(|s| s == a) || bad_dims.contains(a))
                .collect();
            if !missing.is_empty() {
                self.seo.images.push((missing, tag_span));
            }
        }
        // Rapport n° 51 : une interpolation dans `<meta content>` n'est
        // permise que pour `<meta name="description">`, sans attribut qui
        // change le sens de la balise (`http-equiv="refresh"` redirige).
        // Rapport n° 52, B5 : de même pour les textes d'Open Graph et de
        // Twitter (`og:title`, `og:description`, `og:url`...), qu'un réseau
        // montre quand on partage la page.
        if name == "base" {
            self.base_tag = true;
        }
        if name == "meta" {
            let meta_name = field_name
                .as_ref()
                .and_then(|(v, _)| decode_attr(v))
                .map(|v| v.trim().to_ascii_lowercase());
            if meta_name.as_deref() == Some("viewport") {
                self.seo.viewport = true;
            }
            let other = ["http-equiv", "charset", "itemprop"]
                .iter()
                .any(|a| seen_attrs.iter().any(|s| s == a));
            let shown = !other
                && match (meta_name.as_deref(), meta_property.as_deref()) {
                    (Some(n), None) => SHOWN_META_NAMES.contains(&n),
                    (None, Some(p)) => SHOWN_META_PROPERTIES.contains(&p),
                    _ => false,
                };
            // 30 décembre 2026 : l'image d'une page peut venir d'une valeur
            // (jugée plus bas : un seul chemin, écrit derrière l'origine).
            // Une valeur de la page, jamais de la requête (`request.url`
            // est l'adresse de la page, pas une image).
            let image = !other
                && match (meta_name.as_deref(), meta_property.as_deref()) {
                    (Some(k), None) | (None, Some(k)) => IMAGE_META.contains(&k),
                    _ => false,
                }
                && matches!(meta_value.as_deref(), Some([TNode::Out { path, .. }]) if path[0] != "request");
            if let Some(sp) = self.meta_content.take()
                && !shown
                && !image
            {
                return self.fail(
                    "E0501",
                    sp,
                    "interpolation in a `<meta>` tag",
                    "`<meta>` can redirect or re-root the page: keep its attributes literal; only the text of a page may hold an interpolation, in `content`: `<meta name=\"description\" content=\"{{t 'page.summary'}}\">`, `property=\"og:title\"`, `og:description`, `og:url` (`{{request.url}}`), `og:site_name`, `og:image:alt`, `name=\"twitter:title\"`, `twitter:description`, `twitter:image:alt`, and `og:image` or `twitter:image` with a path of the site (`{{article.cover}}`)",
                );
            }
            // Rapport n° 53, m6 : une meta d'adresse (`og:url`, `og:image`,
            // `twitter:image`...) ne prend que `{{request.url}}` ou une
            // adresse absolue `https://` écrite en dur : un réseau la montre
            // comme la source de l'aperçu, le visiteur ne la choisit pas.
            let address = [meta_name.as_deref(), meta_property.as_deref()]
                .into_iter()
                .flatten()
                .find(|k| ADDRESS_META.contains(k));
            // 30 décembre 2026 (site zockerfux) : l'image d'une page est un
            // fichier du site. Un chemin local écrit en dur, ou une valeur
            // de la page, devient une adresse absolue sur `[seo] origin`.
            let local_image = !other
                && address.is_some_and(|k| IMAGE_META.contains(&k))
                && match meta_value.as_deref() {
                    Some([TNode::Text(t)]) => decode_attr(t).is_some_and(|v| local_path_ok(&v)),
                    Some([TNode::Out { path, .. }]) => !(path.len() == 2 && path[0] == "request"),
                    _ => false,
                };
            if local_image && let Some(at) = content_at {
                match parts.get_mut(at) {
                    Some(TNode::Out { ctx, .. }) => *ctx = EscCtx::OriginPath,
                    Some(TNode::Text(_)) => parts.insert(at, TNode::SeoOrigin { span: tag_span }),
                    _ => {}
                }
            }
            if !other
                && !local_image
                && let Some(key) = address
                && let Some(value) = &meta_value
                && !address_content_ok(value)
            {
                let attr = if meta_property.as_deref() == Some(key) {
                    "property"
                } else {
                    "name"
                };
                return self.fail(
                    "E0501",
                    tag_span,
                    format!("`<meta {attr}=\"{key}\">` holds an address that is neither `{{{{request.url}}}}` nor an absolute `https://` address"),
                    if IMAGE_META.contains(&key) {
                        format!("write a file of the site, `<meta {attr}=\"{key}\" content=\"/img/cover.webp\">`, or a value of the page holding such a path, `content=\"{{{{article.cover}}}}\"`: Lingot makes it absolute on `[seo] origin`; or a literal absolute address, `content=\"https://cdn.example.com/cover.png\"`")
                    } else {
                        format!("write `<meta {attr}=\"{key}\" content=\"{{{{request.url}}}}\">` (the address of the page on `[seo] origin`), or a literal absolute address: `content=\"https://example.com/static/cover.png\"`; a social network shows this address as the source of the shared page, so it never comes from the visitor")
                    },
                );
            }
            // Le texte qu'elles montrent se traduit comme celui de la page
            // (E0516) ; `og:url` est une adresse.
            if shown
                && address.is_none()
                && let Some((excerpt, sp)) = meta_text
            {
                let key = meta_property.clone().or(meta_name.clone()).unwrap_or_default();
                self.meta_texts.push((key, excerpt, sp));
            }
        }
        // Rapport n° 51, m3 : `<link rel="prev|next|alternate" href="/page">`
        // mène à une page, il garde la langue ; tout autre `<link>`
        // (`icon`, `stylesheet`, `alternate stylesheet`...) nomme un fichier.
        if let Some(i) = link_prefix_at {
            let toks: Vec<&str> = rel_value.as_deref().unwrap_or("").split_ascii_whitespace().collect();
            let page = toks.iter().any(|t| matches!(*t, "prev" | "next")) || toks == ["alternate"];
            if !page {
                parts.remove(i);
            }
        }
        // Rapport n° 65, N4 : la valeur d'un champ de date ou d'heure
        // s'écrit sous la forme que ce champ lit ; le vérificateur, qui
        // connaît le type de la valeur, en décide.
        let field_kind = match input_type.as_deref() {
            Some("datetime-local") => Some(InputKind::DateTime),
            Some("date") => Some(InputKind::Date),
            Some("time") => Some(InputKind::Time),
            _ => None,
        };
        if let (Some(kind), Some(i)) = (field_kind, value_at)
            && let Some(TNode::Out { path, span, .. }) = parts.get(i).cloned()
        {
            parts[i] = TNode::Fmt {
                path,
                kind: Fmt::Input(kind),
                span,
            };
        }
        if name == "input" && input_type.as_deref() == Some("image") && !seen_attrs.iter().any(|s| s == "alt") {
            self.seo.images.push((vec!["alt"], tag_span));
        }
        // Le `<title>` dans `<head>` et le `<h1>` comptent hors des blocs,
        // hors du texte d'un `<title>` ou d'un `<textarea>`, hors d'un
        // `<template>` ; un `<h1 hidden>` ne compte pas (rapport n° 46, M4).
        let top = self.depth == 1 || (self.in_head_block && self.depth == 2);
        let counted = top && self.field.is_none() && self.template_depth == 0;
        match name.as_str() {
            "title" if counted && self.in_head => self.seo.title = true,
            "h1" if counted && !seen_attrs.iter().any(|s| s == "hidden") => self.seo.h1 = true,
            "head" => self.in_head = true,
            "template" => self.template_depth += 1,
            _ => {}
        }
        if ui_attr.is_none() && class_count > 1 {
            return self.fail(
                "E0501",
                tag_span,
                "attribute `class` is written twice",
                format!("keep one `class` on `<{name}>` with all the classes: the browser reads only the first and ignores the others"),
            );
        }
        if ui_attr.is_some() && (class_count > 1 || class_bare) {
            return self.fail(
                "E0517",
                tag_span,
                if class_bare {
                    "a `class` attribute without value on a `ui` element".to_string()
                } else {
                    "two `class` attributes on a `ui` element: the browser keeps the first one".to_string()
                },
                "write a single `class=\"...\"` with all the utility classes; Lingot puts the component classes in front of them",
            );
        }
        if command.is_some() || commandfor.is_some() {
            self.commands(
                &name,
                command.as_ref(),
                commandfor.as_ref(),
                &seen_attrs,
                &mut parts,
                tag_span,
            )?;
        }
        if let Some((id, sp)) = popovertarget.take()
            && command.is_none()
        {
            self.targets.push(TargetUse {
                id,
                command: None,
                span: sp,
            });
        }
        if name == "img" && alt_filled {
            self.mark_text();
        }
        let field_for_ui = field_name.as_ref().map(|f| f.0.clone());
        let t5_void = VOID.contains(&name.as_str()) || self_closed;
        // Composant : vérifié ici, rendu après le cas du formulaire.
        let ui = match ui_attr {
            Some((v, sp)) => match lingot_ui::components::expand(&v, &name, input_type.as_deref()) {
                Ok(e) => Some((e, sp)),
                Err((msg, fix)) => return self.fail("E0517", sp, msg, fix),
            },
            None => None,
        };
        let void = VOID.contains(&name.as_str()) || matches!(parts.last(), Some(TNode::Text(t)) if t == " /");
        // Un élément enfant est un contenu (une image, une icône nommée).
        for e in &mut self.id_open {
            e.3 = true;
        }
        match id_value.as_deref().map(str::trim) {
            Some(id) if !void && !id.is_empty() => {
                self.id_open.push((id.to_string(), name.clone(), 0, false));
            }
            _ => {
                if !void
                    && let Some(e) = self.id_open.last_mut()
                    && e.1 == name
                {
                    e.2 += 1;
                }
            }
        }
        // Rapport n° 47 : structure des onglets (M7) et `<summary>` d'un
        // `<details>` (B15).
        if self.summary_due.take().is_some() && name != "summary" {
            return self.fail(
                "E0517",
                tag_span,
                format!("a `<details>` whose first element is `<{name}>`, not `<summary>`"),
                "write its title first, `<details><summary>Shipping</summary>...</details>`: without it the browser shows \"Details\", in English, whatever the language of the page",
            );
        }
        let details_name = field_name
            .as_ref()
            .and_then(|f| decode_attr(&f.0))
            .map(|n| n.trim().to_string());
        let tab_child = self.tabs.last().is_some_and(|t| t.open == 0);
        if tab_child {
            self.tab_child(&name, details_name, &seen_attrs, tag_span)?;
            // Banc n° 1 : un onglet de navigation sans `aria-current` écrit
            // est marqué par Lingot quand son `href` est le chemin de la
            // page servie.
            if self.tabs.last().is_some_and(|t| t.nav)
                && !seen_attrs.iter().any(|a| a == "aria-current")
                && let Some(href) = tab_href.take()
            {
                parts.push(TNode::Current { href, step: false });
            }
        }
        // Tranche 5 : enfants des composants qui en contiennent.
        self.box_child(
            ui.as_ref().map(|(e, sp)| (e, *sp)),
            &name,
            input_type.as_deref(),
            &attr_vals,
            t5_void,
            tag_span,
        )?;
        let in_tree = self.boxes.iter().any(|b| b.comp == "tree");
        if name == "details"
            && (tab_child || in_tree || ui.as_ref().is_some_and(|(e, _)| e.component == "accordion"))
            && !void
        {
            self.summary_due = Some(tag_span);
        }
        if let Some((e, sp)) = &ui {
            // Rapport n° 48, M6 : `aria-label` non vide, ou `aria-labelledby`
            // vers un `id` littéral du gabarit.
            let named = aria_label
                || labelledby
                    .as_ref()
                    .is_some_and(|v| v.as_deref().is_some_and(|v| !v.trim().is_empty()));
            let editable = e.classes.contains(&"ui-datatable-editable");
            if !aria_label
                && let Some(v) = &labelledby
                && (matches!(e.component, "paginator" | "breadcrumb" | "sidenav" | "tabs") || editable)
            {
                self.labelledby_refs.push((v.clone(), *sp));
            }
            // Rapport n° 57, m9 : une grille (APG) a un nom, que le lecteur
            // d'écran dit en y entrant.
            if editable && !named {
                return self.fail(
                    "E0518",
                    *sp,
                    "an editable `ui=\"datatable\"` has no name",
                    "name the grid, in the language of the page: `aria-labelledby` toward the `id` of its title, `<h2 id=\"plan\">Plan</h2><table ui=\"datatable editable\" aria-labelledby=\"plan\">`, or `aria-label=\"Plan\"`; a screen reader says it when the focus enters the grid",
                );
            }
            self.component_rules(e, *sp, &name, &seen_attrs, id_value.as_deref(), named)?;
            if !aria_label
                && let Some(v) = &labelledby
                && matches!(e.component, "buttongroup" | "scrollpanel" | "carousel")
            {
                self.labelledby_refs.push((v.clone(), *sp));
            }
            if e.component == "form" {
                self.form_rules(e, *sp, lingot_action.is_some(), &form_texts)?;
            }
            // Tranche 3 (9 décembre 2026) : le calendrier améliore un champ
            // de date, et seulement hors d'une zone `lingot-live`.
            if e.classes.contains(&"ui-datepicker") {
                if input_type.as_deref() != Some("date") {
                    return self.fail(
                        "E0517",
                        *sp,
                        format!(
                            "option `calendar` on `<input type=\"{}\">`",
                            lingot_ui::shown(input_type.as_deref().unwrap_or("text"))
                        ),
                        "the calendar picks a day: write it on a date field, `<input ui=\"input calendar\" type=\"date\" name=\"day\">`; `min` and `max` bound it",
                    );
                }
                if self.live.is_some() {
                    return self.fail(
                        "E0517",
                        *sp,
                        "a calendar inside a `lingot-live` zone",
                        "a live zone is rewritten when its data changes, and the calendar would be lost: put the form outside the zone, or remove `calendar`",
                    );
                }
                // Rapport n° 48, B3 : le calendrier ne connaît pas `step` (il
                // laisserait choisir un jour que le navigateur refuse), et des
                // bornes littérales sont des dates, dans l'ordre.
                if seen_attrs.iter().any(|a| a == "step") {
                    return self.fail(
                        "E0517",
                        *sp,
                        "`step` on a calendar",
                        "remove `step`: the calendar offers every day between `min` and `max`; to accept one day a week, check it in the action (`check ... else 'code'`)",
                    );
                }
                // Rapport n° 49, B4 : une date HTML valide, jour compris
                // dans son mois (`2027-02-30` n'en est pas une, le navigateur
                // l'ignore alors que le module la lisait le 2 mars), année 1
                // au moins ; `value` suit la même règle.
                for (attr, v) in [("min", &bounds.0), ("max", &bounds.1), ("value", &date_value)] {
                    if let Some(Some(v)) = v
                        && !(attr == "value" && v.is_empty())
                        && !html_date(v)
                    {
                        return self.fail(
                            "E0517",
                            *sp,
                            format!("`{attr}=\"{}\"` on a calendar is not a date", lingot_ui::shown(v)),
                            format!(
                                "write a day that exists as `YYYY-MM-DD`, from year 0001: `{attr}=\"2026-12-10\"`, or interpolate it from the page"
                            ),
                        );
                    }
                }
                if let (Some(Some(lo)), Some(Some(hi))) = &bounds
                    && lo > hi
                {
                    return self.fail(
                        "E0517",
                        *sp,
                        format!("`min=\"{lo}\"` is after `max=\"{hi}\"` on a calendar"),
                        "swap them: no day could be chosen",
                    );
                }
                for (attr, bound, outside) in [
                    ("min", &bounds.0, std::cmp::Ordering::Less),
                    ("max", &bounds.1, std::cmp::Ordering::Greater),
                ] {
                    if let (Some(Some(b)), Some(Some(v))) = (bound, &date_value)
                        && !v.is_empty()
                        && v.as_str().cmp(b.as_str()) == outside
                    {
                        return self.fail(
                            "E0517",
                            *sp,
                            format!("`value=\"{v}\"` is outside `{attr}=\"{b}\"` on a calendar"),
                            "write a value between `min` and `max`: the field would open on a day that cannot be chosen",
                        );
                    }
                }
                // Tranche 4 : le bouton qui ouvre le calendrier est nommé par
                // l'application (dans la langue de la page), jamais par un
                // texte écrit dans Lingot.
                match calendar_label {
                    Some(true) => {}
                    Some(false) => {
                        return self.fail(
                            "E0518",
                            *sp,
                            "`data-calendar-label` is empty",
                            "write what the button does, in the language of the page: `data-calendar-label=\"Choose the arrival date\"` (or a message, `data-calendar-label=\"{{t 'booking.pick_arrival'}}\"`)",
                        );
                    }
                    None => {
                        return self.fail(
                            "E0518",
                            *sp,
                            "the button of a calendar has no name",
                            "name it on the field, in the language of the page: `<input ui=\"input calendar\" type=\"date\" name=\"arrival\" data-calendar-label=\"Choose the arrival date\">`; a screen reader reads it, followed by the chosen date",
                        );
                    }
                }
                self.filters.push(*sp);
            }
            // Interface riche, tranche 2 (10 décembre 2026) : la barre
            // d'outils d'un champ Markdown, nommée par l'application.
            if e.classes.contains(&"ui-textarea-markdown") {
                self.markdown_fields.push(*sp);
                if self.live.is_some() {
                    return self.fail(
                        "E0517",
                        *sp,
                        "a Markdown field inside a `lingot-live` zone",
                        "a live zone is rewritten when its data changes, and the text being written would be lost: put the form outside the zone, or remove `markdown`",
                    );
                }
                let fix = format!(
                    "name the toolbar, its {} buttons and the preview, in the language of the page, separated by `|`: `data-markdown-labels=\"{}\"` (or a message, `{{{{t 'editor.labels'}}}}`)",
                    lingot_ui::markdown::LABELS.len() - 1,
                    lingot_ui::markdown::LABELS.join("|")
                );
                match &markdown_labels {
                    None => {
                        return self.fail("E0518", *sp, "the toolbar of a Markdown field has no labels", fix);
                    }
                    Some((false, _)) => {
                        return self.fail("E0518", *sp, "`data-markdown-labels` is empty", fix);
                    }
                    Some((true, Some(v))) if v == "\u{0}" => {
                        return self.fail(
                            "E0518",
                            *sp,
                            "`data-markdown-labels` reads a value of the page",
                            format!(
                                "write the labels in the template, or take them from a message of the catalogue, whose parts are counted when the page is rendered: {}",
                                fix.split_once(": ").map_or(fix.as_str(), |x| x.1)
                            ),
                        );
                    }
                    Some((true, Some(v))) => {
                        let parts: Vec<&str> = v.split('|').collect();
                        if parts.len() != lingot_ui::markdown::LABELS.len() || parts.iter().any(|p| blank_text(p)) {
                            return self.fail(
                                "E0518",
                                *sp,
                                format!(
                                    "`data-markdown-labels` names {} of the {} parts of the toolbar",
                                    parts.iter().filter(|p| !blank_text(p)).count(),
                                    lingot_ui::markdown::LABELS.len()
                                ),
                                fix,
                            );
                        }
                    }
                    Some((true, None)) => {}
                }
                self.filters.push(*sp);
            }
            // Interface riche, tranche 3 (10 décembre 2026) : les
            // sélecteurs.
            if e.classes.contains(&"ui-picker") {
                self.picker_rules(e, *sp, &seen_attrs, &picker_labels)?;
            }
        }
        if let Some((attr, _, _)) = &picker_labels {
            let want = if *attr == "data-multiselect-labels" {
                "multiselect"
            } else {
                "reference"
            };
            if ui.as_ref().is_none_or(|(e, _)| e.component != want) {
                return self.fail(
                    "E0517",
                    tag_span,
                    format!("`{attr}` outside a `ui=\"{want}\"`"),
                    format!("Lingot reads these texts on a `<select ui=\"{want}\">` only: move the attribute there, or remove it"),
                );
            }
        }
        if markdown_labels.is_some()
            && ui
                .as_ref()
                .is_none_or(|(e, _)| !e.classes.contains(&"ui-textarea-markdown"))
        {
            return self.fail(
                "E0517",
                tag_span,
                "`data-markdown-labels` outside a `<textarea ui=\"textarea markdown\">`",
                "Lingot reads the labels of the toolbar on a Markdown field only: move the attribute there, or remove it",
            );
        }
        if ui.as_ref().is_none_or(|(e, _)| e.component != "form")
            && let Some((attr, _)) = form_texts.first()
        {
            return self.fail(
                "E0517",
                tag_span,
                format!("`{attr}` outside a `<form ui=\"form\">`"),
                "Lingot reads the `data-form-*` texts on a `<form ui=\"form\" lingot-action=\"...\">` only: move the attribute there, or remove it",
            );
        }
        // Un bouton montre sa valeur. Un champ texte sans `name` aussi
        // (rapport n° 44, B9) : jamais envoyé, il n'est que montré. Avec un
        // `name`, sa valeur est une donnée par défaut, renvoyée par le
        // formulaire (`<input name="label" value="api">`) ; un champ caché,
        // une case, une date, une adresse portent aussi une donnée.
        let button = matches!(input_type.as_deref(), Some("submit" | "button" | "reset"));
        let text_field = matches!(input_type.as_deref(), None | Some("" | "text" | "search"));
        if let Some(v) = input_value
            && (button || text_field && field_name.is_none())
        {
            self.texts.push(v);
        }
        // Interface riche, tranche 2 : dans un tableau éditable, un champ
        // est dans le formulaire d'une cellule, avec un composant ; on y
        // compte les champs visibles et le bouton d'envoi.
        if self.edit_table.is_some() && matches!(name.as_str(), "input" | "select" | "textarea" | "button") {
            let hidden = input_type.as_deref() == Some("hidden");
            let sends = name == "button" && !seen_attrs.iter().any(|a| a == "type")
                || matches!(input_type.as_deref(), Some("submit"));
            match &mut self.cell_form {
                None if !hidden && name != "button" => {
                    return self.fail(
                        "E0517",
                        tag_span,
                        format!("a `<{name}>` of an editable `ui=\"datatable\"` outside the form of a cell"),
                        "put the field in the form of its cell, `<td><form ui=\"form\" lingot-action=\"...\">...</form></td>`: a field outside a form is never saved",
                    );
                }
                Some(c) if sends || name == "button" && input_type.as_deref() == Some("submit") => c.1 = true,
                Some(c)
                    if !hidden
                        && name != "button"
                        && !matches!(input_type.as_deref(), Some("button" | "reset" | "image")) =>
                {
                    if !is_ui_control_here(&ui) {
                        return self.fail(
                            "E0517",
                            tag_span,
                            format!("the `<{name}>` of an editable cell has no `ui`"),
                            "write it as a component, `ui=\"input\"`, `ui=\"select\"`, `ui=\"checkbox\"`... with its label (`aria-label`, or `aria-labelledby` toward the `id` of the column header): the table edits it like a spreadsheet",
                        );
                    }
                    let n = field_name.as_ref().map(|f| f.0.clone()).unwrap_or_default();
                    if n.is_empty() || !c.0.contains(&n) {
                        c.0.push(n);
                    }
                }
                _ => {}
            }
        }
        // Un champ à remplir : ni caché, ni bouton.
        let fillable = matches!(name.as_str(), "select" | "textarea")
            || name == "input"
                && !matches!(
                    input_type.as_deref(),
                    Some("hidden" | "submit" | "button" | "reset" | "image")
                );
        let control = matches!(name.as_str(), "input" | "select" | "textarea" | "button");
        // Rapport n° 62, M3 : `form="id"` lie le champ à un autre formulaire
        // que celui où il est écrit ; il est rattaché en fin de gabarit.
        let bound = form_attr.filter(|_| control);
        if bound.is_none()
            && fillable
            && let Some(fi) = self.open_form
        {
            self.forms[fi].typed = true;
        }
        // Champs de formulaire.
        let mut field = None;
        if let Some((fname, fspan)) = field_name
            && control
        {
            if is_file
                && let Some(sp) = has_multiple
                && (self.open_form.is_some() || bound.is_some())
            {
                return self.fail(
                    "E0507",
                    sp,
                    "`multiple` on a file field: a `file` parameter receives one file",
                    "remove `multiple`; declare one `file` parameter and one `<input type=\"file\">` per file (four at most)",
                );
            }
            let reference = ui
                .as_ref()
                .filter(|(e, _)| e.component == "reference")
                .and_then(|(e, _)| e.arg.clone());
            field = Some(FormField {
                name: fname,
                span: fspan,
                checkbox: is_checkbox,
                file: is_file,
                password: is_password,
                multiple: name == "select" && has_multiple.is_some(),
                reference,
                otp: ui.as_ref().is_some_and(|(e, _)| e.component == "inputotp"),
            });
        }
        match (bound, self.open_form) {
            (Some((id, sp)), _) => {
                if field.is_some() || fillable {
                    self.form_refs.push((
                        id,
                        LooseField {
                            field,
                            typed: fillable,
                            span: sp,
                            secret: None,
                        },
                    ));
                }
            }
            (None, Some(fi)) => self.forms[fi].fields.extend(field),
            (None, None) => {
                if control && (field.is_some() || fillable) {
                    self.loose_fields.push(LooseField {
                        field,
                        typed: fillable,
                        span: tag_span,
                        secret: ui
                            .as_ref()
                            .map(|(e, _)| e.component)
                            .filter(|c| matches!(*c, "password" | "inputotp")),
                    });
                }
            }
        }
        if let Some((attr, sp)) = fixed_by_lingot
            && (name != "form" || lingot_action.is_some())
            && (name == "form" || self.open_form.is_some())
        {
            return self.fail(
                "E0507",
                sp,
                format!("`{attr}` in a `lingot-action` form"),
                format!("remove `{attr}`: the compiler sets the encoding of a `lingot-action` form (`multipart/form-data` when the action takes a `file`)"),
            );
        }
        if name == "form" {
            if let Some((action, aspan)) = lingot_action {
                if let Some(sp) = has_method_or_action {
                    return self.fail(
                        "E0507",
                        sp,
                        "a `lingot-action` form must not set `method` or `action`",
                        "remove `method` and `action`: the compiler adds them",
                    );
                }
                // Interface riche : `ui="form"` pose ses classes ici, la
                // balise d'un formulaire d'action étant rendue par Lingot.
                let mut enhanced = false;
                let mut autosave = false;
                if let Some((e, sp)) = &ui
                    && e.component == "form"
                {
                    let classes = e.classes.join(" ");
                    match class_at {
                        Some(i) => parts.insert(i + 1, TNode::Text(format!("{classes} "))),
                        None => parts.push(TNode::Text(format!(" class=\"{classes}\""))),
                    }
                    self.ui.push(UiUse {
                        component: e.component,
                        classes: e.classes.clone(),
                        span: *sp,
                    });
                    enhanced = true;
                    autosave = e.classes.contains(&"ui-form-autosave");
                }
                // Interface riche, tranche 2 : un formulaire dans un tableau
                // éditable est une cellule qui s'édite.
                if let Some((at_rank, _, _)) = self.edit_table
                    && at_rank + 1 == self.tables.len()
                    && self.tables.last().is_some_and(|t| t.1 == 0)
                {
                    if !matches!(
                        self.open_elems.iter().rev().nth(1).map(String::as_str),
                        Some("td" | "th")
                    ) {
                        return self.fail(
                            "E0517",
                            tag_span,
                            "a form of an editable `ui=\"datatable\"` outside a cell",
                            "put the form directly in the `<td>` of the column it edits: one form per editable cell",
                        );
                    }
                    if !enhanced {
                        return self.fail(
                            "E0517",
                            tag_span,
                            "the form of an editable cell is not a `ui=\"form\"`",
                            "write `<form ui=\"form\" lingot-action=\"...\" data-form-offline=\"...\" data-form-failed=\"...\" data-form-expired=\"...\">`: the cell is saved without reloading the page, its errors shown in the cell",
                        );
                    }
                    self.cell_form = Some((Vec::new(), false, tag_span));
                }
                let has = |attr: &str| form_texts.iter().any(|t| t.0 == attr);
                self.forms.push(FormInfo {
                    action,
                    span: aspan,
                    fields: Vec::new(),
                    keyed: enhanced,
                    enhanced,
                    autosave,
                    kept: enhanced && has("data-form-kept"),
                    conflict: enhanced && has("data-form-conflict"),
                    typed: false,
                    live: false,
                    texts_due: None,
                });
                let idx = self.forms.len() - 1;
                if let Some(id) = &id_value {
                    self.form_ids.push((id.trim().to_string(), Some(idx)));
                }
                self.open_form = Some(idx);
                self.last_control = None;
                out.push(TNode::Form {
                    form: idx,
                    attrs: merge_text(parts),
                    then: lingot_then,
                });
                return Ok(());
            }
            if lingot_then.is_some() {
                return self.fail(
                    "E0507",
                    tag_span,
                    "`lingot-then` without `lingot-action`",
                    "add `lingot-action=\"action_name\"` to the form",
                );
            }
            if let Some(id) = &id_value {
                self.form_ids.push((id.trim().to_string(), None));
            }
            self.open_form = None;
        } else if lingot_then.is_some() {
            return self.fail(
                "E0507",
                tag_span,
                format!("`lingot-then` on `<{name}>`"),
                "put `lingot-then` on a `<form lingot-action=\"...\">` element",
            );
        }
        let self_closing = matches!(parts.last(), Some(TNode::Text(t)) if t == " /");
        if INLINE_HOSTS.contains(&name.as_str()) && !self_closing {
            self.inline_open += 1;
        }
        if matches!(name.as_str(), "textarea" | "option" | "title") && !self_closing {
            self.field = Some(name.clone());
        }
        if name == "label" && !self_closing {
            self.label_stack.push((self.labels.len(), entry_len, self.depth));
            self.labels.push(true);
        }
        // Un champ du formulaire sans composant `ui` (un bouton aussi) : un
        // `ui="error"` qui le suit ne décrit pas le champ `ui` d'avant
        // (rapport n° 46, M3). Un champ caché ne compte pas.
        let is_ui_control = ui.as_ref().is_some_and(|(e, _)| e.control);
        if matches!(name.as_str(), "input" | "select" | "textarea")
            && !is_ui_control
            && input_type.as_deref() != Some("hidden")
            && let Some(l) = self.label_stack.last()
        {
            self.plain_labelled.push((l.0, tag_span));
        }
        if self.open_form.is_some()
            && matches!(name.as_str(), "input" | "select" | "textarea" | "button")
            && !is_ui_control
            && input_type.as_deref() != Some("hidden")
        {
            self.last_control = None;
            self.plain_field = Some(name.clone());
        }
        let aria_label_seen = aria_label;
        let ui_component = ui.as_ref().map(|(e, _)| e.component);
        let ui_classes: Vec<&'static str> = ui.as_ref().map(|(e, _)| e.classes.clone()).unwrap_or_default();
        // Tranche 3 : un `aria-current` marque l'élément courant d'un fil
        // d'Ariane ou d'étapes ; un élément de même nom s'ouvre dedans.
        if let Some(c) = self.currents.last_mut() {
            // Rapport n° 48, M5 : un seul élément courant, toujours écrit
            // (hors `{{#if}}` et `{{#each}}`), de la valeur du composant ;
            // dans un fil d'Ariane, un `<ol>` dont il est le dernier `<li>`.
            let want = if c.comp == "steps" { "step" } else { "page" };
            let what = match c.comp {
                "steps" => "steps",
                "sidenav" => "a side navigation",
                _ => "a breadcrumb",
            };
            let mut fault: Option<(String, String)> = None;
            if let Some(v) = &aria_current {
                if c.seen {
                    fault = Some((
                        format!("two `aria-current` in {what}"),
                        format!(
                            "mark one element only, `aria-current=\"{want}\"`: there is one current {}",
                            if want == "step" { "step" } else { "page" }
                        ),
                    ));
                } else if c.depth != self.depth {
                    fault = Some((
                        format!("`aria-current` inside `{{{{#if}}}}` or `{{{{#each}}}}` in {what}"),
                        format!(
                            "write `aria-current=\"{want}\"` on one element, outside `{{{{#if}}}}` and `{{{{#each}}}}`: the current element is always marked, once{}",
                            // Banc n° 3 : l'étape tenue par une colonne, sur
                            // une seule adresse, s'écrit par liste entière.
                            if c.comp == "steps" {
                                "; when a value decides the step on one page, write one whole list per step, each in its branch: `{{#if x.step == 1}}<ol ui=\"steps\">...</ol>{{else if x.step == 2}}<ol ui=\"steps\">...</ol>{{/if}}`"
                            } else {
                                ""
                            }
                        ),
                    ));
                } else if v.as_deref() != Some(want) {
                    fault = Some((
                        format!("`aria-current` in {what} is not `\"{want}\"`"),
                        format!("write `aria-current=\"{want}\"`, literal"),
                    ));
                }
                c.seen = true;
            }
            if c.comp == "breadcrumb" && fault.is_none() {
                if name == "ul" {
                    fault = Some((
                        "a breadcrumb with a `<ul>`".to_string(),
                        "write its items in an `<ol>`: a breadcrumb is an ordered list, `<nav ui=\"breadcrumb\" aria-label=\"Breadcrumb\"><ol><li>...</li></ol></nav>`".to_string(),
                    ));
                } else if name == "ol" {
                    c.ol = true;
                } else if name == "li" && c.seen && aria_current.is_none() {
                    fault = Some((
                        "the current page of a breadcrumb is not its last item".to_string(),
                        "put `aria-current=\"page\"` in the last `<li>`: the trail ends with the page where one is"
                            .to_string(),
                    ));
                }
            }
            if c.elem == name && !void {
                c.nest += 1;
            }
            if let Some((msg, fix)) = fault {
                return self.fail("E0517", tag_span, msg, fix);
            }
            // Tranche 6 : dans des étapes, un lien sans `aria-current` écrit
            // est marqué par Lingot (`aria-current="step"`) quand son `href`
            // est le chemin de la page servie.
            if c.comp == "steps"
                && name == "a"
                && aria_current.is_none()
                && !matches!(parts.last(), Some(TNode::Text(t)) if t == " /")
                && let Some(href) = tab_href.take()
            {
                if href.len() > 1 || matches!(href.first(), Some(TNode::Out { .. })) {
                    let key: Option<String> = href
                        .iter()
                        .map(|n| match n {
                            TNode::Text(t) => Some(t.clone()),
                            TNode::Out { path, .. } if path.first().is_some_and(|p| p == "params") => {
                                Some(format!("{{{{{}}}}}", path.join(".")))
                            }
                            _ => None,
                        })
                        .collect();
                    c.dyn_hrefs.extend(key);
                }
                c.hrefs.push(match href.as_slice() {
                    [] => Some(String::new()),
                    [TNode::Text(t)] => Some(decode_attr(t).unwrap_or_else(|| t.clone())),
                    _ => None,
                });
                parts.push(TNode::Current { href, step: true });
                c.links += 1;
            }
        }
        if name == "table"
            && !void
            && let Some(t) = self.tables.last_mut()
        {
            t.1 += 1;
        }
        if name == "td"
            && !void
            && let Some(c) = self.empty_cells.last_mut()
        {
            c.0 += 1;
        }
        if name == "nav"
            && !void
            && let Some(pg) = &mut self.pager
        {
            pg.1 += 1;
        }
        let list_tag = self.list_open(
            ui.as_ref().map(|(e, sp)| (e, *sp)),
            &name,
            &seen_attrs,
            rel_value.as_deref(),
            void,
            tag_span,
        )?;
        if let Some(c) = self.currents.last_mut()
            && c.at == usize::MAX
        {
            c.at = entry_len;
        }
        let is_page_link = matches!(list_tag, Some(ListTag::PageLink(..)));
        let labelledby_seen = labelledby.is_some();
        let labelledby_value = labelledby.clone();
        // Rapport n° 48, M3 : un avatar ou une image dans un bouton est un
        // contenu visible, même `aria-hidden`.
        if (name == "img" || ui_component == Some("avatar"))
            && let Some(i) = self.interactive.last_mut()
        {
            i.extra = true;
        }
        let mut icon_inner: Option<String> = None;
        if let Some((e, sp)) = &ui {
            self.ui_rules(
                e,
                *sp,
                &name,
                &seen_attrs,
                aria_label || labelledby.is_some(),
                id_value.is_some(),
            )?;
            if let Some((_, inner)) = &e.svg {
                icon_inner = Some(inner.clone());
            }
            // Rapport n° 47, B6 : un dialogue nommé par `aria-labelledby`
            // nomme des `id` du gabarit.
            if matches!(e.component, "dialog" | "drawer")
                && !aria_label
                && let Some(v) = &labelledby
            {
                self.labelledby_refs.push((v.clone(), *sp));
            }
        }
        // Rapport n° 47, M8 : les `id` littéraux et ce qui les porte, pour
        // juger les cibles des boutons sur la page entière.
        if let Some(id) = &id_value {
            let comp = ui.as_ref().map(|(e, _)| e.component);
            self.id_uses.push(IdUse {
                id: id.trim().to_string(),
                element: name.clone(),
                component: comp,
                popover: matches!(comp, Some("dialog" | "drawer" | "menu" | "popover"))
                    || comp.is_none() && seen_attrs.iter().any(|a| a == "popover"),
                sticky: ui.as_ref().is_some_and(|(e, _)| e.classes.contains(&"ui-toast-sticky")),
                span: tag_span,
            });
        }
        let mut invalid: Option<(Vec<TNode>, TExpr, bool)> = None;
        if let Some((e, sp)) = ui {
            invalid = self.ui_tag(
                &e,
                sp,
                &name,
                &mut parts,
                UiTag {
                    class_at,
                    self_closing,
                    seen: &seen_attrs,
                    id: id_value,
                    field: field_for_ui,
                    entry_len,
                    aria_label,
                    labelledby,
                    aria_label_path,
                },
            )?;
        }
        // Une icône : son tracé, écrit dans la page à la compilation.
        let mut svg_close = String::from(">");
        if let Some(svg) = icon_inner {
            let self_closing = matches!(parts.last(), Some(TNode::Text(t)) if t == " /");
            if self_closing {
                parts.pop();
                if let Some((inv, _, _)) = &mut invalid
                    && matches!(inv.last(), Some(TNode::Text(t)) if t == " /")
                {
                    inv.pop();
                }
                svg_close.push_str(&svg);
                svg_close.push_str("</svg>");
            } else {
                let rest = &self.src[self.i..];
                let trimmed = rest.trim_start();
                // `</svg` sans `>` en fin de fichier : la balise fermante le
                // dira (rapport n° 47, B8).
                if !trimmed.get(..5).is_some_and(|t| t.eq_ignore_ascii_case("</svg")) {
                    let sp = self.span();
                    return self.fail(
                        "E0517",
                        sp,
                        "an icon `<svg ui=\"icon ...\">` has content",
                        "leave the icon empty, `<svg ui=\"icon check\"></svg>`: Lingot writes its drawing; put the text next to it, outside the `<svg>`",
                    );
                }
                svg_close.push_str(&svg);
            }
        }
        let closed_here = void || matches!(parts.last(), Some(TNode::Text(t)) if t == " /");
        if name == "span"
            && !closed_here
            && let Some(i) = self.interactive.last_mut()
        {
            let quiet =
                ui_component == Some("tooltip") || self.classes[classes_from..].iter().any(|c| c.0 == "sr-only");
            if i.quiet > 0 || quiet {
                i.quiet += 1;
            }
        }
        // Éléments ouverts sous un bouton et sous des onglets ; un élément
        // caché (`hidden`, `aria-hidden`) tait son texte (rapport n° 47).
        if !closed_here {
            // `hidden sm:inline` : caché sur un téléphone, montré au-delà ; le
            // texte compte, et le bouton n'est pas carré.
            let own = &self.classes[classes_from..];
            let shown_later = own.iter().any(|c| {
                c.0.split_once(':').is_some_and(|(_, u)| {
                    matches!(
                        u,
                        "block"
                            | "inline"
                            | "inline-block"
                            | "flex"
                            | "inline-flex"
                            | "grid"
                            | "inline-grid"
                            | "contents"
                    )
                })
            });
            let hidden = seen_attrs.iter().any(|a| a == "hidden" || a == "aria-hidden")
                || own.iter().any(|c| c.0 == "hidden") && !shown_later;
            if let Some(i) = self.interactive.last_mut() {
                if hidden && i.mute.is_none() {
                    i.mute = Some(i.inner);
                }
                i.inner += 1;
            }
            if let Some(t) = self.tabs.last_mut() {
                t.open += 1;
            }
        }
        if ui_component == Some("tabs") && !closed_here {
            self.tabs.push(Tabs {
                span: tag_span,
                nav: name == "nav",
                open: 0,
                name: None,
                count: 0,
                opened: 0,
                current: false,
            });
        }
        let native = matches!(name.as_str(), "button" | "a" | "summary");
        let need = self.named_part(&name, ui_component);
        if (native || need.is_some()) && !closed_here {
            if native
                && !aria_label_seen
                && let Some(v) = &labelledby_value
            {
                self.labelledby_refs.push((v.clone(), tag_span));
            }
            self.interactive.push(Interactive {
                name: name.clone(),
                span: tag_span,
                // `aria-label` sur une légende, un en-tête ou un libellé ne
                // nomme ni le groupe ni le champ.
                labelled: native && (aria_label_seen || labelledby_seen),
                need,
                text: false,
                icon: false,
                icons: 0,
                extra: false,
                page_link: is_page_link,
                shown: false,
                quiet: 0,
                button: (ui_component == Some("button")).then(|| (out.len(), self.depth, self.ui.len() - 1)),
                inner: 0,
                mute: None,
            });
        } else if need.is_some() {
            // `<legend />`, `<header />` : fermés sur place, donc vides.
            return self.unnamed(need, &name, false, tag_span);
        }
        if ui_component == Some("scrolltop") {
            if self.each_depth > 0 || self.scrolltop {
                return self.fail(
                    "E0517",
                    tag_span,
                    if self.scrolltop {
                        "a second `ui=\"scrolltop\"` in the template"
                    } else {
                        "a `ui=\"scrolltop\"` inside `{{#each}}`"
                    },
                    "write the link once, outside any list, at the end of the page or of the layout: every copy sits on the same corner of the window",
                );
            }
            self.scrolltop = true;
        }
        // Tranche 6 (12 décembre 2026).
        self.t6_rules(
            ui_component,
            &ui_classes,
            &name,
            &attr_vals,
            password_msg,
            closed_here,
            tag_span,
        )?;
        // Où un attribut s'ajoute à la balise : avant le ` /` d'une balise
        // fermée sur place.
        let tail = |parts: &[TNode]| {
            if matches!(parts.last(), Some(TNode::Text(t)) if t == " /") {
                parts.len() - 1
            } else {
                parts.len()
            }
        };
        // Hors d'une note, `data-rating` est un attribut comme un autre.
        let rated = t6
            .iter()
            .position(|a| a.0 == "data-rating" && ui_component == Some("rating"));
        if let Some(k) = rated {
            let (_, value, at) = t6.remove(k);
            let node = self.rating_value(ui_component, &name, &value, at)?;
            let end = tail(&parts);
            parts.splice(
                end..end,
                [TNode::Text(" data-stars=\"".into()), node, TNode::Text("\"".into())],
            );
        } else if ui_component == Some("rating") && name != "fieldset" {
            return self.fail(
                "E0517",
                tag_span,
                "a read `ui=\"rating\"` without `data-rating`",
                "write the rating to show, from 0 to 5: `<span ui=\"rating\" aria-label=\"4.5 out of 5\" data-rating=\"4.5\"></span>`, or a value of the page, `data-rating=\"{{p.score}}\"` (an `int` or a `decimal`); to let people choose, write a `<fieldset ui=\"rating\">` of radio buttons",
            );
        }
        if ui_component == Some("scheduler") {
            let lang = attr_vals.iter().find(|a| a.0 == "lang").and_then(|a| a.1.clone());
            self.sched_open(
                tag_span,
                entry_len,
                closed_here,
                aria_label_seen || labelledby_seen,
                &ui_classes,
                &mut t6,
                lang,
            )?;
        }
        // Graphiques (14 décembre 2026).
        if ui_component == Some("chart") {
            let lang = attr_vals.iter().find(|a| a.0 == "lang").and_then(|a| a.1.clone());
            self.chart_open(
                tag_span,
                entry_len,
                closed_here,
                aria_label_seen || labelledby_seen,
                &ui_classes,
                &mut t6,
                lang,
            )?;
            // Rapport n° 69, A-m10 : `aria-labelledby` nomme un `id` du
            // gabarit, sinon le graphique n'a pas de nom.
            if !aria_label_seen && let Some(v) = &labelledby_value {
                self.labelledby_refs.push((v.clone(), tag_span));
            }
        }
        let t6 = self.chart_child(&name, closed_here, tag_span, t6)?;
        // Ce que l'agenda ne lit pas reste écrit : `data-start` sur une ligne
        // de tableau est un attribut de l'application.
        for (a, value, _) in self.sched_child(
            &name,
            closed_here,
            seen_attrs.iter().any(|a| a == "href"),
            seen_attrs.iter().any(|a| a == "class"),
            tag_span,
            t6,
        )? {
            let end = tail(&parts);
            let mut own = vec![TNode::Text(format!(" {a}=\""))];
            own.extend(value);
            own.push(TNode::Text("\"".into()));
            parts.splice(end..end, own);
        }
        // Carte et module client (10 décembre 2026).
        self.place_rules(&name, place, seen_attrs.iter().any(|a| a == "href"), tag_span)?;
        if let Some((sp, msg)) = bad_coord {
            return self.fail("E0546", sp, msg, COORD_FIX);
        }
        if ui_component == Some("map") {
            // Le module porte le nom sur la zone de la carte : `aria-label`.
            if !aria_label_seen {
                return self.fail(
                    "E0518",
                    tag_span,
                    "a `ui=\"map\"` has no name",
                    "name the map with `aria-label`, in the language of the page: `<div ui=\"map\" aria-label=\"Shops near you\" ...>`; a screen reader announces it on the region of the map",
                );
            }
            self.map_rules(tag_span, closed_here, &seen_attrs, &map_labels, &map_view)?;
        } else if let Some(a) = ["data-map-labels", "data-map-view"]
            .into_iter()
            .find(|a| seen_attrs.iter().any(|s| s == a))
        {
            return self.fail(
                "E0546",
                tag_span,
                format!("`{a}` outside a `ui=\"map\"`"),
                format!("Lingot reads `{a}` on a `<div ui=\"map\">` only: move the attribute there, or remove it"),
            );
        }
        if let Some(node) = self.module_host(&name, module_attrs, closed_here, &seen_attrs, tag_span)? {
            let end = if matches!(parts.last(), Some(TNode::Text(t)) if t == " /") {
                parts.len() - 1
            } else {
                parts.len()
            };
            parts.insert(end, node);
        }
        if let Some(kind) = list_tag {
            let mut tag = vec![TNode::Text(text)];
            tag.extend(parts);
            self.list_emit(kind, tag, out);
            return Ok(());
        }
        let mut all = vec![TNode::Text(text.clone())];
        all.extend(parts);
        all.push(TNode::Text(svg_close.clone()));
        match invalid {
            // Un champ du formulaire : `aria-invalid` et la classe
            // `ui-invalid` quand l'envoi a échoué sur lui. Une icône nommée
            // par une donnée vide : décorative.
            Some((inv, cond, failed_form)) => {
                let mut then = vec![TNode::Text(text)];
                then.extend(inv);
                then.push(TNode::Text(svg_close));
                out.push(TNode::If {
                    cond,
                    then: merge_text(then),
                    els: merge_text(all),
                    span: tag_span,
                    failed_form,
                });
            }
            None => out.extend(merge_text(all)),
        }
        if let Some(s) = &mut self.sched
            && s.span == tag_span
        {
            s.tag_end = out.len();
        }
        if let Some(s) = &mut self.chart
            && s.span == tag_span
        {
            s.tag_end = out.len();
        }
        if name == "style" {
            self.styles.push(tag_span);
            // Contenu brut jusqu'à </style>, sans interpolation.
            let span = self.span();
            let start = self.i;
            while !self.eof() && !self.at_ci("</style") {
                if self.at("{{") {
                    let sp = self.span();
                    return self.fail(
                        "E0501",
                        sp,
                        "interpolation inside `<style>`",
                        "keep `<style>` literal; put variable data in element content or attributes",
                    );
                }
                self.next();
            }
            if self.eof() {
                return self.fail("E0120", span, "`<style>` is never closed", "add `</style>`");
            }
            let css = self.src[start..self.i].to_string();
            self.css(&css, span);
            out.push(TNode::Text(css));
        }
        Ok(())
    }

    /// Pose les classes et les attributs d'un composant sur la balise ; pour
    /// un champ de formulaire, rend aussi la version de la balise marquée
    /// invalide et sa condition.
    fn ui_tag(
        &mut self,
        e: &lingot_ui::components::Expanded,
        sp: Span,
        name: &str,
        parts: &mut Vec<TNode>,
        t: UiTag,
    ) -> TResult<Option<(Vec<TNode>, TExpr, bool)>> {
        let own: &[&str] = if e.control {
            &["aria-invalid", "aria-describedby"]
        } else if e.component == "error" {
            &["id"]
        } else {
            &[]
        };
        if let Some(a) = own.iter().find(|a| t.seen.iter().any(|s| s == *a)) {
            return self.fail(
                "E0517",
                sp,
                format!("`{a}` on a `ui=\"{}\"` element: Lingot sets it", e.component),
                format!(
                    "remove `{a}`: Lingot links a field to its `ui=\"error\"` message and marks it invalid when the form fails on it"
                ),
            );
        }
        let end = if t.self_closing { parts.len() - 1 } else { parts.len() };
        let classes = e.classes.join(" ");
        let mut tail = String::new();
        for (k, v) in &e.attrs {
            if !t.seen.iter().any(|s| s == k) {
                tail.push_str(&format!(" {k}=\"{v}\""));
            }
        }
        // Tranche 5 : un champ vide se reconnaît à `:placeholder-shown`.
        if e.control && std::mem::take(&mut self.placeholder_due) {
            tail.push_str(" placeholder=\" \"");
        }
        // Interface riche, tranche 3 : la vue d'une référence, que le module
        // interroge (un nom de vue : lettres, chiffres et `_`).
        if e.component == "reference"
            && let Some(view) = &e.arg
        {
            tail.push_str(&format!(" data-reference=\"{view}\""));
        }
        if let Some((attrs, _)) = &e.svg {
            for (k, v) in attrs {
                tail.push_str(&format!(" {k}=\"{v}\""));
            }
            // Décorative sans libellé ; nommée, une image.
            if t.aria_label || t.labelledby.is_some() {
                tail.push_str(" role=\"img\"");
            } else {
                tail.push_str(" aria-hidden=\"true\"");
            }
        }
        self.ui.push(UiUse {
            component: e.component,
            classes: e.classes.clone(),
            span: sp,
        });
        if e.component == "error" {
            let control = self.last_control.filter(|_| self.open_form.is_some());
            let Some((k, (form, field))) = control.and_then(|k| self.controls[k].field.clone().map(|f| (k, f))) else {
                if let Some(el) = self.plain_field.clone().filter(|_| self.open_form.is_some()) {
                    return self.fail(
                        "E0518",
                        sp,
                        format!("`ui=\"error\"` follows a `<{el}>` without a `ui` component"),
                        format!("a message describes the `ui` field right before it: give the `<{el}>` its component (`ui=\"input\"`, `textarea`, `select`, `checkbox`, `radio`, `switch` or `file`), or move the message right after its `ui` field"),
                    );
                }
                return self.fail(
                    "E0518",
                    sp,
                    "`ui=\"error\"` follows no field of a `lingot-action` form",
                    "write the message right after its field, inside the form: `<input ui=\"input\" name=\"email\">` then `<small ui=\"error\">...</small>`; the field needs a literal `name`",
                );
            };
            if self.controls[k].described.is_some() {
                return self.fail(
                    "E0518",
                    sp,
                    format!("field `{field}` already has a `ui=\"error\"` message"),
                    "keep one message per field; to vary the text, put `{{#if request.error == '...'}}` inside it",
                );
            }
            if let Some(a) = ["hidden", "aria-hidden"]
                .iter()
                .find(|a| t.seen.iter().any(|s| s == *a))
            {
                return self.fail(
                    "E0518",
                    sp,
                    format!(
                        "a `ui=\"error\"` message with `{a}`: it would describe its field without being seen or read"
                    ),
                    format!("remove `{a}`: Lingot shows the message only when the form failed on its field"),
                );
            }
            if t.self_closing {
                return self.fail(
                    "E0518",
                    sp,
                    "an empty `ui=\"error\"` element",
                    "write the message inside the element: `<small ui=\"error\">...</small>`",
                );
            }
            if self.error_zone.is_some() {
                return self.fail(
                    "E0518",
                    sp,
                    "`ui=\"error\"` inside another `ui=\"error\"` element",
                    "close the first message before the next field",
                );
            }
            let safe = |s: &str| -> String {
                s.chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect()
            };
            let id = format!("{}-{}-error", safe(&self.forms[form].action), safe(&field));
            tail.push_str(&format!(" id=\"{id}\""));
            let hidden = self.forms[form].enhanced.then(|| id.clone());
            self.controls[k].described = Some(id);
            self.error_zone = Some(ErrorZone {
                hidden,
                element: name.to_string(),
                open: 1,
                start: t.entry_len,
                depth: self.depth,
                cond: error_field_is(&field, sp),
                span: sp,
            });
        }
        let base = parts.clone();
        let with_tail = |tail: &str, extra: &str, more: &str| -> Vec<TNode> {
            let mut p = base.clone();
            let mut tail = tail.to_string();
            tail.push_str(more);
            p.insert(end, TNode::Text(tail));
            match t.class_at {
                Some(i) => p.insert(i + 1, TNode::Text(format!("{classes}{extra} "))),
                None => p.insert(end, TNode::Text(format!(" class=\"{classes}{extra}\""))),
            }
            p
        };
        let with = |extra: &str, more: &str| with_tail(&tail, extra, more);
        *parts = with("", "");
        // Une icône nommée par une seule donnée : vide, elle redevient
        // décorative au lieu d'une image sans nom (rapport n° 47, B6).
        if e.svg.is_some()
            && t.labelledby.is_none()
            && let Some(path) = &t.aria_label_path
        {
            let quiet = tail.replace(" role=\"img\"", " aria-hidden=\"true\"");
            let cond = TExpr::Not(Box::new(TExpr::Path(path.clone(), sp)));
            return Ok(Some((with_tail(&quiet, "", ""), cond, false)));
        }
        if !e.control {
            return Ok(None);
        }
        let field = match (self.open_form, t.field) {
            (Some(f), Some(n)) => Some((f, n)),
            _ => None,
        };
        let k = self.controls.len();
        self.controls.push(Control {
            span: sp,
            id: t.id,
            in_label: self.label_stack.last().map(|l| l.0),
            aria_label: t.aria_label,
            labelledby: t.labelledby,
            field: field.clone(),
            described: None,
            component: e.component,
        });
        if self.open_form.is_some() {
            self.last_control = Some(k);
            self.plain_field = None;
        }
        let Some((f, field)) = field else {
            return Ok(None);
        };
        self.forms[f].keyed = true;
        let mark = format!(" aria-invalid=\"true\"{DESCRIBED_MARK}{k}{DESCRIBED_MARK}");
        Ok(Some((with(" ui-invalid", &mark), error_field_is(&field, sp), true)))
    }

    /// Ouverture d'un élément des listes de la tranche 3 : un tableau, un
    /// en-tête triable, une pagination, un de ses liens, un fil d'Ariane ou
    /// des étapes. Rend la forme à émettre quand Lingot réécrit la balise.
    #[allow(clippy::too_many_arguments)]
    fn list_open(
        &mut self,
        ui: Option<(&lingot_ui::components::Expanded, Span)>,
        name: &str,
        seen: &[String],
        rel: Option<&str>,
        void: bool,
        at: Span,
    ) -> TResult<Option<ListTag>> {
        // Rapport n° 48 : rien d'interactif dans un en-tête triable (son
        // texte est déjà un lien) ni dans une pagination (des liens) ; aucun
        // élément dans un squelette (`aria-hidden` : rien de focalisable).
        // Rapport n° 49, B2 : le contenu interactif de HTML, et tout élément
        // qui prend le focus (`tabindex`), s'édite ou porte un rôle.
        let interactive = matches!(
            name,
            "a" | "button"
                | "input"
                | "select"
                | "textarea"
                | "details"
                | "summary"
                | "label"
                | "iframe"
                | "object"
                | "embed"
                | "audio"
                | "video"
        );
        let by_attr = seen
            .iter()
            .find(|a| matches!(a.as_str(), "tabindex" | "contenteditable" | "role"));
        let what = match by_attr {
            Some(a) if !interactive => format!("a `<{name}>` with `{a}`"),
            _ => format!("a `<{name}>`"),
        };
        let interactive = interactive || by_attr.is_some();
        if interactive && self.sort_th.is_some() {
            return self.fail(
                "E0517",
                at,
                format!("{what} inside a sortable header"),
                "write only the name of the column in `<th ui=\"sort ...\">`: Lingot makes it the link that sorts, and a link cannot hold another control",
            );
        }
        if self.pager.is_some() && name == "a" && seen.iter().any(|a| a == "hidden" || a == "aria-hidden") {
            return self.fail(
                "E0517",
                at,
                "a link of a paginator with `hidden` or `aria-hidden`",
                "remove it: the link would take the focus without being seen or announced; Lingot already disables a link when there is no such page",
            );
        }
        if interactive && name != "a" && self.pager.is_some() {
            return self.fail(
                "E0517",
                at,
                format!("{what} in a paginator"),
                "a paginator holds links only, `<a rel=\"first\">` and `<a rel=\"next\">`; a page size is chosen by a `<select name=\"limit\">` in the filter form of the page",
            );
        }
        if self.skeleton.is_some() {
            return self.fail(
                "E0517",
                at,
                format!("a `<{name}>` inside a skeleton"),
                "leave the skeleton empty, `<div ui=\"skeleton text\"></div>`: it is hidden from screen readers, and what it holds could still take the focus",
            );
        }
        if ui.is_some_and(|(e, _)| e.component == "skeleton") && !void {
            self.skeleton = Some(name.to_string());
        }
        // Un lien d'une pagination : `rel="first"`, `rel="prev"` ou
        // `rel="next"`.
        if name == "a"
            && let Some((li, nest, first, next, _, depth, prev)) = self.pager
            && nest == 0
        {
            // Rapport n° 48, M5 : les liens sont toujours écrits ; Lingot
            // les désactive lui-même.
            if depth != self.depth {
                return self.fail(
                    "E0517",
                    at,
                    "a link of a paginator inside `{{#if}}` or `{{#each}}`",
                    "write `<a rel=\"first\">`, `<a rel=\"prev\">` and `<a rel=\"next\">` once each, directly in the paginator: Lingot disables a link when there is no such page",
                );
            }
            let link = match rel {
                Some("first") if !first => ListLink::First,
                Some("prev") if !prev => ListLink::Prev,
                Some("next") if !next => ListLink::Next,
                Some(r @ ("first" | "prev" | "next")) => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("two `<a rel=\"{r}\">` in a paginator"),
                        "keep one link of each kind: `rel=\"first\"`, `rel=\"prev\"` and `rel=\"next\"`",
                    );
                }
                Some("previous") => {
                    return self.fail(
                        "E0517",
                        at,
                        "`rel=\"previous\"` on a link of a paginator",
                        "write `rel=\"prev\"`, the name HTML gives to the link to the previous page",
                    );
                }
                _ => {
                    return self.fail(
                        "E0517",
                        at,
                        "a link of a paginator without `rel=\"first\"`, `rel=\"prev\"` or `rel=\"next\"`",
                        "a paginator holds `<a rel=\"first\">First</a>`, `<a rel=\"prev\">Previous</a>` and `<a rel=\"next\">Next</a>` (the first two are optional): Lingot writes their address",
                    );
                }
            };
            if let Some(a) = ["href", "aria-disabled", "role"]
                .iter()
                .find(|a| seen.iter().any(|s| s == *a))
            {
                return self.fail(
                    "E0517",
                    at,
                    format!("`{a}` on a link of a paginator: Lingot sets it"),
                    "remove it: Lingot writes the address of the page, keeping the query of the page (filters, sort, page size), or disables the link when there is no such page",
                );
            }
            // Rapport n° 48, B5 : le lien reste dans le parcours au clavier
            // et dans l'onglet.
            if let Some(a) = ["tabindex", "target"].iter().find(|a| seen.iter().any(|s| s == *a)) {
                return self.fail(
                    "E0517",
                    at,
                    format!("`{a}` on a link of a paginator"),
                    "remove it: a link to the next page is reached by the keyboard and opens in the same tab",
                );
            }
            if let Some(pg) = &mut self.pager {
                match link {
                    ListLink::First => pg.2 = true,
                    ListLink::Prev => pg.6 = true,
                    _ => pg.3 = true,
                }
            }
            return Ok(Some(ListTag::PageLink(li, link)));
        }
        let Some((e, sp)) = ui else {
            return Ok(None);
        };
        match e.component {
            "datatable" => {
                if void {
                    return self.fail(
                        "E0517",
                        sp,
                        "an empty `ui=\"datatable\"`",
                        "write the table with its `<thead>` and `<tbody>`",
                    );
                }
                let li = self.lists.len();
                self.lists.push(ListUse {
                    load: None,
                    pager: false,
                    keys: Vec::new(),
                    span: sp,
                });
                if e.classes.contains(&"ui-datatable-editable") {
                    if self.edit_table.is_some() {
                        return self.fail(
                            "E0517",
                            sp,
                            "an editable `ui=\"datatable\"` inside another",
                            "write the editable tables one after the other: each cell of the outer one would hold a whole table",
                        );
                    }
                    self.edit_table = Some((self.tables.len(), 0, sp));
                }
                self.tables.push((li, 0, self.depth, self.each_depth));
                Ok(Some(ListTag::Table))
            }
            "sort" => {
                let Some(&(li, _, _, each)) = self.tables.last() else {
                    return self.fail(
                        "E0517",
                        sp,
                        // Rapport n° 48, B7 : une inclusion est jugée seule ;
                        // le message le dit au lieu de nier la table.
                        "a sortable header outside a `ui=\"datatable\"` table of the same template",
                        "put `<th ui=\"sort <column>\">` in the `<thead>` of a `<table ui=\"datatable\">` whose rows come from `{{#each <load>.rows as row}}`, in the same template: a sortable header cannot sit in an inclusion (`{{> name}}`), the rest of the header can",
                    );
                };
                if each != self.each_depth {
                    return self.fail(
                        "E0517",
                        sp,
                        "a sortable header inside `{{#each}}`",
                        "write each sortable header once, in the `<thead>`, outside `{{#each}}`: `<th ui=\"sort name\">Name</th>`",
                    );
                }
                if self.sort_th.is_some() {
                    return self.fail(
                        "E0517",
                        sp,
                        "a sortable header inside another",
                        "close the first `<th>` before the next",
                    );
                }
                let key = e.arg.clone().unwrap_or_default();
                if self.lists[li].keys.iter().any(|k| k.0 == key) {
                    return self.fail(
                        "E0517",
                        sp,
                        format!("two headers sort by `{key}`"),
                        "keep one sortable header per column",
                    );
                }
                self.lists[li].keys.push((key.clone(), sp));
                Ok(Some(ListTag::Sort(li, key, sp)))
            }
            "paginator" => {
                if self.pager.is_some() {
                    return self.fail(
                        "E0517",
                        sp,
                        "a paginator inside another",
                        "close the first `<nav>` before the next",
                    );
                }
                if void {
                    return self.fail(
                        "E0517",
                        sp,
                        "an empty paginator",
                        "write its links inside: `<nav ui=\"paginator notes\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>`",
                    );
                }
                let li = self.lists.len();
                self.lists.push(ListUse {
                    load: e.arg.clone(),
                    pager: true,
                    keys: Vec::new(),
                    span: sp,
                });
                self.pager = Some((li, 0, false, false, sp, self.depth, false));
                Ok(None)
            }
            "empty" if name == "td" && !void => {
                self.empty_cells.push((0, self.depth));
                Ok(Some(ListTag::EmptyCell))
            }
            "breadcrumb" | "steps" | "sidenav" if !void => {
                self.currents.push(Current {
                    comp: e.component,
                    elem: name.to_string(),
                    nest: 0,
                    seen: false,
                    span: sp,
                    depth: self.depth,
                    ol: false,
                    links: 0,
                    hrefs: Vec::new(),
                    dyn_hrefs: Vec::new(),
                    at: usize::MAX,
                });
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// Émet une balise réécrite par une liste : l'enveloppe d'un tableau,
    /// l'en-tête triable et son lien, un lien de pagination.
    fn list_emit(&mut self, kind: ListTag, tag: Vec<TNode>, out: &mut Vec<TNode>) {
        let close = |extra: &str| {
            let mut t = tag.clone();
            t.push(TNode::Text(format!("{extra}>")));
            t
        };
        match kind {
            ListTag::EmptyCell => {
                if let Some(u) = self.ui.last_mut() {
                    u.classes.push("ui-empty-box");
                }
                out.extend(merge_text(close("")));
                out.push(TNode::Text("<div class=\"ui-empty-box\">".into()));
            }
            ListTag::Table => {
                if let Some(u) = self.ui.last_mut() {
                    u.classes.push("ui-datatable-wrap");
                }
                out.push(TNode::Text("<div class=\"ui-datatable-wrap\">".into()));
                out.extend(merge_text(close("")));
            }
            ListTag::Sort(li, key, sp) => {
                if let Some(u) = self.ui.last_mut() {
                    u.classes
                        .extend(["ui-datatable-sort", "ui-icon", "ui-datatable-sort-icon"]);
                }
                let link = |to: String| {
                    vec![
                        TNode::Text("<a class=\"ui-datatable-sort\" href=\"".into()),
                        TNode::ListHref {
                            list: li,
                            link: ListLink::Sort(to),
                        },
                        TNode::Text("\">".into()),
                    ]
                };
                let variant = |aria: &str, to: String| {
                    let mut v = close(aria);
                    v.extend(link(to));
                    merge_text(v)
                };
                let desc = format!("-{key}");
                out.push(TNode::ListIf {
                    list: li,
                    test: ListTest::Sorted(key.clone()),
                    then: variant(" aria-sort=\"ascending\"", desc.clone()),
                    els: vec![TNode::ListIf {
                        list: li,
                        test: ListTest::Sorted(desc.clone()),
                        then: variant(" aria-sort=\"descending\"", key.clone()),
                        els: variant("", key.clone()),
                    }],
                });
                self.sort_th = Some((li, key, self.depth, out.len(), sp));
            }
            ListTag::PageLink(li, link) => {
                let test = match link {
                    ListLink::First => ListTest::NotFirst,
                    ListLink::Prev => ListTest::HasPrev,
                    _ => ListTest::HasNext,
                };
                let mut then = tag.clone();
                then.push(TNode::Text(" href=\"".into()));
                then.push(TNode::ListHref { list: li, link });
                then.push(TNode::Text("\">".into()));
                out.push(TNode::ListIf {
                    list: li,
                    test,
                    then: merge_text(then),
                    els: merge_text(close(" role=\"link\" aria-disabled=\"true\"")),
                });
            }
        }
    }

    /// Une balise fermante pour les listes de la tranche 3 : rend le texte
    /// à écrire après elle (`</div>` du tableau), ou écrit avant elle
    /// l'icône et la fin du lien d'un en-tête triable.
    fn list_close(&mut self, name: &str, at: Span, out: &mut Vec<TNode>) -> TResult<Option<String>> {
        if self.skeleton.as_deref() == Some(name) {
            self.skeleton = None;
        }
        if name == "td"
            && let Some(c) = self.empty_cells.last_mut()
        {
            if c.0 > 0 {
                c.0 -= 1;
            } else {
                let (_, depth) = self.empty_cells.pop().unwrap_or_default();
                if depth != self.depth {
                    return self.fail(
                        "E0517",
                        at,
                        "`</td>` closes a `ui=\"empty\"` cell in another block",
                        "open and close the `<td ui=\"empty\">` in the same block",
                    );
                }
                out.push(TNode::Text("</div>".into()));
            }
        }
        if name == "th"
            && let Some((li, key, depth, start, sp)) = self.sort_th.take()
        {
            if depth != self.depth {
                return self.fail(
                    "E0517",
                    at,
                    "`</th>` closes a sortable header in another block",
                    "open and close the `<th ui=\"sort ...\">` in the same block",
                );
            }
            if !out.get(start..).is_some_and(has_fixed_text) {
                return self.fail(
                    "E0518",
                    sp,
                    format!("the sortable header `{key}` has no text"),
                    "write the name of the column inside the `<th>`: it names the link that sorts",
                );
            }
            let icon = |n: &str| -> String {
                match lingot_ui::icons::get(n) {
                    Some(i) => {
                        let (attrs, inner) = lingot_ui::icons::render(i, lingot_ui::icons::Look::default());
                        let a: String = attrs.iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
                        format!("<svg class=\"ui-icon ui-datatable-sort-icon\"{a} aria-hidden=\"true\">{inner}</svg>")
                    }
                    None => String::new(),
                }
            };
            out.push(TNode::ListIf {
                list: li,
                test: ListTest::Sorted(key.clone()),
                then: vec![TNode::Text(icon("sort-amount-up-alt"))],
                els: vec![TNode::ListIf {
                    list: li,
                    test: ListTest::Sorted(format!("-{key}")),
                    then: vec![TNode::Text(icon("sort-amount-down"))],
                    els: vec![TNode::Text(icon("sort-alt"))],
                }],
            });
            out.push(TNode::Text("</a>".into()));
            return Ok(None);
        }
        if name == "table"
            && let Some(t) = self.tables.last_mut()
        {
            if t.1 > 0 {
                t.1 -= 1;
                return Ok(None);
            }
            let (li, _, depth, _) = self.tables.pop().unwrap_or_default();
            if let Some((at_rank, cells, sp)) = self.edit_table
                && at_rank == self.tables.len()
            {
                self.edit_table = None;
                let included = self.edit_table_include.take();
                if cells == 0
                    && let Some(inc) = included
                {
                    return self.fail(
                        "E0517",
                        sp,
                        format!("an editable `ui=\"datatable\"` whose cells come from `{{{{> {inc}}}}}`"),
                        format!(
                            "write the rows and their `<td><form ui=\"form\" ...>` in this template, around `{{{{#each}}}}`, or move the whole table into `_{inc}.html`: Lingot checks the cells of a grid where the table is written, not across an inclusion"
                        ),
                    );
                }
                if cells == 0 {
                    return self.fail(
                        "E0517",
                        sp,
                        "an editable `ui=\"datatable\"` without an editable cell",
                        "make a column editable with a form in its cell, `<td><form ui=\"form\" lingot-action=\"rename_note\" ...><input type=\"hidden\" name=\"id\" value=\"{{n.id}}\"><input ui=\"input\" name=\"title\" value=\"{{n.title}}\" aria-label=\"Title\"><button ui=\"button\">Save</button></form></td>`, or remove `editable`",
                    );
                }
            }
            if depth != self.depth {
                return self.fail(
                    "E0517",
                    at,
                    "`</table>` closes a `ui=\"datatable\"` in another block",
                    "open and close the table in the same block; put `{{#each}}` around its rows, inside `<tbody>`",
                );
            }
            if !self.lists[li].keys.is_empty() && self.lists[li].load.is_none() {
                let sp = self.lists[li].span;
                return self.fail(
                    "E0517",
                    sp,
                    "a sortable `ui=\"datatable\"` shows no load",
                    "write its rows with `{{#each <load>.rows as row}}` inside the table: the sortable headers sort that load",
                );
            }
            return Ok(Some("</div>".into()));
        }
        if name == "nav"
            && let Some(pg) = &mut self.pager
        {
            if pg.1 > 0 {
                pg.1 -= 1;
                return Ok(None);
            }
            let (_, _, _, next, sp, _, _) = *pg;
            self.pager = None;
            if !next {
                return self.fail(
                    "E0517",
                    sp,
                    "a paginator without `<a rel=\"next\">`",
                    "write the link to the next page inside it, `<a rel=\"next\">Next</a>` (and `<a rel=\"first\">First</a>` to go back): Lingot writes their address",
                );
            }
            return Ok(None);
        }
        if let Some(c) = self.currents.last_mut()
            && c.elem == name
        {
            if c.nest > 0 {
                c.nest -= 1;
                return Ok(None);
            }
            let Some(Current {
                comp,
                seen,
                span: sp,
                ol,
                links,
                hrefs,
                dyn_hrefs,
                at: opened,
                depth,
                ..
            }) = self.currents.pop()
            else {
                return Ok(None);
            };
            // Tranche 6 : une étape courante écrite l'emporte ; les liens
            // des autres étapes ne sont pas marqués.
            if comp == "steps" && seen && links > 0 && depth == self.depth && opened <= out.len() {
                strip_step_marks(&mut out[opened..]);
            }
            // Rapport n° 64, M3 et m22 : des étapes que Lingot marque ont
            // une étape courante sur chacune de leurs pages, et une seule.
            if comp == "steps" && !seen && links > 0 {
                const OWN: &str = "or mark the current step yourself, `<li aria-current=\"step\">`";
                let local = |h: &str| h.starts_with('/') && !h.starts_with("//");
                let page = |h: &str| h.split('#').next().unwrap_or("").to_string();
                // Rapport n° 65, n8 : deux écritures d'une même adresse
                // (ordre des paramètres, `%20` et `+`, `%61` et `a`, `&`
                // final) sont une adresse.
                let lit: Vec<(&String, String)> = hrefs
                    .iter()
                    .flatten()
                    .filter(|h| local(h))
                    .map(|h| (h, step_address(h)))
                    .collect();
                let twice = lit
                    .iter()
                    .enumerate()
                    .find_map(|(i, (h, k))| lit[..i].iter().any(|(_, o)| o == k).then(|| page(h)))
                    .or_else(|| {
                        let d = &dyn_hrefs;
                        d.iter()
                            .enumerate()
                            .find_map(|(i, h)| d[..i].contains(h).then(|| h.clone()))
                    });
                // Rapport n° 65, N1 : des étapes à venir sans lien sont
                // admises ; seul ce qui ne peut marquer aucune étape est
                // refusé.
                let fault = if hrefs.iter().all(|h| h.as_deref().is_some_and(|h| !local(h))) {
                    Some((
                        "no step links to a page of the application".to_string(),
                        format!(
                            "Lingot marks the step whose link is the page served, `<li><a href=\"/cart\">Cart</a></li>`: link at least the steps of this application by their path; {OWN}"
                        ),
                    ))
                } else {
                    twice.map(|h| {
                        (
                            format!("two steps link to `{}`", lingot_ui::shown(&h)),
                            format!("give each step its own address, by its path (`/cart`, `/pay`) or by a parameter (`/order?step=1`, `/order?step=2`): Lingot marks one current step, the first whose address is the one served; {OWN}"),
                        )
                    })
                };
                if let Some((msg, fix)) = fault {
                    return self.fail("E0517", sp, msg, fix);
                }
                out.push(TNode::StepsAt { span: sp });
                out.push(TNode::StepsEnd);
            }
            if comp == "breadcrumb" && !ol {
                return self.fail(
                    "E0517",
                    sp,
                    "a breadcrumb without an `<ol>`",
                    "write its items in an `<ol>`: `<nav ui=\"breadcrumb\" aria-label=\"Breadcrumb\"><ol><li><a href=\"/\">Home</a></li><li><span aria-current=\"page\">Settings</span></li></ol></nav>`",
                );
            }
            // Tranche 6 : des étapes faites de liens sont marquées par Lingot.
            if !seen && comp != "sidenav" && !(comp == "steps" && links > 0) {
                let (what, fix) = if comp == "steps" {
                    (
                        "steps without a current step",
                        "mark the current step, `<li aria-current=\"step\">`: the steps before it show as done, and a screen reader says which one is current; when each step is a link to its page (`<li><a href=\"/cart\">Cart</a></li>`), Lingot marks the one of the page served",
                    )
                } else {
                    (
                        "a breadcrumb without the current page",
                        "end it with the current page marked, `<li><span aria-current=\"page\">Settings</span></li>` (or `<a ... aria-current=\"page\">`)",
                    )
                };
                return self.fail("E0517", sp, what, fix);
            }
        }
        Ok(None)
    }

    /// Un texte (ou ce qui en tient lieu) dans le `<button>` ou le `<a>`
    /// ouvert : il le nomme, sauf sous un élément caché (rapport n° 47, B6).
    fn mark_text(&mut self) {
        for e in &mut self.id_open {
            e.3 = true;
        }
        let open = self.open_elems.len();
        for b in &mut self.boxes {
            b.content = true;
            b.stray |= b.level == open;
            // Un texte avant le `<time>` d'un événement : il n'est plus en tête.
            if b.comp == "timeline" && b.level + 1 == open {
                b.li_children += 1;
            }
        }
        if let Some(i) = self.interactive.last_mut() {
            if i.mute.is_some() {
                return;
            }
            i.text = true;
            if i.quiet == 0 {
                i.shown = true;
            }
        }
    }

    /// Le drapeau « nommé par un texte » du bouton de rang `k - 1`, remis à
    /// faux : un bloc le juge à sa fermeture.
    fn take_text(&mut self, k: usize) -> Option<bool> {
        let i = self.interactive.get_mut(k.checked_sub(1)?)?;
        Some(std::mem::replace(&mut i.text, false))
    }

    /// Un bloc (`<div>`, `<p>`, `<ul>`...) ne peut pas aller ici : ce qui
    /// l'entoure, pour le message. Jugé pour `{{markdown}}` et pour une
    /// inclusion (rapport n° 57, M2).
    fn no_block_here(&self) -> Option<String> {
        if self.in_head || self.in_head_block {
            return Some("`<head>`".into());
        }
        if self.field.is_some() {
            return Some("`<title>`, `<textarea>` or `<option>`".into());
        }
        if self.inline_open > 0 {
            return Some(
                "an element that holds only text (`<p>`, `<a>`, `<code>`, `<span>`, `<button>`, a heading...)".into(),
            );
        }
        if let Some(e) = self
            .open_elems
            .iter()
            .rev()
            .find(|e| NO_BLOCK_INSIDE.contains(&e.as_str()))
        {
            return Some(format!("`<{e}>`, whose content is not rendered as a page"));
        }
        let last = self.open_elems.last()?;
        (!BLOCK_PARENTS.contains(&last.as_str())).then(|| match last.as_str() {
            "table" | "thead" | "tbody" | "tfoot" | "tr" | "colgroup" => {
                format!("`<{last}>`, whose blocks go inside a `<td>`")
            }
            "ul" | "ol" | "menu" => format!("`<{last}>`, whose blocks go inside a `<li>`"),
            "dl" => "`<dl>`, whose blocks go inside a `<dd>`".to_string(),
            _ => format!(
                "`<{last}>`, which holds no block (a block goes directly in `<div>`, `<section>`, `<article>`, `<main>`, `<li>`, `<td>`, `<dd>`, `<blockquote>`, `<details>`...)"
            ),
        })
    }

    /// Le composant ouvert dont la structure est jugée dans ce gabarit, et
    /// ce qui en est jugé (rapport n° 49, M5).
    fn include_host(&self) -> Option<(&'static str, &'static str)> {
        if self.skeleton.is_some() {
            Some(("skeleton", "that a skeleton is empty"))
        } else if self.sort_th.is_some() {
            Some(("sort", "the fixed text of a sortable header"))
        } else if self.pager.is_some() {
            Some(("paginator", "its links (`first`, `prev`, `next`, each once)"))
        } else if let Some(c) = self.currents.last() {
            Some(match c.comp {
                "steps" => ("steps", "its one current step"),
                "sidenav" => ("sidenav", "its one current page"),
                _ => ("breadcrumb", "its one current page, last of the list"),
            })
        } else if self.tabs.last().is_some_and(|t| t.open == 0) {
            Some(("tabs", "its `<details>` panels"))
        } else {
            None
        }
    }

    /// Rapport n° 49, B3 : un squelette est vide, sans texte ni sortie.
    fn in_skeleton(&mut self, at: Span) -> TResult<()> {
        if self.skeleton.is_some() {
            return self.fail(
                "E0517",
                at,
                "text inside a skeleton",
                "leave the skeleton empty, `<div ui=\"skeleton text\"></div>`: it is hidden from screen readers; write the text where the content will be, or announce the loading elsewhere",
            );
        }
        Ok(())
    }

    /// Un texte directement dans `ui="tabs"`, entre ses `<details>` : refusé.
    fn loose_in_tabs(&mut self, at: Span) -> TResult<()> {
        if self.tabs.last().is_some_and(|t| t.open == 0) {
            let nav = self.tabs.last().is_some_and(|t| t.nav);
            return self.fail(
                "E0517",
                at,
                "text directly inside `ui=\"tabs\"`",
                if nav {
                    "a `<nav ui=\"tabs\">` holds only links: put the text inside an `<a>`"
                } else {
                    "a `<div ui=\"tabs\">` holds only `<details name=\"...\">`: put the text in the `<summary>` (the tab) or after it (the panel)"
                },
            );
        }
        Ok(())
    }

    /// Un enfant direct de `ui="tabs"` (rapport n° 47, M7) : un `<details>`
    /// au `name` de ses voisins, ou un lien dans un `<nav>`.
    fn tab_child(&mut self, name: &str, details_name: Option<String>, seen: &[String], at: Span) -> TResult<()> {
        let Some(t) = self.tabs.last_mut() else {
            return Ok(());
        };
        if t.nav {
            if name != "a" {
                return self.fail(
                    "E0517",
                    at,
                    format!("`<{name}>` in a `<nav ui=\"tabs\">`"),
                    "a `<nav ui=\"tabs\">` holds only links, one per page: `<a href=\"/settings\" aria-current=\"page\">Profile</a>`",
                );
            }
            t.count += 1;
            t.current |= seen.iter().any(|a| a == "aria-current");
            return Ok(());
        }
        if name != "details" {
            return self.fail(
                "E0517",
                at,
                format!("`<{name}>` in a `<div ui=\"tabs\">`"),
                "a `<div ui=\"tabs\">` holds only `<details name=\"...\">`, one per tab: `<details name=\"plan\" open><summary>Personal</summary><p>...</p></details>`",
            );
        }
        let Some(n) = details_name.filter(|n| !n.is_empty()) else {
            return self.fail(
                "E0517",
                at,
                "a tab `<details>` without `name`",
                "give every `<details>` of the tabs the same `name` (`<details name=\"plan\">`): the browser then keeps one panel open",
            );
        };
        match &t.name {
            Some(first) if *first != n => {
                let first = first.clone();
                return self.fail(
                    "E0517",
                    at,
                    format!("tabs with two names, `{first}` and `{n}`"),
                    format!("give every `<details>` of these tabs the same `name=\"{first}\"`: with two names, two panels open"),
                );
            }
            Some(_) => {}
            None => t.name = Some(n),
        }
        t.count += 1;
        if seen.iter().any(|a| a == "open") {
            t.opened += 1;
        }
        Ok(())
    }

    /// Fin de `ui="tabs"` : au moins un onglet, seize au plus, un seul
    /// ouvert ; un `<nav>` marque la page courante.
    fn tabs_done(&mut self, t: &Tabs) -> TResult<()> {
        let fault = if t.nav {
            if t.count == 0 {
                Some((
                    "a `<nav ui=\"tabs\">` without links",
                    "write one `<a href>` per page, and `aria-current=\"page\"` on the current one",
                ))
            } else {
                // Banc n° 1 : sans `aria-current` écrit, Lingot marque le
                // lien dont le `href` est le chemin de la page.
                None
            }
        } else if t.count == 0 {
            Some((
                "a `<div ui=\"tabs\">` without `<details>`",
                "write one `<details name=\"...\">` per tab: its `<summary>` is the tab, the rest its panel",
            ))
        } else if t.count > 16 {
            Some((
                "more than 16 tabs",
                "group the panels, or use links (`<nav ui=\"tabs\">`) or an accordion: a tab bar holds 16 tabs at most",
            ))
        } else if t.opened == 0 {
            Some((
                "no tab is open",
                "write `open` on the `<details>` shown first: `<details name=\"plan\" open>`",
            ))
        } else if t.opened > 1 {
            Some((
                "two tabs are open",
                "keep `open` on one `<details>`: a tab bar shows one panel",
            ))
        } else {
            None
        };
        if let Some((msg, fix)) = fault {
            return self.fail("E0517", t.span, msg, fix);
        }
        Ok(())
    }

    /// Interface riche, tranche 1 (9 décembre 2026) : un `<form ui="form">`
    /// appelle une action, vit hors d'une zone `lingot-live` (réécrite, elle
    /// perdrait la saisie), et porte ses textes : celui d'un envoi qui n'a
    /// pas pu partir, d'un refus définitif, d'une session expirée, et, avec
    /// `autosave`, ceux de l'indicateur et de la copie gardée après un
    /// conflit ; ceux d'une ligne disparue et d'un corps trop gros sont
    /// facultatifs. Jamais un texte écrit dans Lingot : ils sont dans la
    /// langue de la page. Une inclusion dans une zone se juge dans le
    /// vérificateur (`ui::filters_in_live_zones`).
    fn form_rules(
        &mut self,
        e: &lingot_ui::components::Expanded,
        sp: Span,
        action: bool,
        texts: &[(String, bool)],
    ) -> TResult<()> {
        if !action {
            return self.fail(
                "E0517",
                sp,
                "a `ui=\"form\"` without `lingot-action`",
                "write it on a form that calls an action, `<form ui=\"form\" lingot-action=\"save_note\" data-form-offline=\"...\" data-form-failed=\"...\" data-form-expired=\"...\">`: Lingot sends it without reloading the page; a search form (`method=\"get\"`) has no component",
            );
        }
        self.form_due = Some((sp, None));
        let autosave = e.classes.contains(&"ui-form-autosave");
        // Rapport n° 54, M2 : un refus définitif (5xx, refus inattendu) et
        // une session expirée ont leur texte, distinct de « hors ligne ».
        let wanted: &[(&str, &str)] = if autosave {
            &[
                ("data-form-offline", "Not saved: you seem to be offline."),
                (
                    "data-form-failed",
                    "Not saved: the server refused it. Copy your text, then reload the page.",
                ),
                (
                    "data-form-expired",
                    "Your session has expired. Copy your text, then reload the page or sign in again.",
                ),
                ("data-form-saving", "Saving…"),
                ("data-form-saved", "Saved"),
                (
                    "data-form-conflict",
                    "Changed elsewhere: reload the page to see the latest version.",
                ),
                ("data-form-kept", "Your text, not saved:"),
            ]
        } else {
            &[
                ("data-form-offline", "Not sent: you seem to be offline. Try again."),
                (
                    "data-form-failed",
                    "Not sent: the server refused it. Copy your text, then reload the page.",
                ),
                (
                    "data-form-expired",
                    "Your session has expired. Copy your text, then reload the page or sign in again.",
                ),
            ]
        };
        for (attr, example) in wanted {
            match texts.iter().find(|t| t.0 == *attr) {
                Some((_, true)) => {}
                Some((_, false)) => {
                    return self.fail(
                        "E0518",
                        sp,
                        format!("`{attr}` is empty"),
                        format!("write the text, in the language of the page: `{attr}=\"{example}\"` (or a message, `{attr}=\"{{{{t '...'}}}}\"`)"),
                    );
                }
                None => {
                    let msg = format!(
                        "a `<form ui=\"{}\">` without `{attr}`",
                        if autosave { "form autosave" } else { "form" }
                    );
                    let fix = format!(
                        "add the text the page shows and announces, in its language: `{attr}=\"{example}\"` (or a message, `{attr}=\"{{{{t '...'}}}}\"`); only a form with nothing to fill (hidden fields and buttons) needs no text"
                    );
                    if autosave {
                        return self.fail("E0518", sp, msg, fix);
                    }
                    // Sans champ à remplir, rien à perdre : jugé à la
                    // fermeture du formulaire.
                    if let Some(due) = &mut self.form_due
                        && due.1.is_none()
                    {
                        due.1 = Some((msg, fix));
                    }
                }
            }
        }
        // Facultatifs : le module retombe sur `data-form-failed` ; écrits,
        // ils ne sont pas vides. `data-form-kept` et `data-form-conflict`
        // sont admis sans `autosave` : le vérificateur les exige quand
        // l'action vérifie une version, et les refuse sinon (rapport n° 56,
        // M3).
        let optional: &[(&str, &str)] = &[
            (
                "data-form-gone",
                "This row no longer exists. Copy your text if you need it.",
            ),
            ("data-form-too-large", "Too long to be saved. Shorten the text."),
            ("data-form-kept", "Your text, not saved:"),
            ("data-form-conflict", "Changed elsewhere: the latest version is shown."),
        ];
        for (attr, example) in optional {
            if texts.iter().any(|t| t.0 == *attr && !t.1) {
                return self.fail(
                    "E0518",
                    sp,
                    format!("`{attr}` is empty"),
                    format!("write the text, in the language of the page: `{attr}=\"{example}\"` (or a message, `{attr}=\"{{{{t '...'}}}}\"`), or remove the attribute"),
                );
            }
        }
        if !autosave
            && let Some((attr, _)) = texts
                .iter()
                .find(|t| matches!(t.0.as_str(), "data-form-saving" | "data-form-saved"))
        {
            return self.fail(
                "E0517",
                sp,
                format!("`{attr}` on a form without `autosave`"),
                "the texts of the saving indicator belong to `ui=\"form autosave\"`: add `autosave`, or remove the attribute",
            );
        }
        Ok(())
    }

    /// Règles d'un composant posé sur un élément (rapport n° 47) : les
    /// attributs que Lingot pose (`role`, `aria-live`, `popover`, `open`),
    /// la liste filtrée (pas dans une zone `lingot-live`, ni `multiple`),
    /// la notification `sticky` (un `<dialog>` qui se ferme), le nom d'un
    /// `<nav ui="tabs">`.
    fn component_rules(
        &mut self,
        e: &lingot_ui::components::Expanded,
        sp: Span,
        element: &str,
        seen: &[String],
        id: Option<&str>,
        named: bool,
    ) -> TResult<()> {
        let has = |a: &str| seen.iter().any(|s| s == a);
        let sets_role = e.attrs.iter().any(|a| a.0 == "role");
        let own = [
            ("role", sets_role),
            ("aria-live", matches!(e.component, "toast" | "message")),
            ("popover", e.attrs.iter().any(|a| a.0 == "popover")),
            ("open", matches!(e.component, "dialog" | "drawer")),
        ];
        if let Some((a, _)) = own.iter().find(|(a, on)| *on && has(a)) {
            return self.fail(
                "E0517",
                sp,
                format!("`{a}` on a `ui=\"{}\"` element: Lingot sets it", e.component),
                match *a {
                    "open" => "remove `open`: a dialog opens modal, from a button `commandfor=\"...\" command=\"show-modal\"`; for a message shown with the page, use `ui=\"message\"` or `ui=\"toast\"`".to_string(),
                    "popover" => "remove `popover`: Lingot makes the element a light-dismiss popover (`popover=\"auto\"`), closed by Escape or a click elsewhere".to_string(),
                    _ if matches!(e.component, "toast" | "message") => format!(
                        "remove `{a}`: the component sets the role and the announcement that fit it (`ui=\"toast error\"` and `ui=\"message warn\"` are alerts, the others are status)"
                    ),
                    // Rapport n° 60, m20 : la correction nomme le composant.
                    _ => format!(
                        "remove `{a}`: Lingot writes the role of a `ui=\"{}\"` (`{}`)",
                        e.component,
                        e.attrs.iter().find(|x| x.0 == "role").map_or("", |x| x.1)
                    ),
                },
            );
        }
        if e.classes.contains(&"ui-select-filter") {
            if has("multiple") || has("size") {
                return self.fail(
                    "E0517",
                    sp,
                    "`select filter` on a `<select>` with `multiple` or `size`",
                    "the filtered list chooses one value: remove `multiple` and `size`; to choose several values, write `<select multiple ui=\"multiselect\">`",
                );
            }
            if self.live.is_some() {
                return self.fail(
                    "E0517",
                    sp,
                    "a filtered list inside a `lingot-live` zone",
                    "a live zone is rewritten when its data changes, and the choice in progress would be lost: put the form outside the zone, or remove `filter`",
                );
            }
            self.filters.push(sp);
        }
        if e.classes.contains(&"ui-toast-sticky") && (element != "dialog" || id.is_none()) {
            return self.fail(
                "E0517",
                sp,
                "a `sticky` toast that cannot be closed",
                "write it as a `<dialog>` with an `id` and a close button inside: `<dialog ui=\"toast sticky\" id=\"saved\"><p>Saved.</p><button ui=\"button text\" commandfor=\"saved\" command=\"close\">Close</button></dialog>`",
            );
        }
        if matches!(e.component, "paginator" | "breadcrumb" | "sidenav") && !named {
            let example = match e.component {
                "paginator" => "`<nav ui=\"paginator notes\" aria-label=\"Pages\">`",
                "breadcrumb" => "`<nav ui=\"breadcrumb\" aria-label=\"Breadcrumb\">`",
                _ => "`<nav ui=\"sidenav\" aria-label=\"Sections\">`",
            };
            return self.fail(
                "E0518",
                sp,
                format!("a `<nav ui=\"{}\">` has no name", e.component),
                format!(
                    "name it with `aria-label` ({example}) or `aria-labelledby`: a page often has several navigations"
                ),
            );
        }
        if e.component == "skeleton" && has("aria-hidden") {
            return self.fail(
                "E0517",
                sp,
                "`aria-hidden` on a `ui=\"skeleton\"`: Lingot sets it",
                "remove `aria-hidden`: a skeleton is a placeholder, always hidden from screen readers; announce the loading elsewhere, in a text",
            );
        }
        // Rapport n° 49, B3 : un squelette caché aux lecteurs d'écran ne
        // prend pas le focus et n'a ni rôle ni nom.
        if e.component == "skeleton"
            && let Some(a) = seen
                .iter()
                .find(|a| matches!(a.as_str(), "tabindex" | "role" | "contenteditable") || a.starts_with("aria-"))
        {
            return self.fail(
                "E0517",
                sp,
                format!("`{a}` on a `ui=\"skeleton\"`"),
                format!(
                    "remove `{a}`: a skeleton is hidden from screen readers and never takes the focus; announce the loading elsewhere, in a text (`<p role=\"status\">Loading</p>`)"
                ),
            );
        }
        if e.component == "sort" && has("aria-sort") {
            return self.fail(
                "E0517",
                sp,
                "`aria-sort` on a `ui=\"sort\"` header: Lingot sets it",
                "remove `aria-sort`: Lingot marks the column the list is sorted by, from the `sort` parameter of the page",
            );
        }
        // Rapport n° 60, m19 : pas de rôle sans son clavier. Ces composants
        // sont des éléments natifs ; un rôle écrit promettrait les flèches
        // d'une barre d'outils, d'un arbre ou d'un carrousel.
        if matches!(
            e.component,
            "toolbar" | "tree" | "carousel" | "timeline" | "togglebutton" | "selectbutton"
        ) && let Some(a) = ["role", "aria-pressed", "aria-roledescription"]
            .into_iter()
            .find(|a| has(a))
        {
            return self.fail(
                "E0517",
                sp,
                format!("`{a}` on a `ui=\"{}\"`", e.component),
                format!(
                    "remove `{a}`: a `ui=\"{}\"` is native HTML that Tab, Enter and the arrows of the browser already drive; a role such as `toolbar`, `tree` or `button` promises a keyboard that no script provides here. For that widget, write a client module on an element without `ui`",
                    e.component
                ),
            );
        }
        // Rapport n° 60, m22 : une pastille lien mène quelque part.
        if e.component == "chip" && element == "a" && !has("href") {
            return self.fail(
                "E0517",
                sp,
                "a `<a ui=\"chip\">` without `href`",
                "write where the chip leads, `<a ui=\"chip\" href=\"/tags/design\">Design</a>`, or make it a `<span ui=\"chip\">`: a link without `href` is not reached by the keyboard",
            );
        }
        // Tranche 5 (10 décembre 2026).
        if matches!(e.component, "buttongroup" | "scrollpanel" | "carousel") && !named {
            let example = match e.component {
                "buttongroup" => {
                    "`<div ui=\"buttongroup\" aria-label=\"Text style\">`: a screen reader says it when the focus enters the group"
                }
                "scrollpanel" => {
                    "`<div ui=\"scrollpanel\" aria-label=\"Activity\">`: it takes the focus, so that the keyboard can scroll it, and the region is announced by its name"
                }
                _ => {
                    "`<ul ui=\"carousel\" aria-label=\"Featured\">`: it takes the focus, so that the arrows can scroll it, and the list is announced by its name"
                }
            };
            return self.fail(
                "E0518",
                sp,
                format!("a `ui=\"{}\"` has no name", e.component),
                format!("name it with `aria-label` or `aria-labelledby`, {example}"),
            );
        }
        let lingot_sets: &[&str] = match e.component {
            "scrolltop" => &["href"],
            "scrollpanel" | "carousel" => &["tabindex"],
            // Rapport n° 60, m21 : la chronologie horizontale défile.
            "timeline" if e.classes.contains(&"ui-timeline-horizontal") => &["tabindex"],
            _ => &[],
        };
        if let Some(a) = lingot_sets.iter().find(|a| has(a)) {
            return self.fail(
                "E0517",
                sp,
                format!("`{a}` on a `ui=\"{}\"`: Lingot sets it", e.component),
                if *a == "href" {
                    "remove `href`: Lingot writes `href=\"#top\"`, which goes back to the top of the page".to_string()
                } else {
                    format!(
                        "remove `tabindex`: Lingot writes `tabindex=\"0\"`, so that the keyboard reaches the {} and scrolls it",
                        if e.component == "scrollpanel" { "region" } else { "list" }
                    )
                },
            );
        }
        if e.component == "tabs" && element == "nav" && !named {
            return self.fail(
                "E0518",
                sp,
                "a `<nav ui=\"tabs\">` has no name",
                "name it with `aria-label` (`<nav ui=\"tabs\" aria-label=\"Settings sections\">`): a page often has several navigations",
            );
        }
        Ok(())
    }

    /// Rapport n° 60, M8 : l'élément qui s'ouvre doit porter un nom : le
    /// libellé d'un choix, la légende d'un groupe, l'en-tête d'un panneau,
    /// le lien de retour en haut.
    fn named_part(&self, name: &str, comp: Option<&str>) -> Option<(&'static str, &'static str)> {
        match (name, comp) {
            ("a", Some("scrolltop")) => return Some(("scrolltop", "scrolltop")),
            ("label", Some("togglebutton")) => return Some(("choice", "togglebutton")),
            _ => {}
        }
        let b = self.boxes.last()?;
        if self.open_elems.len() != b.level + 1 {
            return None;
        }
        match (b.comp, name) {
            ("selectbutton", "label") => Some(("choice", "selectbutton")),
            ("rating", "label") => Some(("choice", "rating")),
            ("fieldset" | "selectbutton" | "rating", "legend") => Some(("legend", b.comp)),
            ("panel", "header") => Some(("header", "panel")),
            _ => None,
        }
    }

    /// Rapport n° 60, M8 : un élément sans nom accessible (E0518).
    fn unnamed<T>(
        &mut self,
        need: Option<(&'static str, &'static str)>,
        name: &str,
        icon: bool,
        at: Span,
    ) -> TResult<T> {
        let only = if icon { " holds only an icon" } else { " is empty" };
        let (msg, fix) = match need {
            Some(("choice", "togglebutton")) => (
                format!("a `ui=\"togglebutton\"`{only}: it has no name"),
                "write its text after the check box, `<label ui=\"togglebutton\"><input type=\"checkbox\" name=\"bold\"> Bold</label>`; beside an icon alone, add hidden text (`<span class=\"sr-only\">Bold</span>`) or `aria-label=\"Bold\"` on the `<input>`: the label is what a screen reader says for the button".to_string(),
            ),
            Some(("choice", "rating")) => (
                format!("a star of a `ui=\"rating\"`{only}: it has no name"),
                "write what the star means after its radio button, `<label><input type=\"radio\" name=\"score\" value=\"3\"> 3 stars</label>`: the sheet hides the text and draws the star, a screen reader says the text".to_string(),
            ),
            Some(("choice", _)) => (
                format!("a choice of a `ui=\"selectbutton\"`{only}: it has no name"),
                "write its text after the field, `<label><input type=\"radio\" name=\"view\" value=\"list\"> List</label>`; beside an icon alone, add hidden text (`<span class=\"sr-only\">List</span>`) or `aria-label=\"List\"` on the `<input>`: the label is what a screen reader says for the choice".to_string(),
            ),
            Some(("legend", comp)) => (
                format!("the `<legend>` of a `ui=\"{comp}\"`{only}: the group has no name"),
                "write the name of the group in it, `<legend>Contact</legend>`: a screen reader says it with each field; an icon names nothing, add text beside it, hidden with `class=\"sr-only\"` if the page shows the name otherwise".to_string(),
            ),
            Some(("header", _)) => (
                format!("the `<header>` of a `ui=\"panel\"`{only}: the panel has no title"),
                "write the title of the panel in it, `<header><h2>Notes</h2></header>` (hidden text, `class=\"sr-only\"`, beside an icon alone); for a surface without a title, use `ui=\"card\"`".to_string(),
            ),
            Some(_) => (
                format!("a `ui=\"scrolltop\"` link{only}: it has no name"),
                "name it for people who do not see the icon: `<a ui=\"scrolltop\"><svg ui=\"icon arrow-up\"></svg><span class=\"sr-only\">Back to top</span></a>`, or `aria-label=\"Back to top\"` on the link".to_string(),
            ),
            None => (
                format!("a `<{name}>` is empty: nothing says what it opens"),
                "write the title that opens and closes the `<details>`, `<summary>Shipping</summary>`: an empty summary shows an arrow alone and has no name for a screen reader".to_string(),
            ),
        };
        self.fail("E0518", at, msg, fix)
    }

    /// Tranche 5 (10 décembre 2026) : un élément qui s'ouvre, jugé par les
    /// composants qui le contiennent ; un composant qui contient d'autres
    /// éléments est empilé. Valeurs littérales des champs (`listbox`,
    /// `slider`, heure) et cellules d'un tableau empilé.
    fn box_child(
        &mut self,
        ui: Option<(&lingot_ui::components::Expanded, Span)>,
        name: &str,
        input_type: Option<&str>,
        attrs: &[(String, Option<String>, bool)],
        void: bool,
        at: Span,
    ) -> TResult<()> {
        let get = |a: &str| attrs.iter().find(|x| x.0 == a);
        let comp = ui.map(|(e, _)| e.component);
        let field = matches!(name, "input" | "select" | "textarea") && input_type != Some("hidden");
        let level = self.open_elems.len() + usize::from(void);
        let n = self.boxes.len();
        let classes: &[&'static str] = ui.map_or(&[], |(e, _)| e.classes.as_slice());
        let own_box = classes.contains(&"ui-datepicker") || classes.contains(&"ui-select-filter");
        for k in 0..n {
            let b = self.boxes[k].clone();
            let direct = level == b.level + 1;
            self.boxes[k].content = true;
            // Rapport n° 60, m19 : pas de rôle sans son clavier.
            let fake_role = match b.comp {
                "tree" => get("role").map(|_| "role"),
                "selectbutton" | "togglebutton" | "rating" => ["role", "aria-pressed", "aria-checked"]
                    .into_iter()
                    .find(|a| get(a).is_some()),
                _ => None,
            };
            if let Some(a) = fake_role {
                return self.fail(
                    "E0517",
                    at,
                    format!("`{a}` on a `<{name}>` inside a `ui=\"{}\"`", b.comp),
                    if b.comp == "tree" {
                        "remove `role`: a `ui=\"tree\"` is made of native lists and `<details>`, which Tab and Enter walk; `role=\"tree\"` and `treeitem` promise arrow keys that nothing provides here".to_string()
                    } else {
                        format!("remove `{a}`: the native field already says its role and its state (a radio button, a check box, checked or not), and keeps its keyboard")
                    },
                );
            }
            if direct && let Some(due) = b.first_due {
                if name != due {
                    let (code, msg, fix) = if due == "legend" {
                        (
                            "E0518",
                            format!("a `<fieldset ui=\"{}\">` whose first element is `<{name}>`, not `<legend>`", b.comp),
                            "write its name first, `<fieldset ui=\"fieldset\"><legend>Contact</legend>...</fieldset>`: a screen reader says the legend with each field of the group; hide it with `class=\"sr-only\"` if the page shows the name otherwise".to_string(),
                        )
                    } else {
                        (
                            "E0517",
                            format!("a `ui=\"panel\"` whose first element is `<{name}>`, not `<header>`"),
                            "write its header first, `<section ui=\"panel\"><header><h2>Notes</h2></header>...</section>`; the actions of the panel go in the header, after its title".to_string(),
                        )
                    };
                    return self.fail(code, at, msg, fix);
                }
                self.boxes[k].first_due = None;
                continue;
            }
            match b.comp {
                "selectbutton" | "togglebutton" if field => {
                    let ok_type = matches!(input_type, Some("radio" | "checkbox"));
                    let want = if b.comp == "togglebutton" {
                        Some("checkbox")
                    } else {
                        None
                    };
                    if comp.is_some() || name != "input" || !ok_type || want.is_some_and(|w| input_type != Some(w)) {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a `<{name}>` that is not {} in a `ui=\"{}\"`", if b.comp == "togglebutton" { "a plain check box" } else { "a plain radio button or check box" }, b.comp),
                            if b.comp == "togglebutton" {
                                "write one check box without `ui` in the label, `<label ui=\"togglebutton\"><input type=\"checkbox\" name=\"bold\"> Bold</label>`: the label draws the button, the box keeps its state and its keyboard".to_string()
                            } else {
                                "write a `<label>` per choice, each holding an `<input type=\"radio\">` (or `checkbox`) without `ui`, then its text: the labels draw the buttons, the fields keep their keyboard".to_string()
                            },
                        );
                    }
                    // Rapport n° 60, m18 : un groupe d'une seule nature, des
                    // boutons radio de même `name`, un seul coché.
                    if b.comp == "selectbutton" {
                        let radio = input_type == Some("radio");
                        let sure = self.depth == b.depth;
                        let fault = if b.radio.is_some_and(|r| r != radio) {
                            Some((
                                "radio buttons and check boxes mixed in a `ui=\"selectbutton\"`".to_string(),
                                "a group chooses one value (radio buttons of the same `name`) or several (check boxes): write two `ui=\"selectbutton\"` groups, each with its legend",
                            ))
                        } else if radio && get("name").is_none() {
                            Some((
                                "a radio button without `name` in a `ui=\"selectbutton\"`".to_string(),
                                "give every radio button of the group the same `name`, the parameter the form sends: `<label><input type=\"radio\" name=\"view\" value=\"list\"> List</label>`; without it each button is a group of its own, and the arrows do not move between them",
                            ))
                        } else if radio
                            && let Some(now) = lit_name(attrs)
                            && let Some(before) = &b.radio_name
                            && *before != now
                        {
                            Some((
                                format!(
                                    "radio buttons named `{}` and `{}` in one `ui=\"selectbutton\"`",
                                    lingot_ui::shown(before),
                                    lingot_ui::shown(&now)
                                ),
                                "give every radio button of the group the same `name`: one group chooses one value; two parameters need two groups, each with its legend",
                            ))
                        } else if radio && sure && get("checked").is_some() && b.checked > 0 {
                            Some((
                                "two radio buttons `checked` in a `ui=\"selectbutton\"`".to_string(),
                                "keep `checked` on one radio button: the browser would keep the last one only",
                            ))
                        } else {
                            None
                        };
                        if let Some((msg, fix)) = fault {
                            return self.fail("E0517", at, msg, fix);
                        }
                        let bx = &mut self.boxes[k];
                        bx.radio = Some(radio);
                        if radio && let Some(now) = lit_name(attrs) {
                            bx.radio_name = Some(now);
                        }
                        if radio && sure && get("checked").is_some() {
                            bx.checked += 1;
                        }
                        bx.loose |= !sure;
                    }
                    // Le nom du choix peut venir de `aria-label` sur le champ.
                    if get("aria-label").is_some_and(|x| x.2)
                        && let Some(i) = self.interactive.last_mut()
                        && i.need.is_some_and(|n| n.0 == "choice")
                    {
                        i.labelled = true;
                    }
                    self.boxes[k].fields += 1;
                }
                "selectbutton" if direct && name == "label" => {
                    self.boxes[k].labels += 1;
                    self.boxes[k].loose |= self.depth != b.depth;
                }
                "selectbutton" if direct && name != "label" => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `<{name}>` in a `ui=\"selectbutton\"`"),
                        "after the `<legend>`, write only `<label>`s, one per choice: `<label><input type=\"radio\" name=\"view\" value=\"list\"> List</label>`",
                    );
                }
                "timeline" | "carousel" if direct && name != "li" => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `<{name}>` in a `ui=\"{}\"`", b.comp),
                        format!("a `ui=\"{}\"` is a list: put each item in an `<li>`", b.comp),
                    );
                }
                "timeline" if direct => self.boxes[k].li_children = 0,
                "timeline" if level == b.level + 2 => {
                    if name == "time" && b.li_children > 0 {
                        return self.fail(
                            "E0517",
                            at,
                            "a `<time>` that is not the first element of its event in a `ui=\"timeline\"`",
                            "write one `<time>` per event, first in its `<li>`, then the text: `<li><time datetime=\"2026-12-10\">10 Dec</time>Shipped</li>`; the sheet shows it above the text of the event",
                        );
                    }
                    self.boxes[k].li_children += 1;
                }
                // Rapport n° 60, m15 : formes que la feuille ne sait pas joindre.
                "inputgroup" | "buttongroup" if comp == Some(b.comp) => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `ui=\"{0}\"` inside a `ui=\"{0}\"`", b.comp),
                        format!("write one `ui=\"{}\"` with all its items, or two groups side by side: a group joins the borders of its direct children only", b.comp),
                    );
                }
                "inputgroup" if matches!(comp, Some("floatlabel" | "iftalabel" | "iconfield")) => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `ui=\"{}\"` inside a `ui=\"inputgroup\"`", comp.unwrap_or_default()),
                        "the group joins a plain `ui=\"input\"` or `ui=\"select\"` with its addons: write the field right inside it, named by a `<label ui=\"label\">` around the group or by `aria-label`; an addon can hold an icon (`<span><svg ui=\"icon search\"></svg></span>`)",
                    );
                }
                "inputgroup" | "iconfield" if field && own_box => {
                    return self.fail(
                        "E0517",
                        at,
                        format!(
                            "a {} inside a `ui=\"{}\"`",
                            if name == "select" { "`select filter`" } else { "`input calendar`" },
                            b.comp
                        ),
                        format!(
                            "a filtered list and a calendar field draw a box and a button of their own, which a `ui=\"{}\"` cannot join: write the field beside it, or remove `{}`",
                            b.comp,
                            if name == "select" { "filter" } else { "calendar" }
                        ),
                    );
                }
                "chip" if b.link && matches!(name, "form" | "button" | "a") => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `<{name}>` inside a link chip"),
                        "a chip is a link, or it holds a remove button, not both: write `<span ui=\"chip\"><a href=\"/tags/1\">Design</a><form ...><button>...</button></form></span>`",
                    );
                }
                "inputgroup" if field => {
                    if !matches!(comp, Some("input" | "select")) {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a `<{name}>` in a `ui=\"inputgroup\"` without `ui=\"input\"` or `ui=\"select\"`"),
                            "the group joins one field with its addons: `<span ui=\"inputgroup\"><span>€</span><input ui=\"input\" name=\"price\"></span>`",
                        );
                    }
                    self.boxes[k].fields += 1;
                }
                "iconfield" if direct && field => {
                    if comp != Some("input") {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a `<{name}>` in a `ui=\"iconfield\"` without `ui=\"input\"`"),
                            "an icon field holds a `ui=\"input\"` and an icon: `<span ui=\"iconfield\"><svg ui=\"icon search\"></svg><input ui=\"input\" type=\"search\" name=\"q\" aria-label=\"Search\"></span>`",
                        );
                    }
                    self.boxes[k].fields += 1;
                }
                "iconfield" if direct && comp == Some("icon") => self.boxes[k].icon = true,
                "floatlabel" | "iftalabel" if field => {
                    let kinds: &[&str] = if b.comp == "floatlabel" {
                        &["input", "textarea"]
                    } else {
                        &["input", "textarea", "select"]
                    };
                    if !direct || comp.is_none_or(|c| !kinds.contains(&c)) {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a `<{name}>` in a `ui=\"{}\"` that is not a direct `ui` field", b.comp),
                            format!(
                                "write the field right inside the label, with its component ({}), then its text in a `<span>`: `<label ui=\"{}\"><input ui=\"input\" name=\"email\"><span>Email</span></label>`",
                                kinds.iter().map(|k| format!("`ui=\"{k}\"`")).collect::<Vec<_>>().join(", "),
                                b.comp
                            ),
                        );
                    }
                    if b.comp == "floatlabel"
                        && let Some(t) =
                            input_type.filter(|t| matches!(*t, "date" | "time" | "datetime-local" | "month" | "week"))
                    {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a `type=\"{t}\"` field in a `ui=\"floatlabel\"`"),
                            "an empty date or time field shows the format of the browser, and the floating text would cover it: use `ui=\"iftalabel\"`, whose text stays above the value",
                        );
                    }
                    if b.comp == "floatlabel" {
                        if get("placeholder").is_some() {
                            return self.fail(
                                "E0517",
                                at,
                                "`placeholder` on the field of a `ui=\"floatlabel\"`: Lingot sets it",
                                "remove `placeholder`: the text of the label stands in the empty field, and Lingot writes `placeholder=\" \"` to know when the field is empty; for an example value, use `ui=\"iftalabel\"`",
                            );
                        }
                        self.placeholder_due = true;
                    }
                    self.boxes[k].fields += 1;
                }
                "floatlabel" | "iftalabel" if direct && name == "span" && b.fields > 0 => {
                    if b.spans > 0 {
                        return self.fail(
                            "E0517",
                            at,
                            format!("a second `<span>` in a `ui=\"{}\"`", b.comp),
                            format!("write the text of the label in one `<span>` after the field: `<label ui=\"{}\"><input ui=\"input\" name=\"email\"><span>Email</span></label>`; a help text goes below the label, in a `<small>`", b.comp),
                        );
                    }
                    self.boxes[k].spans += 1;
                    self.boxes[k].text_after = true;
                }
                "overlaybadge" if comp == Some("badge") => {
                    if b.badges > 0 {
                        return self.fail(
                            "E0517",
                            at,
                            "a second `ui=\"badge\"` in a `ui=\"overlaybadge\"`",
                            "keep one badge: both would sit on the same corner; two counts need two `ui=\"overlaybadge\"`",
                        );
                    }
                    self.boxes[k].badges += 1;
                    self.boxes[k].badge = true;
                }
                // Ce que la pastille recouvre : une icône, un avatar.
                "overlaybadge" => self.boxes[k].icon = true,
                // Tranche 6 : une note à choisir est faite de boutons radio,
                // un par étoile, de valeurs 1, 2, 3...
                "rating" if field => {
                    let sure = self.depth == b.depth;
                    let rank = (b.fields + 1).to_string();
                    let msg = if comp.is_some() || name != "input" || input_type != Some("radio") {
                        Some(format!(
                            "a `<{name}>` that is not a plain radio button in a `ui=\"rating\"`"
                        ))
                    } else if get("name").is_none() {
                        Some("a radio button without `name` in a `ui=\"rating\"`".to_string())
                    } else if let Some(now) = lit_name(attrs)
                        && let Some(before) = &b.radio_name
                        && *before != now
                    {
                        Some(format!(
                            "radio buttons named `{}` and `{}` in one `ui=\"rating\"`",
                            lingot_ui::shown(before),
                            lingot_ui::shown(&now)
                        ))
                    } else if sure
                        && !b.loose
                        && get("value").is_none_or(|x| x.1.as_deref().is_some_and(|v| v.trim() != rank))
                    {
                        Some(format!("star {rank} of a `ui=\"rating\"` has not `value=\"{rank}\"`"))
                    } else {
                        None
                    };
                    if let Some(msg) = msg {
                        return self.fail("E0517", at, msg, RATING_FIX);
                    }
                    if get("aria-label").is_some_and(|x| x.2)
                        && let Some(i) = self.interactive.last_mut()
                        && i.need.is_some_and(|n| n.0 == "choice")
                    {
                        i.labelled = true;
                    }
                    let bx = &mut self.boxes[k];
                    if let Some(now) = lit_name(attrs) {
                        bx.radio_name = Some(now);
                    }
                    bx.loose |= !sure;
                    bx.fields += 1;
                }
                "rating" if direct && name == "label" => {
                    self.boxes[k].labels += 1;
                    self.boxes[k].loose |= self.depth != b.depth;
                }
                "rating" if direct => {
                    return self.fail("E0517", at, format!("a `<{name}>` in a `ui=\"rating\"`"), RATING_FIX);
                }
                // Tranche 6 : bannière de profil.
                "profile" if direct => {
                    // Rapport n° 64, m20 : l'ordre entier est jugé. `fields`
                    // dit où l'on en est : 1 après l'avatar, 2 après le
                    // titre, 3 après les actions, 4 après les compteurs.
                    let stage = b.fields;
                    if comp == Some("avatar") {
                        if b.icon {
                            return self.fail("E0517", at, "a second avatar in a `ui=\"profile\"`", PROFILE_FIX);
                        }
                        if stage > 0 {
                            return self.fail(
                                "E0517",
                                at,
                                "the avatar of a `ui=\"profile\"` comes after its name",
                                PROFILE_FIX,
                            );
                        }
                        self.boxes[k].icon = true;
                        self.boxes[k].fields = 1;
                    } else if matches!(name, "div" | "dl") {
                        let (what, next) = match (name, stage) {
                            // Sans avatar avant lui : l'avatar qui suivrait est
                            // refusé à sa place, son absence à la fermeture.
                            ("div", 0) => ("", 2),
                            ("div", 1) => ("", 2),
                            ("div", 2) => ("", 3),
                            ("div", 3) => ("a third `<div>` in a `ui=\"profile\"`", 0),
                            ("dl", 2 | 3) => ("", 4),
                            ("dl", 4) => ("a second `<dl>` in a `ui=\"profile\"`", 0),
                            ("dl", _) => ("the counters of a `ui=\"profile\"` come before its name", 0),
                            _ => ("a `<div>` after the counters of a `ui=\"profile\"`", 0),
                        };
                        if !what.is_empty() {
                            return self.fail("E0517", at, what, PROFILE_FIX);
                        }
                        self.boxes[k].fields = next;
                    } else if name == "img" {
                        if b.content {
                            return self.fail(
                                "E0517",
                                at,
                                "the cover of a `ui=\"profile\"` is not its first element",
                                PROFILE_FIX,
                            );
                        }
                    } else if !matches!(name, "div" | "dl") {
                        return self.fail("E0517", at, format!("a `<{name}>` in a `ui=\"profile\"`"), PROFILE_FIX);
                    }
                }
                "profile" if matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                    if b.labels > 0 || b.fields != 2 {
                        return self.fail(
                            "E0517",
                            at,
                            if b.labels > 0 {
                                "a second heading in a `ui=\"profile\"`"
                            } else {
                                "the heading of a `ui=\"profile\"` is not in its first `<div>`"
                            },
                            PROFILE_FIX,
                        );
                    }
                    self.boxes[k].labels += 1;
                }
                // Rapport n° 65, n11 : le nom d'un compteur, puis sa valeur.
                "profile" if matches!(name, "dt" | "dd") && level != b.level + 2 => {
                    if name == "dd" && b.li_children == 0 {
                        return self.fail(
                            "E0517",
                            at,
                            "a `<dd>` before its `<dt>` in a counter of a `ui=\"profile\"`",
                            "write the name of the counter, then its value: `<dl><div><dt>Posts</dt><dd>128</dd></div></dl>`; the sheet shows the value above its name",
                        );
                    }
                    self.boxes[k].li_children = usize::from(name == "dt");
                }
                "profile" if matches!(name, "dt" | "dd") && level == b.level + 2 => {
                    return self.fail(
                        "E0517",
                        at,
                        format!("a `<{name}>` right inside the `<dl>` of a `ui=\"profile\"`"),
                        "wrap each counter in a `<div>`, its name then its value: `<dl><div><dt>Posts</dt><dd>128</dd></div></dl>`; the sheet lays each `<div>` out as one counter",
                    );
                }
                _ => {}
            }
        }
        // Valeurs littérales des champs.
        let lit = |a: &str| get(a).and_then(|x| x.1.clone());
        if comp == Some("listbox") {
            let size = lit("size").and_then(|v| v.trim().parse::<u32>().ok());
            if get("multiple").is_none() && size.is_none_or(|n| n < 2) && get("size").is_none_or(|x| x.1.is_some()) {
                return self.fail(
                    "E0517",
                    at,
                    "a `ui=\"listbox\"` without `size` of 2 or more, nor `multiple`",
                    "show several options at once: `<select ui=\"listbox\" size=\"5\" name=\"color\">` (or `multiple` to choose several); a `<select>` of one line is a drop-down, `ui=\"select\"`",
                );
            }
        }
        if comp == Some("listbox")
            && let Some(v) = lit("size")
            && v.trim().parse::<u32>().is_ok_and(|n| n > 50)
        {
            return self.fail(
                "E0517",
                at,
                format!("`size=\"{}\"` on a `ui=\"listbox\"`", lingot_ui::shown(v.trim())),
                "show 2 to 50 lines, `size=\"8\"`: the list scrolls by itself beyond them",
            );
        }
        if comp == Some("slider") {
            let mut nums: Vec<(&str, f64)> = Vec::new();
            for a in ["min", "max", "step", "value"] {
                if let Some(v) = lit(a) {
                    let t = v.trim();
                    if a == "step" && t.eq_ignore_ascii_case("any") {
                        continue;
                    }
                    match t.parse::<f64>() {
                        Ok(x) if x.is_finite() && !(a == "step" && x <= 0.0) => nums.push((a, x)),
                        _ => {
                            return self.fail(
                                "E0517",
                                at,
                                format!("`{a}=\"{}\"` on a slider is not a number", lingot_ui::shown(t)),
                                format!(
                                    "write a number{}: `min=\"0\" max=\"100\" step=\"5\"`",
                                    if a == "step" { " above zero, or `any`" } else { "" }
                                ),
                            );
                        }
                    }
                }
            }
            // Rapport n° 60, m16 : `min` et `max` non écrits valent 0 et 100.
            let v = |a: &str| {
                nums.iter().find(|x| x.0 == a).map(|x| x.1).or(match a {
                    "min" if get("min").is_none() => Some(0.0),
                    "max" if get("max").is_none() => Some(100.0),
                    _ => None,
                })
            };
            if let (Some(lo), Some(hi)) = (v("min"), v("max"))
                && lo >= hi
            {
                return self.fail(
                    "E0517",
                    at,
                    format!("`min` is not below `max` on a slider ({lo} and {hi})"),
                    "write `min` below `max`: the slider would have one value, or none; a bound that is not written is the one of the browser, `min=\"0\"` and `max=\"100\"`",
                );
            }
            if let Some(x) = v("value")
                && (v("min").is_some_and(|lo| x < lo) || v("max").is_some_and(|hi| x > hi))
            {
                return self.fail(
                    "E0517",
                    at,
                    format!("`value=\"{x}\"` is outside `min` and `max` on a slider"),
                    "write a value between `min` and `max`: the browser would move it to the nearest bound; a bound that is not written is the one of the browser, `min=\"0\"` and `max=\"100\"`",
                );
            }
        }
        if comp == Some("input") && input_type == Some("time") {
            for a in ["min", "max", "value"] {
                if let Some(v) = lit(a)
                    && !(a == "value" && v.is_empty())
                    && !html_time(&v)
                {
                    return self.fail(
                        "E0517",
                        at,
                        format!("`{a}=\"{}\"` on a time field is not a time", lingot_ui::shown(&v)),
                        format!("write a time as `HH:MM` (or `HH:MM:SS`), from `00:00` to `23:59`: `{a}=\"09:00\"`, or interpolate it from the page"),
                    );
                }
            }
            // Rapport n° 60, m17 : la valeur est dans la plage ; `min` après
            // `max` est une plage qui passe minuit.
            if let (Some(lo), Some(hi), Some(x)) = (lit("min"), lit("max"), lit("value").filter(|v| !v.is_empty())) {
                let (lo, hi, t) = (time_ms(&lo), time_ms(&hi), time_ms(&x));
                let inside = if lo <= hi {
                    lo <= t && t <= hi
                } else {
                    t >= lo || t <= hi
                };
                if !inside {
                    return self.fail(
                        "E0517",
                        at,
                        format!("`value=\"{}\"` is outside `min` and `max` on a time field", lingot_ui::shown(&x)),
                        "write a time between `min` and `max` (when `min` is after `max`, the range goes through midnight): the browser would show the field invalid from the start",
                    );
                }
            }
            if let Some(v) = lit("step") {
                let t = v.trim();
                let ok = t.eq_ignore_ascii_case("any") || t.parse::<f64>().is_ok_and(|x| x.is_finite() && x > 0.0);
                if !ok {
                    return self.fail(
                        "E0517",
                        at,
                        format!("`step=\"{}\"` on a time field", lingot_ui::shown(t)),
                        "write a step in seconds above zero, `step=\"900\"` for quarters of an hour, or `any`",
                    );
                }
            }
        }
        // Tableau empilé : chaque cellule dit sa colonne.
        if name == "td" && comp != Some("empty") {
            let len = self.tables.len();
            self.stack_tables.retain(|&r| r < len);
            if let (Some(&r), Some(t)) = (self.stack_tables.last(), self.tables.last())
                && r + 1 == len
                && t.1 == 0
                && get("data-label").is_none_or(|x| !x.2)
            {
                return self.fail(
                    "E0518",
                    at,
                    "a cell of a `datatable stack` without `data-label`",
                    "write the name of its column on each `<td>`, as in the header: `<td data-label=\"Region\">{{c.region}}</td>` (or a message, `data-label=\"{{t 'col.region'}}\"`); on a phone, each row becomes a card where the cell shows it",
                );
            }
        }
        if let Some((e, sp)) = ui {
            if e.component == "datatable" {
                let len = self.tables.len();
                self.stack_tables.retain(|&r| r < len);
                if e.classes.contains(&"ui-datatable-stack") {
                    self.stack_tables.push(len);
                }
            }
            let first_due = match e.component {
                "fieldset" | "selectbutton" => Some("legend"),
                "rating" if name == "fieldset" => Some("legend"),
                "panel" => Some("header"),
                _ => None,
            };
            let boxed = first_due.is_some()
                || matches!(
                    e.component,
                    "togglebutton"
                        | "timeline"
                        | "carousel"
                        | "inputgroup"
                        | "iconfield"
                        | "floatlabel"
                        | "iftalabel"
                        | "overlaybadge"
                        | "tree"
                        | "chip"
                        | "buttongroup"
                        | "profile"
                );
            if boxed && !void {
                self.boxes.push(UiBox {
                    comp: e.component,
                    level,
                    first_due,
                    fields: 0,
                    icon: false,
                    badge: false,
                    text_after: false,
                    span: sp,
                    depth: self.depth,
                    loose: false,
                    content: false,
                    stray: false,
                    link: name == "a",
                    labels: 0,
                    radio: None,
                    radio_name: None,
                    checked: 0,
                    spans: 0,
                    badges: 0,
                    li_children: 0,
                });
            } else if boxed {
                return self.fail(
                    "E0517",
                    sp,
                    format!("an empty `ui=\"{}\"`", e.component),
                    format!(
                        "write the `ui=\"{}\"` with its content and its closing tag",
                        e.component
                    ),
                );
            }
        }
        Ok(())
    }

    /// Tranche 5 : un composant qui contient d'autres éléments se ferme.
    fn box_closed(&mut self, b: UiBox) -> TResult<()> {
        let fault: Option<(&str, String, String)> = match b.comp {
            "fieldset" | "selectbutton" | "rating" if b.first_due.is_some() => Some((
                "E0518",
                format!("a `<fieldset ui=\"{}\">` has no `<legend>`", b.comp),
                "write its name first, `<legend>Contact</legend>`: a screen reader says it with each field of the group; `class=\"sr-only\"` hides it from the eye".to_string(),
            )),
            "panel" if b.first_due.is_some() => Some((
                "E0517",
                "a `ui=\"panel\"` has no `<header>`".to_string(),
                "write its header first, `<header><h2>Notes</h2></header>`, then its content; for a plain surface, use `ui=\"card\"`".to_string(),
            )),
            "rating" if !b.loose && !(2..=10).contains(&b.fields) => Some((
                "E0517",
                format!("a `ui=\"rating\"` with {} stars", b.fields),
                format!("a rating to choose has 2 to 10 stars. {}{}", RATING_FIX[..1].to_uppercase(), &RATING_FIX[1..]),
            )),
            "rating" if !b.loose && b.labels != b.fields => Some((
                "E0517",
                format!("a `ui=\"rating\"` with {} `<label>`s for {} radio buttons", b.labels, b.fields),
                RATING_FIX.to_string(),
            )),
            "profile" if !b.icon || b.labels == 0 => Some((
                "E0517",
                if b.icon {
                    "a `ui=\"profile\"` without a heading".to_string()
                } else {
                    "a `ui=\"profile\"` without an avatar".to_string()
                },
                PROFILE_FIX.to_string(),
            )),
            // Rapport n° 65, n11 : chaque texte d'un profil est dans l'une
            // de ses parties.
            "profile" if b.stray => Some((
                "E0517",
                "a text outside the parts of a `ui=\"profile\"`".to_string(),
                PROFILE_FIX.to_string(),
            )),
            "selectbutton" if b.fields == 0 => Some((
                "E0517",
                "a `ui=\"selectbutton\"` without choices".to_string(),
                "write a `<label>` per choice, each holding an `<input type=\"radio\">` of the same `name`: `<label><input type=\"radio\" name=\"view\" value=\"list\" checked> List</label>`".to_string(),
            )),
            "selectbutton" if !b.loose && b.labels != b.fields => Some((
                "E0517",
                format!("a `ui=\"selectbutton\"` with {} `<label>`s for {} fields", b.labels, b.fields),
                "each `<label>` of the group is one choice and holds one field: `<label><input type=\"radio\" name=\"view\" value=\"list\"> List</label>`; a text that is not a choice goes in the `<legend>`".to_string(),
            )),
            "timeline" | "carousel" if b.stray => Some((
                "E0517",
                format!("a text outside the `<li>`s of a `ui=\"{}\"`", b.comp),
                format!("a `ui=\"{}\"` is a list: put each item in an `<li>`, and a title before the list", b.comp),
            )),
            "chip" if !b.content => Some((
                "E0517",
                "an empty `ui=\"chip\"`".to_string(),
                "write its text, `<span ui=\"chip\">Design</span>`, after an image or an icon if wanted".to_string(),
            )),
            "overlaybadge" if b.badge && !b.icon && !b.stray => Some((
                "E0517",
                "a `ui=\"overlaybadge\"` that holds only its badge".to_string(),
                "write what the badge sits on, an icon or an avatar, then the badge: `<span ui=\"overlaybadge\"><svg ui=\"icon bell\"></svg><span ui=\"badge danger\">3</span></span>`; a count alone is a `ui=\"badge\"`".to_string(),
            )),
            "togglebutton" if b.fields > 1 => Some((
                "E0517",
                format!("a `ui=\"togglebutton\"` with {} check boxes", b.fields),
                "a toggle button is one check box in its label, `<label ui=\"togglebutton\"><input type=\"checkbox\" name=\"bold\"> Bold</label>`; several choices are a `ui=\"selectbutton\"`".to_string(),
            )),
            "togglebutton" if b.fields != 1 => Some((
                "E0517",
                "a `ui=\"togglebutton\"` without its check box".to_string(),
                "write one check box in the label, `<label ui=\"togglebutton\"><input type=\"checkbox\" name=\"bold\"> Bold</label>`".to_string(),
            )),
            "inputgroup" if b.fields != 1 => Some((
                "E0517",
                format!("a `ui=\"inputgroup\"` with {} fields", b.fields),
                "join one `ui=\"input\"` or `ui=\"select\"` with its addons: `<span ui=\"inputgroup\"><span>€</span><input ui=\"input\" name=\"price\"></span>`; two fields need two groups".to_string(),
            )),
            "iconfield" if b.fields != 1 || !b.icon => Some((
                "E0517",
                if b.icon {
                    format!("a `ui=\"iconfield\"` with {} fields", b.fields)
                } else {
                    "a `ui=\"iconfield\"` without an icon".to_string()
                },
                "write one icon and one `ui=\"input\"`, the icon first to put it at the start: `<span ui=\"iconfield\"><svg ui=\"icon search\"></svg><input ui=\"input\" type=\"search\" name=\"q\" aria-label=\"Search\"></span>`".to_string(),
            )),
            "floatlabel" | "iftalabel" if b.fields != 1 => Some((
                "E0517",
                format!("a `ui=\"{}\"` with {} fields", b.comp, b.fields),
                format!("a `ui=\"{}\"` names one field: `<label ui=\"{}\"><input ui=\"input\" name=\"email\"><span>Email</span></label>`", b.comp, b.comp),
            )),
            "floatlabel" | "iftalabel" if !b.text_after => Some((
                "E0517",
                format!("the text of a `ui=\"{}\"` is not in a `<span>` after its field", b.comp),
                format!("write the field, then its text in a `<span>`: `<label ui=\"{}\"><input ui=\"input\" name=\"email\"><span>Email</span></label>`; the span is what moves into the field", b.comp),
            )),
            "overlaybadge" if !b.badge => Some((
                "E0517",
                "a `ui=\"overlaybadge\"` without a `ui=\"badge\"`".to_string(),
                "write the icon or the avatar, then the badge: `<span ui=\"overlaybadge\"><svg ui=\"icon bell\"></svg><span ui=\"badge danger\">3</span></span>`".to_string(),
            )),
            _ => None,
        };
        match fault {
            Some((code, msg, fix)) => self.fail(code, b.span, msg, fix),
            None => Ok(()),
        }
    }

    /// Tranche 6 (12 décembre 2026) : ce qu'un mot de passe, un code et une
    /// note lue portent.
    #[allow(clippy::too_many_arguments)]
    fn t6_rules(
        &mut self,
        comp: Option<&'static str>,
        classes: &[&'static str],
        name: &str,
        attrs: &[(String, Option<String>, bool)],
        labels_msg: bool,
        closed: bool,
        sp: Span,
    ) -> TResult<()> {
        let get = |a: &str| attrs.iter().find(|x| x.0 == a);
        let lit = |a: &str| get(a).and_then(|x| x.1.clone());
        match comp {
            Some("password") => {
                // Rapport n° 64, m9 : un mot de passe n'est jamais écrit
                // dans la page, et ne part jamais dans une adresse.
                if get("value").is_some() {
                    return self.fail(
                        "E0517",
                        sp,
                        "`value` on a `ui=\"password\"`",
                        "remove `value`: a password written in the page is read by anyone who reads its source; the field starts empty, and a password manager fills it",
                    );
                }
                if self.open_form.is_none() && get("form").is_none() && self.open_elems.iter().any(|e| e == "form") {
                    return self.fail(
                        "E0517",
                        sp,
                        "a `ui=\"password\"` in a form that calls no action",
                        "put the field in a `<form lingot-action=\"...\">`: it posts the password in the body of the request; a `method=\"get\"` form writes it in the address, kept by the history of the browser and the logs of a proxy",
                    );
                }
                let kind =
                    lit("autocomplete").and_then(|v| v.split_ascii_whitespace().last().map(str::to_ascii_lowercase));
                let new = kind.as_deref() == Some("new-password");
                if !new && kind.as_deref() != Some("current-password") {
                    return self.fail(
                        "E0517",
                        sp,
                        "a `ui=\"password\"` without `autocomplete=\"current-password\"` or `\"new-password\"`",
                        "say which password it is, so that a password manager fills it or proposes one: `autocomplete=\"current-password\"` on a sign-in form, `autocomplete=\"new-password\"` where the password is chosen",
                    );
                }
                let meter = classes.contains(&"ui-password-meter");
                if meter && !new {
                    return self.fail(
                        "E0517",
                        sp,
                        "`meter` on a password that is not chosen here",
                        "the strength meter judges a new password: write `autocomplete=\"new-password\"`, or remove `meter`",
                    );
                }
                let all = lingot_ui::components::PASSWORD_LABELS;
                let want = if meter { all.len() } else { 1 };
                let fix = format!(
                    "give its texts, in the language of the page{}: `data-password-labels=\"{}\"` ({})",
                    if meter { ", separated by `|`" } else { "" },
                    all[..want].join("|"),
                    if meter {
                        "the name of the button that shows the password, then the three strengths"
                    } else {
                        "the name of the button that shows the password"
                    }
                );
                match get("data-password-labels") {
                    Some((_, Some(v), true)) => {
                        let n = v.split('|').count();
                        if n != want {
                            return self.fail(
                                "E0518",
                                sp,
                                format!("`data-password-labels` names {n} of the {want} texts of this password"),
                                fix,
                            );
                        }
                        // Rapport n° 64, m5 : le bon nombre, un texte vide.
                        if let Some(k) = v.split('|').position(blank_text) {
                            return self.fail(
                                "E0518",
                                sp,
                                format!("text {} of `data-password-labels` is empty", k + 1),
                                fix,
                            );
                        }
                    }
                    // Un message `{{t '...'}}`, pas une valeur de la page
                    // (rapport n° 64, m10).
                    Some((_, None, true)) if labels_msg => {}
                    Some((_, None, true)) => {
                        return self.fail(
                            "E0518",
                            sp,
                            "`data-password-labels` reads a value of the page",
                            format!("{fix}; or one message, `data-password-labels=\"{{{{t 'password.labels'}}}}\"`"),
                        );
                    }
                    _ => return self.fail("E0518", sp, "a `ui=\"password\"` has no texts", fix),
                }
            }
            Some("inputotp") => {
                // Rapport n° 64, m16 : ce que Lingot pose ne se remplace pas.
                let set = [
                    "autocomplete",
                    "inputmode",
                    "pattern",
                    "autocapitalize",
                    "spellcheck",
                    "autocorrect",
                ];
                if let Some(a) = set.into_iter().find(|a| get(a).is_some()) {
                    return self.fail(
                        "E0517",
                        sp,
                        format!("`{a}` on a `ui=\"inputotp\"`"),
                        format!("remove `{a}`: Lingot writes it (`autocomplete=\"one-time-code\"`, the keyboard of digits, nothing corrected), so that a phone proposes the code it received; for a code with letters, write `ui=\"inputotp text\"`"),
                    );
                }
                let n = lit("maxlength").and_then(|v| v.trim().parse::<u32>().ok());
                if !n.is_some_and(|n| (4..=8).contains(&n)) {
                    return self.fail(
                        "E0517",
                        sp,
                        "a `ui=\"inputotp\"` without `maxlength` from 4 to 8",
                        "write the number of characters of the code, `maxlength=\"6\"`: Lingot draws one box per character, and the field sends the whole code in one parameter (of type `text`: a code may start with 0)",
                    );
                }
            }
            Some("rating") if name != "fieldset" => {
                if !get("aria-label").is_some_and(|x| x.2) {
                    return self.fail(
                        "E0518",
                        sp,
                        "a read `ui=\"rating\"` has no name",
                        "say the rating in words with `aria-label`, in the language of the page: `<span ui=\"rating\" aria-label=\"{{p.score}} out of 5\" data-rating=\"{{p.score}}\"></span>`; the stars are a drawing, a screen reader says the label",
                    );
                }
                let rest = self.src[self.i..].trim_start();
                let closes = rest
                    .strip_prefix("</")
                    .and_then(|r| r.get(..name.len()))
                    .is_some_and(|r| r.eq_ignore_ascii_case(name));
                if !closed && !closes {
                    return self.fail(
                        "E0517",
                        sp,
                        "a read `ui=\"rating\"` has content",
                        "leave it empty, `<span ui=\"rating\" aria-label=\"4 out of 5\" data-rating=\"4\"></span>`: Lingot draws the stars; write the number or the count of reviews beside it",
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// `data-rating` d'une note lue : un nombre littéral de 0 à 5, par
    /// demi-étoile, ou une valeur de la page.
    fn rating_value(&mut self, comp: Option<&'static str>, name: &str, value: &[TNode], at: Span) -> TResult<TNode> {
        if comp != Some("rating") || name == "fieldset" {
            return self.fail(
                "E0517",
                at,
                "`data-rating` outside a read `ui=\"rating\"`",
                "Lingot reads `data-rating` on `<span ui=\"rating\">` only, to draw its stars: move the attribute there, or remove it; in a `<fieldset ui=\"rating\">`, the checked radio button is the rating",
            );
        }
        match value {
            [TNode::Text(t)] => {
                let text = decode_attr(t).unwrap_or_else(|| t.clone());
                let halves = text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|x| x * 2.0)
                    .filter(|h| (0.0..=10.0).contains(h) && h.fract() == 0.0);
                match halves {
                    Some(h) => Ok(TNode::Text(format!("{h}"))),
                    None => self.fail(
                        "E0517",
                        at,
                        format!("`data-rating=\"{}\"` is not a rating", lingot_ui::shown(text.trim())),
                        "write a number from 0 to 5, by halves: `data-rating=\"3.5\"`; or a value of the page, `data-rating=\"{{p.score}}\"`, rounded to the nearest half star",
                    ),
                }
            }
            [TNode::Out { path, span, .. }] => Ok(TNode::Stars {
                path: path.clone(),
                span: *span,
            }),
            [] => self.fail(
                "E0517",
                at,
                "`data-rating=\"\"` is not a rating",
                "write a number from 0 to 5, by halves: `data-rating=\"3.5\"`; or a value of the page, `data-rating=\"{{p.score}}\"`, rounded to the nearest half star",
            ),
            _ => self.fail(
                "E0517",
                at,
                "`data-rating` mixes text and values",
                "write one number, `data-rating=\"3.5\"`, or one value of the page, `data-rating=\"{{p.score}}\"` (an `int` or a `decimal`, from 0 to 5)",
            ),
        }
    }

    /// `ui="scheduler"` (tranche 6) s'ouvre : son nom, ses textes, les
    /// paramètres de la page qui portent le jour et la vue.
    #[allow(clippy::too_many_arguments)]
    fn sched_open(
        &mut self,
        sp: Span,
        at: usize,
        closed: bool,
        named: bool,
        classes: &[&'static str],
        t6: &mut Vec<(&'static str, Vec<TNode>, Span)>,
        lang: Option<String>,
    ) -> TResult<()> {
        if self.sched.is_some() {
            return self.fail(
                "E0548",
                sp,
                "a `ui=\"scheduler\"` inside another",
                "write the two agendas side by side, each with its events",
            );
        }
        if closed {
            return self.fail("E0548", sp, "an empty `ui=\"scheduler\"`", SCHED_FIX);
        }
        if !named {
            return self.fail(
                "E0518",
                sp,
                "a `ui=\"scheduler\"` has no name",
                "name the agenda with `aria-label`, in the language of the page: `<div ui=\"scheduler\" aria-label=\"Team agenda\" ...>`; a screen reader announces it when the focus enters the agenda",
            );
        }
        let mut take = |a: &str| t6.iter().position(|x| x.0 == a).map(|k| t6.remove(k));
        let all = lingot_ui::components::SCHEDULER_LABELS;
        let fix = format!(
            "give the agenda its texts, in the language of the page, separated by `|`: `data-scheduler-labels=\"{}\"` (previous and next period, today, the three views, and what an empty period says; an eighth one, optional, is shown when the view returned as many rows as its `limit`: `|Some events are not shown`; a ninth one, optional, names the `+N` link of a crowded day after its number: `|more`)",
            all.join("|")
        );
        let labels = match take("data-scheduler-labels") {
            None => return self.fail("E0518", sp, "a `ui=\"scheduler\"` has no texts", fix),
            Some((_, v, at)) => match v.as_slice() {
                [TNode::Text(t)] => {
                    // Un huitième texte, facultatif : ce que dit l'agenda
                    // quand la vue a rendu autant de lignes que sa borne.
                    // Un neuvième : ce que dit « +N » après son nombre
                    // (rapport n° 65, n3).
                    let n = t.split('|').count();
                    if !(all.len()..=all.len() + 2).contains(&n) {
                        return self.fail(
                            "E0518",
                            at,
                            format!(
                                "`data-scheduler-labels` names {n} of the {} texts of an agenda",
                                all.len()
                            ),
                            fix,
                        );
                    }
                    if let Some(k) = t.split('|').position(blank_text) {
                        return self.fail(
                            "E0518",
                            at,
                            format!("text {} of `data-scheduler-labels` is empty", k + 1),
                            fix,
                        );
                    }
                    v
                }
                [TNode::Msg { .. }] => v,
                [] => return self.fail("E0518", at, "`data-scheduler-labels` is empty", fix),
                _ => {
                    return self.fail(
                        "E0518",
                        at,
                        "`data-scheduler-labels` reads a value of the page",
                        format!("{fix}; or one message, `data-scheduler-labels=\"{{{{t 'agenda.labels'}}}}\"`"),
                    );
                }
            },
        };
        let mut param = |a: &'static str, example: &str| -> Result<SchedPath, (Span, String, String)> {
            match take(a) {
                None => Ok(None),
                Some((_, v, at)) => match v.as_slice() {
                    [TNode::Out { path, span, .. }] if path.len() == 2 && path[0] == "params" => {
                        Ok(Some((path.clone(), *span)))
                    }
                    _ => Err((
                        at,
                        format!("`{a}` is not a parameter of the page"),
                        format!(
                            "name the parameter of the page that holds it, `{a}=\"{{{{params.{example}}}}}\"`: Lingot reads it, and writes the links that change it"
                        ),
                    )),
                },
            }
        };
        let date = param("data-scheduler-date", "day");
        let view = param("data-scheduler-view", "view");
        let (date, view) = match (date, view) {
            (Ok(d), Ok(v)) => (d, v),
            (Err(e), _) | (_, Err(e)) => return self.fail("E0548", e.0, e.1, e.2),
        };
        self.sched = Some(Sched {
            span: sp,
            at,
            tag_end: at,
            level: self.open_elems.len(),
            depth: self.depth,
            each: self.each_depth,
            date,
            view,
            labels,
            default_view: ["day", "month"]
                .into_iter()
                .find(|v| classes.contains(&format!("ui-scheduler-{v}").as_str()))
                .unwrap_or("week"),
            sunday: classes.contains(&"ui-scheduler-sunday"),
            lang,
            event: None,
        });
        Ok(())
    }

    /// Un élément s'ouvre : le lien d'un événement d'un agenda, ou un
    /// attribut d'agenda hors de sa place.
    fn sched_child(
        &mut self,
        name: &str,
        closed: bool,
        href: bool,
        class: bool,
        sp: Span,
        t6: Vec<(&'static str, Vec<TNode>, Span)>,
    ) -> TResult<Vec<(&'static str, Vec<TNode>, Span)>> {
        if let Some((a, _, at)) = t6.iter().find(|a| a.0.starts_with("data-scheduler-")) {
            return self.fail(
                "E0548",
                *at,
                format!("`{a}` outside a `ui=\"scheduler\"`"),
                format!("Lingot reads `{a}` on the element that carries `ui=\"scheduler\"` only: move the attribute there, or remove it"),
            );
        }
        let Some(s) = self.sched.clone().filter(|s| s.span != sp) else {
            return Ok(t6);
        };
        // `data-rating` n'est pas à l'agenda : il reste écrit.
        let (own, t6): (Vec<_>, Vec<_>) = t6.into_iter().partition(|a| a.0 == "data-rating");
        let direct = self.open_elems.len() + usize::from(closed) == s.level + 1;
        if !direct {
            if let Some((a, _, at)) = t6.first() {
                return self.fail(
                    "E0548",
                    *at,
                    format!("`{a}` inside the link of an event"),
                    "write `data-start`, `data-end` and `data-category` on the link of the event itself",
                );
            }
            // Rapport n° 64, m4 : le lien ne tient que du texte.
            let _ = own;
            return self.fail(
                "E0548",
                sp,
                format!("a `<{name}>` inside the link of an event"),
                "keep in the link the title of the event: text, values, `{{date}}`, `{{t}}` and `{{#if}}`; Lingot lays the event out in a box of a few lines, where an element has no room",
            );
        }
        let msg = if name != "a" || !href || closed {
            Some(format!(
                "a `<{name}>` in a `ui=\"scheduler\"` that is not the link of an event"
            ))
        } else if !t6.iter().any(|a| a.0 == "data-start") {
            Some("the link of an event has no `data-start`".to_string())
        } else if self.depth != s.depth + 1 || self.each_depth != s.each + 1 {
            Some("the link of an event is not right inside the `{{#each}}` of its `ui=\"scheduler\"`".to_string())
        } else if s.event.is_some() {
            Some("a second link in the loop of a `ui=\"scheduler\"`".to_string())
        } else if class {
            Some("`class` on the link of an event: Lingot draws it".to_string())
        } else {
            None
        };
        if let Some(msg) = msg {
            return self.fail("E0548", sp, msg, SCHED_FIX);
        }
        let one = |a: &str| -> Result<SchedPath, (Span, String)> {
            match t6.iter().find(|x| x.0 == a) {
                None => Ok(None),
                Some((_, v, at)) => match v.as_slice() {
                    [TNode::Out { path, span, .. }] => Ok(Some((path.clone(), *span))),
                    _ => Err((*at, format!("`{a}` is not one value of the event"))),
                },
            }
        };
        let (start, end, category) = match (one("data-start"), one("data-end"), one("data-category")) {
            (Ok(Some(a)), Ok(b), Ok(c)) => (a, b, c),
            (Err(e), ..) | (_, Err(e), _) | (.., Err(e)) => {
                return self.fail(
                    "E0548",
                    e.0,
                    e.1,
                    "write one value of the event in each: `data-start=\"{{m.starts_at}}\"` (a `timestamp`, or a `date` for a whole day), `data-end=\"{{m.ends_at}}\"`, `data-category=\"{{m.kind}}\"` (a text or an `enum`, for the color)",
                );
            }
            _ => return Ok(own),
        };
        if let Some(s) = &mut self.sched {
            s.event = Some((start, end, category));
        }
        Ok(own)
    }

    /// `ui="chart"` (14 décembre 2026) s'ouvre : son nom, ses textes, sa
    /// borne.
    #[allow(clippy::too_many_arguments)]
    fn chart_open(
        &mut self,
        sp: Span,
        at: usize,
        closed: bool,
        named: bool,
        classes: &[&'static str],
        t6: &mut Vec<(&'static str, Vec<TNode>, Span)>,
        lang: Option<String>,
    ) -> TResult<()> {
        if self.chart.is_some() || self.sched.is_some() {
            return self.fail(
                "E0549",
                sp,
                "a `ui=\"chart\"` inside another chart or an agenda",
                "write the two side by side, each with its own loop",
            );
        }
        if closed {
            return self.fail("E0549", sp, "an empty `ui=\"chart\"`", CHART_FIX);
        }
        // Rapport n° 69, A-m10 : là où le navigateur n'écrit pas d'élément
        // (le balisage se lit en texte ou disparaît), et là d'où il sort
        // un bloc.
        let own = self.open_elems.last().cloned().unwrap_or_default();
        let around = &self.open_elems[..self.open_elems.len().saturating_sub(1)];
        if let Some(e) = around.iter().find(|e| {
            matches!(
                e.as_str(),
                "textarea" | "option" | "optgroup" | "select" | "datalist" | "title" | "svg" | "template" | "noscript"
            )
        }) {
            // Rapport n° 70, B-m3 : `<template>` et `<noscript>` gardent
            // leur contenu hors de la page.
            let why = match e.as_str() {
                "template" => "a browser keeps the content of a `<template>` out of the page: the chart would never be shown".to_string(),
                "noscript" => "a browser shows the content of a `<noscript>` only without scripts, which a chart does not need: the chart would never be shown".to_string(),
                _ => format!("a browser shows no element in a `<{e}>` (the markup is read as text, or dropped)"),
            };
            return self.fail(
                "E0549",
                sp,
                format!("a `ui=\"chart\"` inside `<{e}>`"),
                format!("write the chart after the closing `</{e}>`, not inside: {why}"),
            );
        }
        if let Some(e) = around.last().filter(|e| {
            matches!(
                e.as_str(),
                "table" | "thead" | "tbody" | "tfoot" | "tr" | "colgroup" | "ul" | "ol" | "dl"
            )
        }) {
            let (cell, end) = match e.as_str() {
                "tr" => ("<td>", "</td>"),
                "ul" | "ol" => ("<li>", "</li>"),
                "dl" => ("<dd>", "</dd>"),
                _ => ("<tr><td>", "</td></tr>"),
            };
            return self.fail(
                "E0549",
                sp,
                format!("a `ui=\"chart\"` right inside `<{e}>`"),
                format!(
                    "wrap the chart: `{cell}<{own} ui=\"chart\" ...>...</{own}>{end}`; a browser moves out of a `<{e}>` what is not one of its own children"
                ),
            );
        }
        if own != "span"
            && let Some(e) = around.iter().find(|e| {
                matches!(
                    e.as_str(),
                    "p" | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "button"
                        | "span"
                        | "label"
                        | "summary"
                        | "legend"
                        // Rapport n° 70, B-m3 : les éléments de phrase, un
                        // lien (le graphique porte un `<details>`), `<pre>`
                        // et `<dt>`.
                        | "em"
                        | "strong"
                        | "small"
                        | "b"
                        | "i"
                        | "u"
                        | "s"
                        | "code"
                        | "kbd"
                        | "mark"
                        | "q"
                        | "cite"
                        | "abbr"
                        | "sub"
                        | "sup"
                        | "time"
                        | "a"
                        | "pre"
                        | "dt"
                )
            })
        {
            return self.fail(
                "E0549",
                sp,
                format!("a `<{own} ui=\"chart\">` inside `<{e}>`"),
                format!(
                    "write the chart after the closing `</{e}>`: a `<{e}>` holds text (a browser ends a `<p>` where a `<{own}>` starts, and a link cannot hold the data table a chart carries); inside a sentence, write a sparkline, `<span ui=\"chart sparkline\" aria-label=\"Sales, rising\">{{{{#each sales.rows as s}}}}<data data-y=\"{{{{s.amount}}}}\"></data>{{{{/each}}}}</span>`"
                ),
            );
        }
        let has = |c: &str| classes.contains(&c);
        let kind = [
            ("ui-chart-line", ChartKind::Line),
            ("ui-chart-area", ChartKind::Area),
            ("ui-chart-pie", ChartKind::Pie),
            ("ui-chart-donut", ChartKind::Donut),
            ("ui-chart-sparkline", ChartKind::Sparkline),
        ]
        .into_iter()
        .find(|k| has(k.0))
        .map_or(ChartKind::Bar, |k| k.1);
        if !named {
            return self.fail(
                "E0518",
                sp,
                "a `ui=\"chart\"` has no name",
                if kind == ChartKind::Sparkline {
                    "say what the sparkline shows with `aria-label`, in the language of the page: `<span ui=\"chart sparkline\" aria-label=\"Sales, last 12 months\">`; it is an image, and this is its text"
                } else {
                    "name the chart with `aria-label`, in the language of the page, or `aria-labelledby` and the `id` of its heading: `<figure ui=\"chart\" aria-label=\"Sales by month\" ...>`; add `aria-describedby` for a sentence that says what to see in it"
                },
            );
        }
        let mut take = |a: &str| t6.iter().position(|x| x.0 == a).map(|k| t6.remove(k));
        let all = lingot_ui::components::CHART_LABELS;
        let most = all.len() + lingot_ui::components::CHART_LABELS_MORE;
        let fix = format!(
            "give the chart its texts, in the language of the page, separated by `|`: `data-chart-labels=\"{}\"` (the name of the axis, the name of the value, the title of the table of the data, and what an empty chart says; two more, optional: what names the smallest series or parts grouped past {}, and what names a `null` `data-x` or `data-series`: `|Other|None`)",
            all.join("|"),
            lingot_ui::components::CHART_SERIES
        );
        let labels = match take("data-chart-labels") {
            Some((_, _, at)) if kind == ChartKind::Sparkline => {
                return self.fail(
                    "E0549",
                    at,
                    "`data-chart-labels` on a sparkline",
                    "remove it: a sparkline writes no text, its `aria-label` says what it shows",
                );
            }
            None if kind == ChartKind::Sparkline => Vec::new(),
            None => return self.fail("E0518", sp, "a `ui=\"chart\"` has no texts", fix),
            Some((_, v, at)) => match v.as_slice() {
                [TNode::Text(t)] => {
                    let n = t.split('|').count();
                    if !(all.len()..=most).contains(&n) {
                        return self.fail(
                            "E0518",
                            at,
                            format!(
                                "`data-chart-labels` names {n} texts, a chart takes {} to {most}",
                                all.len()
                            ),
                            fix,
                        );
                    }
                    if let Some(k) = t.split('|').position(blank_text) {
                        return self.fail(
                            "E0518",
                            at,
                            format!("text {} of `data-chart-labels` is empty", k + 1),
                            fix,
                        );
                    }
                    v
                }
                [TNode::Msg { .. }] => v,
                [] => return self.fail("E0518", at, "`data-chart-labels` is empty", fix),
                _ => {
                    return self.fail(
                        "E0518",
                        at,
                        "`data-chart-labels` reads a value of the page",
                        format!("{fix}; or one message, `data-chart-labels=\"{{{{t 'chart.labels'}}}}\"`"),
                    );
                }
            },
        };
        let max = match take("data-chart-max") {
            None => None,
            Some((_, v, at)) => {
                let n = match v.as_slice() {
                    [TNode::Text(t)] => t.trim().parse::<usize>().ok(),
                    _ => None,
                };
                match n {
                    Some(n) if (1..=lingot_ui::components::CHART_MAX_DECLARED).contains(&n) => Some((n, at)),
                    _ => {
                        return self.fail(
                            "E0549",
                            at,
                            "`data-chart-max` is not a number of points",
                            format!(
                                "write how many points the chart may draw, a whole number from 1 to {}: `data-chart-max=\"1000\"`; without it, a chart draws {} points at most",
                                lingot_ui::components::CHART_MAX_DECLARED,
                                lingot_ui::components::CHART_MAX_POINTS
                            ),
                        );
                    }
                }
            }
        };
        self.chart = Some(ChartOpen {
            span: sp,
            at,
            tag_end: at,
            level: self.open_elems.len(),
            depth: self.depth,
            each: self.each_depth,
            labels,
            kind,
            horizontal: has("ui-chart-horizontal"),
            stacked: has("ui-chart-stacked"),
            zero: has("ui-chart-from-zero"),
            size: if has("ui-chart-sm") {
                0
            } else if has("ui-chart-lg") {
                2
            } else {
                1
            },
            max,
            lang,
            point: None,
            loops: 0,
            in_else: false,
        });
        Ok(())
    }

    /// Un élément s'ouvre : le point d'un graphique, ou un attribut de
    /// graphique hors de sa place. Rend ce que le graphique ne lit pas.
    fn chart_child(
        &mut self,
        name: &str,
        closed: bool,
        sp: Span,
        t6: Vec<(&'static str, Vec<TNode>, Span)>,
    ) -> TResult<Vec<(&'static str, Vec<TNode>, Span)>> {
        if let Some((a, _, at)) = t6.iter().find(|a| a.0.starts_with("data-chart-")) {
            return self.fail(
                "E0549",
                *at,
                format!("`{a}` outside a `ui=\"chart\"`"),
                format!("Lingot reads `{a}` on the element that carries `ui=\"chart\"` only: move the attribute there, or remove it"),
            );
        }
        let Some(s) = self.chart.clone().filter(|s| s.span != sp) else {
            // Un point hors de tout graphique ne dessine rien (rapport
            // n° 69, A-m10).
            if name == "data" && self.chart.is_none() && t6.iter().any(|a| a.0 == "data-y") {
                return self.fail("E0549", sp, "the point of a chart outside a `ui=\"chart\"`", CHART_FIX);
            }
            return Ok(t6);
        };
        const OWN: [&str; 3] = ["data-x", "data-y", "data-series"];
        let (own, rest): (Vec<_>, Vec<_>) = t6.into_iter().partition(|a| OWN.contains(&a.0));
        let direct = self.open_elems.len() + usize::from(closed) == s.level + 1;
        if s.in_else {
            return self.fail(
                "E0549",
                sp,
                "`{{else}}` in the loop of a `ui=\"chart\"`",
                ELSE_IN_CHART_FIX,
            );
        }
        let msg = if name != "data" || !direct {
            Some(format!("a `<{name}>` in a `ui=\"chart\"` that is not a point"))
        } else if !own.iter().any(|a| a.0 == "data-y") {
            Some("the point of a chart has no `data-y`".to_string())
        } else if self.depth != s.depth + 1 || self.each_depth != s.each + 1 {
            Some("the point of a chart is not right inside the `{{#each}}` of its `ui=\"chart\"`".to_string())
        } else if s.point.is_some() && s.loops > 1 {
            Some("a second `{{#each}}` in a `ui=\"chart\"`".to_string())
        } else if s.point.is_some() {
            Some("a second `<data>` in the loop of a `ui=\"chart\"`".to_string())
        } else if let Some((a, ..)) = rest.first() {
            Some(format!("`{a}` on the point of a chart"))
        } else {
            None
        };
        if let Some(msg) = msg {
            return self.fail("E0549", sp, msg, CHART_FIX);
        }
        let one = |a: &str| -> Result<SchedPath, (Span, String)> {
            match own.iter().find(|x| x.0 == a) {
                None => Ok(None),
                Some((_, v, at)) => match v.as_slice() {
                    [TNode::Out { path, span, .. }] => Ok(Some((path.clone(), *span))),
                    _ => Err((*at, format!("`{a}` is not one value of the row"))),
                },
            }
        };
        let (x, y, series) = match (one("data-x"), one("data-y"), one("data-series")) {
            (Ok(x), Ok(Some(y)), Ok(c)) => (x, y, c),
            (Err(e), ..) | (_, Err(e), _) | (.., Err(e)) => {
                return self.fail(
                    "E0549",
                    e.0,
                    e.1,
                    "write one value of the row in each, and nothing else: `data-x=\"{{s.month}}\"` (what the axis shows: a text, an `enum`, a `date`, a `timestamp` or a number), `data-y=\"{{s.amount}}\"` (an `int` or a `decimal`), `data-series=\"{{s.region}}\"` (a text or an `enum`: one color each)",
                );
            }
            _ => return Ok(rest),
        };
        if let Some(c) = &mut self.chart {
            c.point = Some((x, y, series));
        }
        Ok(rest)
    }

    /// `ui="chart"` se ferme : sa balise et la boucle de ses points
    /// deviennent un nœud que le serveur écrit.
    fn chart_close(&mut self, s: ChartOpen, out: &mut Vec<TNode>) -> TResult<()> {
        if self.depth != s.depth || out.len() < s.tag_end || s.tag_end <= s.at {
            return self.fail(
                "E0549",
                s.span,
                "a `ui=\"chart\"` is closed in another block",
                "open and close the chart in the same block, outside `{{#if}}` and `{{#each}}` halves",
            );
        }
        let mut open = out.split_off(s.at);
        let inner = open.split_off(s.tag_end - s.at);
        let mut each = None;
        for n in inner {
            match n {
                TNode::Text(t) if t.trim().is_empty() => {}
                TNode::Each {
                    list, var, body, els, ..
                } if each.is_none() => each = Some((list, var, body, els)),
                _ => {
                    return self.fail(
                        "E0549",
                        s.span,
                        "a `ui=\"chart\"` holds something else than the loop of its points",
                        CHART_FIX,
                    );
                }
            }
        }
        let (Some((list, var, body, els)), Some((x, y, series))) = (each, s.point) else {
            return self.fail("E0549", s.span, "a `ui=\"chart\"` without points", CHART_FIX);
        };
        if !els.is_empty() {
            return self.fail(
                "E0549",
                s.span,
                "`{{else}}` in the loop of a `ui=\"chart\"`",
                ELSE_IN_CHART_FIX,
            );
        }
        // Le point ne porte rien d'autre : la balise vide, une fois lus
        // ses trois attributs.
        let flat: String = body
            .iter()
            .map(|n| match n {
                TNode::Text(t) => t.as_str(),
                _ => "\u{1}",
            })
            .collect();
        let flat: String = flat.split_whitespace().collect();
        if !matches!(flat.as_str(), "<data></data>" | "<data/>") {
            return self.fail(
                "E0549",
                s.span,
                "the point of a chart holds more than its three values",
                "leave the `<data>` empty and give it `data-x`, `data-y` and `data-series` only: `<data data-x=\"{{s.month}}\" data-y=\"{{s.amount}}\"></data>`; what a point says is drawn by Lingot",
            );
        }
        let fault = match s.kind {
            ChartKind::Pie | ChartKind::Donut if series.is_some() => Some((
                format!("`data-series` on a `{}` chart", s.kind.name()),
                "a pie has one ring: name each part with `data-x` and remove `data-series`; for parts of several wholes, write `ui=\"chart bar stacked\"`",
            )),
            ChartKind::Sparkline if series.is_some() => Some((
                "`data-series` on a sparkline".to_string(),
                "a sparkline draws one line: remove `data-series`, or write one `<span ui=\"chart sparkline\">` per series",
            )),
            ChartKind::Sparkline => None,
            _ if x.is_none() => Some((
                "the point of a chart has no `data-x`".to_string(),
                "say what the axis shows, `data-x=\"{{s.month}}\"`: a text, an `enum`, a `date`, a `timestamp` or a number of the row; only a sparkline goes without",
            )),
            _ => None,
        };
        if let Some((msg, fix)) = fault {
            return self.fail("E0549", s.span, msg, fix);
        }
        out.push(TNode::Chart(Box::new(Chart {
            open,
            list,
            var,
            x,
            y,
            series,
            labels: s.labels,
            kind: s.kind,
            horizontal: s.horizontal,
            stacked: s.stacked,
            zero: s.zero,
            size: s.size,
            max: s.max,
            lang: s.lang,
            span: s.span,
        })));
        Ok(())
    }

    /// `ui="scheduler"` se ferme : sa balise, la boucle de ses événements
    /// et leur lien deviennent un nœud que le serveur écrit.
    fn sched_close(&mut self, s: Sched, out: &mut Vec<TNode>) -> TResult<()> {
        if self.depth != s.depth || out.len() < s.tag_end || s.tag_end <= s.at {
            return self.fail(
                "E0548",
                s.span,
                "a `ui=\"scheduler\"` is closed in another block",
                "open and close the agenda in the same block, outside `{{#if}}` and `{{#each}}` halves",
            );
        }
        let mut tag = out.split_off(s.at);
        let inner = tag.split_off(s.tag_end - s.at);
        let mut each = None;
        for n in inner {
            match n {
                TNode::Text(t) if t.trim().is_empty() => {}
                TNode::Each {
                    list, var, body, els, ..
                } if each.is_none() => each = Some((list, var, body, els)),
                _ => {
                    return self.fail(
                        "E0548",
                        s.span,
                        "a `ui=\"scheduler\"` holds something else than the loop of its events",
                        SCHED_FIX,
                    );
                }
            }
        }
        let (Some((list, var, mut body, els)), Some((start, end, category))) = (each, s.event) else {
            return self.fail("E0548", s.span, "a `ui=\"scheduler\"` without events", SCHED_FIX);
        };
        if !els.is_empty() {
            return self.fail(
                "E0548",
                s.span,
                "`{{else}}` in the loop of a `ui=\"scheduler\"`",
                "remove the `{{else}}` half: Lingot shows the period even when it holds no event, and says so with the last text of `data-scheduler-labels`",
            );
        }
        fn plain(nodes: &[TNode]) -> bool {
            nodes.iter().all(|n| match n {
                TNode::Text(_)
                | TNode::Out { .. }
                | TNode::Fmt { .. }
                | TNode::Msg { .. }
                | TNode::LangPrefix { .. } => true,
                TNode::If { then, els, .. } => plain(then) && plain(els),
                _ => false,
            })
        }
        if !plain(&body) {
            return self.fail(
                "E0548",
                s.span,
                "the link of an event holds more than text and values",
                "keep in the link the title of the event: text, values, `{{date}}`, `{{t}}` and `{{#if}}`; no form, inclusion or loop",
            );
        }
        // Rapport n° 64, m4 : un lien sans rien à lire est un événement
        // sans nom.
        // Le corps tient la balise du lien : le titre est ce qui sépare son
        // `>` de `</a>`.
        let flat: String = body
            .iter()
            .map(|n| match n {
                TNode::Text(t) => t.as_str(),
                _ => "\u{1}",
            })
            .collect();
        let title = flat.trim_end().strip_suffix("</a>").unwrap_or(&flat).trim_end();
        if title.ends_with('>') || !has_content(&body) {
            return self.fail(
                "E0548",
                s.span,
                "the link of an event is empty",
                "write the title of the event in its link, `<a href=\"/meetings/{{m.id}}\" data-start=\"{{m.starts_at}}\">{{m.title}}</a>`: it is what the agenda shows, and the name of the link",
            );
        }
        if let Some(TNode::Text(t)) = body.first_mut() {
            *t = t.trim_start().to_string();
        }
        if let Some(TNode::Text(t)) = body.last_mut() {
            *t = t.trim_end().to_string();
        }
        let (mut open, mut rest) = (Vec::new(), Vec::new());
        for n in tag {
            let cut = match &n {
                TNode::Text(t) if rest.is_empty() => ["week", "day", "month"].into_iter().find_map(|v| {
                    let class = format!(" ui-scheduler-{v}");
                    t.find(&class).map(|i| (i, class.len()))
                }),
                _ => None,
            };
            match (cut, n) {
                (Some((i, len)), TNode::Text(t)) => {
                    open.push(TNode::Text(t[..i].to_string()));
                    rest.push(TNode::Text(t[i + len..].to_string()));
                }
                (_, n) if rest.is_empty() => open.push(n),
                (_, n) => rest.push(n),
            }
        }
        out.push(TNode::Scheduler(Box::new(Scheduler {
            open,
            rest,
            list,
            var,
            body,
            start,
            end,
            category,
            date: s.date,
            view: s.view,
            labels: s.labels,
            default_view: s.default_view,
            sunday: s.sunday,
            lang: s.lang,
            span: s.span,
        })));
        Ok(())
    }

    /// Un lieu d'une carte : `<a href data-lat data-lon>` dans un
    /// `ui="map"` (E0546).
    fn place_rules(&mut self, name: &str, place: (Option<Span>, Option<Span>), href: bool, tag: Span) -> TResult<()> {
        let Some(sp) = place.0.or(place.1) else {
            return Ok(());
        };
        let fault = if name != "a" || !href {
            Some(format!("`data-lat` and `data-lon` on a `<{name}>` that is not a link"))
        } else if place.0.is_none() || place.1.is_none() {
            Some("a place has `data-lat` or `data-lon`, not both".to_string())
        } else if self.map.is_none() {
            Some("a place (`data-lat`, `data-lon`) outside a `ui=\"map\"`".to_string())
        } else {
            None
        };
        if let Some(msg) = fault {
            return self.fail("E0546", sp, msg, MAP_PLACES_FIX);
        }
        let _ = tag;
        if let Some(m) = &mut self.map {
            m.2 += 1;
        }
        Ok(())
    }

    /// `ui="map"` (10 décembre 2026) : un nom, ses textes, sa vue de
    /// départ ; ni dans une zone `lingot-live` (sauf elle-même), ni dans
    /// une autre carte.
    fn map_rules(
        &mut self,
        sp: Span,
        closed: bool,
        seen: &[String],
        labels: &Option<(bool, Option<String>)>,
        view: &Option<(Option<String>, Span)>,
    ) -> TResult<()> {
        let has = |a: &str| seen.iter().any(|s| s == a);
        if self.map.is_some_and(|m| m.0 != sp) {
            return self.fail(
                "E0546",
                sp,
                "a `ui=\"map\"` inside another map",
                "write the two maps side by side: each one shows the places of its own list",
            );
        }
        if self.live.is_some() && !has("lingot-live") {
            return self.fail(
                "E0546",
                sp,
                "a `ui=\"map\"` inside a `lingot-live` zone",
                "put `lingot-live` on the map itself, `<div ui=\"map\" lingot-live ...>`: the map then redraws its markers from the list read again, instead of being rewritten",
            );
        }
        let fix = format!(
            "give the map its texts, in the language of the page, separated by `|`: `data-map-labels=\"{}\"` (zoom in, zoom out, close the bubble of a place, number of places shown: `#` is the number)",
            lingot_ui::components::MAP_LABELS.join("|")
        );
        match labels {
            None => return self.fail("E0518", sp, "a `ui=\"map\"` has no labels", fix),
            Some((false, _)) => return self.fail("E0518", sp, "`data-map-labels` is empty", fix),
            Some((true, Some(v))) if v == "\u{0}" => {
                return self.fail("E0518", sp, "`data-map-labels` reads a value of the page", fix);
            }
            Some((true, Some(v))) => {
                let parts: Vec<&str> = v.split('|').collect();
                let n = lingot_ui::components::MAP_LABELS.len();
                if parts.len() != n || parts.iter().any(|p| blank_text(p)) || !parts[n - 1].contains('#') {
                    return self.fail(
                        "E0518",
                        sp,
                        format!(
                            "`data-map-labels` names {} of the {n} texts of a map, or its last text has no `#`",
                            parts.iter().filter(|p| !blank_text(p)).count()
                        ),
                        fix,
                    );
                }
            }
            Some((true, None)) => {}
        }
        if let Some((v, vsp)) = view {
            let ok = v.as_deref().is_some_and(|v| {
                let n: Vec<Option<f64>> = v.split(',').map(|x| x.trim().parse::<f64>().ok()).collect();
                matches!(n.as_slice(), [Some(lat), Some(lon), Some(z)]
                    if lat.abs() <= 90.0 && lon.abs() <= 180.0 && (0.0..=19.0).contains(z) && z.fract() == 0.0)
            });
            if !ok {
                return self.fail(
                    "E0546",
                    *vsp,
                    "`data-map-view` is not `latitude,longitude,zoom`",
                    "write the view the map opens on literally, `data-map-view=\"48.8566,2.3522,12\"` (degrees, then a zoom from 0 to 19); without it the map shows all its places",
                );
            }
        }
        if closed {
            return self.fail("E0546", sp, "a `ui=\"map\"` holds no place", MAP_PLACES_FIX);
        }
        self.map = Some((sp, 1, 0));
        Ok(())
    }

    /// L'hôte d'un module client (10 décembre 2026) : `lingot-module`
    /// nomme un fichier de `client/`, `lingot-data` un chargement de la
    /// page, `lingot-actions` les actions qu'il appelle. Forme jugée ici
    /// (E0544), noms par le vérificateur.
    fn module_host(
        &mut self,
        element: &str,
        attrs: [Option<(String, Span)>; 3],
        closed: bool,
        seen: &[String],
        tag: Span,
    ) -> TResult<Option<TNode>> {
        let [module, data, actions] = attrs;
        let Some((name, sp)) = module else {
            if let Some((_, sp)) = data.or(actions) {
                return self.fail(
                    "E0544",
                    sp,
                    "`lingot-data` or `lingot-actions` without `lingot-module`",
                    MODULE_FORM_FIX,
                );
            }
            return Ok(None);
        };
        let ident = |s: &str| {
            s.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        let own_zone = seen.iter().any(|s| s == "lingot-live");
        let fault = if !MODULE_HOSTS.contains(&element) || closed {
            Some(format!("`lingot-module` on `<{element}>`"))
        } else if !ident(&name) {
            Some(format!(
                "`lingot-module=\"{}\"` is not a module name",
                lingot_ui::shown(&name)
            ))
        } else if data.as_ref().is_some_and(|d| !ident(&d.0)) {
            Some("`lingot-data` is not the name of a load".to_string())
        } else if actions
            .as_ref()
            .is_some_and(|a| a.0.is_empty() || a.0.split_ascii_whitespace().any(|x| !ident(x)))
        {
            Some("`lingot-actions` is not a list of action names".to_string())
        } else if self.depth > 1 {
            Some("`lingot-module` inside `{{#if}}` or `{{#each}}`".to_string())
        } else if self.live.is_some() && !own_zone {
            Some("`lingot-module` inside a `lingot-live` zone".to_string())
        } else if seen.iter().any(|s| s == "ui") {
            Some("`lingot-module` on a `ui` component".to_string())
        } else {
            None
        };
        if let Some(msg) = fault {
            return self.fail("E0544", sp, msg, MODULE_FORM_FIX);
        }
        let _ = tag;
        let mut names: Vec<String> = Vec::new();
        for a in actions.iter().flat_map(|a| a.0.split_ascii_whitespace()) {
            if !names.iter().any(|n| n == a) {
                names.push(a.to_string());
            }
        }
        let data = data.map(|d| d.0);
        self.modules.push(ModuleUse {
            name,
            data: data.clone(),
            actions: names.clone(),
            span: sp,
        });
        Ok(Some(TNode::Module {
            data,
            actions: names,
            span: sp,
        }))
    }

    /// Interface riche, tranche 3 : la forme d'un sélecteur et ses textes.
    fn picker_rules(
        &mut self,
        e: &lingot_ui::components::Expanded,
        sp: Span,
        seen: &[String],
        labels: &Option<(&'static str, bool, Option<String>)>,
    ) -> TResult<()> {
        let multi = e.component == "multiselect";
        let has = |a: &str| seen.iter().any(|s| s == a);
        if multi && !has("multiple") {
            return self.fail(
                "E0517",
                sp,
                "`ui=\"multiselect\"` on a `<select>` without `multiple`",
                "write `<select multiple ui=\"multiselect\" name=\"tags\">`: the field sends several values, that a `json` parameter receives; for one value, `ui=\"select filter\"`",
            );
        }
        if !multi && has("multiple") {
            return self.fail(
                "E0517",
                sp,
                "`ui=\"reference\"` on a `<select multiple>`",
                "a reference names one row: remove `multiple`; to choose several options of the page, use `ui=\"multiselect\"`",
            );
        }
        for a in ["size", "data-reference", "data-lingot-picker"] {
            if has(a) {
                return self.fail(
                    "E0517",
                    sp,
                    format!("`{a}` on a `ui=\"{}\"`", e.component),
                    if a == "size" {
                        "remove `size`: the module shows the chosen values and a list that scrolls".to_string()
                    } else {
                        format!("remove `{a}`: Lingot writes it (the view is the word after `reference`)")
                    },
                );
            }
        }
        if self.live.is_some() {
            return self.fail(
                "E0517",
                sp,
                format!("a `ui=\"{}\"` inside a `lingot-live` zone", e.component),
                "a live zone is rewritten when its data changes, and the choice in progress would be lost: put the form outside the zone",
            );
        }
        let (attr, parts, count) = if multi {
            ("data-multiselect-labels", lingot_ui::components::MULTISELECT_LABELS, 3)
        } else {
            ("data-reference-labels", lingot_ui::components::REFERENCE_LABELS, 2)
        };
        let fix = format!(
            "name its {} texts in the language of the page, separated by `|`, `#` standing for the number of results: `{attr}=\"{}\"` (or a message, `{{{{t 'picker.labels'}}}}`)",
            parts.len(),
            parts.join("|")
        );
        match labels {
            Some((a, true, v)) if *a == attr => {
                if let Some(v) = v {
                    let got: Vec<&str> = v.split('|').collect();
                    if got.len() != parts.len() || got.iter().any(|p| blank_text(p)) || !got[count].contains('#') {
                        return self.fail(
                            "E0518",
                            sp,
                            format!(
                                "`{attr}` must name {} texts, the {} holding `#`",
                                parts.len(),
                                if count == 3 { "fourth" } else { "third" }
                            ),
                            fix,
                        );
                    }
                }
            }
            Some((a, false, _)) if *a == attr => {
                return self.fail("E0518", sp, format!("`{attr}` is empty"), fix);
            }
            _ => {
                return self.fail("E0518", sp, format!("a `ui=\"{}\"` has no `{attr}`", e.component), fix);
            }
        }
        if let Some(view) = e.arg.as_ref().filter(|_| !multi) {
            self.references.push((view.clone(), sp));
        }
        self.filters.push(sp);
        Ok(())
    }

    /// Règles des composants de la tranche 2, avant le rendu : attributs
    /// posés par Lingot, place de l'infobulle, nom et `id` des surcouches.
    fn ui_rules(
        &mut self,
        e: &lingot_ui::components::Expanded,
        sp: Span,
        element: &str,
        seen: &[String],
        labelled: bool,
        has_id: bool,
    ) -> TResult<()> {
        if e.svg.is_some() {
            if let Some(a) = seen
                .iter()
                .find(|s| lingot_ui::components::ICON_ATTRS.contains(&s.as_str()))
            {
                return self.fail(
                    "E0517",
                    sp,
                    format!("`{a}` on an icon: Lingot sets it"),
                    "remove it: Lingot writes the size, the drawing and `aria-hidden` of an icon; size it with an option (`small`, `large`, `xlarge`) or a class (`size-5`), color it with `text-*`, and name it with `aria-label` if it is not decorative",
                );
            }
            if let Some(i) = self.interactive.last_mut() {
                i.icons += 1;
            }
            if labelled {
                self.mark_text();
            } else if let Some(i) = self.interactive.last_mut() {
                i.icon = true;
            }
        }
        // Rapport n° 47, M6 : l'infobulle est un enfant direct d'un bouton
        // ou d'un lien (la feuille la montre au survol de son parent).
        let tip_parent = self
            .interactive
            .last()
            .filter(|i| matches!(i.name.as_str(), "button" | "a" | "summary"))
            .map(|i| (i.name == "button" || i.name == "a") && i.inner == 0);
        match e.component {
            "tooltip" if tip_parent != Some(true) => {
                return self.fail(
                    "E0517",
                    sp,
                    if tip_parent.is_none() {
                        "a tooltip outside a `<button>` or `<a>`"
                    } else {
                        "a tooltip that is not a direct child of its `<button>` or `<a>`"
                    },
                    "put the `<span ui=\"tooltip\">` right inside the button or link it describes, after its content, not in another element: `<button ui=\"button text\"><svg ui=\"icon trash\"></svg><span ui=\"tooltip\">Delete</span></button>`; it shows on hover and keyboard focus",
                );
            }
            "dialog" | "drawer" | "menu" | "popover" if !has_id => {
                return self.fail(
                    "E0517",
                    sp,
                    format!("a `ui=\"{}\"` element has no literal `id`", e.component),
                    if matches!(e.component, "dialog" | "drawer") {
                        "give it a literal `id` and open it with a button that names it: `<dialog ui=\"dialog\" id=\"confirm\">` and `<button commandfor=\"confirm\" command=\"show-modal\">`"
                    } else {
                        "give it a literal `id` and open it with a button that names it: `<div ui=\"menu\" id=\"account\">` and `<button popovertarget=\"account\">`"
                    },
                );
            }
            // 9 décembre 2026 (catalogue des composants) : dans une boucle,
            // chaque ligne répéterait le même `id`, et le bouton de chaque
            // ligne ouvrirait la surcouche de la première (un dialogue de
            // suppression supprimerait la mauvaise ligne).
            "dialog" | "drawer" | "menu" | "popover" if self.each_depth > 0 => {
                return self.fail(
                    "E0517",
                    sp,
                    format!("a `ui=\"{}\"` inside `{{{{#each}}}}`", e.component),
                    // Rapport n° 50, B6 : la correction d'un menu ou d'un
                    // popover n'est pas celle d'un dialogue de confirmation.
                    if matches!(e.component, "dialog" | "drawer") {
                        "every row would repeat its `id`, and the button of every row would open the first row's: put it on the page of one row (`page \"/notes/{id}\"`, a hidden field `value=\"{{note.id}}\"` in its form), or confirm inside the row with `<details><summary>Delete</summary><form lingot-action=\"...\">...</form></details>`"
                    } else {
                        "every row would repeat its `id`, and the button of every row would open the first row's: write the row's actions as links or buttons in the row itself (`<a ui=\"button text small\" href=\"/notes/{{n.id}}\">Edit</a>`), keep one menu outside the list, or move the menu to the page of one row"
                    },
                );
            }
            // Rapport n° 50, B4 : un état vide se montre quand la liste est
            // vide, pas à chaque ligne.
            "empty" if self.in_each_body => {
                return self.fail(
                    "E0517",
                    sp,
                    "a `ui=\"empty\"` in the body of `{{#each}}`: it would show once per row",
                    "move it to the `{{else}}` of the loop, shown when the list is empty: `{{#each notes.rows as n}}<li>{{n.title}}</li>{{else}}<li ui=\"empty\">No note yet.</li>{{/each}}`",
                );
            }
            // Rapport n° 50, B5 : un lien sans `href` n'est ni focalisable ni
            // annoncé comme un lien.
            "button" if element == "a" && !seen.iter().any(|a| a == "href") => {
                return self.fail(
                    "E0517",
                    sp,
                    "an `<a ui=\"button\">` has no `href`",
                    "give the link its page (`<a ui=\"button\" href=\"/notes\">`), or write a `<button ui=\"button\">` to send a form or open a dialog: a link without `href` cannot be reached with the keyboard",
                );
            }
            "dialog" | "drawer" if !labelled => {
                return self.fail(
                    "E0518",
                    sp,
                    format!("a `ui=\"{}\"` has no name", e.component),
                    "name it with `aria-labelledby` toward its title (`<dialog ui=\"dialog\" id=\"confirm\" aria-labelledby=\"confirm-title\"><h2 id=\"confirm-title\">...</h2>`), or `aria-label`: a screen reader announces it when it opens",
                );
            }
            _ => {}
        }
        Ok(())
    }

    /// `command` et `commandfor` sur un bouton : une commande du navigateur
    /// (aucun JavaScript), et le repli des navigateurs qui ne les
    /// connaissent pas : `popovertarget` vers la même cible, qu'un
    /// `ui="dialog"` ou `ui="drawer"` accepte (il est aussi un `popover`).
    /// La cible est un `id` littéral, jugé sur la page (rapport n° 47, M8).
    fn commands(
        &mut self,
        name: &str,
        command: Option<&(Option<String>, Span)>,
        commandfor: Option<&(Vec<TNode>, Span)>,
        seen: &[String],
        parts: &mut Vec<TNode>,
        tag_span: Span,
    ) -> TResult<()> {
        let at = command.map(|c| c.1).or(commandfor.map(|c| c.1)).unwrap_or(tag_span);
        if name != "button" {
            return self.fail(
                "E0501",
                at,
                format!("`command` and `commandfor` on `<{name}>`"),
                "put them on a `<button type=\"button\">`: only a button invokes a command",
            );
        }
        let (Some((cmd, csp)), Some((target, tsp))) = (command, commandfor) else {
            return self.fail(
                "E0501",
                at,
                "a button with `command` or `commandfor` needs both",
                "write the command and its target: `<button commandfor=\"confirm\" command=\"show-modal\">`",
            );
        };
        let list = COMMANDS.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ");
        let Some(cmd) = cmd.as_deref() else {
            return self.fail(
                "E0501",
                *csp,
                "a command cannot be interpolated",
                format!("write the command literally, one of {list}; to vary it with the data, write two buttons in `{{{{#if}}}}` and `{{{{else}}}}`"),
            );
        };
        let Some(cmd) = COMMANDS.iter().copied().find(|c| *c == cmd) else {
            let shown = lingot_ui::shown(cmd);
            return self.fail(
                "E0501",
                *csp,
                if shown.starts_with("--") {
                    format!("custom command `{shown}`: only the commands of the browser are allowed")
                } else {
                    format!("unknown command `{shown}`")
                },
                format!("use a command of the browser, literally: {list}"),
            );
        };
        let id = match target.as_slice() {
            [] => Some(String::new()),
            [TNode::Text(t)] => decode_attr(t).map(|v| v.trim().to_string()),
            _ => None,
        };
        let Some(id) = id else {
            return self.fail(
                "E0501",
                *tsp,
                "`commandfor` holds an interpolation",
                "name the `id` of the dialog literally, `commandfor=\"confirm\"`: Lingot checks that the page has it; a dialog lives outside `{{#each}}`, on the page of one row",
            );
        };
        if id.is_empty() {
            return self.fail(
                "E0501",
                *tsp,
                "`commandfor` is empty",
                "name the `id` of the dialog the button opens or closes: `commandfor=\"confirm\"`",
            );
        }
        if let Some(a) = ["popovertarget", "popovertargetaction"]
            .iter()
            .find(|a| seen.iter().any(|s| s == *a))
        {
            return self.fail(
                "E0501",
                at,
                format!("`{a}` on a button with a command: Lingot sets it"),
                "remove it: Lingot adds `popovertarget` and `popovertargetaction` to the same target, for browsers without commands",
            );
        }
        self.targets.push(TargetUse {
            id: id.clone(),
            command: Some(cmd),
            span: *csp,
        });
        let action = match cmd {
            "show-modal" | "show-popover" => "show",
            "close" | "request-close" | "hide-popover" => "hide",
            _ => "toggle",
        };
        let closing = matches!(parts.last(), Some(TNode::Text(t)) if t == " /");
        let end = if closing { parts.pop() } else { None };
        parts.push(TNode::Text(" popovertarget=\"".into()));
        parts.extend(target.iter().cloned());
        parts.push(TNode::Text(format!("\" popovertargetaction=\"{action}\"")));
        parts.extend(end);
        Ok(())
    }

    /// Fin d'un bloc : un message `ui="error"` ouvert dans ce bloc devait
    /// s'y fermer.
    fn zone_closed_here(&mut self) -> TResult<()> {
        if let Some(z) = &self.error_zone
            && z.depth == self.depth
        {
            let (sp, el) = (z.span, z.element.clone());
            return self.fail(
                "E0518",
                sp,
                format!("the `ui=\"error\"` element `<{el}>` is not closed in its block"),
                format!(
                    "close it with `</{el}>` before `{{{{else}}}}`, `{{{{/if}}}}` or `{{{{/each}}}}`: Lingot shows the whole element only when the form failed on its field"
                ),
            );
        }
        Ok(())
    }

    /// Fin de l'analyse : chaque champ `ui` a un libellé (E0518), et son
    /// `aria-describedby` nomme son message d'erreur s'il en a un.
    fn finish_controls(&mut self, nodes: &mut [TNode]) {
        if self.errs.is_empty()
            && let Some(z) = &self.error_zone
        {
            let sp = z.span;
            let el = z.element.clone();
            self.errs.push(Diagnostic::new(
                "E0518",
                self.file_name,
                sp,
                format!("the `ui=\"error\"` element `<{el}>` is never closed"),
                format!("close it with `</{el}>` in the same block"),
            ));
        }
        // Rapport n° 48, B3.7 : un `<label>` nomme un seul champ ; le second
        // recevrait le même nom, ou aucun.
        // Rapport n° 49, B4 : les champs sans `ui` comptent aussi.
        let mut in_labels: Vec<(usize, Span)> = self
            .controls
            .iter()
            .filter_map(|c| c.in_label.map(|k| (k, c.span)))
            .chain(self.plain_labelled.iter().copied())
            .collect();
        in_labels.sort_by_key(|(_, sp)| (sp.line, sp.col));
        for (i, (k, span)) in in_labels.iter().enumerate() {
            if in_labels[..i].iter().any(|(p, _)| p == k) {
                self.errs.push(Diagnostic::new(
                    "E0518",
                    self.file_name,
                    *span,
                    "a second field inside the same `<label>`",
                    "give each field its own label: `<label ui=\"label\">From <input ...></label> <label ui=\"label\">To <input ...></label>`, or group them in a `<fieldset>` with a `<legend>`; if it is one field written twice in `{{#if}}` and `{{else}}` to tick it, write it once: `<input type=\"checkbox\" name=\"done\" {{#if row.done}}checked{{/if}}>`",
                ));
                break;
            }
        }
        for c in &self.controls {
            // Après le rapport n° 46 (M2): un libellé vide ne nomme rien,
            // `aria-label` est non vide, `aria-labelledby` nomme des `id`
            // littéraux du gabarit.
            let named =
                c.id.as_ref()
                    .is_some_and(|id| self.label_fors.iter().any(|(f, k)| f == id && self.labels[*k]));
            let wrapped = c.in_label.is_some_and(|k| self.labels[k]);
            let by = c.labelledby.as_ref().is_some_and(|v| {
                v.as_ref().is_some_and(|v| {
                    let mut ids = v.split_ascii_whitespace().peekable();
                    ids.peek().is_some()
                        && ids.all(|id| self.ids.iter().any(|x| x == id) && !self.empty_ids.iter().any(|x| x == id))
                })
            });
            if !(c.aria_label || wrapped || named || by) {
                // Rapport n° 48, B8 : une barre de progression ou une jauge
                // n'est pas un champ de formulaire.
                let (msg, fix) = match c.component {
                    "progress" => (
                        "progress bar has no label",
                        "name it with `aria-label` (`<progress ui=\"progress\" aria-label=\"Upload\" value=\"40\" max=\"100\"></progress>`), `aria-labelledby` toward a literal `id`, or a `<label for=\"...\">` beside it",
                    ),
                    "meter" => (
                        "meter has no label",
                        "name it with `aria-label` (`<meter ui=\"meter\" aria-label=\"Disk used\" value=\"0.7\"></meter>`), `aria-labelledby` toward a literal `id`, or a `<label for=\"...\">` beside it",
                    ),
                    _ => (
                        "form field has no label",
                        "wrap the field in its label, `<label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label>`, or give it an `id` named by `<label for=\"...\">` in the same template, or an `aria-label`",
                    ),
                };
                self.errs
                    .push(Diagnostic::new("E0518", self.file_name, c.span, msg, fix));
            }
        }
        // Rapport n° 47, B6 : un bouton, un lien ou un dialogue nommé par
        // `aria-labelledby` nomme des `id` littéraux du gabarit.
        if self.errs.is_empty() {
            for (v, sp) in &self.labelledby_refs {
                let ok = v.as_ref().is_some_and(|v| {
                    let mut ids = v.split_ascii_whitespace().peekable();
                    ids.peek().is_some()
                        && ids.all(|id| self.ids.iter().any(|x| x == id) && !self.empty_ids.iter().any(|x| x == id))
                });
                let empty = v.as_ref().and_then(|v| {
                    v.split_ascii_whitespace()
                        .find(|id| self.empty_ids.iter().any(|x| x == id))
                });
                if let Some(id) = empty {
                    self.errs.push(Diagnostic::new(
                        "E0518",
                        self.file_name,
                        *sp,
                        format!("`aria-labelledby` names `{id}`, an element without text"),
                        format!(
                            "write the name inside the element `id=\"{id}\"` (`<h2 id=\"{id}\">Pages</h2>`), or name it with `aria-label`; a blank, `&nbsp;` or a zero-width space names nothing"
                        ),
                    ));
                } else if !ok {
                    self.errs.push(Diagnostic::new(
                        "E0518",
                        self.file_name,
                        *sp,
                        "`aria-labelledby` names no element of the template",
                        "write the `id` of the element that holds the name, literally and in the same template (`aria-labelledby=\"confirm-title\"` and `<h2 id=\"confirm-title\">`), or name it with `aria-label`",
                    ));
                }
            }
        }
        let ids: Vec<Option<String>> = self.controls.iter().map(|c| c.described.clone()).collect();
        patch_described(nodes, &ids);
    }

    /// Ce qu'une feuille de style (`<style>` ou attribut `style`) montre à
    /// une personne (rapport n° 44, B9) : texte en dur (E0516), clés lues
    /// et textes différés.
    fn css(&mut self, css: &str, span: Span) {
        let found = css_text(css);
        if let Some(excerpt) = found.shown {
            self.texts.push((excerpt, span));
        }
        self.css_reads.extend(found.reads);
        self.css_links.extend(found.links);
        for (key, excerpt) in found.vars {
            self.deferred_texts.push((key, excerpt, span));
        }
    }

    /// Règle E0502 : une URL commence par un littéral `/`, `?` ou `#`.
    fn check_url(&mut self, attr: &str, value: &[TNode], span: Span) -> TResult<()> {
        let first = match value.first() {
            Some(TNode::Text(t)) => t.as_str(),
            _ => "",
        };
        let dynamic = value.iter().any(|n| !matches!(n, TNode::Text(_)));
        let ok_local = (first.starts_with('/') && !first.starts_with("//") && !first.starts_with("/\\"))
            || first.starts_with('?')
            || first.starts_with('#');
        if ok_local && let Some(rest) = first.strip_prefix("/_lingot/oidc/") {
            // Lien de connexion par un fournisseur d'identité : chemin écrit
            // en entier, seule la chaîne de requête peut varier.
            let path_end = rest.find(['?', '#']);
            let path = &rest[..path_end.unwrap_or(rest.len())];
            let name = path.strip_suffix("/start").filter(|n| !n.contains('/'));
            match name {
                Some(name) if !dynamic || path_end.is_some() => {
                    self.oidc.push((name.to_string(), span));
                    return Ok(());
                }
                _ => {
                    return self.fail(
                        "E0514",
                        span,
                        format!("sign-in link in attribute `{attr}` is not `/_lingot/oidc/<provider>/start`"),
                        "write the path in full, for example `<a href=\"/_lingot/oidc/google/start?then=/account\">`: only the query string after `?` may hold an interpolation",
                    );
                }
            }
        }
        if ok_local && let Some(rest) = first.strip_prefix("/_lingot/theme/") {
            // Choix du thème (tranche 4) : nom écrit en entier, seule la
            // chaîne de requête peut varier.
            let path_end = rest.find(['?', '#']);
            let name = &rest[..path_end.unwrap_or(rest.len())];
            if !name.is_empty() && !name.contains('/') && (!dynamic || path_end.is_some()) {
                self.themes.push((name.to_string(), span));
                return Ok(());
            }
            return self.fail(
                "E0517",
                span,
                format!("theme link in attribute `{attr}` is not `/_lingot/theme/<name>`"),
                "write the theme in full, for example `<a href=\"/_lingot/theme/lara?then={{request.target}}\">`: only the query string after `?` may hold an interpolation",
            );
        }
        if ok_local && let Some(rest) = first.strip_prefix("/_lingot/lang/") {
            // Choix de la langue : code écrit en entier, seule la chaîne de
            // requête peut varier.
            let path_end = rest.find(['?', '#']);
            let code = &rest[..path_end.unwrap_or(rest.len())];
            if self.lang_path && !code.is_empty() && !code.contains('/') && (dynamic || path_end.is_some()) {
                // Rapport n° 51, m4 : nommer ce qui suit le code.
                let what = match path_end.map(|i| rest.as_bytes()[i]) {
                    Some(b'#') => "an anchor (`#...`)",
                    Some(_) => "a query string",
                    None => "an interpolation",
                };
                return self.fail(
                    "E0515",
                    span,
                    format!("language link in attribute `{attr}` has {what}, but the language is in the path"),
                    format!("write `{attr}=\"/_lingot/lang/{code}\"` alone: with `[i18n] path = true`, Lingot writes the address of this page in that language"),
                );
            }
            if !code.is_empty() && !code.contains('/') && (!dynamic || path_end.is_some()) {
                self.langs.push((code.to_string(), span));
                return Ok(());
            }
            return self.fail(
                "E0515",
                span,
                format!("language link in attribute `{attr}` is not `/_lingot/lang/<code>`"),
                "write the language code in full, for example `<a href=\"/_lingot/lang/en?then={{request.path}}\">`: only the query string after `?` may hold an interpolation",
            );
        }
        if ok_local {
            // Un fichier statique est nommé en entier : `lingot check` vérifie qu'il existe.
            if let Some(rest) = first.strip_prefix("/static/")
                && !matches!(attr, "srcset" | "imagesrcset")
            {
                if dynamic {
                    return self.fail(
                        "E0509",
                        span,
                        format!("static file URL in attribute `{attr}` contains an interpolation"),
                        "name the file literally: `/static/<file>`; choose between files with `{{#if}}` around whole tags",
                    );
                }
                let name = rest.split(['?', '#']).next().unwrap_or("");
                self.statics.push((name.to_string(), span));
            }
            return Ok(());
        }
        let lower = first.to_ascii_lowercase();
        if !dynamic
            && attr != "lingot-then"
            && (lower.starts_with("https://")
                || lower.starts_with("http://")
                || lower.starts_with("mailto:")
                || lower.starts_with("tel:"))
        {
            if matches!(attr, "action" | "formaction") {
                self.form_targets.push(first.to_string());
            }
            return Ok(());
        }
        if !dynamic {
            return self.fail(
                "E0502",
                span,
                format!("literal URL in attribute `{attr}` uses a form that is not allowed"),
                "literal URLs are local (`/path`, `?query`, `#anchor`) or start with `https://`, `http://`, `mailto:` or `tel:`",
            );
        }
        // Rapport n° 50, A5 : une adresse de la base dans `mailto:` ou `tel:`
        // est refusée à dessein (une valeur `a@b.c?bcc=...` ajouterait des
        // destinataires ou un message) ; le dire, et quoi écrire.
        if lower.starts_with("mailto:") || lower.starts_with("tel:") {
            let (scheme, sample) = if lower.starts_with("tel:") {
                ("tel:", "+33100000000")
            } else {
                ("mailto:", "contact@example.com")
            };
            return self.fail(
                "E0502",
                span,
                format!("`{scheme}` link in attribute `{attr}` contains an interpolation"),
                format!(
                    "a `{scheme}` link is literal only: a value from the data could add recipients or a message after `?`. Show the value as text (`<span>{{{{c.email}}}}</span>`), or write a literal link (`href=\"{scheme}{sample}\"`)"
                ),
            );
        }
        self.fail(
            "E0502",
            span,
            format!("URL in attribute `{attr}` must start with a literal `/`, `?` or `#`"),
            format!("write `{attr}=\"/path/{{{{value}}}}\"`: start with a literal path, then interpolate"),
        )
    }

    /// `{{#code <langue>}}` vient d'être lu : lit le code brut jusqu'à
    /// `{{/code}}` et le rend coloré, échappé (9 décembre 2026). Le code
    /// n'est pas un gabarit : ni balise, ni `{{...}}` n'y sont interprétés.
    fn code_block(&mut self, args: &str, span: Span) -> TResult<Tag> {
        let langs = crate::highlight::LANGUAGES
            .iter()
            .map(|l| format!("`{l}`"))
            .collect::<Vec<_>>()
            .join(", ");
        if args.is_empty() {
            return self.fail(
                "E0120",
                span,
                "`{{#code}}` without a language",
                format!("name the language: `{{{{#code lingot}}}} ... {{{{/code}}}}` ({langs}; `text` for none)"),
            );
        }
        if !crate::highlight::LANGUAGES.contains(&args) {
            let near = crate::highlight::LANGUAGES
                .iter()
                .find(|l| lingot_ui::components::distance(l, args) <= 2)
                .map(|l| format!("did you mean `{l}`? "))
                .unwrap_or_default();
            return self.fail(
                "E0120",
                span,
                format!("unknown language `{}` in `{{{{#code}}}}`", args.escape_debug()),
                format!("{near}the languages are {langs}; write `{{{{#code text}}}}` for code without colors"),
            );
        }
        // Les paires `{{#code ...}}` ... `{{/code}}` du code sont comptées :
        // un bloc peut montrer un bloc entier (la documentation du bloc).
        let rest = &self.src[self.i..];
        let mut depth = 0usize;
        let mut at = 0;
        let mut found = None;
        while let Some(k) = rest[at..].find("{{") {
            let p = at + k;
            if rest[p..].starts_with("{{/code}}") {
                if depth == 0 {
                    found = Some(p);
                    break;
                }
                depth -= 1;
            } else if rest[p..].starts_with("{{#code ") || rest[p..].starts_with("{{#code}}") {
                depth += 1;
            }
            at = p + 2;
        }
        let Some(end) = found else {
            return self.fail(
                "E0120",
                span,
                format!("`{{{{#code {args}}}}}` is never closed"),
                "close the block with `{{/code}}`: everything up to it is shown as code, tags and `{{...}}` included",
            );
        };
        let raw = &self.src[self.i..self.i + end];
        if raw.len() > MAX_CODE_BYTES {
            return self.fail(
                "E0106",
                span,
                format!("code block of {} bytes, more than {MAX_CODE_BYTES}", raw.len()),
                "split the code into several blocks, or link to the file",
            );
        }
        // Le saut de ligne qui suit `{{#code x}}` et la dernière ligne
        // blanche avant `{{/code}}` ne font pas partie du code.
        let mut code = raw
            .strip_prefix("\r\n")
            .or_else(|| raw.strip_prefix('\n'))
            .unwrap_or(raw);
        if let Some(k) = code.rfind('\n')
            && code[k + 1..].trim().is_empty()
        {
            code = code[..k].strip_suffix('\r').unwrap_or(&code[..k]);
        }
        let html = crate::highlight::block(code, args);
        self.skip(end + "{{/code}}".len());
        Ok(Tag::Code(html))
    }

    /// `{{#jsonld}}` vient d'être lu (30 décembre 2026, #44) : lit jusqu'à
    /// `{{/jsonld}}` un document JSON dont les chaînes peuvent tenir des
    /// valeurs `{{chemin}}`. Rendu dans `<script type="application/ld+json">`,
    /// chaque valeur échappée pour une chaîne JSON dans un script : le
    /// document ne sort jamais de l'élément ni de sa chaîne.
    fn jsonld_block(&mut self, args: &str, span: Span) -> TResult<Tag> {
        const EXAMPLE: &str = "{{#jsonld}}{\"@context\": \"https://schema.org\", \"@type\": \"Article\", \"headline\": \"{{article.title}}\", \"datePublished\": \"{{article.published}}\"}{{/jsonld}}";
        if !args.is_empty() {
            return self.fail(
                "E0120",
                span,
                "malformed `{{#jsonld}}`",
                format!("the block takes no argument: `{EXAMPLE}`"),
            );
        }
        let rest = &self.src[self.i..];
        let Some(end) = rest.find("{{/jsonld}}") else {
            return self.fail(
                "E0120",
                span,
                "`{{#jsonld}}` is never closed",
                format!("close the block with `{{{{/jsonld}}}}`: `{EXAMPLE}`"),
            );
        };
        let raw = &rest[..end];
        if raw.len() > MAX_CODE_BYTES {
            return self.fail(
                "E0106",
                span,
                format!("`{{{{#jsonld}}}}` block of {} bytes, more than {MAX_CODE_BYTES}", raw.len()),
                "keep the structured data of the page short: the properties a search engine reads (`@type`, `headline`, `image`, `datePublished`, `author`)",
            );
        }
        // Découpe en texte et en valeurs, en suivant les chaînes JSON : une
        // valeur n'est admise que dans une chaîne.
        let mut nodes = vec![TNode::Text("<script type=\"application/ld+json\">".into())];
        let mut probe = String::with_capacity(raw.len());
        let mut in_string = false;
        let mut escaped = false;
        let mut lit = String::new();
        let mut k = 0;
        while k < raw.len() {
            if raw[k..].starts_with("{{") {
                let Some(close) = raw[k + 2..].find("}}") else {
                    return self.fail(
                        "E0120",
                        span,
                        "`{{` without `}}` in `{{#jsonld}}`",
                        format!("write a value as `{{{{path}}}}` inside a JSON string: `{EXAMPLE}`"),
                    );
                };
                let inner = raw[k + 2..k + 2 + close].trim();
                if !is_path(inner) {
                    return self.fail(
                        "E0120",
                        span,
                        format!("`{{{{{}}}}}` in `{{{{#jsonld}}}}`", crate::diag::clip(inner)),
                        format!("a `{{{{#jsonld}}}}` block holds values only, `{{{{article.title}}}}`, never a condition, a loop or a message; write one block per case inside `{{{{#if}}}}`: `{EXAMPLE}`"),
                    );
                }
                if !in_string {
                    return self.fail(
                        "E0120",
                        span,
                        format!("`{{{{{inner}}}}}` outside a JSON string in `{{{{#jsonld}}}}`"),
                        format!("put the value inside quotes, `\"headline\": \"{{{{{inner}}}}}\"`: every value is written as JSON text, escaped"),
                    );
                }
                if !lit.is_empty() {
                    nodes.push(TNode::Text(std::mem::take(&mut lit)));
                }
                nodes.push(TNode::Out {
                    path: inner.split('.').map(String::from).collect(),
                    ctx: EscCtx::Json,
                    span,
                });
                probe.push('x');
                k += 2 + close + 2;
                continue;
            }
            let c = raw[k..].chars().next().unwrap_or(' ');
            if c == '<' {
                return self.fail(
                    "E0120",
                    span,
                    "`<` in a `{{#jsonld}}` block",
                    "write `\\u003c` for `<` inside a JSON string: the block is a `<script>`, which `</` would close",
                );
            }
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
            } else if c == '"' {
                in_string = true;
            }
            lit.push(c);
            probe.push(c);
            k += c.len_utf8();
        }
        if !lit.is_empty() {
            nodes.push(TNode::Text(lit));
        }
        if crate::json::canonical(&probe).is_none_or(|doc| !doc.starts_with('{') && !doc.starts_with('[')) {
            return self.fail(
                "E0120",
                span,
                "the `{{#jsonld}}` block is not a JSON object",
                format!("write one JSON object (or an array of objects), values inside strings: `{EXAMPLE}`"),
            );
        }
        nodes.push(TNode::Text("</script>".into()));
        self.skip(end + "{{/jsonld}}".len());
        Ok(Tag::JsonLd(nodes))
    }

    /// Lit `{{ ... }}`.
    /// La condition d'un `{{#if ...}}` ou d'un `{{else if ...}}`.
    fn condition(&mut self, args: &str, span: Span, inner_span: Span) -> TResult<TExpr> {
        let mut ep = EP {
            toks: Vec::new(),
            pos: 0,
        };
        let fail = |this: &mut Self, msg: String, fix: &str| -> TResult<TExpr> {
            this.fail("E0120", span, msg, fix.to_string())
        };
        if let Err(m) = ep.lex(args) {
            return fail(
                self,
                m,
                "conditions use paths, literals, `==`, `!=`, `and`, `or`, `not`",
            );
        }
        if ep.toks.len() > MAX_COND_TOKENS {
            return self.fail(
                "E0106",
                span,
                format!("condition longer than {MAX_COND_TOKENS} tokens"),
                "compute the flag in the view (a boolean column) and test it with `{{#if row.flag}}`",
            );
        }
        if let (Some(ET::LP), Some(ET::Path(h)), Some(ET::Path(_) | ET::Str(_) | ET::Int(_))) =
            (ep.toks.first(), ep.toks.get(1), ep.toks.get(2))
        {
            return fail(
                self,
                format!("helper call `({h} ...)` does not exist"),
                "write the comparison inline: `{{#if a == b}}`, `{{#if a != 'x'}}`, `{{#if a and not b}}`",
            );
        }
        match ep.expr(inner_span) {
            Ok(e) if ep.done() => Ok(e),
            Ok(_) => fail(
                self,
                format!("unexpected `{}` in condition", ep.rest()),
                "conditions use paths, literals, `==`, `!=`, `and`, `or`, `not`",
            ),
            Err(m) => fail(
                self,
                m,
                "conditions use paths, literals, `==`, `!=`, `and`, `or`, `not`",
            ),
        }
    }

    fn mustache(&mut self) -> TResult<Tag> {
        let span = self.span();
        if self.at("{{{") {
            return self.fail(
                "E0501",
                span,
                "unescaped output `{{{...}}}` does not exist in Lingot",
                "write `{{path}}`: every output is escaped",
            );
        }
        self.skip(2);
        let Some(end) = self.src[self.i..].find("}}") else {
            return self.fail("E0120", span, "`{{` is never closed", "close the tag with `}}`");
        };
        let inner = &self.src[self.i..self.i + end];
        let inner_span = self.span();
        self.skip(end + 2);
        let trimmed = inner.trim();
        let fail = |this: &mut Self, msg: String, fix: &str| -> TResult<Tag> {
            this.fail("E0120", span, msg, fix.to_string())
        };
        if let Some(rest) = trimmed.strip_prefix('#') {
            let (kw, args) = match rest.find(char::is_whitespace) {
                Some(k) => (&rest[..k], rest[k..].trim()),
                None => (rest, ""),
            };
            match kw {
                "if" => self.condition(args, span, inner_span).map(Tag::If),
                "each" => {
                    let words: Vec<&str> = args.split_whitespace().collect();
                    if words.len() == 3 && words[1] == "as" && is_path(words[0]) && is_name(words[2]) {
                        Ok(Tag::Each(
                            words[0].split('.').map(String::from).collect(),
                            words[2].to_string(),
                        ))
                    } else {
                        fail(
                            self,
                            "malformed `{{#each}}`".into(),
                            "write `{{#each list as item}} ... {{/each}}` (for a view: `{{#each name.rows as item}}`)",
                        )
                    }
                }
                "head" if args.is_empty() => Ok(Tag::Head),
                "code" => self.code_block(args, span),
                "jsonld" => self.jsonld_block(args, span),
                "head" => fail(
                    self,
                    "malformed `{{#head}}`".into(),
                    "write `{{#head}}<title>...</title>{{/head}}`: the block takes no argument",
                ),
                "unless" => fail(
                    self,
                    "`{{#unless}}` does not exist".into(),
                    "write `{{#if not <condition>}}`",
                ),
                "with" => fail(
                    self,
                    "`{{#with}}` does not exist".into(),
                    "write full paths: `{{item.field}}`",
                ),
                _ => fail(
                    self,
                    format!("unknown block `{{{{#{kw}}}}}`"),
                    "the blocks are `{{#if}}`, `{{#each}}`, `{{#head}}` and `{{#code <language>}}`",
                ),
            }
        } else if let Some(rest) = trimmed.strip_prefix('/') {
            let n = rest.trim();
            if n == "if" || n == "each" || n == "head" {
                Ok(Tag::Close(n.to_string()))
            } else if n == "code" {
                fail(
                    self,
                    "`{{/code}}` without `{{#code ...}}`".into(),
                    "open the block first: `{{#code lingot}} ... {{/code}}`",
                )
            } else {
                fail(
                    self,
                    format!("unknown closing tag `{{{{/{n}}}}}`"),
                    "the blocks are `{{/if}}`, `{{/each}}` and `{{/head}}`",
                )
            }
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            let mut words = rest.split_whitespace();
            let n = words.next().unwrap_or("");
            let mut args: Vec<(String, String)> = Vec::new();
            let mut ok = is_name(n);
            for w in words {
                match w.split_once('=') {
                    Some((k, v)) if is_name(k) && is_name(v) && !args.iter().any(|a| a.0 == k) => {
                        args.push((k.to_string(), v.to_string()))
                    }
                    _ => ok = false,
                }
            }
            if ok && (n != "content" || args.is_empty()) {
                Ok(Tag::Include(n.to_string(), args))
            } else {
                fail(
                    self,
                    "malformed inclusion".into(),
                    "write `{{> name}}` to include `templates/_name.html` (in a layout, `{{> content}}` places the page); to hand it a row under the name it reads, `{{> post p=post}}`: `p` is then the `returns one` load `post`, or a loop variable",
                )
            }
        } else if trimmed == "else" {
            Ok(Tag::Else)
        } else if let Some(rest) = trimmed.strip_prefix("else ") {
            // `{{else if c}}` (11 décembre 2026) : `{{else}}{{#if c}}`, fermé
            // par le `{{/if}}` du bloc.
            let rest = rest.trim_start();
            match rest.strip_prefix("if").filter(|a| a.starts_with(char::is_whitespace)) {
                Some(args) => {
                    let cond = self.condition(args.trim(), span, inner_span)?;
                    self.else_if = Some((cond, span));
                    Ok(Tag::Else)
                }
                None => fail(
                    self,
                    format!("unexpected `{rest}` after `else`"),
                    "write `{{else}}`, or `{{else if <condition>}}` to test again: `{{#if a}} ... {{else if b}} ... {{else}} ... {{/if}}`",
                ),
            }
        } else if trimmed.starts_with('!') {
            fail(
                self,
                "template comments do not exist".into(),
                "use an HTML comment `<!-- ... -->` or remove it",
            )
        } else if trimmed.starts_with('&') {
            self.fail(
                "E0501",
                span,
                "unescaped output does not exist in Lingot",
                "write `{{path}}`: every output is escaped",
            )
        } else if let Some(rest) = trimmed.strip_prefix("t ").or_else(|| trimmed.strip_prefix("t\t")) {
            match message_call(rest.trim()) {
                Ok((key, args)) => Ok(Tag::Msg(key, args)),
                Err((msg, fix)) => fail(self, msg, &fix),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("markdown ")
            .or_else(|| trimmed.strip_prefix("markdown\t"))
        {
            let rest = rest.trim();
            // `{{markdown x editorial}}` (30 décembre 2026).
            let (p, editorial) = match rest.split_once(char::is_whitespace) {
                Some((p, "editorial")) => (p, true),
                Some((p, other)) if is_path(p) => {
                    return fail(
                        self,
                        format!(
                            "`{{{{markdown {p} {}}}}}`: unknown mode",
                            crate::diag::clip(other.trim())
                        ),
                        "write `{{markdown note.body}}` for a text written by visitors (links get `rel=\"nofollow ugc\"`, no image), or `{{markdown article.body editorial}}` for a text written by the application's editors (followed links, same-origin images, tables)",
                    );
                }
                _ => (rest, false),
            };
            if is_path(p) {
                Ok(Tag::Markdown(p.split('.').map(String::from).collect(), editorial))
            } else {
                fail(
                    self,
                    format!("`{{{{markdown {}}}}}` does not name a value", crate::diag::clip(p)),
                    "write the path of a `text` value: `{{markdown note.body}}`",
                )
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("money ")
            .or_else(|| trimmed.strip_prefix("money\t"))
        {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let quoted = |w: &&str| {
                w.strip_prefix('\'')
                    .and_then(|w| w.strip_suffix('\''))
                    .filter(|w| {
                        !w.is_empty() && w.len() <= 8 && w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
                    })
                    .map(String::from)
            };
            let currency = words.get(1).and_then(quoted);
            let lang = match words.get(2) {
                None => Some(None),
                Some(w) => quoted(w).map(Some),
            };
            match (words.first(), currency, lang) {
                (Some(p), Some(currency), Some(lang)) if words.len() <= 3 && is_path(p) => Ok(Tag::Fmt(
                    p.split('.').map(String::from).collect(),
                    Fmt::Money { currency, lang },
                )),
                _ => fail(
                    self,
                    format!("malformed `{{{{money {}}}}}`", crate::diag::clip(rest.trim())),
                    "write `{{money order.total_cents 'EUR'}}` (an `int` counted in cents, written as an amount in the language of the request), or name the language: `{{money order.total_cents 'EUR' 'fr'}}`",
                ),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("number ")
            .or_else(|| trimmed.strip_prefix("number\t"))
        {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let lang = match words.get(1) {
                None => Some(None),
                Some(w) => w
                    .strip_prefix('\'')
                    .and_then(|w| w.strip_suffix('\''))
                    .filter(|w| {
                        !w.is_empty() && w.len() <= 8 && w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
                    })
                    .map(|w| Some(w.to_string())),
            };
            match (words.first(), lang) {
                (Some(p), Some(lang)) if words.len() <= 2 && is_path(p) => {
                    Ok(Tag::Fmt(p.split('.').map(String::from).collect(), Fmt::Number(lang)))
                }
                _ => fail(
                    self,
                    format!("malformed `{{{{number {}}}}}`", crate::diag::clip(rest.trim())),
                    "write `{{number city.population}}` (an `int` or a `decimal`, grouped by thousands in the language of the request), or name the language: `{{number city.population 'fr'}}`",
                ),
            }
        } else if let Some(rest) = trimmed.strip_prefix("date ").or_else(|| trimmed.strip_prefix("date\t")) {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let lang = match words.get(1) {
                None => Some(None),
                Some(w) => w
                    .strip_prefix('\'')
                    .and_then(|w| w.strip_suffix('\''))
                    .filter(|w| {
                        !w.is_empty() && w.len() <= 8 && w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
                    })
                    .map(|w| Some(w.to_string())),
            };
            match (words.first(), lang) {
                (Some(p), Some(lang)) if words.len() <= 2 && is_path(p) => {
                    Ok(Tag::Fmt(p.split('.').map(String::from).collect(), Fmt::Date(lang)))
                }
                _ => fail(
                    self,
                    format!("malformed `{{{{date {}}}}}`", crate::diag::clip(rest.trim())),
                    "write `{{date post.created_at}}` (a `date` or a `timestamp`, in the language of the request), or name the language: `{{date post.created_at 'fr'}}`",
                ),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("links ")
            .or_else(|| trimmed.strip_prefix("links\t"))
        {
            let usage = "write `{{links post.body tag='/tag/' mention='/u/'}}`: the text is escaped, `#word` links to `/tag/word` and `@name` to `/u/name`; each prefix is a literal local path in single quotes, and one of the two is enough";
            let mut words = rest.split_whitespace();
            let p = words.next().unwrap_or("");
            let (mut tag, mut mention, mut ok) = (None, None, is_path(p));
            for w in words {
                let v = w.split_once('=').and_then(|(k, v)| {
                    let v = v.strip_prefix('\'')?.strip_suffix('\'')?;
                    let local = v.starts_with('/')
                        && !v.starts_with("//")
                        && v.len() <= 200
                        && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-_.~?=".contains(&b));
                    local.then_some((k, v.to_string()))
                });
                match v {
                    Some(("tag", v)) if tag.is_none() => tag = Some(v),
                    Some(("mention", v)) if mention.is_none() => mention = Some(v),
                    _ => ok = false,
                }
            }
            if ok && (tag.is_some() || mention.is_some()) {
                Ok(Tag::Fmt(
                    p.split('.').map(String::from).collect(),
                    Fmt::Links { tag, mention },
                ))
            } else if ok {
                // Banc n° 3 : sans préfixe, l'auteur veut le plus souvent
                // garder les sauts de ligne d'un texte.
                fail(
                    self,
                    format!(
                        "malformed `{{{{links {}}}}}`: neither `tag=` nor `mention=`, so there is nothing to link",
                        crate::diag::clip(rest.trim())
                    ),
                    &format!(
                        "to show a text with its line breaks, write `<p class=\"whitespace-pre-line\">{{{{{p}}}}}</p>` (escaped as always; `whitespace-pre-wrap` also keeps runs of spaces); `{{{{links}}}}` is for `#word` and `@name`: {usage}"
                    ),
                )
            } else {
                fail(
                    self,
                    format!("malformed `{{{{links {}}}}}`", crate::diag::clip(rest.trim())),
                    usage,
                )
            }
        } else if is_path(trimmed) {
            Ok(Tag::Out(trimmed.split('.').map(String::from).collect()))
        } else {
            fail(
                self,
                format!("`{{{{{}}}}}` is not a path", crate::diag::clip(trimmed)),
                "an output is a single path such as `{{item.title}}`; put conditions in `{{#if ...}}`, there are no helpers",
            )
        }
    }
}

/// Ce que `ui_tag` lit de la balise.
struct UiTag<'a> {
    class_at: Option<usize>,
    self_closing: bool,
    seen: &'a [String],
    id: Option<String>,
    field: Option<String>,
    entry_len: usize,
    aria_label: bool,
    labelledby: Option<Option<String>>,
    /// `aria-label="{{chemin}}"` : une icône dont la donnée est vide redevient
    /// décorative (rapport n° 47, B6).
    aria_label_path: Option<Vec<String>>,
}

/// L'élément porte un composant de champ (`input`, `select`...).
fn is_ui_control_here(ui: &Option<(lingot_ui::components::Expanded, Span)>) -> bool {
    ui.as_ref().is_some_and(|(e, _)| e.control)
}

/// `request.error_field == 'champ'`.
fn error_field_is(field: &str, sp: Span) -> TExpr {
    TExpr::Eq(
        Box::new(TExpr::Path(vec!["request".into(), "error_field".into()], sp)),
        Box::new(TExpr::Str(field.to_string())),
    )
}

/// Copie cachée d'un message `ui="error"` : sa balise perd son `id` (unique
/// dans la page) et prend `hidden`.
fn hidden_copy(nodes: &[TNode], id: &str) -> Vec<TNode> {
    let mark = format!(" id=\"{id}\"");
    let mut done = false;
    nodes
        .iter()
        .map(|n| match n {
            TNode::Text(t) if !done && t.contains(&mark) => {
                done = true;
                TNode::Text(t.replacen(&mark, " hidden", 1))
            }
            n => n.clone(),
        })
        .collect()
}

/// Textes d'un `<form ui="form">`, écrits par l'application et vérifiés
/// (interface riche, tranche 1).
const FORM_TEXTS: &[&str] = &[
    "data-form-offline",
    "data-form-failed",
    "data-form-expired",
    "data-form-gone",
    "data-form-too-large",
    "data-form-saving",
    "data-form-saved",
    "data-form-conflict",
    "data-form-kept",
];

/// Remplace les marques `aria-describedby` des champs.
fn patch_described(nodes: &mut [TNode], ids: &[Option<String>]) {
    for n in nodes {
        match n {
            TNode::Text(t) if t.contains(DESCRIBED_MARK) => {
                let mut out = String::with_capacity(t.len());
                let mut parts = t.split(DESCRIBED_MARK);
                if let Some(first) = parts.next() {
                    out.push_str(first);
                }
                while let (Some(k), Some(rest)) = (parts.next(), parts.next()) {
                    if let Some(Some(id)) = k.parse::<usize>().ok().and_then(|k| ids.get(k)) {
                        out.push_str(&format!(" aria-describedby=\"{id}\""));
                    }
                    out.push_str(rest);
                }
                *t = out;
            }
            TNode::If { then, els, .. } => {
                patch_described(then, ids);
                patch_described(els, ids);
            }
            TNode::Each { body, els, .. } => {
                patch_described(body, ids);
                patch_described(els, ids);
            }
            _ => {}
        }
    }
}

/// Les textes littéraux qui se suivent, lus ensemble : une balise et son
/// texte sont souvent deux nœuds, et un élément caché (`hidden`,
/// `aria-hidden="true"`) doit couvrir son contenu (rapport n° 49, B1).
fn joined_text(nodes: &[TNode]) -> bool {
    let mut run = String::new();
    for n in nodes {
        match n {
            TNode::Text(t) => run.push_str(t),
            _ => {
                if text_outside_tags(&run) {
                    return true;
                }
                run.clear();
            }
        }
    }
    text_outside_tags(&run)
}

/// Retire les marques d'étape courante que Lingot a posées sur les liens.
/// L'adresse d'une étape, sous une seule écriture : sans fragment,
/// paramètres décodés (`%20` et `+` : une espace) et triés (rapport n° 65,
/// n8).
fn step_address(href: &str) -> String {
    fn dec(s: &str, plus: bool) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            let hex = (b[i] == b'%')
                .then(|| b.get(i + 1..i + 3))
                .flatten()
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match (b[i], hex) {
                (_, Some(c)) => {
                    out.push(c);
                    i += 2;
                }
                (b'+', _) if plus => out.push(b' '),
                (c, _) => out.push(c),
            }
            i += 1;
        }
        String::from_utf8(out).unwrap_or_else(|_| s.to_string())
    }
    let href = href.split('#').next().unwrap_or("");
    let (path, query) = href.split_once('?').unwrap_or((href, ""));
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (dec(k, true), dec(v, true))
        })
        .collect();
    pairs.sort();
    let mut out = dec(path, false);
    for (k, v) in pairs {
        out.push('\u{0}');
        out.push_str(&k);
        out.push('\u{1}');
        out.push_str(&v);
    }
    out
}

fn strip_step_marks(nodes: &mut [TNode]) {
    for n in nodes {
        match n {
            TNode::Current { href, step: true } => href.clear(),
            TNode::If { then, els, .. } => {
                strip_step_marks(then);
                strip_step_marks(els);
            }
            TNode::Each { body, els, .. } => {
                strip_step_marks(body);
                strip_step_marks(els);
            }
            _ => {}
        }
    }
}

/// Les nœuds montrent-ils quelque chose à lire : un texte non blanc hors
/// des balises et des commentaires, une sortie, un message, une inclusion
/// (rapport n° 46, M2).
fn has_content(nodes: &[TNode]) -> bool {
    joined_text(nodes)
        || nodes.iter().any(|n| match n {
            TNode::Text(_) => false,
            TNode::If { then, els, .. } => has_content(then) || has_content(els),
            TNode::Each { body, els, .. } => has_content(body) || has_content(els),
            TNode::Out { .. } | TNode::Msg { .. } | TNode::Include { .. } | TNode::Fmt { .. } => true,
            TNode::ListIf { then, els, .. } => has_content(then) || has_content(els),
            TNode::Scheduler(_) | TNode::Chart(_) => true,
            TNode::Form { .. }
            | TNode::ListHref { .. }
            | TNode::LangPrefix { .. }
            | TNode::LangHref { .. }
            | TNode::HeadLinks
            | TNode::SeoOrigin { .. }
            | TNode::Current { .. }
            | TNode::StepsEnd
            | TNode::StepsAt { .. }
            | TNode::Stars { .. }
            | TNode::Viewport
            | TNode::Head { .. }
            | TNode::Module { .. } => false,
        })
}

/// Les nœuds montrent-ils toujours un texte : un texte littéral non blanc
/// hors des balises, un message, ou les deux branches d'un `{{#if}}` qui en
/// montrent un. Une sortie peut être vide, une liste aussi (rapport n° 48,
/// M5).
fn has_fixed_text(nodes: &[TNode]) -> bool {
    joined_text(nodes)
        || nodes.iter().any(|n| match n {
            TNode::Text(_) => false,
            TNode::Msg { .. } => true,
            TNode::If { then, els, .. } => has_fixed_text(then) && has_fixed_text(els),
            TNode::ListIf { then, els, .. } => has_fixed_text(then) && has_fixed_text(els),
            _ => false,
        })
}

fn text_outside_tags(t: &str) -> bool {
    let mut rest = t;
    // Rapport n° 49, B1 : le texte d'un élément `hidden` ou
    // `aria-hidden="true"` ne se lit pas ; son élément et sa profondeur.
    let mut hidden: Option<(String, usize)> = None;
    loop {
        let Some(at) = rest.find('<') else {
            return hidden.is_none() && !blank_text(rest);
        };
        if hidden.is_none() && !blank_text(&rest[..at]) {
            return true;
        }
        rest = &rest[at..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|e| e + 3)
        } else {
            // Fin de la balise, hors des valeurs entre guillemets.
            let mut quote: Option<char> = None;
            rest.char_indices().find_map(|(i, c)| match (quote, c) {
                (None, '"' | '\'') => {
                    quote = Some(c);
                    None
                }
                (Some(q), c) if c == q => {
                    quote = None;
                    None
                }
                (None, '>') => Some(i + 1),
                _ => None,
            })
        };
        let Some(e) = end else { return false };
        let tag = &rest[..e];
        rest = &rest[e..];
        if tag.starts_with("<!--") {
            continue;
        }
        let closing = tag.starts_with("</");
        let name: String = tag[if closing { 2 } else { 1 }..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_ascii_lowercase();
        let void = VOID.contains(&name.as_str()) || tag.ends_with("/>");
        match &mut hidden {
            Some((n, depth)) if *n == name => {
                if closing {
                    if *depth == 0 {
                        hidden = None;
                    } else {
                        *depth -= 1;
                    }
                } else if !void {
                    *depth += 1;
                }
            }
            Some(_) => {}
            None if !closing && !void && tag_hides(tag) => hidden = Some((name, 0)),
            None => {}
        }
    }
}

/// Une balise ouvrante porte `hidden` ou `aria-hidden="true"`.
fn tag_hides(tag: &str) -> bool {
    let body = tag.trim_start_matches('<').trim_end_matches('>').trim_end_matches('/');
    let mut rest = body.split_once(|c: char| c.is_ascii_whitespace()).map_or("", |x| x.1);
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return false;
        }
        let n = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let attr = rest[..n].to_ascii_lowercase();
        rest = &rest[n..];
        let mut value = None;
        if let Some(r) = rest.trim_start().strip_prefix('=') {
            let r = r.trim_start();
            let (v, after) = match r.chars().next() {
                Some(q @ ('"' | '\'')) => match r[1..].find(q) {
                    Some(i) => (&r[1..1 + i], &r[2 + i..]),
                    None => (&r[1..], ""),
                },
                _ => {
                    let e = r.find(|c: char| c.is_ascii_whitespace()).unwrap_or(r.len());
                    (&r[..e], &r[e..])
                }
            };
            value = Some(v);
            rest = after;
        } else if n == 0 {
            // Un `=` sans nom : on le passe.
            let mut c = rest.chars();
            c.next();
            rest = c.as_str();
        }
        if attr == "hidden" || attr == "aria-hidden" && value.is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
            return true;
        }
    }
}

/// Une date HTML valide, `YYYY-MM-DD` : année 0001 à 9999, mois 01 à 12,
/// jour qui existe dans ce mois (rapport n° 49, B4).
/// Tranche 5 : une heure HTML, `HH:MM`, `HH:MM:SS` ou `HH:MM:SS.sss`.
pub fn html_time(v: &str) -> bool {
    let b = v.as_bytes();
    let two = |i: usize, max: u8| -> bool {
        b.len() > i + 1
            && b[i].is_ascii_digit()
            && b[i + 1].is_ascii_digit()
            && (b[i] - b'0') * 10 + (b[i + 1] - b'0') <= max
    };
    if !(two(0, 23) && b.get(2) == Some(&b':') && two(3, 59)) {
        return false;
    }
    match b.len() {
        5 => true,
        8 => b[5] == b':' && two(6, 59),
        10..=12 => b[5] == b':' && two(6, 59) && b[8] == b'.' && b[9..].iter().all(u8::is_ascii_digit),
        _ => false,
    }
}

/// Millisecondes depuis minuit d'une heure admise par `html_time`.
fn time_ms(v: &str) -> u32 {
    let n = |r: std::ops::Range<usize>| v.get(r).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let frac = v.get(9..).map_or(0, |f| format!("{f:0<3}").parse::<u32>().unwrap_or(0));
    ((n(0..2) * 60 + n(3..5)) * 60 + n(6..8)) * 1000 + frac
}

/// `name` littéral d'un champ (tranche 5 : attributs lus par `box_child`).
fn lit_name(attrs: &[(String, Option<String>, bool)]) -> Option<String> {
    attrs
        .iter()
        .find(|x| x.0 == "name")
        .and_then(|x| x.1.as_deref())
        .map(|n| n.trim().to_string())
}

pub fn html_date(v: &str) -> bool {
    let b = v.as_bytes();
    if !(b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()))
    {
        return false;
    }
    let (y, m, d): (u32, u32, u32) = (
        v[..4].parse().unwrap_or(0),
        v[5..7].parse().unwrap_or(0),
        v[8..10].parse().unwrap_or(0),
    );
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    y >= 1 && (1..=days).contains(&d)
}

/// Caractère qui ne montre rien : blanc (`White_Space`, dont l'espace
/// insécable), sans largeur, trait d'union conditionnel, marque de
/// direction ou sélecteur de variante (rapport n° 49, B1).
pub fn invisible(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
        )
}

/// Références nommées d'un caractère invisible (HTML).
const INVISIBLE_REFS: &[&str] = &[
    "nbsp",
    "NonBreakingSpace",
    "ensp",
    "emsp",
    "emsp13",
    "emsp14",
    "numsp",
    "puncsp",
    "thinsp",
    "ThinSpace",
    "hairsp",
    "VeryThinSpace",
    "MediumSpace",
    "ThickSpace",
    "NegativeThinSpace",
    "NegativeMediumSpace",
    "NegativeThickSpace",
    "NegativeVeryThinSpace",
    "ZeroWidthSpace",
    "zwnj",
    "zwj",
    "lrm",
    "rlm",
    "shy",
    "NoBreak",
    "af",
    "ApplyFunction",
    "it",
    "InvisibleTimes",
    "ic",
    "InvisibleComma",
    "Tab",
    "NewLine",
];

/// Longueur, en octets, de la référence HTML au début de `s` (`&nbsp;`,
/// `&#x200B;`, `&#32`) si elle désigne un caractère invisible.
pub fn invisible_ref(s: &str) -> Option<usize> {
    let r = s.strip_prefix('&')?;
    if let Some(num) = r.strip_prefix('#') {
        let (hex, digits) = match num.strip_prefix(['x', 'X']) {
            Some(h) => (true, h),
            None => (false, num),
        };
        let len = digits
            .find(|d: char| !(if hex { d.is_ascii_hexdigit() } else { d.is_ascii_digit() }))
            .unwrap_or(digits.len());
        if len == 0 || len > 8 {
            return None;
        }
        let c = char::from_u32(u32::from_str_radix(&digits[..len], if hex { 16 } else { 10 }).ok()?)?;
        let semi = digits[len..].starts_with(';') as usize;
        return invisible(c).then_some(s.len() - digits.len() + len + semi);
    }
    let end = r.find(';').filter(|&e| e <= 32)?;
    INVISIBLE_REFS.contains(&&r[..end]).then_some(end + 2)
}

/// Parents directs admis pour un bloc (`{{markdown}}`, ou une inclusion
/// qui en apporte un) : les éléments dont le contenu est un flux où
/// `<p>`, `<ul>`, `<pre>`, `<blockquote>` et `<h2>` sont valides. Rapport
/// n° 58, m3 : une liste blanche, et non plus la liste des parents refusés
/// du rapport n° 57, qui en oubliait (`<output>`, `<meter>`, `<bdo>`,
/// `<rt>`...). Seul le parent direct compte : un `<td>` ou un `<li>` ouvert
/// y remet un bloc. Exclus malgré un contenu de flux : `<th>`, `<dt>`,
/// `<summary>` et `<address>`, qui refusent un titre.
const BLOCK_PARENTS: &[&str] = &[
    "body",
    "main",
    "div",
    "section",
    "article",
    "aside",
    "nav",
    "header",
    "footer",
    "search",
    "li",
    "dd",
    "td",
    "blockquote",
    "details",
    "figure",
    "figcaption",
    "form",
    "fieldset",
    "dialog",
];

/// Éléments dont le contenu, à toute profondeur, n'est pas rendu comme
/// une page : gabarit inerte, texte brut, contenu de repli.
const NO_BLOCK_INSIDE: &[&str] = &[
    "template",
    "noscript",
    "iframe",
    "xmp",
    "plaintext",
    "listing",
    "noembed",
    "noframes",
    "frameset",
    "object",
    "svg",
    "math",
    "canvas",
];

/// Le texte ne montre rien : il n'a que des caractères invisibles, écrits
/// tels quels ou par une référence (rapport n° 49, B1).
pub fn blank_text(s: &str) -> bool {
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '&'
            && let Some(n) = invisible_ref(rest)
        {
            rest = &rest[n..];
            continue;
        }
        if !invisible(c) {
            return false;
        }
        rest = &rest[c.len_utf8()..];
    }
    true
}

enum Tag {
    Out(Vec<String>),
    Msg(String, Vec<(String, Vec<String>)>),
    If(TExpr),
    Each(Vec<String>, String),
    Include(String, Vec<(String, String)>),
    /// `{{date ...}}`, `{{links ...}}` (banc n° 1).
    Fmt(Vec<String>, Fmt),
    /// `{{#head}}` (rapport n° 51).
    Head,
    /// `{{#code <langue>}} ... {{/code}}` : le bloc déjà coloré et échappé.
    Code(String),
    /// `{{#jsonld}} ... {{/jsonld}}` (30 décembre 2026) : le script de
    /// données structurées, déjà découpé en texte et en valeurs.
    JsonLd(Vec<TNode>),
    /// `{{markdown chemin}}` (10 décembre 2026).
    /// Chemin, et `editorial` (30 décembre 2026).
    Markdown(Vec<String>, bool),
    Else,
    Close(String),
}

fn merge_text(nodes: Vec<TNode>) -> Vec<TNode> {
    let mut out: Vec<TNode> = Vec::new();
    for n in nodes {
        match (out.last_mut(), n) {
            (Some(TNode::Text(a)), TNode::Text(b)) => a.push_str(&b),
            (_, n) => out.push(n),
        }
    }
    out
}

/// Attributs dont la valeur est lue par une personne : dans une
/// application à plusieurs langues, leur texte vient d'un message.
/// Après le rapport n° 43 : aussi les attributs ARIA qui portent du texte,
/// et `value` d'un `<input>` bouton (jugé à part, à la fin de la balise).
const TEXT_ATTRS: &[&str] = &[
    "abbr",
    "alt",
    "title",
    "placeholder",
    "label",
    "aria-label",
    "data-calendar-label",
    "data-markdown-labels",
    "data-form-offline",
    "data-form-failed",
    "data-form-expired",
    "data-form-gone",
    "data-form-too-large",
    "data-form-saving",
    "data-form-saved",
    "data-form-conflict",
    "data-form-kept",
    "aria-description",
    "aria-placeholder",
    "aria-roledescription",
    "aria-valuetext",
    "aria-braillelabel",
    "aria-brailleroledescription",
];

/// Éléments d'animation SVG : ils réécrivent un attribut de leur parent
/// (`<set attributeName="href" to="...">`). Aucune interpolation n'y entre
/// (après le rapport n° 43).
const SVG_ANIMATIONS: &[&str] = &[
    "set",
    "animate",
    "animatemotion",
    "animatetransform",
    "animatecolor",
    "discard",
];

/// Références nommées qui ne désignent pas une lettre : espaces,
/// ponctuation, symboles. Toute autre référence nommée (`&Eacute;`) compte
/// comme une lettre.
const SYMBOL_ENTITIES: &[&str] = &[
    "nbsp", "amp", "lt", "gt", "quot", "apos", "mdash", "ndash", "hellip", "middot", "laquo", "raquo", "lsaquo",
    "rsaquo", "ldquo", "rdquo", "lsquo", "rsquo", "bdquo", "sbquo", "copy", "reg", "trade", "bull", "times", "divide",
    "minus", "plusmn", "deg", "para", "sect", "euro", "pound", "yen", "cent", "curren", "rarr", "larr", "uarr", "darr",
    "harr", "rArr", "lArr", "hArr", "thinsp", "ensp", "emsp", "zwnj", "zwj", "lrm", "rlm", "shy", "dagger", "Dagger",
    "permil", "prime", "Prime", "frac12", "frac14", "frac34", "sup1", "sup2", "sup3", "iexcl", "iquest", "brvbar",
    "not", "macr", "acute", "cedil", "uml", "hearts", "spades", "clubs", "diams", "loz", "check", "star", "starf",
    "colon", "comma", "period", "excl", "quest", "num", "dollar", "percnt", "ast", "plus", "equals", "sol", "bsol",
    "lpar", "rpar", "lsqb", "rsqb", "lcub", "rcub", "vert", "verbar", "Tab", "NewLine",
];

/// Attributs de présentation SVG qui acceptent `url(...)` : aucune
/// interpolation (rapport n° 44, B7).
const SVG_URL_ATTRS: &[&str] = &[
    "fill",
    "stroke",
    "filter",
    "mask",
    "clip-path",
    "cursor",
    "marker-start",
    "marker-mid",
    "marker-end",
];

/// Propriétés et descripteurs CSS dont une chaîne est montrée à une
/// personne (rapport n° 44, B9). `font-family`, `grid-template-areas`,
/// `url("...")` ou un sélecteur `[type="text"]` ne montrent rien.
const SHOWN_CSS: &[&str] = &[
    "content",
    "quotes",
    "list-style",
    "list-style-type",
    "symbols",
    "additive-symbols",
    "prefix",
    "suffix",
    "pad",
    "negative",
    "text-overflow",
    "text-emphasis",
    "text-emphasis-style",
    "hyphenate-character",
    "string-set",
];

/// Ce qu'une feuille de style montre.
#[derive(Default, Debug, PartialEq)]
struct CssText {
    /// Première chaîne montrée qui porte des mots.
    shown: Option<String>,
    /// Clés lues par une propriété montrée : `attr:data-x`, `var:--x`.
    reads: Vec<String>,
    /// Propriété personnalisée qui lit une clé : (`var:--a`, clé).
    links: Vec<(String, String)>,
    /// Chaînes des propriétés personnalisées qui portent des mots.
    vars: Vec<(String, String)>,
}

/// Lit une feuille de style (sans commentaires) déclaration par
/// déclaration, chaînes comprises : les séparateurs `;`, `{`, `}` d'une
/// chaîne ne coupent rien.
fn css_text(css: &str) -> CssText {
    let mut found = CssText::default();
    let mut decl = String::new();
    let mut chars = css.chars().peekable();
    let mut quote: Option<char> = None;
    let flush = |decl: &mut String, found: &mut CssText| {
        css_declaration(decl, found);
        decl.clear();
    };
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            decl.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    decl.push(n);
                }
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for d in chars.by_ref() {
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
            }
            '"' | '\'' => {
                quote = Some(c);
                decl.push(c);
            }
            ';' | '{' | '}' => flush(&mut decl, &mut found),
            _ => decl.push(c),
        }
    }
    flush(&mut decl, &mut found);
    found
}

/// Une déclaration `propriété: valeur`.
fn css_declaration(decl: &str, found: &mut CssText) {
    let Some((prop, value)) = decl.split_once(':') else {
        return;
    };
    let prop = prop.trim().to_ascii_lowercase();
    let (strings, reads) = css_value(value);
    if prop.starts_with("--") {
        let key = format!("var:{prop}");
        if let Some(excerpt) = strings.iter().find_map(|s| words(s)) {
            found.vars.push((key.clone(), excerpt));
        }
        for r in reads {
            found.links.push((key.clone(), r));
        }
    } else if SHOWN_CSS.contains(&prop.as_str()) {
        if found.shown.is_none() {
            found.shown = strings.iter().find_map(|s| words(s));
        }
        found.reads.extend(reads);
    }
}

/// Les chaînes d'une valeur CSS (échappements `\42` décodés) et les clés
/// qu'elle lit (`attr(data-x)`, `var(--x)`).
fn css_value(value: &str) -> (Vec<String>, Vec<String>) {
    let mut strings = Vec::new();
    let mut reads = Vec::new();
    let mut outside = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' && c != '\'' {
            outside.push(c);
            continue;
        }
        outside.push(' ');
        let mut s = String::new();
        while let Some(d) = chars.next() {
            if d == c {
                break;
            }
            if d != '\\' {
                s.push(d);
                continue;
            }
            // Échappement : 1 à 6 chiffres hexadécimaux (et une espace),
            // un saut de ligne (ignoré), ou le caractère suivant.
            let mut hex = String::new();
            while hex.len() < 6 && chars.peek().is_some_and(char::is_ascii_hexdigit) {
                hex.push(chars.next().unwrap_or('0'));
            }
            if hex.is_empty() {
                match chars.next() {
                    Some('\n') | None => {}
                    Some(n) => s.push(n),
                }
            } else {
                s.push(
                    u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .unwrap_or('\u{FFFD}'),
                );
                if chars.peek().is_some_and(|w| w.is_whitespace()) {
                    chars.next();
                }
            }
        }
        strings.push(s);
    }
    let lower = outside.to_ascii_lowercase();
    for (func, prefix) in [("attr(", "attr:"), ("var(", "var:")] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(func) {
            let start = from + at + func.len();
            from = start;
            if lower[..start - func.len()]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                continue;
            }
            let name: String = lower[start..]
                .trim_start()
                .chars()
                .take_while(|c| !(c.is_whitespace() || matches!(c, ')' | ',')))
                .collect();
            if !name.is_empty() {
                reads.push(format!("{prefix}{name}"));
            }
        }
    }
    (strings, reads)
}

/// Extrait (40 caractères au plus) d'un texte qui porte des mots : au moins
/// une lettre hors des références HTML (`&nbsp;`, `&#8212;`). Chiffres,
/// ponctuation et symboles seuls ne sont pas des mots.
pub fn words(text: &str) -> Option<String> {
    let mut rest = text;
    let mut found = false;
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix('&')
            && let Some(num) = r.strip_prefix('#')
        {
            // Référence numérique, `;` final facultatif comme pour le
            // navigateur (`&#66&#111&#110` se lit « Bon » : rapport n° 44).
            let (hex, digits) = match num.strip_prefix(['x', 'X']) {
                Some(h) => (true, h),
                None => (false, num),
            };
            let len = digits
                .find(|d: char| !(if hex { d.is_ascii_hexdigit() } else { d.is_ascii_digit() }))
                .unwrap_or(digits.len());
            if len > 0 {
                let letter = u32::from_str_radix(&digits[..len.min(8)], if hex { 16 } else { 10 })
                    .ok()
                    .and_then(char::from_u32)
                    .is_none_or(char::is_alphabetic);
                if letter {
                    found = true;
                    break;
                }
                let after = &digits[len..];
                rest = after.strip_prefix(';').unwrap_or(after);
                continue;
            }
        }
        if let Some(r) = rest.strip_prefix('&') {
            let end = r
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
                .unwrap_or(r.len());
            if end > 0 && r[end..].starts_with(';') {
                // Une référence se lit comme le navigateur la lit : `&#69;`
                // et `&Eacute;` sont des lettres (après le rapport n° 43).
                let name = &r[..end];
                let letter = match name.strip_prefix('#') {
                    Some(_) => decode_attr(&format!("&{name};")).is_none_or(|d| d.chars().any(char::is_alphabetic)),
                    None => !SYMBOL_ENTITIES.contains(&name),
                };
                if letter {
                    found = true;
                    break;
                }
                rest = &r[end + 1..];
                continue;
            }
        }
        if c.is_alphabetic() {
            found = true;
            break;
        }
        rest = &rest[c.len_utf8()..];
    }
    if !found {
        return None;
    }
    let squeezed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut excerpt: String = squeezed.chars().take(40).collect();
    if squeezed.chars().count() > 40 {
        excerpt.push('…');
    }
    Some(excerpt)
}

/// Appel de message lu : (clé, paramètres), ou (message, correction).
type MsgCall = Result<(String, Vec<(String, Vec<String>)>), (String, String)>;

/// Lit l'intérieur de `{{t 'clé' nom=chemin ...}}`, après `t`.
fn message_call(s: &str) -> MsgCall {
    let usage = "write `{{t 'section.name'}}`, with parameters `{{t 'posts.count' count=user.posts}}`";
    if s.starts_with('"') {
        return Err((
            "the key of a message is in double quotes".into(),
            "use single quotes, which also fit inside an attribute: `{{t 'section.name'}}`".into(),
        ));
    }
    let Some(body) = s.strip_prefix('\'') else {
        return Err(("the key of a message is not quoted".into(), usage.into()));
    };
    let Some(end) = body.find('\'') else {
        return Err(("the key of a message is never closed".into(), usage.into()));
    };
    let key = &body[..end];
    if key.is_empty() {
        return Err(("the key of a message is empty".into(), usage.into()));
    }
    let rest = &body[end + 1..];
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return Err((
            format!("unexpected `{}` after the key", crate::diag::clip(rest.trim())),
            usage.into(),
        ));
    }
    let mut args: Vec<(String, Vec<String>)> = Vec::new();
    for word in rest.split_whitespace() {
        let Some((name, path)) = word.split_once('=') else {
            return Err((
                format!("`{}` is not a parameter", crate::diag::clip(word)),
                "pass each parameter as `name=path`, for example `count=user.posts`".into(),
            ));
        };
        if !is_name(name) {
            return Err((
                format!("`{}` is not a parameter name", crate::diag::clip(name)),
                "a parameter name is lowercase letters, digits and `_`, as written between braces in the message"
                    .into(),
            ));
        }
        if !is_path(path) {
            return Err((
                format!("the value of parameter `{name}` is not a path"),
                format!(
                    "pass a value read from the page, such as `{name}=post.title`; fixed words belong in the message itself"
                ),
            ));
        }
        if args.iter().any(|(n, _)| n == name) {
            return Err((
                format!("parameter `{name}` is given twice"),
                "give each parameter once".into(),
            ));
        }
        args.push((name.to_string(), path.split('.').map(String::from).collect()));
    }
    Ok((key.to_string(), args))
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        && !s.as_bytes()[0].is_ascii_digit()
}

/// Valeur d'attribut telle que la lit un navigateur : références numériques
/// (`&#112;`, `&#x70;`, `;` final facultatif) et entités nommées courantes
/// décodées. `None` si une référence n'est pas reconnue : l'appelant tient
/// alors la valeur pour inconnue (après le rapport n° 35).
pub fn decode_attr(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(num) = rest.strip_prefix('#') {
            let (hex, digits) = match num.strip_prefix(['x', 'X']) {
                Some(h) => (true, h),
                None => (false, num),
            };
            let len = digits
                .find(|c: char| {
                    if hex {
                        !c.is_ascii_hexdigit()
                    } else {
                        !c.is_ascii_digit()
                    }
                })
                .unwrap_or(digits.len());
            if len == 0 || len > 8 {
                return None;
            }
            let n = u32::from_str_radix(&digits[..len], if hex { 16 } else { 10 }).ok()?;
            out.push(char::from_u32(n)?);
            rest = &digits[len..];
            rest = rest.strip_prefix(';').unwrap_or(rest);
            continue;
        }
        let end = rest.find(';')?;
        out.push(match &rest[..end] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => return None,
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn is_path(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(is_name) && !matches!(s, "true" | "false" | "null" | "not" | "and" | "or")
}

// ---- Expressions de `#if` ----

#[derive(Clone, Debug, PartialEq)]
enum ET {
    Path(String),
    Str(String),
    Int(i64),
    EqEq,
    NotEq,
    Ord(OrdOp),
    LP,
    RP,
}

struct EP {
    toks: Vec<ET>,
    pos: usize,
}

impl EP {
    fn lex(&mut self, s: &str) -> Result<(), String> {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_whitespace() {
                i += 1;
            } else if c == b'(' {
                self.toks.push(ET::LP);
                i += 1;
            } else if c == b')' {
                self.toks.push(ET::RP);
                i += 1;
            } else if s[i..].starts_with("==") {
                self.toks.push(ET::EqEq);
                i += 2;
            } else if s[i..].starts_with("!=") {
                self.toks.push(ET::NotEq);
                i += 2;
            } else if c == b'<' || c == b'>' {
                let eq = b.get(i + 1) == Some(&b'=');
                self.toks.push(ET::Ord(match (c, eq) {
                    (b'<', false) => OrdOp::Lt,
                    (b'<', true) => OrdOp::Le,
                    (_, false) => OrdOp::Gt,
                    (_, true) => OrdOp::Ge,
                }));
                i += 1 + usize::from(eq);
            } else if c == b'\'' {
                let Some(end) = s[i + 1..].find('\'') else {
                    return Err("unterminated string in condition".into());
                };
                self.toks.push(ET::Str(s[i + 1..i + 1 + end].to_string()));
                i += end + 2;
            } else if c == b'"' {
                return Err("double-quoted string in condition; use single quotes".into());
            } else if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
                let st = i;
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                self.toks
                    .push(ET::Int(s[st..i].parse().map_err(|_| "number too large".to_string())?));
            } else if c.is_ascii_lowercase() || c == b'_' {
                let st = i;
                while i < b.len()
                    && (b[i].is_ascii_lowercase() || b[i].is_ascii_digit() || b[i] == b'_' || b[i] == b'.')
                {
                    i += 1;
                }
                self.toks.push(ET::Path(s[st..i].to_string()));
            } else {
                let ch = s[i..].chars().next().unwrap();
                return Err(match ch {
                    '=' => "`=` in condition; write `==`".to_string(),
                    '&' | '|' | '!' => "write `and`, `or`, `not`".to_string(),
                    _ => format!("unexpected character `{ch}` in condition"),
                });
            }
        }
        Ok(())
    }

    fn done(&self) -> bool {
        self.pos >= self.toks.len()
    }

    fn rest(&self) -> String {
        format!("{:?}", self.toks.get(self.pos))
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(self.toks.get(self.pos), Some(ET::Path(p)) if p == w)
    }

    fn expr(&mut self, span: Span) -> Result<TExpr, String> {
        let mut l = self.and(span)?;
        while self.is_word("or") {
            self.pos += 1;
            let r = self.and(span)?;
            l = TExpr::Or(Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn and(&mut self, span: Span) -> Result<TExpr, String> {
        let mut l = self.not(span)?;
        while self.is_word("and") {
            self.pos += 1;
            let r = self.not(span)?;
            l = TExpr::And(Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn not(&mut self, span: Span) -> Result<TExpr, String> {
        if self.is_word("not") {
            self.pos += 1;
            return Ok(TExpr::Not(Box::new(self.not(span)?)));
        }
        let l = self.atom(span)?;
        match self.toks.get(self.pos) {
            Some(ET::EqEq) => {
                self.pos += 1;
                let r = self.atom(span)?;
                Ok(TExpr::Eq(Box::new(l), Box::new(r)))
            }
            Some(ET::NotEq) => {
                self.pos += 1;
                let r = self.atom(span)?;
                Ok(TExpr::Ne(Box::new(l), Box::new(r)))
            }
            Some(ET::Ord(op)) => {
                let op = *op;
                self.pos += 1;
                let r = self.atom(span)?;
                Ok(TExpr::Ord(op, Box::new(l), Box::new(r)))
            }
            _ => Ok(l),
        }
    }

    fn atom(&mut self, span: Span) -> Result<TExpr, String> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        match t {
            Some(ET::LP) => {
                let e = self.expr(span)?;
                if self.toks.get(self.pos) != Some(&ET::RP) {
                    return Err("missing `)` in condition".into());
                }
                self.pos += 1;
                Ok(e)
            }
            Some(ET::Str(s)) => Ok(TExpr::Str(s)),
            Some(ET::Int(n)) => Ok(TExpr::Int(n)),
            Some(ET::Path(p)) => Ok(match p.as_str() {
                "true" => TExpr::Bool(true),
                "false" => TExpr::Bool(false),
                "null" => TExpr::Null,
                "and" | "or" | "not" => return Err(format!("unexpected `{p}` in condition")),
                _ => {
                    if !is_path(&p) {
                        return Err(format!("`{p}` is not a valid path"));
                    }
                    TExpr::Path(p.split('.').map(String::from).collect(), span)
                }
            }),
            Some(other) => Err(format!("unexpected {other:?} in condition")),
            None => Err("condition is incomplete".into()),
        }
    }
}

#[cfg(test)]
mod attr_tests {
    use super::decode_attr;

    #[test]
    fn attribute_values_are_decoded_as_a_browser_reads_them() {
        assert_eq!(decode_attr("password").as_deref(), Some("password"));
        assert_eq!(decode_attr("&#112;assword").as_deref(), Some("password"));
        assert_eq!(decode_attr("&#x50;ASSWORD").as_deref(), Some("PASSWORD"));
        assert_eq!(decode_attr("&#X70;assword").as_deref(), Some("password"));
        assert_eq!(decode_attr("&#112assword").as_deref(), Some("password"));
        assert_eq!(decode_attr("a&amp;b&lt;").as_deref(), Some("a&b<"));
        // Une référence inconnue ou mal formée : valeur inconnue.
        assert_eq!(decode_attr("pass&shy;word"), None);
        assert_eq!(decode_attr("&#;"), None);
        assert_eq!(decode_attr("&#xD800;"), None);
        assert_eq!(decode_attr("a & b"), None);
    }
}
