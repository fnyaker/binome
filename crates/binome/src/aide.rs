//! `binome --help` dans la langue de Binome. clap lit les commentaires des
//! commandes ; chacun est aussi ici, pour se traduire.

use std::ffi::OsString;
use std::path::PathBuf;

use binome_langue::{dire, texte};

const TEXTES: &[&str] = &[
    texte!("Adresse complète du serveur MCP du moteur"),
    texte!("Jeton de session du moteur"),
    texte!(
        "Serveur MCP « stdio » des agents : relaie chaque ligne JSON-RPC lue sur l'entrée vers le moteur, et écrit ses réponses sur la sortie"
    ),
    texte!(
        "Lit le texte d'un PDF, de l'entrée vers la sortie, dans un processus à part : un fichier piégé n'arrête que lui"
    ),
    texte!("Capturer tout l'écran au lieu de choisir une zone"),
    texte!(
        "Outil de capture à utiliser (grim, spectacle, gnome-screenshot…). Par défaut : le premier trouvé"
    ),
    texte!("Envoyer cette image au lieu de capturer l'écran"),
    texte!(
        "Projet ouvert à qui l'envoyer, par son nom ou son id. Par défaut : celui que tu regardes"
    ),
    texte!(
        "Prend une image de l'écran et la joint au message en cours du projet ouvert, sans l'envoyer. À lier à un raccourci du bureau"
    ),
    texte!("Prépare un dossier avec une carte toute simple, prête à modifier"),
    texte!("Port d'écoute, sur ce PC seulement ; les cartes prennent le suivant"),
    texte!("Ne pas ouvrir le navigateur"),
    texte!(
        "Montre la carte dans le navigateur, à côté d'un banc d'essai, et la met à jour quand un de ses fichiers change. Rien n'est gardé, aucun agent n'est cherché"
    ),
    texte!("Le fichier à écrire ; par défaut `<id>.binome.json`, ici"),
    texte!("Met la carte en un fichier à partager, à importer dans Binome"),
    texte!("Écrit et essaie une carte du canevas, sans agent (docs/sdk-cartes.md)"),
    texte!("Port d'écoute (sur 127.0.0.1 uniquement)"),
    texte!(
        "Port de l'origine des cartes HTML/JS (sur 127.0.0.1 uniquement). Par défaut : le port d'écoute + 1 (voir `docs/cartes.md`)"
    ),
    texte!("Dossier des projets. Par défaut : ~/Binome/projets"),
    texte!("Ne pas ouvrir le navigateur au lancement"),
    texte!("Ne pas chercher les agents installés sur le PC au lancement"),
    texte!(
        "Jeton de session fixe (utile en développement avec `npm run dev`). Par défaut, un jeton aléatoire est généré à chaque lancement"
    ),
    texte!("L'arrêter plutôt que le lancer"),
    texte!("Les variables à lui donner, prises dans l'environnement"),
    texte!("Relaie un conteneur lancé sur une machine reliée (docs/conteneurs-distants.md)"),
    texte!(
        "Comment l'appareil joint cette machine. Par défaut : le réseau local, avec un certificat"
    ),
    texte!(
        "Le nom de cette machine dans Tailscale, ou son adresse sur le réseau local en mode certificat"
    ),
    texte!(
        "Associe un appareil à toi au Binome qui tourne sur cette machine : ouvre l'accès s'il est fermé, puis montre un QR et un code. Lit BINOME_TOKEN et BINOME_PORT ; sur un serveur installé, passe par « sudo binome serveur --associer »"
    ),
    texte!("L'invitation donnée par le serveur, la première fois. Ensuite, ce PC s'en souvient"),
    texte!("Le nom à montrer sur le serveur. Par défaut : celui du PC"),
    texte!("Les cœurs à offrir, au plus. Gardé pour les fois suivantes ; par défaut, tous"),
    texte!(
        "La mémoire à offrir, au plus, en Mo. Gardée pour les fois suivantes ; par défaut, toute"
    ),
    texte!(
        "Les projets dont ce PC lance les conteneurs : « tous », « aucun », ou leurs identifiants, séparés par des virgules. Gardé pour les fois suivantes ; par défaut, aucun"
    ),
    texte!(
        "Rend au serveur tout le travail en cours sur ce PC, sans attendre qu'il finisse, puis dit quand l'éteindre"
    ),
    texte!("Avec --eteindre : n'attend pas ce qui bloque ou traîne"),
    texte!(
        "Relie ce PC à un Binome installé sur un serveur, tant que la commande tourne (docs/connecteur.md). Elle se copie depuis Réglages, « Machines »"
    ),
    texte!(
        "Inscrit cette machine comme worker, puis rend la main : un service la garde ensuite reliée (docs/workers.md). Sauf choix contraire, elle accepte tous les projets"
    ),
    texte!("Montre ce qui serait fait, sans rien changer"),
    texte!(
        "Retire Binome de cette machine. Ce qui n'est pas parti au serveur reste, sauf avec --effacer-donnees-et-cle"
    ),
    texte!("Avec --retirer : efface aussi le compte et tout ce qu'il garde"),
    texte!(
        "L'invitation donnée par le serveur, puis, au choix, --nom, --coeurs, --memoire et --projets. Rien : met à jour le worker déjà là"
    ),
    texte!(
        "Fait de cette machine Linux un worker d'un serveur Binome : l'installe en service et l'inscrit (docs/workers.md). La commande entière se copie depuis Réglages, « Machines »"
    ),
    texte!(
        "Garde ce PC relié par un service de ta session, relancé à chaque ouverture (Linux). Relancé avec un programme plus récent : le met à jour"
    ),
    texte!("Défait --installer et oublie le serveur. Garde les copies des projets"),
    texte!(
        "Rien : installe ce programme, ou met à jour. --associer donne l'accès à un appareil, --adresse dit celle d'ici, --verifier regarde la machine, --retirer défait tout sauf les données. --aide, seul ou après l'un d'eux : le détail"
    ),
    texte!(
        "Installe Binome en service sur cette machine Linux, le met à jour ou le retire (docs/installation-serveur.md). Avec sudo"
    ),
    texte!("Installe d'abord ce qui manque (Podman…), avec les paquets de la distribution"),
    texte!("Retire gVisor"),
    texte!("Installe gVisor, que demande le réglage « Barrière renforcée » (docs/barriere.md)"),
    texte!("Binome : collaboration temps réel entre un humain et des LLM"),
];

/// Un texte de clap dans la langue de Binome.
fn traduire(ecrit: &str) -> String {
    let connu = TEXTES.iter().find(|t| **t == ecrit);
    connu.map_or(ecrit, |t| dire(t)).to_string()
}

/// La commande, l'aide de tout ce qu'elle contient traduite par `t`.
fn avec(commande: clap::Command, t: &dyn Fn(&str) -> String) -> clap::Command {
    let mut c = commande.mut_subcommands(|c| avec(c, t)).mut_args(|mut a| {
        if let Some(h) = a.get_help().map(|h| t(&h.to_string())) {
            a = a.help(h);
        }
        if let Some(h) = a.get_long_help().map(|h| t(&h.to_string())) {
            a = a.long_help(h);
        }
        a
    });
    if let Some(h) = c.get_about().map(|h| t(&h.to_string())) {
        c = c.about(h);
    }
    if let Some(h) = c.get_long_about().map(|h| t(&h.to_string())) {
        c = c.long_about(h);
    }
    c
}

pub fn traduite(commande: clap::Command) -> clap::Command {
    avec(commande, &traduire)
}

/// Le dossier donné à `--data`, lu avant clap : l'aide s'écrit pendant qu'il
/// lit la ligne, dans la langue des réglages de ce dossier.
pub fn dossier(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        if a == "--data" {
            return args.next().map(PathBuf::from);
        }
        if let Some(d) = a.to_str().and_then(|a| a.strip_prefix("--data=")) {
            return Some(d.into());
        }
    }
    std::env::var_os("BINOME_DATA").map(PathBuf::from)
}

/// La langue que le système annonce, comme `fr_FR.UTF-8`.
pub fn langue_du_systeme() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|nom| std::env::var(nom).ok())
        .find(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use std::cell::RefCell;

    #[test]
    fn chaque_texte_de_l_aide_peut_se_traduire() {
        let vus = RefCell::new(Vec::new());
        let commande = avec(crate::Args::command(), &|t| {
            vus.borrow_mut().push(t.to_string());
            format!("<{t}>")
        });
        let vus = vus.into_inner();
        let manquent: Vec<_> = vus
            .iter()
            .filter(|t| !TEXTES.contains(&t.as_str()))
            .collect();
        assert!(manquent.is_empty(), "{manquent:#?}");
        for t in TEXTES {
            assert!(vus.iter().any(|v| v == t), "ne sert plus : {t}");
            assert_eq!(traduire(t), *t);
        }
        // Ce qui est rendu arrive dans l'aide, sous-commandes comprises.
        let mut commande = commande;
        let aide = commande.render_help().to_string();
        assert!(aide.contains("<Port d'écoute"), "{aide}");
        let mut carte = commande.find_subcommand_mut("carte").unwrap().clone();
        assert!(
            carte
                .render_help()
                .to_string()
                .contains("<Prépare un dossier")
        );
    }

    #[test]
    fn le_dossier_se_lit_avant_le_reste() {
        let lu = |l: &[&str]| dossier(l.iter().map(OsString::from));
        let voulu = Some(PathBuf::from("/x"));
        assert_eq!(lu(&["binome", "--data", "/x", "--help"]), voulu);
        assert_eq!(lu(&["binome", "--help", "--data=/x"]), voulu);
        assert_eq!(lu(&["binome", "--data"]), None);
    }
}
