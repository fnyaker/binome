//! Le diagnostic du PC (voir `docs/diagnostic.md`) : ce dont Binome se sert,
//! ce qui manque, la cause de chaque problème et quoi faire.
//!
//! Rien n'est réparé ni installé ici ; les programmes interrogés ne font que
//! répondre (`podman info`, `nvidia-smi`), avec un délai court.

mod regles;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use binome_agents::container::{Runtime, RuntimeKind};
use binome_agents::{detect, ecran};
use binome_langue::{dire, tr};
use binome_store::Speech;
use binome_store::coffre::Masque;
use binome_voix::catalogue::Usage;
use binome_voix::gestionnaire::State as EtatModele;
use binome_voix::{Action, Status};
use serde::Serialize;
use tokio::process::Command;

use crate::{ApiError, AppState};
use regles::{Carte, Etat, Graphique, HarnessVu, MODELES, OUTILS, Point, SYSTEME, VOIX};

/// Un programme qui ne répond pas ne fait pas attendre plus.
const DELAI: Duration = Duration::from_secs(8);

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/diagnostic", get(lire))
}

#[derive(Debug, Serialize)]
pub(crate) struct Diagnostic {
    version: &'static str,
    systeme: String,
    points: Vec<Point>,
}

/// Ce qu'un programme répond : sa sortie, ou son erreur (vide : trop long).
async fn interroger(programme: &Path, args: &[&str], delai: Duration) -> Result<String, String> {
    let mut c = Command::new(programme);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let enfant = detect::spawn(&mut c).await.map_err(|e| e.to_string())?;
    let sortie = tokio::time::timeout(delai, enfant.wait_with_output())
        .await
        .map_err(|_| String::new())?
        .map_err(|e| e.to_string())?;
    let texte = |o: &[u8]| String::from_utf8_lossy(o).trim().to_string();
    let dite = texte(&sortie.stdout);
    if sortie.status.success() {
        return Ok(dite);
    }
    // nvidia-smi dit son erreur sur la sortie normale.
    let erreur = texte(&sortie.stderr);
    Err([erreur, dite]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| tr!("Il s'est arrêté sans rien dire.").into()))
}

/// La version que donne un moteur de conteneurs, s'il marche vraiment.
async fn moteur(r: &Runtime) -> (RuntimeKind, Result<String, String>) {
    let modele = match r.kind {
        RuntimeKind::Podman => "{{.Version.Version}}",
        RuntimeKind::Docker => "{{.ServerVersion}}",
    };
    let dit = interroger(&r.path, &["info", "--format", modele], DELAI).await;
    (r.kind, dit.map(|v| regles::premiere_ligne(&v)))
}

/// Les cartes graphiques que le système annonce sous `racine` (`/`).
async fn graphique(racine: &Path, dossiers: &[PathBuf]) -> Graphique {
    let noms = |chemin: &str| -> Vec<String> {
        let entrees = std::fs::read_dir(racine.join(chemin));
        let noms = entrees.into_iter().flatten().flatten();
        noms.map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    };
    let mut cartes: Vec<Carte> = noms("sys/class/drm")
        .iter()
        // « card0 », pas ses prises (« card0-DP-1 »).
        .filter(|n| n.starts_with("card") && !n.contains('-'))
        .filter_map(|n| {
            let f = racine.join("sys/class/drm").join(n).join("device/vendor");
            let fabricant = std::fs::read_to_string(f).ok()?.trim().to_string();
            Some(Carte { fabricant })
        })
        .collect();
    cartes.sort_by(|a, b| a.fabricant.cmp(&b.fabricant));
    let nvidia = match detect::find_command("nvidia-smi", dossiers) {
        Some(p) => {
            let args = ["--query-gpu=name,memory.total", "--format=csv,noheader"];
            Some(interroger(&p, &args, DELAI).await)
        }
        None => None,
    };
    let acces = noms("dev/dri")
        .iter()
        .filter(|n| n.starts_with("renderD"))
        .any(|n| {
            let mut o = std::fs::OpenOptions::new();
            let f = racine.join("dev/dri").join(n);
            o.read(true).write(true).open(f).is_ok()
        });
    Graphique {
        cartes,
        nvidia,
        kfd: racine.join("dev/kfd").exists(),
        acces,
    }
}

/// La voix : ce que fait le micro, et les modèles à moitié là.
fn voix(s: &Status) -> Vec<Point> {
    let mut points = vec![match &s.action {
        Action::Record { model } => {
            let nom = s.models.iter().find(|m| m.id == *model);
            Point::bon(
                dire(VOIX),
                tr!("Micro"),
                nom.map_or(model.as_str(), |m| &m.name),
            )
        }
        Action::Tool { tool } => {
            let nom = s.tools.iter().find(|t| t.id == *tool);
            Point::bon(
                dire(VOIX),
                tr!("Micro"),
                nom.map_or(tool.as_str(), |t| &t.name),
            )
        }
        Action::Off => Point::mal(
            dire(VOIX),
            tr!("Micro"),
            Etat::Absent,
            [
                tr!("Désactivé"),
                tr!("Le réglage « Transcription » dit « pas de micro »."),
                tr!("Change-le dans Réglages, Voix, pour dicter tes messages."),
            ],
        ),
        Action::Propose => Point::mal(
            dire(VOIX),
            tr!("Micro"),
            Etat::Absent,
            [
                tr!("Aucun modèle de transcription"),
                tr!("Le modèle qui écrit ce que tu dis n'est pas encore sur ce PC."),
                tr!("Installe-en un dans Réglages, Voix : tout reste ensuite sur ton PC."),
            ],
        ),
    }];
    let casses = s.models.iter().filter(|m| m.source.is_none());
    points.extend(casses.filter_map(|m| {
        let etat = match m.state {
            EtatModele::Partial => tr!("Téléchargement interrompu"),
            EtatModele::Error => tr!("Téléchargement en échec"),
            _ => return None,
        };
        let cause = m
            .message
            .as_deref()
            .unwrap_or(tr!("Il manque une partie de ses fichiers."));
        let faire = tr!("Reprends-le dans Réglages, Voix : il repart d'où il s'est arrêté.");
        Some(Point::mal(
            dire(VOIX),
            &m.name,
            Etat::Probleme,
            [etat, cause, faire],
        ))
    }));
    points
}

/// Ce qui lit les messages (voir `docs/lecture.md`).
fn lecture(quand: Speech, voix: Option<String>) -> Point {
    let nom = tr!("Lecture à voix haute");
    if quand == Speech::Off {
        let faire = tr!("Change-le dans Réglages, Voix, pour retrouver le bouton « Lire ».");
        let cause = tr!("Le réglage « Lire les messages » dit « jamais, sans bouton ».");
        return Point::mal(
            dire(VOIX),
            nom,
            Etat::Absent,
            [tr!("Désactivée"), cause, faire],
        );
    }
    match voix {
        Some(v) => Point::bon(dire(VOIX), nom, v),
        None => Point::mal(
            dire(VOIX),
            nom,
            Etat::Absent,
            [
                tr!("Aucune voix"),
                tr!("La voix qui lit les messages n'est pas encore sur ce PC."),
                tr!("Installe-la dans Réglages, Voix, ou depuis le bouton « Lire » d'un message."),
            ],
        ),
    }
}

/// La recherche par le sens (voir `docs/connaissances.md`).
fn sens(s: &Status) -> Option<Point> {
    let modele = s.models.iter().find(|m| m.usage == Usage::Sens)?;
    Some(if modele.ready() {
        Point::bon(
            dire(MODELES),
            tr!("Recherche par le sens"),
            modele.name.as_str(),
        )
    } else {
        Point::mal(
            dire(MODELES),
            tr!("Recherche par le sens"),
            Etat::Absent,
            [
                tr!("Modèle non installé"),
                tr!("La recherche trouve les mots exacts, pas les idées proches."),
                tr!("Installe-le dans Réglages, Connaissances, si tu en as besoin."),
            ],
        )
    })
}

impl AppState {
    async fn outils(&self, dossiers: &[PathBuf], conteneurs: bool) -> Vec<Point> {
        let trouve = |noms: &[&str]| noms.iter().find_map(|n| detect::find_command(n, dossiers));
        let git = match trouve(&["git"]) {
            Some(p) => detect::version_of(&p).await,
            None => None,
        };
        let navigateur = crate::recettes::capture::navigateur(dossiers);
        let nom = |p: Option<PathBuf>| {
            let p = p?;
            Some(p.file_name()?.to_string_lossy().into_owned())
        };
        let liste = ecran::outils();
        let session = ecran::session_ici();
        let capture = ecran::choisir(&liste, None, session.as_deref(), dossiers);
        vec![
            regles::outil(
                tr!("Git"),
                git.as_deref(),
                [
                    tr!("Les branches, les dépôts et GitHub en ont besoin."),
                    tr!(
                        "Installe le paquet « git ». Les versions du code, elles, marchent sans lui."
                    ),
                ],
            ),
            regles::outil(
                tr!("Navigateur des agents"),
                nom(navigateur)
                    .or_else(|| {
                        conteneurs.then(|| tr!("Celui de Binome, dans un conteneur").into())
                    })
                    .as_deref(),
                [
                    tr!("Sans navigateur, un agent ne peut ni ouvrir ni vérifier une page."),
                    tr!(
                        "Installe Podman ou Docker : Binome y lance le sien. Ou installe Chromium avec le gestionnaire de paquets de ton système."
                    ),
                ],
            ),
            regles::outil(
                tr!("LibreOffice"),
                nom(trouve(&["soffice", "libreoffice"])).as_deref(),
                [
                    tr!(
                        "Les documents Word, Excel et PowerPoint se montrent alors sans mise en page exacte."
                    ),
                    tr!(
                        "Installe LibreOffice, ou prépare le conteneur proposé en ouvrant un document."
                    ),
                ],
            ),
            match capture {
                Ok(o) => Point::bon(dire(OUTILS), tr!("Capture d'écran"), o.name.as_str()),
                Err(e) => Point::mal(
                    dire(OUTILS),
                    tr!("Capture d'écran"),
                    Etat::Absent,
                    [
                        tr!("Aucun outil trouvé"),
                        tr!("La commande « binome capture » en a besoin."),
                        &e,
                    ],
                ),
            },
        ]
    }

    /// Le trousseau répond-il ? Une clé qui n'existe pas suffit à le savoir.
    async fn trousseau(&self) -> Point {
        let essai = self.coffre().values(vec![binome_store::coffre::Source {
            name: "diagnostic".into(),
            keys: vec!["binome-diagnostic".into()],
        }]);
        let cause = match tokio::time::timeout(DELAI, essai).await {
            Ok(Ok(_)) => {
                return Point::bon(dire(SYSTEME), tr!("Trousseau des secrets"), tr!("Répond"));
            }
            Ok(Err(e)) => regles::premiere_ligne(&e),
            Err(_) => tr!("Il attend sans doute d'être déverrouillé.").into(),
        };
        Point::mal(
            dire(SYSTEME),
            tr!("Trousseau des secrets"),
            Etat::Probleme,
            [
                tr!("Ne répond pas"),
                &cause,
                tr!(
                    "Ouvre ta session de bureau et déverrouille le trousseau (GNOME Keyring ou KWallet) : les secrets y sont gardés."
                ),
            ],
        )
    }

    async fn points(&self) -> Result<Vec<Point>, ApiError> {
        let reglages = self.store().settings()?;
        let vu = self.agents().snapshot().await;
        let dossiers = self.agents().search_dirs();
        let statut = self.voix_de_l_application().await?;
        let moteurs = futures_util::future::join_all(vu.container_runtimes.iter().map(moteur));
        let (moteurs, cartes, outils, trousseau) = tokio::join!(
            moteurs,
            graphique(Path::new("/"), &dossiers),
            self.outils(&dossiers, !vu.container_runtimes.is_empty()),
            self.trousseau(),
        );
        let harness: Vec<HarnessVu> = vu
            .agents
            .iter()
            .map(|a| (a.name, a.version.as_deref(), a.enabled, &a.status))
            .collect();
        let mut points = regles::conteneurs(&moteurs, reglages.containers);
        points.extend(regles::harness(&harness, vu.scanning));
        points.extend(regles::serveurs_locaux(&vu.local_servers));
        points.extend(sens(&statut));
        points.extend(regles::graphique(&cartes));
        points.extend(voix(&statut));
        let lit = statut.voices.first();
        let lit = lit.map(|v| format!("{}, {}", v.source, v.name));
        points.push(lecture(statut.settings.speech, lit));
        points.extend(outils);
        points.push(trousseau);
        if let Ok(s) = rustix::fs::statvfs(self.store().root()) {
            points.push(regles::place(s.f_bavail.saturating_mul(s.f_frsize)));
        }
        Ok(points)
    }
}

/// Le dossier personnel devient `~` : le rapport se colle ailleurs.
pub(crate) fn sans_chemin(texte: &str, maison: Option<&Path>) -> String {
    match maison.map(|m| m.to_string_lossy()) {
        Some(m) if m.len() > 1 => texte.replace(m.as_ref(), "~"),
        _ => texte.into(),
    }
}

/// Un message d'erreur peut citer un secret : il part masqué, ou pas du tout
/// si le trousseau n'a pas dit quoi masquer (`None`).
fn nettoyer(points: &mut [Point], maison: Option<&Path>, masque: Option<&Masque>) {
    for p in points {
        for texte in [&mut p.detail, &mut p.cause, &mut p.faire] {
            *texte = sans_chemin(texte, maison);
            if let Some(m) = masque {
                *texte = m.mask(texte);
            }
        }
        if masque.is_none() && p.groupe == regles::HARNESS && p.etat == Etat::Probleme {
            p.cause =
                tr!("Son message est caché : le trousseau ne dit pas quels secrets y masquer.")
                    .into();
        }
    }
}

/// `GET /api/diagnostic`
async fn lire(State(s): State<AppState>) -> Result<Json<Diagnostic>, ApiError> {
    let mut points = s.points().await?;
    let maison = s.agents().home();
    let masque = match tokio::time::timeout(DELAI, s.masque_de(None)).await {
        Ok(Ok(m)) => Some(m),
        _ => None,
    };
    nettoyer(&mut points, maison.as_deref(), masque.as_ref());
    Ok(Json(Diagnostic {
        version: env!("CARGO_PKG_VERSION"),
        systeme: systeme(),
        points,
    }))
}

pub(crate) fn systeme() -> String {
    let nom = nom_systeme(Path::new("/"));
    format!("{nom} ({})", std::env::consts::ARCH)
}

/// « Arch Linux », d'après `/etc/os-release` ; sinon le nom du noyau.
fn nom_systeme(racine: &Path) -> String {
    std::fs::read_to_string(racine.join("etc/os-release"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map_or(std::env::consts::OS.into(), |n| n.trim_matches('"').into())
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn faux(d: &Path, nom: &str, script: &str) -> PathBuf {
        let p = d.join(nom);
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[tokio::test]
    async fn a_program_answers_fails_or_takes_too_long() {
        let d = tempfile::tempdir().unwrap();
        let demande = async |script: &str, delai| {
            let p = faux(d.path(), "p", script);
            interroger(&p, &["a b"], delai).await
        };
        assert_eq!(demande("echo \" $1 \"", DELAI).await, Ok("a b".into()));
        assert_eq!(
            demande("echo x; echo non >&2; exit 1", DELAI).await,
            Err("non".into())
        );
        assert_eq!(demande("echo dit; exit 3", DELAI).await, Err("dit".into()));
        assert_eq!(
            demande("exit 2", DELAI).await,
            Err("Il s'est arrêté sans rien dire.".into())
        );
        let court = Duration::from_millis(50);
        assert_eq!(demande("exec sleep 5", court).await, Err(String::new()));
        assert!(
            interroger(Path::new("/rien/ici"), &[], DELAI)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn an_engine_is_asked_for_its_version() {
        let d = tempfile::tempdir().unwrap();
        let path = faux(d.path(), "podman", "echo \"$1 $2 $3\"");
        let r = Runtime::new(RuntimeKind::Podman, path.clone());
        assert_eq!(
            moteur(&r).await.1,
            Ok("info --format {{.Version.Version}}".into())
        );
        let r = Runtime::new(RuntimeKind::Docker, path);
        assert_eq!(
            moteur(&r).await.1,
            Ok("info --format {{.ServerVersion}}".into())
        );
    }

    #[tokio::test]
    async fn the_graphics_cards_are_read_from_the_system() {
        let d = tempfile::tempdir().unwrap();
        let racine = d.path().join("r");
        let bin = d.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let vide = graphique(&racine, &[]).await;
        assert!(vide.cartes.is_empty() && vide.nvidia.is_none() && !vide.kfd && !vide.acces);
        for (carte, fabricant) in [
            ("card1", "0x8086\n"),
            ("card0", "0x10de\n"),
            ("card0-DP-1", "0x1\n"),
            ("version", "0x2\n"),
        ] {
            let f = racine.join("sys/class/drm").join(carte).join("device");
            std::fs::create_dir_all(&f).unwrap();
            std::fs::write(f.join("vendor"), fabricant).unwrap();
        }
        std::fs::create_dir_all(racine.join("dev/dri")).unwrap();
        std::fs::write(racine.join("dev/dri/card0"), "").unwrap();
        faux(&bin, "nvidia-smi", "echo RTX");
        let g = graphique(&racine, std::slice::from_ref(&bin)).await;
        let fabricants: Vec<_> = g.cartes.iter().map(|c| c.fabricant.as_str()).collect();
        assert_eq!(fabricants, ["0x10de", "0x8086"]);
        assert_eq!(g.nvidia, Some(Ok("RTX".into())));
        assert!(!g.acces, "card0 ne sert pas au calcul");
        std::fs::write(racine.join("dev/dri/renderD128"), "").unwrap();
        std::fs::write(racine.join("dev/kfd"), "").unwrap();
        let g = graphique(&racine, &[]).await;
        assert!(g.acces && g.kfd);
    }

    pub(crate) fn statut(action: Action, models: Vec<serde_json::Value>) -> Status {
        use binome_voix::ModelEntry;
        let modele = |v: serde_json::Value| ModelEntry {
            id: v["id"].as_str().unwrap().into(),
            name: v["id"].as_str().unwrap().to_uppercase(),
            engine: serde_json::from_value(v["engine"].clone()).unwrap(),
            usage: serde_json::from_value(v["usage"].clone()).unwrap(),
            size: 1,
            languages: String::new(),
            license: String::new(),
            why: String::new(),
            source: v["source"].as_str().map(Into::into),
            state: match v["state"].as_str().unwrap() {
                "installed" => EtatModele::Installed,
                "partial" => EtatModele::Partial,
                "error" => EtatModele::Error,
                _ => EtatModele::Absent,
            },
            received: 0,
            message: v["message"].as_str().map(Into::into),
            usable: true,
            reason: None,
            removable: true,
            path: None,
        };
        Status {
            settings: binome_voix::Prefs {
                engine: Default::default(),
                model: "auto".into(),
                language: "fr".into(),
                auto_send: false,
                shortcut: String::new(),
                speech: Default::default(),
                reply: false,
            },
            tools: Vec::new(),
            models: models.into_iter().map(modele).collect(),
            voices: Vec::new(),
            engines: Vec::new(),
            models_dir: PathBuf::new(),
            action,
        }
    }

    pub(crate) fn modele(id: &str, usage: &str, state: &str) -> serde_json::Value {
        serde_json::json!({ "id": id, "engine": "whisper", "usage": usage, "state": state })
    }

    #[test]
    fn the_voice_says_what_the_microphone_does() {
        let de = |action| {
            voix(&statut(
                action,
                vec![modele("petit", "transcription", "installed")],
            ))
        };
        let micro = |action| de(action).remove(0);
        let p = micro(Action::Record {
            model: "petit".into(),
        });
        assert_eq!(p, Point::bon(VOIX, "Micro", "PETIT"));
        let p = micro(Action::Record {
            model: "autre".into(),
        });
        assert_eq!(p.detail, "autre");
        let p = micro(Action::Tool {
            tool: "outil".into(),
        });
        assert_eq!(p, Point::bon(VOIX, "Micro", "outil"));
        let mut s = statut(Action::Tool { tool: "vox".into() }, vec![]);
        let outil = |id: &str| binome_voix::outils::Tool {
            id: id.into(),
            name: id.to_uppercase(),
            path: PathBuf::new(),
            version: None,
            working: true,
            service: None,
            shortcut: None,
            controllable: false,
            toggle: None,
        };
        s.tools = vec![outil("autre"), outil("vox")];
        assert_eq!(voix(&s)[0].detail, "VOX");
        assert_eq!(micro(Action::Off).detail, "Désactivé");
        assert_eq!(
            micro(Action::Propose).detail,
            "Aucun modèle de transcription"
        );
        assert_eq!(
            de(Action::Off).len(),
            1,
            "un modèle entier ne se signale pas"
        );
    }

    #[test]
    fn a_broken_download_is_reported() {
        let mut echec = modele("b", "transcription", "error");
        echec["message"] = "réseau coupé".into();
        let mut ailleurs = modele("c", "transcription", "partial");
        ailleurs["source"] = "autre outil".into();
        let liste = vec![modele("a", "transcription", "partial"), echec, ailleurs];
        let points = voix(&statut(Action::Off, liste));
        let dits: Vec<_> = points[1..]
            .iter()
            .map(|p| (p.nom.as_str(), p.detail.as_str(), p.cause.as_str()))
            .collect();
        assert_eq!(
            dits,
            [
                (
                    "A",
                    "Téléchargement interrompu",
                    "Il manque une partie de ses fichiers."
                ),
                ("B", "Téléchargement en échec", "réseau coupé"),
            ]
        );
    }

    #[test]
    fn the_reading_voice_is_named_or_proposed() {
        let dit = |quand, voix: Option<&str>| {
            let p = lecture(quand, voix.map(Into::into));
            (p.detail, p.cause.contains("pas encore sur ce PC"))
        };
        assert_eq!(dit(Speech::Button, None), ("Aucune voix".into(), true));
        let claire = "Piper, Claire";
        assert_eq!(dit(Speech::Auto, Some(claire)), (claire.into(), false));
        assert_eq!(dit(Speech::Off, Some(claire)), ("Désactivée".into(), false));
    }

    #[test]
    fn the_search_by_meaning_is_optional() {
        let avec = |etat| {
            sens(&statut(
                Action::Off,
                vec![
                    modele("t", "transcription", "installed"),
                    modele("s", "sens", etat),
                ],
            ))
        };
        assert_eq!(
            avec("installed"),
            Some(Point::bon(MODELES, "Recherche par le sens", "S"))
        );
        assert_eq!(avec("absent").unwrap().etat, Etat::Absent);
        assert_eq!(sens(&statut(Action::Off, vec![])), None);
    }

    #[test]
    fn the_report_carries_no_home_folder() {
        let m = Some(Path::new("/home/lea"));
        assert_eq!(sans_chemin("/home/lea/x et /home/lea", m), "~/x et ~");
        assert_eq!(sans_chemin("/x", None), "/x");
        assert_eq!(sans_chemin("/x", Some(Path::new("/"))), "/x");
    }

    #[test]
    fn an_error_is_masked_or_hidden() {
        let points = || {
            let mal =
                |groupe, etat| Point::mal(groupe, "x", etat, ["/home/lea", "clé sk-1234", "f"]);
            vec![
                mal(regles::HARNESS, Etat::Probleme),
                mal(regles::HARNESS, Etat::Absent),
                mal(SYSTEME, Etat::Probleme),
            ]
        };
        let maison = Some(Path::new("/home/lea"));
        let causes = |l: &[Point]| -> Vec<String> { l.iter().map(|p| p.cause.clone()).collect() };
        let mut l = points();
        let masque = Masque::new(vec![("CLE".into(), "sk-1234".into())]);
        nettoyer(&mut l, maison, Some(&masque));
        assert_eq!(causes(&l), ["clé [secret CLE]"; 3]);
        assert_eq!(l[0].detail, "~");
        // Sans trousseau, seul le message d'un harness en panne peut en citer.
        let mut l = points();
        nettoyer(&mut l, maison, None);
        assert!(l[0].cause.contains("est caché"), "{l:?}");
        assert_eq!(causes(&l)[1..], ["clé sk-1234"; 2]);
    }

    #[test]
    fn the_system_says_its_name() {
        let arch = format!("({})", std::env::consts::ARCH);
        assert!(systeme().ends_with(&arch), "{}", systeme());
        let d = tempfile::tempdir().unwrap();
        assert_eq!(nom_systeme(d.path()), std::env::consts::OS);
        std::fs::create_dir(d.path().join("etc")).unwrap();
        std::fs::write(
            d.path().join("etc/os-release"),
            "NAME=x\nPRETTY_NAME=\"Arch Linux\"\n",
        )
        .unwrap();
        assert_eq!(nom_systeme(d.path()), "Arch Linux");
    }
}
