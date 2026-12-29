//! `binome associer`, sur la machine où tourne Binome : ouvre l'accès s'il est
//! fermé, et montre de quoi associer un appareil du propriétaire
//! (`docs/acces-distant.md`). C'est la première entrée d'un serveur sans écran,
//! et le retour quand plus aucun appareil n'est au propriétaire.

use std::io::IsTerminal;
use std::net::{IpAddr, UdpSocket};

use anyhow::{Context, bail};
use binome_langue::{dire, texte, tr};
use binome_store::acces::{AccesDistant, Mode};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(clap::Args, Default)]
pub struct Options {
    /// Comment l'appareil joint cette machine. Par défaut : le réseau local, avec
    /// un certificat.
    #[arg(long, value_enum)]
    mode: Option<ModeVoulu>,

    /// Le nom de cette machine dans Tailscale, ou son adresse sur le réseau
    /// local en mode certificat.
    #[arg(long)]
    nom: Option<String>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ModeVoulu {
    Tailscale,
    Certificat,
}

impl Options {
    /// Le mode demandé, ou celui que dit le nom.
    fn mode(&self) -> Option<Mode> {
        let du_nom = || {
            let ip = self.nom.as_ref()?.parse::<IpAddr>().is_ok();
            Some(if ip {
                Mode::Certificat
            } else {
                Mode::Tailscale
            })
        };
        match self.mode {
            Some(ModeVoulu::Tailscale) => Some(Mode::Tailscale),
            Some(ModeVoulu::Certificat) => Some(Mode::Certificat),
            None => du_nom(),
        }
    }

    /// L'accès déjà ouvert convient-il ?
    fn conviennent(&self, r: &AccesDistant) -> bool {
        self.mode().is_none_or(|m| m == r.mode)
            && (self.nom.as_ref()).is_none_or(|n| n.eq_ignore_ascii_case(&r.nom))
    }
}

/// Ce que dit `GET /api/acces`.
#[derive(Deserialize)]
struct Etat {
    adresse: Option<String>,
    erreur: Option<String>,
    adresses: Vec<String>,
    tailscale: Tailscale,
    reglages: AccesDistant,
}

#[derive(Deserialize)]
struct Tailscale {
    nom: Option<String>,
}

#[derive(Deserialize)]
struct Code {
    code: String,
    url: String,
    secondes: u64,
}

const TAILSCALE: &str = texte!("  Par Tailscale, qui marche aussi dehors, avec --mode tailscale : installe-le (https://tailscale.com/download),
  connecte-le (sudo tailscale up), permets à Binome de s'en servir
  (sudo tailscale set --operator=binome), puis relance.");

/// L'adresse par où cette machine sort : celle de son réseau, parmi celles de
/// ses conteneurs et de ses réseaux virtuels. Rien n'est envoyé.
fn sortie() -> Option<String> {
    let prise = UdpSocket::bind("0.0.0.0:0").ok()?;
    prise.connect("192.0.2.1:9").ok()?;
    Some(prise.local_addr().ok()?.ip().to_string())
}

/// Les réglages d'accès à appliquer, ou les choix qui restent à l'humain : le
/// réseau local, sauf demande. `sortie` ne sert que si elle est privée.
fn choisir(o: &Options, etat: &Etat, sortie: Option<&str>) -> Result<AccesDistant, String> {
    let seule = match &etat.adresses[..] {
        [seule] => Some(seule.clone()),
        plusieurs => plusieurs
            .iter()
            .find(|a| Some(a.as_str()) == sortie)
            .cloned(),
    };
    let mode = o.mode().or(seule.is_some().then_some(Mode::Certificat));
    let trouve = match mode {
        Some(Mode::Tailscale) => etat.tailscale.nom.clone(),
        Some(Mode::Certificat) => seule,
        None => None,
    };
    if let (Some(mode), Some(nom)) = (mode, o.nom.clone().or(trouve)) {
        return Ok(AccesDistant {
            actif: true,
            mode,
            nom,
            ..etat.reglages.clone()
        });
    }
    let local = match (mode, &etat.adresses[..]) {
        (Some(Mode::Tailscale), _) => String::new(),
        (_, []) => {
            tr!("  Par le réseau local : cette machine n'y a pas d'adresse privée.\n\n").into()
        }
        (_, l) => tr!(
            "  Par le réseau local, avec un certificat à installer sur l'appareil : relance avec
  --mode certificat --nom <adresse>, parmi {}.\n\n",
            l.join(", ")
        ),
    };
    Err(tr!(
        "L'accès est fermé, et il faut choisir comment ton appareil joindra cette machine.\n\n{local}{}",
        dire(TAILSCALE)
    ))
}

/// Le moteur de cette machine.
struct Moteur {
    http: reqwest::Client,
    port: u16,
    jeton: String,
}

impl Moteur {
    async fn demander<T: DeserializeOwned>(
        &self,
        methode: Method,
        route: &str,
        corps: Value,
    ) -> anyhow::Result<T> {
        let port = self.port;
        let r = self
            .http
            .request(methode, format!("http://127.0.0.1:{port}/api/acces{route}"))
            .header("x-binome-token", &self.jeton)
            .json(&corps)
            .send()
            .await
            .with_context(|| {
                tr!("Binome ne répond pas sur 127.0.0.1:{port} : lance-le (sudo systemctl start binome), ou corrige BINOME_PORT.")
            })?;
        if r.status() == StatusCode::UNAUTHORIZED {
            bail!(
                "{}",
                tr!(
                    "Binome refuse ce jeton : BINOME_TOKEN n'est pas celui du moteur qui tourne. Après un changement : sudo systemctl restart binome."
                )
            );
        }
        if !r.status().is_success() {
            bail!(r.text().await?);
        }
        Ok(r.json().await?)
    }
}

/// Noir sur blanc quel que soit le thème du terminal ; sans couleurs si la
/// sortie n'en est pas un.
fn qr(url: &str, terminal: bool) -> anyhow::Result<String> {
    let image = qrcode::QrCode::new(url)?
        .render::<qrcode::render::unicode::Dense1x2>()
        .build();
    let (debut, fin) = if terminal {
        ("\x1b[38;5;16;48;5;231m", "\x1b[0m")
    } else {
        ("", "")
    };
    let lignes = image.lines().map(|l| format!("  {debut}{l}{fin}\n"));
    Ok(lignes.collect())
}

/// Tout ce qu'il faut faire, dans l'ordre.
fn consignes(adresse: &str, mode: Mode, c: &Code, qr: &str) -> String {
    let avant = match mode {
        Mode::Tailscale => {
            tr!("Sur ton appareil, installe Tailscale et connecte-le au même compte.").into()
        }
        Mode::Certificat => tr!(
            "Sur ton appareil, relié au même réseau, ouvre {adresse}/certificat-binome.crt malgré
     l'avertissement, et installe ce certificat dans ses réglages de sécurité (une seule fois)."
        ),
    };
    let (debut, fin) = c.code.split_at(5.min(c.code.len()));
    tr!(
        "
  1. {avant}
  2. Lis ce QR, ou ouvre {adresse} et tape ce code :

     {debut} {fin}

{qr}
  Le code sert une fois et vaut {} minutes. Garde-le pour toi : cet appareil pourra tout faire
  dans Binome, terminal compris, et en associer d'autres.
",
        c.secondes / 60
    )
}

pub async fn lancer(options: Options, port: u16, jeton: Option<String>) -> anyhow::Result<()> {
    let jeton = jeton.filter(|j| !j.is_empty()).context(
        tr!("Il manque le jeton du moteur (BINOME_TOKEN). Sur un serveur, lance plutôt : sudo binome serveur --associer"),
    )?;
    // Jamais par un proxy : le jeton reste sur la machine.
    let http = reqwest::Client::builder().no_proxy().build()?;
    let moteur = Moteur { http, port, jeton };
    let mut etat: Etat = moteur.demander(Method::GET, "", Value::Null).await?;
    if etat.adresse.is_none() || !options.conviennent(&etat.reglages) {
        let voulu = choisir(&options, &etat, sortie().as_deref()).map_err(anyhow::Error::msg)?;
        println!("{}", tr!("Ouverture de l'accès à {}…", voulu.nom));
        etat = match moteur.demander(Method::PUT, "", json!(voulu)).await {
            Err(e) if voulu.mode == Mode::Tailscale => bail!(
                "{}",
                tr!(
                    "{e:#}\nSi Tailscale refuse à Binome de publier : sudo tailscale set --operator=<le compte qui fait tourner Binome, « binome » sur un serveur>, puis relance."
                )
            ),
            r => r?,
        };
    }
    let adresse = etat.adresse.with_context(|| {
        let dit = etat.erreur.unwrap_or_default();
        tr!("L'accès ne s'ouvre pas : {dit}")
    })?;
    let voulu = json!({ "proprietaire": true });
    let code: Code = moteur.demander(Method::POST, "/code", voulu).await?;
    let qr = qr(&code.url, std::io::stdout().is_terminal())?;
    print!("{}", consignes(&adresse, etat.reglages.mode, &code, &qr));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat(tailscale: Option<&str>, adresses: &[&str]) -> Etat {
        Etat {
            adresse: None,
            erreur: None,
            adresses: adresses.iter().map(|a| a.to_string()).collect(),
            tailscale: Tailscale {
                nom: tailscale.map(String::from),
            },
            reglages: AccesDistant {
                apercus: 1,
                ..Default::default()
            },
        }
    }

    fn options(mode: Option<ModeVoulu>, nom: Option<&str>) -> Options {
        Options {
            mode,
            nom: nom.map(String::from),
        }
    }

    #[test]
    fn the_mode_is_chosen_only_when_there_is_one_way() {
        use Mode::{Certificat, Tailscale};
        let choix = |o: &Options, e: &Etat| {
            let r = choisir(o, e, Some("10.0.0.2")).unwrap();
            assert!(r.actif && r.apercus == 1);
            (r.mode, r.nom)
        };
        let rien = Options::default();
        let (ts, ip) = (Some("srv.x.ts.net"), "192.168.1.9");
        let dit = |m, n: &str| (m, n.to_string());
        // Le réseau local d'abord, même quand Tailscale est là.
        assert_eq!(choix(&rien, &etat(ts, &[ip])), dit(Certificat, ip));
        // Parmi plusieurs (conteneurs, réseaux virtuels), celle par où l'on sort.
        assert_eq!(
            choix(&rien, &etat(None, &["172.17.0.1", "10.0.0.2"])),
            dit(Certificat, "10.0.0.2")
        );
        let tailscale = options(Some(ModeVoulu::Tailscale), None);
        assert_eq!(
            choix(&tailscale, &etat(ts, &[ip])),
            dit(Tailscale, "srv.x.ts.net")
        );
        assert_eq!(choix(&rien, &etat(None, &[ip])), dit(Certificat, ip));
        let certificat = options(Some(ModeVoulu::Certificat), None);
        assert_eq!(choix(&certificat, &etat(ts, &[ip])), dit(Certificat, ip));
        // Le nom seul dit le mode ; il passe avant ce qui est trouvé.
        let nom = |n| options(None, Some(n));
        assert_eq!(
            choix(&nom("10.0.0.2"), &etat(ts, &[ip])),
            dit(Certificat, "10.0.0.2")
        );
        assert_eq!(
            choix(&nom("a.ts.net"), &etat(None, &[ip])),
            dit(Tailscale, "a.ts.net")
        );

        // Une machine louée sort par une adresse publique : rien n'est deviné.
        let refus = |o: &Options, e: &Etat| {
            choisir(o, e, Some("203.0.113.7")).expect_err("à l'humain de choisir")
        };
        assert!(refus(&rien, &etat(ts, &[])).contains("--mode tailscale"));
        let e = refus(&rien, &etat(None, &[ip, "10.0.0.2"]));
        assert!(
            e.contains("parmi 192.168.1.9, 10.0.0.2") && e.contains("tailscale up"),
            "{e}"
        );
        let e = refus(&certificat, &etat(ts, &[]));
        assert!(e.contains("pas d'adresse privée"), "{e}");
        let e = refus(&tailscale, &etat(None, &[ip]));
        assert!(e.contains("tailscale up") && !e.contains(ip), "{e}");
    }

    #[test]
    fn la_sortie_est_une_adresse_de_cette_machine() {
        let ip: IpAddr = sortie().expect("une machine reliée").parse().unwrap();
        assert!(!ip.is_unspecified() && UdpSocket::bind((ip, 0)).is_ok());
    }

    #[test]
    fn an_open_access_stays_unless_another_is_asked() {
        let ouvert = AccesDistant {
            mode: Mode::Tailscale,
            nom: "srv.x.ts.net".into(),
            ..Default::default()
        };
        let convient = |m, n| options(m, n).conviennent(&ouvert);
        assert!(convient(None, None));
        assert!(convient(Some(ModeVoulu::Tailscale), Some("SRV.x.ts.net")));
        assert!(!convient(Some(ModeVoulu::Certificat), None));
        assert!(!convient(None, Some("autre.ts.net")));
        assert!(!convient(None, Some("10.0.0.2")));
    }

    #[test]
    fn the_steps_and_the_qr_read_in_any_terminal() {
        let c = Code {
            code: "AB23CD45EF".into(),
            url: "https://10.0.0.2:7070/#associer=AB23CD45EF".into(),
            secondes: 300,
        };
        let nu = qr(&c.url, false).unwrap();
        assert!(!nu.contains('\x1b') && nu.lines().count() > 10, "{nu}");
        let largeurs: Vec<usize> = nu.lines().map(|l| l.chars().count()).collect();
        assert!(largeurs.iter().all(|l| *l == largeurs[0]), "{largeurs:?}");
        let colore = qr(&c.url, true).unwrap();
        for l in colore.lines() {
            assert!(l.starts_with("  \x1b[38;5;16;48;5;231m") && l.ends_with("\x1b[0m"));
        }
        let t = consignes("https://10.0.0.2:7070", Mode::Certificat, &c, &nu);
        assert!(
            t.contains("https://10.0.0.2:7070/certificat-binome.crt"),
            "{t}"
        );
        assert!(t.contains("     AB23C D45EF\n") && t.contains("5 minutes") && t.contains(&nu));
        let t = consignes("https://srv", Mode::Tailscale, &c, &nu);
        assert!(!t.contains(".crt") && t.contains("Tailscale"), "{t}");
    }
}
