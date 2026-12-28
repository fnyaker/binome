//! Internet manque-t-il à ce PC (voir `docs/entretien.md` § 4) ? Binome le
//! déduit sans rien envoyer : une route vers l'extérieur, et ce qu'a vu sa
//! dernière vérification des mises à jour.

use std::path::Path;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use binome_langue::tr;
use binome_voix::catalogue::Usage;
use binome_voix::{Action, Status};
use serde::Serialize;

use crate::{ApiError, AppState};

/// Un échec complet ne compte plus après : la connexion a pu revenir.
const ECHEC_VALABLE: Duration = Duration::from_secs(65 * 60);

/// Les drapeaux d'une route : en service, et non refusée (`RTF_REJECT`).
const EN_SERVICE: u32 = 0x1;
const REFUSEE: u32 = 0x200;

/// Une route vers tout le reste du monde ? `None` : le système ne le dit pas
/// (macOS), on ne peut rien en conclure.
fn a_une_route(reseau: &Path) -> Option<bool> {
    let quatre = std::fs::read_to_string(reseau.join("route")).ok();
    let six = std::fs::read_to_string(reseau.join("ipv6_route")).ok();
    if quatre.is_none() && six.is_none() {
        return None;
    }
    let ouverte = |carte: &str, drapeaux: &str| {
        let d = u32::from_str_radix(drapeaux, 16).unwrap_or(0);
        carte != "lo" && d & EN_SERVICE != 0 && d & REFUSEE == 0
    };
    // « Iface Destination Gateway Flags RefCnt Use Metric Mask … »
    let par_quatre = quatre.unwrap_or_default().lines().any(|l| {
        let c: Vec<&str> = l.split_whitespace().collect();
        c.len() > 7 && c[1] == "00000000" && c[7] == "00000000" && ouverte(c[0], c[3])
    });
    // « destination préfixe source préfixe suivant métrique réf. usage drapeaux carte »
    let par_six = six.unwrap_or_default().lines().any(|l| {
        let c: Vec<&str> = l.split_whitespace().collect();
        let partout = c.first().is_some_and(|d| d.chars().all(|x| x == '0'));
        c.len() > 9 && partout && c[1] == "00" && ouverte(c[9], c[8])
    });
    Some(par_quatre || par_six)
}

/// Dans le doute, oui : mieux vaut se taire que d'alarmer pour rien.
fn juger(route: Option<bool>, echec: Option<Duration>) -> bool {
    route != Some(false) && echec.is_none_or(|e| e > ECHEC_VALABLE)
}

#[derive(Debug, Serialize)]
pub(crate) struct Connexion {
    internet: bool,
    /// Ce qui marche sans Internet, sur ce PC en ce moment.
    marche: Vec<String>,
    /// Ce qui attend qu'il revienne.
    attend: Vec<String>,
}

/// Une liste : « a, b et c ».
fn enumerer(noms: &[&str]) -> String {
    match noms {
        [] => String::new(),
        [seul] => seul.to_string(),
        [debut @ .., dernier] => tr!("{} et {dernier}", debut.join(", ")),
    }
}

/// Ce que la voix et la recherche savent faire seules, sur ce PC.
fn sur_ce_pc(v: &Status) -> Vec<String> {
    let mut marche = Vec::new();
    if matches!(v.action, Action::Record { .. } | Action::Tool { .. }) {
        marche.push(tr!("Dictée au micro").into());
    }
    if !v.voices.is_empty() {
        marche.push(tr!("Lecture à voix haute").into());
    }
    if v.models.iter().any(|m| m.usage == Usage::Sens && m.ready()) {
        marche.push(tr!("Recherche par le sens").into());
    }
    marche
}

impl AppState {
    async fn sans_internet(&self) -> (Vec<String>, Vec<String>) {
        let mut marche = vec![
            tr!("Canevas, cartes, documents et code").to_string(),
            tr!("Sauvegardes, historique et recherche par mots").into(),
        ];
        let mut attend = Vec::new();
        let vu = self.agents().snapshot().await;
        let serveurs: Vec<_> = vu.local_servers.iter().map(|s| s.name).collect();
        let harness: Vec<_> = vu
            .agents
            .iter()
            .filter(|a| a.enabled)
            .map(|a| a.name)
            .collect();
        if !serveurs.is_empty() {
            marche.push(tr!("Modèles locaux : {}", enumerer(&serveurs)));
        }
        if !harness.is_empty() {
            let harness = enumerer(&harness);
            attend.push(match serveurs.is_empty() {
                true => tr!("Réponses de {harness}"),
                false => tr!("Réponses de {harness}, sauf réglés sur un modèle local"),
            });
        }
        if let Ok(v) = self.voix_de_l_application().await {
            marche.extend(sur_ce_pc(&v));
        }
        attend.push(tr!("Navigateur des agents, envoi du code (push), appels de sites").into());
        attend.push(tr!("Téléchargements : modèles, images de conteneurs, paquets").into());
        (marche, attend)
    }
}

/// `GET /api/connexion`
pub(crate) async fn lire(State(s): State<AppState>) -> Result<Json<Connexion>, ApiError> {
    let echec = s.maj().muet_depuis().map(|t: Instant| t.elapsed());
    let internet = juger(a_une_route(Path::new("/proc/net")), echec);
    // Tout va bien : rien à détailler, ni à regarder.
    let (marche, attend) = match internet {
        true => Default::default(),
        false => s.sans_internet().await,
    };
    Ok(Json(Connexion {
        internet,
        marche,
        attend,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TETE: &str =
        "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n";
    const LOCALE: &str = "eth0\t000200C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n";
    const ZERO: &str = "00000000000000000000000000000000";

    fn vu(quatre: Option<&str>, six: Option<&str>) -> Option<bool> {
        let d = tempfile::tempdir().unwrap();
        for (nom, texte) in [("route", quatre), ("ipv6_route", six)] {
            if let Some(t) = texte {
                std::fs::write(d.path().join(nom), t).unwrap();
            }
        }
        a_une_route(d.path())
    }

    #[test]
    fn a_default_route_means_there_may_be_internet() {
        let par = |carte: &str, dest: &str, drapeaux: &str, masque: &str| {
            let l = format!("{carte}\t{dest}\t010200C0\t{drapeaux}\t0\t0\t0\t{masque}\t0\t0\t0\n");
            vu(Some(&format!("{TETE}{LOCALE}{l}")), None)
        };
        assert_eq!(par("eth0", "00000000", "0003", "00000000"), Some(true));
        assert_eq!(par("lo", "00000000", "0003", "00000000"), Some(false));
        assert_eq!(par("eth0", "00000000", "0002", "00000000"), Some(false));
        assert_eq!(par("eth0", "00000000", "0203", "00000000"), Some(false));
        assert_eq!(par("eth0", "00000000", "0003", "000000FF"), Some(false));
        assert_eq!(par("eth0", "0002A8C0", "0003", "00000000"), Some(false));
        assert_eq!(vu(Some(TETE), None), Some(false));
        assert_eq!(vu(None, None), None);
        let courte = "eth0 00000000 0 0003 0 0 0\n";
        assert_eq!(vu(Some(courte), None), Some(false), "sans masque");
    }

    #[test]
    fn ipv6_alone_is_enough() {
        let par = |dest: &str, prefixe: &str, drapeaux: &str, carte: &str| {
            let l = format!("{dest} {prefixe} {ZERO} 00 fe80 00000400 1 0 {drapeaux} {carte}\n");
            vu(Some(TETE), Some(&l))
        };
        assert_eq!(par(ZERO, "00", "00000003", "wlan0"), Some(true));
        // Sans réseau, Linux garde celle-ci, qui refuse tout.
        assert_eq!(par(ZERO, "00", "00200200", "lo"), Some(false));
        assert_eq!(par(ZERO, "00", "00000201", "wlan0"), Some(false));
        assert_eq!(par(ZERO, "40", "00000003", "wlan0"), Some(false));
        let courte = format!("{ZERO} 00 {ZERO} 00 fe80 0 1 0 00000003\n");
        assert_eq!(vu(None, Some(&courte)), Some(false), "sans carte");
        let locale = "fe800000000000000000000000000000";
        assert_eq!(par(locale, "00", "00000003", "wlan0"), Some(false));
    }

    #[test]
    fn in_doubt_binome_stays_quiet() {
        let minutes = |m: u64| Some(Duration::from_secs(m * 60));
        assert!(juger(None, None) && juger(Some(true), None));
        assert!(!juger(Some(false), None));
        assert!(!juger(Some(true), minutes(0)) && !juger(None, minutes(65)));
        assert!(juger(Some(true), minutes(66)));
    }

    #[test]
    fn what_the_voice_does_without_internet() {
        use crate::diagnostic::tests::{modele, statut};
        let rien = statut(
            Action::Off,
            vec![
                modele("t", "transcription", "installed"),
                modele("s", "sens", "partial"),
            ],
        );
        assert_eq!(sur_ce_pc(&rien), Vec::<String>::new());
        let model = "t".to_string();
        let sens = vec![modele("s", "sens", "installed")];
        let dictee = "Dictée au micro";
        assert_eq!(
            sur_ce_pc(&statut(Action::Record { model }, sens)),
            [dictee, "Recherche par le sens"]
        );
        let tool = "x".to_string();
        assert_eq!(sur_ce_pc(&statut(Action::Tool { tool }, vec![])), [dictee]);
    }

    #[test]
    fn names_are_listed_in_french() {
        assert_eq!(enumerer(&[]), "");
        assert_eq!(enumerer(&["a"]), "a");
        assert_eq!(enumerer(&["a", "b", "c"]), "a, b et c");
    }
}
