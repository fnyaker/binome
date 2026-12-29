//! La vie d'un back-end : l'accord de l'humain, le lancement, la surveillance,
//! les relances. Une tâche par carte.

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use binome_agents::acp::AcpCommand;
use binome_core::cartes::{self, Backend, Carte, Programme};
use binome_core::protocol::ApprovalKind;
use binome_core::{Actor, modeles};
use binome_langue::tr;
use binome_machines::Vie;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::net::UnixListener;
use tokio::process::Command;

use super::{Etat, Phase, Vivant, cle, droit_en_mots, droits_manquants, empreinte, messages};
use crate::cartes::prise::Prise;
use crate::cartes::{Erreur, pieces, tunnels};
use crate::chat::Instance;
use crate::chat::securite::refuse;
use crate::recettes::execution::{retirer_conteneur, signaler};
use crate::reseau::Tache;
use crate::room::Room;

/// Laissé au programme pour finir proprement, et à tout l'arrêt.
const GRACE: Duration = Duration::from_secs(3);
pub(super) const ARRET: Duration = Duration::from_secs(25);
/// Après cinq arrêts de suite, il attend un autre code ou l'humain.
const ESSAIS: u32 = 5;
/// Un back-end qui a tenu ce temps repart avec tous ses essais.
const TENU: Duration = Duration::from_secs(60);
/// La socket des messages.
const SOCKET: &str = "carte.sock";
const LIGNE_MAX: u64 = 65_536;

/// Ce que la bibliothèque de Binome pose à côté du code.
const SDK: [(&str, &str); 9] = [
    ("binome.py", include_str!("../sdk/binome.py")),
    (
        "binome_documents.py",
        include_str!("../sdk/binome_documents.py"),
    ),
    ("binome_tunnel.py", include_str!("../sdk/binome_tunnel.py")),
    ("lancer.py", include_str!("../sdk/lancer.py")),
    ("lancer.mjs", include_str!("../sdk/lancer.mjs")),
    (
        "node_modules/binome/index.mjs",
        include_str!("../sdk/binome.mjs"),
    ),
    (
        "node_modules/binome/documents.mjs",
        include_str!("../sdk/documents.mjs"),
    ),
    (
        "node_modules/binome/tunnel.mjs",
        include_str!("../sdk/tunnel.mjs"),
    ),
    (
        "node_modules/binome/package.json",
        r#"{"name":"binome","type":"module","exports":"./index.mjs"}"#,
    ),
];

enum Fin {
    /// Son code ou son manifeste a changé.
    Change,
    Arret,
    /// Plus personne ne s'en sert.
    Repos,
    /// Le programme a fini.
    Fini(Option<i32>),
    /// Il n'a pas pu partir.
    Rate(String),
    Refus(String),
}

/// L'attente avant l'essai `n` (à partir de 1) : 1, 2, 4, 8 secondes.
fn attente(n: u32) -> Duration {
    Duration::from_secs(1 << (n - 1).min(6))
}

pub(super) async fn vivre(room: Weak<Room>, v: Arc<Vivant>) {
    let mut echecs = 0;
    loop {
        let debut = Instant::now();
        let Some(salle) = room.upgrade() else { return };
        let Some((c, b)) = salle.backend_de(&v.carte) else {
            salle.poser_etat(&v, Etat::nouveau(Phase::Arrete, ""));
            return;
        };
        drop(salle);
        let fin = une_fois(&room, &v, &c, &b).await;
        v.couper();
        let Some(salle) = room.upgrade() else { return };
        let poser = |phase, raison: &str| salle.poser_etat(&v, Etat::nouveau(phase, raison));
        let raison = match fin {
            Fin::Change => {
                echecs = 0;
                continue;
            }
            Fin::Arret | Fin::Repos | Fin::Fini(Some(0)) => {
                poser(Phase::Arrete, "");
                return;
            }
            Fin::Refus(droits) => {
                poser(Phase::Refuse, &droits);
                return;
            }
            Fin::Rate(raison) => {
                salle
                    .backends
                    .noter(&v.carte, &format!("[Binome] {raison}"));
                // Recommencer ne changerait rien.
                poser(Phase::Echec, &raison);
                return;
            }
            Fin::Fini(code) => {
                let code = code.map_or(tr!("tué").into(), |c| format!("code {c}"));
                tr!("le programme s'est arrêté ({code})")
            }
        };
        if debut.elapsed() >= TENU {
            echecs = 0;
        }
        echecs += 1;
        let ligne = tr!("[Binome] Arrêt : {raison}.");
        let dit = salle.backends.fin_du_journal(&v.carte, 20);
        salle.backends.noter(&v.carte, &ligne);
        let erreur = Erreur::nouvelle(
            &tr!("Back-end : {raison}."),
            Some("backend"),
            None,
            None,
            Some(&dit),
        );
        crate::cartes::api::signaler(&salle, &v.carte, &c, erreur);
        if echecs >= ESSAIS {
            poser(Phase::Echec, &tr!("{raison}, {ESSAIS} fois de suite"));
            return;
        }
        poser(Phase::Preparation, "nouvel essai");
        drop(salle);
        let mut ordre = v.ordre.subscribe();
        // Un changement n'attend pas ; un arrêt se voit au tour suivant.
        let _ = tokio::time::timeout(attente(echecs), ordre.changed()).await;
    }
}

/// Un lancement, jusqu'à sa fin ; le conteneur est retiré quand il rend la main.
async fn une_fois(room: &Weak<Room>, v: &Arc<Vivant>, c: &Carte, b: &Backend) -> Fin {
    let mien = empreinte(c);
    let mut ordre = v.ordre.subscribe();
    if *ordre.borrow() {
        return Fin::Arret;
    }
    let depart = async {
        demander_les_droits(room, v, c, b).await?;
        preparer(room, v, c, b).await.map_err(Fin::Rate)
    };
    let mut lance = tokio::select! {
        fin = interrompu(room, v, &mut ordre, &mien, None) => return fin,
        l = depart => match l {
            Ok(l) => l,
            Err(fin) => return fin,
        },
    };
    if b.a_son_code() {
        dire(room, v, Phase::Preparation, tr!("Démarrage…"));
    } else {
        // Une image d'ailleurs ne se connecte pas forcément.
        dire(room, v, Phase::Marche, "");
    }
    let pid = lance.enfant.id();
    let fin = tokio::select! {
        fin = interrompu(room, v, &mut ordre, &mien, Some(b)) => fin,
        s = lance.enfant.wait() => Fin::Fini(s.ok().and_then(|s| s.code())),
    };
    signaler(pid, rustix::process::Signal::TERM);
    let _ = tokio::time::timeout(GRACE, lance.enfant.wait()).await;
    signaler(pid, rustix::process::Signal::KILL);
    retirer_conteneur(&lance.retirer).await;
    // Ses dernières lignes disent souvent pourquoi il s'est arrêté.
    for lecteur in lance.lecteurs {
        let _ = tokio::time::timeout(Duration::from_secs(1), lecteur).await;
    }
    fin
}

fn dire(room: &Weak<Room>, v: &Vivant, phase: Phase, raison: &str) {
    if let Some(room) = room.upgrade() {
        room.poser_etat(v, Etat::nouveau(phase, raison));
    }
}

/// Au bout de combien de temps sans usage ce back-end s'éteint.
fn veille(b: &Backend) -> Option<Duration> {
    let minutes = u64::from(b.veille());
    (b.vie == Vie::Vue).then(|| Duration::from_secs(60 * minutes))
}

/// Rend la main quand il faut arrêter ce lancement-ci. `tourne` : le back-end,
/// une fois lancé ; il peut se reposer.
async fn interrompu(
    room: &Weak<Room>,
    v: &Vivant,
    ordre: &mut tokio::sync::watch::Receiver<bool>,
    mien: &str,
    tourne: Option<&Backend>,
) -> Fin {
    let veille = tourne.and_then(veille);
    let mut seconde = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            o = ordre.changed() => {
                if o.is_err() || *ordre.borrow() {
                    return Fin::Arret;
                }
                let Some(room) = room.upgrade() else { return Fin::Arret };
                let suite = room.backend_de(&v.carte);
                if suite.is_none_or(|(c, _)| empreinte(&c) != mien) {
                    return Fin::Change;
                }
            }
            _ = seconde.tick() => {
                if room.upgrade().is_none_or(|r| r.is_closed()) {
                    return Fin::Arret;
                }
                let au_repos = |d| v.usages.lock().unwrap().au_repos(Instant::now(), d);
                if veille.is_some_and(au_repos) {
                    return Fin::Repos;
                }
            }
        }
    }
}

/// Attend l'accord de l'humain pour ce qu'il n'a pas encore permis, et le garde
/// dans la carte.
async fn demander_les_droits(
    room: &Weak<Room>,
    v: &Vivant,
    c: &Carte,
    b: &Backend,
) -> Result<(), Fin> {
    let salle = room.upgrade().ok_or(Fin::Arret)?;
    let en_mots = |droits: &[String]| {
        let mots: Vec<String> = droits.iter().map(|d| droit_en_mots(d)).collect();
        mots.join(", ")
    };
    // Relus : l'accord d'une carte copiée ou remise a pu changer depuis.
    let c = salle
        .backend_de(&v.carte)
        .map_or_else(|| c.clone(), |x| x.0);
    let manquent = droits_manquants(&c, b).map_err(|r| Fin::Refus(en_mots(&r)))?;
    if manquent.is_empty() {
        return Ok(());
    }
    dire(room, v, Phase::Accord, &en_mots(&manquent));
    let titre = tr!(
        "Le back-end de la carte « {} » demande à {}",
        c.element.text.trim(),
        en_mots(&manquent)
    );
    let agent = Instance::principale(c.createur.as_deref().unwrap_or_default());
    let reponse = salle
        .chat()
        .approve(&agent, ApprovalKind::Backend, &titre)
        .await;
    let (cle, mut droits) = match &reponse {
        Ok(()) => ("backendAccorde", c.backend_accorde),
        Err(t) if *t == refuse(&titre) => ("backendRefuse", c.backend_refuse),
        // Annulée (arrêt d'urgence, archivage) : personne n'a répondu.
        Err(_) => return Err(Fin::Arret),
    };
    droits.extend(manquent.iter().cloned());
    let _ = salle.edit(&Actor::system(), tr!("droits du back-end"), |doc| {
        cartes::ecrire_valeur(doc, &v.carte, cle, Some(&json!(droits)))
    });
    reponse.map_err(|_| Fin::Refus(en_mots(&manquent)))
}

struct Lance {
    enfant: tokio::process::Child,
    retirer: AcpCommand,
    lecteurs: [tokio::task::JoinHandle<()>; 2],
    _socket: Tache,
    _documents: pieces::Garde,
    _tunnels: tunnels::Garde,
    _lancement: crate::chat::backend::Lancement,
    _prise: crate::chat::backend::DossierDePrise,
}

async fn preparer(
    room: &Weak<Room>,
    v: &Arc<Vivant>,
    c: &Carte,
    b: &Backend,
) -> Result<Lance, String> {
    let salle = room.upgrade().ok_or(tr!("Le projet est fermé."))?;
    if b.a_son_code() && c.code.backend.trim().is_empty() {
        return Err(tr!("Le champ backend de la carte est vide : son code y va.").into());
    }
    dire(
        room,
        v,
        Phase::Preparation,
        tr!("Préparation du conteneur…"),
    );
    // Son journal ne montre aucun secret, même avant le premier agent.
    salle.chat().ensure_masque().await;
    let ouvrir = |dossier: &Path| {
        let prise = Prise {
            room: Arc::clone(&salle),
            carte: v.carte.clone(),
            manifeste: c.manifeste.clone(),
            dossier: dossier.to_path_buf(),
        };
        poser_le_code(dossier, b, &c.code.backend)?;
        Ok((
            prise.ecouter(SOCKET)?,
            pieces::servir(&prise)?,
            tunnels::servir(&prise)?,
        ))
    };
    let createur = c.createur.as_deref().map(Instance::principale);
    let (lancement, prise, (ecoute, documents, tunnels)) = salle
        .chat()
        .preparer_backend(b, createur.as_ref(), &cle(&v.carte), ouvrir, |etape| {
            dire(room, v, Phase::Preparation, etape)
        })
        .await?;
    let socket = Tache::lancer(ecouter(Weak::clone(room), Arc::clone(v), ecoute));
    let l = &lancement.commande;
    let mut enfant = Command::new(&l.program)
        .args(&l.args)
        .envs(l.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| tr!("Lancement impossible : {e}."))?;
    let lecteurs = [
        suivre(room, v, enfant.stdout.take().expect("tube")),
        suivre(room, v, enfant.stderr.take().expect("tube")),
    ];
    Ok(Lance {
        enfant,
        retirer: lancement.retirer.clone(),
        lecteurs,
        _socket: socket,
        _documents: documents,
        _tunnels: tunnels,
        _lancement: lancement,
        _prise: prise,
    })
}

/// Le code de la carte et la bibliothèque de Binome, que tout le monde peut
/// lire.
fn poser_le_code(prise: &Path, b: &Backend, code: &str) -> std::io::Result<()> {
    let nom = match b.programme {
        Programme::Python => "principal.py",
        Programme::JavaScript => "principal.mjs",
        Programme::Image { .. } | Programme::Hublot { .. } => return Ok(()),
    };
    let dossier = prise.join("code");
    let paquet = dossier.join("node_modules/binome");
    std::fs::create_dir_all(&paquet)?;
    let ouvrir = |chemin: &Path, mode| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(mode))
    };
    for d in [&dossier, &dossier.join("node_modules"), &paquet] {
        ouvrir(d, 0o755)?;
    }
    for (nom, texte) in SDK.into_iter().chain([(nom, code)]) {
        let chemin = dossier.join(nom);
        std::fs::write(&chemin, texte)?;
        ouvrir(&chemin, 0o644)?;
    }
    Ok(())
}

/// Le conteneur s'y connecte. Une seule connexion à la fois : la suivante attend
/// que la première soit finie.
async fn ecouter(room: Weak<Room>, v: Arc<Vivant>, ecoute: UnixListener) {
    while let Ok((flux, _)) = ecoute.accept().await {
        messages::parler(&room, &v, flux).await;
        v.couper();
    }
}

fn suivre(
    room: &Weak<Room>,
    v: &Vivant,
    sortie: impl AsyncRead + Send + Unpin + 'static,
) -> tokio::task::JoinHandle<()> {
    let (room, carte) = (Weak::clone(room), v.carte.clone());
    tokio::spawn(async move {
        let mut sortie = BufReader::new(sortie);
        let mut ligne = Vec::new();
        loop {
            ligne.clear();
            let mut bornee = (&mut sortie).take(LIGNE_MAX);
            match bornee.read_until(b'\n', &mut ligne).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let Some(room) = room.upgrade() else { return };
            let texte = String::from_utf8_lossy(&ligne);
            let texte = room
                .chat()
                .masque()
                .mask(texte.trim_end_matches(['\n', '\r']));
            room.backends.noter(&carte, &texte);
        }
    })
}

/// Ce que reçoit un back-end qui se connecte : sa carte, comme sa page.
pub(super) fn depart(room: &Room, carte: &str) -> Option<serde_json::Value> {
    let (c, _) = room.backend_de(carte)?;
    let parametres = room.read(|doc| modeles::valeurs(doc, carte));
    Some(json!({
        "evenement": "depart",
        "carte": { "id": carte, "titre": c.element.text.trim() },
        "etat": c.etat,
        "parametres": parametres,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_backend_that_follows_its_page_goes_to_sleep() {
        let v = |b: serde_json::Value| veille(&Backend::lire(&b).unwrap());
        let dort = json!({ "hublot": {}, "veille": 5 });
        assert_eq!(v(dort), Some(Duration::from_secs(300)));
        let reste = json!({ "langage": "python", "vie": "toujours" });
        assert_eq!(v(reste), None);
    }

    /// Une demande annulée (arrêt d'urgence, archivage) n'est pas un refus.
    #[tokio::test]
    async fn a_question_nobody_answers_is_not_a_refusal() {
        let backend = json!({ "langage": "python", "reseau": true });
        let (_d, room, id) = super::super::tests::banc(backend);
        let (c, b) = room.backend_de(&id).unwrap();
        let (v, faible) = (Vivant::nouveau(&id), Arc::downgrade(&room));
        let question = demander_les_droits(&faible, &v, &c, &b);
        let mut question = std::pin::pin!(question);
        let court = tokio::time::timeout(Duration::from_millis(50), &mut question);
        assert!(court.await.is_err(), "elle attend l'humain");
        room.chat().emergency_stop();
        let fin = tokio::time::timeout(Duration::from_secs(10), question).await;
        assert!(matches!(fin, Ok(Err(Fin::Arret))));
        let c = room.backend_de(&id).unwrap().0;
        assert_eq!(c.backend_refuse, Vec::<String>::new());
    }

    #[test]
    fn each_try_waits_longer() {
        assert_eq!(
            [1, 2, 3, 4, 9].map(|n| attente(n).as_secs()),
            [1, 2, 4, 8, 64]
        );
    }

    #[test]
    fn the_code_and_its_library_are_readable_by_all() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let b = |v| Backend::lire(&v).unwrap();
        poser_le_code(d.path(), &b(json!({ "image": "a" })), "x").unwrap();
        assert!(!d.path().join("code").exists());
        poser_le_code(d.path(), &b(json!({ "langage": "javascript" })), "x").unwrap();
        poser_le_code(d.path(), &b(json!({ "langage": "python" })), "y").unwrap();
        let mode = |n: &str| d.path().join(n).metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("code"), 0o755);
        assert_eq!(mode("code/node_modules/binome"), 0o755);
        assert_eq!(mode("code/node_modules/binome/index.mjs"), 0o644);
        let lu = |n: &str| std::fs::read_to_string(d.path().join(n)).unwrap();
        assert_eq!(
            (lu("code/principal.mjs"), lu("code/principal.py")),
            ("x".into(), "y".into())
        );
    }
}
