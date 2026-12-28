//! Les diagnostics du code (voir `docs/code.md` § 6) : ce qu'un serveur de
//! langage déjà installé trouve dans un fichier du projet, pour la carte Code
//! et pour les agents. Coupé tant que l'humain ne l'a pas allumé.

mod client;
pub(crate) mod outils;
mod serveur;
mod trame;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as Chemins, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use binome_agents::{container, detect};
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::AppState;
use crate::code::api::{Rendu, sur};
use crate::depot::lancer::Conteneur;
use crate::room::Room;
use client::{ATTENTE, Constat, Reglage};
use serveur::{Fin, Programme, Serveur};

/// Un langage que Binome sait faire relire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Langage {
    Rust,
    Python,
    TypeScript,
}

impl Langage {
    /// Le langage d'un fichier, et le nom qu'il a pour le serveur.
    fn de(chemin: &str) -> Option<(Langage, &'static str)> {
        let nom = chemin.rsplit('/').next()?;
        let (_, fin) = nom.rsplit_once('.')?;
        Some(match fin {
            "rs" => (Langage::Rust, "rust"),
            "py" | "pyi" => (Langage::Python, "python"),
            "ts" | "mts" | "cts" => (Langage::TypeScript, "typescript"),
            "tsx" => (Langage::TypeScript, "typescriptreact"),
            "js" | "mjs" | "cjs" => (Langage::TypeScript, "javascript"),
            "jsx" => (Langage::TypeScript, "javascriptreact"),
            _ => return None,
        })
    }

    /// Ses serveurs connus, le meilleur d'abord, et leurs arguments.
    fn serveurs(self) -> &'static [(&'static str, &'static [&'static str])] {
        match self {
            Langage::Rust => &[("rust-analyzer", &[])],
            Langage::Python => &[
                ("pyright-langserver", &["--stdio"]),
                ("basedpyright-langserver", &["--stdio"]),
                ("pylsp", &[]),
            ],
            Langage::TypeScript => &[("typescript-language-server", &["--stdio"])],
        }
    }

    fn reglage(self) -> Reglage {
        match self {
            // Ni compilation, ni programme du projet lancé pour le lire.
            Langage::Rust => Reglage {
                options: json!({
                    "checkOnSave": false,
                    "cachePriming": { "enable": false },
                    "cargo": { "buildScripts": { "enable": false } },
                    "procMacro": { "enable": false },
                }),
                dit_son_repos: true,
            },
            _ => Reglage::default(),
        }
    }

    fn absent(self) -> String {
        let (nom, conseil) = match self {
            Langage::Rust => ("Rust", "rust-analyzer"),
            Langage::Python => ("Python", tr!("pyright ou pylsp")),
            Langage::TypeScript => ("TypeScript", "typescript-language-server"),
        };
        tr!(
            "Pas de serveur de langage pour {nom} : installe {conseil} là où tourne le projet, puis réessaie."
        )
    }

    /// Dans un conteneur : le premier serveur qui s'y trouve.
    fn script(self) -> String {
        let essais: String = self
            .serveurs()
            .iter()
            .map(|(nom, args)| {
                format!(
                    "command -v {nom} >/dev/null 2>&1 && exec {nom} {}; ",
                    args.join(" ")
                )
            })
            .collect();
        format!(
            "PATH=\"$PATH:$PWD/node_modules/.bin:$PWD/.venv/bin:$HOME/.local/bin:$HOME/.cargo/bin\"; {essais}exit {}",
            serveur::ABSENT
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Etat {
    /// Le réglage est coupé, ou le projet ne change plus.
    Coupe,
    /// Binome ne fait pas relire ce genre de fichier.
    Sans,
    Absent,
    Erreur,
    /// Le serveur lit encore : la suite viendra.
    Analyse,
    Pret,
}

/// Ce qu'on sait d'un fichier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Rapport {
    chemin: String,
    etat: Etat,
    raison: Option<String>,
    /// L'empreinte du texte relu.
    empreinte: String,
    constats: Vec<Constat>,
}

/// Les serveurs de langage d'un projet : un au plus par langage.
#[derive(Default)]
pub(crate) struct Langages {
    serveurs: Mutex<HashMap<Langage, Arc<Serveur>>>,
    /// Un seul lancement à la fois.
    lancement: tokio::sync::Mutex<()>,
    /// Compte les arrêts : un serveur qui se préparait ne vit pas après.
    arrets: AtomicU64,
}

impl Langages {
    fn de(&self, l: Langage) -> Option<Arc<Serveur>> {
        let tous = self.serveurs.lock().unwrap();
        tous.get(&l).filter(|s| s.garde()).cloned()
    }

    pub(crate) fn arreter(&self) {
        self.arrets.fetch_add(1, Ordering::SeqCst);
        let tous = self.serveurs.lock().unwrap();
        tous.values().for_each(|s| s.arreter());
    }

    /// Les arrête et attend leur fin.
    pub(crate) async fn eteindre(&self) {
        self.arreter();
        let tous: Vec<_> = self.serveurs.lock().unwrap().values().cloned().collect();
        let fins = futures_util::future::join_all(tous.iter().map(|s| s.attendre_la_fin()));
        let _ = tokio::time::timeout(Duration::from_secs(10), fins).await;
    }
}

/// Le programme sur le PC : celui de l'humain, sinon celui du projet.
fn sur_le_pc(l: Langage, travail: &Path, dossiers: &[PathBuf]) -> Option<Programme> {
    let du_projet = ["node_modules/.bin", ".venv/bin"].map(|d| travail.join(d));
    let ou = [dossiers, &du_projet].concat();
    let (nom, args, chemin) = l
        .serveurs()
        .iter()
        .find_map(|(nom, args)| Some((*nom, *args, detect::find_command(nom, &ou)?)))?;
    let mut commande = Command::new(chemin);
    commande.args(args).current_dir(travail);
    for (v, _) in std::env::vars_os().filter(|(v, _)| crate::terminal::a_binome(v)) {
        commande.env_remove(v);
    }
    Some(Programme {
        nom: nom.into(),
        commande,
        retirer: None,
    })
}

/// Le programme dans l'image des recettes : sans réseau, et sans pouvoir
/// écrire dans le projet.
fn en_conteneur(l: Langage, travail: &Path, c: &Conteneur) -> Programme {
    let nom = container::container_name(&c.projet, "langage", &binome_core::new_id()[..6]);
    let run = container::Run {
        image: &c.image,
        name: &nom,
        project_dir: travail,
        home: &c.home,
        workdir: "/projet",
        env: vec!["CARGO_NET_OFFLINE=true".into()],
        program: vec!["sh".into(), "-c".into(), l.script()],
    };
    let options = container::RunOptions {
        project: c.projet.clone(),
        cpus: c.cpus.clone(),
        memory: Some(format!("{}m", serveur::MEMOIRE_MAX >> 20)),
        network: container::NetworkPlan::Off,
        read_only: true,
        ..Default::default()
    };
    let en_commande = |a: binome_agents::acp::AcpCommand| {
        let mut p = Command::new(a.program);
        p.args(a.args);
        p
    };
    Programme {
        // Lequel, seul le conteneur le sait.
        nom: tr!("Le serveur de langage").into(),
        commande: en_commande(container::run_program(&c.moteur, run, &options)),
        retirer: Some(en_commande(container::remove_command(&c.moteur, &nom))),
    }
}

impl Room {
    fn diagnostics_permis(&self) -> bool {
        let e = self.chat().effective_project();
        !self.fige() && e.is_some_and(|e| e.code_diagnostics)
    }

    /// Un réglage a changé.
    pub(crate) fn revoir_les_langages(&self) {
        if !self.diagnostics_permis() {
            self.langages.arreter();
        }
    }

    /// Le serveur de ce langage, lancé s'il le faut, et le dossier du projet
    /// tel qu'il le voit.
    async fn serveur(&self, l: Langage) -> Result<(Arc<Serveur>, PathBuf), Fin> {
        let tombe = |e: String| Fin::Tombe(e);
        let travail = self.racines_recettes().map_err(tombe)?;
        let travail = travail.travail().to_path_buf();
        let dedans = self.chat().conteneur_git().map_err(tombe)?.is_some();
        let vue = match dedans {
            true => PathBuf::from("/projet"),
            false => travail.clone(),
        };
        let _un_seul = self.langages.lancement.lock().await;
        if let Some(s) = self.langages.de(l) {
            return Ok((s, vue));
        }
        let arrets = self.langages.arrets.load(Ordering::SeqCst);
        let programme = match self.conteneur_pret().await.map_err(tombe)? {
            Some(c) => en_conteneur(l, &travail, &c),
            None => {
                let dossiers = self.chat().dossiers_de_programmes();
                sur_le_pc(l, &travail, &dossiers).ok_or(Fin::Absent)?
            }
        };
        let s = Serveur::lancer(programme, &vue, &l.reglage())
            .await
            .map_err(tombe)?;
        self.langages
            .serveurs
            .lock()
            .unwrap()
            .insert(l, Arc::clone(&s));
        if self.langages.arrets.load(Ordering::SeqCst) != arrets {
            s.arreter();
        }
        Ok((s, vue))
    }

    /// Ce que le serveur de langage trouve dans ce fichier du disque.
    pub(crate) async fn diagnostiquer(&self, chemin: &str) -> Rendu<Rapport> {
        let demande = chemin.to_string();
        let f = sur(self, move |c| c.fichier(&demande)).await?;
        let mut r = Rapport {
            chemin: f.chemin().into(),
            etat: Etat::Coupe,
            raison: None,
            empreinte: f.empreinte().into(),
            constats: vec![],
        };
        if !self.diagnostics_permis() {
            return Ok(r);
        }
        r.etat = Etat::Sans;
        // Un dossier partagé, hors du projet, n'est pas relu.
        let Some(((l, sorte), texte)) = Langage::de(&r.chemin)
            .zip(f.texte())
            .filter(|_| !r.chemin.starts_with('/'))
        else {
            return Ok(r);
        };
        let fin = match self.serveur(l).await {
            Err(fin) => Some(fin),
            Ok((s, vue)) => {
                s.servir();
                let ou = vue.join(&r.chemin);
                match s.client.constats(&ou, sorte, texte, ATTENTE).await {
                    Some((constats, complet)) => {
                        r.constats = constats;
                        r.etat = if complet { Etat::Pret } else { Etat::Analyse };
                        None
                    }
                    None => {
                        s.attendre_la_fin().await;
                        s.fin()
                    }
                }
            }
        };
        (r.etat, r.raison) = match fin {
            None => (r.etat, None),
            // Arrêté pendant la demande : la suivante le relance.
            Some(Fin::Arrete) => (Etat::Analyse, None),
            Some(Fin::Absent) => (Etat::Absent, Some(l.absent())),
            Some(Fin::Tombe(raison)) => (Etat::Erreur, Some(raison)),
        };
        Ok(r)
    }
}

#[derive(Deserialize)]
struct Ou {
    chemin: String,
}

async fn lire(
    State(s): State<AppState>,
    Chemins(id): Chemins<String>,
    Query(q): Query<Ou>,
) -> Rendu<Json<Value>> {
    let r = s.room(&id)?.diagnostiquer(&q.chemin).await?;
    Ok(Json(json!(r)))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/{id}/code/diagnostics", get(lire))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_end() {
        let sorte = |c| Langage::de(c).map(|(l, s)| (l, s.to_string()));
        assert_eq!(sorte("src/a.rs"), Some((Langage::Rust, "rust".into())));
        assert_eq!(sorte("a.pyi"), Some((Langage::Python, "python".into())));
        for (c, s) in [
            ("a.d.ts", "typescript"),
            ("a.tsx", "typescriptreact"),
            ("a.cjs", "javascript"),
            ("a.jsx", "javascriptreact"),
        ] {
            assert_eq!(sorte(c), Some((Langage::TypeScript, s.into())));
        }
        for c in ["a.md", "rs", "d.py/a", ""] {
            assert_eq!(sorte(c), None, "{c}");
        }
        assert!(Langage::Rust.reglage().dit_son_repos);
        assert!(!Langage::Python.reglage().dit_son_repos);
        assert!(Langage::Python.absent().contains("pylsp"));
    }

    #[test]
    fn the_pc_takes_the_program_of_the_human_then_the_one_of_the_project() {
        use std::os::unix::fs::PermissionsExt;
        let (d, pc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let poser = |ou: PathBuf| {
            std::fs::create_dir_all(ou.parent().unwrap()).unwrap();
            std::fs::write(&ou, "").unwrap();
            std::fs::set_permissions(&ou, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let dossiers = [pc.path().to_path_buf()];
        let trouve = |l| {
            let p = sur_le_pc(l, d.path(), &dossiers)?;
            let c = p.commande.as_std();
            assert_eq!(c.get_current_dir(), Some(d.path()));
            Some((PathBuf::from(c.get_program()), c.get_args().count()))
        };
        assert_eq!(trouve(Langage::Python), None);
        let du_projet = d.path().join(".venv/bin/pylsp");
        poser(du_projet.clone());
        assert_eq!(trouve(Langage::Python), Some((du_projet, 0)));
        poser(d.path().join(".venv/bin/pyright-langserver"));
        poser(pc.path().join("pyright-langserver"));
        let du_pc = pc.path().join("pyright-langserver");
        assert_eq!(trouve(Langage::Python), Some((du_pc, 1)));
    }

    #[tokio::test]
    async fn no_language_server_outlives_binome() {
        let mut commande = Command::new("sleep");
        commande.arg("300");
        let p = Programme {
            nom: "essai".into(),
            commande,
            retirer: None,
        };
        let r = Reglage::default();
        let s = Serveur::lancer(p, Path::new("/p"), &r).await.unwrap();
        let l = Langages::default();
        let range = Arc::clone(&s);
        l.serveurs.lock().unwrap().insert(Langage::Python, range);
        l.eteindre().await;
        assert_eq!(s.fin(), Some(Fin::Arrete));
    }

    #[test]
    fn a_container_has_no_network_and_cannot_write_in_the_project() {
        let c = Conteneur {
            moteur: container::Runtime {
                kind: container::RuntimeKind::Podman,
                path: "/x/podman".into(),
            },
            image: "img".into(),
            projet: "p".into(),
            home: "/caches".into(),
            cpus: Some("2".into()),
            memory: None,
        };
        let p = en_conteneur(Langage::Python, Path::new("/t"), &c);
        let args: Vec<_> = p.commande.as_std().get_args().collect();
        let args = args.join(std::ffi::OsStr::new(" "));
        let args = args.to_str().unwrap();
        for voulu in [
            "--network none",
            "--memory 2048m",
            "--cpus 2",
            "/t:/projet:ro",
            "--label fr.binome.projet=p ",
        ] {
            assert!(args.contains(voulu), "{voulu} : {args}");
        }
        assert!(args.contains("exec pyright-langserver --stdio; "));
        assert!(args.ends_with("exec pylsp ; exit 127"), "{args}");
        assert!(p.retirer.is_some());
    }
}
