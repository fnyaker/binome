//! Le bureau vu de Wayland : ses images, sa souris, son clavier, sa taille.

use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, OwnedFd};

use binome_hublot::clavier::Envoi;
use binome_hublot::messages::Bouton;
use memmap2::MmapMut;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_output::{self, WlOutput},
    wl_pointer::{Axis, AxisSource, ButtonState},
    wl_registry::WlRegistry,
    wl_seat::WlSeat,
    wl_shm::{Format, WlShm},
    wl_shm_pool::WlShmPool,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::ZwlrOutputModeV1,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

use crate::video::Points;

/// Ce que vaut un cran de molette, comme une vraie souris.
const CRAN: f64 = 15.0;

/// Une image du bureau, dans une mémoire partagée avec le compositeur.
pub struct Image {
    memoire: MmapMut,
    tampon: WlBuffer,
    largeur: u16,
    hauteur: u16,
    /// Rouge et bleu à échanger.
    rvb: bool,
}

impl Image {
    pub fn points(&self) -> Points<'_> {
        Points {
            octets: &self.memoire,
            largeur: self.largeur,
            hauteur: self.hauteur,
        }
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        self.tampon.destroy();
    }
}

/// Une image demandée au compositeur.
pub struct Demande {
    numero: u64,
    trame: ZwlrScreencopyFrameV1,
    /// N'arrive qu'au prochain changement de l'écran.
    au_changement: bool,
    /// L'image à remplir ; une ancienne s'il y en a une à reprendre.
    image: Option<Image>,
}

impl Drop for Demande {
    fn drop(&mut self) {
        self.trame.destroy();
    }
}

/// Comment finit une demande : son numéro, et l'image, ou rien si elle a échoué.
pub type Resultat = (u64, Option<Image>);

pub struct Etat {
    shm: WlShm,
    copieur: ZwlrScreencopyManagerV1,
    sortie: WlOutput,
    gestionnaire: ZwlrOutputManagerV1,
    pointeur: ZwlrVirtualPointerV1,
    clavier: ZwpVirtualKeyboardV1,
    tete: Option<ZwlrOutputHeadV1>,
    serie: Option<u32>,
    voulue: Option<(u16, u16)>,
    demandes: Vec<Demande>,
    numero: u64,
    resultats: Vec<Resultat>,
    boutons: Vec<Bouton>,
    pub taille: (u16, u16),
}

pub struct Bureau {
    pub connexion: Connection,
    pub file: EventQueue<Etat>,
    pub etat: Etat,
}

fn heure() -> u32 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (t.tv_sec as u32)
        .wrapping_mul(1000)
        .wrapping_add((t.tv_nsec / 1_000_000) as u32)
}

fn memoire(octets: usize) -> std::io::Result<OwnedFd> {
    let fd = rustix::fs::memfd_create("hublot", rustix::fs::MemfdFlags::CLOEXEC)?;
    rustix::fs::ftruncate(&fd, octets as u64)?;
    Ok(fd)
}

impl Bureau {
    /// Rejoint le bureau, une fois à cette taille.
    pub fn joindre(taille: Option<(u16, u16)>) -> Result<Self, String> {
        let echec = |e: &dyn std::fmt::Display| format!("le bureau ne répond pas : {e}");
        let connexion = Connection::connect_to_env().map_err(|e| echec(&e))?;
        let (globaux, mut file) = registry_queue_init::<Etat>(&connexion).map_err(|e| echec(&e))?;
        let q = file.handle();
        macro_rules! lier {
            ($versions:expr) => {
                globaux.bind(&q, $versions, ()).map_err(|e| echec(&e))?
            };
        }
        let siege: WlSeat = lier!(1..=1);
        let sortie: WlOutput = lier!(1..=1);
        let pointeurs: ZwlrVirtualPointerManagerV1 = lier!(2..=2);
        let claviers: ZwpVirtualKeyboardManagerV1 = lier!(1..=1);
        let mut etat = Etat {
            shm: lier!(1..=1),
            // La troisième dit quand toutes les sortes de mémoire sont connues.
            copieur: lier!(3..=3),
            gestionnaire: lier!(1..=1),
            pointeur: pointeurs.create_virtual_pointer_with_output(
                Some(&siege),
                Some(&sortie),
                &q,
                (),
            ),
            clavier: claviers.create_virtual_keyboard(&siege, &q, ()),
            sortie,
            tete: None,
            serie: None,
            voulue: taille,
            demandes: Vec::new(),
            numero: 0,
            resultats: Vec::new(),
            boutons: Vec::new(),
            taille: (0, 0),
        };
        // La taille voulue s'oublie une fois prise, ou refusée. Sans cette attente,
        // un premier geste viserait dans l'ancienne.
        while etat.taille == (0, 0) || etat.serie.is_none() || etat.voulue.is_some() {
            file.blocking_dispatch(&mut etat).map_err(|e| echec(&e))?;
        }
        Ok(Self {
            connexion,
            file,
            etat,
        })
    }

    /// Demande une image ; son numéro reviendra dans les résultats.
    pub fn demander(&mut self, au_changement: bool, image: Option<Image>) -> u64 {
        let q = self.file.handle();
        let etat = &mut self.etat;
        etat.numero += 1;
        let trame = etat
            .copieur
            .capture_output(1, &etat.sortie, &q, etat.numero);
        etat.demandes.push(Demande {
            numero: etat.numero,
            trame,
            au_changement,
            image,
        });
        etat.numero
    }

    /// Oublie une demande : elle n'aura pas de résultat.
    pub fn oublier(&mut self, numero: u64) {
        self.etat.demandes.retain(|d| d.numero != numero);
        self.etat.resultats.retain(|r| r.0 != numero);
    }

    pub fn resultats(&mut self) -> Vec<Resultat> {
        std::mem::take(&mut self.etat.resultats)
    }

    /// Aucun changement de taille n'est en route.
    pub fn taille_prise(&self) -> bool {
        self.etat.voulue.is_none()
    }

    pub fn changer_taille(&mut self, taille: (u16, u16)) {
        self.etat.voulue = Some(taille);
        self.etat.appliquer_taille(&self.file.handle());
    }

    pub fn souris(&self, x: f64, y: f64) {
        let (l, h) = self.etat.taille;
        let borner = |v: f64, taille: u16| v.clamp(0.0, f64::from(taille - 1)) as u32;
        self.etat
            .pointeur
            .motion_absolute(heure(), borner(x, l), borner(y, h), l.into(), h.into());
        self.etat.pointeur.frame();
    }

    pub fn bouton(&mut self, bouton: Bouton, bas: bool) {
        let tenu = self.etat.boutons.iter().position(|b| *b == bouton);
        match (tenu, bas) {
            (None, true) => self.etat.boutons.push(bouton),
            (Some(rang), false) => {
                self.etat.boutons.remove(rang);
            }
            _ => return,
        }
        let code = match bouton {
            Bouton::Gauche => 0x110,
            Bouton::Droit => 0x111,
            Bouton::Milieu => 0x112,
        };
        let sens = if bas {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        };
        self.etat.pointeur.button(heure(), code, sens);
        self.etat.pointeur.frame();
    }

    pub fn relacher_boutons(&mut self) {
        for bouton in self.etat.boutons.clone() {
            self.bouton(bouton, false);
        }
    }

    pub fn molette(&self, dx: f64, dy: f64) {
        let p = &self.etat.pointeur;
        for (axe, crans) in [(Axis::VerticalScroll, dy), (Axis::HorizontalScroll, dx)] {
            let crans = crans.clamp(-100.0, 100.0);
            // Refuse aussi ce qui n'est pas un nombre.
            if crans == 0.0 || !crans.is_finite() {
                continue;
            }
            // Un pavé tactile fait des morceaux de cran : pas de cran à compter.
            if crans.fract() == 0.0 {
                p.axis_source(AxisSource::Wheel);
                p.axis_discrete(heure(), axe, crans * CRAN, crans as i32);
            } else {
                p.axis_source(AxisSource::Continuous);
                p.axis(heure(), axe, crans * CRAN);
            }
            p.frame();
        }
    }

    pub fn clavier(&self, envoi: &Envoi) -> Result<(), String> {
        let clavier = &self.etat.clavier;
        match envoi {
            Envoi::Carte(carte) => {
                let fd = memoire(carte.len() + 1).map_err(|e| format!("clavier : {e}"))?;
                let mut fichier = File::from(fd);
                // Le zéro final, que le format veut, est déjà dans la mémoire.
                fichier
                    .write_all(carte.as_bytes())
                    .map_err(|e| format!("clavier : {e}"))?;
                // 1 : au format XKB, écrit en texte.
                clavier.keymap(1, fichier.as_fd(), carte.len() as u32 + 1);
                // La demande part avant que le fichier ne se ferme.
                self.connexion
                    .flush()
                    .map_err(|e| format!("clavier : {e}"))?;
            }
            Envoi::Touche { code, bas } => {
                clavier.key(heure(), (*code).into(), (*bas).into());
            }
            Envoi::Modificateurs { tenus, verrouilles } => {
                clavier.modifiers(*tenus, 0, *verrouilles, 0);
            }
        }
        Ok(())
    }
}

impl Etat {
    /// Des résultats attendent d'être pris.
    pub fn en_attente(&self) -> bool {
        !self.resultats.is_empty()
    }

    fn appliquer_taille(&mut self, q: &QueueHandle<Self>) {
        // Sans série, une demande est en route : elle repassera ici ensuite.
        if self.voulue == Some(self.taille) {
            self.voulue = None;
        }
        let (Some((l, h)), Some(tete)) = (self.voulue, &self.tete) else {
            return;
        };
        let Some(serie) = self.serie.take() else {
            return;
        };
        let configuration = self
            .gestionnaire
            .create_configuration(serie, q, (serie, (l, h)));
        configuration
            .enable_head(tete, q, ())
            .set_custom_mode(l.into(), h.into(), 0);
        configuration.apply();
    }

    /// Une image de cette taille, l'ancienne si elle convient.
    fn image(
        &self,
        ancienne: Option<Image>,
        format: Format,
        largeur: u32,
        hauteur: u32,
        pas: u32,
        q: &QueueHandle<Self>,
    ) -> Result<Image, String> {
        let rvb = match format {
            Format::Xrgb8888 | Format::Argb8888 => false,
            Format::Xbgr8888 | Format::Abgr8888 => true,
            _ => return Err(format!("format d'image inconnu : {format:?}")),
        };
        if pas != largeur * 4 {
            return Err(format!("image de {largeur} points, {pas} octets par ligne"));
        }
        let taille = |n: u32| u16::try_from(n).map_err(|_| format!("écran trop grand : {n}"));
        let (l, h) = (taille(largeur)?, taille(hauteur)?);
        if let Some(i) = ancienne
            && (i.largeur, i.hauteur, i.rvb) == (l, h, rvb)
        {
            return Ok(i);
        }
        let octets = pas * hauteur;
        let fd = memoire(octets as usize).map_err(|e| format!("mémoire d'image : {e}"))?;
        // SAFETY : la mémoire est la nôtre, sa taille ne change plus. Le
        // compositeur y écrit entre la demande et son résultat ; pendant ce
        // temps, l'image est dans `demandes`, que personne ne lit.
        let memoire =
            unsafe { MmapMut::map_mut(&fd) }.map_err(|e| format!("mémoire d'image : {e}"))?;
        let reserve = self.shm.create_pool(fd.as_fd(), octets as i32, q, ());
        let tampon =
            reserve.create_buffer(0, largeur as i32, hauteur as i32, pas as i32, format, q, ());
        reserve.destroy();
        Ok(Image {
            memoire,
            tampon,
            largeur: l,
            hauteur: h,
            rvb,
        })
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, u64> for Etat {
    fn event(
        etat: &mut Self,
        trame: &ZwlrScreencopyFrameV1,
        evenement: zwlr_screencopy_frame_v1::Event,
        numero: &u64,
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        use zwlr_screencopy_frame_v1::Event;
        let Some(rang) = etat.demandes.iter().position(|d| d.numero == *numero) else {
            return;
        };
        match evenement {
            Event::Buffer {
                format: WEnum::Value(format),
                width,
                height,
                stride,
            } => {
                let ancienne = etat.demandes[rang].image.take();
                match etat.image(ancienne, format, width, height, stride, q) {
                    Ok(image) => etat.demandes[rang].image = Some(image),
                    Err(e) => eprintln!("hublot-ecran : {e}"),
                }
            }
            Event::BufferDone => {
                let demande = &etat.demandes[rang];
                match &demande.image {
                    Some(i) if demande.au_changement => trame.copy_with_damage(&i.tampon),
                    Some(i) => trame.copy(&i.tampon),
                    None => {
                        etat.demandes.remove(rang);
                        etat.resultats.push((*numero, None));
                    }
                }
            }
            Event::Ready { .. } => {
                let mut image = etat.demandes.remove(rang).image.take();
                if let Some(i) = &mut image
                    && i.rvb
                {
                    for p in i.memoire.as_chunks_mut::<4>().0 {
                        p.swap(0, 2);
                    }
                }
                etat.resultats.push((*numero, image));
            }
            Event::Failed => {
                etat.demandes.remove(rang);
                etat.resultats.push((*numero, None));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for Etat {
    fn event(
        etat: &mut Self,
        _: &WlOutput,
        evenement: wl_output::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Mode {
            flags: WEnum::Value(sorte),
            width,
            height,
            ..
        } = evenement
            && sorte.contains(wl_output::Mode::Current)
            && let (Ok(l @ 1..), Ok(h @ 1..)) = (u16::try_from(width), u16::try_from(height))
        {
            etat.taille = (l, h);
        }
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Etat {
    fn event(
        etat: &mut Self,
        _: &ZwlrOutputManagerV1,
        evenement: zwlr_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match evenement {
            zwlr_output_manager_v1::Event::Head { head } => etat.tete = Some(head),
            zwlr_output_manager_v1::Event::Done { serial } => {
                etat.serie = Some(serial);
                etat.appliquer_taille(q);
            }
            _ => {}
        }
    }

    event_created_child!(Etat, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for Etat {
    fn event(
        _: &mut Self,
        _: &ZwlrOutputHeadV1,
        _: zwlr_output_head_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(Etat, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputConfigurationV1, (u32, (u16, u16))> for Etat {
    fn event(
        etat: &mut Self,
        configuration: &ZwlrOutputConfigurationV1,
        evenement: zwlr_output_configuration_v1::Event,
        (serie, essayee): &(u32, (u16, u16)),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        configuration.destroy();
        // Une série périmée est suivie d'une autre, qui fera réessayer.
        if let zwlr_output_configuration_v1::Event::Cancelled = evenement {
            return;
        }
        if let zwlr_output_configuration_v1::Event::Failed = evenement {
            eprintln!("hublot-ecran : taille d'écran refusée : {essayee:?}");
        }
        // Une autre taille a pu être demandée entre-temps.
        if etat.voulue == Some(*essayee) {
            etat.voulue = None;
        }
        etat.serie = etat.serie.or(Some(*serie));
        etat.appliquer_taille(q);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Etat {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Etat: ignore WlSeat);
delegate_noop!(Etat: ignore WlShm);
delegate_noop!(Etat: ignore WlShmPool);
delegate_noop!(Etat: ignore WlBuffer);
delegate_noop!(Etat: ignore ZwlrOutputModeV1);
delegate_noop!(Etat: ignore ZwlrOutputConfigurationHeadV1);
delegate_noop!(Etat: ignore ZwlrScreencopyManagerV1);
delegate_noop!(Etat: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(Etat: ignore ZwlrVirtualPointerV1);
delegate_noop!(Etat: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(Etat: ignore ZwpVirtualKeyboardV1);
