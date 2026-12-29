//! Les tunnels du manifeste (voir `docs/back-end.md` § 4) : leurs noms, leurs
//! modes, et qui ils relient.

use binome_langue::tr;
use serde_json::{Value, json};

use super::Carte;
use crate::bus;

/// La longueur d'un nom, au plus : l'adresse d'une socket Unix tient en 107
/// octets, dossier compris.
pub const MAX_NOM: usize = 60;
pub const MAX_TUNNELS: usize = 20;

/// Ce que devient un message que l'autre bout n'a pas le temps de lire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Rien ne se perd : l'émetteur attend.
    Complet,
    /// Seul le dernier message reste : l'émetteur n'attend jamais.
    Direct,
}

impl Mode {
    pub fn nom(self) -> &'static str {
        match self {
            Mode::Complet => "complet",
            Mode::Direct => "direct",
        }
    }

    /// Le mode entre deux bouts : il suffit qu'un des deux soit `direct`.
    pub fn avec(self, autre: Mode) -> Mode {
        if self == autre { self } else { Mode::Direct }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    pub nom: String,
    pub mode: Mode,
}

impl Tunnel {
    /// Le nom de sa socket, dans la prise du back-end.
    pub fn socket(&self) -> String {
        format!("tunnel-{}.sock", self.nom.replace('/', "-"))
    }

    /// Ce que relie ce tunnel d'une carte : deux cartes du même groupe se
    /// parlent.
    pub fn groupe(&self, carte: &Carte) -> Groupe {
        let ou = if self.nom.starts_with("projet/") {
            Ou::Projet
        } else if self.nom.starts_with("canevas/") {
            Ou::Canevas(carte.element.canvas.clone())
        } else {
            Ou::Carte(carte.element.id.clone())
        };
        Groupe {
            nom: self.nom.clone(),
            ou,
        }
    }
}

/// Un tunnel, là où il passe.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Groupe {
    nom: String,
    ou: Ou,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Ou {
    Carte(String),
    Canevas(String),
    Projet,
}

fn verifier_nom(brut: &str) -> Result<String, String> {
    let nom = bus::verifier_sujet(brut)?;
    let permis = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    if nom.len() > MAX_NOM || !nom.chars().all(permis) {
        return Err(tr!(
            "un tunnel se nomme avec des lettres sans accent, des chiffres et - _ . /, {MAX_NOM} au plus : « {nom} »."
        ));
    }
    Ok(nom)
}

/// Lit la clé `tunnels` : un objet nom → mode.
pub(super) fn lire(v: &Value) -> Result<Vec<Tunnel>, String> {
    let objet = v.as_object().ok_or(
        tr!("manifeste.tunnels doit être un objet nom → mode : {{ \"ecran\": \"complet\" }} (complet ou direct)."),
    )?;
    let mut out: Vec<Tunnel> = Vec::new();
    for (brut, mode) in objet {
        let nom = verifier_nom(brut).map_err(|e| tr!("manifeste.tunnels : {e}"))?;
        let mode = match mode.as_str() {
            Some("complet") => Mode::Complet,
            Some("direct") => Mode::Direct,
            _ => {
                return Err(tr!(
                    "manifeste.tunnels : le mode de « {nom} » vaut complet ou direct."
                ));
            }
        };
        let tunnel = Tunnel { nom, mode };
        if let Some(autre) = out.iter().find(|t| t.socket() == tunnel.socket()) {
            return Err(tr!(
                "manifeste.tunnels : « {} » et « {} » ont la même socket, change un des deux noms.",
                autre.nom,
                tunnel.nom
            ));
        }
        out.push(tunnel);
    }
    if out.len() > MAX_TUNNELS {
        return Err(tr!("manifeste.tunnels : {MAX_TUNNELS} tunnels au plus."));
    }
    Ok(out)
}

pub(super) fn json(liste: &[Tunnel]) -> Value {
    liste
        .iter()
        .map(|t| (t.nom.clone(), json!(t.mode.nom())))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartes::Manifest;

    fn tunnels(v: Value) -> Result<Vec<Tunnel>, String> {
        Manifest::lire(&json!({ "tunnels": v })).map(|m| m.tunnels)
    }

    #[test]
    fn tunnels_are_read_and_written_back() {
        let m =
            Manifest::lire(&json!({ "tunnels": { " ecran ": "complet", "projet/son": "direct" } }))
                .unwrap();
        assert_eq!(
            m.json(),
            json!({ "tunnels": { "ecran": "complet", "projet/son": "direct" } })
        );
        assert_eq!(m.tunnel("ecran").unwrap().mode, Mode::Complet);
        assert_eq!(m.tunnel("projet/son").unwrap().mode, Mode::Direct);
        assert_eq!(m.tunnel("son"), None);
        assert_eq!(Manifest::default().json(), json!({}));
        assert_eq!(tunnels(json!({})).unwrap(), []);
    }

    #[test]
    fn a_wrong_tunnel_says_why() {
        for (v, dit) in [
            (json!(["ecran"]), "un objet nom → mode"),
            (
                json!({ "ecran": "rapide" }),
                "« ecran » vaut complet ou direct",
            ),
            (json!({ "ecran": null }), "« ecran » vaut complet ou direct"),
            (
                json!({ "": "direct" }),
                "manifeste.tunnels : Un sujet ne peut pas être vide",
            ),
            (json!({ "un nom": "direct" }), "sans espace"),
            (json!({ "écran": "direct" }), "lettres sans accent"),
            (json!({ "a".repeat(61): "direct" }), "60 au plus"),
            (
                json!({ "a/b": "direct", "a-b": "complet" }),
                "la même socket",
            ),
        ] {
            let e = tunnels(v).unwrap_err();
            assert!(e.contains(dit), "{e}");
        }
        assert!(tunnels(json!({ "a".repeat(60): "direct", "A_z.9-/x": "direct" })).is_ok());
        let n = |n: usize| -> Value {
            (0..n)
                .map(|i| (format!("t{i}"), json!("direct")))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        assert_eq!(tunnels(n(20)).unwrap().len(), 20);
        assert!(tunnels(n(21)).unwrap_err().contains("20 tunnels au plus"));
    }

    #[test]
    fn a_socket_has_a_flat_name() {
        let t = |nom: &str| Tunnel {
            nom: nom.into(),
            mode: Mode::Direct,
        };
        assert_eq!(t("ecran").socket(), "tunnel-ecran.sock");
        assert_eq!(t("projet/a/son").socket(), "tunnel-projet-a-son.sock");
    }

    #[test]
    fn one_direct_end_is_enough() {
        use Mode::*;
        assert_eq!(Complet.avec(Complet), Complet);
        for (a, b) in [(Complet, Direct), (Direct, Complet), (Direct, Direct)] {
            assert_eq!(a.avec(b), Direct);
        }
    }

    #[test]
    fn a_prefix_says_who_is_linked() {
        use crate::cartes::{self, Code};
        let doc = loro::LoroDoc::new();
        crate::ops::init_project(&doc, "p").unwrap();
        let (sous, _) = crate::ops::create_subcanvas(&doc, "root", "Sous", 0.0, 0.0).unwrap();
        let carte = |canevas: &str| {
            let place = (0.0, 0.0, 100.0, 100.0);
            let m = Manifest::default();
            let id = cartes::creer(&doc, canevas, place, "C", &Code::default(), &m, None).unwrap();
            cartes::lire(&doc, &id).unwrap()
        };
        let (a, b, loin) = (carte("root"), carte("root"), carte(&sous));
        let g = |nom: &str, c: &Carte| {
            let mode = Mode::Direct;
            let nom = nom.into();
            Tunnel { nom, mode }.groupe(c)
        };
        assert_eq!(g("x", &a), g("x", &a));
        assert_ne!(g("x", &a), g("x", &b), "chaque carte a le sien");
        assert_ne!(g("projetx", &a), g("projetx", &b));
        assert_eq!(g("canevas/x", &a), g("canevas/x", &b));
        assert_ne!(g("canevas/x", &a), g("canevas/x", &loin));
        assert_eq!(g("projet/x", &a), g("projet/x", &loin));
        assert_ne!(g("projet/x", &a), g("projet/y", &a));
    }
}
