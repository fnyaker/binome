//! Les textes en dur d'un fichier Rust, et leur mise dans `tr!`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, Item, LitStr, Macro, Pat, Stmt, Token};

use super::cles::{attribut_de_test, chaine};
use super::format::Texte;
use super::importer::importer;
use super::mots::{accord_colle, est_bout, est_mot, est_texte, lettres, phrase_entiere};

/// Un texte en dur ; `pourquoi` : ce qui oblige à le reprendre à la main, `None`
/// si l'outil sait le faire.
pub struct Repere {
    pub texte: String,
    pub ligne: usize,
    pub pourquoi: Option<&'static str>,
    changement: Option<Changement>,
}

struct Changement {
    ou: Range<usize>,
    neuf: String,
    macro_: &'static str,
}

/// Où tombe une chaîne, d'après ce qui l'entoure.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// Rendue, ou rangée quelque part.
    Rendue,
    /// Donnée à une fonction : une référence y vit assez longtemps.
    Donnee,
    /// Jamais lue par personne.
    Jamais,
    /// Comparée à un autre texte.
    Comparee,
    /// Collée à un autre texte.
    Collee,
}

/// Les macros du journal technique : il reste en français.
const JOURNAL: &str = "trace debug info warn error event span trace_span debug_span info_span warn_span \
    error_span log";
/// Celles dont le texte ne sort que si Binome a un bogue, et celles sans texte.
const MUETTES: &str = "panic assert assert_eq assert_ne debug_assert debug_assert_eq debug_assert_ne \
    unreachable todo unimplemented env option_env include_str include_bytes include \
    stringify cfg compile_error format_description datetime";
/// Celles qui écrivent leur texte ailleurs : à reprendre à la main.
const ECRIVENT: &str = "print println eprint eprintln write writeln bail anyhow ensure";
/// Les fonctions et méthodes dont aucun argument n'est montré.
const SANS_TEXTE: &str = "expect expect_err arg args env env_remove current_dir execute execute_batch prepare \
    prepare_cached query query_row query_map pragma_update header route Command::new \
    Regex::new RegexSet::new Path::new PathBuf::from from_str var var_os set_var";
/// Celles qui comparent leur premier argument à un autre texte.
const COMPARENT: &str = "contains starts_with ends_with strip_prefix strip_suffix trim_start_matches \
    trim_end_matches trim_matches find rfind split split_once rsplit rsplit_once splitn \
    rsplitn split_terminator split_inclusive matches replace replacen eq ne \
    eq_ignore_ascii_case get get_mut contains_key remove entry binary_search";
/// Celles qui rendent le texte de l'objet, ou le font passer.
const TRANSPARENTES: &str = "to_string to_owned into as_str as_ref clone iter into_iter to_vec";
const ENVELOPPES: &str = "Some Ok Err String::from Box::new Cow::Borrowed Cow::from";

struct Visiteur<'s> {
    source: &'s str,
    trouves: Vec<Repere>,
    place: Place,
    /// Dans une phrase, une macro… : rien n'est automatique, et pourquoi.
    main: Option<&'static str>,
    constante: bool,
    /// Dans un tableau rendu par référence : il doit rester constant.
    promu: bool,
    /// Dans un module écrit dans le fichier, ou un objet sous condition : une
    /// macro s'y écrit avec son chemin.
    profondeur: usize,
    /// Les lignes qu'un marqueur exclut.
    exclues: HashSet<usize>,
    /// Les chaînes que leurs voisines disent être des textes.
    voisines: HashSet<usize>,
    compares: HashSet<String>,
}

fn exclues(source: &str) -> HashSet<usize> {
    let lignes: Vec<&str> = source.lines().map(str::trim_start).collect();
    let mut r = HashSet::new();
    for (i, l) in lignes.iter().enumerate() {
        let raison = l
            .strip_prefix("//")
            .and_then(|l| l.trim_start().strip_prefix("pas-un-texte"))
            .and_then(|l| l.trim_start().strip_prefix(':'));
        if raison.is_some_and(|r| !r.trim().is_empty()) {
            // La raison peut tenir sur plusieurs lignes.
            let suite = lignes[i..].iter().take_while(|l| l.starts_with("//"));
            r.insert(i + suite.count() + 1);
        }
    }
    r
}

pub fn ligne(s: Span) -> usize {
    s.start().line
}

pub fn de_test(attributs: &[Attribute]) -> bool {
    attributs.iter().any(|a| {
        let mut jetons = TokenStream::new();
        // Le dedans des crochets, tel qu'il est écrit.
        quote_meta(&a.meta, &mut jetons);
        attribut_de_test(&jetons)
    })
}

fn quote_meta(m: &syn::Meta, jetons: &mut TokenStream) {
    let mots = |p: &syn::Path| -> TokenStream {
        p.segments
            .iter()
            .map(|s| TokenTree::Ident(s.ident.clone()))
            .collect()
    };
    match m {
        syn::Meta::Path(p) => jetons.extend(mots(p)),
        syn::Meta::List(l) => {
            jetons.extend(mots(&l.path));
            jetons.extend([TokenTree::Group(proc_macro2::Group::new(
                proc_macro2::Delimiter::Parenthesis,
                l.tokens.clone(),
            ))]);
        }
        syn::Meta::NameValue(_) => {}
    }
}

fn sous_condition(attributs: &[Attribute]) -> bool {
    attributs.iter().any(|a| a.path().is_ident("cfg"))
}

fn attributs_d_une_ligne(s: &Stmt) -> &[Attribute] {
    match s {
        Stmt::Local(l) => &l.attrs,
        Stmt::Macro(m) => &m.attrs,
        Stmt::Expr(e, _) => match e {
            Expr::Assign(x) => &x.attrs,
            Expr::Block(x) => &x.attrs,
            Expr::Call(x) => &x.attrs,
            Expr::If(x) => &x.attrs,
            Expr::Macro(x) => &x.attrs,
            Expr::Match(x) => &x.attrs,
            Expr::MethodCall(x) => &x.attrs,
            Expr::Return(x) => &x.attrs,
            _ => &[],
        },
        Stmt::Item(_) => &[],
    }
}

pub fn attributs(i: &Item) -> &[Attribute] {
    match i {
        Item::Const(x) => &x.attrs,
        Item::Enum(x) => &x.attrs,
        Item::Fn(x) => &x.attrs,
        Item::Impl(x) => &x.attrs,
        Item::Macro(x) => &x.attrs,
        Item::Mod(x) => &x.attrs,
        Item::Static(x) => &x.attrs,
        Item::Struct(x) => &x.attrs,
        Item::Trait(x) => &x.attrs,
        Item::Use(x) => &x.attrs,
        _ => &[],
    }
}

/// Le nom appelé : `f`, ou `Type::new` s'il y a un type devant.
fn nom_appele(f: &Expr) -> (String, String) {
    let Expr::Path(p) = f else {
        return Default::default();
    };
    let l: Vec<String> = p
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    let court = l.last().cloned().unwrap_or_default();
    (court, l[l.len().saturating_sub(2)..].join("::"))
}

fn dans(liste: &str, nom: &str) -> bool {
    liste.split_whitespace().any(|m| m == nom)
}

fn arguments(m: &Macro) -> syn::Result<Vec<Expr>> {
    arguments_de(m.tokens.clone())
}

fn arguments_de(jetons: TokenStream) -> syn::Result<Vec<Expr>> {
    let l = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(jetons)?;
    Ok(l.into_iter().collect())
}

pub fn nom_macro(m: &Macro) -> String {
    m.path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

pub fn litteral(e: &Expr) -> Option<&LitStr> {
    match e {
        Expr::Lit(l) => match &l.lit {
            syn::Lit::Str(s) => Some(s),
            _ => None,
        },
        Expr::Group(g) => litteral(&g.expr),
        Expr::Paren(p) => litteral(&p.expr),
        _ => None,
    }
}

/// La chaîne d'une expression, écrite telle quelle ou dans `format!`.
fn chaine_de(e: &Expr) -> Option<LitStr> {
    match e {
        Expr::Macro(m) if nom_macro(&m.mac) == "format" => {
            chaine(&m.mac.tokens.clone().into_iter().next()?)
        }
        Expr::Reference(r) => chaine_de(&r.expr),
        Expr::MethodCall(m) if dans(TRANSPARENTES, &m.method.to_string()) => chaine_de(&m.receiver),
        Expr::Call(c)
            if dans(ENVELOPPES, &nom_appele(&c.func).0)
                || dans(ENVELOPPES, &nom_appele(&c.func).1) =>
        {
            chaine_de(c.args.first()?)
        }
        Expr::Paren(p) => chaine_de(&p.expr),
        Expr::Group(p) => chaine_de(&p.expr),
        _ => litteral(e).cloned(),
    }
}

fn cle_de(t: &LitStr) -> String {
    Texte::lire(&t.value()).map_or_else(|_| t.value(), |t| t.cle)
}

/// Ce que rend une expression : ses branches, une par une.
fn issues<'e>(e: &'e Expr, l: &mut Vec<&'e Expr>) {
    let fin = |b: &'e syn::Block, l: &mut Vec<&'e Expr>| {
        if let Some(Stmt::Expr(e, None)) = b.stmts.last() {
            issues(e, l);
        }
    };
    match e {
        Expr::If(i) => {
            fin(&i.then_branch, l);
            if let Some((_, sinon)) = &i.else_branch {
                issues(sinon, l);
            }
        }
        Expr::Match(m) => {
            for a in &m.arms {
                issues(&a.body, l);
            }
        }
        Expr::Block(b) => fin(&b.block, l),
        Expr::Paren(p) => issues(&p.expr, l),
        _ => l.push(e),
    }
}

/// Les cases d'un tuple, d'une structure ou d'un appel ; sinon l'expression.
fn cases<'e>(e: &'e Expr, chemin: &str, r: &mut Vec<(String, &'e Expr)>) {
    let suite = |l: Vec<&'e Expr>, nom: &str, r: &mut Vec<(String, &'e Expr)>| {
        for (i, x) in l.into_iter().enumerate() {
            cases(x, &format!("{chemin}/{nom}{i}"), r);
        }
    };
    match e {
        Expr::Tuple(t) => suite(t.elems.iter().collect(), "", r),
        Expr::Call(c) if chaine_de(e).is_none() => {
            suite(c.args.iter().collect(), &nom_appele(&c.func).1, r);
        }
        Expr::Struct(s) => {
            for f in &s.fields {
                if let syn::Member::Named(n) = &f.member {
                    cases(&f.expr, &format!("{chemin}/{n}"), r);
                }
            }
        }
        _ => r.push((chemin.to_string(), e)),
    }
}

/// Un entier 0, 1 ou 2 : la borne d'un accord.
fn est_borne(e: &Expr) -> bool {
    matches!(e, Expr::Lit(l) if matches!(&l.lit, syn::Lit::Int(n) if matches!(n.base10_digits(), "1" | "2")))
}

/// `n > 1`, `n == 1`, `n < 2`…
fn compte(cond: &Expr) -> bool {
    matches!(cond, Expr::Binary(b) if est_borne(&b.right) && !matches!(b.op, syn::BinOp::And(_) | syn::BinOp::Or(_)))
}

/// Vrai si l'expression choisit elle-même entre deux bouts de texte.
struct Choix(bool);
impl<'a> Visit<'a> for Choix {
    fn visit_expr(&mut self, e: &'a Expr) {
        if matches!(e, Expr::If(_) | Expr::Match(_)) {
            let mut l = Vec::new();
            issues(e, &mut l);
            let texte = |t: LitStr| lettres(&cle_de(&t)) > 0;
            self.0 |= l.iter().any(|e| chaine_de(e).is_some_and(texte));
        }
        // Une fonction donnée en argument écrit ses propres phrases.
        if !matches!(e, Expr::Closure(_)) {
            visit::visit_expr(self, e);
        }
    }
}

const ACCORD: &str = "un accord ou un bout de phrase au choix : trn!, ou une phrase par cas";

impl Visiteur<'_> {
    fn noter(
        &mut self,
        texte: String,
        ou: Span,
        pourquoi: Option<&'static str>,
        changement: Changement,
    ) {
        let ligne = ligne(ou);
        if self.exclues.contains(&ligne) {
            return;
        }
        self.trouves.push(Repere {
            texte,
            ligne,
            pourquoi,
            changement: pourquoi.is_none().then_some(changement),
        });
    }

    fn avec(&mut self, place: Place, f: impl FnOnce(&mut Self)) {
        let avant = std::mem::replace(&mut self.place, place);
        f(self);
        self.place = avant;
    }

    fn a_la_main(&mut self, pourquoi: Option<&'static str>, f: impl FnOnce(&mut Self)) {
        let avant = self.main;
        self.main = self.main.or(pourquoi);
        f(self);
        self.main = avant;
    }

    /// Une macro de `binome-langue`, avec son chemin si l'import ne se voit pas.
    fn macro_(&self, nom: &str) -> String {
        if self.profondeur > 0 {
            format!("binome_langue::{nom}!")
        } else {
            format!("{nom}!")
        }
    }

    /// Ce qui, autour d'un texte, oblige à le reprendre à la main.
    fn empeche(&self, cle: &str) -> Option<&'static str> {
        if self.place == Place::Comparee {
            Some("comparé à un autre texte")
        } else if self.main == Some(PHRASE) && phrase_entiere(cle) {
            None
        } else if self.main.is_some() {
            self.main
        } else if self.promu && !self.constante {
            Some("dans un tableau rendu par référence : texte!, puis dire")
        } else if self.place == Place::Collee && !phrase_entiere(cle) {
            Some("un bout de phrase, collé à d'autres")
        } else if est_bout(cle) {
            Some("un bout de phrase")
        } else {
            None
        }
    }

    fn est_vu(&self, cle: &str, ou: Span) -> bool {
        self.place != Place::Jamais
            && (est_texte(cle) || (est_mot(cle) && self.voisines.contains(&ou.byte_range().start)))
    }

    fn chaine(&mut self, t: &LitStr) {
        let texte = t.value();
        if self.place == Place::Comparee {
            self.compares.insert(texte.clone());
        }
        if !self.est_vu(&texte, t.span()) {
            return;
        }
        let ou = t.span().byte_range();
        let brut = &self.source[ou.clone()];
        let precise = texte
            .contains("||")
            .then_some("« || » y dirait une précision");
        let macro_ = if self.constante { "texte" } else { "tr" };
        let ecrit = if self.constante {
            brut.to_string()
        } else {
            doubler(brut)
        };
        let neuf = format!("{}({ecrit})", self.macro_(macro_));
        let pourquoi = self.empeche(&texte).or(precise);
        self.noter(texte, t.span(), pourquoi, Changement { ou, neuf, macro_ });
    }

    /// `format!` et, avec `a_ecrire`, les macros qui écrivent leur texte.
    fn format(&mut self, m: &Macro, a_ecrire: bool) {
        let Ok(args) = arguments(m) else {
            return self.jetons(m.tokens.clone());
        };
        let Some(rang) = args.iter().position(|e| litteral(e).is_some()) else {
            return self.donnes(args.iter());
        };
        let t = litteral(&args[rang]).unwrap();
        let lu = Texte::lire(&t.value());
        let cle = lu.as_ref().map_or_else(|_| t.value(), |l| l.cle.clone());
        self.donnes(args[..rang].iter());
        let vu = self.est_vu(&cle, t.span());
        if vu {
            let mut choix = Choix(false);
            for a in &args[rang + 1..] {
                choix.visit_expr(a);
            }
            let pourquoi = if a_ecrire {
                Some("écrit par une macro : écris(« {} », tr!(…)), ou une erreur faite de tr!")
            } else if choix.0 || accord_colle(&cle) {
                Some(ACCORD)
            } else if lu.is_err() {
                Some("une valeur que tr! refuse")
            } else if t.value().contains("||") {
                Some("« || » y dirait une précision")
            } else {
                self.empeche(&cle)
            };
            let seul = args.len() == 1 && lu.is_ok_and(|l| l.valeurs.is_empty());
            let ou = m.path.span().byte_range().start..m.bang_token.span().byte_range().end;
            let changement = if seul {
                let brut = &self.source[t.span().byte_range()];
                let fin = m.delimiter.span().close().byte_range().end;
                Changement {
                    ou: ou.start..fin,
                    neuf: format!("{}({brut}).to_string()", self.macro_("tr")),
                    macro_: "tr",
                }
            } else {
                Changement {
                    ou,
                    neuf: self.macro_("tr"),
                    macro_: "tr",
                }
            };
            self.noter(cle, t.span(), pourquoi, changement);
        }
        self.a_la_main(vu.then_some(PHRASE), |s| s.donnes(args[rang + 1..].iter()));
    }

    fn donnes<'a>(&mut self, l: impl Iterator<Item = &'a Expr>) {
        let promu = std::mem::replace(&mut self.promu, false);
        let place = if self.place == Place::Jamais {
            Place::Jamais
        } else {
            Place::Donnee
        };
        self.avec(place, |s| l.for_each(|e| s.visit_expr(e)));
        self.promu = promu;
    }

    /// Des jetons qu'on ne sait pas lire comme du Rust : les macros qui s'y
    /// trouvent se lisent, les chaînes se notent à la main.
    fn jetons(&mut self, jetons: TokenStream) {
        let l: Vec<TokenTree> = jetons.into_iter().collect();
        let mut i = 0;
        while i < l.len() {
            if i + 2 < l.len()
                && matches!(&l[i + 1], TokenTree::Punct(p) if p.as_char() == '!')
                && matches!(&l[i + 2], TokenTree::Group(_))
                && let Ok(m) = syn::parse2::<Macro>(l[i..i + 3].iter().cloned().collect())
            {
                self.visit_macro(&m);
                i += 3;
                continue;
            }
            match &l[i] {
                TokenTree::Group(g) => self.jetons(g.stream()),
                j => {
                    if let Some(t) = chaine(j) {
                        self.a_la_main(Some("dans une macro que l'outil ne lit pas"), |s| {
                            s.chaine(&t)
                        });
                    }
                }
            }
            i += 1;
        }
    }

    /// Une valeur de `json!` : ses clés ne sont pas des textes.
    fn json(&mut self, entree: ParseStream) -> syn::Result<()> {
        if entree.peek(syn::token::Brace) {
            let dedans;
            syn::braced!(dedans in entree);
            while !dedans.is_empty() {
                while !dedans.peek(Token![:]) || dedans.peek(Token![::]) {
                    dedans.parse::<TokenTree>()?;
                }
                dedans.parse::<Token![:]>()?;
                self.json(&dedans)?;
                dedans.parse::<Option<Token![,]>>()?;
            }
        } else if entree.peek(syn::token::Bracket) {
            let dedans;
            syn::bracketed!(dedans in entree);
            while !dedans.is_empty() {
                self.json(&dedans)?;
                dedans.parse::<Option<Token![,]>>()?;
            }
        } else {
            let e: Expr = entree.parse()?;
            self.donnes([&e].into_iter());
        }
        Ok(())
    }

    /// Juge chaque chaîne d'une table ou d'un choix d'après ses voisines.
    fn voisinage(&mut self, l: &[&Expr], au_moins: usize) {
        let mut colonnes: HashMap<String, Vec<LitStr>> = HashMap::new();
        for e in l {
            let mut r = Vec::new();
            cases(e, "", &mut r);
            for (nom, e) in r {
                if let Some(t) = chaine_de(e) {
                    colonnes.entry(nom).or_default().push(t);
                }
            }
        }
        for c in colonnes.values().filter(|c| c.len() >= au_moins) {
            let pleines: Vec<&LitStr> = c.iter().filter(|t| !t.value().is_empty()).collect();
            let textes = pleines.iter().filter(|t| est_texte(&cle_de(t))).count();
            let titres = pleines
                .iter()
                .all(|t| t.value().starts_with(char::is_uppercase));
            // Plus de la moitié des autres ; un seul suffit entre des titres.
            if textes * 2 > pleines.len().saturating_sub(1) || (textes > 0 && titres) {
                self.voisines
                    .extend(pleines.iter().map(|t| t.span().byte_range().start));
            }
        }
    }

    fn figer(&mut self, f: impl FnOnce(&mut Self)) {
        let avant = (self.constante, self.place);
        (self.constante, self.place) = (true, Place::Donnee);
        f(self);
        (self.constante, self.place) = avant;
    }

    fn marque(&self, attributs: &[Attribute], tout: Span) -> bool {
        let apres = attributs.last().map(|a| a.span().end().line + 1);
        self.exclues.contains(&ligne(tout))
            || attributs
                .iter()
                .any(|a| self.exclues.contains(&ligne(a.span())))
            || apres.is_some_and(|l| {
                // Le marqueur entre la doc et l'objet : sa première ligne suit.
                (l..l + 6).any(|l| self.exclues.contains(&l) && self.commente(attributs, l))
            })
    }

    /// Vrai si, de la fin des attributs à la ligne `l`, il n'y a que des commentaires.
    fn commente(&self, attributs: &[Attribute], l: usize) -> bool {
        let debut = attributs.last().map_or(0, |a| a.span().end().line);
        self.source
            .lines()
            .take(l - 1)
            .skip(debut)
            .all(|l| l.trim_start().starts_with("//"))
    }

    /// Une fonction, ou une fermeture : rien de ce qui l'entoure n'y vaut.
    fn a_part(&mut self, main: Option<&'static str>, f: impl FnOnce(&mut Self)) {
        let avant = (self.place, self.main, self.constante, self.promu);
        (self.place, self.main, self.constante, self.promu) = (Place::Rendue, main, false, false);
        f(self);
        (self.place, self.main, self.constante, self.promu) = avant;
    }
}

const PHRASE: &str = "une valeur dans une phrase";

/// Un littéral écrit pour `format!` : ses accolades doublées.
fn doubler(brut: &str) -> String {
    let brute = brut.starts_with('r');
    let mut r = String::new();
    let mut unicode = false;
    for (i, c) in brut.char_indices() {
        if !brute && c == '{' && brut[..i].ends_with("\\u") && !brut[..i].ends_with("\\\\u") {
            unicode = true;
        }
        if matches!(c, '{' | '}') && !unicode {
            r.push(c);
        }
        if c == '}' {
            unicode = false;
        }
        r.push(c);
    }
    r
}

impl<'a> Visit<'a> for Visiteur<'_> {
    fn visit_item(&mut self, i: &'a Item) {
        let a = attributs(i);
        if de_test(a) || self.marque(a, i.span()) {
            return;
        }
        // L'import d'une macro ne servirait pas là où cet objet n'existe pas.
        let option = sous_condition(a);
        self.profondeur += usize::from(option);
        let avant = std::mem::take(&mut self.voisines);
        visit::visit_item(self, i);
        self.voisines = avant;
        self.profondeur -= usize::from(option);
    }

    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        self.profondeur += 1;
        visit::visit_item_mod(self, m);
        self.profondeur -= 1;
    }

    fn visit_item_macro(&mut self, _: &'a syn::ItemMacro) {}

    fn visit_impl_item(&mut self, i: &'a syn::ImplItem) {
        let a: &[Attribute] = match i {
            syn::ImplItem::Fn(f) => &f.attrs,
            syn::ImplItem::Const(c) => &c.attrs,
            _ => &[],
        };
        if !de_test(a) && !self.marque(a, i.span()) {
            visit::visit_impl_item(self, i);
        }
    }

    fn visit_attribute(&mut self, a: &'a Attribute) {
        if a.path().is_ident("error")
            && let syn::Meta::List(l) = &a.meta
            && let Some(t) = l.tokens.clone().into_iter().next().and_then(|j| chaine(&j))
        {
            let cle = cle_de(&t);
            if est_texte(&cle) {
                let pourquoi = Some("#[error] : écris Display à la main, avec tr!");
                let rien = Changement {
                    ou: 0..0,
                    neuf: String::new(),
                    macro_: "tr",
                };
                self.noter(cle, t.span(), pourquoi, rien);
            }
        }
    }

    fn visit_item_const(&mut self, c: &'a syn::ItemConst) {
        self.figer(|s| s.visit_expr(&c.expr));
    }
    fn visit_impl_item_const(&mut self, c: &'a syn::ImplItemConst) {
        self.figer(|s| s.visit_expr(&c.expr));
    }
    fn visit_trait_item_const(&mut self, c: &'a syn::TraitItemConst) {
        self.figer(|s| c.default.iter().for_each(|(_, e)| s.visit_expr(e)));
    }
    fn visit_item_static(&mut self, c: &'a syn::ItemStatic) {
        self.figer(|s| s.visit_expr(&c.expr));
    }

    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        let main = f.sig.constness.map(|_| CONST_FN);
        self.a_part(main, |s| s.visit_block(&f.block));
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        let main = f.sig.constness.map(|_| CONST_FN);
        self.a_part(main, |s| s.visit_block(&f.block));
    }
    fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
        self.a_part(None, |s| f.default.iter().for_each(|b| s.visit_block(b)));
    }

    fn visit_block(&mut self, b: &'a syn::Block) {
        let place = self.place;
        for (i, st) in b.stmts.iter().enumerate() {
            let a = attributs_d_une_ligne(st);
            if de_test(a) {
                continue;
            }
            let option = usize::from(sous_condition(a));
            self.profondeur += option;
            match st {
                Stmt::Expr(e, None) if i + 1 == b.stmts.len() => self.visit_expr(e),
                _ => {
                    let (promu, main) = (self.promu, self.main);
                    self.promu = false;
                    if main == Some(PHRASE) {
                        self.main = None;
                    }
                    self.avec(Place::Donnee, |s| s.visit_stmt(st));
                    (self.promu, self.main) = (promu, main);
                }
            }
            self.profondeur -= option;
        }
        self.place = place;
    }

    fn visit_pat(&mut self, p: &'a Pat) {
        self.avec(Place::Comparee, |s| visit::visit_pat(s, p));
    }

    fn visit_type(&mut self, _: &'a syn::Type) {}

    fn visit_lit_str(&mut self, t: &'a LitStr) {
        self.chaine(t);
    }

    fn visit_expr_if(&mut self, i: &'a syn::ExprIf) {
        self.avec(Place::Donnee, |s| s.visit_expr(&i.cond));
        let mut l = Vec::new();
        if let Some(Stmt::Expr(e, None)) = i.then_branch.stmts.last() {
            issues(e, &mut l);
        }
        if let Some((_, sinon)) = &i.else_branch {
            issues(sinon, &mut l);
        }
        self.voisinage(&l, 2);
        let main = (compte(&i.cond)
            && l.len() > 1
            && l.iter().filter(|e| chaine_de(e).is_some()).count() > 1)
            .then_some(ACCORD);
        self.a_la_main(main, |s| {
            s.visit_block(&i.then_branch);
            i.else_branch.iter().for_each(|(_, e)| s.visit_expr(e));
        });
    }

    fn visit_expr_match(&mut self, m: &'a syn::ExprMatch) {
        self.avec(Place::Donnee, |s| s.visit_expr(&m.expr));
        let mut l = Vec::new();
        m.arms.iter().for_each(|a| issues(&a.body, &mut l));
        self.voisinage(&l, 2);
        // `match n { 1 => "Un été", _ => … }`
        let un = m.arms.iter().any(|a| {
            matches!(&a.pat, Pat::Lit(l) if matches!(&l.lit, syn::Lit::Int(n) if n.base10_digits() == "1"))
                && chaine_de(&a.body).is_some()
        });
        for a in &m.arms {
            if de_test(&a.attrs) {
                continue;
            }
            self.visit_pat(&a.pat);
            if let Some((_, g)) = &a.guard {
                self.avec(Place::Donnee, |s| s.visit_expr(g));
            }
            self.a_la_main(un.then_some(ACCORD), |s| s.visit_expr(&a.body));
        }
    }

    fn visit_expr_array(&mut self, a: &'a syn::ExprArray) {
        self.voisinage(&a.elems.iter().collect::<Vec<_>>(), 3);
        visit::visit_expr_array(self, a);
    }

    fn visit_expr_reference(&mut self, r: &'a syn::ExprReference) {
        let promu = self.promu;
        self.promu |= self.place == Place::Rendue
            && matches!(&*r.expr, Expr::Array(_) | Expr::Tuple(_) | Expr::Struct(_));
        visit::visit_expr_reference(self, r);
        self.promu = promu;
    }

    fn visit_expr_binary(&mut self, b: &'a syn::ExprBinary) {
        use syn::BinOp::*;
        let place = match b.op {
            Eq(_) | Ne(_) | Lt(_) | Gt(_) | Le(_) | Ge(_) => Place::Comparee,
            Add(_) | AddAssign(_) => Place::Collee,
            _ => Place::Donnee,
        };
        self.avec(place, |s| visit::visit_expr_binary(s, b));
    }

    fn visit_expr_index(&mut self, i: &'a syn::ExprIndex) {
        self.visit_expr(&i.expr);
        self.avec(Place::Jamais, |s| s.visit_expr(&i.index));
    }

    fn visit_expr_closure(&mut self, c: &'a syn::ExprClosure) {
        if self.constante {
            return self.a_part(Some(GELE), |s| s.visit_expr(&c.body));
        }
        // Dans une phrase, seul un bloc écrit ses propres phrases.
        let main = self
            .main
            .filter(|&m| m != PHRASE || !matches!(&*c.body, Expr::Block(_)));
        self.a_part(main, |s| s.visit_expr(&c.body));
    }

    fn visit_expr_async(&mut self, b: &'a syn::ExprAsync) {
        let main = self.main;
        self.a_part(main, |s| s.visit_block(&b.block));
    }

    fn visit_expr_return(&mut self, r: &'a syn::ExprReturn) {
        self.avec(Place::Rendue, |s| visit::visit_expr_return(s, r));
    }

    fn visit_expr_struct(&mut self, e: &'a syn::ExprStruct) {
        let place = if self.place == Place::Jamais {
            Place::Jamais
        } else {
            Place::Rendue
        };
        self.avec(place, |s| visit::visit_expr_struct(s, e));
    }

    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        let (court, long) = nom_appele(&c.func);
        if dans(ENVELOPPES, &court) || dans(ENVELOPPES, &long) {
            return c.args.iter().for_each(|e| self.visit_expr(e));
        }
        if dans(SANS_TEXTE, &court) || dans(SANS_TEXTE, &long) {
            return self.avec(Place::Jamais, |s| s.donnes(c.args.iter()));
        }
        self.visit_expr(&c.func);
        self.avec(Place::Donnee, |s| s.donnes(c.args.iter()));
    }

    fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
        let nom = m.method.to_string();
        if dans(TRANSPARENTES, &nom) {
            return self.visit_expr(&m.receiver);
        }
        let compare = dans(COMPARENT, &nom);
        let recu = if compare {
            Place::Comparee
        } else {
            Place::Donnee
        };
        let direct = litteral(&m.receiver).is_some()
            || matches!(
                &*m.receiver,
                Expr::Array(_) | Expr::Paren(_) | Expr::Reference(_)
            )
            || matches!(&*m.receiver, Expr::MethodCall(m) if dans(TRANSPARENTES, &m.method.to_string()));
        self.avec(if direct { recu } else { Place::Donnee }, |s| {
            s.visit_expr(&m.receiver)
        });
        if dans(SANS_TEXTE, &nom) {
            return self.avec(Place::Jamais, |s| s.donnes(m.args.iter()));
        }
        let gele = matches!(nom.as_str(), "get_or_init" | "get_or_try_init").then_some(GELE);
        let colle = matches!(
            nom.as_str(),
            "push_str" | "insert_str" | "join" | "write_str"
        );
        for (i, a) in m.args.iter().enumerate() {
            let place = match i {
                0 if compare => Place::Comparee,
                _ if colle => Place::Collee,
                _ => Place::Donnee,
            };
            let promu = std::mem::replace(&mut self.promu, false);
            self.a_la_main(gele, |s| s.avec(place, |s| s.visit_expr(a)));
            self.promu = promu;
        }
    }

    fn visit_macro(&mut self, m: &'a Macro) {
        let nom = nom_macro(m);
        let nom = nom.as_str();
        if dans(JOURNAL, nom) || dans(MUETTES, nom) || nom == "texte" {
            return;
        }
        match nom {
            "format" => self.format(m, false),
            _ if dans(ECRIVENT, nom) => self.format(m, true),
            "tr" | "trn" => {
                let textes = if nom == "tr" { 0..1 } else { 1..3 };
                if let Ok(l) = arguments(m) {
                    let valeurs = l.iter().enumerate().filter(|(i, _)| !textes.contains(i));
                    self.donnes(valeurs.map(|(_, e)| e));
                }
            }
            "json" => {
                let lu = (|e: ParseStream| {
                    self.json(e)?;
                    e.parse::<TokenStream>().map(drop)
                })
                .parse2(m.tokens.clone());
                debug_assert!(lu.is_ok(), "json! ligne {}", ligne(m.path.span()));
            }
            "matches" => {
                let lire = |e: ParseStream| {
                    let quoi: Expr = e.parse()?;
                    e.parse::<Token![,]>()?;
                    let motif = Pat::parse_multi_with_leading_vert(e)?;
                    let garde = match e.parse::<Option<Token![if]>>()? {
                        Some(_) => Some(e.parse::<Expr>()?),
                        None => None,
                    };
                    e.parse::<Option<Token![,]>>()?;
                    Ok((quoi, motif, garde))
                };
                if let Ok((quoi, motif, garde)) = lire.parse2(m.tokens.clone()) {
                    self.donnes([&quoi].into_iter().chain(&garde));
                    self.visit_pat(&motif);
                }
            }
            "concat" => self.a_la_main(Some("dans concat!"), |s| s.jetons(m.tokens.clone())),
            _ => match arguments(m) {
                Ok(l) => {
                    if nom == "vec" {
                        self.voisinage(&l.iter().collect::<Vec<_>>(), 3);
                    }
                    self.donnes(l.iter());
                }
                Err(_) => self.jetons(m.tokens.clone()),
            },
        }
    }
}

const CONST_FN: &str = "dans une const fn : texte!, puis dire";
const GELE: &str = "calculé une fois pour toutes : la langue y resterait celle du premier appel";

/// Les textes en dur d'un fichier, dans l'ordre.
pub fn reperer(source: &str) -> Result<Vec<Repere>, String> {
    let fichier = lire(source)?;
    let mut v = Visiteur {
        source,
        trouves: Vec::new(),
        place: Place::Donnee,
        main: None,
        constante: false,
        promu: false,
        profondeur: 0,
        exclues: exclues(source),
        voisines: HashSet::new(),
        compares: HashSet::new(),
    };
    v.visit_file(&fichier);
    let mut l = v.trouves;
    for r in &mut l {
        if r.pourquoi.is_none() && v.compares.contains(&r.texte) {
            r.pourquoi = Some("comparé ailleurs dans le fichier");
            r.changement = None;
        }
    }
    l.sort_by_key(|r| r.ligne);
    Ok(l)
}

pub fn lire(source: &str) -> Result<syn::File, String> {
    syn::parse_file(source).map_err(|e| format!("ligne {} : {e}", ligne(e.span())))
}

/// Le fichier, ses cas sûrs mis dans `tr!` ou `texte!`.
pub fn remplacer(source: &str) -> Result<String, String> {
    let mut l: Vec<Changement> = reperer(source)?
        .into_iter()
        .filter_map(|r| r.changement)
        .collect();
    // Ce qu'un changement plus grand couvre déjà n'existe pas : un `format!`
    // sans valeur n'a pas d'argument.
    l.sort_by_key(|c| std::cmp::Reverse(c.ou.start));
    let mut neuf = source.to_string();
    let mut noms = BTreeSet::new();
    for c in l {
        neuf.replace_range(c.ou, &c.neuf);
        if !c.neuf.starts_with("binome_langue::") {
            noms.insert(c.macro_);
        }
    }
    if noms.is_empty() {
        Ok(neuf)
    } else {
        importer(&neuf, noms)
    }
}
