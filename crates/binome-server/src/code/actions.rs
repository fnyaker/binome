//! Ce que l'humain fait aux fichiers : enregistrer, renommer, supprimer,
//! revenir à l'avant d'une version. Chaque geste est une version à lui, et
//! ce qu'un agent venait d'écrire dans le même fichier est d'abord rangé
//! comme sien.

use binome_core::fichiers::est_texte;
use binome_langue::tr;
use binome_store::versions::{
    Auteur, Connu, Genre, Historique, MAX_OBJET, Note, Nouvelle, Sorte, Trace, empreinte,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::arbre::{self, MAX_OUVERT};
use super::disque::{self, Lu};
use super::lecture::{self, Fichier, Lieu, en_ecriture, situer_pour_ecrire};
use super::tours::maintenant;
use super::{Code, Conflit, Echec, Reglages, fusion, introuvable, invalide, mesure};

/// Deux enregistrements du même fichier à moins de deux minutes n'en font
/// qu'un.
const ENSEMBLE: time::Duration = time::Duration::minutes(2);

/// Le texte d'où l'humain est parti.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Base {
    pub(crate) texte: String,
    pub(crate) empreinte: String,
}

/// Un enregistrement réussi.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Enregistre {
    pub(crate) empreinte: String,
    /// Le texte écrit, s'il a fallu fusionner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) texte: Option<String>,
}

/// Un fichier qu'un retour a laissé tel quel.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Refuse {
    pub(crate) chemin: String,
    pub(crate) raison: String,
}

/// Ce qu'a donné un retour.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Annulation {
    pub(crate) faits: Vec<String>,
    pub(crate) refuses: Vec<Refuse>,
}

fn existe_deja(chemin: &str) -> Echec {
    Echec::Refus(
        axum::http::StatusCode::CONFLICT,
        tr!("« {chemin} » existe déjà."),
    )
}

/// `quand` (RFC 3339) date-t-il de moins de deux minutes avant `ici` ?
fn recent(quand: &str, ici: OffsetDateTime) -> bool {
    OffsetDateTime::parse(quand, &Rfc3339).is_ok_and(|q| ici - q < ENSEMBLE)
}

/// Un geste de l'humain, ou la reprise du travail d'un agent, pendant qu'il a
/// lieu.
pub(super) struct Geste<'a> {
    code: &'a Code,
    h: &'a Historique,
    pub(super) r: &'a Reglages,
    auteur: Auteur,
    /// Le message d'où il vient.
    message: Option<String>,
    traces: Vec<Trace>,
    /// Tous les fichiers touchés, écartés compris.
    chemins: Vec<String>,
}

impl Geste<'_> {
    /// Garde-t-on des versions de ce fichier ?
    fn suivi(&self, lieu: &Lieu) -> bool {
        self.r.limite > 0 && !lieu.ecarte(false)
    }

    /// Range ce que le fichier a de changé avant que l'humain y touche.
    pub(super) fn relever(&self, lieu: &Lieu) -> Result<(), Echec> {
        if !self.suivi(lieu) {
            return Ok(());
        }
        let chemin = lieu.chemin();
        let connu = self.h.connu(&chemin)?;
        let mut place = self.r.limite;
        let neuf = mesure::etat(self.h, &lieu.racine, &lieu.relatif, &mut place)?;
        let trace = mesure::retenir(self.h, &chemin, connu.as_ref(), neuf.as_ref())?;
        self.code.relever(self.h, self.r, trace)
    }

    /// Retient ce que l'humain vient d'écrire (`None` : de supprimer).
    pub(super) fn suivre(&mut self, lieu: &Lieu, octets: Option<&[u8]>) -> Result<(), Echec> {
        let chemin = lieu.chemin();
        let genre = match octets {
            None => Genre::Supprime,
            Some(_) => Genre::Modifie,
        };
        self.suivre_genre(lieu, octets, genre)?;
        self.chemins.push(chemin);
        Ok(())
    }

    fn suivre_genre(
        &mut self,
        lieu: &Lieu,
        octets: Option<&[u8]>,
        genre: Genre,
    ) -> Result<(), Echec> {
        let chemin = lieu.chemin();
        let mut note = Note {
            chemin: chemin.clone(),
            genre,
            dehors: false,
        };
        if self.suivi(lieu) {
            let connu = self.h.connu(&chemin)?;
            let neuf = match octets {
                None => None,
                Some(octets) => {
                    let e = empreinte(octets);
                    if mesure::se_garde(octets) {
                        self.h.garder(&e, octets)?;
                    }
                    // À relire à la prochaine mesure : un agent a pu écrire
                    // par-dessus aussitôt.
                    Some(Connu {
                        taille: octets.len() as u64,
                        date: 0,
                        empreinte: e,
                    })
                }
            };
            let trace = mesure::retenir(self.h, &chemin, connu.as_ref(), neuf.as_ref())?;
            let Some(trace) = trace else { return Ok(()) };
            note.genre = trace.genre();
            self.traces.push(trace);
        }
        // Les agents ne sont prévenus que de ce que fait l'humain.
        if self.auteur.sorte == Sorte::Humain {
            self.h.noter(&note)?;
        }
        Ok(())
    }

    /// Lit un fichier et le suit s'il a changé sans l'humain.
    pub(super) fn lire(&self, lieu: &Lieu) -> Result<Lu, Echec> {
        self.relever(lieu)?;
        Ok(disque::lire(&lieu.racine, &lieu.relatif, MAX_OBJET)?)
    }

    pub(super) fn ecrire(&mut self, lieu: &Lieu, octets: &[u8]) -> Result<(), Echec> {
        disque::ecrire(&lieu.racine, &lieu.relatif, octets)?;
        if octets.len() as u64 <= MAX_OBJET {
            return self.suivre(lieu, Some(octets));
        }
        // Trop gros : le changement se note, pas le contenu.
        self.suivre_gros(lieu)?;
        Ok(self.h.noter(&Note {
            chemin: lieu.chemin(),
            genre: self.traces.last().map_or(Genre::Modifie, Trace::genre),
            dehors: false,
        })?)
    }

    fn supprimer(&mut self, lieu: &Lieu) -> Result<(), Echec> {
        disque::supprimer(&lieu.racine, &lieu.relatif)?;
        self.suivre(lieu, None)
    }

    /// Range le geste. `simple` : un enregistrement, que le suivant rejoint.
    fn ranger(&self, titre: &str, simple: bool) -> Result<(), Echec> {
        let travail = self.r.racines.travail().to_string_lossy();
        if let ([trace], true) = (&self.traces[..], simple)
            && self.rejoindre(trace, &travail)?
        {
            return Ok(());
        }
        if !self.traces.is_empty() {
            self.h.ajouter(&Nouvelle {
                quand: &maintenant(),
                auteur: &self.auteur,
                message: self.message.as_deref(),
                titre,
                travail: &travail,
                simple,
                traces: &self.traces,
            })?;
        }
        Ok(())
    }

    /// Ajoute un enregistrement au précédent, s'ils vont ensemble.
    fn rejoindre(&self, trace: &Trace, travail: &str) -> Result<bool, Echec> {
        let Some(v) = self.h.versions(Some(&trace.chemin), None, 1)?.pop() else {
            return Ok(false);
        };
        let memes = v.auteur == self.auteur
            && recent(&v.quand, OffsetDateTime::now_utc())
            && self.h.origine(v.id)? == Some((travail.to_string(), true));
        let precedent = self.h.traces(v.id)?.pop();
        let Some(precedent) = precedent.filter(|_| memes) else {
            return Ok(false);
        };
        let (avant, apres) = (precedent.avant, trace.apres.clone());
        let (plus, moins) = mesure::lignes(self.h, avant.as_deref(), apres.as_deref())?;
        let reunis = (avant != apres).then(|| Trace {
            chemin: trace.chemin.clone(),
            avant,
            apres,
            plus,
            moins,
        });
        self.h.rejoindre(v.id, &maintenant(), reunis.as_ref())?;
        Ok(true)
    }
}

/// Un nom d'humain, pour signer une version.
fn signer(nom: &str) -> &str {
    match nom.trim() {
        "" => "Toi",
        n => n,
    }
}

impl Code {
    /// Fait un geste de l'humain, range sa version et l'annonce.
    pub(super) fn agir<T>(
        &self,
        nom: &str,
        f: impl FnOnce(&mut Geste) -> Result<(T, Option<(String, bool)>), Echec>,
    ) -> Result<T, Echec> {
        self.agir_comme(Auteur::humain(signer(nom)), None, f)
    }

    /// Fait un geste au nom de `auteur`, range sa version et l'annonce.
    pub(super) fn agir_comme<T>(
        &self,
        auteur: Auteur,
        message: Option<String>,
        f: impl FnOnce(&mut Geste) -> Result<(T, Option<(String, bool)>), Echec>,
    ) -> Result<T, Echec> {
        let r = self.reglages_pour_ecrire()?;
        self.en_lot(|h| {
            self.assurer(h, &r)?;
            let mut g = Geste {
                code: self,
                h,
                r: &r,
                auteur,
                message,
                traces: Vec::new(),
                chemins: Vec::new(),
            };
            let (rendu, titre) = f(&mut g)?;
            if let Some((titre, simple)) = titre {
                g.ranger(&titre, simple)?;
            }
            let chemins = g.chemins;
            h.purger(r.limite)?;
            if !chemins.is_empty() {
                self.annoncer(Some(chemins), true, false);
            }
            Ok(rendu)
        })
    }

    /// Oublie les versions gardées, à la demande de l'humain ; la dernière
    /// mesure des fichiers reste.
    pub(crate) fn oublier_versions(&self) -> Result<(), Echec> {
        self.en_lot(|h| Ok(h.oublier_versions()?))?;
        self.annoncer(Some(Vec::new()), true, false);
        Ok(())
    }

    /// Enregistre `texte`, parti de `base` (`None` : un fichier à créer).
    pub(crate) fn enregistrer(
        &self,
        chemin: &str,
        texte: &str,
        base: Option<&Base>,
        nom: &str,
    ) -> Result<Enregistre, Echec> {
        verifier_taille(texte)?;
        self.agir(nom, |g| {
            let lieu = situer_pour_ecrire(&g.r.racines, chemin)?;
            let fait = poser(g, &lieu, texte, base, "toi")?;
            let verbe = if base.is_none() {
                tr!("Crée")
            } else {
                tr!("Modifie")
            };
            Ok((fait, Some((format!("{verbe} {}", lieu.nom()), true))))
        })
    }

    /// Applique une proposition au nom de celui qui l'a faite.
    pub(super) fn appliquer(
        &self,
        chemin: &str,
        texte: &str,
        base: Option<&str>,
        nom: &str,
    ) -> Result<(), Echec> {
        self.agir(nom, |g| {
            let lieu = situer_pour_ecrire(&g.r.racines, chemin)?;
            let base = base.map(|b| Base {
                texte: b.to_string(),
                empreinte: empreinte(b.as_bytes()),
            });
            poser(g, &lieu, texte, base.as_ref(), tr!("la proposition"))?;
            let titre = tr!("Proposition appliquée : {}", lieu.nom());
            Ok(((), Some((titre, false))))
        })
    }

    /// Supprime un fichier, ou un dossier entier.
    pub(crate) fn supprimer(&self, chemin: &str, nom: &str) -> Result<(), Echec> {
        self.agir(nom, |g| {
            let lieu = sans_suivre(g.r, chemin)?;
            let titre = format!("Supprime {}", lieu.nom());
            if !est_dossier(&lieu)? {
                g.relever(&lieu)?;
                g.supprimer(&lieu)?;
                return Ok(((), Some((titre, true))));
            }
            let arbre = arbre::parcourir(&lieu.racine, &lieu.relatif)?;
            if arbre.dossiers.is_empty() || !arbre::tout_vu(&lieu.racine, &arbre)? {
                return Err(invalide(tr!(
                    "« {} » contient des fichiers que Binome ne montre pas (.gitignore, liens…) : supprime-le toi-même.",
                    lieu.chemin()
                )));
            }
            for relatif in arbre.fichiers.keys() {
                let f = lieu.ailleurs(relatif.clone());
                g.relever(&f)?;
                g.supprimer(&f)?;
            }
            // Les plus profonds d'abord.
            for relatif in arbre.dossiers.iter().rev() {
                disque::supprimer_dossier(&lieu.racine, relatif)?;
            }
            g.chemins.push(lieu.chemin());
            Ok(((), Some((titre, false))))
        })
    }

    /// Renomme un fichier ou un dossier, dans la même racine, sans jamais
    /// rien remplacer.
    pub(crate) fn renommer(&self, de: &str, vers: &str, nom: &str) -> Result<(), Echec> {
        self.agir(nom, |g| {
            let source = sans_suivre(g.r, de)?;
            let cible = sans_suivre(g.r, vers)?;
            if source.racine != cible.racine {
                return Err(invalide(tr!(
                    "Un fichier se renomme dans son dossier partagé, pas de l'un à l'autre."
                )));
            }
            let fichiers: Vec<String> = if est_dossier(&source)? {
                if format!("{}/", cible.relatif).starts_with(&format!("{}/", source.relatif)) {
                    return Err(invalide(tr!("Un dossier ne va pas dans lui-même.")));
                }
                let arbre = arbre::parcourir(&source.racine, &source.relatif)?;
                arbre.fichiers.into_keys().collect()
            } else {
                vec![source.relatif.clone()]
            };
            for f in &fichiers {
                g.relever(&source.ailleurs(f.clone()))?;
            }
            disque::renommer(&source.racine, &source.relatif, &cible.relatif).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    existe_deja(&cible.chemin())
                } else {
                    e.into()
                }
            })?;
            for f in &fichiers {
                let arrivee = format!("{}{}", cible.relatif, &f[source.relatif.len()..]);
                let arrivee = source.ailleurs(arrivee);
                g.suivre(&source.ailleurs(f.clone()), None)?;
                if let Lu::Fichier(_, octets) =
                    disque::lire(&arrivee.racine, &arrivee.relatif, MAX_OBJET)?
                {
                    match octets {
                        Some(o) => g.suivre(&arrivee, Some(&o))?,
                        None => g.suivre_gros(&arrivee)?,
                    }
                }
            }
            g.chemins.extend([source.chemin(), cible.chemin()]);
            let titre = tr!("Renomme {} en {}", source.nom(), cible.nom());
            Ok(((), Some((titre, false))))
        })
    }

    /// Remet l'avant d'une version : de tous ses fichiers, ou de `chemins`.
    pub(crate) fn annuler(
        &self,
        version: i64,
        chemins: Option<&[String]>,
        nom: &str,
    ) -> Result<Annulation, Echec> {
        self.agir(nom, |g| {
            let v = g.h.version(version)?;
            let v = v.ok_or_else(|| introuvable(tr!("Cette version n'est plus gardée.")))?;
            let traces = g.h.traces(version)?;
            let travail = g.r.racines.travail().to_string_lossy();
            let ici = g.h.origine(version)?.is_some_and(|(t, _)| t == travail);
            let mut out = Annulation::default();
            for t in &traces {
                if chemins.is_some_and(|c| !c.contains(&t.chemin)) {
                    continue;
                }
                let fait = if ici || t.chemin.starts_with('/') {
                    revenir(g, t)
                } else {
                    Err(invalide(tr!(
                        "cette version vient d'un autre dossier de travail"
                    )))
                };
                match fait {
                    Ok(()) => out.faits.push(t.chemin.clone()),
                    Err(e) => out.refuses.push(Refuse {
                        chemin: t.chemin.clone(),
                        raison: e.texte(),
                    }),
                }
            }
            for c in chemins.unwrap_or_default() {
                if !traces.iter().any(|t| t.chemin == *c) {
                    out.refuses.push(Refuse {
                        chemin: c.clone(),
                        raison: tr!("cette version ne l'a pas changé").into(),
                    });
                }
            }
            Ok((out, Some((tr!("Annule « {} »", v.titre), false))))
        })
    }

    /// Les versions du tour qui a donné ce message, la plus récente d'abord.
    pub(crate) fn versions_du_message(&self, message: &str) -> Result<Vec<i64>, Echec> {
        self.avec(|h| Ok(h.du_message(message)?))
    }
}

impl Geste<'_> {
    /// Suit un fichier écrit, renommé ou posé d'un coup, trop gros pour être lu.
    pub(super) fn suivre_gros(&mut self, lieu: &Lieu) -> Result<(), Echec> {
        let chemin = lieu.chemin();
        if self.suivi(lieu)
            && let Some(neuf) = mesure::etat(self.h, &lieu.racine, &lieu.relatif, &mut 0)?
        {
            let connu = self.h.connu(&chemin)?;
            let trace = mesure::retenir(self.h, &chemin, connu.as_ref(), Some(&neuf))?;
            self.traces.extend(trace);
        }
        self.chemins.push(chemin);
        Ok(())
    }
}

pub(super) fn verifier_taille(texte: &str) -> Result<(), Echec> {
    if texte.len() as u64 <= MAX_OUVERT {
        return Ok(());
    }
    Err(Echec::Refus(
        axum::http::StatusCode::PAYLOAD_TOO_LARGE,
        tr!("Ce texte dépasse 1 Mio : Binome ne l'ouvre pas.").into(),
    ))
}

/// Le lieu du chemin lui-même : un lien ne mène pas à ce qu'il vise.
fn sans_suivre(r: &Reglages, chemin: &str) -> Result<Lieu, Echec> {
    let voulu = binome_core::fichiers::Chemin::lire(chemin).map_err(invalide)?;
    let (parent, nom) = voulu
        .relatif
        .rsplit_once('/')
        .unwrap_or(("", &voulu.relatif));
    let parent = lecture::situer_dans(&r.racines, &voulu.racine, parent)?;
    let relatif = if parent.relatif.is_empty() {
        nom.to_string()
    } else {
        format!("{}/{nom}", parent.relatif)
    };
    lecture::refuser_git(&relatif)?;
    en_ecriture(parent.ailleurs(relatif))
}

fn est_dossier(lieu: &Lieu) -> Result<bool, Echec> {
    match lieu.racine.join(&lieu.relatif).symlink_metadata() {
        Ok(m) => Ok(m.is_dir()),
        Err(_) => Err(introuvable(tr!(
            "Fichier introuvable : « {} ».",
            lieu.chemin()
        ))),
    }
}

/// Écrit `texte` parti de `base` ; fusionne si le disque a changé depuis.
fn poser(
    g: &mut Geste,
    lieu: &Lieu,
    texte: &str,
    base: Option<&Base>,
    qui: &str,
) -> Result<Enregistre, Echec> {
    let conflit = |disque: Fichier, fusion: fusion::Fusion| {
        Echec::Conflit(Box::new(Conflit { disque, fusion }))
    };
    let entier = || fusion::Fusion {
        texte: texte.to_string(),
        conflits: 1,
    };
    let voulu = match (g.lire(lieu)?, base) {
        (Lu::Autre, _) => {
            return Err(invalide(tr!("« {} » n'est pas un fichier.", lieu.chemin())));
        }
        (Lu::Absent, None) => None,
        (Lu::Absent, Some(_)) => {
            let supprime = Fichier {
                chemin: lieu.chemin(),
                texte: None,
                empreinte: String::new(),
                ecriture: lieu.ecriture,
                sorte: None,
                dernier: None,
            };
            return Err(conflit(supprime, entier()));
        }
        (Lu::Fichier(fiche, octets), base) => {
            let disque = lecture::montrer(Some(g.h), lieu, &fiche, octets)?;
            match base {
                Some(b) if b.empreinte == disque.empreinte => None,
                _ => {
                    let Some(la) = &disque.texte else {
                        return Err(conflit(disque, entier()));
                    };
                    let depart = base.map_or("", |b| b.texte.as_str());
                    let fusion = fusion::fusionner(depart, la, texte, qui);
                    if base.is_none() || fusion.conflits > 0 {
                        return Err(conflit(disque, fusion));
                    }
                    verifier_taille(&fusion.texte)?;
                    Some(fusion.texte)
                }
            }
        }
    };
    let ecrit = voulu.as_deref().unwrap_or(texte);
    g.ecrire(lieu, ecrit.as_bytes())?;
    Ok(Enregistre {
        empreinte: empreinte(ecrit.as_bytes()),
        texte: voulu,
    })
}

/// Remet un fichier comme il était avant ce changement.
fn revenir(g: &mut Geste, t: &Trace) -> Result<(), Echec> {
    let lieu = situer_pour_ecrire(&g.r.racines, &t.chemin)?;
    let ici = match g.lire(&lieu)? {
        Lu::Absent => None,
        Lu::Autre => return Err(invalide(tr!("ce n'est plus un fichier"))),
        Lu::Fichier(fiche, octets) => Some((
            lecture::empreinte_de(&fiche, octets.as_deref()),
            octets.unwrap_or_default(),
        )),
    };
    let e = ici.as_ref().map(|(e, _)| e.clone());
    if e == t.avant {
        return Ok(());
    }
    let garde = |e: &str| {
        let octets = g.h.contenu(e)?;
        octets.ok_or_else(|| invalide(tr!("son contenu n'est pas gardé")))
    };
    match (&t.avant, &t.apres, ici) {
        // Créé, et pas touché depuis.
        (None, _, Some(_)) if e == t.apres => g.supprimer(&lieu),
        (None, ..) => Err(invalide(tr!("il a changé depuis sa création"))),
        (Some(avant), _, _) if e == t.apres => {
            let avant = garde(avant)?;
            g.ecrire(&lieu, &avant)
        }
        (Some(_), Some(_), None) => Err(invalide(tr!("il a été supprimé depuis"))),
        (Some(_), None, Some(_)) => Err(invalide(tr!("il a été recréé depuis"))),
        (Some(avant), Some(apres), Some((_, octets))) => {
            let textes = [garde(avant)?, garde(apres)?, octets]
                .map(|o| est_texte(&o).then(|| String::from_utf8(o).ok()).flatten());
            let [Some(avant), Some(apres), Some(ici)] = textes else {
                return Err(invalide(tr!(
                    "il a changé depuis, et ce n'est pas du texte"
                )));
            };
            let fusion = fusion::fusionner(&apres, &ici, &avant, "avant");
            if fusion.conflits > 0 {
                return Err(invalide(tr!("il a changé depuis, au même endroit")));
            }
            g.ecrire(&lieu, fusion.texte.as_bytes())
        }
        (Some(_), None, None) => unreachable!("absent comme après : déjà traité"),
    }
}

#[cfg(test)]
mod tests;
