//! Les modèles d'images que l'humain règle (voir `docs/images.md` § 4) : ce
//! qu'il en dit, et où une image a le droit de partir. Leur clé est dans le
//! trousseau, jamais ici.

use std::net::IpAddr;

use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::serveurs_mcp::{Adresse, adresse};

/// Au plus autant de modèles.
pub const MAX_MODELES: usize = 20;
const MAX_ID: usize = 60;
const MAX_NOM: usize = 60;
const MAX_ADRESSE: usize = 500;
const MAX_MODELE: usize = 200;

/// Ce que le serveur parle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sorte {
    /// L'API d'images d'OpenAI, que parlent aussi des serveurs locaux.
    Openai,
    Gemini,
}

/// Un modèle d'images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeleImage {
    pub id: String,
    /// Celui que l'humain lui donne.
    pub nom: String,
    pub sorte: Sorte,
    /// La base de l'API : `https://api.openai.com/v1`.
    pub adresse: String,
    /// Le nom du modèle pour ce serveur ; vide seulement pour un essai.
    pub modele: String,
}

impl ModeleImage {
    /// Tourne-t-il sur ce PC ? Rien ne sort alors, et rien ne se paie.
    pub fn est_local(&self) -> bool {
        adresse(&self.adresse).is_some_and(|a| a.est_locale())
    }

    /// Le nom de sa clé dans le trousseau.
    pub fn cle(&self) -> String {
        cle(&self.id)
    }

    /// Le même, remis au propre, ou ce qui n'y va pas.
    pub fn valide(&self) -> Result<ModeleImage, String> {
        let nom = self.nom.trim();
        let ici = |texte: &str| tr!("Modèle d'images « {nom} » : {texte}");
        if nom.is_empty() || nom.chars().count() > MAX_NOM {
            return Err(tr!(
                "Un modèle d'images a un nom de 1 à {MAX_NOM} caractères."
            ));
        }
        let id_net = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if self.id.is_empty() || self.id.len() > MAX_ID || !self.id.chars().all(id_net) {
            return Err(ici(tr!(
                "son id n'a que des minuscules, des chiffres et des tirets."
            )));
        }
        let base = self.adresse.trim().trim_end_matches('/');
        let lue = (base.len() <= MAX_ADRESSE && !base.contains(['?', '#', ' ', '\\']))
            .then(|| adresse(base))
            .flatten();
        let Some(lue) = lue else {
            return Err(ici(tr!(
                "l'adresse commence par https:// (ou http:// sur ce PC et le réseau local), sans « ? » ni « # »."
            )));
        };
        if !base.to_ascii_lowercase().starts_with("https:") && !est_proche(&lue) {
            return Err(ici(tr!(
                "http:// n'est permis que vers ce PC ou le réseau local ; ailleurs, prends https://."
            )));
        }
        let modele = self.modele.trim();
        if modele.chars().count() > MAX_MODELE || modele.contains(char::is_control) {
            return Err(ici(tr!("ce nom de modèle est trop long, ou illisible.")));
        }
        Ok(ModeleImage {
            id: self.id.clone(),
            nom: nom.into(),
            sorte: self.sorte,
            adresse: base.into(),
            modele: modele.into(),
        })
    }
}

/// Le nom de la clé du modèle `id` dans le trousseau.
pub fn cle(id: &str) -> String {
    format!("images/{id}")
}

/// Ce PC, ou une machine du réseau de l'humain : sa clé n'y passe pas par
/// Internet.
fn est_proche(a: &Adresse) -> bool {
    if a.est_locale() {
        return true;
    }
    match a.hote.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            // 100.64.0.0/10 : les adresses d'un réseau privé (Tailscale…).
            let [x, y, ..] = ip.octets();
            ip.is_private() || (x == 100 && y & 0xc0 == 64)
        }
        Ok(IpAddr::V6(ip)) => ip.is_unique_local(),
        Err(_) => [".local", ".lan", ".home.arpa"]
            .iter()
            .any(|fin| a.hote.ends_with(fin)),
    }
}

/// La liste remise au propre, ou ce qui n'y va pas.
pub fn valider(modeles: &[ModeleImage]) -> Result<Vec<ModeleImage>, String> {
    if modeles.len() > MAX_MODELES {
        return Err(tr!("{MAX_MODELES} modèles d'images au plus."));
    }
    let mut out: Vec<ModeleImage> = Vec::with_capacity(modeles.len());
    for m in modeles {
        let m = m.valide()?;
        if m.modele.is_empty() {
            return Err(tr!(
                "Modèle d'images « {} » : dis quel modèle prendre.",
                m.nom
            ));
        }
        // Un agent le choisit par l'un ou l'autre.
        if out.iter().any(|x| x.id == m.id || x.nom == m.nom) {
            return Err(tr!(
                "Deux modèles d'images s'appellent « {} » : change un nom.",
                m.nom
            ));
        }
        out.push(m);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn modele(adresse: &str) -> ModeleImage {
        ModeleImage {
            id: "chez-moi".into(),
            nom: "Chez moi".into(),
            sorte: Sorte::Openai,
            adresse: adresse.into(),
            modele: "sd".into(),
        }
    }

    #[test]
    fn a_model_reads_as_the_interface_writes_it() {
        let v = json!({ "id": "g", "nom": "G", "sorte": "gemini", "adresse": "https://a.fr/v1", "modele": "m" });
        let m: ModeleImage = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(m.sorte, Sorte::Gemini);
        assert_eq!(serde_json::to_value(&m).unwrap(), v);
        assert_eq!(m.cle(), "images/g");
    }

    #[test]
    fn a_model_is_tidied() {
        let m = ModeleImage {
            nom: " Chez moi ".into(),
            modele: " sd ".into(),
            ..modele(" http://127.0.0.1:1234/v1// ")
        };
        let net = valider(&[m]).unwrap();
        assert_eq!(net, [modele("http://127.0.0.1:1234/v1")]);
    }

    #[test]
    fn plain_http_stays_at_home() {
        for proche in [
            "http://localhost:1/v1",
            "http://127.0.0.1:1234",
            "http://[::1]:1234/v1",
            "http://192.168.1.20:1234/v1",
            "http://10.0.0.2/v1",
            "http://100.64.0.1/v1",
            "http://100.127.9.9/v1",
            "http://[fd12::1]:80/v1",
            "http://tour.local:1234",
            "http://tour.lan",
            "http://tour.home.arpa",
            "https://api.openai.com/v1",
            "HTTPS://api.openai.com/v1",
        ] {
            assert!(modele(proche).valide().is_ok(), "{proche}");
        }
        for loin in [
            "http://api.openai.com/v1",
            "http://8.8.8.8/v1",
            "http://100.63.0.1/v1",
            "http://100.128.0.1/v1",
            "http://101.64.0.1/v1",
            "http://169.254.169.254/v1",
            "http://[2001:db8::1]/v1",
            "http://localhost.pirate.fr",
        ] {
            let e = modele(loin).valide().unwrap_err();
            assert!(e.contains("n'est permis que vers ce PC"), "{loin} : {e}");
        }
        for faux in [
            "",
            "api.openai.com",
            "ftp://a.fr",
            "https://a.fr/v1?cle=x",
            "https://a.fr/v1#x",
            "https://moi@a.fr/v1",
            "https://a.fr/a b",
            "https://a.fr\\b",
            &format!("https://a.fr/{}", "a".repeat(500)),
        ] {
            let e = modele(faux).valide().unwrap_err();
            assert!(e.contains("commence par https://"), "{faux} : {e}");
        }
        assert!(
            modele(&format!("https://a.fr/{}", "a".repeat(487)))
                .valide()
                .is_ok()
        );
    }

    #[test]
    fn only_this_pc_is_local() {
        assert!(modele("http://127.0.0.1:1/v1").est_local());
        assert!(modele("http://localhost/v1").est_local());
        assert!(!modele("http://192.168.1.20/v1").est_local());
        assert!(!modele("https://api.openai.com/v1").est_local());
        assert!(!modele("n'importe quoi").est_local());
    }

    #[test]
    fn names_and_ids_are_bounded_and_unique() {
        let ok = modele("https://a.fr");
        let avec = |f: &dyn Fn(&mut ModeleImage)| {
            let mut m = ok.clone();
            f(&mut m);
            valider(&[ok.clone(), m]).unwrap_err()
        };
        assert!(avec(&|m| m.nom = " ".into()).contains("de 1 à 60"));
        assert!(avec(&|m| m.nom = "é".repeat(61)).contains("de 1 à 60"));
        for id in ["", "A", "é", "a/b", "a_b", &"a".repeat(61)] {
            let e = avec(&|m| m.id = id.into());
            assert!(e.contains("minuscules"), "{id} : {e}");
        }
        assert!(avec(&|m| m.modele = "m".repeat(201)).contains("trop long"));
        assert!(avec(&|m| m.modele = "a\nb".into()).contains("illisible"));
        let e = avec(&|m| (m.id, m.nom, m.modele) = ("b".into(), "B".into(), " ".into()));
        assert_eq!(e, "Modèle d'images « B » : dis quel modèle prendre.");
        assert!(avec(&|m| m.id = "b".into()).contains("s'appellent « Chez moi »"));
        assert!(avec(&|m| m.nom = "B".into()).contains("s'appellent « B »"));
        let juste = ModeleImage {
            id: "a9-".repeat(20),
            nom: "é".repeat(60),
            modele: "m".repeat(200),
            ..ok
        };
        assert_eq!(valider(std::slice::from_ref(&juste)).unwrap(), [juste]);
    }

    #[test]
    fn twenty_models_at_most() {
        let n = |n: usize| -> Vec<ModeleImage> {
            (0..n)
                .map(|i| ModeleImage {
                    id: format!("m{i}"),
                    nom: format!("M{i}"),
                    ..modele("https://a.fr")
                })
                .collect()
        };
        assert_eq!(valider(&n(20)).unwrap().len(), 20);
        assert_eq!(valider(&n(21)).unwrap_err(), "20 modèles d'images au plus.");
    }
}
