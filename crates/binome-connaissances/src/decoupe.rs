//! Découper un texte en passages : par titre pour un Markdown, par bloc pour
//! le reste, par page pour un PDF.

/// Un passage vise cette taille, en caractères…
const VISE: usize = 1200;
/// … et ne dépasse jamais celle-ci.
pub const MAX: usize = 2000;
/// Un titre de passage, en caractères.
const MAX_TITRE: usize = 120;

/// Un morceau de texte qui se comprend seul.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    /// Les titres au-dessus, ou la signature du bloc ; vide : aucun.
    pub titre: String,
    pub texte: String,
    /// Première et dernière ligne, à partir de 1.
    pub lignes: Option<(u32, u32)>,
    pub page: Option<u32>,
}

/// Les passages d'un texte, d'après le nom de son fichier.
pub fn fichier(nom: &str, texte: &str) -> Vec<Passage> {
    let nom = nom.to_lowercase();
    if nom.ends_with(".md") || nom.ends_with(".markdown") {
        markdown(texte)
    } else {
        code(texte)
    }
}

/// Un texte sans lignes à citer (une note, un message).
pub fn simple(texte: &str) -> Vec<Passage> {
    let mut p = morceler(&lignes(texte), |_| true, |_| String::new());
    p.iter_mut().for_each(|p| p.lignes = None);
    p
}

/// Les pages d'un document ; une page sans texte ne donne rien.
pub fn pages<S: AsRef<str>>(pages: &[S]) -> Vec<Passage> {
    let mut out = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        for mut p in simple(page.as_ref()) {
            p.page = u32::try_from(i + 1).ok();
            out.push(p);
        }
    }
    out
}

fn markdown(texte: &str) -> Vec<Passage> {
    let toutes = lignes(texte);
    let mut out = Vec::new();
    // Les titres ouverts, du plus grand au plus petit.
    let mut titres: Vec<(usize, String)> = Vec::new();
    let mut debut = 0;
    let mut cloture: Option<&str> = None;
    let mut fermer = |titres: &[(usize, String)], section: &[(u32, &str)]| {
        let noms: Vec<&str> = titres.iter().map(|(_, t)| t.as_str()).collect();
        let titre = raccourcir(&noms.join(" > "));
        let vide = |i: usize| section[i].1.trim().is_empty();
        out.extend(morceler(section, vide, |_| titre.clone()));
    };
    for (i, (_, ligne)) in toutes.iter().enumerate() {
        let net = ligne.trim_start();
        match cloture {
            Some(c) if net.starts_with(c) => cloture = None,
            Some(_) => {}
            None => cloture = ["```", "~~~"].into_iter().find(|c| net.starts_with(c)),
        }
        let Some((niveau, titre)) = titre_de(ligne).filter(|_| cloture.is_none()) else {
            continue;
        };
        fermer(&titres, &toutes[debut..i]);
        debut = i;
        titres.retain(|(n, _)| *n < niveau);
        titres.push((niveau, titre.to_string()));
    }
    fermer(&titres, &toutes[debut..]);
    out
}

/// `## Titre` : son niveau et son texte.
fn titre_de(ligne: &str) -> Option<(usize, &str)> {
    let reste = ligne.trim_start_matches('#');
    let niveau = ligne.len() - reste.len();
    let titre = reste.strip_prefix(' ')?.trim().trim_end_matches('#').trim();
    ((1..=6).contains(&niveau) && !titre.is_empty()).then_some((niveau, titre))
}

fn code(texte: &str) -> Vec<Passage> {
    let toutes = lignes(texte);
    let racine = |l: &str| l.starts_with(|c: char| !c.is_whitespace() && !"})]".contains(c));
    // Un bloc commence à la marge, après une ligne vide.
    let coupe = |i: usize| toutes[i - 1].1.trim().is_empty() && racine(toutes[i].1);
    morceler(&toutes, coupe, |i| {
        // La ligne à la marge qui contient ce passage.
        let signature = toutes[..=i].iter().rev().find(|(_, l)| racine(l));
        raccourcir(signature.map_or("", |(_, l)| l.trim()))
    })
}

fn raccourcir(titre: &str) -> String {
    titre.chars().take(MAX_TITRE).collect()
}

/// Les lignes et leur numéro ; une ligne démesurée en donne plusieurs.
fn lignes(texte: &str) -> Vec<(u32, &str)> {
    let mut out = Vec::new();
    for (n, ligne) in (1..).zip(texte.lines()) {
        let mut reste = ligne;
        while let Some((coupe, _)) = reste.char_indices().nth(MAX - 1) {
            out.push((n, &reste[..coupe]));
            reste = &reste[coupe..];
        }
        out.push((n, reste));
    }
    out
}

/// Réunit des lignes en passages. `coupe(i)` : un passage peut commencer à la
/// ligne `i` (jamais 0) ; `titre(i)` : celui du passage qui y commence.
fn morceler(
    lignes: &[(u32, &str)],
    coupe: impl Fn(usize) -> bool,
    titre: impl Fn(usize) -> String,
) -> Vec<Passage> {
    let taille = |i: usize| lignes[i].1.chars().count() + 1;
    let mut out = Vec::new();
    let pleine = |i: &usize| !lignes[*i].1.trim().is_empty();
    let mut suite = 0;
    // Un passage prend au moins une ligne : jamais plus de passages que de lignes.
    for _ in lignes {
        let Some(debut) = (suite..lignes.len()).find(pleine) else {
            break;
        };
        let mut total = 0;
        // La dernière coupe propre vue.
        let mut propre = None;
        // Sans raison de couper, on prend tout ce qui reste.
        let mut fin = lignes.len();
        for i in debut..lignes.len() {
            if i > debut && coupe(i) {
                propre = Some(i);
                if total >= VISE {
                    fin = i;
                    break;
                }
            }
            if total + taille(i) > MAX {
                fin = propre.unwrap_or(i);
                break;
            }
            total += taille(i);
        }
        let derniere = (debut..fin).rev().find(pleine).unwrap_or(debut);
        let texte: Vec<&str> = lignes[debut..=derniere].iter().map(|(_, l)| *l).collect();
        out.push(Passage {
            titre: titre(debut),
            texte: texte.join("\n"),
            lignes: Some((lignes[debut].0, lignes[derniere].0)),
            page: None,
        });
        suite = fin;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vus(p: &[Passage]) -> Vec<(&str, &str, (u32, u32))> {
        p.iter()
            .map(|p| (&p.titre[..], &p.texte[..], p.lignes.unwrap()))
            .collect()
    }

    #[test]
    fn a_markdown_follows_its_headings() {
        let t =
            "avant\n\n# Un\ntexte\n## Deux\n\nb\n```\n# pas un titre\n```\n# Trois\n#sans espace\n";
        assert_eq!(
            vus(&fichier("LISEZ.MD", t)),
            [
                ("", "avant", (1, 1)),
                ("Un", "# Un\ntexte", (3, 4)),
                (
                    "Un > Deux",
                    "## Deux\n\nb\n```\n# pas un titre\n```",
                    (5, 10)
                ),
                ("Trois", "# Trois\n#sans espace", (11, 12)),
            ]
        );
        assert_eq!(titre_de("####### sept"), None);
        assert_eq!(titre_de("###### six ##"), Some((6, "six")));
        assert_eq!(titre_de("#  "), None);
        assert_eq!(titre_de(" x"), None);
    }

    #[test]
    fn a_long_section_is_cut_between_paragraphs() {
        let paragraphe = format!("{}\n\n", "mot ".repeat(200).trim());
        let t = format!("# T\n{}", paragraphe.repeat(4));
        let p = fichier("a.markdown", &t);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p.iter().all(|p| p.titre == "T" && p.texte.ends_with("mot")));
        assert!(p.iter().all(|p| p.texte.chars().count() <= MAX));
        assert_eq!(p[0].lignes, Some((1, 4)));
        assert_eq!(p[1].lignes, Some((6, 8)));
    }

    #[test]
    fn code_is_cut_between_blocks_and_keeps_its_signature() {
        let corps = "    let x = 1;\n".repeat(60);
        let t = format!("fn un() {{\n{corps}}}\n\nfn deux() {{\n{corps}\n{corps}\n{corps}}}\n");
        let p = fichier("a.rs", &t);
        let titres: Vec<&str> = p.iter().map(|p| &p.titre[..]).collect();
        // « deux » est trop long : sa suite garde son nom.
        assert_eq!(titres, ["fn un() {", "fn deux() {", "fn deux() {"]);
        assert_eq!(p[0].lignes, Some((1, 62)));
        assert_eq!(p[1].lignes.unwrap().0, 64);
        assert!(p.iter().all(|p| p.texte.chars().count() <= MAX));
        // Rien ne se perd.
        let dites: usize = p.iter().map(|p| p.texte.matches("x = 1").count()).sum();
        assert_eq!(dites, 240);
    }

    #[test]
    fn small_blocks_are_kept_together() {
        let p = fichier("a.py", "a = 1\n\nb = 2\n\n\n");
        assert_eq!(vus(&p), [("a = 1", "a = 1\n\nb = 2", (1, 3))]);
        assert!(fichier("a.py", "\n \n").is_empty());
        assert!(fichier("a.py", "").is_empty());
    }

    #[test]
    fn a_huge_line_is_cut_without_breaking_a_character() {
        let t = "é".repeat(4500);
        let p = fichier("a.min.js", &t);
        assert_eq!(
            p.iter().map(|p| p.texte.chars().count()).sum::<usize>(),
            4500
        );
        assert!(p.iter().all(|p| p.texte.chars().count() < MAX));
        assert!(p.iter().all(|p| p.lignes == Some((1, 1))));
        assert!(p.iter().all(|p| p.titre.chars().count() == MAX_TITRE));
    }

    #[test]
    fn a_page_is_named_and_a_note_has_no_lines() {
        let p = pages(&["un", "  ", "trois"]);
        let vus: Vec<_> = p.iter().map(|p| (&p.texte[..], p.page, p.lignes)).collect();
        assert_eq!(vus, [("un", Some(1), None), ("trois", Some(3), None)]);
        assert_eq!(simple("a\nb")[0].texte, "a\nb");
        assert_eq!(simple("a")[0].page, None);
    }
}
