//! Un fichier entier pour la carte Fichier (docs/fichier.md) : ce qu'il est,
//! comment le montrer, ses octets sur le disque ou dans une version, et son
//! remplacement par l'humain.

use std::fs::File;
use std::os::unix::fs::FileExt;

use axum::http::StatusCode;
use binome_core::fichiers::{Chemin, DEBUT_TEXTE, est_image, est_texte};
use binome_langue::tr;
use binome_store::versions::{MAX_OBJET, empreinte};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::actions::Enregistre;
use super::arbre::{self, MAX_OUVERT};
use super::classeur::{self, BORNES, Classeur};
use super::disque::{self, Lu, Ouvert};
use super::lecture::{self, Lieu, situer, situer_dans, situer_pour_ecrire};
use super::{Code, Echec, interdit, introuvable, invalide};
use crate::cartes::fichiers::modele_de_vue;

/// Au plus autant de feuilles d'un classeur lues en texte.
const MAX_FEUILLES_LUES: usize = 20;
/// Au plus autant de fichiers récents.
const RECENTS: usize = 30;

/// Comment la carte montre un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Vue {
    Markdown,
    Pdf,
    Html,
    Image,
    Table,
    Classeur,
    Document,
    Audio,
    Video,
    Mermaid,
    Texte,
    /// Un autre modèle de carte le montre mieux.
    Modele,
    Autre,
}

/// Les extensions que la carte sait montrer, une image et un modèle à part.
const VUES: [(Vue, &[&str]); 9] = [
    (Vue::Markdown, &["md", "markdown"]),
    (Vue::Pdf, &["pdf"]),
    (Vue::Html, &["html", "htm"]),
    (Vue::Table, &["csv", "tsv"]),
    (Vue::Classeur, &["xlsx", "xlsm", "xls", "ods"]),
    (
        Vue::Document,
        &["docx", "pptx", "odt", "odp", "rtf", "doc", "ppt"],
    ),
    (
        Vue::Audio,
        &["mp3", "wav", "ogg", "oga", "opus", "flac", "m4a", "aac"],
    ),
    (Vue::Video, &["mp4", "m4v", "webm", "ogv", "mov", "mkv"]),
    (Vue::Mermaid, &["mmd", "mermaid"]),
];

impl Vue {
    /// D'après son nom, sa taille et son début.
    pub(crate) fn de(nom: &str, taille: u64, debut: &[u8]) -> Vue {
        let ext = nom.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        let connue = VUES
            .iter()
            .find(|(_, l)| ext.as_deref().is_some_and(|e| l.contains(&e)))
            .map(|(v, _)| *v);
        let vue = match connue {
            Some(v) => v,
            None if est_image(nom) => return Vue::Image,
            None if modele_de_vue(nom).is_some() => return Vue::Modele,
            None => Vue::Texte,
        };
        // Ce qui se lit comme du texte doit en être, et s'ouvrir.
        let texte = matches!(vue, Vue::Markdown | Vue::Mermaid | Vue::Texte);
        if texte && (taille > MAX_OUVERT || !est_texte(debut)) {
            return Vue::Autre;
        }
        vue
    }
}

/// Le type d'un fichier, pour le navigateur.
pub(crate) fn type_de(nom: &str, vue: Vue) -> String {
    let devine = mime_guess::from_path(nom).first_raw();
    match (vue, devine) {
        // « .ts » n'est pas une vidéo quand c'est du code.
        (Vue::Markdown | Vue::Mermaid | Vue::Texte, t) => t
            .filter(|t| t.starts_with("text/"))
            .unwrap_or("text/plain")
            .into(),
        (_, t) => t.unwrap_or("application/octet-stream").into(),
    }
}

/// Le côté d'une version.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Cote {
    Avant,
    #[default]
    Apres,
}

/// Un fichier demandé : celui du disque, ou d'une version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Voulu {
    pub(crate) chemin: String,
    #[serde(default)]
    pub(crate) version: Option<i64>,
    #[serde(default)]
    pub(crate) cote: Cote,
}

/// Les octets d'un fichier : en mémoire, ou à lire au fil de l'eau.
#[derive(Debug)]
pub(crate) enum Corps {
    Octets(Vec<u8>),
    Fichier(File),
}

/// Un fichier trouvé.
#[derive(Debug)]
pub(crate) struct Contenu {
    pub(crate) chemin: String,
    pub(crate) empreinte: String,
    pub(crate) taille: u64,
    /// RFC 3339.
    pub(crate) modifie: String,
    pub(crate) ecriture: bool,
    pub(crate) corps: Corps,
}

impl Contenu {
    pub(crate) fn nom(&self) -> &str {
        self.chemin.rsplit('/').next().unwrap_or_default()
    }

    /// De quoi savoir si c'est du texte.
    fn debut(&self) -> Vec<u8> {
        match &self.corps {
            Corps::Octets(o) => o.clone(),
            Corps::Fichier(f) => {
                let mut d = vec![0; DEBUT_TEXTE];
                let lus = f.read_at(&mut d, 0).unwrap_or(0);
                d.truncate(lus);
                d
            }
        }
    }

    pub(crate) fn vue(&self) -> Vue {
        Vue::de(self.nom(), self.taille, &self.debut())
    }
}

/// Ce que l'interface sait d'un fichier avant de le montrer.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Infos {
    pub(super) chemin: String,
    pub(super) existe: bool,
    pub(super) vue: Vue,
    /// Le modèle de carte qui le montre, si `vue` vaut `modele`.
    pub(super) modele: Option<&'static str>,
    pub(super) taille: u64,
    pub(super) empreinte: String,
    #[serde(rename = "type")]
    pub(super) sorte: String,
    pub(super) ecriture: bool,
    pub(super) modifie: String,
}

/// Un fichier changé récemment.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Recent {
    pub(super) chemin: String,
    pub(super) quand: String,
}

fn rfc3339(secondes: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secondes)
        .ok()
        .and_then(|d| d.format(&Rfc3339).ok())
        .unwrap_or_default()
}

fn absent(chemin: &str) -> Echec {
    introuvable(tr!("Fichier introuvable : « {chemin} »."))
}

/// Ouvre un fichier du disque ; `None` : il n'existe pas.
fn ouvrir(lieu: &Lieu, ecriture: bool) -> Result<Option<Contenu>, Echec> {
    let (f, s) = match disque::ouvrir(&lieu.racine, &lieu.relatif)? {
        Ouvert::Absent => return Ok(None),
        Ouvert::Autre => {
            return Err(invalide(tr!("« {} » n'est pas un fichier.", lieu.chemin())));
        }
        Ouvert::Fichier(f, s) => (f, s),
    };
    let fiche = disque::fiche(&s);
    let octets = disque::lire_ouvert(&f, &s, MAX_OBJET)?;
    let empreinte = lecture::empreinte_de(&fiche, octets.as_deref());
    let (taille, corps) = match octets {
        Some(o) => (o.len() as u64, Corps::Octets(o)),
        None => (fiche.taille, Corps::Fichier(f)),
    };
    Ok(Some(Contenu {
        chemin: lieu.chemin(),
        empreinte,
        taille,
        modifie: rfc3339(s.st_mtime),
        ecriture: lieu.ecriture && ecriture,
        corps,
    }))
}

impl Code {
    /// Le fichier demandé, son chemin remis au propre ; `None` : il n'existe
    /// pas (ou pas de ce côté de la version).
    fn trouver(&self, v: &Voulu) -> Result<(String, Option<Contenu>), Echec> {
        let Some(version) = v.version else {
            let r = self.reglages()?;
            let lieu = situer(&r.racines, &v.chemin)?;
            return Ok((lieu.chemin(), ouvrir(&lieu, r.refus.is_none())?));
        };
        // Un fichier disparu garde ses versions : le disque n'est pas lu.
        let chemin = Chemin::lire(&v.chemin).map_err(invalide)?.texte();
        self.avec(|h| {
            let quand = h.version(version)?.map(|v| v.quand);
            let quand = quand.ok_or_else(|| introuvable(tr!("Cette version n'est plus gardée.")))?;
            let traces = h.traces(version)?;
            let t = traces
                .into_iter()
                .find(|t| t.chemin == chemin)
                .ok_or_else(|| introuvable(tr!("Cette version n'a pas changé ce fichier.")))?;
            let e = match v.cote {
                Cote::Avant => t.avant,
                Cote::Apres => t.apres,
            };
            let Some(empreinte) = e else {
                return Ok((chemin, None));
            };
            let octets = h.contenu(&empreinte)?.ok_or_else(|| {
                Echec::Refus(
                    StatusCode::GONE,
                    tr!("Le contenu de cette version n'a pas été gardé : le fichier était trop gros, ou la place des versions manquait.").into(),
                )
            })?;
            let contenu = Contenu {
                chemin: chemin.clone(),
                empreinte,
                taille: octets.len() as u64,
                modifie: quand,
                ecriture: false,
                corps: Corps::Octets(octets),
            };
            Ok((chemin, Some(contenu)))
        })
    }

    /// Un fichier qui doit exister.
    pub(crate) fn contenu(&self, v: &Voulu) -> Result<Contenu, Echec> {
        let (chemin, contenu) = self.trouver(v)?;
        contenu.ok_or_else(|| absent(&chemin))
    }

    pub(crate) fn infos(&self, v: &Voulu) -> Result<Infos, Echec> {
        let (chemin, contenu) = self.trouver(v)?;
        let nom = chemin.rsplit('/').next().unwrap_or_default().to_string();
        let vue = match &contenu {
            Some(c) => c.vue(),
            // Pas encore là : son nom dit ce qu'il sera.
            None => Vue::de(&nom, 0, b""),
        };
        let sorte = type_de(&nom, vue);
        let modele = modele_de_vue(&nom).filter(|_| vue == Vue::Modele);
        Ok(match contenu {
            Some(c) => Infos {
                chemin,
                existe: true,
                vue,
                modele,
                taille: c.taille,
                empreinte: c.empreinte,
                sorte,
                ecriture: c.ecriture,
                modifie: c.modifie,
            },
            None => Infos {
                chemin,
                existe: false,
                vue,
                modele,
                taille: 0,
                empreinte: String::new(),
                sorte,
                ecriture: false,
                modifie: String::new(),
            },
        })
    }

    /// Un fichier que la page `page` demande : elle-même, ou un voisin de son
    /// dossier ou dessous, jamais plus haut, même par un lien.
    pub(crate) fn voisin(&self, page: &Voulu, demande: &str) -> Result<Contenu, Echec> {
        let chemin = Chemin::lire(&page.chemin).map_err(invalide)?;
        let (dossier, nom) = chemin
            .relatif
            .rsplit_once('/')
            .unwrap_or(("", &chemin.relatif));
        if demande == nom {
            return self.contenu(page);
        }
        if demande.starts_with('/') {
            return Err(interdit(tr!(
                "Une page ne lit que les fichiers de son dossier."
            )));
        }
        let demande = Chemin::lire(demande).map_err(invalide)?.relatif;
        let r = self.reglages()?;
        let base = situer_dans(&r.racines, &chemin.racine, dossier)?;
        let (voulu, prefixe) = if base.relatif.is_empty() {
            (demande, String::new())
        } else {
            let prefixe = format!("{}/", base.relatif);
            (format!("{prefixe}{demande}"), prefixe)
        };
        let lieu = situer_dans(&r.racines, &chemin.racine, &voulu)?;
        if !lieu.relatif.starts_with(&prefixe) {
            return Err(interdit(tr!(
                "Une page ne lit que les fichiers de son dossier."
            )));
        }
        ouvrir(&lieu, false)?.ok_or_else(|| absent(&voulu))
    }

    /// Une feuille d'un classeur (vide : la première).
    pub(crate) fn classeur(&self, v: &Voulu, feuille: &str) -> Result<Classeur, Echec> {
        let c = self.contenu(v)?;
        match c.corps {
            Corps::Octets(o) => classeur::lire(std::io::Cursor::new(o), c.taille, feuille, &BORNES),
            Corps::Fichier(f) => classeur::lire(f, c.taille, feuille, &BORNES),
        }
    }

    /// Les premières feuilles d'un classeur, en texte : `(nom, lignes)`.
    pub(crate) fn feuilles_en_texte(&self, v: &Voulu) -> Result<Vec<(String, String)>, Echec> {
        let premiere = self.classeur(v, "")?;
        let noms = premiere.autres();
        let mut out = vec![premiere.texte()];
        for nom in noms.iter().take(MAX_FEUILLES_LUES - 1) {
            out.push(self.classeur(v, nom)?.texte());
        }
        Ok(out)
    }

    /// L'humain peut-il écrire à ce chemin ? Le chemin remis au propre, et s'il
    /// y a déjà quelque chose.
    pub(crate) fn peut_ecrire(&self, chemin: &str) -> Result<(String, bool), Echec> {
        let r = self.reglages()?;
        if let Some(refus) = r.refus {
            return Err(interdit(refus));
        }
        let lieu = situer_pour_ecrire(&r.racines, chemin)?;
        let la = disque::ouvrir(&lieu.racine, &lieu.relatif)?;
        Ok((lieu.chemin(), !matches!(la, Ouvert::Absent)))
    }

    /// Remplace un fichier par `octets`, s'il est encore celui que l'humain a
    /// lu (`base` : son empreinte, vide s'il n'existait pas).
    pub(crate) fn remplacer(
        &self,
        chemin: &str,
        octets: &[u8],
        base: &str,
        nom: &str,
    ) -> Result<Enregistre, Echec> {
        self.agir(nom, |g| {
            let lieu = situer_pour_ecrire(&g.r.racines, chemin)?;
            let ici = match g.lire(&lieu)? {
                Lu::Absent => String::new(),
                Lu::Autre => {
                    return Err(invalide(tr!("« {} » n'est pas un fichier.", lieu.chemin())));
                }
                Lu::Fichier(f, o) => lecture::empreinte_de(&f, o.as_deref()),
            };
            if ici != base {
                return Err(Echec::Refus(
                    StatusCode::CONFLICT,
                    tr!(
                        "« {} » a changé entre-temps : recharge-le avant d'enregistrer.",
                        lieu.chemin()
                    ),
                ));
            }
            g.ecrire(&lieu, octets)?;
            let empreinte = if octets.len() as u64 <= MAX_OBJET {
                empreinte(octets)
            } else {
                ouvrir(&lieu, true)?
                    .map(|c| c.empreinte)
                    .unwrap_or_default()
            };
            let verbe = if base.is_empty() {
                tr!("Crée")
            } else {
                tr!("Modifie")
            };
            let fait = Enregistre {
                empreinte,
                texte: None,
            };
            Ok((fait, Some((format!("{verbe} {}", lieu.nom()), true))))
        })
    }

    /// Les fichiers changés en dernier, le plus récent d'abord.
    pub(crate) fn recents(&self) -> Result<Vec<Recent>, Echec> {
        let r = self.reglages()?;
        let mut tous: Vec<(i64, String)> = Vec::new();
        for (racine, dossier, _) in r.racines.toutes() {
            // Un dossier illisible n'empêche pas de voir les autres.
            let Ok(arbre) = arbre::parcourir(dossier, "") else {
                continue;
            };
            let prefixe = racine.prefixe();
            let fichiers = arbre.fichiers.into_iter();
            tous.extend(fichiers.map(|(relatif, f)| (f.date, format!("{prefixe}{relatif}"))));
        }
        tous.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        Ok(tous
            .into_iter()
            .take(RECENTS)
            .map(|(date, chemin)| Recent {
                chemin,
                quand: rfc3339(date.div_euclid(1_000_000_000)),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests;
