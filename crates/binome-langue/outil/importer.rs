//! L'import des macros, à la place que rustfmt lui donne.

use std::collections::BTreeSet;
use std::ops::Range;

use syn::Item;
use syn::spanned::Spanned;

use super::reperer::lire;

/// Le premier nom d'un `use`, et tout ce qu'il importe s'il est simple.
fn premier_nom(u: &syn::UseTree) -> String {
    match u {
        syn::UseTree::Path(p) => p.ident.to_string(),
        syn::UseTree::Name(n) => n.ident.to_string(),
        syn::UseTree::Rename(n) => n.ident.to_string(),
        _ => String::new(),
    }
}

/// Ajoute ces macros à l'import de `binome_langue`, ou l'écrit.
pub fn importer<'a>(source: &'a str, mut noms: BTreeSet<&'a str>) -> Result<String, String> {
    let fichier = lire(source)?;
    let uses: Vec<&syn::ItemUse> = fichier
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Use(u) if u.attrs.is_empty() => Some(u),
            _ => None,
        })
        .collect();
    let ecrire = |noms: &BTreeSet<&str>| {
        let l: Vec<&str> = noms.iter().copied().collect();
        match &l[..] {
            [un] => format!("use binome_langue::{un};"),
            _ => format!("use binome_langue::{{{}}};", l.join(", ")),
        }
    };
    let remplace = |ou: Range<usize>, neuf: &str| {
        format!("{}{neuf}{}", &source[..ou.start], &source[ou.end..])
    };

    if let Some(u) = uses.iter().find(|u| {
        premier_nom(&u.tree) == "binome_langue" && matches!(u.vis, syn::Visibility::Inherited)
    }) {
        let brut = &source[u.span().byte_range()];
        let deja = brut.trim_start_matches("use binome_langue::");
        noms.extend(
            deja.split(['{', '}', ',', ';'])
                .map(str::trim)
                .filter(|n| !n.is_empty()),
        );
        return Ok(remplace(u.span().byte_range(), &ecrire(&noms)));
    }
    let bord = |octet: usize| octet..octet;
    let ligne = ecrire(&noms);
    let de_la_maison =
        |u: &&&syn::ItemUse| matches!(premier_nom(&u.tree).as_str(), "crate" | "super" | "self");
    let standard =
        |u: &&&syn::ItemUse| matches!(premier_nom(&u.tree).as_str(), "std" | "core" | "alloc");
    let autres: Vec<&&syn::ItemUse> = uses
        .iter()
        .filter(|u| !de_la_maison(u) && !standard(u))
        .collect();
    if let Some(u) = autres
        .iter()
        .find(|u| premier_nom(&u.tree).as_str() > "binome_langue")
    {
        return Ok(remplace(
            bord(u.span().byte_range().start),
            &format!("{ligne}\n"),
        ));
    }
    if let Some(u) = autres.last() {
        return Ok(remplace(
            bord(u.span().byte_range().end),
            &format!("\n{ligne}"),
        ));
    }
    if let Some(u) = uses.iter().rfind(standard) {
        return Ok(remplace(
            bord(u.span().byte_range().end),
            &format!("\n\n{ligne}"),
        ));
    }
    // Sous la doc du fichier, au-dessus du reste.
    let tete = fichier
        .attrs
        .iter()
        .map(|a| a.span().byte_range().end)
        .max();
    Ok(match tete {
        Some(fin) => remplace(bord(fin), &format!("\n\n{ligne}")),
        None => format!(
            "{ligne}\n{}{source}",
            if source.starts_with("use ") { "" } else { "\n" }
        ),
    })
}
