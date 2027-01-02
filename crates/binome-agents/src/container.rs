//! Faire tourner les agents dans un conteneur Podman ou Docker.
//!
//! Chaque session ACP d'un projet tourne dans un conteneur où l'agent est
//! root, avec comme seul dossier du PC le dossier de travail du projet, monté
//! sur `/projet`. Le conteneur partage le réseau du PC (`--network host`) :
//! les modèles locaux et le moteur Binome restent joignables. Voir
//! `docs/conteneurs.md`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use binome_langue::tr;
use serde::Serialize;
use tokio::process::Command;

use binome_core::recettes::{Outil, Recettes};

use crate::acp::AcpCommand;
use crate::barriere::Barriere;
use crate::catalog::{Archive, ContainerRecipe};
use crate::detect;
use crate::versions::{Choisies, exact};

/// Le pont MCP installé dans l'image (`/usr/local/bin/binome-mcp <url> <jeton>`).
pub const MCP_BRIDGE: &str = include_str!("binome-mcp.js");

/// Le relais du réseau filtré installé dans l'image
/// (`/usr/local/bin/binome-relais <programme> <arguments…>`) : il ouvre les
/// ports locaux du conteneur vers les sockets du moteur, puis lance le
/// programme.
pub const RELAY: &str = include_str!("binome-relais.js");

/// L'écran d'une application à fenêtre, en shell (voir `docs/apercu.md` § 4) :
/// dans l'image des recettes, ou sur le PC quand les conteneurs sont coupés.
pub const ECRAN: &str = include_str!("binome-ecran.sh");
/// Ce qu'il faut à [`ECRAN`] : TigerVNC, un gestionnaire de fenêtres, de quoi
/// voir la première fenêtre, des polices, et OpenGL par le processeur.
const PAQUETS_ECRAN: [&str; 6] = [
    "fonts-dejavu-core",
    "libgl1-mesa-dri",
    "openbox",
    "tigervnc-standalone-server",
    "x11-utils",
    "xauth",
];
/// La socket de l'écran, dans [`SOCKET_MOUNT`].
pub const SCREEN_SOCKET: &str = "ecran.sock";

/// Ce qu'on lit du journal d'un service.
const LIGNES_LUES: &str = "2000";

/// Délai de construction d'une image : le premier lancement télécharge Node et
/// les paquets du harness.
pub const BUILD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeKind {
    Podman,
    Docker,
}

/// Un moteur de conteneurs trouvé sur le PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Runtime {
    pub kind: RuntimeKind,
    pub path: PathBuf,
    /// Celui qui tourne dans un conteneur de ce moteur : `kind` est alors le
    /// sien, et `path` reste la commande de l'ordinateur.
    #[serde(skip)]
    pub dedans: Option<Dedans>,
    /// Ce qui sépare ses conteneurs du noyau (voir [`crate::barriere`]).
    #[serde(skip)]
    pub barriere: Option<Barriere>,
}

/// Le chemin vers un moteur qui tourne dans un conteneur (voir
/// `docs/conteneur-de-projet.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dedans {
    pub conteneur: String,
    /// Ce qui, dans ce conteneur, lance la suite au bon endroit.
    pub entree: Vec<String>,
}

impl Runtime {
    /// Un moteur de l'ordinateur.
    pub fn new(kind: RuntimeKind, path: PathBuf) -> Self {
        Runtime {
            kind,
            path,
            dedans: None,
            barriere: None,
        }
    }

    /// Une commande de ce moteur.
    pub fn commande(&self, mut args: Vec<String>) -> AcpCommand {
        if let Some(barriere) = &self.barriere
            && args.first().is_some_and(|a| a == "run")
        {
            args.splice(0..0, barriere.options(&args));
        }
        if self.dedans.is_some() {
            return self.voisin(self.kind.command(), args, &[]);
        }
        AcpCommand {
            program: self.path.clone(),
            args,
            env: vec![],
        }
    }

    /// `programme`, là où tourne ce moteur. Les `variables` passent par leur
    /// nom : leur valeur, prise dans l'environnement de la commande,
    /// n'apparaît pas dans sa ligne.
    pub fn voisin(&self, programme: &str, args: Vec<String>, variables: &[&str]) -> AcpCommand {
        let mut commande = AcpCommand {
            program: programme.into(),
            args,
            env: vec![],
        };
        if let Some(dedans) = &self.dedans {
            let mut avant = ["exec", "-i"].map(String::from).to_vec();
            for v in variables {
                avant.extend(["-e", v].map(String::from));
            }
            avant.push(dedans.conteneur.clone());
            avant.extend(dedans.entree.iter().cloned());
            avant.push(programme.into());
            commande.program = self.path.clone();
            commande.args.splice(0..0, avant);
        }
        commande
    }
}

/// Le choix de l'humain (réglage « Conteneurs »).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RuntimeChoice {
    /// Podman s'il est installé, sinon Docker.
    #[default]
    Auto,
    Podman,
    Docker,
    /// Sur le PC, sans conteneur.
    Off,
}

impl RuntimeKind {
    /// Nom de la commande.
    fn command(self) -> &'static str {
        match self {
            RuntimeKind::Podman => "podman",
            RuntimeKind::Docker => "docker",
        }
    }

    /// Nom pour les messages.
    fn title(self) -> &'static str {
        match self {
            RuntimeKind::Podman => "Podman",
            RuntimeKind::Docker => "Docker",
        }
    }
}

/// Cherche Podman puis Docker dans `dirs`.
pub fn find_runtimes(dirs: &[PathBuf]) -> Vec<Runtime> {
    [RuntimeKind::Podman, RuntimeKind::Docker]
        .into_iter()
        .filter_map(|kind| {
            detect::find_command(kind.command(), dirs).map(|path| Runtime::new(kind, path))
        })
        .collect()
}

/// Le moteur à utiliser, ou `None` pour lancer directement sur le PC.
pub fn pick(runtimes: &[Runtime], choice: RuntimeChoice) -> Result<Option<Runtime>, String> {
    let of_kind = |kind: RuntimeKind| runtimes.iter().find(|r| r.kind == kind).cloned();
    let missing = |kind: RuntimeKind| {
        tr!(
            "{} n'est pas installé : installe-le, ou choisis un autre moteur ou « Sur le PC, sans conteneur » dans les Réglages.",
            kind.title()
        )
    };
    match choice {
        RuntimeChoice::Off => Ok(None),
        RuntimeChoice::Podman => of_kind(RuntimeKind::Podman)
            .map(Some)
            .ok_or_else(|| missing(RuntimeKind::Podman)),
        RuntimeChoice::Docker => of_kind(RuntimeKind::Docker)
            .map(Some)
            .ok_or_else(|| missing(RuntimeKind::Docker)),
        RuntimeChoice::Auto => of_kind(RuntimeKind::Podman)
            .or_else(|| of_kind(RuntimeKind::Docker))
            .map(Some)
            .ok_or_else(|| {
                tr!("Aucun moteur de conteneurs trouvé : installe Podman (ou Docker), ou choisis « Sur le PC, sans conteneur » dans les Réglages.").to_string()
            }),
    }
}

/// Empreinte FNV-1a 64 bits : stable d'une version à l'autre (contrairement à
/// `DefaultHasher`), ce qui garde le nom des images.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Le début de toutes les images : Node, Python, Git et les outils de base.
/// `uv` donne `uvx`, qui lance la plupart des serveurs MCP écrits en Python.
const BASE: &str = "FROM docker.io/library/node:22-bookworm-slim\n\
    RUN apt-get update \\\n \
    && apt-get install -y --no-install-recommends git curl ca-certificates python3 python3-pip python3-venv ripgrep jq procps \\\n \
    && rm -rf /var/lib/apt/lists/* \\\n \
    && pip3 install --break-system-packages --no-cache-dir uv\n";

/// La fin de toutes les images : le pont MCP, le relais réseau et le dossier
/// de travail.
fn image_end() -> String {
    format!(
        "COPY binome-mcp.js /usr/local/bin/binome-mcp\n\
         RUN chmod +x /usr/local/bin/binome-mcp\n\
         COPY binome-relais.js /usr/local/bin/binome-relais\n\
         RUN chmod +x /usr/local/bin/binome-relais\n\
         LABEL fr.binome.pont={bridge:016x}\n\
         LABEL fr.binome.relais={relay:016x}\n\
         WORKDIR /projet\n\
         ENV HOME=/root\n",
        bridge = fnv1a(MCP_BRIDGE.as_bytes()),
        relay = fnv1a(RELAY.as_bytes()),
    )
}

/// Podman dans un conteneur de Binome (voir `docs/conteneurs.md`), comme dans
/// l'image `quay.io/podman/stable` : un compte sans droits, ses identifiants
/// pris dans ceux du conteneur, et les espaces du conteneur gardés tels quels.
/// Le réseau est donc celui du conteneur, filtré ou non.
const PODMAN: &str = "RUN apt-get update && apt-get install -y --no-install-recommends podman fuse-overlayfs uidmap crun && rm -rf /var/lib/apt/lists/* \\\n \
    && useradd -m podman \\\n \
    && printf 'podman:1:999\\npodman:1001:64535\\n' | tee /etc/subuid > /etc/subgid \\\n \
    && printf '[containers]\\nnetns=\"host\"\\nuserns=\"host\"\\nipcns=\"host\"\\nutsns=\"host\"\\ncgroupns=\"host\"\\ncgroups=\"disabled\"\\nlog_driver=\"k8s-file\"\\n[engine]\\ncgroup_manager=\"cgroupfs\"\\nevents_logger=\"file\"\\nruntime=\"crun\"\\n' > /etc/containers/containers.conf \\\n \
    && printf '[storage]\\ndriver=\"overlay\"\\n[storage.options.overlay]\\nmount_program=\"/usr/bin/fuse-overlayfs\"\\n' > /etc/containers/storage.conf \\\n \
    && printf '#!/bin/sh\\nexport HOME=/home/podman USER=podman XDG_RUNTIME_DIR=/tmp/podman\\ninstall -d -o podman -g podman -m 700 $XDG_RUNTIME_DIR\\nexec setpriv --reuid podman --regid podman --init-groups /usr/bin/podman \"$@\"\\n' > /usr/local/bin/podman \\\n \
    && chmod +x /usr/local/bin/podman\n";

fn podman_dedans(nested: bool) -> &'static str {
    if nested { PODMAN } else { "" }
}

/// Pose le programme d'une archive dans l'image sous le nom `program`, si sa
/// somme est la bonne.
fn poser_archive(archive: &Archive, program: &str) -> String {
    let Archive {
        version,
        membre,
        amd64,
        arm64,
    } = archive;
    format!(
        "RUN set -e; case \"$(dpkg --print-architecture)\" in \\\n \
         amd64) adresse={} somme={} ;; \\\n \
         arm64) adresse={} somme={} ;; \\\n \
         *) echo \"{program} {version} : ni amd64, ni arm64\" >&2; exit 1 ;; \\\n \
         esac; d=$(mktemp -d); \\\n \
         curl -fsSL --proto =https --retry 3 -o \"$d/archive\" \"$adresse\"; \\\n \
         echo \"$somme  $d/archive\" | sha256sum -c -; \\\n \
         tar -xzf \"$d/archive\" -C \"$d\" {membre}; \\\n \
         install -m 755 \"$d/{membre}\" /usr/local/bin/{program}; rm -r \"$d\"\n",
        amd64.0, amd64.1, arm64.0, arm64.1,
    )
}

/// Le `Containerfile` de l'image d'un harness ; `nested` : avec Podman dedans ;
/// `versions` : celles que l'humain a choisies (voir [`crate::versions`]).
pub fn containerfile(recipe: &ContainerRecipe, nested: bool, versions: &Choisies) -> String {
    let paquets: Vec<_> = recipe.packages.iter().map(|p| exact(p, versions)).collect();
    let harness = match &recipe.archive {
        Some(archive) => poser_archive(archive, recipe.program),
        None => format!("RUN npm install -g {}\n", paquets.join(" ")),
    };
    format!("{BASE}{}{harness}{}", podman_dedans(nested), image_end())
}

/// Le `Containerfile` où tournent les recettes d'un projet (voir
/// `docs/apercu.md`) : la base, les outils et les paquets qu'il demande, sans
/// harness ni compte.
pub fn recettes_containerfile(recettes: &Recettes, nested: bool) -> String {
    let mut paquets: Vec<&str> = Vec::new();
    let mut lignes = podman_dedans(nested).to_string();
    if recettes.recettes.values().any(|r| r.ecran) {
        paquets.extend(PAQUETS_ECRAN);
        lignes.push_str(&format!(
            "COPY binome-ecran.sh /usr/local/bin/binome-ecran\n\
             RUN chmod +x /usr/local/bin/binome-ecran\n\
             LABEL fr.binome.ecran={:016x}\n",
            fnv1a(ECRAN.as_bytes())
        ));
    }
    for outil in &recettes.outils {
        match outil {
            Outil::Rust => {
                paquets.extend(["build-essential", "pkg-config"]);
                // Les outils vont dans l'image ; ce que télécharge Cargo va
                // dans /root, gardé d'un lancement à l'autre.
                lignes.push_str(
                    "ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:$PATH\n\
                     RUN curl -fsSL https://sh.rustup.rs | CARGO_HOME=/usr/local/cargo sh -s -- -y --no-modify-path --profile default --target wasm32-unknown-unknown\n",
                );
            }
            Outil::C => paquets.extend(["build-essential", "cmake"]),
            Outil::Just => lignes.push_str("RUN npm install -g rust-just\n"),
        }
    }
    paquets.extend(recettes.paquets.iter().map(String::as_str));
    paquets.sort_unstable();
    paquets.dedup();
    let apt = if paquets.is_empty() {
        String::new()
    } else {
        format!(
            "RUN apt-get update && apt-get install -y --no-install-recommends {} && rm -rf /var/lib/apt/lists/*\n",
            paquets.join(" ")
        )
    };
    format!("{BASE}{apt}{lignes}{}", image_end())
}

/// `binome-<nom>:<12 chiffres de l'empreinte du Containerfile>`.
pub(crate) fn tag_of(name: &str, containerfile: &str) -> String {
    let hash = format!("{:016x}", fnv1a(containerfile.as_bytes()));
    format!("binome-{name}:{}", &hash[..12])
}

/// Nom de l'image : `binome-<harness>:<12 hex du Containerfile>`. Il change
/// avec la recette : l'image se reconstruit.
pub fn image_tag(
    harness_id: &str,
    recipe: &ContainerRecipe,
    nested: bool,
    versions: &Choisies,
) -> String {
    tag_of(harness_id, &containerfile(recipe, nested, versions))
}

/// S'assure que l'image du harness existe, la construit sinon, et rend son nom.
/// `progress` reçoit les étapes longues (la construction).
pub async fn ensure_image(
    runtime: &Runtime,
    harness_id: &str,
    recipe: &ContainerRecipe,
    nested: bool,
    versions: &Choisies,
    progress: impl Fn(&str),
) -> Result<String, String> {
    let texte = containerfile(recipe, nested, versions);
    ensure_image_within(runtime, harness_id, &texte, progress, BUILD_TIMEOUT).await
}

/// Une construction à la fois par image : deux agents du même harness qui
/// démarrent ensemble n'en lancent qu'une.
fn build_lock(tag: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut locks = LOCKS.get_or_init(Mutex::default).lock().unwrap();
    Arc::clone(locks.entry(tag.to_string()).or_default())
}

/// Comme [`ensure_image`], pour ce `Containerfile` et ce délai.
pub async fn ensure_image_within(
    runtime: &Runtime,
    harness_id: &str,
    containerfile: &str,
    progress: impl Fn(&str),
    timeout: Duration,
) -> Result<String, String> {
    ensure_built(runtime, harness_id, containerfile, progress, timeout).await
}

/// Podman dans un conteneur demande que le moteur du PC soit Podman : Docker
/// interdit de lui-même les espaces dont il a besoin.
pub fn check_nested(runtime: &Runtime, nested: bool) -> Result<(), String> {
    if nested && runtime.kind != RuntimeKind::Podman {
        return Err(tr!("« Podman dans les conteneurs » demande Podman comme moteur : change-le, ou coupe ce réglage.").into());
    }
    Ok(())
}

/// L'image des recettes d'un projet, construite si elle manque.
pub async fn ensure_recettes_image(
    runtime: &Runtime,
    recettes: &Recettes,
    nested: bool,
    progress: impl Fn(&str),
) -> Result<String, String> {
    let texte = recettes_containerfile(recettes, nested);
    ensure_built(runtime, "recettes", &texte, progress, BUILD_TIMEOUT).await
}

/// L'image des documents peut peser 1 Go : elle a plus de temps.
pub const DOCUMENTS_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Les réglages de LibreOffice pour convertir un document venu d'on ne sait
/// où : aucune macro, et rien ne se cherche ailleurs (une image, une page).
pub const PROFIL_DOCUMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop></item><item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop></item><item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop></item><item oor:path="/org.openoffice.Office.Writer/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>0</value></prop></item></oor:items>"#;

/// Où l'image garde ce profil ; chaque conversion en prend une copie.
const PROFIL_IMAGE: &str = "/usr/local/share/binome/profil";
/// Où le dossier qui ne contient que le document est monté.
pub const DOCUMENT_MOUNT: &str = "/document";

/// Le `Containerfile` où LibreOffice convertit les documents de bureau (voir
/// `docs/fichier.md` § 5) : ni Node, ni harness, ni pont.
pub fn documents_containerfile() -> String {
    format!(
        "FROM docker.io/library/debian:bookworm-slim\n\
         RUN apt-get update \\\n \
         && apt-get install -y --no-install-recommends libreoffice-writer-nogui libreoffice-calc-nogui libreoffice-impress-nogui poppler-utils fonts-liberation2 fonts-crosextra-carlito fonts-crosextra-caladea fonts-dejavu-core fonts-noto-core fonts-noto-cjk fonts-noto-color-emoji \\\n \
         && rm -rf /var/lib/apt/lists/*\n\
         RUN mkdir -p {PROFIL_IMAGE}/user && printf '%s' '{PROFIL_DOCUMENTS}' > {PROFIL_IMAGE}/user/registrymodifications.xcu\n"
    )
}

/// Le nom de l'image des documents.
pub fn documents_tag() -> String {
    tag_of("documents", &documents_containerfile())
}

/// L'image des documents, si elle est là. La construire se demande : elle est
/// lourde.
pub async fn documents_image(runtime: &Runtime) -> Result<Option<String>, String> {
    let tag = documents_tag();
    Ok(has_image(runtime, &tag).await?.then_some(tag))
}

/// La même, construite si elle manque.
pub async fn ensure_documents_image(runtime: &Runtime) -> Result<String, String> {
    let texte = documents_containerfile();
    ensure_built(runtime, "documents", &texte, |_| {}, DOCUMENTS_TIMEOUT).await
}

/// Les options de LibreOffice pour convertir `document` en PDF dans `sortie`,
/// avec le profil à l'adresse `profil`.
pub fn conversion_args(profil: &str, sortie: &str, document: &str) -> Vec<String> {
    let profil = format!("-env:UserInstallation={profil}");
    [
        profil.as_str(),
        "--headless",
        "--nologo",
        "--nodefault",
        "--norestore",
        "--nolockcheck",
        "--convert-to",
        "pdf",
        "--outdir",
        sortie,
        document,
    ]
    .map(String::from)
    .to_vec()
}

/// `<moteur> run …` : convertit l'unique document de `dossier` (nommé `nom`)
/// et écrit le PDF sur sa sortie. Le conteneur n'a ni réseau, ni droits, ni
/// rien du PC où écrire.
pub fn documents_command(
    runtime: &Runtime,
    image: &str,
    name: &str,
    dossier: &Path,
    nom: &str,
    options: &RunOptions,
) -> AcpCommand {
    let mut args = isole(runtime, name, options);
    args.push("-v".into());
    args.push(format!("{}:{DOCUMENT_MOUNT}:ro", dossier.display()));
    args.extend(["-w", "/tmp", "-e", "HOME=/tmp", image, "sh", "-c"].map(String::from));
    args.push(format!(
        "cp -r {PROFIL_IMAGE} /tmp/profil && soffice \"$@\" >&2 && cat /tmp/sortie/*.pdf"
    ));
    args.push("sh".into());
    args.extend(conversion_args(
        "file:///tmp/profil",
        "/tmp/sortie",
        &format!("{DOCUMENT_MOUNT}/{nom}"),
    ));
    lancement(runtime, args, options)
}

/// Le début d'un `run` où rien de ce qui s'exécute n'est de confiance : ni
/// réseau, ni droits, ni rien où écrire hors de `/tmp`.
pub(crate) fn isole(runtime: &Runtime, name: &str, options: &RunOptions) -> Vec<String> {
    let mut args: Vec<String> = ["run", "--rm", "--init", "--name", name, "--label"]
        .map(String::from)
        .to_vec();
    args.push(format!("{PROJECT_LABEL}={}", options.project));
    args.extend(
        [
            "--network",
            "none",
            "--security-opt",
            "label=disable",
            "--security-opt",
            "no-new-privileges",
            "--cap-drop",
            "ALL",
            "--read-only",
            "--tmpfs",
            "/tmp",
        ]
        .map(String::from),
    );
    args.extend(limites(runtime, options));
    args
}

/// Où l'image à retoucher et le script sont montés, en lecture.
pub const IMAGE_MOUNT: &str = "/image";
/// L'image à retoucher, dans son dossier.
pub const IMAGE_ENTREE: &str = "entree.png";
/// Le script, dans le même dossier.
pub const IMAGE_SCRIPT: &str = "script";

/// Le `Containerfile` où tournent les scripts de retouche (voir
/// `docs/images.md` § 3) : ImageMagick et Python, rien d'autre.
pub fn images_containerfile() -> String {
    "FROM docker.io/library/debian:bookworm-slim\n\
     RUN apt-get update \\\n \
     && apt-get install -y --no-install-recommends imagemagick python3 python3-pil python3-numpy python3-skimage fonts-dejavu-core fonts-urw-base35 \\\n \
     && rm -rf /var/lib/apt/lists/*\n"
        .into()
}

/// Le nom de l'image des scripts de retouche.
pub fn images_tag() -> String {
    tag_of("images", &images_containerfile())
}

/// L'image des scripts de retouche, construite si elle manque ; `progress`
/// est alors prévenu.
pub async fn ensure_images_image(
    runtime: &Runtime,
    progress: impl Fn(&str),
) -> Result<String, String> {
    let texte = images_containerfile();
    ensure_built(runtime, "images", &texte, progress, DOCUMENTS_TIMEOUT).await
}

/// `<moteur> run …` : lance le script de `dossier` par `programme` (`sh` ou
/// `python3`) et écrit sur sa sortie l'image qu'il a rangée dans `$SORTIE`,
/// d'extension `extension`.
pub fn images_command(
    runtime: &Runtime,
    image: &str,
    name: &str,
    dossier: &Path,
    (programme, extension): (&str, &str),
    options: &RunOptions,
) -> AcpCommand {
    let mut args = isole(runtime, name, options);
    args.push("-v".into());
    args.push(format!("{}:{IMAGE_MOUNT}:ro", dossier.display()));
    args.extend(["-w", "/tmp", "-e", "HOME=/tmp", "-e"].map(String::from));
    args.push(format!("ENTREE={IMAGE_MOUNT}/{IMAGE_ENTREE}"));
    args.push("-e".into());
    args.push(format!("SORTIE=/tmp/sortie.{extension}"));
    args.extend([image, "sh", "-c"].map(String::from));
    args.push(format!(
        "{programme} {IMAGE_MOUNT}/{IMAGE_SCRIPT} >&2 && cat \"$SORTIE\""
    ));
    lancement(runtime, args, options)
}

async fn ensure_built(
    runtime: &Runtime,
    name: &str,
    containerfile: &str,
    progress: impl Fn(&str),
    timeout: Duration,
) -> Result<String, String> {
    ensure_built_with(runtime, name, containerfile, &[], progress, timeout).await
}

/// `fichiers` : ce que le `Containerfile` copie en plus, par chemin. Leur
/// contenu ne compte dans le nom de l'image que s'il y est dit.
pub(crate) async fn ensure_built_with(
    runtime: &Runtime,
    name: &str,
    containerfile: &str,
    fichiers: &[(&str, String)],
    progress: impl Fn(&str),
    timeout: Duration,
) -> Result<String, String> {
    let tag = tag_of(name, containerfile);
    let lock = build_lock(&tag);
    let _building = lock.lock().await;
    if has_image(runtime, &tag).await? {
        return Ok(tag);
    }
    progress(&tr!("Construction de l'image {tag}…"));
    build_image(runtime, &tag, containerfile, fichiers, &[], timeout).await?;
    Ok(tag)
}

/// Refait une image sans rien reprendre de l'ancienne, qui garde son nom
/// jusqu'à ce que la neuve soit prête.
pub(crate) async fn rebuild_image(
    runtime: &Runtime,
    tag: &str,
    containerfile: &str,
    timeout: Duration,
) -> Result<(), String> {
    let lock = build_lock(tag);
    let _building = lock.lock().await;
    let neuve = ["--pull", "--no-cache"];
    build_image(runtime, tag, containerfile, &[], &neuve, timeout).await
}

fn cannot_run(runtime: &Runtime, e: &std::io::Error) -> String {
    tr!("Impossible de lancer {} : {e}", runtime.path.display())
}

/// `<moteur> image inspect <image>` réussit-il ?
pub async fn has_image(runtime: &Runtime, tag: &str) -> Result<bool, String> {
    let inspecter = runtime.commande(["image", "inspect", tag].map(String::from).to_vec());
    let mut command = Command::new(&inspecter.program);
    command
        .args(&inspecter.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = detect::spawn(&mut command)
        .await
        .map_err(|e| cannot_run(runtime, &e))?;
    let status = child.wait().await.map_err(|e| cannot_run(runtime, &e))?;
    Ok(status.success())
}

/// Construit l'image dans un dossier temporaire qui contient le
/// `Containerfile` et le pont MCP.
async fn build_image(
    runtime: &Runtime,
    tag: &str,
    containerfile: &str,
    fichiers: &[(&str, String)],
    options: &[&str],
    timeout: Duration,
) -> Result<(), String> {
    let context = tempfile::tempdir().map_err(|e| tr!("Dossier de construction : {e}"))?;
    let file = context.path().join("Containerfile");
    std::fs::write(&file, containerfile)
        .and_then(|()| std::fs::write(context.path().join("binome-mcp.js"), MCP_BRIDGE))
        .and_then(|()| std::fs::write(context.path().join("binome-relais.js"), RELAY))
        .and_then(|()| std::fs::write(context.path().join("binome-ecran.sh"), ECRAN))
        .and_then(|()| {
            fichiers.iter().try_for_each(|(chemin, texte)| {
                let chemin = context.path().join(chemin);
                std::fs::create_dir_all(chemin.parent().unwrap_or(context.path()))?;
                std::fs::write(chemin, texte)
            })
        })
        .map_err(|e| tr!("Dossier de construction : {e}"))?;
    let mut command = Command::new(&runtime.path);
    // `-f` : Docker ne cherche pas `Containerfile` tout seul.
    command
        .arg("build")
        .args(options)
        .args(["-t", tag, "-f"])
        .arg(&file)
        .arg(context.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = detect::spawn(&mut command)
        .await
        .map_err(|e| cannot_run(runtime, &e))?;
    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Err(_) => {
            return Err(tr!(
                "La construction de l'image {tag} n'est pas terminée après {} secondes.",
                timeout.as_secs()
            ));
        }
        Ok(Err(e)) => return Err(cannot_run(runtime, &e)),
        Ok(Ok(output)) => output,
    };
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    })
    .into_owned();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(10)..].join(" / ");
    Err(tr!(
        "La construction de l'image {tag} a échoué ({}) : {tail}",
        output.status
    ))
}

/// Le dossier qui garde la copie de la configuration d'un harness, monté sur
/// `/root` : `<racine des projets>/.conteneurs/<harness>/home`.
pub fn home_copy(root: &Path, harness_id: &str) -> PathBuf {
    root.join(".conteneurs").join(harness_id).join("home")
}

/// Copie `config` (chemins relatifs à `home_pc`) vers `dest`, sans jamais
/// toucher au PC : seuls les fichiers absents de la copie ou plus récents sur
/// le PC sont copiés ; les liens symboliques et les chemins absents sont
/// ignorés. Une erreur sur un fichier est notée et n'arrête pas le reste : la
/// session démarre avec ce qui a pu être copié. Le fichier `sauf` est laissé à
/// [`crate::connexion`].
pub fn sync_config(home_pc: &Path, dest: &Path, config: &[&str], sauf: Option<&str>) {
    for rel in config {
        sync_entry(home_pc, dest, Path::new(rel), sauf.map(Path::new));
    }
}

fn sync_entry(home_pc: &Path, dest: &Path, rel: &Path, sauf: Option<&Path>) {
    if sauf == Some(rel) {
        return;
    }
    let src = home_pc.join(rel);
    let Ok(meta) = std::fs::symlink_metadata(&src) else {
        return;
    };
    if meta.is_dir() {
        if let Err(e) = real_dir(dest, rel) {
            tracing::warn!("configuration du conteneur : {} : {e}", rel.display());
            return;
        }
        let Ok(entries) = std::fs::read_dir(&src) else {
            return;
        };
        for entry in entries.flatten() {
            sync_entry(home_pc, dest, &rel.join(entry.file_name()), sauf);
        }
    } else if meta.is_file() {
        let target = dest.join(rel);
        if !is_newer(&meta, &target) {
            return;
        }
        if let Err(e) = copy_file(&src, dest, rel) {
            tracing::warn!("configuration du conteneur : {} : {e}", rel.display());
        }
    }
}

/// Le fichier du PC est-il à copier : absent de la copie, ou plus récent ?
pub(crate) fn is_newer(src: &std::fs::Metadata, target: &Path) -> bool {
    let Ok(copy) = std::fs::symlink_metadata(target) else {
        return true;
    };
    // Un lien n'est pas une copie : il est remplacé.
    if copy.is_symlink() {
        return true;
    }
    match (src.modified(), copy.modified()) {
        (Ok(src), Ok(copy)) => src > copy,
        _ => false,
    }
}

/// Crée `dest/rel` en vérifiant que chaque dossier est un vrai dossier. La
/// copie est partagée avec le conteneur, où l'agent est root : un lien
/// symbolique qu'il y aurait posé ne doit pas rediriger nos écritures hors de
/// la copie.
pub(crate) fn real_dir(dest: &Path, rel: &Path) -> std::io::Result<PathBuf> {
    let mut path = dest.to_path_buf();
    std::fs::create_dir_all(&path)?;
    for part in rel.components() {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                std::fs::remove_file(&path)?;
                std::fs::create_dir(&path)?;
            }
            Err(_) => std::fs::create_dir(&path)?,
        }
    }
    Ok(path)
}

fn copy_file(src: &Path, dest: &Path, rel: &Path) -> std::io::Result<()> {
    if let Some(parent) = rel.parent() {
        real_dir(dest, parent)?;
    }
    let target = dest.join(rel);
    if std::fs::symlink_metadata(&target).is_ok_and(|m| m.is_symlink()) {
        std::fs::remove_file(&target)?;
    }
    std::fs::copy(src, &target).map(|_| ())
}

/// Nom du conteneur d'une session : `binome-<projet>-<agent>-<suffixe>`,
/// réduit aux caractères que Docker et Podman acceptent.
pub fn container_name(project: &str, agent: &str, suffix: &str) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| c.to_ascii_lowercase())
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() || "_.-".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect()
    };
    let short = |text: &str| clean(text).chars().take(20).collect::<String>();
    format!(
        "binome-{}-{}-{}",
        short(project),
        short(agent),
        clean(suffix)
    )
}

/// Un dossier du PC monté dans le conteneur (dossier supplémentaire).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// Chemin absolu sur le PC.
    pub host: PathBuf,
    /// Chemin dans le conteneur (`/dossiers/<nom>`).
    pub target: String,
    /// Lecture et écriture ; sinon, lecture seule (`:ro`).
    pub write: bool,
}

/// Les valeurs de `-v` des dossiers supplémentaires : `hôte:cible`, suivi de
/// `ro` pour la lecture seule et, avec Podman sous SELinux, de `z` (le
/// dossier est réétiqueté pour être lisible du conteneur).
pub fn volumes(kind: RuntimeKind, mounts: &[Mount], selinux: bool) -> Vec<String> {
    mounts
        .iter()
        .map(|m| {
            let mut options = Vec::new();
            if !m.write {
                options.push("ro");
            }
            if selinux && kind == RuntimeKind::Podman {
                options.push("z");
            }
            let mut volume = format!("{}:{}", m.host.display(), m.target);
            if !options.is_empty() {
                volume.push(':');
                volume.push_str(&options.join(","));
            }
            volume
        })
        .collect()
}

/// SELinux est-il actif sur ce PC ?
#[mutants::skip] // dépend de la machine : la règle est vérifiée par `selinux_at`
pub fn selinux_enabled() -> bool {
    selinux_at(Path::new("/sys/fs/selinux"))
}

/// SELinux est actif (en mode strict ou permissif) quand son système de
/// fichiers, monté sur `dir`, a un fichier `enforce`.
fn selinux_at(dir: &Path) -> bool {
    dir.join("enforce").exists()
}

/// L'étiquette posée sur chaque conteneur d'agent, avec l'id de son projet :
/// l'arrêt d'urgence retrouve ainsi les conteneurs de Binome.
pub const PROJECT_LABEL: &str = "fr.binome.projet";

/// Où le dossier des sockets du moteur est monté dans le conteneur.
pub const SOCKET_MOUNT: &str = "/run/binome";
/// La socket du proxy filtrant, dans ce dossier.
pub const PROXY_SOCKET: &str = "proxy.sock";
/// Le port du proxy dans le conteneur, sauf s'il est déjà relayé.
const PROXY_PORT: u16 = 3128;
/// Ce qui ne passe jamais par le proxy : les ports locaux relayés.
const NO_PROXY: &str = "localhost,127.0.0.1,::1";

/// La socket par où le moteur joint l'application qui tourne dans un
/// conteneur sans réseau.
pub const APP_SOCKET: &str = "app.sock";

/// La variable qui fait ouvrir cette socket par le relais, vers `port`.
pub fn app_entry(port: u16) -> String {
    format!("BINOME_ENTREES={port}={SOCKET_MOUNT}/{APP_SOCKET}")
}

/// La socket qui relaie le port local `port` du conteneur vers le PC.
pub fn relay_socket(port: u16) -> String {
    format!("p{port}.sock")
}

/// Le port du proxy dans le conteneur : 3128, ou le suivant libre.
pub fn proxy_port(relays: &[u16]) -> u16 {
    (PROXY_PORT..)
        .find(|p| !relays.contains(p))
        .expect("il reste toujours un port")
}

/// Le réseau d'un conteneur.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NetworkPlan {
    /// Le réseau du PC (`--network host`), sans filtre.
    #[default]
    Host,
    /// Aucun réseau (`--network none`) : la seule sortie est le dossier `dir`
    /// du PC, monté sur [`SOCKET_MOUNT`], où le moteur écoute le proxy
    /// filtrant et un relais par port local (`relays` : le moteur, les
    /// modèles locaux).
    Filtered { dir: PathBuf, relays: Vec<u16> },
    /// Aucun réseau et aucune sortie : Git dans le dossier du projet (voir
    /// `docs/code.md` § 4).
    Off,
}

/// Ce qui change d'un lancement à l'autre, en plus de l'image et des dossiers
/// de base.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// L'id du projet, pour l'étiquette [`PROJECT_LABEL`].
    pub project: String,
    /// Les valeurs de `-v` des dossiers supplémentaires (voir [`volumes`]).
    pub volumes: Vec<String>,
    /// Le dossier de travail est monté en lecture seule.
    pub read_only: bool,
    /// `--cpus`, absent : aucune limite.
    pub cpus: Option<String>,
    /// `--memory`, absent : aucune limite.
    pub memory: Option<String>,
    pub network: NetworkPlan,
    /// Variables passées par leur nom seul (`-e NOM`) : le moteur de
    /// conteneurs prend leur valeur dans son propre environnement, et elle
    /// n'apparaît jamais dans la ligne de commande (les secrets).
    pub pass_env: Vec<String>,
    /// Les appareils du PC donnés au conteneur : le processeur graphique d'une
    /// application ouverte sur le bureau, `/dev/fuse` pour Podman, `/dev/kvm`
    /// pour une machine virtuelle.
    pub devices: Vec<String>,
}

/// Ce que Podman demande dans un conteneur : de quoi superposer ses images.
pub fn nested_devices(nested: bool) -> Vec<String> {
    let fuse = nested.then(|| "/dev/fuse".to_string());
    fuse.into_iter().collect()
}

/// Ce qui fait tourner une machine virtuelle sans la simuler.
pub const KVM: &str = "/dev/kvm";

/// Les appareils que les réglages donnent à un conteneur. Un appareil demandé
/// et absent se dit, plutôt que de laisser le moteur échouer sans raison.
pub fn devices(nested: bool, kvm: bool) -> Result<Vec<String>, String> {
    let mut out = nested_devices(nested);
    if kvm {
        ouvrable(Path::new(KVM))?;
        out.push(KVM.into());
    }
    Ok(out)
}

/// Binome peut-il se servir de cet appareil de virtualisation ?
fn ouvrable(kvm: &Path) -> Result<(), String> {
    let ouvert = std::fs::File::options().read(true).write(true).open(kvm);
    ouvert.map(drop).map_err(|e| refus(kvm, e.kind()))
}

/// Pourquoi l'appareil ne s'ouvre pas, et quoi faire.
fn refus(kvm: &Path, raison: std::io::ErrorKind) -> String {
    if raison == std::io::ErrorKind::PermissionDenied {
        tr!(
            "« Machines virtuelles rapides » : ton compte n'a pas le droit d'ouvrir {0}. Lance « sudo setfacl -m u:$USER:rw {0} », ou coupe ce réglage.",
            kvm.display()
        )
    } else {
        tr!(
            "« Machines virtuelles rapides » : cette machine n'a pas {}. Active la virtualisation dans son BIOS (VT-x ou AMD-V), ou coupe ce réglage.",
            kvm.display()
        )
    }
}

/// Un programme à lancer dans un conteneur de Binome.
pub struct Run<'a> {
    pub image: &'a str,
    pub name: &'a str,
    /// Monté sur `/projet`.
    pub project_dir: &'a Path,
    /// Monté sur `/root`.
    pub home: &'a Path,
    pub workdir: &'a str,
    /// `NOM=valeur`.
    pub env: Vec<String>,
    pub program: Vec<String>,
}

impl<'a> Run<'a> {
    /// Le programme ACP d'un harness.
    pub fn de(
        recipe: &ContainerRecipe,
        image: &'a str,
        name: &'a str,
        project_dir: &'a Path,
        home: &'a Path,
    ) -> Self {
        let env = recipe.env.iter().map(|(cle, v)| format!("{cle}={v}"));
        let programme = std::iter::once(&recipe.program).chain(recipe.args);
        Run {
            image,
            name,
            project_dir,
            home,
            workdir: "/projet",
            env: env.collect(),
            program: programme.map(|a| a.to_string()).collect(),
        }
    }
}

/// Les limites de ce conteneur, en options de `run`. Derrière une barrière,
/// [`lancement`] les pose autour de la commande.
fn limites(runtime: &Runtime, options: &RunOptions) -> Vec<String> {
    if runtime.barriere.is_some() {
        return Vec::new();
    }
    let siennes = [("--cpus", &options.cpus), ("--memory", &options.memory)];
    let donnees = siennes
        .into_iter()
        .filter_map(|(o, v)| Some((o, v.as_ref()?)));
    donnees
        .flat_map(|(o, v)| [o.to_string(), v.clone()])
        .collect()
}

/// `<moteur> run …`, avec ses limites.
pub(crate) fn lancement(runtime: &Runtime, args: Vec<String>, options: &RunOptions) -> AcpCommand {
    let commande = runtime.commande(args);
    match &runtime.barriere {
        Some(b) => b.limiter(commande, options),
        None => commande,
    }
}

/// `<moteur> run …` : lance `run` avec le réseau, les limites et les dossiers
/// d'`options`.
pub fn run_program(runtime: &Runtime, run: Run, options: &RunOptions) -> AcpCommand {
    let Run {
        image,
        name,
        project_dir,
        home,
        workdir,
        mut env,
        program,
    } = run;
    let extra = &options.volumes;
    let mut args: Vec<String> = ["run", "--rm", "-i", "--init", "--name", name, "--label"]
        .map(String::from)
        .to_vec();
    args.push(format!("{PROJECT_LABEL}={}", options.project));
    let network = match options.network {
        NetworkPlan::Host => "host",
        NetworkPlan::Filtered { .. } | NetworkPlan::Off => "none",
    };
    args.extend(["--network", network, "--security-opt", "label=disable"].map(String::from));
    args.extend(limites(runtime, options));
    for device in &options.devices {
        args.extend(["--device".to_string(), device.clone()]);
    }
    args.push("-v".into());
    let droit = if options.read_only { ":ro" } else { "" };
    args.push(format!("{}:/projet{droit}", project_dir.display()));
    args.push("-v".into());
    args.push(format!("{}:/root", home.display()));
    if let NetworkPlan::Filtered { dir, .. } = &options.network {
        args.push("-v".into());
        args.push(format!("{}:{SOCKET_MOUNT}", dir.display()));
    }
    for volume in extra {
        args.push("-v".into());
        args.push(volume.clone());
    }
    args.extend(["-w", workdir].map(String::from));
    env.extend(options.pass_env.iter().cloned());
    if let NetworkPlan::Filtered { relays, .. } = &options.network {
        env.extend(proxy_env(relays));
    }
    for var in env {
        args.push("-e".into());
        args.push(var);
    }
    args.push(image.to_string());
    if matches!(options.network, NetworkPlan::Filtered { .. }) {
        args.push("binome-relais".into());
    }
    args.extend(program);
    lancement(runtime, args, options)
}

/// Le même lancement (`run` ou `exec`), avec un terminal, jusque dans le
/// conteneur de projet s'il passe par lui. Toutes ces commandes donnent le
/// dossier de travail (`-w`) après leurs `-i` et avant le programme, dont les
/// options ne regardent que lui.
pub fn avec_terminal(mut commande: AcpCommand) -> AcpCommand {
    let options = commande.args.iter().position(|a| a == "-w").unwrap_or(0);
    let suite = commande.args.split_off(options);
    commande.args = commande
        .args
        .into_iter()
        .flat_map(|a| {
            let terminal = (a == "-i").then(|| "-t".to_string());
            std::iter::once(a).chain(terminal)
        })
        .chain(suite)
        .collect();
    commande
}

/// `<moteur> exec` : un programme de plus dans un conteneur qui tourne.
pub fn exec_command(runtime: &Runtime, name: &str, workdir: &str, program: &[&str]) -> AcpCommand {
    let avant = ["exec", "-i", "-w", workdir, name];
    runtime.commande(avant.iter().chain(program).map(|m| m.to_string()).collect())
}

/// Les variables d'un conteneur filtré : le proxy pour tous les clients
/// HTTP (Node compris), sauf les ports locaux, et la table du relais.
pub fn proxy_env(relays: &[u16]) -> Vec<String> {
    let port = proxy_port(relays);
    let proxy = format!("http://127.0.0.1:{port}");
    let mut table = vec![format!("{port}={SOCKET_MOUNT}/{PROXY_SOCKET}")];
    table.extend(
        relays
            .iter()
            .map(|p| format!("{p}={SOCKET_MOUNT}/{}", relay_socket(*p))),
    );
    vec![
        format!("HTTP_PROXY={proxy}"),
        format!("HTTPS_PROXY={proxy}"),
        format!("http_proxy={proxy}"),
        format!("https_proxy={proxy}"),
        format!("NO_PROXY={NO_PROXY}"),
        format!("no_proxy={NO_PROXY}"),
        "NODE_USE_ENV_PROXY=1".into(),
        format!("BINOME_RELAIS={}", table.join(",")),
    ]
}

/// `<moteur> ps -aq --filter label=…` : les conteneurs de Binome, d'un projet
/// ou de tous.
pub fn list_command(runtime: &Runtime, project: Option<&str>) -> AcpCommand {
    lister(runtime, "-aq", project, &[])
}

fn lister(runtime: &Runtime, option: &str, project: Option<&str>, suite: &[&str]) -> AcpCommand {
    let filter = match project {
        Some(id) => format!("label={PROJECT_LABEL}={id}"),
        None => format!("label={PROJECT_LABEL}"),
    };
    let args = ["ps", option, "--filter", &filter].into_iter();
    runtime.commande(
        args.chain(suite.iter().copied())
            .map(String::from)
            .collect(),
    )
}

/// Lance une commande du moteur et rend sa sortie, ou une erreur qui la nomme.
/// L'utilisateur à donner à un conteneur sans droits pour que ses fichiers
/// soient ceux de `moi` (uid et gid), et qu'il puisse écrire dans les siens.
/// `None` : l'administrateur du conteneur est déjà lui, comme avec Podman ou un
/// Docker sans administrateur.
pub async fn utilisateur(runtime: &Runtime, moi: (u32, u32)) -> Option<String> {
    if runtime.kind != RuntimeKind::Docker || moi.0 == 0 {
        return None;
    }
    let question = ["info", "--format", "{{json .SecurityOptions}}"].map(String::from);
    let options = engine_output(&runtime.commande(question.to_vec())).await;
    let autre = options.is_ok_and(|o| !o.contains("name=rootless"));
    autre.then(|| format!("{}:{}", moi.0, moi.1))
}

pub(crate) async fn engine_output(command: &AcpCommand) -> Result<String, String> {
    let mut child = Command::new(&command.program);
    child
        .args(&command.args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let what = command.args.first().map_or("", String::as_str);
    let dire = |e: std::io::Error| format!("{} {what} : {e}", command.program.display());
    // Une installation en cours du moteur ne fait pas échouer un arrêt.
    let output = detect::spawn(child.stdout(Stdio::piped()))
        .await
        .map_err(dire)?
        .wait_with_output()
        .await
        .map_err(dire)?;
    if !output.status.success() {
        return Err(tr!(
            "{} {what} a échoué ({})",
            command.program.display(),
            output.status
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Compose, avec ce moteur : `podman compose` ou `docker compose`, sinon
/// `podman-compose` s'il est dans `dossiers`. Rend le programme et ses premiers
/// arguments. `variables` : celles que Compose doit voir, par leur nom.
pub async fn compose(
    runtime: &Runtime,
    dossiers: &[PathBuf],
    variables: &[&str],
) -> Result<(PathBuf, Vec<String>), String> {
    if runtime.dedans.is_some() {
        // Une image s'y fabrique avec la sortie du conteneur de projet : aucun
        // autre réseau n'y mène dehors.
        let reseau = vec!["--podman-build-args=--network=host".to_string()];
        let c = runtime.voisin("podman-compose", reseau, variables);
        return Ok((c.program, c.args));
    }
    let essai = runtime.commande(["compose", "version"].map(String::from).to_vec());
    if engine_output(&essai).await.is_ok() {
        return Ok((runtime.path.clone(), vec!["compose".into()]));
    }
    let seul = dossiers.iter().map(|d| d.join("podman-compose"));
    match seul.into_iter().find(|p| p.is_file()) {
        Some(p) if runtime.kind == RuntimeKind::Podman => Ok((p, Vec::new())),
        _ => Err(match runtime.kind {
            RuntimeKind::Podman => tr!(
                "{} ne sait pas lancer un fichier Compose sur ce PC : installe docker-compose ou podman-compose.",
                runtime.kind.title()
            ),
            RuntimeKind::Docker => tr!(
                "{} ne sait pas lancer un fichier Compose sur ce PC : installe son extension « compose » (docker-compose-plugin).",
                runtime.kind.title()
            ),
        }),
    }
}

/// L'état de chaque conteneur d'un projet, par son nom : l'état en un mot
/// (`running`, `exited`…), puis en une phrase.
pub async fn states(
    runtime: &Runtime,
    project: &str,
) -> Result<BTreeMap<String, (String, String)>, String> {
    let format = ["--format", "{{.Names}}|{{.State}}|{{.Status}}"];
    let commande = lister(runtime, "-a", Some(project), &format);
    let vus = engine_output(&commande).await?;
    Ok(vus
        .lines()
        .filter_map(|l| {
            let mut bouts = l.trim().splitn(3, '|');
            let nom = bouts.next()?.to_string();
            let etat = bouts.next()?.to_lowercase();
            Some((nom, (etat, bouts.next().unwrap_or_default().to_string())))
        })
        .collect())
}

/// La fin de ce qu'a écrit un conteneur, ses deux sorties mêlées.
pub async fn logs(runtime: &Runtime, name: &str) -> Result<String, String> {
    let dire = |e: std::io::Error| tr!("{} logs : {e}", runtime.path.display());
    let lire = runtime.commande(
        ["logs", "--tail", LIGNES_LUES, name]
            .map(String::from)
            .to_vec(),
    );
    let mut commande = Command::new(&lire.program);
    commande
        .args(&lire.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let enfant = detect::spawn(&mut commande).await.map_err(dire)?;
    let sortie = enfant.wait_with_output().await.map_err(dire)?;
    let texte = [&sortie.stdout, &sortie.stderr].map(|s| String::from_utf8_lossy(s));
    if sortie.status.success() {
        Ok(texte.concat())
    } else {
        Err(tr!("Journal illisible : {}", texte.concat().trim()))
    }
}

/// Efface les volumes des services `compose` d'un projet : leurs données
/// d'essai. Rend leur nombre.
pub async fn remove_volumes(
    runtime: &Runtime,
    project: &str,
    compose: &str,
) -> Result<usize, String> {
    let commande = |args: Vec<String>| runtime.commande(args);
    let filtre = format!("label={PROJECT_LABEL}={project}");
    // Compose nomme les siens « <nom>_<volume> ».
    let nom = format!("name={compose}_");
    let liste = ["volume", "ls", "-q", "--filter", &filtre, "--filter", &nom].map(String::from);
    let vus = engine_output(&commande(liste.to_vec())).await?;
    let noms = vus.lines().map(str::trim).filter(|l| !l.is_empty());
    let noms: Vec<String> = noms.map(String::from).collect();
    if noms.is_empty() {
        return Ok(0);
    }
    let retrait = ["volume", "rm", "-f"].map(String::from).into_iter();
    engine_output(&commande(retrait.chain(noms.clone()).collect())).await?;
    Ok(noms.len())
}

/// Retire de force (`rm -f`) les conteneurs de Binome d'un projet, ou de
/// tous : l'arrêt d'urgence. Rend le nombre de conteneurs retirés.
pub async fn remove_labelled(runtime: &Runtime, project: Option<&str>) -> Result<usize, String> {
    let listed = engine_output(&list_command(runtime, project)).await?;
    let ids: Vec<&str> = listed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let mut args = vec!["rm".to_string(), "-f".to_string()];
    args.extend(ids.iter().map(|id| id.to_string()));
    engine_output(&runtime.commande(args)).await?;
    Ok(ids.len())
}

/// `<moteur> rm -f <nom>` : retire le conteneur (Docker ne l'arrête pas quand
/// on tue son client).
pub fn remove_command(runtime: &Runtime, name: &str) -> AcpCommand {
    runtime.commande(["rm", "-f", name].map(String::from).to_vec())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::catalog::agent;
    use std::os::unix::fs::PermissionsExt;
    use std::time::SystemTime;

    /// `<moteur> run …` : lance le programme ACP du harness dans le conteneur.
    fn run_command(
        runtime: &Runtime,
        image: &str,
        name: &str,
        project_dir: &Path,
        home_copy: &Path,
        recipe: &ContainerRecipe,
        options: &RunOptions,
    ) -> AcpCommand {
        let run = Run::de(recipe, image, name, project_dir, home_copy);
        run_program(runtime, run, options)
    }

    #[tokio::test]
    async fn a_docker_with_an_administrator_runs_a_container_as_the_human() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("docker");
        let essai = async |kind, dit: &str, uid| {
            std::fs::write(&path, format!("#!/bin/sh\n{dit}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            utilisateur(&Runtime::new(kind, path.clone()), (uid, 7)).await
        };
        let admin =
            r#"[ "$*" = 'info --format {{json .SecurityOptions}}' ] && echo '["name=cgroupns"]'"#;
        let sans = r#"echo '["name=seccomp,profile=builtin","name=rootless"]'"#;
        assert_eq!(
            essai(RuntimeKind::Docker, admin, 1000).await,
            Some("1000:7".into())
        );
        assert_eq!(essai(RuntimeKind::Docker, admin, 0).await, None);
        assert_eq!(essai(RuntimeKind::Docker, sans, 1000).await, None);
        assert_eq!(essai(RuntimeKind::Docker, "exit 1", 1000).await, None);
        assert_eq!(essai(RuntimeKind::Podman, admin, 1000).await, None);
    }

    #[test]
    fn a_terminal_opens_beside_a_running_program() {
        let moteur = Runtime::new(RuntimeKind::Podman, "/bin/podman".into());
        let nu = exec_command(&moteur, "c1", "/projet", &["sh", "-i"]);
        assert_eq!(nu.args, ["exec", "-i", "-w", "/projet", "c1", "sh", "-i"]);
        let avec = avec_terminal(nu);
        assert_eq!(
            avec.args,
            ["exec", "-i", "-t", "-w", "/projet", "c1", "sh", "-i"]
        );
        assert_eq!(avec.program, moteur.path);
        let sans = remove_command(&moteur, "c1");
        assert_eq!(avec_terminal(sans.clone()).args, sans.args);
    }

    #[tokio::test]
    async fn an_engine_inside_a_container_is_reached_through_it() {
        let mut moteur = Runtime::new(RuntimeKind::Podman, "/bin/docker".into());
        moteur.dedans = Some(Dedans {
            conteneur: "maitre".into(),
            entree: ["entrer", "dedans"].map(String::from).to_vec(),
        });
        let vers = |c: AcpCommand| {
            assert_eq!(c.program, Path::new("/bin/docker"));
            c.args.join(" ")
        };
        assert_eq!(
            vers(remove_command(&moteur, "c1")),
            "exec -i maitre entrer dedans podman rm -f c1"
        );
        let shell = exec_command(&moteur, "c1", "/projet", &["sh", "-i"]);
        assert_eq!(
            vers(avec_terminal(shell)),
            "exec -i -t maitre entrer dedans podman exec -i -t -w /projet c1 sh -i"
        );
        let (programme, debut) = compose(&moteur, &[], &["CLE", "AUTRE"]).await.unwrap();
        assert_eq!(programme, Path::new("/bin/docker"));
        assert_eq!(
            debut.join(" "),
            "exec -i -e CLE -e AUTRE maitre entrer dedans podman-compose --podman-build-args=--network=host"
        );
    }

    #[test]
    fn the_recipes_image_holds_what_the_project_asks_for() {
        let f = |outils: &str| {
            let r = format!(
                r#"{{"version":1,"outils":[{outils}],"paquets":["zlib1g-dev"],"recettes":{{}}}}"#
            );
            recettes_containerfile(&Recettes::lire(&r).unwrap(), false)
        };
        let nu = recettes_containerfile(&Recettes::default(), false);
        assert!(nu.starts_with(BASE) && nu.ends_with(&image_end()));
        assert_eq!(nu.len(), BASE.len() + image_end().len());
        assert!(f("").contains("--no-install-recommends zlib1g-dev && rm"));
        let rust = f(r#""rust","c""#);
        assert!(rust.contains("recommends build-essential cmake pkg-config zlib1g-dev && rm"));
        assert!(rust.contains("https://sh.rustup.rs"));
        assert!(!rust.contains("rust-just"));
        assert!(f(r#""just""#).contains("npm install -g rust-just"));
        assert!(tag_of("recettes", &nu).starts_with("binome-recettes:"));
        assert_ne!(tag_of("recettes", &nu), tag_of("recettes", &rust));
    }

    #[test]
    fn a_window_needs_a_screen_in_the_image() {
        let r = r#"{"version":1,"recettes":{"montrer":{"commande":"x","ecran":true}}}"#;
        let f = recettes_containerfile(&Recettes::lire(r).unwrap(), false);
        for attendu in [
            "libgl1-mesa-dri openbox tigervnc-standalone-server x11-utils xauth &&",
            "COPY binome-ecran.sh /usr/local/bin/binome-ecran\nRUN chmod +x",
        ] {
            assert!(f.contains(attendu), "{f}");
        }
        assert!(!f.contains("podman"));
    }

    #[test]
    fn podman_inside_is_an_account_without_rights() {
        let f = containerfile(&recipe("opencode"), true, &Choisies::new());
        assert!(f.starts_with(BASE));
        assert!(f.contains("install -y --no-install-recommends podman fuse-overlayfs uidmap crun"));
        assert!(f.contains("RUN npm install -g opencode-ai@1.19.6\n"));
        assert!(recettes_containerfile(&Recettes::default(), true).contains(PODMAN));
        assert_ne!(
            image_tag("opencode", &recipe("opencode"), true, &Choisies::new()),
            image_tag("opencode", &recipe("opencode"), false, &Choisies::new())
        );
        // Les fichiers écrits, tels que le shell de l'image les écrirait.
        let d = tempfile::tempdir().unwrap();
        for (fichier, attendu) in [
            (
                "/etc/containers/containers.conf",
                "[containers]\nnetns=\"host\"\n",
            ),
            (
                "/etc/containers/storage.conf",
                "mount_program=\"/usr/bin/fuse-overlayfs\"\n",
            ),
            (
                "/usr/local/bin/podman",
                "exec setpriv --reuid podman --regid podman --init-groups /usr/bin/podman \"$@\"\n",
            ),
        ] {
            let ligne = PODMAN
                .lines()
                .find(|l| l.contains(&format!("> {fichier}")))
                .unwrap();
            let ici = d.path().join("f");
            let commande = ligne
                .trim()
                .trim_start_matches("&& ")
                .trim_end_matches(" \\")
                .replace(fichier, ici.to_str().unwrap());
            let s = std::process::Command::new("sh")
                .args(["-c", &commande])
                .status();
            assert!(s.unwrap().success(), "{commande}");
            let ecrit = std::fs::read_to_string(&ici).unwrap();
            assert!(ecrit.contains(attendu), "{ecrit}");
        }
        assert_eq!(nested_devices(true), ["/dev/fuse"]);
        assert!(nested_devices(false).is_empty());
        assert_eq!(devices(true, false).unwrap(), ["/dev/fuse"]);
        assert!(devices(false, false).unwrap().is_empty());
        assert_eq!(check_nested(&podman(), true), Ok(()));
        assert_eq!(check_nested(&docker(), false), Ok(()));
        assert!(
            check_nested(&docker(), true)
                .unwrap_err()
                .contains("demande Podman")
        );
    }

    #[test]
    fn fast_virtual_machines_need_the_device_of_the_pc() {
        let d = tempfile::tempdir().unwrap();
        let kvm = d.path().join("kvm");
        let absent = ouvrable(&kvm).unwrap_err();
        assert!(absent.contains("BIOS"), "{absent}");
        std::fs::write(&kvm, "").unwrap();
        assert_eq!(ouvrable(&kvm), Ok(()));
        // Selon la machine qui lance l'essai : l'appareil, ou pourquoi pas.
        let attendu = ouvrable(Path::new(KVM)).map(|()| vec![KVM.to_string()]);
        assert_eq!(devices(false, true), attendu);
        // L'administrateur ouvre tout : la raison se juge sans ouvrir.
        let interdit = refus(&kvm, std::io::ErrorKind::PermissionDenied);
        assert!(interdit.contains("setfacl"), "{interdit}");
    }

    #[tokio::test]
    async fn services_are_listed_and_their_volumes_erased() {
        let d = tempfile::tempdir().unwrap();
        let journal = d.path().join("journal");
        let corps = format!(
            "echo \"$*\" >> {0}\ncase \"$1 $2\" in\n'compose version') [ ! -e {1}/sans ] ;;\n'ps -a') printf 'b-web|Running|Up 3 s\\nb-db|exited|Exited (1)|x\\n\\n' ;;\n'volume ls') [ -e {1}/vide ] || printf 'v1\\nv2\\n' ;;\nesac",
            journal.display(),
            d.path().display()
        );
        script(d.path(), "podman", &corps);
        let e = runtime(
            RuntimeKind::Podman,
            d.path().join("podman").to_str().unwrap(),
        );
        let etats = states(&e, "p").await.unwrap();
        assert_eq!(etats["b-web"], ("running".into(), "Up 3 s".into()));
        assert_eq!(etats["b-db"], ("exited".into(), "Exited (1)|x".into()));
        assert_eq!(etats.len(), 2);
        assert_eq!(remove_volumes(&e, "p", "b").await, Ok(2));
        std::fs::write(d.path().join("vide"), "").unwrap();
        assert_eq!(remove_volumes(&e, "p", "b").await, Ok(0));
        let lu = std::fs::read_to_string(&journal).unwrap();
        assert!(
            lu.contains("ps -a --filter label=fr.binome.projet=p --format"),
            "{lu}"
        );
        assert!(lu.contains(
            "volume ls -q --filter label=fr.binome.projet=p --filter name=b_\nvolume rm -f v1 v2\n"
        ));

        let dossiers = [d.path().to_path_buf()];
        assert_eq!(
            compose(&e, &dossiers, &[]).await,
            Ok((e.path.clone(), vec!["compose".into()]))
        );
        std::fs::write(d.path().join("sans"), "").unwrap();
        let sans = compose(&e, &dossiers, &[]).await.unwrap_err();
        assert!(
            sans.ends_with("installe docker-compose ou podman-compose."),
            "{sans}"
        );
        let autre = Runtime {
            kind: RuntimeKind::Docker,
            ..e.clone()
        };
        script(d.path(), "podman-compose", "");
        let seul = d.path().join("podman-compose");
        assert_eq!(compose(&e, &dossiers, &[]).await, Ok((seul, vec![])));
        let sans = compose(&autre, &dossiers, &[]).await.unwrap_err();
        assert!(sans.contains("docker-compose-plugin"), "{sans}");
    }

    #[tokio::test]
    async fn the_log_waits_for_an_engine_still_being_written() {
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "podman", "echo lu");
        let chemin = d.path().join("podman");
        let ouvert = std::fs::OpenOptions::new().append(true).open(&chemin);
        let ferme = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(ouvert.unwrap());
        });
        let e = runtime(RuntimeKind::Podman, chemin.to_str().unwrap());
        assert_eq!(logs(&e, "c1").await, Ok("lu\n".into()));
        ferme.join().unwrap();
    }

    #[tokio::test]
    async fn the_log_of_a_service_holds_both_its_outputs() {
        let d = tempfile::tempdir().unwrap();
        script(
            d.path(),
            "podman",
            "echo \"$*\"\necho panne >&2\n[ \"$4\" = c1 ]",
        );
        let e = runtime(
            RuntimeKind::Podman,
            d.path().join("podman").to_str().unwrap(),
        );
        assert_eq!(
            logs(&e, "c1").await,
            Ok("logs --tail 2000 c1\npanne\n".into())
        );
        assert_eq!(
            logs(&e, "c2").await,
            Err("Journal illisible : logs --tail 2000 c2\npanne".into())
        );
        let absent = runtime(RuntimeKind::Podman, "/rien/podman");
        let dit = logs(&absent, "c1").await.unwrap_err();
        assert!(dit.starts_with("/rien/podman logs : "), "{dit}");
    }

    #[test]
    fn a_device_is_given_by_name() {
        let run = Run {
            image: "i",
            name: "n",
            project_dir: Path::new("/p"),
            home: Path::new("/h"),
            workdir: "/projet",
            env: vec![],
            program: vec!["x".into()],
        };
        let options = RunOptions {
            devices: vec!["/dev/dri".into()],
            ..RunOptions::default()
        };
        let ligne = run_program(&podman(), run, &options).args.join(" ");
        assert!(
            ligne.contains(" --device /dev/dri -v /p:/projet"),
            "{ligne}"
        );
    }

    #[test]
    fn a_recipe_runs_in_its_folder_with_a_way_in() {
        let (projet, home) = (PathBuf::from("/p"), PathBuf::from("/h"));
        let run = Run {
            image: "i",
            name: "n",
            project_dir: &projet,
            home: &home,
            workdir: "/projet/web",
            env: vec!["PORT=8000".into(), app_entry(8000)],
            program: ["sh", "-c", "x"].map(String::from).to_vec(),
        };
        let options = RunOptions {
            network: NetworkPlan::Filtered {
                dir: "/s".into(),
                relays: vec![],
            },
            ..RunOptions::default()
        };
        let c = run_program(&runtime(RuntimeKind::Podman, "podman"), run, &options);
        let ligne = c.args.join(" ");
        assert!(ligne.contains("-v /p:/projet -v /h:/root -v /s:/run/binome -w /projet/web"));
        assert!(ligne.contains("-e PORT=8000 -e BINOME_ENTREES=8000=/run/binome/app.sock"));
        assert!(ligne.ends_with(" i binome-relais sh -c x"), "{ligne}");
    }

    #[test]
    fn a_program_may_run_without_any_network() {
        let run = Run {
            image: "i",
            name: "n",
            project_dir: Path::new("/p"),
            home: Path::new("/h"),
            workdir: "/projet",
            env: vec!["A=1".into()],
            program: vec!["git".into()],
        };
        let options = RunOptions {
            network: NetworkPlan::Off,
            ..RunOptions::default()
        };
        let ligne = run_program(&podman(), run, &options).args.join(" ");
        assert!(ligne.contains("--network none "), "{ligne}");
        assert!(
            ligne.ends_with("-v /p:/projet -v /h:/root -w /projet -e A=1 i git"),
            "ni socket, ni proxy, ni relais : {ligne}"
        );
    }

    fn recipe(id: &str) -> ContainerRecipe {
        agent(id).unwrap().container.unwrap()
    }

    fn runtime(kind: RuntimeKind, path: &str) -> Runtime {
        Runtime::new(kind, PathBuf::from(path))
    }

    fn podman() -> Runtime {
        runtime(RuntimeKind::Podman, "/usr/bin/podman")
    }

    fn docker() -> Runtime {
        runtime(RuntimeKind::Docker, "/usr/bin/docker")
    }

    fn script(dir: &Path, name: &str, body: &str) {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // --- Détection et choix ---------------------------------------------------

    #[test]
    fn podman_and_docker_are_found_in_that_order() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        script(b.path(), "docker", "");
        script(a.path(), "podman", "");
        let dirs = [a.path().to_path_buf(), b.path().to_path_buf()];
        assert_eq!(
            find_runtimes(&dirs),
            [
                runtime(
                    RuntimeKind::Podman,
                    a.path().join("podman").to_str().unwrap()
                ),
                runtime(
                    RuntimeKind::Docker,
                    b.path().join("docker").to_str().unwrap()
                ),
            ]
        );
        assert_eq!(find_runtimes(&dirs[1..]).len(), 1);
        assert_eq!(find_runtimes(&dirs[1..])[0].kind, RuntimeKind::Docker);
        assert!(find_runtimes(&[]).is_empty());
    }

    #[test]
    fn automatic_choice_prefers_podman_then_docker() {
        let both = [docker(), podman()];
        assert_eq!(pick(&both, RuntimeChoice::Auto), Ok(Some(podman())));
        assert_eq!(pick(&[docker()], RuntimeChoice::Auto), Ok(Some(docker())));
        let error = pick(&[], RuntimeChoice::Auto).unwrap_err();
        assert_eq!(
            error,
            "Aucun moteur de conteneurs trouvé : installe Podman (ou Docker), ou choisis « Sur le PC, sans conteneur » dans les Réglages."
        );
    }

    #[test]
    fn a_named_engine_is_that_one_or_an_error() {
        let both = [podman(), docker()];
        assert_eq!(pick(&both, RuntimeChoice::Docker), Ok(Some(docker())));
        assert_eq!(pick(&both, RuntimeChoice::Podman), Ok(Some(podman())));
        let no_docker = pick(&[podman()], RuntimeChoice::Docker).unwrap_err();
        assert!(
            no_docker.starts_with("Docker n'est pas installé"),
            "{no_docker}"
        );
        assert!(
            no_docker.contains("« Sur le PC, sans conteneur »"),
            "{no_docker}"
        );
        let no_podman = pick(&[docker()], RuntimeChoice::Podman).unwrap_err();
        assert!(
            no_podman.starts_with("Podman n'est pas installé"),
            "{no_podman}"
        );
    }

    #[test]
    fn off_means_no_container() {
        assert_eq!(pick(&[podman(), docker()], RuntimeChoice::Off), Ok(None));
        assert_eq!(pick(&[], RuntimeChoice::Off), Ok(None));
    }

    // --- Image ----------------------------------------------------------------

    #[test]
    fn an_image_has_fifteen_minutes_to_build() {
        assert_eq!(BUILD_TIMEOUT, Duration::from_secs(900));
    }

    #[test]
    fn the_hash_is_stable_fnv_1a() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn the_containerfile_installs_the_packages_and_the_mcp_bridge() {
        let file = containerfile(&recipe("claude-code"), false, &Choisies::new());
        let lines: Vec<&str> = file.lines().collect();
        assert_eq!(lines[0], "FROM docker.io/library/node:22-bookworm-slim");
        assert!(file.contains(
            "apt-get install -y --no-install-recommends git curl ca-certificates python3 python3-pip python3-venv ripgrep jq procps"
        ));
        assert!(file.contains("rm -rf /var/lib/apt/lists/*"));
        assert!(file.contains("&& pip3 install --break-system-packages --no-cache-dir uv\n"));
        assert!(lines.contains(
            &"RUN npm install -g @anthropic-ai/claude-code@2.1.358 @agentclientprotocol/claude-agent-acp@0.120.1"
        ));
        assert!(lines.contains(&"COPY binome-mcp.js /usr/local/bin/binome-mcp"));
        assert!(lines.contains(&"RUN chmod +x /usr/local/bin/binome-mcp"));
        assert!(lines.contains(&"COPY binome-relais.js /usr/local/bin/binome-relais"));
        assert!(lines.contains(&"RUN chmod +x /usr/local/bin/binome-relais"));
        assert!(file.contains(&format!("{:016x}", fnv1a(RELAY.as_bytes()))));
        assert!(lines.contains(&"WORKDIR /projet"));
        assert!(lines.contains(&"ENV HOME=/root"));
        // Le pont fait partie de l'image : s'il change, l'image aussi.
        assert!(file.contains(&format!("{:016x}", fnv1a(MCP_BRIDGE.as_bytes()))));
        assert!(
            containerfile(&recipe("opencode"), false, &Choisies::new())
                .contains("RUN npm install -g opencode-ai@1.19.6\n")
        );
    }

    #[test]
    fn an_archive_is_pinned_by_its_sum_for_each_processor() {
        let recette = recipe("antigravity");
        let archive = recette.archive.unwrap();
        assert!(crate::versions::Version::lire(archive.version).is_some());
        for (adresse, somme) in [archive.amd64, archive.arm64] {
            assert!(adresse.starts_with("https://"), "{adresse}");
            assert!(adresse.contains(&format!("/{}-", archive.version)));
            assert_eq!(somme.len(), 64);
            assert!(somme.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_ne!(archive.amd64, archive.arm64);
        let f = containerfile(&recette, false, &Choisies::new());
        assert!(f.starts_with(BASE) && f.ends_with(&image_end()));
        assert!(!f.contains("npm install"), "{f}");
        // Rien ne remplace dans l'image la version épinglée.
        assert!(
            recette
                .env
                .contains(&("AGY_CLI_DISABLE_AUTO_UPDATE", "true"))
        );
        // Une autre somme, une autre image.
        let mut autre = recette;
        autre.archive = Some(Archive {
            amd64: (archive.amd64.0, archive.arm64.1),
            ..archive
        });
        let tag = |r| image_tag("antigravity", r, false, &Choisies::new());
        assert_ne!(tag(&recette), tag(&autre));
    }

    /// La ligne de l'image, lancée pour de vrai avec un faux téléchargement.
    #[test]
    fn an_archive_with_another_sum_is_not_installed() {
        let d = tempfile::tempdir().unwrap();
        let (bin, pose) = (d.path().join("bin"), d.path().join("pose"));
        for dossier in [&bin, &pose] {
            std::fs::create_dir(dossier).unwrap();
        }
        script(d.path(), "outil", "echo bonjour");
        let sh = |texte: &str| {
            let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
            std::process::Command::new("sh")
                .args(["-c", texte])
                .current_dir(d.path())
                .env("PATH", path)
                .output()
                .unwrap()
        };
        let somme = sh("tar -czf a.tgz outil && sha256sum a.tgz | cut -d' ' -f1");
        let somme = String::from_utf8(somme.stdout).unwrap();
        let somme: &'static str = Box::leak(somme.trim().to_string().into_boxed_str());
        let archive = Archive {
            version: "1.0.0",
            membre: "outil",
            amd64: ("https://x/amd64", somme),
            arm64: ("https://x/arm64", "00"),
        };
        script(
            &bin,
            "curl",
            &format!(
                "for a; do :; done; echo \"$a\" >> {0}/lu\nwhile [ \"$1\" != -o ]; do shift; done\ncp {0}/a.tgz \"$2\"",
                d.path().display()
            ),
        );
        let ligne = poser_archive(&archive, "commande");
        let ligne = ligne.strip_prefix("RUN ").unwrap();
        let ligne = ligne.replace("/usr/local/bin", pose.to_str().unwrap());
        let commande = pose.join("commande");
        let essai = |processeur: &str| {
            script(&bin, "dpkg", &format!("echo {processeur}"));
            let s = sh(&ligne);
            (s.status.success(), commande.exists())
        };
        assert_eq!(essai("riscv64"), (false, false));
        assert!(!d.path().join("lu").exists(), "rien n'est téléchargé");
        assert_eq!(essai("arm64"), (false, false));
        assert_eq!(essai("amd64"), (true, true));
        let lu = std::fs::read_to_string(d.path().join("lu")).unwrap();
        assert_eq!(lu, "https://x/arm64\nhttps://x/amd64\n");
        let dit = std::process::Command::new(&commande).output().unwrap();
        assert_eq!(dit.stdout, b"bonjour\n");
    }

    /// `~/.gemini` garde aussi les conversations de l'application et le compte
    /// de Gemini CLI : seul ce qu'il faut à Antigravity suit.
    #[test]
    fn antigravity_takes_its_account_and_settings_only() {
        let (pc, copie) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let poses = [
            (".gemini/antigravity-cli/antigravity-oauth-token", true),
            (".gemini/antigravity-cli/settings.json", true),
            (".gemini/config/mcp_config.json", true),
            (".gemini/GEMINI.md", true),
            (".gemini/oauth_creds.json", false),
            (".gemini/antigravity-cli/conversation_summaries.db", false),
            (".gemini/antigravity-cli/log/acp.log", false),
        ];
        for (rel, _) in poses {
            let f = pc.path().join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, rel).unwrap();
        }
        sync_config(pc.path(), copie.path(), recipe("antigravity").config, None);
        for (rel, suit) in poses {
            assert_eq!(copie.path().join(rel).exists(), suit, "{rel}");
        }
    }

    #[test]
    fn the_image_tag_is_stable_and_follows_the_recipe() {
        let tag = image_tag("opencode", &recipe("opencode"), false, &Choisies::new());
        assert_eq!(
            tag,
            image_tag("opencode", &recipe("opencode"), false, &Choisies::new())
        );
        let (name, hash) = tag.split_once(':').unwrap();
        assert_eq!(name, "binome-opencode");
        assert_eq!(hash.len(), 12);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()), "{hash}");
        // Le même nom, la recette d'un autre harness : une autre image.
        let other = image_tag("opencode", &recipe("gemini"), false, &Choisies::new());
        assert_ne!(tag, other);
        // Les douze premiers chiffres de l'empreinte du Containerfile.
        let full = format!(
            "{:016x}",
            fnv1a(containerfile(&recipe("opencode"), false, &Choisies::new()).as_bytes())
        );
        assert_eq!(hash, &full[..12]);
        let mut changed = recipe("opencode");
        changed.packages = &["opencode-ai", "autre"];
        assert_ne!(
            image_tag("opencode", &changed, false, &Choisies::new()),
            tag
        );
        // Une version choisie donne une autre image.
        let choix = Choisies::from([("opencode-ai".into(), "1.20.0".into())]);
        let choisie = containerfile(&recipe("opencode"), false, &choix);
        assert!(choisie.contains("npm install -g opencode-ai@1.20.0\n"));
        assert_ne!(
            image_tag("opencode", &recipe("opencode"), false, &choix),
            tag
        );
        assert_eq!(
            image_tag("pi", &recipe("opencode"), false, &Choisies::new())
                .split(':')
                .next(),
            Some("binome-pi")
        );
    }

    /// Un faux moteur de conteneurs : il journalise ses arguments dans `log` ;
    /// `image inspect` réussit une fois `image` créé ; `build` crée `image`
    /// (après une pause, si `build-delay` existe) et garde le contexte reçu, ou
    /// échoue si `build-fails` existe.
    fn fake_engine(dir: &Path) -> Runtime {
        script(
            dir,
            "podman",
            r#"d=$(dirname "$0")
echo "$@" >> "$d/log"
if [ "$1" = image ] && [ "$2" = inspect ]; then [ -e "$d/image" ]; exit $?; fi
if [ "$1" = build ]; then
  if [ -e "$d/build-fails" ]; then echo "étape 1" ; echo "E: paquet introuvable" >&2; echo "erreur finale" >&2; exit 1; fi
  if [ -e "$d/build-hangs" ]; then exec sleep 30; fi
  [ -e "$d/build-delay" ] && sleep 0.3
  while [ $# -gt 0 ]; do
    case "$1" in
      -f) cp "$2" "$d/contexte-containerfile"; shift ;;
      *) last="$1" ;;
    esac
    shift
  done
  cp "$last/binome-mcp.js" "$d/contexte-pont.js"
  cp "$last/binome-relais.js" "$d/contexte-relais.js"
  touch "$d/image"
  exit 0
fi
exit 0
"#,
        );
        Runtime::new(RuntimeKind::Podman, dir.join("podman"))
    }

    fn log(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    #[tokio::test]
    async fn a_missing_image_is_built_with_the_right_tag_and_context() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        let steps = std::sync::Mutex::new(Vec::new());
        let tag = ensure_image(
            &engine,
            "opencode",
            &recipe("opencode"),
            false,
            &Choisies::new(),
            |s| steps.lock().unwrap().push(s.to_string()),
        )
        .await
        .unwrap();
        assert_eq!(
            tag,
            image_tag("opencode", &recipe("opencode"), false, &Choisies::new())
        );
        let calls = log(dir.path());
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0], format!("image inspect {tag}"));
        let build = calls[1]
            .strip_prefix(&format!("build -t {tag} -f "))
            .unwrap();
        let (file, context) = build.split_once("/Containerfile ").unwrap();
        assert_eq!(
            file, context,
            "le Containerfile est dans le dossier du contexte"
        );
        // Le contexte contenait le Containerfile et le pont, puis il est supprimé.
        assert_eq!(
            std::fs::read_to_string(dir.path().join("contexte-containerfile")).unwrap(),
            containerfile(&recipe("opencode"), false, &Choisies::new())
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("contexte-pont.js")).unwrap(),
            MCP_BRIDGE
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("contexte-relais.js")).unwrap(),
            RELAY
        );
        assert!(!Path::new(context).exists(), "contexte temporaire supprimé");
        let steps = steps.into_inner().unwrap();
        assert_eq!(steps.len(), 1);
        assert!(steps[0].contains(&tag), "{steps:?}");
    }

    #[tokio::test]
    async fn the_image_of_the_recipes_is_built_from_its_own_containerfile() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        let recettes = Recettes::lire(r#"{"version":1,"outils":["rust"],"recettes":{}}"#).unwrap();
        let tag = ensure_recettes_image(&engine, &recettes, false, |_| {})
            .await
            .unwrap();
        assert!(tag.starts_with("binome-recettes:"), "{tag}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("contexte-containerfile")).unwrap(),
            recettes_containerfile(&recettes, false)
        );
    }

    #[tokio::test]
    async fn the_image_of_the_documents_is_only_built_on_demand() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        assert_eq!(documents_image(&engine).await, Ok(None));
        assert!(!log(dir.path()).iter().any(|l| l.starts_with("build")));
        let tag = ensure_documents_image(&engine).await.unwrap();
        assert!(tag.starts_with("binome-documents:"), "{tag}");
        assert_eq!(documents_image(&engine).await, Ok(Some(tag)));
        let texte = std::fs::read_to_string(dir.path().join("contexte-containerfile")).unwrap();
        assert_eq!(texte, documents_containerfile());
        assert!(texte.contains("libreoffice-writer-nogui") && texte.contains("poppler-utils"));
        // Le profil tient sur une ligne, entre apostrophes.
        assert!(!PROFIL_DOCUMENTS.contains(['\n', '\'', '\\']));
        assert!(DOCUMENTS_TIMEOUT > BUILD_TIMEOUT);
    }

    #[test]
    fn a_document_is_converted_with_nothing_but_itself() {
        let options = RunOptions {
            project: "p".into(),
            cpus: Some("2".into()),
            memory: Some("1g".into()),
            ..RunOptions::default()
        };
        let c = documents_command(&podman(), "i", "n", Path::new("/t"), "a.docx", &options);
        assert_eq!(c.program, podman().path);
        assert_eq!(
            c.args.join(" "),
            "run --rm --init --name n --label fr.binome.projet=p --network none \
             --security-opt label=disable --security-opt no-new-privileges --cap-drop ALL \
             --read-only --tmpfs /tmp --cpus 2 --memory 1g -v /t:/document:ro -w /tmp \
             -e HOME=/tmp i sh -c \
             cp -r /usr/local/share/binome/profil /tmp/profil && soffice \"$@\" >&2 && cat /tmp/sortie/*.pdf \
             sh -env:UserInstallation=file:///tmp/profil --headless --nologo --nodefault \
             --norestore --nolockcheck --convert-to pdf --outdir /tmp/sortie /document/a.docx"
        );
        let c = documents_command(
            &podman(),
            "i",
            "n",
            Path::new("/t"),
            "a.docx",
            &RunOptions::default(),
        );
        assert!(!c.args.iter().any(|a| a == "--cpus" || a == "--memory"));
    }

    #[tokio::test]
    async fn a_script_only_sees_its_image() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        let tag = ensure_images_image(&engine, |_| {}).await.unwrap();
        assert_eq!(tag, images_tag());
        assert!(tag.starts_with("binome-images:"), "{tag}");
        let texte = std::fs::read_to_string(dir.path().join("contexte-containerfile")).unwrap();
        assert_eq!(texte, images_containerfile());
        for outil in [
            "imagemagick",
            "python3-pil",
            "python3-skimage",
            "fonts-urw-base35",
        ] {
            assert!(texte.contains(outil), "{outil}");
        }
        let options = RunOptions {
            project: "p".into(),
            memory: Some("1g".into()),
            ..RunOptions::default()
        };
        let quoi = ("python3", "png");
        let c = images_command(&podman(), "i", "n", Path::new("/t"), quoi, &options);
        assert_eq!(c.program, podman().path);
        assert_eq!(
            c.args.join(" "),
            "run --rm --init --name n --label fr.binome.projet=p --network none \
             --security-opt label=disable --security-opt no-new-privileges --cap-drop ALL \
             --read-only --tmpfs /tmp --memory 1g -v /t:/image:ro -w /tmp -e HOME=/tmp \
             -e ENTREE=/image/entree.png -e SORTIE=/tmp/sortie.png i sh -c \
             python3 /image/script >&2 && cat \"$SORTIE\""
        );
    }

    #[tokio::test]
    async fn an_existing_image_is_not_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        std::fs::write(dir.path().join("image"), "").unwrap();
        let steps = std::sync::Mutex::new(0);
        let tag = ensure_image(
            &engine,
            "opencode",
            &recipe("opencode"),
            false,
            &Choisies::new(),
            |_| *steps.lock().unwrap() += 1,
        )
        .await
        .unwrap();
        assert_eq!(log(dir.path()), [format!("image inspect {tag}")]);
        assert_eq!(*steps.lock().unwrap(), 0, "rien à annoncer");
    }

    #[tokio::test]
    async fn a_failed_build_reports_the_last_lines_of_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        std::fs::write(dir.path().join("build-fails"), "").unwrap();
        let error = ensure_image(
            &engine,
            "opencode",
            &recipe("opencode"),
            false,
            &Choisies::new(),
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(
            error.starts_with("La construction de l'image binome-opencode:"),
            "{error}"
        );
        assert!(error.contains("E: paquet introuvable"), "{error}");
        assert!(error.contains("erreur finale"), "{error}");
        assert!(
            !error.contains("étape 1"),
            "stdout n'est pas l'erreur : {error}"
        );
    }

    #[tokio::test]
    async fn a_build_that_hangs_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        std::fs::write(dir.path().join("build-hangs"), "").unwrap();
        let error = ensure_image_within(
            &engine,
            "opencode",
            &containerfile(&recipe("opencode"), false, &Choisies::new()),
            |_| {},
            Duration::from_millis(300),
        )
        .await
        .unwrap_err();
        assert!(error.contains("n'est pas terminée"), "{error}");
    }

    #[tokio::test]
    async fn an_engine_that_cannot_run_is_an_error() {
        let engine = runtime(RuntimeKind::Podman, "/nulle/part/podman");
        let error = ensure_image(
            &engine,
            "opencode",
            &recipe("opencode"),
            false,
            &Choisies::new(),
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(error.contains("/nulle/part/podman"), "{error}");
    }

    #[tokio::test]
    async fn two_agents_of_a_harness_share_one_build() {
        let dir = tempfile::tempdir().unwrap();
        let engine = fake_engine(dir.path());
        std::fs::write(dir.path().join("build-delay"), "").unwrap();
        let r = recipe("opencode");
        let origine = Choisies::new();
        let (a, b) = tokio::join!(
            ensure_image(&engine, "opencode", &r, false, &origine, |_| {}),
            ensure_image(&engine, "opencode", &r, false, &origine, |_| {}),
        );
        assert_eq!(a.unwrap(), b.unwrap());
        let builds = log(dir.path())
            .iter()
            .filter(|l| l.starts_with("build "))
            .count();
        assert_eq!(builds, 1);
    }

    // --- Configuration copiée -------------------------------------------------

    #[test]
    fn the_config_copy_lives_in_the_projects_root() {
        assert_eq!(
            home_copy(Path::new("/données"), "opencode"),
            Path::new("/données/.conteneurs/opencode/home")
        );
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn set_age(path: &Path, seconds_ago: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(seconds_ago))
            .unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn the_config_is_copied_recursively_and_the_pc_is_left_alone() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        write(
            &pc.path().join(".config/opencode/opencode.json"),
            "réglages",
        );
        write(&pc.path().join(".config/opencode/sous/auth.json"), "compte");
        write(&pc.path().join(".local/share/opencode/auth.json"), "clé");
        write(&pc.path().join(".autre/secret"), "pas demandé");
        std::fs::set_permissions(
            pc.path().join(".local/share/opencode/auth.json"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let before = std::fs::metadata(pc.path().join(".config/opencode/opencode.json"))
            .unwrap()
            .modified()
            .unwrap();

        sync_config(
            pc.path(),
            dest.path(),
            &[".config/opencode", ".local/share/opencode", ".absent"],
            None,
        );

        assert_eq!(
            read(&dest.path().join(".config/opencode/opencode.json")),
            "réglages"
        );
        assert_eq!(
            read(&dest.path().join(".config/opencode/sous/auth.json")),
            "compte"
        );
        assert_eq!(
            read(&dest.path().join(".local/share/opencode/auth.json")),
            "clé"
        );
        assert!(
            !dest.path().join(".autre").exists(),
            "seulement ce qui est demandé"
        );
        assert!(!dest.path().join(".absent").exists());
        let mode = std::fs::metadata(dest.path().join(".local/share/opencode/auth.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "les droits suivent");
        // Rien n'a changé sur le PC.
        assert_eq!(
            read(&pc.path().join(".config/opencode/opencode.json")),
            "réglages"
        );
        assert_eq!(
            std::fs::metadata(pc.path().join(".config/opencode/opencode.json"))
                .unwrap()
                .modified()
                .unwrap(),
            before
        );
    }

    #[test]
    fn a_single_file_can_be_copied_too() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        write(&pc.path().join(".claude.json"), "{}");
        sync_config(pc.path(), dest.path(), &[".claude.json"], None);
        assert_eq!(read(&dest.path().join(".claude.json")), "{}");
    }

    #[test]
    fn only_what_is_newer_on_the_pc_is_copied_again() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let (src, copy) = (pc.path().join(".c/a"), dest.path().join(".c/a"));
        // Le fichier du PC est écrit après la copie, puis vieilli : sans cela,
        // il serait le plus récent.
        write(&copy, "du conteneur");
        std::thread::sleep(Duration::from_millis(50));
        write(&src, "du PC");
        set_age(&src, 100);
        set_age(&copy, 10);
        // La copie est plus récente : le conteneur a mis à jour son jeton.
        sync_config(pc.path(), dest.path(), &[".c"], None);
        assert_eq!(read(&copy), "du conteneur");
        // Le PC change ensuite : il est plus récent, il gagne.
        write(&src, "nouveau du PC");
        sync_config(pc.path(), dest.path(), &[".c"], None);
        assert_eq!(read(&copy), "nouveau du PC");
        // Un fichier absent de la copie est ajouté, même ancien.
        write(&pc.path().join(".c/b"), "ancien");
        set_age(&pc.path().join(".c/b"), 1000);
        sync_config(pc.path(), dest.path(), &[".c"], None);
        assert_eq!(read(&dest.path().join(".c/b")), "ancien");
        // Aucune de ces copies n'a touché au PC.
        assert_eq!(read(&src), "nouveau du PC");
    }

    #[test]
    fn the_login_is_left_to_the_one_who_renews_it() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        write(&pc.path().join(".c/reglages"), "du PC");
        write(&pc.path().join(".c/connexion"), "secret");
        sync_config(pc.path(), dest.path(), &[".c"], Some(".c/connexion"));
        assert_eq!(read(&dest.path().join(".c/reglages")), "du PC");
        assert!(!dest.path().join(".c/connexion").exists());
    }

    #[test]
    fn symbolic_links_are_ignored() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("secret"), "hors du dossier");
        write(&pc.path().join(".c/vrai"), "vrai");
        std::os::unix::fs::symlink(outside.path().join("secret"), pc.path().join(".c/lien"))
            .unwrap();
        std::os::unix::fs::symlink(outside.path(), pc.path().join(".c/dossier")).unwrap();
        std::os::unix::fs::symlink(outside.path(), pc.path().join(".racine")).unwrap();
        sync_config(pc.path(), dest.path(), &[".c", ".racine"], None);
        assert_eq!(read(&dest.path().join(".c/vrai")), "vrai");
        assert!(!dest.path().join(".c/lien").exists());
        assert!(!dest.path().join(".c/dossier").exists());
        assert!(!dest.path().join(".racine").exists());
    }

    #[test]
    fn a_link_planted_in_the_copy_does_not_redirect_the_writes() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&pc.path().join(".c/sous/a"), "du PC");
        write(&pc.path().join(".d/b"), "du PC");
        write(&pc.path().join(".e"), "du PC");
        // L'agent (root dans le conteneur) a remplacé des dossiers de la copie
        // et un fichier par des liens vers l'extérieur.
        std::os::unix::fs::symlink(outside.path(), dest.path().join(".c")).unwrap();
        std::fs::create_dir(dest.path().join(".d")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("cible"), dest.path().join(".d/b")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("cible-e"), dest.path().join(".e")).unwrap();

        sync_config(pc.path(), dest.path(), &[".c", ".d", ".e"], None);

        assert_eq!(
            std::fs::read_dir(outside.path()).unwrap().count(),
            0,
            "rien hors de la copie"
        );
        assert_eq!(read(&dest.path().join(".c/sous/a")), "du PC");
        assert_eq!(read(&dest.path().join(".d/b")), "du PC");
        assert_eq!(read(&dest.path().join(".e")), "du PC");
        assert!(!dest.path().join(".c").is_symlink());
    }

    #[test]
    fn a_file_as_old_as_its_copy_is_left_alone() {
        let pc = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let (src, copy) = (pc.path().join(".a"), dest.path().join(".a"));
        write(&src, "du PC");
        write(&copy, "copie");
        let when = SystemTime::now() - Duration::from_secs(50);
        for file in [&src, &copy] {
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        sync_config(pc.path(), dest.path(), &[".a"], None);
        assert_eq!(read(&copy), "copie");
    }

    // --- Nom et commande ------------------------------------------------------

    #[test]
    fn a_container_name_only_uses_what_engines_accept() {
        assert_eq!(
            container_name("a1b2c3d4e5f6", "9f8e7d6c5b4a", "x7k2"),
            "binome-a1b2c3d4e5f6-9f8e7d6c5b4a-x7k2"
        );
        assert_eq!(
            container_name("Projet été", "Ré/dacteur", "AbC"),
            "binome-projet--t--r--dacteur-abc"
        );
        let long = "a".repeat(80);
        let name = container_name(&long, &long, "zz");
        assert_eq!(
            name,
            format!("binome-{}-{}-zz", "a".repeat(20), "a".repeat(20))
        );
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.-".contains(c);
        assert!(container_name("É_.-É", "ÉÉ", "É").chars().all(allowed));
    }

    /// Les options d'un lancement dans le projet `p1`, sans limite.
    fn options(volumes: &[String]) -> RunOptions {
        RunOptions {
            project: "p1".into(),
            volumes: volumes.to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn a_filtered_container_has_no_network_but_the_sockets_of_its_relays() {
        let options = RunOptions {
            network: NetworkPlan::Filtered {
                dir: PathBuf::from("/run/user/1000/binome-ab12"),
                relays: vec![7070, 11434],
            },
            ..options(&[])
        };
        for engine in [podman(), docker()] {
            let cmd = run_command(
                &engine,
                "binome-opencode:abc",
                "binome-p1-a1-ab12",
                Path::new("/données/p1/espace-agents"),
                Path::new("/données/.conteneurs/opencode/home"),
                &recipe("opencode"),
                &options,
            );
            let mut expected = run_prefix();
            let net = expected.iter().position(|a| a == "host").unwrap();
            expected[net] = "none".into();
            let w = expected.len() - 2;
            let proxy = "http://127.0.0.1:3128";
            expected.splice(
                w..w,
                ["-v", "/run/user/1000/binome-ab12:/run/binome"].map(String::from),
            );
            expected.extend(
                [
                    "-e",
                    &format!("HTTP_PROXY={proxy}"),
                    "-e",
                    &format!("HTTPS_PROXY={proxy}"),
                    "-e",
                    &format!("http_proxy={proxy}"),
                    "-e",
                    &format!("https_proxy={proxy}"),
                    "-e",
                    "NO_PROXY=localhost,127.0.0.1,::1",
                    "-e",
                    "no_proxy=localhost,127.0.0.1,::1",
                    "-e",
                    "NODE_USE_ENV_PROXY=1",
                    "-e",
                    "BINOME_RELAIS=3128=/run/binome/proxy.sock,7070=/run/binome/p7070.sock,11434=/run/binome/p11434.sock",
                    "binome-opencode:abc",
                    "binome-relais",
                    "opencode",
                    "acp",
                ]
                .map(String::from),
            );
            assert_eq!(cmd.args, expected);
        }
    }

    #[test]
    fn the_proxy_port_avoids_the_relayed_ports() {
        assert_eq!(proxy_port(&[]), 3128);
        assert_eq!(proxy_port(&[7070]), 3128);
        assert_eq!(proxy_port(&[3128]), 3129);
        assert_eq!(proxy_port(&[3129, 3128, 3130]), 3131);
        assert_eq!(relay_socket(8080), "p8080.sock");
        assert_eq!(PROXY_SOCKET, "proxy.sock");
        assert_eq!(SOCKET_MOUNT, "/run/binome");
    }

    #[test]
    fn secrets_are_passed_by_name_never_by_value() {
        let cmd = run_command(
            &podman(),
            "binome-pi:abc",
            "binome-p1-a1-ab12",
            Path::new("/données/p1/espace-agents"),
            Path::new("/données/.conteneurs/opencode/home"),
            &recipe("pi"),
            &RunOptions {
                pass_env: vec!["GITHUB_TOKEN".into(), "CLE".into()],
                ..options(&[])
            },
        );
        let mut expected = run_prefix();
        expected.extend(
            [
                "-e",
                "PI_ACP_PI_COMMAND=pi",
                "-e",
                "GITHUB_TOKEN",
                "-e",
                "CLE",
                "binome-pi:abc",
                "pi-acp",
            ]
            .map(String::from),
        );
        assert_eq!(cmd.args, expected);
    }

    #[test]
    fn the_limits_come_before_the_mounts() {
        let cmd = run_command(
            &podman(),
            "binome-opencode:abc",
            "binome-p1-a1-ab12",
            Path::new("/données/p1/espace-agents"),
            Path::new("/données/.conteneurs/opencode/home"),
            &recipe("opencode"),
            &RunOptions {
                cpus: Some("4".into()),
                memory: Some("4096m".into()),
                ..options(&[])
            },
        );
        let mut expected = run_prefix();
        let v = expected.iter().position(|a| a == "-v").unwrap();
        expected.splice(v..v, ["--cpus", "4", "--memory", "4096m"].map(String::from));
        expected.extend(["binome-opencode:abc", "opencode", "acp"].map(String::from));
        assert_eq!(cmd.args, expected);
        // Une seule limite : l'autre est omise.
        let only_memory = run_command(
            &podman(),
            "i",
            "n",
            Path::new("/p"),
            Path::new("/h"),
            &recipe("opencode"),
            &RunOptions {
                memory: Some("512m".into()),
                ..options(&[])
            },
        );
        assert!(!only_memory.args.contains(&"--cpus".to_string()));
        let at = only_memory
            .args
            .iter()
            .position(|a| a == "--memory")
            .unwrap();
        assert_eq!(only_memory.args[at + 1], "512m");
    }

    #[test]
    fn the_containers_of_binome_are_found_by_their_label() {
        let engine = podman();
        let one = list_command(&engine, Some("p1"));
        assert_eq!(one.program, engine.path);
        assert_eq!(
            one.args,
            ["ps", "-aq", "--filter", "label=fr.binome.projet=p1"]
        );
        assert_eq!(
            list_command(&docker(), None).args,
            ["ps", "-aq", "--filter", "label=fr.binome.projet"]
        );
    }

    /// Un faux moteur pour l'arrêt d'urgence : `ps` donne le contenu de
    /// `conteneurs` (et note son filtre), `rm` note ses arguments.
    fn sweeping_engine(dir: &Path) -> Runtime {
        script(
            dir,
            "podman",
            r#"d=$(dirname "$0")
echo "$@" >> "$d/log"
if [ "$1" = ps ]; then cat "$d/conteneurs" 2>/dev/null; exit 0; fi
exit 0
"#,
        );
        Runtime::new(RuntimeKind::Podman, dir.join("podman"))
    }

    #[tokio::test]
    async fn the_emergency_stop_removes_every_labelled_container() {
        let dir = tempfile::tempdir().unwrap();
        let engine = sweeping_engine(dir.path());
        assert_eq!(remove_labelled(&engine, Some("p1")).await, Ok(0));
        assert_eq!(
            log(dir.path()),
            ["ps -aq --filter label=fr.binome.projet=p1"],
            "rien à retirer : pas de rm"
        );
        std::fs::write(dir.path().join("conteneurs"), "abc123\n\ndef456\n").unwrap();
        assert_eq!(remove_labelled(&engine, None).await, Ok(2));
        assert_eq!(
            log(dir.path())[1..],
            [
                "ps -aq --filter label=fr.binome.projet",
                "rm -f abc123 def456"
            ]
        );
    }

    #[tokio::test]
    async fn an_engine_being_updated_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let engine = sweeping_engine(dir.path());
        // Ouvert en écriture 60 ms : le lancer échoue d'abord.
        let ouvert = std::fs::OpenOptions::new()
            .append(true)
            .open(&engine.path)
            .unwrap();
        let fin = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(ouvert);
        });
        assert_eq!(remove_labelled(&engine, Some("p1")).await, Ok(0));
        fin.join().unwrap();
    }

    #[tokio::test]
    async fn a_failing_engine_is_reported_by_the_emergency_stop() {
        let dir = tempfile::tempdir().unwrap();
        script(dir.path(), "podman", "exit 3\n");
        let engine = Runtime::new(RuntimeKind::Podman, dir.path().join("podman"));
        let err = remove_labelled(&engine, None).await.unwrap_err();
        assert!(err.contains("ps"), "{err}");
        let missing = Runtime::new(RuntimeKind::Podman, dir.path().join("absent"));
        assert!(remove_labelled(&missing, None).await.is_err());
    }

    /// Les arguments communs de `run`, jusqu'au `-w /projet` compris.
    fn run_prefix() -> Vec<String> {
        [
            "run",
            "--rm",
            "-i",
            "--init",
            "--name",
            "binome-p1-a1-ab12",
            "--label",
            "fr.binome.projet=p1",
            "--network",
            "host",
            "--security-opt",
            "label=disable",
            "-v",
            "/données/p1/espace-agents:/projet",
            "-v",
            "/données/.conteneurs/opencode/home:/root",
            "-w",
            "/projet",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn the_run_command_shares_only_the_project_and_the_config_copy() {
        let project = Path::new("/données/p1/espace-agents");
        let home = Path::new("/données/.conteneurs/opencode/home");
        for engine in [podman(), docker()] {
            let cmd = run_command(
                &engine,
                "binome-opencode:abc",
                "binome-p1-a1-ab12",
                project,
                home,
                &recipe("opencode"),
                &options(&[]),
            );
            let mut expected = run_prefix();
            expected.extend(["binome-opencode:abc", "opencode", "acp"].map(String::from));
            assert_eq!(cmd.program, engine.path);
            assert_eq!(cmd.args, expected);
            assert!(cmd.env.is_empty());
        }
    }

    #[test]
    fn the_harness_variables_go_through_dash_e_before_the_image() {
        let cmd = run_command(
            &docker(),
            "binome-pi:abc",
            "binome-p1-a1-ab12",
            Path::new("/données/p1/espace-agents"),
            Path::new("/données/.conteneurs/opencode/home"),
            &recipe("pi"),
            &options(&[]),
        );
        let mut expected = run_prefix();
        expected
            .extend(["-e", "PI_ACP_PI_COMMAND=pi", "binome-pi:abc", "pi-acp"].map(String::from));
        assert_eq!(cmd.args, expected);
    }

    fn mount(host: &str, target: &str, write: bool) -> Mount {
        Mount {
            host: PathBuf::from(host),
            target: target.into(),
            write,
        }
    }

    #[test]
    fn an_extra_folder_is_read_only_unless_it_is_writable() {
        let mounts = [
            mount("/maison/Docs", "/dossiers/Docs", false),
            mount("/maison/Code", "/dossiers/Code", true),
        ];
        for kind in [RuntimeKind::Podman, RuntimeKind::Docker] {
            assert_eq!(
                volumes(kind, &mounts, false),
                [
                    "/maison/Docs:/dossiers/Docs:ro",
                    "/maison/Code:/dossiers/Code"
                ]
            );
        }
        assert!(volumes(RuntimeKind::Podman, &[], true).is_empty());
    }

    #[test]
    fn podman_relabels_the_folders_under_selinux_docker_does_not() {
        let mounts = [
            mount("/maison/Docs", "/dossiers/Docs", false),
            mount("/maison/Code", "/dossiers/Code", true),
        ];
        assert_eq!(
            volumes(RuntimeKind::Podman, &mounts, true),
            [
                "/maison/Docs:/dossiers/Docs:ro,z",
                "/maison/Code:/dossiers/Code:z"
            ]
        );
        assert_eq!(
            volumes(RuntimeKind::Docker, &mounts, true),
            volumes(RuntimeKind::Docker, &mounts, false)
        );
    }

    #[test]
    fn selinux_is_active_when_its_file_system_says_so() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!selinux_at(dir.path()), "pas de fichier enforce");
        std::fs::write(dir.path().join("enforce"), "0").unwrap();
        assert!(selinux_at(dir.path()), "permissif : actif aussi");
        assert!(!selinux_at(Path::new("/nulle/part")));
    }

    #[test]
    fn the_extra_folders_come_after_the_config_copy() {
        let extra = volumes(
            RuntimeKind::Podman,
            &[mount("/maison/Docs", "/dossiers/Docs", false)],
            false,
        );
        let cmd = run_command(
            &podman(),
            "binome-opencode:abc",
            "binome-p1-a1-ab12",
            Path::new("/données/p1/espace-agents"),
            Path::new("/données/.conteneurs/opencode/home"),
            &recipe("opencode"),
            &options(&extra),
        );
        let mut expected = run_prefix();
        let w = expected.len() - 2;
        expected.splice(
            w..w,
            ["-v", "/maison/Docs:/dossiers/Docs:ro"].map(String::from),
        );
        expected.extend(["binome-opencode:abc", "opencode", "acp"].map(String::from));
        assert_eq!(cmd.args, expected);
    }

    #[test]
    fn a_session_container_is_removed_by_name() {
        for engine in [podman(), docker()] {
            let cmd = remove_command(&engine, "binome-p1-a1-ab12");
            assert_eq!(cmd.program, engine.path);
            assert_eq!(cmd.args, ["rm", "-f", "binome-p1-a1-ab12"]);
            assert!(cmd.env.is_empty());
        }
    }

    #[test]
    fn every_recipe_names_a_program_and_packages() {
        for spec in crate::CATALOG {
            if let Some(recipe) = spec.container {
                let npm = !recipe.packages.is_empty();
                assert_ne!(npm, recipe.archive.is_some(), "{}", spec.id);
                assert!(!recipe.program.is_empty(), "{}", spec.id);
                assert!(!recipe.config.is_empty(), "{}", spec.id);
            }
        }
        let with: Vec<&str> = crate::CATALOG
            .iter()
            .filter(|s| s.container.is_some())
            .map(|s| s.id)
            .collect();
        assert_eq!(
            with,
            [
                "claude-code",
                "codex",
                "pi",
                "opencode",
                "qwen-code",
                "antigravity",
                "gemini"
            ]
        );
    }
}
