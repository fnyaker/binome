//! Les constantes faites avec `texte!`, à lire avec `dire`, et les modules de
//! test.

use std::ops::Range;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Expr, Item, LitStr, Macro};

use super::reperer::{attributs, de_test, ligne, lire, litteral, nom_macro};

/// D'où une constante se voit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Portee {
    Module,
    Crate,
    Partout,
}

/// Les constantes faites avec `texte!` : leur nom, d'où on les voit, et les
/// lignes du fichier qui les lisent sans `dire`.
pub fn usages(source: &str) -> Result<Vec<(String, Portee, Vec<usize>)>, String> {
    let l = constantes(source)?;
    l.into_iter()
        .map(|(nom, portee)| Ok((nom.clone(), portee, lectures(source, &nom)?)))
        .collect()
}

/// Les constantes d'un fichier dont la valeur contient `texte!`.
fn constantes(source: &str) -> Result<Vec<(String, Portee)>, String> {
    #[derive(Default)]
    struct Constantes(Vec<(String, Portee)>);
    impl Constantes {
        fn noter(&mut self, nom: &syn::Ident, vis: &syn::Visibility, e: &Expr) {
            struct Vu(bool);
            impl<'a> Visit<'a> for Vu {
                fn visit_macro(&mut self, m: &'a Macro) {
                    self.0 |= nom_macro(m) == "texte";
                }
            }
            let mut vu = Vu(false);
            vu.visit_expr(e);
            if vu.0 {
                let portee = match vis {
                    syn::Visibility::Public(_) => Portee::Partout,
                    syn::Visibility::Restricted(_) => Portee::Crate,
                    syn::Visibility::Inherited => Portee::Module,
                };
                self.0.push((nom.to_string(), portee));
            }
        }
    }
    impl<'a> Visit<'a> for Constantes {
        fn visit_item_const(&mut self, c: &'a syn::ItemConst) {
            self.noter(&c.ident, &c.vis, &c.expr);
        }
        fn visit_impl_item_const(&mut self, c: &'a syn::ImplItemConst) {
            self.noter(&c.ident, &c.vis, &c.expr);
        }
        fn visit_item_static(&mut self, c: &'a syn::ItemStatic) {
            self.noter(&c.ident, &c.vis, &c.expr);
        }
    }
    let mut c = Constantes::default();
    c.visit_file(&lire(source)?);
    Ok(c.0)
}

/// Les lignes qui lisent `nom` sans le donner à `dire`, tests mis à part ; une
/// chaîne de `format!` peut aussi le citer.
pub fn lectures(source: &str, nom: &str) -> Result<Vec<usize>, String> {
    if !source.contains(nom) {
        return Ok(Vec::new());
    }
    #[derive(Default)]
    struct Tests(Vec<Range<usize>>);
    impl<'a> Visit<'a> for Tests {
        fn visit_item(&mut self, i: &'a Item) {
            if de_test(attributs(i)) || matches!(i, Item::Use(_)) {
                self.0.push(ligne(i.span())..i.span().end().line + 1);
            } else {
                visit::visit_item(self, i);
            }
        }
    }
    let mut tests = Tests::default();
    tests.visit_file(&lire(source)?);
    let bord = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut r = Vec::new();
    for (i, l) in source.lines().enumerate() {
        if l.trim_start().starts_with("//") || tests.0.iter().any(|t| t.contains(&(i + 1))) {
            continue;
        }
        let lue = l.match_indices(nom).any(|(ou, _)| {
            let avant = &l[..ou];
            bord(avant.chars().next_back())
                && bord(l[ou + nom.len()..].chars().next())
                && !["const ", "static ", "dire("]
                    .iter()
                    .any(|m| avant.ends_with(m))
        });
        if lue {
            r.push(i + 1);
        }
    }
    Ok(r)
}

/// Les modules de test écrits dans leur propre fichier : leur nom, et leur
/// `#[path]` s'ils en ont un.
pub fn modules_de_test(source: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let modules = lire(source)?.items.into_iter().filter_map(|i| match i {
        Item::Mod(m) if m.content.is_none() && de_test(&m.attrs) => Some(m),
        _ => None,
    });
    Ok(modules
        .map(|m| {
            let chemin = m.attrs.iter().find_map(|a| match &a.meta {
                syn::Meta::NameValue(n) if n.path.is_ident("path") => {
                    litteral(&n.value).map(LitStr::value)
                }
                _ => None,
            });
            (m.ident.to_string(), chemin)
        })
        .collect())
}
