//! Le programme contre un vrai labwc et un vrai terminal, sans écran.
//!
//! Il faut `labwc` et `foot` : l'image d'essai du Containerfile les a.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use binome_hublot::messages::{Bouton, Codec, VersBureau, VersPage, Zone};
use binome_hublot::qualite::Qualite;
use binome_hublot::trames::{Decoupeur, encadrer};
use serde_json::{Value, json};

struct Bureau {
    dossier: tempfile::TempDir,
    processus: Vec<Child>,
    ecran: Child,
    socket: UnixStream,
    trames: Decoupeur,
}

impl Drop for Bureau {
    fn drop(&mut self) {
        for p in [&mut self.ecran]
            .into_iter()
            .chain(self.processus.iter_mut().rev())
        {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

fn attendre<T>(quoi: &str, mut essai: impl FnMut() -> Option<T>) -> T {
    let fin = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(t) = essai() {
            return t;
        }
        assert!(Instant::now() < fin, "trop long : {quoi}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn commande(dossier: &Path, programme: &str) -> Command {
    let mut c = Command::new(programme);
    c.env("XDG_RUNTIME_DIR", dossier)
        .env("HOME", dossier)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_RENDERER", "pixman")
        .env("WAYLAND_DISPLAY", "wayland-0")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

impl Bureau {
    fn ouvrir() -> Self {
        Self::a_la_taille(Some("1024x768"))
    }

    fn a_la_taille(taille: Option<&str>) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        let d = dossier.path();
        let mut labwc = commande(d, "labwc");
        labwc.env_remove("WAYLAND_DISPLAY");
        let labwc = labwc.spawn().expect("labwc manque");
        attendre("labwc", || d.join("wayland-0").exists().then_some(()));
        let ecoute = UnixListener::bind(d.join("hublot")).unwrap();
        let ecran = commande(d, env!("CARGO_BIN_EXE_hublot-ecran"))
            .env("HUBLOT_SOCKET", d.join("hublot"))
            .envs(taille.map(|t| ("HUBLOT_TAILLE", t)))
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let (socket, _) = ecoute.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        Self {
            dossier,
            processus: vec![labwc],
            ecran,
            socket,
            trames: Decoupeur::new(),
        }
    }

    /// Un terminal en plein écran, qui lance `script`.
    fn terminal(&mut self, script: &str) {
        let pret = self.fichier("pret");
        let script = format!("touch {}; {script}", pret.display());
        let foot = commande(self.dossier.path(), "foot")
            .args([
                "--fullscreen",
                "-o",
                "scrollback.multiplier=1",
                "sh",
                "-c",
                &script,
            ])
            .env("LANG", "C.UTF-8")
            .spawn()
            .expect("foot manque");
        self.processus.push(foot);
        attendre("foot", || pret.exists().then_some(()));
        // Le temps que sa fenêtre prenne le clavier.
        std::thread::sleep(Duration::from_millis(500));
    }

    fn fichier(&self, nom: &str) -> PathBuf {
        self.dossier.path().join(nom)
    }

    fn envoyer(&mut self, message: &VersBureau) {
        self.socket
            .write_all(&encadrer(&message.en_octets()))
            .unwrap();
    }

    fn regarder(&mut self, codecs: &[Codec]) {
        self.envoyer(&VersBureau::Regarder {
            codecs: codecs.to_vec(),
            qualite: Qualite::Auto,
        });
    }

    /// Le message suivant, s'il arrive avant 50 ms. Comme une page, dit
    /// aussitôt les images reçues : sans cela, plus rien n'arriverait.
    fn suivant(&mut self) -> Option<VersPage> {
        loop {
            if let Some(t) = self.trames.suivant().unwrap() {
                let message = VersPage::lire(&t).unwrap();
                if let VersPage::Image { numero, .. } = message {
                    self.envoyer(&VersBureau::Recu {
                        numero,
                        octets: t.len() as u64,
                        ms: 250,
                    });
                }
                return Some(message);
            }
            let mut tampon = [0; 65536];
            match self.socket.read(&mut tampon) {
                Ok(0) => panic!("socket fermée"),
                Ok(n) => self.trames.ajouter(&tampon[..n]),
                Err(_) => return None,
            }
        }
    }

    fn jusqu_a<T>(&mut self, quoi: &str, mut voulu: impl FnMut(VersPage) -> Option<T>) -> T {
        attendre(quoi, || self.suivant().and_then(&mut voulu))
    }

    /// Lit tout pendant `ms`, et compte les images.
    fn images_pendant(&mut self, ms: u64) -> usize {
        let fin = Instant::now() + Duration::from_millis(ms);
        let mut images = 0;
        while Instant::now() < fin {
            images += usize::from(matches!(self.suivant(), Some(VersPage::Image { .. })));
        }
        images
    }

    fn reponse(&mut self, voulu: u32) -> Option<String> {
        self.jusqu_a("réponse", |m| match m {
            VersPage::Reponse { id, erreur } if id == voulu => Some(erreur),
            _ => None,
        })
    }

    fn gestes(&mut self, id: u32, gestes: Value) -> Option<String> {
        self.envoyer(&VersBureau::Gestes { id, gestes });
        self.reponse(id)
    }

    /// Une capture : largeur, hauteur, et les points RVB.
    fn capture(&mut self, id: u32, zone: Option<Zone>) -> (u32, u32, Vec<u8>) {
        self.capture_reduite(id, zone, None)
    }

    fn capture_reduite(
        &mut self,
        id: u32,
        zone: Option<Zone>,
        cote: Option<u32>,
    ) -> (u32, u32, Vec<u8>) {
        self.envoyer(&VersBureau::Capture { id, zone, cote });
        let png = self.jusqu_a("capture", |m| match m {
            VersPage::Capture { id: i, png } if i == id => Some(png),
            _ => None,
        });
        let mut lecteur = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut points = vec![0; lecteur.output_buffer_size().unwrap()];
        let info = lecteur.next_frame(&mut points).unwrap();
        (info.width, info.height, points)
    }

    fn contenu(&self, nom: &str, voulu: &str) {
        let chemin = self.fichier(nom);
        let mut lu = String::new();
        let fin = Instant::now() + Duration::from_secs(10);
        while lu != voulu && Instant::now() < fin {
            lu = std::fs::read_to_string(&chemin).unwrap_or_default();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(lu, voulu);
    }
}

#[test]
fn rien_ne_part_sans_personne_puis_une_image_cle_puis_le_repos() {
    let mut b = Bureau::ouvrir();
    assert_eq!(b.images_pendant(500), 0);

    b.regarder(&[Codec::H264, Codec::Jpeg]);
    b.jusqu_a("état", |m| {
        (m == VersPage::Etat {
            largeur: 1024,
            hauteur: 768,
            codec: Codec::H264,
            images: 30,
            debit: 6000,
        })
        .then_some(())
    });
    let (cle, octets) = b.jusqu_a("image", |m| match m {
        VersPage::Image {
            codec: Codec::H264,
            cle,
            largeur: 1024,
            hauteur: 768,
            haut: 0,
            bande: 768,
            octets,
            ..
        } => Some((cle, octets)),
        _ => None,
    });
    assert!(cle);
    assert_eq!(octets[..5], [0, 0, 0, 1, 0x67], "commence par le SPS");

    // Le renvoi net, puis plus rien.
    assert!(b.images_pendant(1500) <= 3);
    assert_eq!(b.images_pendant(1000), 0);

    b.envoyer(&VersBureau::Cle);
    let cle = b.jusqu_a("clé demandée", |m| match m {
        VersPage::Image { cle, .. } => Some(cle),
        _ => None,
    });
    assert!(cle, "au repos aussi");

    b.envoyer(&VersBureau::Arreter);
    b.images_pendant(300);
    b.envoyer(&VersBureau::Souris { x: 500.0, y: 400.0 });
    assert_eq!(b.images_pendant(500), 0);
}

#[test]
fn en_jpeg_seules_les_bandes_changees_partent() {
    let mut b = Bureau::ouvrir();
    b.regarder(&[Codec::Jpeg]);
    let mut hauts = Vec::new();
    b.jusqu_a("tout l'écran", |m| {
        if let VersPage::Image {
            codec,
            haut,
            bande,
            octets,
            ..
        } = m
        {
            assert_eq!(codec, Codec::Jpeg);
            assert_eq!(octets[..2], [0xff, 0xd8]);
            hauts.push((haut, bande));
        }
        (hauts.len() == 12).then_some(())
    });
    assert_eq!(hauts, (0..12).map(|n| (n * 64, 64)).collect::<Vec<_>>());
    b.images_pendant(1000);

    b.envoyer(&VersBureau::Souris { x: 500.0, y: 200.0 });
    b.images_pendant(1000);
    b.envoyer(&VersBureau::Souris { x: 520.0, y: 200.0 });
    let n = b.images_pendant(1000);
    assert!((1..=4).contains(&n), "{n} bandes pour un pointeur");
}

#[test]
fn tape_un_texte_avec_accents_et_des_raccourcis() {
    let mut b = Bureau::ouvrir();
    let recu = b.fichier("recu");
    b.terminal(&format!(
        "cat > {}; echo fin >> {0}; sleep 60",
        recu.display()
    ));
    let texte = "Été à 10 € : {\"a\": [1, 2]} ~ œuvre, 日本 ; A_b";
    assert_eq!(
        b.gestes(
            1,
            json!([
                { "action": "type", "text": texte },
                { "action": "key", "text": "Return" },
                { "action": "key", "text": "ctrl+d" },
            ])
        ),
        None
    );
    b.contenu("recu", &format!("{texte}\nfin\n"));
}

#[test]
fn les_touches_et_le_texte_de_la_page_arrivent_dans_l_ordre() {
    let mut b = Bureau::ouvrir();
    let recu = b.fichier("recu");
    b.terminal(&format!("cat > {}; sleep 60", recu.display()));
    let touche = |code: &str, bas| VersBureau::Touche {
        code: code.into(),
        bas,
    };
    b.envoyer(&touche("ShiftLeft", true));
    b.envoyer(&touche("KeyA", true));
    b.envoyer(&touche("KeyA", false));
    b.envoyer(&VersBureau::Texte {
        texte: "bé".into()
    });
    b.envoyer(&touche("KeyC", true));
    b.envoyer(&touche("KeyC", false));
    b.envoyer(&touche("ShiftLeft", false));
    b.envoyer(&touche("Inconnue", true));
    b.envoyer(&touche("Enter", true));
    b.envoyer(&touche("Enter", false));
    b.contenu("recu", "AbéC\n");
}

#[test]
fn la_souris_et_la_molette_arrivent_ou_il_faut() {
    let mut b = Bureau::ouvrir();
    let recu = b.fichier("recu");
    // Suivi de la souris en cellules (1006) ; la première est en 1;1.
    b.terminal(&format!(
        "stty raw -echo; printf '\\033[?1000h\\033[?1006h'; cat > {}",
        recu.display()
    ));
    b.envoyer(&VersBureau::Souris { x: 3.0, y: 3.0 });
    for bas in [true, false] {
        b.envoyer(&VersBureau::Bouton {
            bouton: Bouton::Droit,
            bas,
        });
    }
    b.envoyer(&VersBureau::Molette { dx: 0.0, dy: 1.0 });
    let attendu = "\x1b[<2;1;1M\x1b[<2;1;1m\x1b[<65;1;1M";
    b.contenu("recu", attendu);
    assert_eq!(
        b.gestes(1, json!([{ "action": "left_click", "coordinate": [3, 3] }])),
        None
    );
    b.contenu("recu", &format!("{attendu}\x1b[<0;1;1M\x1b[<0;1;1m"));
}

#[test]
fn les_gestes_faux_et_les_messages_illisibles_repondent_sans_rien_casser() {
    let mut b = Bureau::ouvrir();
    assert!(
        b.gestes(
            4,
            json!([{ "action": "left_click", "coordinate": [5000, 3] }])
        )
        .is_some()
    );
    let mut faux = vec![16];
    faux.extend(br#"{"t":"danser","id":9}"#);
    b.socket.write_all(&encadrer(&faux)).unwrap();
    b.socket.write_all(&encadrer(&[1, 2, 3])).unwrap();
    assert!(b.reponse(9).is_some());
    assert_eq!(
        b.gestes(5, json!([{ "action": "wait", "duration": 0.1 }])),
        None
    );
}

#[test]
fn capture_l_ecran_ou_une_partie() {
    let mut b = Bureau::ouvrir();
    let (l, h, avant) = b.capture(1, None);
    assert_eq!((l, h), (1024, 768));
    b.terminal("sleep 60");
    let zone = |x, y, largeur, hauteur| {
        Some(Zone {
            x,
            y,
            largeur,
            hauteur,
        })
    };
    let (_, _, apres) = b.capture(2, None);
    assert_ne!(avant, apres);
    let (l, h, partie) = b.capture(3, zone(100, 50, 40, 20));
    assert_eq!((l, h), (40, 20));
    let debut = (50 * 1024 + 100) * 3;
    assert_eq!(partie[..120], apres[debut..debut + 120]);
    // Ce qui dépasse est coupé ; hors de l'écran, c'est une erreur.
    let (l, h, _) = b.capture(4, zone(1000, 760, 500, 500));
    assert_eq!((l, h), (24, 8));
    b.envoyer(&VersBureau::Capture {
        id: 5,
        zone: zone(1024, 0, 10, 10),
        cote: None,
    });
    assert!(b.reponse(5).is_some());
    // Réduite de moitié : la moyenne de quatre points.
    let (l, h, petite) = b.capture_reduite(6, None, Some(512));
    assert_eq!((l, h), (512, 384));
    let point = |x: usize, y: usize| u32::from(apres[(y * 1024 + x) * 3]);
    for (x, y) in [(50, 25), (511, 383), (3, 4)] {
        let (a, b) = (2 * x, 2 * y);
        let somme = point(a, b) + point(a + 1, b) + point(a, b + 1) + point(a + 1, b + 1);
        assert_eq!(u32::from(petite[(y * 512 + x) * 3]), somme / 4);
    }
}

/// Sinon le moteur donnerait à un agent des points d'un écran qui va changer.
#[test]
fn ne_dit_sa_taille_qu_une_fois_reglee() {
    let mut b = Bureau::a_la_taille(None);
    let fin = Instant::now() + Duration::from_millis(500);
    while Instant::now() < fin {
        assert_eq!(b.suivant(), None);
    }
    b.envoyer(&VersBureau::Taille {
        largeur: 1280,
        hauteur: 800,
    });
    let vu = b.jusqu_a("taille", Some);
    let VersPage::Etat {
        largeur, hauteur, ..
    } = vu
    else {
        panic!("{vu:?}");
    };
    assert_eq!((largeur, hauteur), (1280, 800));
}

#[test]
fn dit_sa_taille_meme_si_personne_ne_regarde() {
    let mut b = Bureau::ouvrir();
    let taille = |b: &mut Bureau| {
        b.jusqu_a("taille", |m| match m {
            VersPage::Etat {
                largeur, hauteur, ..
            } => Some((largeur, hauteur)),
            _ => None,
        })
    };
    assert_eq!(taille(&mut b), (1024, 768));
    b.envoyer(&VersBureau::Taille {
        largeur: 640,
        hauteur: 480,
    });
    assert_eq!(taille(&mut b), (640, 480));
    let (l, h, _) = b.capture(1, None);
    assert_eq!((l, h), (640, 480));
}

#[test]
fn lance_une_commande_sans_l_attendre() {
    let mut b = Bureau::ouvrir();
    let fait = b.fichier("fait");
    b.envoyer(&VersBureau::Lancer {
        id: 1,
        commande: format!("sleep 0.5; echo oui > {}; sleep 60", fait.display()),
    });
    assert_eq!(b.reponse(1), None);
    assert!(!fait.exists());
    b.contenu("fait", "oui\n");
}

#[test]
fn la_main_qui_change_arrete_les_gestes_et_relache_tout() {
    let mut b = Bureau::ouvrir();
    let recu = b.fichier("recu");
    b.terminal(&format!("cat > {}; sleep 60", recu.display()));
    b.envoyer(&VersBureau::Touche {
        code: "ShiftLeft".into(),
        bas: true,
    });
    for (id, texte) in [(1, "jamais"), (2, "non plus")] {
        b.envoyer(&VersBureau::Gestes {
            id,
            gestes: json!([
                { "action": "wait", "duration": 5 },
                { "action": "type", "text": texte },
            ]),
        });
    }
    b.images_pendant(200);
    b.envoyer(&VersBureau::Relacher);
    for id in [1, 2] {
        assert!(b.reponse(id).unwrap().contains("la main a changé"));
    }
    assert_eq!(
        b.gestes(
            3,
            json!([{ "action": "key", "text": "a" }, { "action": "key", "text": "Return" }])
        ),
        None
    );
    b.contenu("recu", "a\n");
}

#[test]
fn attend_une_page_muette_puis_repart_d_une_image_cle() {
    let mut b = Bureau::ouvrir();
    b.regarder(&[Codec::H264]);
    // Personne ne lit : la page ne dit rien, le bureau bouge.
    let mut dernier = Vec::new();
    let mut lire = |b: &mut Bureau, ms| {
        let fin = Instant::now() + Duration::from_millis(ms);
        let mut images = 0;
        while Instant::now() < fin {
            let mut tampon = [0; 65536];
            if let Ok(n) = b.socket.read(&mut tampon) {
                b.trames.ajouter(&tampon[..n]);
            }
            while let Some(t) = b.trames.suivant().unwrap() {
                if let VersPage::Image { numero, cle, .. } = VersPage::lire(&t).unwrap() {
                    dernier.push((numero, cle));
                    images += 1;
                }
            }
        }
        images
    };
    assert!(lire(&mut b, 2500) >= 1);
    b.envoyer(&VersBureau::Souris { x: 100.0, y: 100.0 });
    assert_eq!(lire(&mut b, 300), 0);
    let numero = dernier.last().unwrap().0;
    b.envoyer(&VersBureau::Recu {
        numero,
        octets: 1000,
        ms: 250,
    });
    let (suivant, cle) = b.jusqu_a("la reprise", |m| match m {
        VersPage::Image { numero, cle, .. } => Some((numero, cle)),
        _ => None,
    });
    assert_eq!((suivant, cle), (numero + 1, true));
}

#[test]
fn change_de_taille_et_repart_d_une_image_cle() {
    let mut b = Bureau::ouvrir();
    b.regarder(&[Codec::H264]);
    b.images_pendant(500);
    b.envoyer(&VersBureau::Taille {
        largeur: 1281,
        hauteur: 800,
    });
    b.jusqu_a("nouvel état", |m| {
        matches!(
            m,
            VersPage::Etat {
                largeur: 1280,
                hauteur: 800,
                ..
            }
        )
        .then_some(())
    });
    let cle = b.jusqu_a("image à la taille", |m| match m {
        VersPage::Image {
            cle,
            largeur: 1280,
            hauteur: 800,
            ..
        } => Some(cle),
        _ => None,
    });
    assert!(cle);
    assert_eq!(b.capture(1, None).0, 1280);
}

#[test]
fn arreter_relache_ce_qui_est_tenu() {
    let mut b = Bureau::ouvrir();
    let recu = b.fichier("recu");
    b.terminal(&format!("cat > {}; sleep 60", recu.display()));
    b.envoyer(&VersBureau::Touche {
        code: "ShiftLeft".into(),
        bas: true,
    });
    b.envoyer(&VersBureau::Arreter);
    b.envoyer(&VersBureau::Touche {
        code: "KeyA".into(),
        bas: true,
    });
    b.envoyer(&VersBureau::Touche {
        code: "KeyA".into(),
        bas: false,
    });
    b.gestes(1, json!([{ "action": "key", "text": "Return" }]));
    b.contenu("recu", "a\n");
}

#[test]
fn finit_quand_la_socket_se_ferme() {
    let mut b = Bureau::ouvrir();
    b.socket.shutdown(std::net::Shutdown::Both).unwrap();
    let etat = attendre("la fin", || b.ecran.try_wait().unwrap());
    assert!(etat.success());
}
