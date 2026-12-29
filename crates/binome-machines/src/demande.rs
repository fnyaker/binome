//! La demande de conteneur, la même pour tous.

use std::fmt;

use binome_langue::tr;
use serde::{Deserialize, Serialize};

/// Ce que lance la demande. Un genre ne donne aucun droit de plus : il sert à
/// compter et à régler ce qu'une machine accepte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Genre {
    /// Un fil d'agent.
    Fil,
    /// Le back-end d'une carte.
    Carte,
    Bureau,
    /// Un service du projet (base de données, serveur web).
    Service,
    Recette,
    Terminal,
    /// Un travail court du moteur : convertir un document, compiler un module.
    Outil,
}

impl Genre {
    /// Son nom au pluriel, pour dire pourquoi une demande attend.
    pub(crate) fn pluriel(self) -> &'static str {
        match self {
            Self::Fil => tr!("fils"),
            Self::Carte => tr!("cartes"),
            Self::Bureau => tr!("bureaux"),
            Self::Service => tr!("services"),
            Self::Recette => tr!("recettes"),
            Self::Terminal => tr!("terminaux"),
            Self::Outil => tr!("outils"),
        }
    }

    /// Ce qui est compté quand la demande ne le dit pas : un usage courant,
    /// pas un maximum. Un agent attend surtout son modèle.
    pub fn besoins(self) -> Besoins {
        let (milliemes, memoire_mo) = match self {
            Self::Fil => (500, 1024),
            Self::Carte => (250, 256),
            Self::Bureau => (1000, 1024),
            Self::Service => (250, 512),
            Self::Recette => (1000, 1024),
            Self::Terminal => (100, 256),
            Self::Outil => (250, 256),
        };
        Besoins {
            coeurs: Coeurs::milliemes(milliemes),
            memoire_mo,
            gpu: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reseau {
    #[default]
    Aucun,
    Filtre,
    Illimite,
}

/// Combien de temps le conteneur reste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Vie {
    /// Le temps d'un tour d'agent, ou d'une commande.
    Tour,
    /// Tant que quelqu'un regarde la carte.
    Vue,
    /// Tant que le projet est ouvert.
    Ouverte,
    Toujours,
}

/// Où lancer : `auto`, `prefere:<machine>` ou `seulement:<machine>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Choix {
    #[default]
    Auto,
    /// Cette machine si elle peut, sinon une autre.
    Prefere(String),
    /// Cette machine et aucune autre, quitte à l'attendre.
    Seulement(String),
}

impl TryFrom<String> for Choix {
    type Error = String;

    fn try_from(texte: String) -> Result<Self, String> {
        let (sorte, nom) = match texte.split_once(':') {
            None if texte == "auto" => return Ok(Self::Auto),
            None => return Err(tr!("choix de machine inconnu : « {texte} »")),
            Some(deux) => deux,
        };
        verifier_nom(nom)?;
        match sorte {
            "prefere" => Ok(Self::Prefere(nom.into())),
            "seulement" => Ok(Self::Seulement(nom.into())),
            _ => Err(tr!("choix de machine inconnu : « {texte} »")),
        }
    }
}

impl From<Choix> for String {
    fn from(choix: Choix) -> Self {
        match choix {
            Choix::Auto => "auto".into(),
            Choix::Prefere(nom) => format!("prefere:{nom}"),
            Choix::Seulement(nom) => format!("seulement:{nom}"),
        }
    }
}

/// Le nom d'une machine : minuscules sans accent, chiffres et tirets, 40
/// caractères au plus. Il finit dans des arguments et des noms de fichiers.
pub fn verifier_nom(nom: &str) -> Result<(), String> {
    let permis = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if nom.is_empty() || nom.len() > 40 || nom.starts_with('-') || !nom.chars().all(permis) {
        return Err(tr!(
            "nom de machine refusé : « {nom} » (minuscules, chiffres et tirets, 40 au plus)"
        ));
    }
    Ok(())
}

/// Un nombre de cœurs, au millième, pour compter sans arrondi flottant.
/// S'écrit `2` ou `0.5` en JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Coeurs(u32);

impl Coeurs {
    pub const fn milliemes(n: u32) -> Self {
        Self(n)
    }

    pub const fn en_milliemes(self) -> u32 {
        self.0
    }
}

impl TryFrom<f64> for Coeurs {
    type Error = String;

    fn try_from(n: f64) -> Result<Self, String> {
        if !(0.0..=1024.0).contains(&n) {
            return Err(tr!("nombre de cœurs refusé (de 0 à 1024)").into());
        }
        Ok(Self((n * 1000.0).round() as u32))
    }
}

impl From<Coeurs> for f64 {
    fn from(c: Coeurs) -> Self {
        f64::from(c.0) / 1000.0
    }
}

/// Avec une virgule, comme on l'écrit en français.
impl fmt::Display for Coeurs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", f64::from(*self).to_string().replace('.', ","))
    }
}

/// Ce que la demande réserve sur sa machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Besoins {
    pub coeurs: Coeurs,
    pub memoire_mo: u64,
    #[serde(default)]
    pub gpu: bool,
}

/// Ce que le conteneur ne dépasse jamais (`--cpus`, `--memory`) ; absent : pas
/// de limite. Rien n'en est réservé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Maximum {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coeurs: Option<Coeurs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memoire_mo: Option<u64>,
}

/// Une demande de conteneur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Demande {
    pub projet: String,
    /// L'agent qui y travaille, pour compter ses instances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub genre: Genre,
    pub image: String,
    /// Le programme et ses arguments ; vide, celui de l'image.
    #[serde(default)]
    pub commande: Vec<String>,
    #[serde(default)]
    pub machine: Choix,
    /// Absents : ceux du genre (voir [`Genre::besoins`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub besoins: Option<Besoins>,
    #[serde(default)]
    pub maximum: Maximum,
    #[serde(default)]
    pub reseau: Reseau,
    pub vie: Vie,
}

impl Demande {
    /// Ce qui est réservé, jamais plus que le maximum.
    pub fn besoins(&self) -> Besoins {
        let mut b = self.besoins.unwrap_or_else(|| self.genre.besoins());
        b.coeurs = self.maximum.coeurs.map_or(b.coeurs, |m| b.coeurs.min(m));
        let memoire = self.maximum.memoire_mo;
        b.memoire_mo = memoire.map_or(b.memoire_mo, |m| b.memoire_mo.min(m));
        b
    }

    /// Refuse ce qui n'a pas de sens, ou serait lu comme une option par le
    /// moteur de conteneurs.
    pub fn verifier(&self) -> Result<(), String> {
        if self.projet.is_empty() {
            return Err(tr!("demande sans projet").into());
        }
        if self.agent.as_deref() == Some("") {
            return Err(tr!("demande avec un agent sans nom").into());
        }
        let vide = |c: char| c.is_whitespace() || c.is_control();
        if self.image.is_empty() || self.image.starts_with('-') || self.image.contains(vide) {
            return Err(tr!("image refusée : « {} »", self.image));
        }
        if self.commande.first().is_some_and(String::is_empty) {
            return Err(tr!("commande sans programme").into());
        }
        if self.commande.iter().any(|a| a.contains('\0')) {
            return Err(tr!("commande refusée : elle contient un caractère nul").into());
        }
        let b = self.besoins();
        if b.coeurs == Coeurs::default() || b.memoire_mo == 0 {
            return Err(tr!("une demande a besoin d'un peu de cœur et de mémoire").into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demande() -> Demande {
        serde_json::from_str(
            r#"{"projet":"p","genre":"fil","image":"docker.io/library/debian:13",
                "vie":"tour"}"#,
        )
        .unwrap()
    }

    #[test]
    fn une_demande_courte_prend_les_choix_les_plus_surs() {
        let d = demande();
        assert_eq!(d.machine, Choix::Auto);
        assert_eq!(d.reseau, Reseau::Aucun);
        assert_eq!((d.agent.as_deref(), d.commande.len()), (None, 0));
        assert_eq!(d.maximum, Maximum::default());
        assert_eq!(d.besoins(), Genre::Fil.besoins());
        assert_eq!(d.verifier(), Ok(()));
    }

    #[test]
    fn une_demande_complete_se_relit_telle_quelle() {
        let texte = r#"{"projet":"p","agent":"a","genre":"bureau","image":"i","commande":["sh"],"machine":"seulement:portable","besoins":{"coeurs":2.0,"memoire_mo":2048,"gpu":true},"maximum":{"coeurs":4.0,"memoire_mo":4096},"reseau":"filtre","vie":"toujours"}"#;
        let d: Demande = serde_json::from_str(texte).unwrap();
        assert_eq!(serde_json::to_string(&d).unwrap(), texte);
        assert!(serde_json::from_str::<Demande>(&texte.replace("agent", "privileges")).is_err());
    }

    #[test]
    fn le_choix_de_machine_s_ecrit_en_un_mot() {
        let lu = |t: &str| Choix::try_from(t.to_string());
        for (texte, choix) in [
            ("auto", Choix::Auto),
            ("prefere:pc", Choix::Prefere("pc".into())),
            ("seulement:pc", Choix::Seulement("pc".into())),
        ] {
            assert_eq!(lu(texte), Ok(choix.clone()));
            assert_eq!(String::from(choix), texte);
        }
        for faux in [
            "",
            "pc",
            "auto:pc",
            "prefere:",
            "seulement:--rm",
            "ailleurs:pc",
        ] {
            assert!(lu(faux).is_err(), "{faux}");
        }
    }

    #[test]
    fn un_nom_de_machine_reste_simple() {
        for bon in ["pc", "portable-2", "9", &"a".repeat(40)] {
            assert_eq!(verifier_nom(bon), Ok(()), "{bon}");
        }
        for faux in ["", "-pc", "PC", "é", "a b", "a/b", "a:b", &"a".repeat(41)] {
            assert!(verifier_nom(faux).is_err(), "{faux}");
        }
    }

    #[test]
    fn les_coeurs_se_comptent_au_millieme() {
        assert_eq!(Coeurs::try_from(0.0004), Ok(Coeurs::default()));
        assert_eq!(Coeurs::try_from(1024.0).unwrap().en_milliemes(), 1_024_000);
        for faux in [-0.1, 1024.1, f64::NAN, f64::INFINITY] {
            assert!(Coeurs::try_from(faux).is_err(), "{faux}");
        }
        assert_eq!(Coeurs::milliemes(1500).to_string(), "1,5");
        assert_eq!(Coeurs::milliemes(2000).to_string(), "2");
    }

    #[test]
    fn ce_qui_n_a_pas_de_sens_est_refuse() {
        let refuse = |change: fn(&mut Demande), mot: &str| {
            let mut d = demande();
            change(&mut d);
            let e = d.verifier().unwrap_err();
            assert!(e.contains(mot), "{e}");
        };
        refuse(|d| d.projet.clear(), "sans projet");
        refuse(|d| d.agent = Some(String::new()), "agent sans nom");
        refuse(|d| d.image.clear(), "image refusée");
        refuse(|d| d.image = "--privileged".into(), "image refusée");
        refuse(|d| d.image = "a b".into(), "image refusée");
        refuse(|d| d.image = "a\0".into(), "image refusée");
        refuse(|d| d.commande = vec![String::new()], "sans programme");
        refuse(|d| d.commande = vec!["sh".into(), "a\0b".into()], "nul");
        refuse(|d| d.maximum.coeurs = Some(Coeurs::default()), "un peu");
        refuse(|d| d.maximum.memoire_mo = Some(0), "un peu");
        let mut d = demande();
        d.commande = vec!["sh".into(), String::new()];
        d.agent = Some("a".into());
        assert_eq!(d.verifier(), Ok(()));
    }

    #[test]
    fn on_reserve_ce_qui_est_dit_sinon_l_usage_du_genre_sans_depasser_le_maximum() {
        let mut d = demande();
        d.maximum.coeurs = Some(Coeurs::milliemes(4000));
        d.maximum.memoire_mo = Some(4096);
        assert_eq!(d.besoins(), Genre::Fil.besoins());
        d.maximum.coeurs = Some(Coeurs::milliemes(200));
        d.maximum.memoire_mo = Some(64);
        let b = d.besoins();
        assert_eq!((b.coeurs, b.memoire_mo), (Coeurs::milliemes(200), 64));
        let dits = Besoins {
            coeurs: Coeurs::milliemes(100),
            memoire_mo: 32,
            gpu: true,
        };
        d.besoins = Some(dits);
        assert_eq!(d.besoins(), dits);
    }

    #[test]
    fn chaque_genre_a_un_usage_courant() {
        use Genre::*;
        let compte = |g: Genre| {
            let b = g.besoins();
            assert!(!b.gpu);
            (b.coeurs.en_milliemes(), b.memoire_mo)
        };
        let tous = [Fil, Carte, Bureau, Service, Recette, Terminal, Outil].map(compte);
        let attendus = [
            (500, 1024),
            (250, 256),
            (1000, 1024),
            (250, 512),
            (1000, 1024),
            (100, 256),
            (250, 256),
        ];
        assert_eq!(tous, attendus);
    }

    #[test]
    fn chaque_genre_a_son_pluriel() {
        use Genre::*;
        let tous = [Fil, Carte, Bureau, Service, Recette, Terminal, Outil];
        let noms: Vec<_> = tous.iter().map(|g| g.pluriel()).collect();
        assert_eq!(
            noms.join(" "),
            "fils cartes bureaux services recettes terminaux outils"
        );
    }
}
