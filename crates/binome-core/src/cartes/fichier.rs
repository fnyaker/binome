//! La carte liée à un fichier déposé (voir `docs/cartes.md`, § 14) : elle
//! l'affiche simplement (une image, un texte, ou son nom et sa taille) et se
//! recharge quand il change. Le vrai modèle « Fichier » viendra avec les
//! modèles de cartes (chantier 13).

use super::{Code, Manifest};
use crate::fichiers::{Chemin, Motif};

/// Comment la carte montre le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affichage {
    Image,
    Texte,
    /// Son nom et sa taille.
    Autre,
}

impl Affichage {
    pub fn nom(self) -> &'static str {
        match self {
            Affichage::Image => "image",
            Affichage::Texte => "texte",
            Affichage::Autre => "autre",
        }
    }
}

const HTML: &str = r#"<div id="vue" class="fichier-vue"></div>"#;

const CSS: &str = "html, body { height: 100%; margin: 0; }
.fichier-vue { height: 100%; overflow: auto; box-sizing: border-box; }
.fichier-vue img { display: block; max-width: 100%; max-height: 100%; margin: auto; object-fit: contain; }
.fichier-vue pre { margin: 0; padding: var(--space-8); font-family: var(--font-mono); white-space: pre-wrap; }
.fichier-vue p { margin: 0; padding: var(--space-8); color: var(--text-dim); }";

/// Le JavaScript : `CHEMIN` et `SORTE` sont remplacés.
const JS: &str = r#"const chemin = CHEMIN;
const sorte = SORTE;
const vue = document.getElementById("vue");
const ligne = (texte) => {
  const p = document.createElement("p");
  p.textContent = texte;
  vue.replaceChildren(p);
};
const taille = (n) => {
  const unites = [[2 ** 30, "Gio"], [2 ** 20, "Mio"], [2 ** 10, "Kio"]];
  const u = unites.find(([d]) => n >= d);
  return u ? `${(n / u[0]).toFixed(1).replace(".", ",")} ${u[1]}` : `${n} o`;
};
async function afficher() {
  try {
    if (sorte === "image") {
      const img = document.createElement("img");
      img.alt = chemin;
      img.src = `${await binome.fichiers.url(chemin)}?v=${Date.now()}`;
      vue.replaceChildren(img);
    } else if (sorte === "texte") {
      const pre = document.createElement("pre");
      pre.textContent = await binome.fichiers.lire(chemin);
      vue.replaceChildren(pre);
    } else {
      const [f] = await binome.fichiers.lister(chemin);
      ligne(f ? `${f.chemin} : ${taille(f.taille)}` : `${chemin} : introuvable`);
    }
  } catch (e) {
    ligne(String(e && e.message ? e.message : e));
  }
}
binome.fichiers.surChangement(chemin, afficher);
afficher();
"#;

/// Le code et le manifeste de la carte qui montre `chemin`.
pub fn carte_fichier(chemin: &Chemin, affichage: Affichage) -> (Code, Manifest) {
    let texte = chemin.texte();
    let js = JS
        .replace("CHEMIN", &serde_json::to_string(&texte).unwrap_or_default())
        .replace("SORTE", &format!("\"{}\"", affichage.nom()));
    let manifeste = Manifest {
        // Un nom déposé n'a pas de caractère des motifs : il se lit tel quel.
        fichiers: Motif::lire(&texte).into_iter().collect(),
        ..Default::default()
    };
    (
        Code {
            html: HTML.into(),
            css: CSS.into(),
            js,
        },
        manifeste,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartes::couleurs_en_dur;
    use serde_json::json;

    #[test]
    fn the_card_of_a_file_reads_only_that_file() {
        let c = Chemin::lire("deposes/photo.png").unwrap();
        let (code, manifeste) = carte_fichier(&c, Affichage::Image);
        assert_eq!(
            manifeste.json(),
            json!({ "fichiers": ["deposes/photo.png"] })
        );
        assert!(manifeste.peut_lire_fichier(&c));
        assert!(!manifeste.peut_lire_fichier(&Chemin::lire("deposes/autre.png").unwrap()));
        assert!(!manifeste.peut_ecrire_fichier(&c));
        assert!(
            code.js
                .starts_with("const chemin = \"deposes/photo.png\";\nconst sorte = \"image\";")
        );
        assert!(code.html.contains(r#"id="vue""#));
        assert!(
            couleurs_en_dur(&code.html, &code.css, &code.js).is_empty(),
            "les jetons du thème seulement"
        );
    }

    #[test]
    fn each_display_has_its_name_and_the_path_is_escaped() {
        assert_eq!(
            [Affichage::Image, Affichage::Texte, Affichage::Autre].map(Affichage::nom),
            ["image", "texte", "autre"]
        );
        let c = Chemin::lire("/dossiers/Docs/a \"b\".txt").unwrap();
        let (code, manifeste) = carte_fichier(&c, Affichage::Texte);
        assert!(
            code.js.starts_with(
                "const chemin = \"/dossiers/Docs/a \\\"b\\\".txt\";\nconst sorte = \"texte\";"
            ),
            "{}",
            code.js
        );
        assert_eq!(
            manifeste.json(),
            json!({ "fichiers": ["/dossiers/Docs/a \"b\".txt"] })
        );
        let (autre, _) = carte_fichier(&c, Affichage::Autre);
        assert!(autre.js.contains("const sorte = \"autre\";"));
    }
}
