//! Les sous-conteneurs d'un projet et leurs réseaux privés, par le Podman du
//! conteneur de projet.

use std::collections::BTreeMap;

use binome_agents::container::SOCKET_MOUNT;
use binome_machines::{Demande, Reseau, Vie as Duree};
use serde::{Deserialize, Serialize};

use crate::projet::{DOSSIER, DOSSIERS, Erreur, interieur};
use crate::{Commande, Moteur, mots, nom_valable};

/// L'étiquette d'un sous-conteneur : son groupe.
pub const GROUPE: &str = "fr.binome.groupe";
/// Le volume qui mène au dossier du projet : on en monte une partie sans suivre
/// un lien qui en sort.
const VOLUME_PROJET: &str = "binome-projet";

/// Ce qu'un sous-conteneur devient à son arrêt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Vie {
    /// Il disparaît (un agent, une recette).
    Ephemere,
    /// Il garde son état et repart avec le conteneur de projet (un service).
    Garde,
}

/// Ce qui est monté dans un sous-conteneur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// Le dossier du projet entier.
    Projet,
    /// Une partie, par son chemin dans le projet. Un agent peut remplacer un
    /// dossier par un lien à tout moment : elle passe par un volume, d'où Podman
    /// ne laisse pas sortir (voir [`preparer`]).
    PartieDuProjet(String),
    /// Un dossier confié au projet, monté sur `/dossiers/<nom>` ; ou une partie,
    /// `<nom>/<chemin>`, d'un dossier où seul Binome écrit : elle se monte en
    /// suivant les liens.
    Dossier(String),
    /// Un sous-dossier des sockets de Binome.
    Sockets(String),
    /// Un volume du projet, créé au besoin.
    Volume(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Montage {
    pub source: Source,
    pub cible: String,
    pub ecriture: bool,
}

/// Un sous-conteneur à lancer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SousConteneur {
    pub nom: String,
    pub image: String,
    /// Le groupe dont il partage le réseau privé. Absent : aucun réseau.
    pub groupe: Option<String>,
    /// D'autres noms où ceux de son groupe le joignent.
    pub alias: Vec<String>,
    /// Son sous-dossier des sockets du filtre réseau, monté sur `/run/binome` :
    /// sa seule sortie, avec le programme `binome-relais` de son image.
    pub sockets: Option<String>,
    pub montages: Vec<Montage>,
    /// `NOM=valeur`, ou `NOM` seul : un secret, dont la valeur est prise dans
    /// l'environnement de la commande.
    pub env: Vec<String>,
    pub dossier_de_travail: Option<String>,
    pub utilisateur: Option<String>,
    /// Vide : le programme de l'image.
    pub programme: Vec<String>,
    pub vie: Vie,
    /// Rend la main tout de suite ; sinon, la commande dure autant que lui et
    /// relaie son entrée et sa sortie.
    pub detache: bool,
    pub cpus: Option<String>,
    pub memoire: Option<String>,
    /// Aucun droit d'administrateur, système en lecture seule sauf `/tmp`, en
    /// mémoire.
    #[serde(default)]
    pub sans_droits: bool,
}

/// Ce que `sans_droits` ajoute, avec Podman comme avec Docker.
pub const SANS_DROITS: [&str; 9] = [
    "--cap-drop",
    "ALL",
    "--security-opt",
    "no-new-privileges",
    "--read-only",
    "--tmpfs",
    "/tmp:rw,nosuid,nodev,size=256m",
    "--pids-limit",
    "512",
];

impl SousConteneur {
    pub fn nouveau(nom: &str, image: &str) -> Self {
        SousConteneur {
            nom: nom.into(),
            image: image.into(),
            groupe: None,
            alias: vec![],
            sockets: None,
            montages: vec![],
            env: vec![],
            dossier_de_travail: None,
            utilisateur: None,
            programme: vec![],
            vie: Vie::Ephemere,
            detache: false,
            cpus: None,
            memoire: None,
            sans_droits: false,
        }
    }

    /// Celui d'une demande, une fois sa machine choisie. Le reste (groupe,
    /// montages, variables) se complète ensuite.
    ///
    /// Le conteneur de projet n'a pas de réseau : « filtré » et « illimité »
    /// passent tous deux par le filtre de Binome, dans le sous-dossier de
    /// sockets `nom` ; c'est lui qui laisse tout passer dans le second cas.
    pub fn pour(nom: &str, demande: &Demande) -> Self {
        let maximum = demande.maximum;
        SousConteneur {
            sockets: (demande.reseau != Reseau::Aucun).then(|| nom.into()),
            programme: demande.commande.clone(),
            vie: match demande.vie {
                Duree::Tour | Duree::Vue => Vie::Ephemere,
                Duree::Ouverte | Duree::Toujours => Vie::Garde,
            },
            detache: demande.vie != Duree::Tour,
            cpus: maximum.coeurs.map(|c| f64::from(c).to_string()),
            memoire: maximum.memoire_mo.map(|m| format!("{m}m")),
            ..SousConteneur::nouveau(nom, &demande.image)
        }
    }

    /// Ce qui empêche de le lancer, ou `Ok`.
    fn verifier(&self) -> Result<(), Erreur> {
        let montes = self.montages.iter().filter_map(|m| match &m.source {
            Source::Sockets(nom) | Source::Volume(nom) => Some(nom),
            Source::Projet | Source::PartieDuProjet(_) | Source::Dossier(_) => None,
        });
        let mauvais = std::iter::once(&self.nom)
            .chain(&self.groupe)
            .chain(&self.alias)
            .chain(&self.sockets)
            .chain(montes)
            .find(|n| !nom_valable(n));
        if let Some(nom) = mauvais {
            return Err(Erreur::Nom(nom.clone()));
        }
        // Une image ne peut pas passer pour une option.
        if !self.image.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            return Err(Erreur::Nom(self.image.clone()));
        }
        for m in &self.montages {
            // `,` et `:` séparent les parties d'un montage.
            if !m.cible.starts_with('/') || m.cible.contains([',', ':', '"']) {
                return Err(Erreur::Chemin(m.cible.clone().into()));
            }
            if let Source::PartieDuProjet(chemin) | Source::Dossier(chemin) = &m.source
                && (!partie_valable(chemin) || chemin.contains(':'))
            {
                return Err(Erreur::Chemin(chemin.clone().into()));
            }
        }
        Ok(())
    }
}

/// Un chemin qui reste dans son dossier, sans rien qui se lise comme une option.
fn partie_valable(chemin: &str) -> bool {
    !chemin.contains([',', '"'])
        && chemin
            .split('/')
            .all(|partie| !partie.is_empty() && partie != "." && partie != "..")
}

impl Source {
    /// Son chemin dans le conteneur de projet ; un volume n'en a pas.
    pub fn chemin(&self) -> Option<String> {
        match self {
            Source::Projet => Some(DOSSIER.into()),
            Source::PartieDuProjet(chemin) => Some(format!("{DOSSIER}/{chemin}")),
            Source::Dossier(nom) => Some(format!("{DOSSIERS}/{nom}")),
            Source::Sockets(nom) => Some(format!("{SOCKET_MOUNT}/{nom}")),
            Source::Volume(_) => None,
        }
    }
}

fn montage(m: &Montage) -> [String; 2] {
    let cible = &m.cible;
    let source = match &m.source {
        Source::PartieDuProjet(chemin) => {
            let droit = if m.ecriture { "" } else { ",ro=true" };
            return mots([
                "--mount",
                &format!("type=volume,src={VOLUME_PROJET},dst={cible},subpath={chemin}{droit}"),
            ]);
        }
        Source::Volume(nom) => format!("v-{nom}"),
        autre => autre.chemin().unwrap_or_default(),
    };
    let droit = if m.ecriture { "" } else { ":ro" };
    mots(["-v", &format!("{source}:{cible}{droit}")])
}

/// Le réseau privé d'un groupe.
fn reseau(groupe: &str) -> String {
    format!("g-{groupe}")
}

/// Une commande du Podman du conteneur de projet.
fn podman<const N: usize>(moteur: &Moteur, projet: &str, args: [&str; N]) -> Commande {
    interieur(moteur, projet).commande(mots(args).to_vec())
}

/// À lancer une fois quand le conteneur de projet a démarré, avant tout montage
/// d'une [`Source::PartieDuProjet`]. Sans effet si c'est déjà fait.
pub fn preparer(moteur: &Moteur, projet: &str) -> Commande {
    let appareil = format!("device={DOSSIER}");
    podman(
        moteur,
        projet,
        [
            "volume",
            "create",
            "--ignore",
            "-o",
            "type=none",
            "-o",
            "o=bind",
            "-o",
            &appareil,
            VOLUME_PROJET,
        ],
    )
}

/// Crée le réseau privé d'un groupe : ses conteneurs s'y joignent par leur nom ;
/// il ne mène ni à Internet, ni à un autre groupe. Sans effet s'il existe.
pub fn creer_groupe(moteur: &Moteur, projet: &str, groupe: &str) -> Result<Commande, Erreur> {
    if !nom_valable(groupe) {
        return Err(Erreur::Nom(groupe.into()));
    }
    Ok(podman(
        moteur,
        projet,
        [
            "network",
            "create",
            "--ignore",
            "--internal",
            &reseau(groupe),
        ],
    ))
}

/// Retire le réseau d'un groupe et les sous-conteneurs qui s'y trouvent.
pub fn retirer_groupe(moteur: &Moteur, projet: &str, groupe: &str) -> Result<Commande, Erreur> {
    if !nom_valable(groupe) {
        return Err(Erreur::Nom(groupe.into()));
    }
    Ok(podman(
        moteur,
        projet,
        ["network", "rm", "--force", &reseau(groupe)],
    ))
}

/// Lance un sous-conteneur. `limites` : le conteneur de projet peut limiter
/// chacun ([`crate::machine::Machine::limites`]) ; sinon, seule la limite du
/// projet entier s'applique.
pub fn lancer(
    moteur: &Moteur,
    projet: &str,
    sous: &SousConteneur,
    limites: bool,
) -> Result<Commande, Erreur> {
    let args = arguments(sous, limites)?;
    Ok(interieur(moteur, projet).voisin("podman", args, &secrets(sous)))
}

/// Les variables données par leur seul nom.
fn secrets(sous: &SousConteneur) -> Vec<&str> {
    let noms = sous.env.iter().map(String::as_str);
    noms.filter(|v| !v.contains('=')).collect()
}

/// Le préfixe des secrets de [`lancer_avec`], hors du sous-conteneur.
const SECRET: &str = "BINOME_SECRET_";
/// Rend leur nom aux secrets, puis lance Podman. Arguments : les noms, `--`,
/// ceux de Podman.
const NOMMER: &str = r#"while [ "$1" != -- ]; do eval "export $1=\"\$BINOME_SECRET_$1\""; shift; done; shift; exec podman "$@""#;

/// Comme [`lancer`], avec les secrets d'un sous-conteneur demandé par une autre
/// machine. C'est elle qui choisit leurs noms : le moteur d'ici, qui tourne hors
/// de tout conteneur, ne les voit que sous un nom à Binome. Sinon,
/// `DOCKER_HOST` ou `LD_PRELOAD` changerait ce qu'il fait.
pub fn lancer_avec(
    moteur: &Moteur,
    projet: &str,
    sous: &SousConteneur,
    valeurs: &BTreeMap<String, String>,
    limites: bool,
) -> Result<Commande, Erreur> {
    let args = arguments(sous, limites)?;
    let noms = secrets(sous);
    let connu = |n: &&&str| variable_valable(n) && valeurs.contains_key(**n);
    if let Some(nom) = noms.iter().find(|n| !connu(n)) {
        return Err(Erreur::Nom(nom.to_string()));
    }
    if noms.is_empty() {
        return Ok(interieur(moteur, projet).voisin("podman", args, &[]));
    }
    let passes: Vec<String> = noms.iter().map(|n| format!("{SECRET}{n}")).collect();
    let mut suite = mots(["-c", NOMMER, "binome"]).to_vec();
    suite.extend(noms.iter().map(|n| n.to_string()));
    suite.push("--".into());
    suite.extend(args);
    let passes: Vec<&str> = passes.iter().map(String::as_str).collect();
    let mut commande = interieur(moteur, projet).voisin("sh", suite, &passes);
    let valeur = |n: &&str| (format!("{SECRET}{n}"), valeurs[*n].clone());
    commande.env = noms.iter().map(valeur).collect();
    Ok(commande)
}

/// Un nom de variable que le shell lit tel quel.
fn variable_valable(nom: &str) -> bool {
    nom.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && nom.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Les arguments de Podman.
fn arguments(sous: &SousConteneur, limites: bool) -> Result<Vec<String>, Erreur> {
    sous.verifier()?;
    let mut args = mots(["run", "--init", "--name", &sous.nom]).to_vec();
    args.push(if sous.detache { "-d" } else { "-i" }.into());
    if sous.vie == Vie::Ephemere {
        args.push("--rm".into());
    }
    if sous.sans_droits {
        args.extend(mots(SANS_DROITS));
    }
    match &sous.groupe {
        Some(groupe) => {
            args.extend(mots(["--network", &reseau(groupe), "--label"]));
            args.push(format!("{GROUPE}={groupe}"));
            for alias in &sous.alias {
                args.extend(mots(["--network-alias", alias]));
            }
        }
        None => args.extend(mots(["--network", "none"])),
    }
    if limites {
        if let Some(cpus) = &sous.cpus {
            args.extend(mots(["--cpus", cpus]));
        }
        if let Some(memoire) = &sous.memoire {
            args.extend(mots(["--memory", memoire]));
        }
    }
    if let Some(sockets) = &sous.sockets {
        args.push("-v".into());
        args.push(format!("{SOCKET_MOUNT}/{sockets}:{SOCKET_MOUNT}"));
    }
    args.extend(sous.montages.iter().flat_map(montage));
    if let Some(dossier) = &sous.dossier_de_travail {
        args.extend(mots(["-w", dossier]));
    }
    if let Some(utilisateur) = &sous.utilisateur {
        args.extend(mots(["-u", utilisateur]));
    }
    for variable in &sous.env {
        args.extend(mots(["-e", variable]));
    }
    args.push(sous.image.clone());
    args.extend(sous.programme.iter().cloned());
    Ok(args)
}

/// Arrête un sous-conteneur.
pub fn arreter(moteur: &Moteur, projet: &str, nom: &str) -> Result<Commande, Erreur> {
    if !nom_valable(nom) {
        return Err(Erreur::Nom(nom.into()));
    }
    Ok(podman(moteur, projet, ["stop", "--ignore", nom]))
}

/// Les sous-conteneurs du projet, en JSON.
pub fn lister(moteur: &Moteur, projet: &str) -> Commande {
    podman(moteur, projet, ["ps", "-a", "--format", "json"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{ligne, podman as moteur};

    const AVANT: &str = "exec -i binome-maitre-p1 binome-maitre dedans podman ";

    fn dit(c: Commande) -> String {
        let l = ligne(&c);
        l.strip_prefix(AVANT).unwrap_or(&l).to_string()
    }

    fn lance(s: &SousConteneur) -> String {
        dit(lancer(&moteur(), "p1", s, true).unwrap())
    }

    #[test]
    fn a_plain_sub_container_has_no_network_and_leaves_nothing() {
        let s = SousConteneur::nouveau("agent", "img:1");
        assert_eq!(
            lance(&s),
            "run --init --name agent -i --rm --network none img:1"
        );
    }

    #[test]
    fn a_service_joins_its_group_and_keeps_its_state() {
        let s = SousConteneur {
            groupe: Some("site".into()),
            alias: vec!["db".into()],
            sockets: Some("agent-1".into()),
            montages: vec![Montage {
                source: Source::Volume("donnees".into()),
                cible: "/var/lib/db".into(),
                ecriture: true,
            }],
            env: vec!["A=1".into(), "CLE".into()],
            dossier_de_travail: Some("/projet".into()),
            utilisateur: Some("node".into()),
            programme: mots(["serveur", "-p", "1"]).to_vec(),
            vie: Vie::Garde,
            detache: true,
            cpus: Some("0.5".into()),
            memoire: Some("256m".into()),
            ..SousConteneur::nouveau("base", "docker.io/library/postgres:18")
        };
        let l = lance(&s);
        assert_eq!(
            l,
            "exec -i -e CLE binome-maitre-p1 binome-maitre dedans podman \
             run --init --name base -d --network g-site --label fr.binome.groupe=site \
             --network-alias db --cpus 0.5 --memory 256m \
             -v /run/binome/agent-1:/run/binome -v v-donnees:/var/lib/db \
             -w /projet -u node -e A=1 -e CLE docker.io/library/postgres:18 serveur -p 1"
        );
        let sans = ligne(&lancer(&moteur(), "p1", &s, false).unwrap());
        assert_eq!(sans, l.replace("--cpus 0.5 --memory 256m ", ""));
    }

    /// Le nom d'un secret vient d'ailleurs : le moteur d'ici ne doit pas le voir.
    #[test]
    fn a_secret_from_elsewhere_keeps_its_name_inside_only() {
        let mut s = SousConteneur::nouveau("a", "img:1");
        let rien = BTreeMap::new();
        let ici = |s: &SousConteneur, v: &BTreeMap<_, _>| lancer_avec(&moteur(), "p1", s, v, true);
        assert_eq!(
            ligne(&ici(&s, &rien).unwrap()),
            ligne(&lancer(&moteur(), "p1", &s, true).unwrap())
        );

        s.env = mots(["DOCKER_HOST", "A=1", "_b2"]).to_vec();
        let valeurs = BTreeMap::from([
            ("DOCKER_HOST".to_string(), "tcp://$x \"y\" 'z'".to_string()),
            ("_b2".into(), "deux\nlignes".into()),
            ("DE_TROP".into(), "non".into()),
        ]);
        let c = ici(&s, &valeurs).unwrap();
        assert!(ligne(&c).starts_with(
            "exec -i -e BINOME_SECRET_DOCKER_HOST -e BINOME_SECRET__b2 binome-maitre-p1 \
             binome-maitre dedans sh -c "
        ));
        assert_eq!(c.env.len(), 2);
        assert!(c.env.iter().all(|(n, _)| n.starts_with("BINOME_SECRET_")));

        // La même suite, avec un Podman qui dit ce qu'il reçoit.
        let d = tempfile::tempdir().unwrap();
        let faux = d.path().join("podman");
        let dire = "#!/bin/sh\necho \"$*|$DOCKER_HOST|$_b2\"\n";
        std::fs::write(&faux, dire).unwrap();
        let droits = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&faux, droits).unwrap();
        let sh = c.args.iter().position(|a| a == "sh").unwrap();
        let dit = std::process::Command::new("sh")
            .args(&c.args[sh + 1..])
            .env("PATH", format!("{}:/usr/bin:/bin", d.path().display()))
            .envs(c.env)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(dit.stdout).unwrap(),
            "run --init --name a -i --rm --network none -e DOCKER_HOST -e A=1 -e _b2 img:1\
             |tcp://$x \"y\" 'z'|deux\nlignes\n"
        );

        for mauvais in ["A-B", "1A", "", "INCONNU", "x$(id)"] {
            s.env = vec![mauvais.into()];
            let mut valeurs = valeurs.clone();
            if mauvais != "INCONNU" {
                valeurs.insert(mauvais.into(), "v".into());
            }
            let refus = ici(&s, &valeurs).unwrap_err();
            assert_eq!(refus, Erreur::Nom(mauvais.into()));
        }
        s.env.clear();
        s.nom = "-v".into();
        assert!(ici(&s, &rien).is_err());
    }

    #[test]
    fn a_request_becomes_a_sub_container() {
        let demande = |reseau: &str, vie: &str| -> Demande {
            serde_json::from_value(serde_json::json!({
                "projet": "p1", "genre": "service", "image": "img:1",
                "commande": ["serveur"], "reseau": reseau, "vie": vie,
                "maximum": {"coeurs": 0.5, "memoire_mo": 256},
            }))
            .unwrap()
        };
        let s = SousConteneur::pour("web", &demande("aucun", "toujours"));
        assert_eq!(
            lance(&s),
            "run --init --name web -d --network none --cpus 0.5 --memory 256m img:1 serveur"
        );
        for reseau in ["filtre", "illimite"] {
            let s = SousConteneur::pour("web", &demande(reseau, "tour"));
            assert_eq!(s.sockets.as_deref(), Some("web"));
        }
        let vie = |vie: &str| {
            let s = SousConteneur::pour("web", &demande("aucun", vie));
            (s.vie, s.detache)
        };
        assert_eq!(vie("tour"), (Vie::Ephemere, false));
        assert_eq!(vie("vue"), (Vie::Ephemere, true));
        assert_eq!(vie("ouverte"), (Vie::Garde, true));
        assert_eq!(vie("toujours"), (Vie::Garde, true));

        let mut sans = demande("aucun", "tour");
        sans.maximum = Default::default();
        let s = SousConteneur::pour("web", &sans);
        assert_eq!((s.cpus, s.memoire), (None, None));
    }

    #[test]
    fn each_source_is_mounted_in_its_own_way() {
        let monte = |source: Source, ecriture| {
            montage(&Montage {
                source,
                cible: "/x".into(),
                ecriture,
            })
            .join(" ")
        };
        assert_eq!(monte(Source::Projet, true), "-v /projet:/x");
        assert_eq!(monte(Source::Projet, false), "-v /projet:/x:ro");
        assert_eq!(
            monte(Source::Dossier("docs".into()), false),
            "-v /dossiers/docs:/x:ro"
        );
        assert_eq!(
            monte(Source::Dossier("copies/a1".into()), true),
            "-v /dossiers/copies/a1:/x"
        );
        assert_eq!(
            monte(Source::Sockets("s1".into()), true),
            "-v /run/binome/s1:/x"
        );
        assert_eq!(monte(Source::Volume("v".into()), false), "-v v-v:/x:ro");
        let partie = Source::PartieDuProjet("a".into());
        assert_eq!(partie.chemin().as_deref(), Some("/projet/a"));
        assert_eq!(Source::Volume("v".into()).chemin(), None);
        assert_eq!(
            monte(Source::PartieDuProjet("a/b".into()), true),
            "--mount type=volume,src=binome-projet,dst=/x,subpath=a/b"
        );
        assert_eq!(
            monte(Source::PartieDuProjet("a".into()), false),
            "--mount type=volume,src=binome-projet,dst=/x,subpath=a,ro=true"
        );
    }

    #[test]
    fn a_name_or_a_path_that_would_escape_is_refused() {
        let refuse = |change: &dyn Fn(&mut SousConteneur)| {
            let mut s = SousConteneur::nouveau("a", "img");
            change(&mut s);
            lancer(&moteur(), "p1", &s, true).unwrap_err()
        };
        let monte = |source: Source, cible: &str| {
            let m = Montage {
                source,
                cible: cible.into(),
                ecriture: true,
            };
            refuse(&move |s| s.montages = vec![m.clone()])
        };
        let nom = |n: &str| Erreur::Nom(n.into());
        let chemin = |c: &str| Erreur::Chemin(c.into());
        assert_eq!(refuse(&|s| s.nom = "-a".into()), nom("-a"));
        assert_eq!(
            refuse(&|s| s.image = "--privileged".into()),
            nom("--privileged")
        );
        assert_eq!(refuse(&|s| s.groupe = Some("a b".into())), nom("a b"));
        assert_eq!(refuse(&|s| s.alias = vec!["é".into()]), nom("é"));
        assert_eq!(refuse(&|s| s.sockets = Some("../b".into())), nom("../b"));
        assert_eq!(monte(Source::Sockets("..".into()), "/x"), nom(".."));
        assert_eq!(monte(Source::Volume("/etc".into()), "/x"), nom("/etc"));
        for cible in ["x", "/x:rw", "/x,y", "/\"x"] {
            assert_eq!(monte(Source::Projet, cible), chemin(cible));
        }
        for partie in ["a", "a/b", ".cache/x"] {
            assert!(partie_valable(partie), "{partie}");
        }
        for partie in ["", "/etc", "a/../..", "./a", "a//b", "a,ro", "a\"b", "a/"] {
            assert_eq!(
                monte(Source::PartieDuProjet(partie.into()), "/x"),
                chemin(partie)
            );
            assert_eq!(monte(Source::Dossier(partie.into()), "/x"), chemin(partie));
        }
        assert_eq!(monte(Source::Dossier("a:b".into()), "/x"), chemin("a:b"));
    }

    #[test]
    fn a_group_is_a_private_network() {
        let m = moteur();
        assert_eq!(
            dit(creer_groupe(&m, "p1", "site").unwrap()),
            "network create --ignore --internal g-site"
        );
        assert_eq!(
            dit(retirer_groupe(&m, "p1", "site").unwrap()),
            "network rm --force g-site"
        );
        let mauvais = Err(Erreur::Nom("-f".into()));
        assert_eq!(creer_groupe(&m, "p1", "-f").map(dit), mauvais);
        assert_eq!(retirer_groupe(&m, "p1", "-f").map(dit), mauvais);
    }

    #[test]
    fn sub_containers_are_listed_and_stopped() {
        let m = moteur();
        assert_eq!(dit(lister(&m, "p1")), "ps -a --format json");
        assert_eq!(dit(arreter(&m, "p1", "web").unwrap()), "stop --ignore web");
        assert!(arreter(&m, "p1", "--all").is_err());
        assert_eq!(
            dit(preparer(&m, "p1")),
            "volume create --ignore -o type=none -o o=bind -o device=/projet binome-projet"
        );
    }
}
