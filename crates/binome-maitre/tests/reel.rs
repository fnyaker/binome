//! Essai avec un vrai moteur de conteneurs, sans administrateur. Ignoré
//! d'office : la CI n'en a pas. Voir `docs/conteneur-de-projet.md` § Tests.
//!
//! - `BINOME_ESSAI_PODMAN` ou `BINOME_ESSAI_DOCKER` : le programme du moteur ;
//! - `BINOME_ESSAI_VERS` : un second moteur, `podman=…` ou `docker=…`, où le
//!   projet déménage (sinon, il revient sur le premier) ;
//! - `BINOME_ESSAI_ALPINE` : l'image `alpine:3`, enregistrée par `save` ;
//! - `BINOME_ESSAI_DOSSIER` : un dossier que le moteur voit au même endroit.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use binome_maitre::image::{self, Podman};
use binome_maitre::machine::{self, Machine};
use binome_maitre::projet::{self, Filtre, Projet};
use binome_maitre::sous::{self, Montage, Source, SousConteneur, Vie};
use binome_maitre::{Commande, Genre, Moteur};

fn variable(nom: &str) -> Option<String> {
    std::env::var(nom).ok()
}

fn moteur(genre: Genre, programme: String) -> Moteur {
    Moteur::new(genre, programme.into())
}

/// Lance, avec `entree` sur l'entrée : réussite, sortie et erreurs mêlées.
fn essayer(c: Commande, entree: Option<&Path>) -> (bool, String) {
    let entree = match entree {
        Some(chemin) => std::fs::File::open(chemin).unwrap().into(),
        None => Stdio::null(),
    };
    let sortie = Command::new(&c.program)
        .args(&c.args)
        .env("SECRET", "motus")
        .stdin(entree)
        .output()
        .unwrap();
    let texte = [sortie.stdout, sortie.stderr].concat();
    let texte = String::from_utf8_lossy(&texte).trim().to_string();
    println!("{} → {texte}", c.args.join(" "));
    (sortie.status.success(), texte)
}

fn faire(c: Commande) -> String {
    let ligne = c.args.join(" ");
    let (reussi, texte) = essayer(c, None);
    assert!(reussi, "{ligne}\n{texte}");
    texte
}

/// Un programme lancé là où tourne le Podman du conteneur de projet.
fn dedans(moteur: &Moteur, id: &str, programme: &[String]) -> Commande {
    let suite = programme[1..].to_vec();
    projet::interieur(moteur, id).voisin(&programme[0], suite, &[])
}

struct Essai {
    moteur: Moteur,
    machine: Machine,
    projet: Projet,
    seccomp: String,
}

impl Essai {
    fn nouveau(moteur: Moteur, dossier: &Path, id: &str) -> Self {
        let reponse = Command::new(&moteur.path)
            .args(machine::demander(&moteur).args)
            .output()
            .unwrap();
        let reponse = String::from_utf8_lossy(&reponse.stdout).into_owned();
        let machine = machine::lire(moteur.kind, &reponse).unwrap();
        println!("{machine:?}");
        let podman = Podman::pour(machine.cgroups_v2);
        let image = image::etiquette(podman);
        let mut presente = machine::demander(&moteur);
        presente.args = ["image", "inspect", &image].map(String::from).to_vec();
        if !essayer(presente, None).0 {
            let contexte = dossier.join("image");
            std::fs::create_dir_all(&contexte).unwrap();
            image::ecrire(&contexte, podman).unwrap();
            faire(image::construire(&moteur, podman, &contexte));
        }
        let seccomp = dossier.join("seccomp.json");
        std::fs::write(&seccomp, image::SECCOMP).unwrap();
        let projet = Projet {
            id: id.into(),
            image,
            dossier: dossier.join("projet"),
            dossiers: vec![],
            sockets: Some(dossier.join("sockets")),
            filtre: Some(Filtre {
                sous_dossier: "projet".into(),
                relais: vec![],
            }),
            reserve: None,
            cpus: None,
            memoire: machine.limites.then(|| "1g".into()),
            selinux: false,
        };
        projet::verifier(&projet).unwrap();
        Essai {
            moteur,
            machine,
            projet,
            seccomp: seccomp.display().to_string(),
        }
    }

    fn demarrer(&self) {
        faire(projet::lancer(&self.moteur, &self.projet, &self.seccomp));
        faire(sous::preparer(&self.moteur, &self.projet.id));
    }

    fn sous(&self, s: &SousConteneur) -> (bool, String) {
        let c = sous::lancer(&self.moteur, &self.projet.id, s, self.machine.limites);
        essayer(c.unwrap(), None)
    }

    fn effacer(&self) {
        for c in projet::effacer(&self.moteur, &self.projet.id) {
            essayer(c, None);
        }
    }
}

/// Un `sh -c` dans une image toute petite.
fn petit(nom: &str, groupe: Option<&str>, commande: &str) -> SousConteneur {
    SousConteneur {
        groupe: groupe.map(String::from),
        programme: ["sh", "-c", commande].map(String::from).to_vec(),
        ..SousConteneur::nouveau(nom, "docker.io/library/alpine:3")
    }
}

fn monte(source: Source) -> Vec<Montage> {
    vec![Montage {
        source,
        cible: "/m".into(),
        ecriture: true,
    }]
}

#[test]
#[ignore = "demande un vrai moteur de conteneurs"]
fn a_project_lives_in_its_container_and_moves() {
    let premier = match (
        variable("BINOME_ESSAI_PODMAN"),
        variable("BINOME_ESSAI_DOCKER"),
    ) {
        (Some(programme), _) => moteur(Genre::Podman, programme),
        (None, Some(programme)) => moteur(Genre::Docker, programme),
        (None, None) => panic!("BINOME_ESSAI_PODMAN ou BINOME_ESSAI_DOCKER"),
    };
    let second = match variable("BINOME_ESSAI_VERS") {
        Some(vers) => {
            let (genre, programme) = vers.split_once('=').expect("podman=… ou docker=…");
            let genre = if genre == "docker" {
                Genre::Docker
            } else {
                Genre::Podman
            };
            moteur(genre, programme.into())
        }
        None => premier.clone(),
    };
    let alpine = PathBuf::from(variable("BINOME_ESSAI_ALPINE").expect("BINOME_ESSAI_ALPINE"));
    let racine = variable("BINOME_ESSAI_DOSSIER").map_or_else(std::env::temp_dir, PathBuf::from);
    let dossier = tempfile::Builder::new()
        .prefix("binome-maitre-")
        .tempdir_in(racine)
        .unwrap();
    let dossier = dossier.path();
    for (chemin, contenu) in [("a", "humain"), ("src/b", "partie")] {
        let chemin = dossier.join("projet").join(chemin);
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(chemin, contenu).unwrap();
    }
    std::os::unix::fs::symlink("/etc", dossier.join("projet/lien")).unwrap();
    // Le filtre réseau, resté dehors : ici, il se contente de répondre.
    let prise = dossier.join("sockets/projet/proxy.sock");
    std::fs::create_dir_all(prise.parent().unwrap()).unwrap();
    let ecoute = std::os::unix::net::UnixListener::bind(&prise).unwrap();
    std::thread::spawn(move || {
        for client in ecoute.incoming() {
            std::io::Write::write_all(&mut client.unwrap(), b"filtre").unwrap();
        }
    });
    if let Some(proprietaire) = variable("BINOME_ESSAI_UID") {
        // L'essai tourne sous un autre compte que le moteur.
        let ordre = Command::new("chown")
            .args(["-hR", &proprietaire])
            .arg(dossier)
            .status();
        assert!(ordre.unwrap().success());
    }

    let id = format!("essai-{}", std::process::id());
    let mut e = Essai::nouveau(premier, dossier, &id);
    // Une réserve encore vide ne gêne pas les images du projet.
    let neuve = format!("{id}-neuve");
    e.projet.reserve = Some(projet::nom(&neuve));
    e.demarrer();
    let charger = ["podman", "load", "-q"].map(String::from);
    let (charge, dit) = essayer(dedans(&e.moteur, &id, &charger), Some(&alpine));
    assert!(charge, "{dit}");

    let sortir = ["socat", "-T2", "-", "TCP:127.0.0.1:3128"].map(String::from);
    let vu = faire(dedans(&e.moteur, &id, &sortir));
    assert_eq!(vu, "filtre");
    // Un sous-conteneur n'a que son propre dossier de sockets.
    let mut sortie = petit("sortie", None, "ls /run/binome; nc -w1 127.0.0.1 3128");
    sortie.sockets = Some("projet".into());
    assert_eq!(e.sous(&sortie).1, "proxy.sock");

    // Les fichiers du projet, un secret, et rien des autres conteneurs.
    let mut agent = petit(
        "agent",
        None,
        "cat /m/a; echo \" $SECRET\"; echo agent > /m/c; ls /proc | grep -c '^[0-9]*$'; ls /sys/class/net",
    );
    agent.montages = monte(Source::Projet);
    agent.env = vec!["SECRET".into()];
    let (_, vu) = e.sous(&agent);
    let vu: Vec<&str> = vu.split_whitespace().collect();
    assert_eq!(vu[..2], ["humain", "motus"]);
    assert!(vu[2].parse::<u32>().unwrap() < 8, "{vu:?}");
    assert_eq!(vu[3..], ["lo"]);
    let ecrit = dossier.join("projet/c");
    assert_eq!(std::fs::read_to_string(&ecrit).unwrap(), "agent\n");
    let compte = |chemin: &Path| std::os::unix::fs::MetadataExt::uid(&chemin.metadata().unwrap());
    assert_eq!(compte(&ecrit), compte(&dossier.join("projet/a")));

    // Une partie du projet se monte ; un lien qui en sort, non.
    let mut partie = petit("partie", None, "cat /m/b");
    partie.montages = monte(Source::PartieDuProjet("src".into()));
    assert_eq!(e.sous(&partie), (true, "partie".into()));
    partie.programme[2] = "ls /m".into();
    partie.montages = monte(Source::PartieDuProjet("lien".into()));
    let (_, vu) = e.sous(&partie);
    assert!(!vu.contains("passwd"), "{vu}");

    // Deux groupes : on se joint par son nom dans le sien, jamais dans l'autre.
    for groupe in ["un", "deux", "un"] {
        faire(sous::creer_groupe(&e.moteur, &id, groupe).unwrap());
    }
    let mut web = petit(
        "web",
        Some("un"),
        "[ -e /etat ] || { rm /etc/motd; rm -r /etc/apk; mkdir /etc/apk; echo garde > /etat; chown 33:44 /etat; }; \
         exec nc -lk -p 8000 -e cat /etat",
    );
    web.alias = vec!["site".into()];
    web.vie = Vie::Garde;
    web.detache = true;
    assert!(e.sous(&web).0);
    let joindre =
        "for i in 1 2 3 4 5 6 7 8 9 10; do nc -w2 site 8000 </dev/null && break; sleep 0.3; done";
    assert_eq!(e.sous(&petit("ami", Some("un"), joindre)).1, "garde");
    let adresse = "podman container inspect web --format {{range.NetworkSettings.Networks}}{{.IPAddress}}{{end}}";
    let adresse: Vec<String> = adresse.split(' ').map(String::from).collect();
    let adresse = faire(dedans(&e.moteur, &id, &adresse));
    assert!(adresse.starts_with("10."), "{adresse}");
    let par_adresse = format!("nc -w2 {adresse} 8000 </dev/null");
    assert_eq!(e.sous(&petit("ami", Some("un"), &par_adresse)).1, "garde");
    for essai in [par_adresse.as_str(), "nc -w2 site 8000 </dev/null"] {
        let vu = e.sous(&petit("autre", Some("deux"), essai)).1;
        assert!(!vu.contains("garde"), "{vu}");
    }

    if e.machine.limites {
        let mut gourmand = petit(
            "gourmand",
            None,
            "cat /sys/fs/cgroup/memory.max /sys/fs/cgroup/cpu.max; head -c 200m /dev/zero | tail | wc -c",
        );
        gourmand.memoire = Some("64m".into());
        gourmand.cpus = Some("0.5".into());
        let vu = e.sous(&gourmand).1;
        assert!(vu.starts_with("67108864\n50000 100000"), "{vu}");
        assert!(!vu.contains("209715200"), "{vu}");
    }

    // Un autre projet de la machine se sert de ses images, sans les copier.
    let mut voisin = Essai::nouveau(e.moteur.clone(), dossier, &format!("{id}-voisin"));
    voisin.projet.reserve = Some(projet::nom(&id));
    voisin.demarrer();
    let vu = voisin.sous(&petit("ami", None, "echo reserve"));
    assert_eq!(vu, (true, "reserve".into()));
    faire(projet::arreter(&voisin.moteur, &voisin.projet.id));
    voisin.effacer();

    // Une copie pendant que tout tourne est refusée.
    let copie = projet::exporter(&e.moteur, &id, &e.projet.image, &e.seccomp);
    let (reussi, dit) = essayer(copie.clone(), None);
    assert!(!reussi && dit.contains("tourne déjà"), "{dit}");

    faire(projet::arreter(&e.moteur, &id));
    let paquet = dossier.join("paquet.tar");
    let reussi = Command::new(&copie.program)
        .args(&copie.args)
        .stdout(std::fs::File::create(&paquet).unwrap())
        .status()
        .unwrap();
    assert!(reussi.success());
    println!("paquet : {} octets", paquet.metadata().unwrap().len());
    e.effacer();
    for c in projet::effacer(&e.moteur, &neuve) {
        essayer(c, None);
    }

    // Ailleurs, le service repart seul, avec son état et ses propriétaires.
    let arrivee = Essai::nouveau(second, dossier, &id);
    let image = &arrivee.projet.image;
    let poser = projet::importer(&arrivee.moteur, &id, image, &arrivee.seccomp);
    let (reussi, dit) = essayer(poser.clone(), Some(&paquet));
    assert!(reussi, "{dit}");
    let (reussi, dit) = essayer(poser, Some(&paquet));
    assert!(!reussi && dit.contains("n'est pas vide"), "{dit}");
    arrivee.demarrer();
    assert_eq!(arrivee.sous(&petit("ami", Some("un"), joindre)).1, "garde");
    let voir = [
        "podman",
        "exec",
        "web",
        "sh",
        "-c",
        "stat -c %u:%g /etat; ls -A /etc/apk | wc -l; [ ! -e /etc/motd ]",
    ];
    let vu = faire(dedans(&arrivee.moteur, &id, &voir.map(String::from)));
    assert!(vu.starts_with("33:44"), "{vu}");
    // Ce qui était effacé l'est resté : `/etc/apk` est vide.
    let effaces = vu.lines().find(|l| l.trim().parse::<u32>().is_ok());
    assert_eq!(effaces.map(str::trim), Some("0"), "{vu}");
    faire(sous::arreter(&arrivee.moteur, &id, "web").unwrap());
    faire(sous::retirer_groupe(&arrivee.moteur, &id, "un").unwrap());
    let reste = faire(sous::lister(&arrivee.moteur, &id));
    assert!(!reste.contains("\"web\""), "{reste}");
    arrivee.effacer();
}
