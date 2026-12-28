//! `hublot-ecran` : montre le bureau du conteneur à une page, et lui apporte la
//! souris et le clavier (`docs/hublot.md`).
//!
//! Un seul fil d'exécution : il attend le bureau, la socket ou une heure, puis
//! avance ce qui peut l'être.

mod bureau;
mod flux;
mod video;

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use binome_hublot::clavier::{Clavier, Envoi};
use binome_hublot::gestes::{self, Pas};
use binome_hublot::messages::{Codec, Refus, VersBureau, VersPage, Zone, borner_taille};
use binome_hublot::touches::{Touche, code_evdev};
use binome_hublot::trames::{Decoupeur, LONGUEUR_MAX, encadrer};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use bureau::{Bureau, Image};
use flux::Flux;

/// Un texte part par morceaux, au rythme où une application peut le lire.
const MORCEAU: usize = 16;
const ENTRE_MORCEAUX_MS: u64 = 4;
/// Une suite de gestes dure au plus, frappe comprise.
const GESTES_MS: u64 = 30_000;
/// Une capture que le bureau ne rend pas.
const CAPTURE_MS: u64 = 5_000;

fn main() -> ExitCode {
    match Ecran::ouvrir().and_then(Ecran::tourner) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hublot-ecran : {e}");
            ExitCode::FAILURE
        }
    }
}

/// Une suite de gestes demandée par un agent.
struct Suite {
    id: u32,
    pas: VecDeque<Pas>,
    faits: Vec<Pas>,
    /// L'heure où l'abandonner, dès qu'elle a commencé.
    fin: Option<u64>,
}

struct Capture {
    id: u32,
    demande: u64,
    zone: Option<Zone>,
    cote: Option<u32>,
    fin: u64,
}

struct Ecran {
    depart: Instant,
    bureau: Bureau,
    socket: UnixStream,
    trames: Decoupeur,
    /// Ce que la socket n'a pas encore pris, à partir de `parti`.
    sortie: Vec<u8>,
    parti: usize,
    flux: Option<Flux>,
    clavier: Clavier,
    /// Ce qui reste à taper ; toute touche passe après.
    frappe: VecDeque<Envoi>,
    frappe_pas_avant: u64,
    suites: VecDeque<Suite>,
    geste_pas_avant: u64,
    captures: Vec<Capture>,
    /// La dernière taille dite sans que personne ne regarde.
    taille_dite: Option<(u16, u16)>,
    /// Quelqu'un a choisi la taille : celle de labwc ne se dit pas.
    taille_choisie: bool,
}

/// Lance une commande sans l'attendre : elle continue si ce programme finit.
fn lancer(commande: &str) -> Result<(), String> {
    let rate = |e: &dyn std::fmt::Display| format!("Lancement impossible : {e}.");
    let etat = Command::new("setsid")
        .args(["--fork", "sh", "-c", commande])
        .stdin(Stdio::null())
        .status()
        .map_err(|e| rate(&e))?;
    etat.success().then_some(()).ok_or_else(|| rate(&etat))
}

/// La plus proche de deux heures.
fn au_plus_tot(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    a.into_iter().chain(b).min()
}

impl Ecran {
    fn ouvrir() -> Result<Self, String> {
        let taille = match std::env::var("HUBLOT_TAILLE") {
            Err(_) => None,
            Ok(taille) => Some(
                taille
                    .split_once('x')
                    .and_then(|(l, h)| Some(borner_taille(l.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| {
                        format!("HUBLOT_TAILLE : « {taille} » au lieu de « 1280x800 »")
                    })?,
            ),
        };
        let bureau = Bureau::joindre(taille)?;
        let mut clavier = Clavier::new();
        for envoi in clavier.demarrer() {
            bureau.clavier(&envoi)?;
        }
        let chemin = std::env::var("HUBLOT_SOCKET").map_err(|_| "HUBLOT_SOCKET manque")?;
        let socket = UnixStream::connect(&chemin).map_err(|e| format!("{chemin} : {e}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|e| format!("socket : {e}"))?;
        Ok(Self {
            depart: Instant::now(),
            bureau,
            socket,
            trames: Decoupeur::new(),
            sortie: Vec::new(),
            parti: 0,
            flux: None,
            clavier,
            frappe: VecDeque::new(),
            frappe_pas_avant: 0,
            suites: VecDeque::new(),
            geste_pas_avant: 0,
            captures: Vec::new(),
            taille_dite: None,
            taille_choisie: taille.is_some(),
        })
    }

    fn maintenant(&self) -> u64 {
        self.depart.elapsed().as_millis() as u64
    }

    fn tourner(mut self) -> Result<(), String> {
        loop {
            let revenir = self.avancer()?;
            if !self.ecrire()? {
                return Ok(());
            }
            self.attendre(revenir)?;
            if !self.lire()? {
                return Ok(());
            }
        }
    }

    /// Attend le bureau, la socket, ou l'heure de revenir.
    fn attendre(&mut self, revenir: Option<u64>) -> Result<(), String> {
        let perdu = |e: &dyn std::fmt::Display| format!("bureau perdu : {e}");
        let Bureau {
            connexion,
            file,
            etat,
        } = &mut self.bureau;
        file.dispatch_pending(etat).map_err(|e| perdu(&e))?;
        // Le bureau peut ne pas tout prendre d'un coup : la suite au tour suivant.
        let mut voulu = PollFlags::IN;
        match connexion.flush() {
            Err(wayland_client::backend::WaylandError::Io(e))
                if e.kind() == ErrorKind::WouldBlock =>
            {
                voulu |= PollFlags::OUT;
            }
            r => r.map_err(|e| perdu(&e))?,
        }
        // Rien : des événements sont déjà là, il ne faut pas attendre.
        let lecture = file.prepare_read();
        let delai = match (&lecture, revenir) {
            (None, _) => Some(Duration::ZERO),
            _ if etat.en_attente() => Some(Duration::ZERO),
            (_, Some(t)) => Some(Duration::from_millis(
                t.saturating_sub(self.depart.elapsed().as_millis() as u64),
            )),
            _ => None,
        };
        let delai = delai.map(|d| Timespec {
            tv_sec: d.as_secs() as i64,
            tv_nsec: d.subsec_nanos().into(),
        });
        let mut sur_socket = PollFlags::IN;
        if self.parti < self.sortie.len() {
            sur_socket |= PollFlags::OUT;
        }
        let bureau = connexion.as_fd();
        let mut fds = [
            PollFd::new(&bureau, voulu),
            PollFd::new(&self.socket, sur_socket),
        ];
        match poll(&mut fds, delai.as_ref()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(format!("attente : {e}")),
        }
        let du_bureau = fds[0]
            .revents()
            .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR);
        if let (Some(lecture), true) = (lecture, du_bureau) {
            match lecture.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == ErrorKind::WouldBlock => {}
                r => {
                    r.map_err(|e| perdu(&e))?;
                }
            }
        }
        file.dispatch_pending(etat).map_err(|e| perdu(&e))?;
        Ok(())
    }

    /// Lit la socket. Faux : elle est fermée.
    fn lire(&mut self) -> Result<bool, String> {
        let mut tampon = [0; 65536];
        loop {
            match self.socket.read(&mut tampon) {
                Ok(0) => return Ok(false),
                Ok(n) => self.trames.ajouter(&tampon[..n]),
                Err(e) => match e.kind() {
                    ErrorKind::WouldBlock => return Ok(true),
                    ErrorKind::Interrupted => continue,
                    ErrorKind::ConnectionReset => return Ok(false),
                    _ => return Err(format!("socket : {e}")),
                },
            }
            while let Some(trame) = self.trames.suivant()? {
                match VersBureau::lire(&trame) {
                    Ok(message) => self.recevoir(message)?,
                    Err(Refus {
                        id: Some(id),
                        raison,
                    }) => self.repondre(id, Some(raison)),
                    Err(_) => {}
                }
            }
        }
    }

    /// Écrit ce que la socket veut bien prendre. Faux : elle est fermée.
    fn ecrire(&mut self) -> Result<bool, String> {
        while self.parti < self.sortie.len() {
            match self.socket.write(&self.sortie[self.parti..]) {
                Ok(n) => self.parti += n,
                Err(e) => match e.kind() {
                    ErrorKind::WouldBlock => return Ok(true),
                    ErrorKind::Interrupted => {}
                    ErrorKind::BrokenPipe | ErrorKind::ConnectionReset => return Ok(false),
                    _ => return Err(format!("socket : {e}")),
                },
            }
        }
        self.sortie.clear();
        self.parti = 0;
        Ok(true)
    }

    fn envoyer(&mut self, message: &VersPage) {
        self.sortie.extend(encadrer(&message.en_octets()));
    }

    fn repondre(&mut self, id: u32, erreur: Option<String>) {
        self.envoyer(&VersPage::Reponse { id, erreur });
    }

    fn recevoir(&mut self, message: VersBureau) -> Result<(), String> {
        let maintenant = self.maintenant();
        match message {
            VersBureau::Regarder { codecs, qualite } => {
                let nouveau = Flux::new(&codecs, qualite, maintenant);
                match &mut self.flux {
                    Some(flux) => flux.remplacer(nouveau),
                    None => self.flux = Some(nouveau),
                }
            }
            VersBureau::Arreter => {
                if let Some(demande) = self.flux.take().and_then(|f| f.demande()) {
                    self.bureau.oublier(demande);
                }
                // Une page partie sans prévenir ne laisse rien d'enfoncé. Les
                // gestes d'un agent continuent : ils relâchent les leurs.
                if self.suites.is_empty() {
                    self.relacher();
                }
            }
            VersBureau::Cle => {
                if let Some(flux) = &mut self.flux {
                    flux.cle(maintenant);
                }
            }
            VersBureau::Recu { numero, octets, ms } => {
                if let Some(flux) = &mut self.flux {
                    flux.recu(numero, octets, ms, maintenant);
                }
            }
            VersBureau::Taille { largeur, hauteur } => {
                self.taille_choisie = true;
                self.bureau.changer_taille(borner_taille(largeur, hauteur));
            }
            VersBureau::Souris { x, y } => self.bureau.souris(x, y),
            VersBureau::Bouton { bouton, bas } => self.bureau.bouton(bouton, bas),
            VersBureau::Molette { dx, dy } => self.bureau.molette(dx, dy),
            VersBureau::Touche { code, bas } => {
                if let Some(code) = code_evdev(&code) {
                    self.frappe
                        .extend(self.clavier.touche(Touche::Evdev(code), bas));
                }
            }
            VersBureau::Texte { texte } => self.frappe.extend(self.clavier.texte(&texte)),
            VersBureau::Gestes { id, gestes } => {
                let (l, h) = self.bureau.etat.taille;
                match gestes::preparer(&gestes, l, h) {
                    Ok(pas) => self.suites.push_back(Suite {
                        id,
                        pas: pas.into(),
                        faits: Vec::new(),
                        fin: None,
                    }),
                    Err(e) => self.repondre(id, Some(e)),
                }
            }
            VersBureau::Lancer { id, commande } => self.repondre(id, lancer(&commande).err()),
            VersBureau::Relacher => {
                self.abandonner_frappe();
                while !self.suites.is_empty() {
                    self.finir_suite(Some("Gestes arrêtés : la main a changé.".into()));
                }
                self.geste_pas_avant = 0;
                self.relacher();
            }
            VersBureau::Capture { id, zone, cote } => {
                let demande = self.bureau.demander(false, None);
                self.captures.push(Capture {
                    id,
                    demande,
                    zone,
                    cote,
                    fin: maintenant + CAPTURE_MS,
                });
            }
        }
        Ok(())
    }

    /// Avance tout ce qui peut l'être. Rend l'heure où revenir.
    fn avancer(&mut self) -> Result<Option<u64>, String> {
        let maintenant = self.maintenant();
        for (numero, image) in self.bureau.resultats() {
            if let Some(rang) = self.captures.iter().position(|c| c.demande == numero) {
                let capture = self.captures.remove(rang);
                self.rendre_capture(&capture, image);
            } else if let Some(flux) = &mut self.flux
                && flux.demande() == Some(numero)
            {
                flux.arrivee(image, maintenant);
            }
        }
        let captures = self.abandonner_captures(maintenant);
        let mains = self.avancer_mains(maintenant)?;
        let mut revenir = au_plus_tot(captures, mains);
        let libre = self.sortie.is_empty();
        if let Some(flux) = &mut self.flux {
            let sortie = &mut self.sortie;
            let suite = flux.avancer(&mut self.bureau, libre, maintenant, &mut |m| {
                sortie.extend(encadrer(&m.en_octets()));
            })?;
            revenir = au_plus_tot(revenir, suite);
            self.taille_dite = Some(self.bureau.etat.taille);
        } else if self.taille_choisie
            && self.bureau.taille_prise()
            && self.taille_dite != Some(self.bureau.etat.taille)
        {
            let (largeur, hauteur) = self.bureau.etat.taille;
            self.taille_dite = Some((largeur, hauteur));
            self.envoyer(&VersPage::Etat {
                largeur,
                hauteur,
                codec: Codec::Jpeg,
                images: 0,
                debit: 0,
            });
        }
        Ok(revenir)
    }

    fn rendre_capture(&mut self, capture: &Capture, image: Option<Image>) {
        let png = image
            .ok_or_else(|| "Le bureau n'a pas rendu d'image.".to_owned())
            .and_then(|image| {
                let points = image.points();
                let (l, h) = (u32::from(points.largeur), u32::from(points.hauteur));
                let zone = capture.zone.map_or([0, 0, l, h], |z| {
                    let largeur = z.largeur.min(l.saturating_sub(z.x));
                    let hauteur = z.hauteur.min(h.saturating_sub(z.y));
                    [z.x, z.y, largeur, hauteur]
                });
                if zone[2] == 0 || zone[3] == 0 {
                    return Err(format!("La zone est hors de l'écran ({l} × {h})."));
                }
                let png = video::png(points, zone, capture.cote)?;
                // Trop long, le message ferait fermer la socket.
                if png.len() + 5 > LONGUEUR_MAX {
                    return Err("Capture trop lourde : demander une zone plus petite.".into());
                }
                Ok(png)
            });
        match png {
            Ok(png) => self.envoyer(&VersPage::Capture {
                id: capture.id,
                png,
            }),
            Err(e) => self.repondre(capture.id, Some(e)),
        }
    }

    fn abandonner_captures(&mut self, maintenant: u64) -> Option<u64> {
        while let Some(rang) = self.captures.iter().position(|c| c.fin <= maintenant) {
            let capture = self.captures.remove(rang);
            self.bureau.oublier(capture.demande);
            self.rendre_capture(&capture, None);
        }
        self.captures.iter().map(|c| c.fin).min()
    }

    /// Tape ce qui attend, puis fait les gestes. Rend l'heure où revenir.
    fn avancer_mains(&mut self, maintenant: u64) -> Result<Option<u64>, String> {
        loop {
            if let Some(suite) = self.suites.front_mut()
                && *suite.fin.get_or_insert(maintenant + GESTES_MS) <= maintenant
            {
                self.abandonner_frappe();
                self.finir_suite(Some("Gestes arrêtés : plus de 30 secondes.".into()));
            }
            // La frappe, par morceaux.
            if !self.frappe.is_empty() {
                if maintenant < self.frappe_pas_avant {
                    return Ok(Some(self.frappe_pas_avant));
                }
                let combien = self.frappe.len().min(MORCEAU);
                for envoi in self.frappe.drain(..combien) {
                    self.bureau.clavier(&envoi)?;
                }
                self.frappe_pas_avant = maintenant + ENTRE_MORCEAUX_MS;
                continue;
            }
            let Some(suite) = self.suites.front_mut() else {
                return Ok(None);
            };
            if maintenant < self.geste_pas_avant {
                return Ok(Some(self.geste_pas_avant));
            }
            let Some(pas) = suite.pas.pop_front() else {
                self.finir_suite(None);
                continue;
            };
            suite.faits.push(pas.clone());
            self.faire(pas, maintenant);
        }
    }

    /// Ce qui n'est pas tapé ne le sera pas ; ce qui est tenu se relâche.
    fn abandonner_frappe(&mut self) {
        self.frappe
            .retain(|e| !matches!(e, Envoi::Touche { bas: true, .. }));
    }

    fn relacher(&mut self) {
        self.bureau.relacher_boutons();
        let envois = self.clavier.relacher_tout();
        self.frappe.extend(envois);
    }

    fn finir_suite(&mut self, erreur: Option<String>) {
        if let Some(suite) = self.suites.pop_front() {
            for pas in gestes::relacher(&suite.faits) {
                self.faire(pas, 0);
            }
            self.repondre(suite.id, erreur);
        }
    }

    fn faire(&mut self, pas: Pas, maintenant: u64) {
        match pas {
            Pas::Souris { x, y } => self.bureau.souris(x.into(), y.into()),
            Pas::Bouton { bouton, bas } => self.bureau.bouton(bouton, bas),
            Pas::Molette { dx, dy } => self.bureau.molette(dx, dy),
            Pas::Touche { touche, bas } => self.frappe.extend(self.clavier.touche(touche, bas)),
            Pas::Texte(texte) => self.frappe.extend(self.clavier.texte(&texte)),
            Pas::Attendre(ms) => self.geste_pas_avant = maintenant + ms,
        }
    }
}
