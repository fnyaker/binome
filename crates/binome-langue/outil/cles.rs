//! Les clés que le code demande aux catalogues.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use syn::LitStr;

use super::format::Texte;

#[derive(Default)]
pub struct Cles {
    pub simples: BTreeSet<String>,
    /// La clé (la forme pour un) et la forme pour plusieurs.
    pub accordes: BTreeMap<String, String>,
}

/// Les clés d'un fichier, ses tests mis à part.
pub fn cles(source: &str) -> Result<Cles, String> {
    let jetons: TokenStream = source.parse().map_err(|e| format!("{e}"))?;
    let mut c = Cles::default();
    parcourir(jetons, &mut c)?;
    Ok(c)
}

pub fn chaine(j: &TokenTree) -> Option<LitStr> {
    match j {
        TokenTree::Literal(l) => match syn::Lit::new(l.clone()) {
            syn::Lit::Str(s) => Some(s),
            _ => None,
        },
        TokenTree::Group(g) if g.delimiter() == Delimiter::None => {
            chaine(&g.stream().into_iter().next()?)
        }
        _ => None,
    }
}

/// `[cfg(test)]`, `[cfg(all(test, unix))]`, `[test]`, `[tokio::test]`.
pub fn attribut_de_test(attribut: &TokenStream) -> bool {
    let chemin = attribut.clone().into_iter().take_while(|j| {
        matches!(j, TokenTree::Ident(_)) || matches!(j, TokenTree::Punct(p) if p.as_char() == ':')
    });
    let nom = chemin.last().map(|j| j.to_string()).unwrap_or_default();
    let t = attribut.to_string();
    let mot = |mot: &str| {
        t.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|m| m == mot)
    };
    nom == "test" || (nom == "cfg" && mot("test") && !mot("not"))
}

fn parcourir(jetons: TokenStream, c: &mut Cles) -> Result<(), String> {
    let l: Vec<TokenTree> = jetons.into_iter().collect();
    let mut i = 0;
    while i < l.len() {
        let signe =
            |j: usize, s: char| matches!(l.get(j), Some(TokenTree::Punct(p)) if p.as_char() == s);
        if signe(i, '#')
            && let Some(TokenTree::Group(g)) = l.get(i + 1)
            && attribut_de_test(&g.stream())
        {
            // Ce qu'il annonce : jusqu'à sa fin.
            i += 2;
            while i < l.len() {
                let fin = matches!(&l[i], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
                i += 1;
                if fin || signe(i - 1, ';') || signe(i - 1, ',') {
                    break;
                }
            }
            continue;
        }
        if let TokenTree::Ident(nom) = &l[i]
            && signe(i + 1, '!')
            && let Some(TokenTree::Group(g)) = l.get(i + 2)
        {
            appel(&nom.to_string(), g, c)?;
        }
        if let TokenTree::Group(g) = &l[i] {
            parcourir(g.stream(), c)?;
        }
        i += 1;
    }
    Ok(())
}

fn appel(nom: &str, g: &Group, c: &mut Cles) -> Result<(), String> {
    let lire = |t: &LitStr| {
        Texte::lire(&t.value())
            .map(|t| t.cle)
            .map_err(|e| format!("ligne {} : {e}", t.span().start().line))
    };
    let dedans: Vec<TokenTree> = g.stream().into_iter().collect();
    match nom {
        "tr" => {
            if let Some(t) = dedans.first().and_then(chaine) {
                c.simples.insert(lire(&t)?);
            }
        }
        // Pour une constante, `dire` cherche le texte tel qu'il est écrit.
        "texte" => {
            if let Some(t) = dedans.first().and_then(chaine) {
                c.simples.insert(t.value());
            }
        }
        "trn" => {
            // Les deux premiers arguments qui ne sont qu'une chaîne, après le nombre.
            let formes: Vec<LitStr> = dedans
                .split(|j| matches!(j, TokenTree::Punct(p) if p.as_char() == ','))
                .skip(1)
                .filter(|a| a.len() == 1)
                .filter_map(|a| chaine(&a[0]))
                .take(2)
                .collect();
            if let [un, plusieurs] = &formes[..] {
                c.accordes.insert(lire(un)?, lire(plusieurs)?);
            }
        }
        _ => {}
    }
    Ok(())
}
