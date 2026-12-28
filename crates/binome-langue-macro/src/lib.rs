//! Les macros de `binome-langue` (voir `docs/langues.md`). Le texte français est
//! écrit dans le code, avec la syntaxe de `format!` que le compilateur vérifie,
//! et sert de clé au catalogue des autres langues.

mod format;

use format::Texte;
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Jetons;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Expr, Ident, LitStr, Token, parse_macro_input};

/// Les valeurs données après le texte : nommées (`nom = x`) ou à la suite.
struct Valeurs(Vec<(Option<Ident>, Expr)>);

impl Parse for Valeurs {
    fn parse(entree: ParseStream) -> syn::Result<Self> {
        let mut valeurs = Vec::new();
        while entree.parse::<Option<Token![,]>>()?.is_some() && !entree.is_empty() {
            let nom = if entree.peek(Ident) && entree.peek2(Token![=]) && !entree.peek2(Token![==])
            {
                let nom = entree.parse()?;
                entree.parse::<Token![=]>()?;
                Some(nom)
            } else {
                None
            };
            valeurs.push((nom, entree.parse()?));
        }
        Ok(Self(valeurs))
    }
}

struct Simple {
    texte: LitStr,
    valeurs: Valeurs,
}

impl Parse for Simple {
    fn parse(entree: ParseStream) -> syn::Result<Self> {
        Ok(Self {
            texte: entree.parse()?,
            valeurs: entree.parse()?,
        })
    }
}

struct Accorde {
    nombre: Expr,
    un: LitStr,
    plusieurs: LitStr,
    valeurs: Valeurs,
}

impl Parse for Accorde {
    fn parse(entree: ParseStream) -> syn::Result<Self> {
        let nombre = entree.parse()?;
        entree.parse::<Token![,]>()?;
        let un = entree.parse()?;
        entree.parse::<Token![,]>()?;
        Ok(Self {
            nombre,
            un,
            plusieurs: entree.parse()?,
            valeurs: entree.parse()?,
        })
    }
}

fn lire(texte: &LitStr) -> syn::Result<Texte> {
    Texte::lire(&texte.value()).map_err(|e| syn::Error::new(texte.span(), e))
}

/// `format!` du texte français, avec les seules valeurs qu'il cite, et la même
/// chose pour la traduction, où chaque valeur est déjà écrite.
fn ecrire(texte: &LitStr, lu: &Texte, valeurs: &Valeurs) -> (Jetons, Jetons) {
    let source = LitStr::new(&lu.source, texte.span());
    let donnees = valeurs.0.iter().filter_map(|(nom, v)| match nom {
        Some(n) => lu.cite(&n.to_string()).then(|| quote!(#n = #v)),
        None => Some(quote!(#v)),
    });
    let suite: Vec<&Expr> = valeurs
        .0
        .iter()
        .filter(|v| v.0.is_none())
        .map(|v| &v.1)
        .collect();
    let posees = lu.valeurs.iter().map(|v| {
        let (nom, forme) = (&v.nom, format!("{{{}}}", v.forme));
        let valeur = match nom.parse::<usize>() {
            // Une valeur qui manque : `format!` le dit déjà mieux.
            Ok(i) => suite.get(i).map(|e| quote!(#e)),
            Err(_) => valeurs
                .0
                .iter()
                .find(|(n, _)| n.as_ref().is_some_and(|n| n == nom))
                .map(|(_, e)| quote!(#e))
                .or_else(|| {
                    let n = Ident::new(nom, texte.span());
                    Some(quote!(#n))
                }),
        };
        quote!((#nom, ::std::format!(#forme, #valeur)))
    });
    (
        quote!(::std::format!(#source #(, #donnees)*)),
        quote!(&[#(#posees),*]),
    )
}

/// Un texte dans la langue de Binome. Sans valeur, un `&'static str` ; avec des
/// valeurs, un `String`, écrit comme avec `format!` :
/// `tr!("Le fichier {nom} est introuvable.")`, `tr!("Au plus {} Mo.", max)`.
/// Dans le catalogue, les valeurs sans nom s'appellent `{0}`, `{1}`…
///
/// Une valeur que le texte ne montre pas se refuse, comme avec `format!` :
/// ```compile_fail
/// binome_langue::tr!("Rien à lire.", 1);
/// ```
#[proc_macro]
pub fn tr(entree: TokenStream) -> TokenStream {
    let Simple { texte, valeurs } = parse_macro_input!(entree);
    let lu = match lire(&texte) {
        Ok(lu) => lu,
        Err(e) => return e.to_compile_error().into(),
    };
    let cle = &lu.cle;
    if lu.valeurs.is_empty() && valeurs.0.is_empty() {
        return quote!(::binome_langue::dire(#cle)).into();
    }
    let (francais, posees) = ecrire(&texte, &lu, &valeurs);
    let t = Ident::new("t", proc_macro2::Span::mixed_site());
    quote!(match ::binome_langue::traduit(#cle) {
        ::std::option::Option::None => #francais,
        ::std::option::Option::Some(#t) => ::binome_langue::poser(#t, #posees),
    })
    .into()
}

/// Un texte accordé avec un nombre entier, que `{n}` écrit :
/// `trn!(liste.len(), "{n} fichier", "{n} fichiers")`. Rend un `String`.
#[proc_macro]
pub fn trn(entree: TokenStream) -> TokenStream {
    let Accorde {
        nombre,
        un,
        plusieurs,
        mut valeurs,
    } = parse_macro_input!(entree);
    let (lu_un, lu_plusieurs) = match (lire(&un), lire(&plusieurs)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return e.to_compile_error().into(),
    };
    if let Some((_, v)) = valeurs.0.iter().find(|(n, _)| n.is_none()) {
        return syn::Error::new_spanned(v, "nomme cette valeur : `nom = …`")
            .to_compile_error()
            .into();
    }
    let n = Ident::new("n", proc_macro2::Span::mixed_site());
    valeurs.0.push((Some(n.clone()), syn::parse_quote!(#n)));
    let t = Ident::new("t", proc_macro2::Span::mixed_site());
    let cle = &lu_un.cle;
    let (singulier, posees_un) = ecrire(&un, &lu_un, &valeurs);
    let (pluriel, posees_plusieurs) = ecrire(&plusieurs, &lu_plusieurs, &valeurs);
    quote!({
        let #n = #nombre;
        match ::binome_langue::accorde(#cle, #n as u64) {
            ::std::option::Option::Some(#t) => {
                // Une forme cite parfois une valeur que l'autre tait.
                let #t = ::binome_langue::poser(#t, #posees_un);
                ::binome_langue::poser(&#t, #posees_plusieurs)
            }
            ::std::option::Option::None if (#n as u64) < 2 => #singulier,
            ::std::option::Option::None => #pluriel,
        }
    })
    .into()
}

/// Marque un texte à traduire là où `tr!` ne peut pas aller (une constante),
/// et le rend tel quel : `const AIDE: &str = texte!("…");`, puis `dire(AIDE)`.
#[proc_macro]
pub fn texte(entree: TokenStream) -> TokenStream {
    let texte: LitStr = parse_macro_input!(entree);
    quote!(#texte).into()
}
