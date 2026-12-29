//! La vraie commande `binome connecter`, face à un vrai moteur : ce PC
//! s'inscrit, revient sans rien redemander, et apprend qu'on l'a retiré.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

const JETON: &str = "interface";

/// Un programme qui s'arrête avec le test, et ce qu'il écrit.
struct Lance {
    enfant: Child,
    lignes: Receiver<String>,
}

impl Drop for Lance {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

impl Lance {
    fn nouveau(commande: &mut Command) -> Self {
        let mut enfant = commande
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (dire, lignes) = channel();
        let sorties: [Box<dyn std::io::Read + Send>; 2] = [
            Box::new(enfant.stdout.take().unwrap()),
            Box::new(enfant.stderr.take().unwrap()),
        ];
        for s in sorties {
            let dire = dire.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(s).lines().map_while(Result::ok) {
                    let _ = dire.send(l);
                }
            });
        }
        Self { enfant, lignes }
    }

    /// Attend une ligne qui contient `mot`.
    fn attendre(&self, mot: &str) -> String {
        let mut vues = Vec::new();
        while let Ok(l) = self.lignes.recv_timeout(Duration::from_secs(60)) {
            if l.contains(mot) {
                return l;
            }
            vues.push(l);
        }
        panic!("« {mot} » attendu, vu : {vues:#?}");
    }

    fn terminer(&mut self) -> ExitStatus {
        let pid = self.enfant.id().to_string();
        Command::new("kill").arg(pid).status().unwrap();
        self.enfant.wait().unwrap()
    }
}

/// Un faux programme.
fn outil(dossier: &Path, nom: &str, script: &str) {
    let ou = dossier.join(nom);
    std::fs::write(&ou, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(ou, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Ce que répond un Podman sans administrateur.
fn info(version: &str) -> Value {
    let plages = json!([{ "size": 1 }, { "size": 65536 }]);
    json!({
        "version": { "Version": version },
        "host": {
            "cgroupVersion": "v2", "cgroupManager": "systemd",
            "cgroupControllers": ["cpu", "memory"], "security": { "rootless": true },
            "idMappings": { "uidmap": plages, "gidmap": plages },
        },
    })
}

struct Serveur {
    moteur: Lance,
    port: u64,
    dossier: tempfile::TempDir,
}

impl Serveur {
    async fn nouveau() -> Self {
        Self::avec(&["--no-agents"]).await
    }

    /// Un moteur dont l'accès est ouvert par un faux Tailscale. Son dossier
    /// personnel est `chez-lui`.
    async fn avec(options: &[&str]) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        outil(
            dossier.path(),
            "tailscale",
            "[ \"$1\" != status ] || echo '{\"BackendState\":\"Running\",\"Self\":{\"DNSName\":\"pc.exemple.ts.net.\"}}'",
        );
        // Le harness et le moteur du serveur, où rien ne doit tourner.
        outil(dossier.path(), "claude", "");
        // Sans lui, demander ses modèles au harness le téléchargerait en entier.
        outil(dossier.path(), "npx", "exit 1");
        outil(dossier.path(), "podman", AU_SERVEUR);
        let chemins = format!(
            "{}:{}",
            dossier.path().display(),
            std::env::var("PATH").unwrap()
        );
        let data = dossier.path().join("projets");
        let moteur = Lance::nouveau(
            Command::new(env!("CARGO_BIN_EXE_binome"))
                .env("BINOME_DATA", &data)
                .env("BINOME_TROUSSEAU", "memoire")
                .env("PATH", chemins)
                .env("LC_ALL", "fr_FR.UTF-8")
                .env("HOME", dossier.path().join("chez-lui"))
                .args(["--port", "0", "--no-open", "--token", JETON])
                .args(options),
        );
        moteur.attendre("Binome est prêt");
        let annonce = std::fs::read(data.join(".moteur.json")).unwrap();
        let annonce: Value = serde_json::from_slice(&annonce).unwrap();
        let s = Self {
            moteur,
            port: annonce["port"].as_u64().unwrap(),
            dossier,
        };
        let voulu =
            json!({ "actif": true, "mode": "tailscale", "nom": "pc.exemple.ts.net", "apercus": 0 });
        let etat = s.api("PUT", "acces", voulu).await;
        assert_eq!(etat["erreur"], Value::Null, "{etat}");
        s
    }

    async fn api(&self, methode: &str, chemin: &str, corps: Value) -> Value {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .request(
                methode.parse().unwrap(),
                format!("http://127.0.0.1:{}/api/{chemin}", self.port),
            )
            .header("x-binome-token", JETON)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let texte = r.text().await.unwrap();
        serde_json::from_str(&texte).unwrap_or(json!(texte))
    }

    /// L'invitation, avec l'adresse que ce test peut joindre.
    async fn invitation(&self) -> String {
        let c = self.api("POST", "machines/code", json!({})).await;
        let (_, secret) = c["invitation"].as_str().unwrap().split_once('#').unwrap();
        format!("http://127.0.0.1:{}#{secret}", self.port)
    }

    async fn machines(&self) -> Vec<Value> {
        let l = self.api("GET", "machines", json!(null)).await;
        l["machines"].as_array().unwrap().clone()
    }

    /// Cette machine, une fois reliée : le PC le dit un peu avant que le
    /// serveur ne l'ait noté.
    async fn reliee(&self, rang: usize) -> Value {
        attendre("la machine reliée", async || {
            self.machines().await[rang]["reliee"] == true
        })
        .await;
        self.machines().await[rang].clone()
    }
}

fn connecter(maison: &Path, args: &[&str]) -> Lance {
    Lance::nouveau(
        Command::new(env!("CARGO_BIN_EXE_binome"))
            .arg("connecter")
            .args(args)
            .env("LC_ALL", "fr_FR.UTF-8")
            .env("HOME", maison),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn un_pc_se_relie_revient_et_apprend_son_retrait() {
    let mut s = Serveur::nouveau().await;
    let maison = s.dossier.path().join("maison");
    let args = ["--nom", "Tour", "--coeurs", "1", "--memoire", "512"];
    let mut pc = connecter(&maison, &[&[&*s.invitation().await], &args[..]].concat());
    pc.attendre("1 cœurs et 512 Mo");
    let m = &s.reliee(0).await;
    assert_eq!((&m["nom"], &m["reliee"]), (&json!("tour"), &json!(true)));
    let offert = json!({ "coeurs": 1, "memoireMo": 512 });
    assert_eq!(m["moyens"], offert);

    // Arrêté proprement, il est vu parti sans attendre un signe de vie manqué
    // (45 s).
    assert!(pc.terminer().success());
    pc.attendre("n'est plus relié");
    let depuis = std::time::Instant::now();
    while s.machines().await[0]["reliee"] != false {
        assert!(depuis.elapsed() < Duration::from_secs(10), "toujours relié");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Il revient sans invitation, avec les mêmes limites.
    let mut pc = connecter(&maison, &[]);
    pc.attendre("1 cœurs et 512 Mo");
    assert_eq!(s.reliee(0).await["moyens"], offert);

    // Une invitation déjà prise ne lui fait pas perdre son inscription.
    let prise = s.invitation().await;
    let autre = s.dossier.path().join("autre");
    connecter(&autre, &[&prise]).attendre("Relié");
    let mut refuse = connecter(&maison, &[&prise]);
    refuse.attendre("Le serveur a refusé ce PC");
    assert_eq!(refuse.enfant.wait().unwrap().code(), Some(78));
    pc.terminer();
    let mut pc = connecter(&maison, &[]);
    pc.attendre("Relié");
    // Sans --nom, le PC a donné le sien.
    let hote = rustix::system::uname().nodename().to_str().unwrap()[..1].to_lowercase();
    let nom = s.machines().await[1]["nom"].as_str().unwrap().to_owned();
    assert!(nom.starts_with(&hote), "{nom}");

    let id = m["id"].as_str().unwrap();
    s.api("DELETE", &format!("machines/{id}"), json!(null))
        .await;
    pc.attendre("a été retiré du serveur");
    // Le relancer n'y changerait rien : systemd le comprend à ce code.
    assert_eq!(pc.enfant.wait().unwrap().code(), Some(78));

    // Un serveur qui s'arrête le dit, sans se faire attendre.
    let pc = connecter(&maison, &[&s.invitation().await]);
    pc.attendre("Relié");
    let debut = std::time::Instant::now();
    assert!(s.moteur.terminer().success());
    pc.attendre("Serveur non joint");
    assert!(debut.elapsed() < Duration::from_secs(10));
}

/// L'installation d'un worker l'inscrit, puis confie la suite à un service.
#[tokio::test(flavor = "multi_thread")]
async fn un_worker_s_inscrit_puis_travaille_sans_rien_demander() {
    let s = Serveur::nouveau().await;
    let maison = s.dossier.path().join("maison");
    let invitation = s.invitation().await;
    let mut inscrit = connecter(&maison, &[&invitation, "--worker", "--nom", "ferme"]);
    inscrit.attendre("Inscrit");
    assert!(inscrit.enfant.wait().unwrap().success());
    let m = &s.machines().await[0];
    let vu = ["nom", "worker", "reliee"].map(|c| m[c].clone());
    assert_eq!(vu, [json!("ferme"), json!(true), json!(false)]);

    let service = connecter(&maison, &[]);
    service.attendre("tous les projets");
    s.reliee(0).await;
    // Ce que fait systemd avant d'éteindre la machine.
    connecter(&maison, &["--eteindre"]).attendre("Tu peux éteindre ce PC");
    let suite: Vec<String> = service.lignes.iter().collect();
    assert!(suite.iter().any(|l| l.contains("n'est plus relié")));
    assert!(!suite.iter().any(|l| l.contains("Relié à")), "{suite:#?}");

    // Le choix de l'humain passe avant, et une autre inscription le garde.
    for args in [&["--projets", "p1"][..], &[]] {
        let invitation = s.invitation().await;
        let args = [&[&*invitation, "--worker"], args].concat();
        assert!(connecter(&maison, &args).enfant.wait().unwrap().success());
        connecter(&maison, &[]).attendre("conteneurs de : p1.");
    }
    // C'est toujours la même machine ; retirée du serveur, une neuve.
    let id = s.machines().await[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(s.machines().await.len(), 1);
    s.api("DELETE", &format!("machines/{id}"), json!(null))
        .await;
    let args = [&*s.invitation().await, "--worker"];
    assert!(connecter(&maison, &args).enfant.wait().unwrap().success());
    let retrouvees = s.machines().await;
    assert_eq!(retrouvees.len(), 1);
    assert_ne!(retrouvees[0]["id"], *id);

    // Un code usé, ou un serveur absent, ne laisse pas l'installation attendre.
    let ailleurs = s.dossier.path().join("ailleurs");
    let mut refuse = connecter(&ailleurs, &[&invitation, "--worker"]);
    assert_eq!(refuse.enfant.wait().unwrap().code(), Some(78));
    let (_, secret) = invitation.split_once('#').unwrap();
    let absent = format!("http://127.0.0.1:1#{secret}");
    let mut absent = connecter(&maison, &[&absent, "--worker"]);
    absent.attendre("n'a pas répondu");
    assert_eq!(absent.enfant.wait().unwrap().code(), Some(1));
    connecter(&maison, &[]).attendre("Relié");
}

/// La session systemd du PC : elle lance vraiment la commande du service.
const SYSTEMCTL: &str = r#"d=$(dirname "$0")
echo "$*" >> "$d/systemctl.journal"
[ "$1" = --user ] || exit 9
u=$HOME/.config/systemd/user/binome-connecteur.service
cle() { sed -n "s/^$1=-\{0,1\}//p" "$u" | sed "s#%h#$HOME#g"; }
vit() { [ -s "$d/pid" ] && kill -0 "$(cat "$d/pid")" 2>/dev/null; }
arreter() { vit || return 0; $(cle ExecStop) > "$d/arret"; kill "$(cat "$d/pid")" 2>/dev/null; while vit; do sleep 0.05; done; }
lancer() { nohup $(cle ExecStart) > "$d/service.log" 2>&1 < /dev/null & echo $! > "$d/pid"; }
case "$2" in
show-environment) [ ! -e "$d/sans-session" ] ;;
is-active) vit ;;
start) lancer ;;
stop) arreter ;;
restart) arreter; lancer ;;
disable) arreter; rm -f "$d/actif" ;;
enable) touch "$d/actif" ;;
show) cat "$d/pid" ;;
esac"#;

/// Un PC sans Binome, avec une session systemd et Podman.
struct Pc {
    outils: std::path::PathBuf,
    maison: std::path::PathBuf,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = self.systemctl("stop");
    }
}

impl Pc {
    fn nouveau(dossier: &Path) -> Self {
        let outils = dossier.join("outils-pc");
        std::fs::create_dir(&outils).unwrap();
        outil(&outils, "systemctl", SYSTEMCTL);
        for nom in ["newuidmap", "newgidmap", "pasta"] {
            outil(&outils, nom, "");
        }
        let pc = Self {
            outils,
            maison: dossier.join("maison-pc"),
        };
        std::fs::create_dir(&pc.maison).unwrap();
        pc.podman("5.4.2");
        pc
    }

    fn podman(&self, version: &str) {
        let info = info(version);
        outil(
            &self.outils,
            "podman",
            &format!("[ \"$1\" != info ] || echo '{info}'"),
        );
    }

    fn commande(&self, programme: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(programme);
        // Rien de ce PC-ci : il peut avoir ou non son propre Podman.
        let chemins = format!("{}:/usr/bin:/bin", self.outils.display());
        c.args(args)
            .env("LC_ALL", "fr_FR.UTF-8")
            .env("HOME", &self.maison)
            .env("PATH", chemins)
            .stdin(Stdio::null());
        c
    }

    fn systemctl(&self, mot: &str) -> ExitStatus {
        let args = ["--user", mot, "binome-connecteur"];
        let mut c = self.commande(&self.outils.join("systemctl"), &args);
        c.status().unwrap()
    }

    /// Le programme téléchargé, lancé : sa réussite, et tout ce qu'il dit.
    fn installer(&self, args: &[&str]) -> (bool, String) {
        let ici = self.maison.join("binome-pc");
        std::fs::copy(env!("CARGO_BIN_EXE_binome"), &ici).unwrap();
        let args = [&["connecter", "--installer"], args].concat();
        fini(&mut self.commande(&ici, &args))
    }

    fn chez(&self, reste: &str) -> std::path::PathBuf {
        self.maison.join("Binome/connecteur").join(reste)
    }

    fn unite(&self) -> std::path::PathBuf {
        let nom = ".config/systemd/user/binome-connecteur.service";
        self.maison.join(nom)
    }
}

fn fini(c: &mut Command) -> (bool, String) {
    let o = c.output().unwrap();
    let dit = [o.stdout, o.stderr].concat();
    (
        o.status.success(),
        String::from_utf8_lossy(&dit).into_owned(),
    )
}

/// Une seule commande relie ce PC, le garde relié, le met à jour, puis défait
/// tout sauf les copies des projets.
#[tokio::test(flavor = "multi_thread")]
async fn un_pc_s_installe_se_met_a_jour_et_se_retire() {
    let s = Serveur::nouveau().await;
    let pc = Pc::nouveau(s.dossier.path());
    let options = ["--nom", "Tour", "--projets", "p1"];
    let premiere = s.invitation().await;
    let args = [&[&*premiere], &options[..]].concat();
    let (bien, dit) = pc.installer(&args);
    assert!(bien, "{dit}");
    assert!(dit.contains("à chaque ouverture"), "{dit}");
    let m = &s.reliee(0).await;
    let vu = ["nom", "worker", "reliee"].map(|c| m[c].clone());
    assert_eq!(vu, [json!("tour"), json!(false), json!(true)]);
    assert!(pc.outils.join("actif").exists());
    let lien = pc.maison.join(".local/bin/binome");
    assert_eq!(std::fs::read_link(&lien).unwrap(), pc.chez("binome"));
    // Le programme téléchargé a servi.
    assert!(!pc.maison.join("binome-pc").exists());

    // Une commande neuve le met à jour ; il reste la même machine, avec ses choix.
    std::fs::remove_file(pc.chez("binome")).unwrap();
    std::fs::write(pc.chez("binome"), "vieux").unwrap();
    let (bien, dit) = pc.installer(&[&s.invitation().await]);
    assert!(bien, "{dit}");
    let apres = s.machines().await;
    assert_eq!((apres.len(), &apres[0]["id"]), (1, &m["id"]));
    s.reliee(0).await;
    let log = std::fs::read_to_string(pc.outils.join("service.log")).unwrap();
    assert!(log.contains("conteneurs de : p1."), "{log}");
    assert!(std::fs::metadata(pc.chez("binome")).unwrap().len() > 5);
    // Sans invitation aussi, avec un autre choix.
    let (bien, dit) = pc.installer(&["--projets", "aucun"]);
    assert!(bien, "{dit}");
    let log = std::fs::read_to_string(pc.outils.join("service.log")).unwrap();
    assert!(log.contains("aucun conteneur"), "{log}");

    // Une invitation qui ne vaut rien ne l'arrête pas.
    let (_, secret) = premiere.split_once('#').unwrap();
    let absent = format!("http://127.0.0.1:1#{secret}");
    let journal = pc.outils.join("systemctl.journal");
    std::fs::write(&journal, "").unwrap();
    let (bien, dit) = pc.installer(&[&absent]);
    assert!(!bien && dit.contains("n'a pas répondu"), "{dit}");
    let ordres = std::fs::read_to_string(&journal).unwrap();
    let suite = "--user is-active binome-connecteur\n--user stop binome-connecteur\n--user start binome-connecteur\n";
    assert!(ordres.ends_with(suite), "{ordres}");
    attendre("le PC de retour", async || {
        s.machines().await[0]["reliee"] == true
    })
    .await;

    std::fs::create_dir_all(pc.chez("projets/p1/dossier")).unwrap();
    std::fs::create_dir_all(pc.chez("foyers/p1")).unwrap();
    let (bien, dit) = fini(&mut pc.commande(&pc.chez("binome"), &["connecter", "--retirer"]));
    assert!(bien && dit.contains("copies des projets"), "{dit}");
    attendre("le PC parti", async || {
        s.machines().await[0]["reliee"] == false
    })
    .await;
    assert!(!pc.outils.join("actif").exists() && !pc.unite().exists());
    assert!(std::fs::symlink_metadata(&lien).is_err());
    let reste: Vec<_> = std::fs::read_dir(pc.chez("")).unwrap().collect();
    assert_eq!(reste.len(), 1, "{reste:?}");
    assert!(pc.chez("projets/p1/dossier").exists());
}

/// Un nouveau programme qui ne tient pas rend la place à l'ancien.
#[tokio::test(flavor = "multi_thread")]
async fn une_mise_a_jour_ratee_rend_l_ancien_programme() {
    let s = Serveur::nouveau().await;
    let pc = Pc::nouveau(s.dossier.path());
    // Une autre commande à ce nom reste en place.
    let sien = pc.maison.join(".local/bin/binome");
    std::fs::create_dir_all(sien.parent().unwrap()).unwrap();
    std::fs::write(&sien, "le sien").unwrap();

    // Un serveur absent ne lance pas un service qui ne tournait pas.
    let invitation = s.invitation().await;
    let (_, secret) = invitation.split_once('#').unwrap();
    assert!(!pc.installer(&[&format!("http://127.0.0.1:1#{secret}")]).0);
    let journal = pc.outils.join("systemctl.journal");
    let ordres = std::fs::read_to_string(journal).unwrap();
    assert!(!ordres.contains("start"), "{ordres}");

    // Lancé sans la marque, le programme meurt aussitôt.
    let lancer = "case \"$2\" in start|restart) grep -q MARQUE \"$HOME/Binome/connecteur/binome\" || { echo 999999999 > \"$(dirname \"$0\")/pid\"; exit 0; } ;; esac";
    outil(&pc.outils, "systemctl", &format!("{lancer}\n{SYSTEMCTL}"));
    let (bien, dit) = pc.installer(&[&invitation]);
    assert!(!bien && dit.contains("journalctl --user"), "{dit}");
    assert!(!dit.contains("l'ancienne"), "{dit}");
    assert!(!pc.outils.join("actif").exists());

    outil(
        &pc.chez(""),
        "binome",
        "# MARQUE\n[ \"$2\" = --eteindre ] || exec sleep 60",
    );
    let (bien, dit) = pc.installer(&[]);
    assert!(!bien && dit.contains("l'ancienne est revenue"), "{dit}");
    let revenu = std::fs::read_to_string(pc.chez("binome")).unwrap();
    assert!(revenu.contains("MARQUE"));
    assert!(pc.systemctl("is-active").success());

    let (bien, _) = fini(&mut pc.commande(
        Path::new(env!("CARGO_BIN_EXE_binome")),
        &["connecter", "--retirer"],
    ));
    assert!(bien);
    assert_eq!(std::fs::read_to_string(&sien).unwrap(), "le sien");
}

/// Un PC qui ne convient pas est refusé avant tout changement, avec le remède.
#[test]
fn un_pc_qui_ne_convient_pas_le_dit_sans_rien_changer() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::nouveau(d.path());
    let refus = |voulu: &str| {
        let (bien, dit) = pc.installer(&["https://a.b#c"]);
        assert!(!bien && dit.contains(voulu), "{voulu} : {dit}");
        assert!(!pc.maison.join("Binome").exists());
    };
    let marque = pc.outils.join("sans-session");
    std::fs::write(&marque, "").unwrap();
    refus("systemd");
    std::fs::remove_file(marque).unwrap();

    pc.podman("4.9.3");
    refus("Ubuntu 25.04");
    outil(&pc.outils, "podman", "echo cassé >&2");
    refus("ne répond pas : cassé");

    // Rien ne s'installe sans un oui, et sudo peut échouer.
    if Path::new("/usr/bin/pasta").exists() || Path::new("/usr/local/bin/pasta").exists() {
        return;
    }
    pc.podman("5.4.2");
    std::fs::remove_file(pc.outils.join("pasta")).unwrap();
    outil(
        &pc.outils,
        "sudo",
        "echo \"$*\" >> \"$0.journal\"; . \"$(dirname \"$0\")/fait\"",
    );
    std::fs::write(pc.outils.join("fait"), "exit 1").unwrap();
    refus("Il manque à ce PC : pasta.");
    let journal = pc.outils.join("sudo.journal");
    assert!(!journal.exists());
    let repondre = |mot: &str| {
        let reponse = pc.maison.join("reponse");
        std::fs::write(&reponse, mot).unwrap();
        let mut c = pc.commande(
            Path::new(env!("CARGO_BIN_EXE_binome")),
            &["connecter", "--installer", "https://a.b#c"],
        );
        c.stdin(std::fs::File::open(reponse).unwrap());
        fini(&mut c).1
    };
    assert!(repondre("non\n").contains("Installe ce qui manque"));
    assert!(!journal.exists());
    assert!(repondre("Oui\n").contains("Installe ce qui manque"));
    let lance = std::fs::read_to_string(&journal).unwrap();
    assert!(lance.starts_with("bash ") && lance.ends_with("dependances.sh --pc\n"));
    std::fs::write(pc.outils.join("fait"), "exit 0").unwrap();
    assert!(repondre("o\n").contains("Il manque toujours : pasta."));
    let poser = "d=$(dirname \"$0\"); cp \"$d/newuidmap\" \"$d/pasta\"";
    std::fs::write(pc.outils.join("fait"), poser).unwrap();
    assert!(repondre("o\n").contains("invitation illisible"));
}

#[test]
fn une_mauvaise_commande_dit_quoi_faire() {
    let d = tempfile::tempdir().unwrap();
    for (args, dit) in [
        (&[][..], "aucun serveur"),
        (&["https://a.b"], "invitation illisible"),
        (&["--nom", "x"], "INVITATION"),
        (&["--worker"], "INVITATION"),
        (&["--coeurs", "0"], "--coeurs"),
    ] {
        let mut c = connecter(d.path(), args);
        c.attendre(dit);
        assert!(!c.enfant.wait().unwrap().success());
    }
}

/// Un PC ne lance des conteneurs que pour les projets choisis, et avec un moteur.
#[tokio::test(flavor = "multi_thread")]
async fn les_projets_acceptes_se_disent_et_demandent_un_moteur() {
    let s = Serveur::nouveau().await;
    let maison = s.dossier.path().join("maison");
    let vide = s.dossier.path().join("vide");
    std::fs::create_dir(&vide).unwrap();
    let avec = |ou: &Path, args: &[&str]| {
        Lance::nouveau(
            Command::new(env!("CARGO_BIN_EXE_binome"))
                .arg("connecter")
                .args(args)
                .env("LC_ALL", "fr_FR.UTF-8")
                .env("HOME", &maison)
                .env("PATH", ou),
        )
    };
    let invitation = s.invitation().await;
    let mut pc = avec(&vide, &[&invitation]);
    pc.attendre("--projets");
    pc.terminer();
    // Le faux moteur n'est pas appelé tant que rien n'est demandé.
    let outils = s.dossier.path().join("outils");
    std::fs::create_dir(&outils).unwrap();
    std::fs::write(outils.join("podman"), "#!/bin/sh\n").unwrap();
    let droits = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(outils.join("podman"), droits).unwrap();
    let mut pc = avec(&outils, &["--projets", "p1,p2"]);
    pc.attendre("conteneurs de : p1, p2.");
    assert!(pc.terminer().success());
    let mut refuse = avec(&vide, &["--projets", "a/b"]);
    refuse.attendre("identifiant d'un projet");
    assert!(!refuse.enfant.wait().unwrap().success());
}

/// La commande que le serveur lance à la place d'un conteneur.
#[tokio::test(flavor = "multi_thread")]
async fn conteneur_distant_relaie_puis_s_arrete_sur_demande() {
    use binome_distant::Trame;
    use std::io::Write;

    let d = tempfile::tempdir().unwrap();
    let socket = d.path().join("s");
    let ecoute = tokio::net::UnixListener::bind(&socket).unwrap();
    let mut commande = Command::new(env!("CARGO_BIN_EXE_binome"));
    commande
        .arg("conteneur-distant")
        .arg(&socket)
        .args(["CLE", "ABSENTE"])
        .env("CLE", "motus")
        .env_remove("ABSENTE")
        .stdin(Stdio::piped());
    let mut c = Lance::nouveau(&mut commande);
    let (mut s, _) = ecoute.accept().await.unwrap();
    let Some(Trame::Secrets(secrets)) = Trame::lire(&mut s).await.unwrap() else {
        panic!("les secrets d'abord");
    };
    assert_eq!(
        serde_json::to_value(secrets).unwrap(),
        json!({ "CLE": "motus" })
    );
    // Son entrée reste ouverte : elle finit quand même avec le conteneur.
    let mut entree = c.enfant.stdin.take().unwrap();
    entree.write_all(b"coucou").unwrap();
    let recu = Trame::lire(&mut s).await.unwrap();
    assert_eq!(recu, Some(Trame::Entree(b"coucou".to_vec())));
    Trame::Sortie(b"oui\n".to_vec())
        .ecrire(&mut s)
        .await
        .unwrap();
    Trame::Fin(42).ecrire(&mut s).await.unwrap();
    c.attendre("oui");
    assert_eq!(c.enfant.wait().unwrap().code(), Some(42));

    let mut commande = Command::new(env!("CARGO_BIN_EXE_binome"));
    let mut c = Lance::nouveau(
        commande
            .args(["conteneur-distant", "--arreter"])
            .arg(&socket),
    );
    let (mut s, _) = ecoute.accept().await.unwrap();
    assert_eq!(Trame::lire(&mut s).await.unwrap(), Some(Trame::Arret));
    drop(s);
    assert!(c.enfant.wait().unwrap().success());
}

/// Le moteur du PC : il lance « dedans » sur place, avec les vrais dossiers.
const DEHORS: &str = r#"d=$(dirname "$0")
case "$1" in
info) cat "$d/info" ;;
image) grep -qx "$3" "$d/images" ;;
build) echo "$3" >> "$d/images" ;;
save) echo "$2" ;;
run)
  # Les autres rangent la réserve d'images, sans projet.
  case "$*" in *--name\ binome-maitre-distant-*) ;; *) exit 0 ;; esac
  for a in "$@"; do case "$a" in
    *:/projet|*:/projet:*) echo "${a%%:/projet*}" > "$d/projet" ;;
    *:/dossiers/foyers|*:/dossiers/foyers:*) echo "${a%%:/dossiers/*}" > "$d/foyers" ;;
  esac; done ;;
exec)
  shift
  while [ "$1" != binome-maitre ]; do shift; done
  case "$2" in
  geler) [ ! -e "$d/gel-casse" ] || { echo "un programme résiste" >&2; exit 1; }
    kill -STOP "$(cat "$d/pid")"; exit ;;
  degeler) kill -CONT "$(cat "$d/pid")"; exit ;;
  esac
  shift 2
  PATH="$d/dedans:$PATH" exec "$@" ;;
esac"#;

/// Le Podman du conteneur de projet.
const DEDANS: &str = r#"d=$(dirname "$0")/..
case "$1" in
image) grep -qx "$3" "$d/chargees" ;;
load) cat >> "$d/chargees" ;;
# Un vrai moteur prend son temps ; rien ne doit repartir d'ici là.
rm) sleep 0.2; kill -9 "$(cat "$d/pid")" ;;
run)
  echo "$*" >> "$d/lances"
  echo $$ > "$d/pid"
  while [ "$1" != binome-relais ]; do shift; done
  export HOME="$(cat "$d/foyers")/claude-code"
  cd "$(cat "$d/projet")" && exec "$2" ;;
esac"#;

/// Le moteur du serveur : il note tout, et sait lancer le même agent.
const AU_SERVEUR: &str = r#"d=$(dirname "$0")
echo "$*" >> "$0.journal"
[ "$1" = run ] || exit 0
for a in "$@"; do case "$a" in *:/projet|*:/projet:*) p=${a%%:/projet*} ;; esac; done
export HOME="$d/chez-lui"
cd "$p" && exec "$d/outils/dedans/claude-agent-acp""#;

/// L'agent : il dit ce qu'il voit de son dossier et de sa connexion, puis y
/// ajoute une ligne.
const AGENT: &str = r#"while read -r l; do
  id=$(echo "$l" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  dire() { echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$1}"; }
  case "$l" in
  *'"initialize"'*) dire '{"protocolVersion":1,"agentCapabilities":{}}' ;;
  *'"session/new"'*) dire '{"sessionId":"s1"}' ;;
  *'"session/prompt"'*)
    # Un tour qui ne finit pas de lui-même, sauf à sa reprise.
    case "$l" in
    *"premier essai"*) echo repris >> travail.txt ;;
    *longtemps*) i=0; while [ "$i" -lt 6000 ]; do i=$((i + 1)); echo "$i" >> compte.txt; sleep 0.01; done ;;
    esac
    vu="$(cat lisez.txt) $(cat "$HOME/.claude/CLAUDE.md") $(tr -d '"' < "$HOME/.claude/.credentials.json")"
    echo fait >> travail.txt
    echo "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s1\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"$vu\"}}}}"
    dire '{"stopReason":"end_turn"}' ;;
  *) [ -z "$id" ] || dire '{}' ;;
  esac
done"#;

/// Les messages d'un projet.
struct Fil(
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
);

impl Fil {
    async fn ouvrir(s: &Serveur, projet: &str) -> Self {
        let url = format!(
            "ws://127.0.0.1:{}/ws/projects/{projet}?token={JETON}",
            s.port
        );
        let mut fil = Self(tokio_tungstenite::connect_async(url).await.unwrap().0);
        fil.envoyer(
            json!({ "type": "hello", "actor": { "id": "m", "name": "m", "kind": "human" } }),
        )
        .await;
        fil
    }

    async fn envoyer(&mut self, v: Value) {
        use futures_util::SinkExt;
        self.0.send(v.to_string().into()).await.unwrap();
    }

    async fn dire(&mut self, texte: &str) {
        self.envoyer(json!({ "type": "say", "channel": "fil", "text": texte }))
            .await;
    }

    /// La première trame qui convient.
    async fn attendre(&mut self, quoi: &str, voulue: impl Fn(&Value) -> bool) -> Value {
        use futures_util::StreamExt;
        let mut vues = Vec::new();
        let delai = tokio::time::Instant::now() + Duration::from_secs(30);
        while let Ok(Some(m)) = tokio::time::timeout_at(delai, self.0.next()).await {
            let Ok(texte) = m.unwrap().into_text() else {
                continue;
            };
            let v: Value = serde_json::from_str(&texte).unwrap_or_default();
            if voulue(&v) {
                return v;
            }
            vues.push(v);
        }
        panic!("{quoi} attendu, vu : {vues:#?}");
    }

    async fn reponse(&mut self) -> String {
        let finie = |v: &Value| {
            v["type"] == "message"
                && v["message"]["authorKind"] == "agent"
                && v["message"]["status"] == "done"
        };
        let v = self.attendre("une réponse", finie).await;
        v["message"]["text"].as_str().unwrap().into()
    }
}

/// Un serveur, un PC relié qui accepte tout, et un projet avec un agent.
struct Monde {
    s: Serveur,
    outils: std::path::PathBuf,
    maison: std::path::PathBuf,
    chemins: String,
    projet: String,
    /// Le dossier du projet au serveur.
    ici: std::path::PathBuf,
}

impl Monde {
    /// `machine` : où travaille l'agent.
    async fn nouveau(machine: &str) -> (Self, Lance) {
        let s = Serveur::avec(&[]).await;
        let chez_lui = s.dossier.path().join("chez-lui/.claude");
        std::fs::create_dir_all(&chez_lui).unwrap();
        std::fs::write(chez_lui.join("CLAUDE.md"), "sois bref").unwrap();
        let compte = json!({
            "claudeAiOauth": { "accessToken": "court", "refreshToken": "long", "expiresAt": 99_999_999_999_999_u64 },
            "mcpOAuth": { "x": "long" },
        });
        std::fs::write(chez_lui.join(".credentials.json"), compte.to_string()).unwrap();

        let outils = s.dossier.path().join("outils");
        std::fs::create_dir_all(outils.join("dedans")).unwrap();
        outil(&outils, "podman", DEHORS);
        outil(&outils.join("dedans"), "podman", DEDANS);
        outil(&outils.join("dedans"), "claude-agent-acp", AGENT);
        std::fs::write(outils.join("info"), info("5.4.2").to_string()).unwrap();
        let maison = s.dossier.path().join("maison");
        let chemins = format!("{}:{}", outils.display(), std::env::var("PATH").unwrap());
        let invitation = s.invitation().await;
        let mut m = Monde {
            s,
            outils,
            maison,
            chemins,
            projet: String::new(),
            ici: "".into(),
        };
        let pc = m.relier(&[
            &invitation,
            "--nom",
            "Tour",
            "--memoire",
            "2000",
            "--projets",
            "tous",
        ]);
        pc.attendre("tous les projets");

        let projet =
            m.s.api("POST", "projects", json!({ "name": "Essai" }))
                .await;
        let id = projet["id"].as_str().unwrap().to_owned();
        let agent =
            json!({ "id": "a1", "name": "Ada", "harness": "claude-code", "machine": machine });
        m.s.api(
            "PUT",
            &format!("projects/{id}/settings"),
            json!({ "agents": [agent] }),
        )
        .await;
        m.ici =
            m.s.dossier
                .path()
                .join("projets")
                .join(&id)
                .join("espace-agents");
        std::fs::create_dir_all(&m.ici).unwrap();
        std::fs::write(m.ici.join("lisez.txt"), "un").unwrap();

        m.projet = id;
        (m, pc)
    }

    fn relier(&self, args: &[&str]) -> Lance {
        Lance::nouveau(
            Command::new(env!("CARGO_BIN_EXE_binome"))
                .arg("connecter")
                .args(args)
                .env("LC_ALL", "fr_FR.UTF-8")
                .env("HOME", &self.maison)
                .env("PATH", &self.chemins),
        )
    }

    /// Un fichier du projet, au serveur.
    fn lu(&self, nom: &str) -> String {
        std::fs::read_to_string(self.ici.join(nom)).unwrap_or_default()
    }

    /// Le miroir du projet, sur le PC.
    fn miroir(&self) -> std::path::PathBuf {
        let projets = self.maison.join("Binome/connecteur/projets");
        projets.join(&self.projet).join("dossier")
    }

    fn la_bas(&self, nom: &str) -> String {
        std::fs::read_to_string(self.miroir().join(nom)).unwrap_or_default()
    }

    /// Attend que l'agent écrive sur le PC, dans un tour sans fin.
    async fn au_travail(&self) {
        let avant = self.la_bas("compte.txt").len();
        attendre("l'agent au travail sur le PC", async || {
            self.la_bas("compte.txt").len() > avant + 20
        })
        .await;
    }
}

async fn attendre(quoi: &str, vrai: impl AsyncFn() -> bool) {
    // Large : sur les machines de la CI, douze essais copient et lancent
    // ensemble des programmes de 500 Mo.
    for _ in 0..3000 {
        if vrai().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{quoi} attendu");
}

/// Le serveur et le PC sont deux programmes : l'agent travaille sur le PC, dans
/// un miroir du projet, et son travail revient à chaque tour.
#[tokio::test(flavor = "multi_thread")]
async fn un_agent_travaille_sur_le_pc_et_son_travail_revient() {
    let (m, mut pc) = Monde::nouveau("seulement:tour").await;
    let (s, ici, outils) = (&m.s, &m.ici, &m.outils);
    // Un secret du coffre, recopié dans un fichier au nom banal : il reste ici.
    let secret = json!({ "name": "CLE", "value": "motus-et-bouche" });
    s.api("PUT", "secrets", secret).await;
    std::fs::write(ici.join("notes.txt"), "clé : motus-et-bouche").unwrap();
    let mut fil = Fil::ouvrir(s, &m.projet).await;
    fil.dire("bonjour").await;
    let dit = fil.reponse().await;
    assert!(!m.miroir().join("notes.txt").exists());
    // Le jeton court, et rien d'autre de ce fichier.
    assert!(dit.starts_with("un sois bref {claudeAiOauth:{"), "{dit}");
    assert!(
        dit.contains("accessToken:court") && !dit.contains("long"),
        "{dit}"
    );
    let travail = || std::fs::read_to_string(ici.join("travail.txt")).unwrap_or_default();
    assert_eq!(travail(), "fait\n");
    let lances = std::fs::read_to_string(outils.join("lances")).unwrap();
    assert!(
        lances.contains(" --network none ") && lances.contains(" --memory 1024m "),
        "{lances}"
    );
    // Rien n'a tourné au serveur.
    let journal = std::fs::read_to_string(s.dossier.path().join("podman.journal"));
    assert!(!journal.unwrap_or_default().contains("run "));

    // Changé au serveur entre deux tours : la même session le voit.
    std::fs::write(ici.join("lisez.txt"), "deux").unwrap();
    fil.dire("encore").await;
    assert!(fil.reponse().await.starts_with("deux "));
    assert_eq!(travail(), "fait\nfait\n");

    // Le PC parti, l'agent l'attend ; ce qui restait là-bas revient avec lui.
    assert!(pc.terminer().success());
    std::fs::write(m.miroir().join("oublie.txt"), "là-bas").unwrap();
    fil.dire("et là ?").await;
    let attend = |v: &Value| {
        let detail = v["detail"].as_str().or(v["agent"]["detail"].as_str());
        detail.is_some_and(|d| d.contains("« tour »"))
    };
    fil.attendre("l'attente de la machine", attend).await;
    let pc = m.relier(&[]);
    pc.attendre("Relié");
    assert!(fil.reponse().await.starts_with("deux "));
    assert_eq!(
        std::fs::read_to_string(ici.join("oublie.txt")).unwrap(),
        "là-bas"
    );
}

/// « « tour » s'est éteinte », et le tour reprend ailleurs.
fn parti(v: &Value) -> bool {
    let texte = v["message"]["text"].as_str().unwrap_or_default();
    texte.contains("« tour » s'est éteinte") && texte.contains("reprend ailleurs")
}

/// « J'éteins mon PC », depuis le PC : l'agent, coupé en plein tour, reprend au
/// serveur, et rien de ce qu'il avait écrit ne manque.
#[tokio::test(flavor = "multi_thread")]
async fn eteindre_le_pc_n_attend_pas_l_agent_et_ne_perd_rien() {
    let (m, mut pc) = Monde::nouveau("prefere:tour").await;
    let secret = json!({ "name": "CLE", "value": "motus-et-bouche" });
    m.s.api("PUT", "secrets", secret).await;
    let mut fil = Fil::ouvrir(&m.s, &m.projet).await;
    fil.dire("longtemps").await;
    m.au_travail().await;
    // Un secret du coffre, recopié ici pendant ce temps, ne part pas là-bas.
    std::fs::write(m.ici.join("notes.txt"), "clé : motus-et-bouche").unwrap();
    std::fs::write(m.ici.join("autres.txt"), "rien").unwrap();
    let mut ordre = m.relier(&["--eteindre"]);
    ordre.attendre("Dernier envoi du projet « Essai » (1 sur 1)");
    ordre.attendre("Tu peux éteindre ce PC");
    assert!(ordre.enfant.wait().unwrap().success());
    assert!(pc.enfant.wait().unwrap().success());
    fil.attendre("la reprise", parti).await;
    fil.reponse().await;
    assert_eq!(m.lu("travail.txt"), "repris\nfait\n");
    assert_eq!(
        (m.la_bas("notes.txt"), m.la_bas("autres.txt")),
        ("".into(), "rien".into())
    );
    assert_eq!(m.lu("compte.txt"), m.la_bas("compte.txt"));

    // Plus rien n'écoute.
    let mut ordre = m.relier(&["--eteindre"]);
    ordre.attendre("ne tourne pas");
    assert!(ordre.enfant.wait().unwrap().success());
}

/// Le PC meurt sans prévenir : ce qui manque revient avec lui.
#[tokio::test(flavor = "multi_thread")]
async fn un_pc_mort_en_plein_tour_rend_son_travail_a_son_retour() {
    let (m, mut pc) = Monde::nouveau("prefere:tour").await;
    let mut fil = Fil::ouvrir(&m.s, &m.projet).await;
    fil.dire("longtemps").await;
    m.au_travail().await;
    pc.enfant.kill().unwrap();
    pc.enfant.wait().unwrap();
    let agent = std::fs::read_to_string(m.outils.join("pid")).unwrap();
    Command::new("kill")
        .args(["-9", agent.trim()])
        .status()
        .unwrap();
    fil.attendre("la reprise", parti).await;
    fil.reponse().await;
    let pc = m.relier(&[]);
    pc.attendre("Relié");
    attendre("le travail resté sur le PC", async || {
        m.lu("compte.txt") == m.la_bas("compte.txt")
    })
    .await;
}

/// Un conteneur qui ne se fige pas : l'humain insiste, renonce ou s'en passe.
#[tokio::test(flavor = "multi_thread")]
async fn un_arret_bloque_laisse_choisir() {
    let (m, _pc) = Monde::nouveau("prefere:tour").await;
    let mut fil = Fil::ouvrir(&m.s, &m.projet).await;
    let id = m.s.machines().await[0]["id"].as_str().unwrap().to_owned();
    let route = format!("machines/{id}/arret");
    let voir = async |genre: &str| {
        attendre(genre, async || {
            m.s.machines().await[0]["arret"]["etape"]["genre"] == genre
        })
        .await;
        m.s.machines().await[0]["arret"].clone()
    };
    std::fs::write(m.outils.join("gel-casse"), "").unwrap();
    fil.dire("longtemps").await;
    m.au_travail().await;
    m.s.api("POST", &route, json!({})).await;
    let vu = voir("bloque").await;
    let raison = vu["etape"]["raison"].as_str().unwrap();
    assert!(raison.contains("un programme résiste"), "{vu}");
    assert_eq!(vu["projet"], "Essai");
    let mut ordre = m.relier(&["--eteindre"]);
    ordre.attendre("--forcer");
    assert!(!ordre.enfant.wait().unwrap().success());

    // Renoncer : l'agent n'a rien vu, et continue là-bas.
    m.s.api("DELETE", &route, json!({})).await;
    assert_eq!(m.s.machines().await[0]["arret"], Value::Null);
    m.au_travail().await;

    m.s.api("POST", &route, json!({})).await;
    voir("bloque").await;
    m.s.api("POST", &route, json!({ "forcer": true })).await;
    let vu = voir("pret").await;
    assert_eq!((&vu["faits"], &vu["total"]), (&json!(1), &json!(1)));
    assert_eq!(vu["restes"], json!([]));
    fil.attendre("la reprise", parti).await;
    fil.reponse().await;
    assert_eq!(m.lu("compte.txt"), m.la_bas("compte.txt"));

    // Resté allumé, il peut resservir.
    std::fs::remove_file(m.outils.join("gel-casse")).unwrap();
    m.s.api("DELETE", &route, json!({})).await;
    fil.dire("/vider").await;
    fil.dire("longtemps").await;
    m.au_travail().await;
}
