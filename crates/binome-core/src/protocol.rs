//! Protocole WebSocket entre le moteur et ses clients.
//!
//! - Trames **binaires** : un octet d'étiquette suivi d'une charge Loro.
//! - Trames **texte** : messages de contrôle JSON ([`ClientMsg`], [`ServerMsg`]).
//!
//! Déroulé : le client envoie `hello`, le serveur répond par `welcome` puis par
//! un instantané binaire ; ensuite chaque côté envoie ses mises à jour Loro au
//! fil de l'eau. Le serveur dit `recu` pour chaque mise à jour du client : ce
//! qui était encore en route quand la liaison se coupe est renvoyé au retour.

use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::{Actor, ActorKind, CoreError, Result};

pub const TAG_UPDATE: u8 = 1;
pub const TAG_SNAPSHOT: u8 = 2;

/// Trame binaire décodée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Mise à jour Loro incrémentale.
    Update(Vec<u8>),
    /// État complet du projet, envoyé à la connexion.
    Snapshot(Vec<u8>),
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let (tag, body) = match self {
            Frame::Update(b) => (TAG_UPDATE, b),
            Frame::Snapshot(b) => (TAG_SNAPSHOT, b),
        };
        let mut out = Vec::with_capacity(body.len() + 1);
        out.push(tag);
        out.extend_from_slice(body);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let (&tag, body) = bytes
            .split_first()
            .ok_or_else(|| CoreError::BadFrame("trame vide".into()))?;
        match tag {
            TAG_UPDATE => Ok(Frame::Update(body.to_vec())),
            TAG_SNAPSHOT => Ok(Frame::Snapshot(body.to_vec())),
            t => Err(CoreError::BadFrame(tr!("étiquette inconnue {t}"))),
        }
    }
}

/// Messages de contrôle envoyés par un client.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClientMsg {
    /// Premier message obligatoire : qui se connecte.
    Hello { actor: Actor },
    /// État de présence libre (canevas affiché, curseur, sélection…).
    Presence { state: serde_json::Value },
    /// L'humain écrit dans un canal de conversation (`"fil"` ou l'id d'un
    /// autre fil), avec éventuellement des éléments du projet en contexte.
    Say {
        channel: String,
        text: String,
        #[serde(default)]
        context: Vec<ContextItem>,
        /// Les images jointes, déjà envoyées au moteur (voir
        /// `docs/captures.md`), telles qu'il les a rendues.
        #[serde(default)]
        images: Vec<ImageRef>,
        /// Corriger en route : les agents déjà au travail s'interrompent et
        /// reprennent avec ce message, au lieu de finir leur tour d'abord.
        #[serde(default)]
        now: bool,
        /// Mode plan : l'agent propose ce qu'il ferait et ne change rien.
        #[serde(default)]
        plan: bool,
    },
    /// L'humain repart d'un ancien message dans un nouveau fil : ce qui s'est
    /// dit jusque-là y est recopié.
    Fork { message: String },
    /// L'humain ouvre un fil où travaillent des agents (ids ; au moins un).
    OpenChannel {
        #[serde(default)]
        name: Option<String>,
        members: Vec<String>,
        #[serde(default)]
        settings: ThreadSettings,
    },
    /// Range un fil fini : ce qui y tourne s'arrête. `closed: false` le rouvre.
    CloseChannel { channel: String, closed: bool },
    /// Arrête le tour en cours d'un agent (`agent_id` absent : tous), dans un
    /// fil ou dans tous (`thread` absent).
    Stop {
        #[serde(default)]
        agent_id: Option<String>,
        #[serde(default)]
        thread: Option<String>,
    },
    /// Réponse à une demande d'autorisation (`option_id` nul : refuser).
    Permit {
        request_id: String,
        option_id: Option<String>,
    },
    /// Arrêt d'urgence : tous les agents et conteneurs du projet,
    /// ou de toute l'application (voir `docs/securite.md`).
    EmergencyStop {
        #[serde(default)]
        scope: StopScope,
    },
    /// Bouton « Notifier l'agent » : envoie les changements de l'humain depuis
    /// la dernière notification à l'agent par défaut, à `agent_id`, ou à tous
    /// (voir `docs/notifier.md`).
    Notify {
        #[serde(default)]
        agent_id: Option<String>,
        #[serde(default)]
        all: bool,
    },
    /// L'avis de l'humain sur l'aperçu d'une recette (voir `docs/apercu.md`) :
    /// il devient un message du fil pour l'agent concerné.
    Avis {
        recette: String,
        choix: ChoixAvis,
        #[serde(default)]
        texte: String,
        #[serde(default)]
        images: Vec<ImageRef>,
        /// La variante qu'il garde, quand l'agent en montrait plusieurs.
        #[serde(default)]
        variante: Option<String>,
        /// Ce qui ne va pas est un bug, que les tests ont laissé passer.
        #[serde(default)]
        bug: bool,
    },
}

/// Ce que l'humain pense d'un aperçu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChoixAvis {
    Bon,
    Changer,
    Annuler,
}

/// Ce qu'arrête l'arrêt d'urgence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopScope {
    /// Le projet de la connexion.
    #[default]
    Project,
    /// Toute l'application.
    App,
}

/// Les catégories d'actions d'agent qui demandent l'accord de l'humain
/// (voir `docs/securite.md`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalKind {
    /// Demande d'autorisation du harness (`session/request_permission`).
    #[default]
    Permission,
    /// Suppression (outil `supprimer_element`).
    Delete,
    /// Commit Git (outil `commiter`, voir `docs/code.md`).
    Commit,
    /// Push Git (outil `pousser`, recette `deployer`).
    Push,
    /// Récupération des commits du distant (outil `recuperer`).
    Pull,
    /// Accès réseau nouveau (chantier 15b).
    Network,
    /// Flux de travail créé par un agent (chantiers 9 et 10).
    Flow,
    /// Écriture d'une carte hors d'elle-même (`binome.canevas.modifier`,
    /// voir `docs/cartes.md`).
    Card,
    /// Le travail d'un agent passe de sa copie au projet (`docs/copies.md`).
    Merge,
    /// Une image envoyée ou demandée à un service (`docs/images.md`).
    Image,
    /// Option d'un modèle de projet qu'un agent veut ajouter (voir
    /// `docs/modeles-de-projet.md`).
    ProjectOptions,
    /// Ce que le back-end d'une carte demande : réseau, dossier du projet, image
    /// (voir `docs/back-end.md` § 1).
    Backend,
    /// Un agent écrit ou retire une méthode du projet (voir
    /// `docs/methodes.md`).
    ProjectMethod,
    /// La même chose, pour tous les projets.
    SharedMethod,
}

impl ApprovalKind {
    /// Celles que règle `approvals` ; les options et les méthodes ont leurs
    /// propres réglages, qui savent aussi refuser.
    pub const ALL: [ApprovalKind; 11] = [
        ApprovalKind::Permission,
        ApprovalKind::Delete,
        ApprovalKind::Commit,
        ApprovalKind::Push,
        ApprovalKind::Pull,
        ApprovalKind::Network,
        ApprovalKind::Flow,
        ApprovalKind::Card,
        ApprovalKind::Merge,
        ApprovalKind::Backend,
        ApprovalKind::Image,
    ];
}

/// Messages de contrôle envoyés par le serveur.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServerMsg {
    /// Réponse à `hello` : les acteurs déjà présents.
    Welcome {
        peers: Vec<Peer>,
        /// Le projet vient d'une version plus récente : rien ne s'y écrit.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        read_only: bool,
    },
    /// Un acteur a rejoint le projet ou changé sa présence.
    Presence {
        peer: Peer,
    },
    /// Un acteur a quitté le projet.
    Leave {
        actor_id: String,
    },
    Error {
        message: String,
    },
    /// Une mise à jour de ce client est dans le projet.
    Recu,
    /// Le projet n'est plus disponible (supprimé) : le client se déconnecte.
    Closed {
        reason: String,
    },
    /// Un agent vient d'écrire dans le document : la mise à jour est déjà
    /// partie. `avant` et `apres` sont les versions du document autour d'elle,
    /// de quoi la montrer et l'annuler.
    Ecriture {
        actor: Actor,
        summary: String,
        avant: Vec<Version>,
        apres: Vec<Version>,
    },
    /// Conversation en cours, envoyée juste après `welcome`.
    History {
        messages: Vec<ChatMessage>,
        channels: Vec<Channel>,
        agents: Vec<AgentStatus>,
        permissions: Vec<Permission>,
    },
    /// Un fil vient d'être créé (ou renommé).
    Channel {
        channel: Channel,
    },
    /// Nouveau message, ou remplacement complet d'un message (même `id`).
    Message {
        message: ChatMessage,
    },
    /// Morceau à ajouter à la fin d'un message en cours d'écriture.
    Chunk {
        message_id: String,
        kind: ChunkKind,
        text: String,
    },
    /// Remplace l'activité de même `id` d'un message (ou l'ajoute).
    Activity {
        message_id: String,
        activity: Activity,
    },
    /// Un agent change d'état dans un de ses fils (absent : le principal).
    AgentState {
        agent_id: String,
        #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
        thread: String,
        state: AgentState,
        detail: Option<String>,
    },
    /// Un agent montre un fichier à l'humain (outil `montrer_fichier`, voir
    /// `docs/fichier.md`) : sa carte Fichier, et où regarder dedans.
    MontrerFichier {
        carte: String,
        chemin: String,
        /// À partir de 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ligne: Option<u32>,
        /// En secondes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instant: Option<f64>,
    },
    /// La conversion d'un document de bureau avance (voir `docs/fichier.md`
    /// § 5) : `pret`, `preparation`, `conversion` ou `erreur`, avec sa raison.
    Document {
        chemin: String,
        etat: String,
        raison: Option<String>,
    },
    /// Une image se crée ou se retouche : le travail en entier, à chaque étape
    /// (voir `docs/images.md` § 5).
    ImageTravail {
        travail: serde_json::Value,
    },
    /// Un agent demande l'autorisation de faire quelque chose.
    Permission(Permission),
    /// La demande d'autorisation a reçu sa réponse (ou est caduque).
    PermissionDone {
        request_id: String,
    },
    /// La liste complète des agents du projet a changé (un flux en retire ou
    /// ajoute). Les agents sont des `ProjectAgent` (crate `binome-store`, qui
    /// dépend de celui-ci) : ils voyagent en JSON tel quel.
    Agents {
        agents: Vec<serde_json::Value>,
    },
    /// Le contexte d'un agent a changé (fin de tour, compactage, `/vider`).
    Context {
        agent_id: String,
        #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
        thread: String,
        context: Option<AgentContext>,
    },
    /// Les commandes annoncées par le harness d'un agent ont changé.
    Commands {
        agent_id: String,
        #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
        thread: String,
        commands: Vec<HarnessCommand>,
    },
    /// Nombre de changements de l'humain en attente pour chaque agent (id)
    /// depuis sa dernière notification.
    Pending {
        counts: std::collections::BTreeMap<String, usize>,
    },
    /// Un événement du bus des cartes, et les cartes qui le reçoivent (celles
    /// qui écoutent son sujet là où sa portée l'emmène).
    Bus {
        evenement: crate::bus::Evenement,
        cartes: Vec<String>,
    },
    /// Des fichiers ont changé sur le disque : pour chaque carte qui les
    /// lit (manifeste.fichiers), lesquels (voir `docs/cartes.md` § 14).
    Fichiers {
        changements: Vec<FichiersCarte>,
    },
    /// Les captures prises hors du navigateur (`binome capture`) qui attendent
    /// dans le compositeur : la liste entière, à chaque changement.
    Captures {
        captures: Vec<ImageRef>,
    },
    /// L'état des recettes lancées (voir `docs/apercu.md`) : toutes, à chaque
    /// changement. Leur forme appartient au serveur.
    Recettes {
        executions: Vec<serde_json::Value>,
    },
    /// Les versions que les agents ont montrées, la plus récente d'abord (voir
    /// `docs/apercu.md` § 6) : toutes, à chaque changement.
    Montrees {
        versions: Vec<serde_json::Value>,
    },
    /// Où en est le module Rust d'une carte (voir `docs/rust.md`). La forme de
    /// l'état appartient au serveur.
    Rust {
        carte: String,
        etat: serde_json::Value,
    },
    /// Où en est le back-end d'une carte (voir `docs/back-end.md`) ; de même,
    /// `null` quand elle n'en a plus.
    Backend {
        carte: String,
        etat: serde_json::Value,
    },
    /// Ce qui a changé dans le code du projet (voir `docs/code.md`) : sur le
    /// disque (`fichiers` absent : beaucoup, tout relire), dans les versions,
    /// dans le dépôt Git, dans les propositions.
    Code {
        fichiers: Option<Vec<String>>,
        versions: bool,
        git: bool,
        propositions: bool,
        /// Les copies de travail des agents (`docs/copies.md`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        copies: bool,
        /// Les fichiers réservés par les agents (`docs/reserves.md`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reserves: bool,
    },
    /// Où en est l'index du projet (voir `docs/connaissances.md` § 7) ;
    /// `memoire` : la mémoire du projet a changé. La forme de l'état
    /// appartient au serveur.
    Connaissances {
        etat: serde_json::Value,
        memoire: bool,
    },
    /// Les méthodes, ou ce qui s'y rapporte, ont changé : à relire (voir
    /// `docs/methodes.md` § 7).
    Methodes,
    /// Les exécutions de flux qui ont changé (voir `docs/flux.md`) ; `complet` :
    /// toutes celles à connaître, à la connexion. Leur forme appartient au
    /// serveur.
    Flux {
        executions: Vec<serde_json::Value>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        complet: bool,
    },
    /// Le harness d'un agent a dit s'il accepte les images (absent : plus de
    /// session, on ne sait pas).
    AgentImages {
        agent_id: String,
        #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
        thread: String,
        images: Option<bool>,
    },
    /// Un agent tourne sur un modèle de secours, ou est revenu au sien (voir
    /// `docs/pannes.md`).
    AgentFallback {
        agent_id: String,
        #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
        thread: String,
        model: Option<String>,
    },
    /// Un agent est mis en pause, ou reprend.
    AgentPause {
        agent_id: String,
        pause: Option<Pause>,
    },
    /// Un tour a été compté, ou un budget relancé : les coûts sont à relire
    /// (voir `docs/couts.md`).
    Costs,
}

/// Pourquoi un agent est en pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pause {
    /// L'humain l'a demandé.
    Human,
    /// Un budget est atteint (voir `docs/couts.md`).
    Budget,
    /// Son abonnement approche de sa limite : seul l'humain lui parle.
    Economy,
}

/// Une version du document : le dernier changement d'un pair Loro. Le pair
/// voyage en texte, il dépasse les entiers de JavaScript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub peer: String,
    pub counter: i32,
}

/// Les fichiers d'une carte qui ont changé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FichiersCarte {
    pub carte: String,
    pub chemins: Vec<ChangementFichier>,
}

/// Un fichier qui a changé, tel qu'une carte l'écrit ; `existe` est faux
/// s'il a été supprimé (ou renommé).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangementFichier {
    pub chemin: String,
    pub existe: bool,
}

/// Un message de la conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub channel: String,
    pub author_id: String,
    pub author_name: String,
    pub author_kind: ActorKind,
    pub text: String,
    /// Réflexion de l'agent, séparée de la réponse.
    pub thought: String,
    /// Date de création, RFC 3339.
    pub at: String,
    pub status: MessageStatus,
    pub activities: Vec<Activity>,
    /// Éléments du projet joints par l'humain à sa question.
    #[serde(default)]
    pub context: Vec<ContextItem>,
    /// Images jointes par l'humain : des références, jamais les octets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRef>,
    /// Dit à voix haute (voir `docs/conversation-vocale.md`) : la
    /// transcription exacte, que `text` peut avoir condensée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictee: Option<String>,
    /// Le fil d'où l'agent l'a écrit, quand ce n'est pas celui-ci.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

impl ChatMessage {
    /// Le fil où travaille son auteur.
    pub fn author_thread(&self) -> &str {
        self.thread.as_deref().unwrap_or(&self.channel)
    }
}

/// Une image jointe : ses octets sont dans le dossier du projet (voir
/// `docs/captures.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRef {
    /// Le nom de son fichier : un identifiant et l'extension de son type.
    pub id: String,
    /// Le nom montré à l'humain et à l'agent.
    pub name: String,
    pub mime: String,
    /// En octets.
    pub size: u64,
}

/// Un élément du projet joint à un message (« Demander à l'agent »).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextItem {
    pub id: String,
    pub kind: ContextKind,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContextKind {
    Note,
    Canvas,
    Document,
    /// Des lignes d'un fichier du projet (voir `docs/code.md`) : `id` et
    /// `title` valent `src/a.rs:L10-24`.
    Code,
}

impl ContextKind {
    /// Le mot employé dans le prompt et dans le JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            ContextKind::Note => "note",
            ContextKind::Canvas => "canvas",
            ContextKind::Document => "document",
            ContextKind::Code => "code",
        }
    }
}

/// Le fil principal : l'humain et tous les agents.
pub const MAIN_THREAD: &str = "fil";

fn main_thread() -> String {
    MAIN_THREAD.into()
}

fn is_main_thread(thread: &str) -> bool {
    thread == MAIN_THREAD
}

/// Un fil à part du principal (voir `docs/fils.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    /// Unique dans le projet, sans tenir compte de la casse.
    pub name: String,
    /// Ids des agents qui y travaillent, chacun avec un contexte à lui.
    pub members: Vec<String>,
    /// Id de l'acteur qui l'a ouvert.
    pub created_by: String,
    /// Le fil d'où un agent l'a ouvert : ce qui s'y dit lui revient là-bas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Date de création, RFC 3339.
    pub at: String,
    /// Ce que ceux qui y travaillent y ont de particulier.
    #[serde(default, skip_serializing_if = "ThreadSettings::is_empty")]
    pub settings: ThreadSettings,
    /// Fini : rangé à part, sans session. Y écrire le rouvre.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// Ce qu'un fil change aux réglages des agents qui y travaillent ; absent :
/// comme ailleurs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThreadSettings {
    /// L'id d'un rôle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Dans une copie des fichiers à eux, ou directement dans le projet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<bool>,
}

impl ThreadSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Streaming,
    Done,
    Cancelled,
    Error,
}

/// Ce que fait un agent pendant son tour : un outil, ou son plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Activity {
    Tool {
        id: String,
        title: String,
        status: ToolStatus,
        /// Sa catégorie ACP (`read`, `edit`, `execute`, `search`…).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<String>,
        /// Ce qu'il a lu, changé ou affiché, raccourci.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// Où il commence dans le texte du message, en unités UTF-16 (celles
        /// des chaînes de JavaScript) : l'interface le montre à sa place.
        #[serde(default, skip_serializing_if = "is_start")]
        at: usize,
        /// Les fichiers du projet qu'il a cités (`src/a.rs`,
        /// `/dossiers/Docs/b.md`, voir `docs/code.md`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
    },
    Plan {
        /// Toujours `"plan"` : un message n'a qu'un plan.
        id: String,
        entries: Vec<PlanEntry>,
    },
}

/// Une position au début du message ne s'écrit pas.
fn is_start(at: &usize) -> bool {
    *at == 0
}

impl Activity {
    /// Un outil dont on ne connaît que le titre et l'état.
    pub fn tool(id: &str, title: &str, status: ToolStatus) -> Self {
        Activity::Tool {
            id: id.into(),
            title: title.into(),
            status,
            category: None,
            detail: None,
            at: 0,
            files: Vec::new(),
        }
    }

    /// Le plan d'un message.
    pub fn plan(entries: Vec<PlanEntry>) -> Self {
        Activity::Plan {
            id: "plan".into(),
            entries,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Activity::Tool { id, .. } | Activity::Plan { id, .. } => id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub content: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChunkKind {
    Text,
    Thought,
}

/// État d'un agent, tel que l'interface l'affiche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    Idle,
    Starting,
    Thinking,
    Waiting,
    NeedsAuth,
    Error,
}

/// État d'un agent avec son éventuel détail (dans `history`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub agent_id: String,
    #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
    pub thread: String,
    pub state: AgentState,
    pub detail: Option<String>,
    /// Le contexte de sa session ; aucune session : `None`.
    #[serde(default)]
    pub context: Option<AgentContext>,
    /// Les commandes annoncées par son harness.
    #[serde(default)]
    pub commands: Vec<HarnessCommand>,
    /// Son harness accepte-t-il les images ? Aucune session : `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// Le modèle de secours sur lequel il tourne.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause: Option<Pause>,
}

/// Le contexte d'une session d'agent, en jetons (voir `docs/contexte.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentContext {
    pub used: u64,
    /// Contexte max effectif ; inconnu : `None`.
    pub max: Option<u64>,
    /// Seuil de compactage automatique, en % (0 : jamais).
    pub compact_at: u8,
    /// `used` est une estimation (le harness n'envoie pas `usage_update`).
    pub estimated: bool,
}

/// Une commande annoncée par un harness (`available_commands_update` d'ACP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessCommand {
    /// Sans la barre oblique : `compact`.
    pub name: String,
    pub description: String,
    /// Ce qu'on peut écrire après la commande.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

impl PermissionKind {
    pub fn is_reject(self) -> bool {
        matches!(self, Self::RejectOnce | Self::RejectAlways)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: PermissionKind,
}

/// Une demande d'autorisation en attente de réponse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub request_id: String,
    pub agent_id: String,
    /// Le fil où l'agent travaille.
    #[serde(default = "main_thread", skip_serializing_if = "is_main_thread")]
    pub thread: String,
    pub message_id: String,
    pub title: String,
    /// Ce qu'il faut lire avant de répondre, sur plusieurs lignes (les
    /// fichiers et le message d'un commit) ; vide : le titre dit tout.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    pub options: Vec<PermissionOption>,
    /// La catégorie de la demande (anciennes demandes : celle du harness).
    #[serde(default)]
    pub kind: ApprovalKind,
    /// Mode « la première fois » : un accord sera retenu pour l'agent.
    #[serde(default)]
    pub remember: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Peer {
    pub actor: Actor,
    #[serde(default)]
    pub state: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opinion_on_a_preview() {
        let m: ClientMsg =
            serde_json::from_str(r#"{"type":"avis","recette":"montrer","choix":"changer"}"#)
                .unwrap();
        assert!(matches!(
            m,
            ClientMsg::Avis { ref recette, choix: ChoixAvis::Changer, ref texte, ref images, variante: None, bug: false }
                if recette == "montrer" && texte.is_empty() && images.is_empty()
        ));
    }

    #[test]
    fn frames_round_trip() {
        for f in [Frame::Update(vec![1, 2, 3]), Frame::Snapshot(vec![])] {
            assert_eq!(Frame::decode(&f.encode()).unwrap(), f);
        }
        assert!(Frame::decode(&[]).is_err());
        assert!(Frame::decode(&[9, 1]).is_err());
    }

    #[test]
    fn a_tool_only_writes_what_it_knows() {
        let mut outil = Activity::tool("t1", "Lit", ToolStatus::Pending);
        let court = serde_json::json!({
            "kind": "tool", "id": "t1", "title": "Lit", "status": "pending",
        });
        assert_eq!(serde_json::to_value(&outil).unwrap(), court);
        assert_eq!(serde_json::from_value::<Activity>(court).unwrap(), outil);

        // Plus loin dans le texte, sa place compte et revient à la lecture.
        if let Activity::Tool { at, .. } = &mut outil {
            *at = 7;
        }
        let json = serde_json::to_value(&outil).unwrap();
        assert_eq!(json["at"], 7);
        assert!(json.get("files").is_none());
        assert_eq!(serde_json::from_value::<Activity>(json).unwrap(), outil);

        // Les fichiers qu'il a cités aussi ; un ancien journal n'en a pas.
        if let Activity::Tool { files, .. } = &mut outil {
            *files = vec!["src/a.rs".into()];
        }
        let json = serde_json::to_value(&outil).unwrap();
        assert_eq!(json["files"], serde_json::json!(["src/a.rs"]));
        assert_eq!(serde_json::from_value::<Activity>(json).unwrap(), outil);
    }

    #[test]
    fn client_msg_json_shape() {
        let m: ClientMsg = serde_json::from_str(
            r#"{"type":"hello","actor":{"id":"a","name":"Maître","kind":"human"}}"#,
        )
        .unwrap();
        assert!(matches!(m, ClientMsg::Hello { .. }));
        let s = serde_json::to_string(&ServerMsg::Leave {
            actor_id: "a".into(),
        })
        .unwrap();
        assert_eq!(s, r#"{"type":"leave","actorId":"a"}"#);
    }

    fn json<T: Serialize>(v: &T) -> serde_json::Value {
        serde_json::to_value(v).unwrap()
    }

    fn parse(s: &str) -> serde_json::Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn the_code_message_says_what_to_read_again() {
        let msg = |fichiers| ServerMsg::Code {
            fichiers,
            versions: true,
            git: false,
            propositions: false,
            copies: false,
            reserves: false,
        };
        assert_eq!(
            json(&msg(Some(vec!["a.rs".into()]))),
            serde_json::json!({ "type": "code", "fichiers": ["a.rs"], "versions": true, "git": false, "propositions": false })
        );
        assert!(json(&msg(None))["fichiers"].is_null());
        let copies = parse(
            r#"{ "type": "code", "fichiers": [], "versions": false, "git": false, "propositions": false, "copies": true }"#,
        );
        let lu: ServerMsg = serde_json::from_value(copies.clone()).unwrap();
        assert_eq!(json(&lu), copies);
    }

    #[test]
    fn the_methods_message_only_says_to_read_again() {
        assert_eq!(
            json(&ServerMsg::Methodes),
            serde_json::json!({ "type": "methodes" })
        );
    }

    #[test]
    fn the_knowledge_message_carries_the_state_of_the_index() {
        assert_eq!(
            json(&ServerMsg::Connaissances {
                etat: serde_json::json!({ "actif": true }),
                memoire: true,
            }),
            serde_json::json!({ "type": "connaissances", "etat": { "actif": true }, "memoire": true })
        );
    }

    #[test]
    fn showing_a_file_only_says_the_places_it_knows() {
        let msg = |page, ligne, instant| ServerMsg::MontrerFichier {
            carte: "c1".into(),
            chemin: "a.pdf".into(),
            page,
            ligne,
            instant,
        };
        assert_eq!(
            json(&msg(None, None, None)),
            serde_json::json!({ "type": "montrerFichier", "carte": "c1", "chemin": "a.pdf" })
        );
        assert_eq!(
            json(&msg(Some(3), Some(4), Some(84.5))),
            serde_json::json!({
                "type": "montrerFichier", "carte": "c1", "chemin": "a.pdf",
                "page": 3, "ligne": 4, "instant": 84.5
            })
        );
    }

    #[test]
    fn a_converted_document_says_its_state() {
        let msg = ServerMsg::Document {
            chemin: "a.docx".into(),
            etat: "pret".into(),
            raison: None,
        };
        assert_eq!(
            json(&msg),
            serde_json::json!({ "type": "document", "chemin": "a.docx", "etat": "pret", "raison": null })
        );
    }

    #[test]
    fn an_image_job_says_its_state() {
        let travail = serde_json::json!({ "id": "t" });
        let msg = ServerMsg::ImageTravail {
            travail: travail.clone(),
        };
        assert_eq!(
            json(&msg),
            serde_json::json!({ "type": "imageTravail", "travail": travail })
        );
    }

    #[test]
    fn the_agents_message_carries_the_whole_list() {
        let msg = ServerMsg::Agents {
            agents: vec![serde_json::json!({ "id": "a1", "name": "Assistant" })],
        };
        assert_eq!(
            json(&msg),
            serde_json::json!({ "type": "agents", "agents": [{ "id": "a1", "name": "Assistant" }] })
        );
        let back: ServerMsg =
            serde_json::from_str(r#"{"type":"agents","agents":[{"id":"x"}]}"#).unwrap();
        assert!(matches!(back, ServerMsg::Agents { ref agents } if agents[0]["id"] == "x"));
    }

    #[test]
    fn conversation_client_messages() {
        let say: ClientMsg =
            serde_json::from_str(r#"{"type":"say","channel":"fil","text":"salut"}"#).unwrap();
        assert!(
            matches!(say, ClientMsg::Say { ref channel, ref text, ref context, ref images, now: false, plan: false } if channel == "fil" && text == "salut" && context.is_empty() && images.is_empty())
        );
        let presse: ClientMsg = serde_json::from_str(
            r#"{"type":"say","channel":"fil","text":"non","now":true,"plan":true}"#,
        )
        .unwrap();
        assert!(matches!(
            presse,
            ClientMsg::Say {
                now: true,
                plan: true,
                ..
            }
        ));
        let fork: ClientMsg = serde_json::from_str(r#"{"type":"fork","message":"m1"}"#).unwrap();
        assert!(matches!(fork, ClientMsg::Fork { ref message } if message == "m1"));
        let all: ClientMsg = serde_json::from_str(r#"{"type":"stop"}"#).unwrap();
        assert!(matches!(
            all,
            ClientMsg::Stop {
                agent_id: None,
                thread: None
            }
        ));
        let one: ClientMsg = serde_json::from_str(r#"{"type":"stop","agentId":"a1"}"#).unwrap();
        assert!(
            matches!(one, ClientMsg::Stop { agent_id: Some(ref a), thread: None } if a == "a1")
        );
        let la: ClientMsg =
            serde_json::from_str(r#"{"type":"stop","agentId":"a1","thread":"c1"}"#).unwrap();
        assert!(matches!(la, ClientMsg::Stop { thread: Some(ref t), .. } if t == "c1"));
        let yes: ClientMsg =
            serde_json::from_str(r#"{"type":"permit","requestId":"r1","optionId":"ok"}"#).unwrap();
        assert!(
            matches!(yes, ClientMsg::Permit { ref request_id, option_id: Some(ref o) } if request_id == "r1" && o == "ok")
        );
        let no: ClientMsg =
            serde_json::from_str(r#"{"type":"permit","requestId":"r1","optionId":null}"#).unwrap();
        assert!(matches!(
            no,
            ClientMsg::Permit {
                option_id: None,
                ..
            }
        ));
    }

    fn message() -> ChatMessage {
        ChatMessage {
            id: "m1".into(),
            channel: "fil".into(),
            author_id: "a1".into(),
            author_name: "Assistant".into(),
            author_kind: ActorKind::Agent,
            text: "Bonjour".into(),
            thought: "Hmm".into(),
            at: "2026-01-02T03:04:05Z".into(),
            status: MessageStatus::Streaming,
            activities: vec![
                Activity::tool("t1", "Lecture", ToolStatus::InProgress),
                Activity::plan(vec![PlanEntry {
                    content: "Étape".into(),
                    status: PlanStatus::Pending,
                }]),
            ],
            context: vec![context_item()],
            images: Vec::new(),
            dictee: None,
            thread: None,
        }
    }

    #[test]
    fn a_message_carries_references_to_its_images() {
        let image = ImageRef {
            id: "ab12.png".into(),
            name: "capture.png".into(),
            mime: "image/png".into(),
            size: 42,
        };
        const IMAGE_JSON: &str =
            r#"{"id":"ab12.png","name":"capture.png","mime":"image/png","size":42}"#;
        assert_eq!(json(&image), parse(IMAGE_JSON));
        // Sans image, le champ n'est pas écrit : les messages d'avant ne changent pas.
        let mut m = message();
        assert!(json(&m).get("images").is_none());
        m.images = vec![image.clone()];
        let back: ChatMessage = serde_json::from_value(json(&m)).unwrap();
        assert_eq!(back.images, std::slice::from_ref(&image));

        let say: ClientMsg = serde_json::from_str(&format!(
            r#"{{"type":"say","channel":"fil","text":"","images":[{IMAGE_JSON}]}}"#
        ))
        .unwrap();
        assert!(
            matches!(say, ClientMsg::Say { ref images, .. } if images == std::slice::from_ref(&image))
        );
        assert_eq!(
            json(&ServerMsg::Captures {
                captures: vec![image]
            }),
            parse(&format!(
                r#"{{"type":"captures","captures":[{IMAGE_JSON}]}}"#
            ))
        );
        assert_eq!(
            json(&ServerMsg::AgentImages {
                agent_id: "a1".into(),
                thread: MAIN_THREAD.into(),
                images: Some(false)
            }),
            parse(r#"{"type":"agentImages","agentId":"a1","images":false}"#)
        );
    }

    fn context_item() -> ContextItem {
        ContextItem {
            id: "n1".into(),
            kind: ContextKind::Note,
            title: "Idée".into(),
            text: "Un texte".into(),
        }
    }

    const CONTEXT_JSON: &str = r#"{"id":"n1","kind":"note","title":"Idée","text":"Un texte"}"#;

    fn channel() -> Channel {
        Channel {
            id: "c1".into(),
            name: "Critique · Rédacteur".into(),
            members: vec!["a1".into(), "a2".into()],
            created_by: "Maître".into(),
            parent: None,
            at: "2026-01-02T03:04:05Z".into(),
            settings: ThreadSettings::default(),
            closed: false,
        }
    }

    const CHANNEL_JSON: &str = r#"{"id":"c1","name":"Critique · Rédacteur","members":["a1","a2"],"createdBy":"Maître","at":"2026-01-02T03:04:05Z"}"#;

    const MESSAGE_JSON: &str = r#"{"id":"m1","channel":"fil","authorId":"a1","authorName":"Assistant","authorKind":"agent","text":"Bonjour","thought":"Hmm","at":"2026-01-02T03:04:05Z","status":"streaming","activities":[{"kind":"tool","id":"t1","title":"Lecture","status":"in_progress"},{"kind":"plan","id":"plan","entries":[{"content":"Étape","status":"pending"}]}],"context":[{"id":"n1","kind":"note","title":"Idée","text":"Un texte"}]}"#;

    #[test]
    fn chat_message_json_shape() {
        assert_eq!(json(&message()), parse(MESSAGE_JSON));
        let back: ChatMessage = serde_json::from_str(MESSAGE_JSON).unwrap();
        assert_eq!(back, message());
        assert_eq!(message().activities[0].id(), "t1");
        assert_eq!(message().activities[1].id(), "plan");
    }

    #[test]
    fn a_message_without_context_field_has_an_empty_context() {
        let old = MESSAGE_JSON.replace(
            r#","context":[{"id":"n1","kind":"note","title":"Idée","text":"Un texte"}]"#,
            "",
        );
        assert!(!old.contains("context"));
        let back: ChatMessage = serde_json::from_str(&old).unwrap();
        assert!(back.context.is_empty());
        assert_eq!(json(&back)["context"], serde_json::json!([]));
    }

    #[test]
    fn context_items_and_channels_json_shape() {
        assert_eq!(json(&context_item()), parse(CONTEXT_JSON));
        let back: ContextItem = serde_json::from_str(CONTEXT_JSON).unwrap();
        assert_eq!(back, context_item());
        for (kind, word) in [
            (ContextKind::Note, "note"),
            (ContextKind::Canvas, "canvas"),
            (ContextKind::Document, "document"),
            (ContextKind::Code, "code"),
        ] {
            assert_eq!(json(&kind), word);
            assert_eq!(kind.as_str(), word);
        }
        assert_eq!(json(&channel()), parse(CHANNEL_JSON));
        let back: Channel = serde_json::from_str(CHANNEL_JSON).unwrap();
        assert_eq!(back, channel());
    }

    #[test]
    fn channel_client_messages() {
        let say: ClientMsg = serde_json::from_str(&format!(
            r#"{{"type":"say","channel":"c1","text":"salut","context":[{CONTEXT_JSON}]}}"#
        ))
        .unwrap();
        let ClientMsg::Say {
            channel, context, ..
        } = say
        else {
            panic!("say attendu")
        };
        assert_eq!(channel, "c1");
        assert_eq!(context, [context_item()]);

        let open: ClientMsg =
            serde_json::from_str(r#"{"type":"openChannel","name":"Revue","members":["a1","a2"]}"#)
                .unwrap();
        assert!(matches!(
            open,
            ClientMsg::OpenChannel { name: Some(ref n), ref members, .. } if n == "Revue" && members == &["a1", "a2"]
        ));
        let unnamed: ClientMsg =
            serde_json::from_str(r#"{"type":"openChannel","members":["a1"]}"#).unwrap();
        assert!(matches!(
            unnamed,
            ClientMsg::OpenChannel { name: None, ref members, ref settings }
                if members == &["a1"] && settings.is_empty()
        ));
        let bas = r#"{"type":"openChannel","members":["a1"],"settings":{"effort":"low"}}"#;
        assert!(matches!(
            serde_json::from_str(bas).unwrap(),
            ClientMsg::OpenChannel { settings: ThreadSettings { effort: Some(e), .. }, .. } if e == "low"
        ));
        let ferme = r#"{"type":"closeChannel","channel":"c1","closed":true}"#;
        assert!(matches!(
            serde_json::from_str(ferme).unwrap(),
            ClientMsg::CloseChannel { channel, closed: true } if channel == "c1"
        ));
    }

    #[test]
    fn channel_server_messages() {
        let channels = ServerMsg::History {
            messages: vec![],
            channels: vec![channel()],
            agents: vec![],
            permissions: vec![],
        };
        assert_eq!(
            json(&channels),
            parse(&format!(
                r#"{{"type":"history","messages":[],"channels":[{CHANNEL_JSON}],"agents":[],"permissions":[]}}"#
            ))
        );
        let one = ServerMsg::Channel { channel: channel() };
        let want = format!(r#"{{"type":"channel","channel":{CHANNEL_JSON}}}"#);
        assert_eq!(json(&one), parse(&want));
        let back: ServerMsg = serde_json::from_str(&want).unwrap();
        assert_eq!(json(&back), parse(&want));
    }

    #[test]
    fn statuses_are_spelled_as_the_spec() {
        for (s, w) in [
            (MessageStatus::Streaming, "streaming"),
            (MessageStatus::Done, "done"),
            (MessageStatus::Cancelled, "cancelled"),
            (MessageStatus::Error, "error"),
        ] {
            assert_eq!(json(&s), w);
        }
        for (s, w) in [
            (ToolStatus::Pending, "pending"),
            (ToolStatus::InProgress, "in_progress"),
            (ToolStatus::Completed, "completed"),
            (ToolStatus::Failed, "failed"),
        ] {
            assert_eq!(json(&s), w);
        }
        for (s, w) in [
            (PlanStatus::Pending, "pending"),
            (PlanStatus::InProgress, "in_progress"),
            (PlanStatus::Completed, "completed"),
        ] {
            assert_eq!(json(&s), w);
        }
        for (s, w) in [
            (AgentState::Idle, "idle"),
            (AgentState::Starting, "starting"),
            (AgentState::Thinking, "thinking"),
            (AgentState::Waiting, "waiting"),
            (AgentState::NeedsAuth, "needsAuth"),
            (AgentState::Error, "error"),
        ] {
            assert_eq!(json(&s), w);
        }
        for (k, w) in [
            (PermissionKind::AllowOnce, "allow_once"),
            (PermissionKind::AllowAlways, "allow_always"),
            (PermissionKind::RejectOnce, "reject_once"),
            (PermissionKind::RejectAlways, "reject_always"),
        ] {
            assert_eq!(json(&k), w);
            assert_eq!(k.is_reject(), w.starts_with("reject"));
        }
        assert_eq!(json(&ChunkKind::Text), "text");
        assert_eq!(json(&ChunkKind::Thought), "thought");
        assert_eq!(json(&ActorKind::System), "system");
    }

    fn permission() -> Permission {
        Permission {
            request_id: "r1".into(),
            agent_id: "a1".into(),
            thread: MAIN_THREAD.into(),
            message_id: "m1".into(),
            title: "Écrire".into(),
            detail: String::new(),
            options: vec![PermissionOption {
                option_id: "ok".into(),
                name: "Autoriser".into(),
                kind: PermissionKind::AllowOnce,
            }],
            kind: ApprovalKind::Delete,
            remember: true,
        }
    }

    const PERMISSION_FIELDS: &str = r#""requestId":"r1","agentId":"a1","messageId":"m1","title":"Écrire","options":[{"optionId":"ok","name":"Autoriser","kind":"allow_once"}],"kind":"delete","remember":true"#;

    #[test]
    fn project_options_are_not_set_with_the_other_approvals() {
        assert_eq!(
            serde_json::to_value(ApprovalKind::ProjectOptions).unwrap(),
            "projectOptions"
        );
        assert!(!ApprovalKind::ALL.contains(&ApprovalKind::ProjectOptions));
    }

    #[test]
    fn a_permission_saved_before_the_approvals_is_a_harness_request() {
        let old: Permission = serde_json::from_str(
            r#"{"requestId":"r","agentId":"a","messageId":"m","title":"t","options":[]}"#,
        )
        .unwrap();
        assert_eq!(old.kind, ApprovalKind::Permission);
        assert!(!old.remember);
        assert_eq!(old.detail, "");
        let detaillee = Permission {
            detail: "a\nb".into(),
            ..old
        };
        let json = serde_json::to_value(&detaillee).unwrap();
        assert_eq!(json["detail"], "a\nb");
    }

    #[test]
    fn the_emergency_stop_is_for_the_project_unless_it_says_app() {
        let project: ClientMsg = serde_json::from_str(r#"{"type":"emergencyStop"}"#).unwrap();
        assert!(matches!(
            project,
            ClientMsg::EmergencyStop {
                scope: StopScope::Project
            }
        ));
        let app: ClientMsg =
            serde_json::from_str(r#"{"type":"emergencyStop","scope":"app"}"#).unwrap();
        assert!(matches!(
            app,
            ClientMsg::EmergencyStop {
                scope: StopScope::App
            }
        ));
        let explicit: ClientMsg =
            serde_json::from_str(r#"{"type":"emergencyStop","scope":"project"}"#).unwrap();
        assert!(matches!(
            explicit,
            ClientMsg::EmergencyStop {
                scope: StopScope::Project
            }
        ));
    }

    #[test]
    fn the_notify_button_and_the_pending_counter() {
        let default: ClientMsg = serde_json::from_str(r#"{"type":"notify"}"#).unwrap();
        assert!(matches!(
            default,
            ClientMsg::Notify {
                agent_id: None,
                all: false
            }
        ));
        let one: ClientMsg = serde_json::from_str(r#"{"type":"notify","agentId":"a2"}"#).unwrap();
        assert!(
            matches!(one, ClientMsg::Notify { agent_id: Some(ref a), all: false } if a == "a2")
        );
        let all: ClientMsg = serde_json::from_str(r#"{"type":"notify","all":true}"#).unwrap();
        assert!(matches!(all, ClientMsg::Notify { all: true, .. }));
        let pending = ServerMsg::Pending {
            counts: [("a1".to_string(), 2), ("a2".to_string(), 0)].into(),
        };
        assert_eq!(
            json(&pending),
            parse(r#"{"type":"pending","counts":{"a1":2,"a2":0}}"#)
        );
    }

    #[test]
    fn changed_files_travel_with_the_cards_that_read_them() {
        let msg = ServerMsg::Fichiers {
            changements: vec![FichiersCarte {
                carte: "c1".into(),
                chemins: vec![ChangementFichier {
                    chemin: "notes/a.md".into(),
                    existe: false,
                }],
            }],
        };
        let v = serde_json::to_value(&msg).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "type": "fichiers", "changements": [{ "carte": "c1", "chemins": [{ "chemin": "notes/a.md", "existe": false }] }] })
        );
    }

    #[test]
    fn a_bus_event_travels_with_the_cards_that_receive_it() {
        let msg = ServerMsg::Bus {
            evenement: crate::bus::Evenement {
                sujet: "curseur".into(),
                donnees: serde_json::json!({ "valeur": 3 }),
                de: crate::bus::Source {
                    id: "carte:c1".into(),
                    nom: "carte « Curseur »".into(),
                },
                portee: "projet".into(),
                canevas: None,
                horodatage: 12,
                appel: false,
            },
            cartes: vec!["c2".into()],
        };
        assert_eq!(
            json(&msg),
            parse(
                r#"{"type":"bus","evenement":{"sujet":"curseur","donnees":{"valeur":3},"de":{"id":"carte:c1","nom":"carte « Curseur »"},"portee":"projet","horodatage":12},"cartes":["c2"]}"#
            )
        );
    }

    #[test]
    fn conversation_server_messages() {
        let tool = Activity::tool("t1", "Lecture", ToolStatus::Completed);
        let cases: Vec<(ServerMsg, String)> = vec![
            (
                ServerMsg::History {
                    messages: vec![message()],
                    channels: vec![channel()],
                    agents: vec![AgentStatus {
                        agent_id: "a1".into(),
                        thread: MAIN_THREAD.into(),
                        state: AgentState::NeedsAuth,
                        detail: Some("connexion".into()),
                        context: None,
                        commands: vec![],
                        images: None,
                        fallback: None,
                        pause: None,
                    }],
                    permissions: vec![permission()],
                },
                format!(
                    r#"{{"type":"history","messages":[{MESSAGE_JSON}],"channels":[{CHANNEL_JSON}],"agents":[{{"agentId":"a1","state":"needsAuth","detail":"connexion","context":null,"commands":[]}}],"permissions":[{{{PERMISSION_FIELDS}}}]}}"#
                ),
            ),
            (
                ServerMsg::Message { message: message() },
                format!(r#"{{"type":"message","message":{MESSAGE_JSON}}}"#),
            ),
            (
                ServerMsg::Chunk {
                    message_id: "m1".into(),
                    kind: ChunkKind::Thought,
                    text: "…".into(),
                },
                r#"{"type":"chunk","messageId":"m1","kind":"thought","text":"…"}"#.into(),
            ),
            (
                ServerMsg::Activity {
                    message_id: "m1".into(),
                    activity: tool,
                },
                r#"{"type":"activity","messageId":"m1","activity":{"kind":"tool","id":"t1","title":"Lecture","status":"completed"}}"#.into(),
            ),
            (
                ServerMsg::AgentState {
                    agent_id: "a1".into(),
                    thread: MAIN_THREAD.into(),
                    state: AgentState::Idle,
                    detail: None,
                },
                r#"{"type":"agentState","agentId":"a1","state":"idle","detail":null}"#.into(),
            ),
            (
                ServerMsg::Permission(permission()),
                format!(r#"{{"type":"permission",{PERMISSION_FIELDS}}}"#),
            ),
            (
                ServerMsg::PermissionDone {
                    request_id: "r1".into(),
                },
                r#"{"type":"permissionDone","requestId":"r1"}"#.into(),
            ),
        ];
        for (msg, want) in cases {
            assert_eq!(json(&msg), parse(&want), "{want}");
            let back: ServerMsg = serde_json::from_str(&want).unwrap();
            assert_eq!(json(&back), parse(&want));
        }
    }

    #[test]
    fn context_and_commands_json_shape() {
        let context = AgentContext {
            used: 1_200,
            max: Some(200_000),
            compact_at: 80,
            estimated: true,
        };
        let command = HarnessCommand {
            name: "compact".into(),
            description: "Compacte le contexte".into(),
            hint: Some("consigne".into()),
        };
        assert_eq!(
            json(&ServerMsg::Context {
                agent_id: "a1".into(),
                thread: MAIN_THREAD.into(),
                context: Some(context),
            }),
            parse(
                r#"{"type":"context","agentId":"a1","context":{"used":1200,"max":200000,"compactAt":80,"estimated":true}}"#
            )
        );
        assert_eq!(
            json(&ServerMsg::Context {
                agent_id: "a1".into(),
                thread: MAIN_THREAD.into(),
                context: None,
            }),
            parse(r#"{"type":"context","agentId":"a1","context":null}"#)
        );
        assert_eq!(
            json(&ServerMsg::Commands {
                agent_id: "a1".into(),
                thread: MAIN_THREAD.into(),
                commands: vec![command.clone()],
            }),
            parse(
                r#"{"type":"commands","agentId":"a1","commands":[{"name":"compact","description":"Compacte le contexte","hint":"consigne"}]}"#
            )
        );
        let status = AgentStatus {
            agent_id: "a1".into(),
            thread: MAIN_THREAD.into(),
            state: AgentState::Idle,
            detail: None,
            context: Some(context),
            commands: vec![command],
            images: Some(true),
            fallback: Some("fort (Codex)".into()),
            pause: Some(Pause::Human),
        };
        let back: AgentStatus = serde_json::from_value(json(&status)).unwrap();
        assert_eq!(back, status);
        // Un état sans contexte ni commandes (ancien client) se lit encore.
        let old: AgentStatus =
            serde_json::from_str(r#"{"agentId":"a1","state":"idle","detail":null}"#).unwrap();
        assert_eq!(old.context, None);
        assert!(old.commands.is_empty());
        assert_eq!(old.images, None);
        assert_eq!((old.fallback, old.pause), (None, None));
    }

    #[test]
    fn a_failing_or_paused_agent_is_announced() {
        for (message, attendu) in [
            (
                ServerMsg::AgentFallback {
                    agent_id: "a1".into(),
                    thread: MAIN_THREAD.into(),
                    model: Some("fort (Codex)".into()),
                },
                r#"{"type":"agentFallback","agentId":"a1","model":"fort (Codex)"}"#,
            ),
            (
                ServerMsg::AgentPause {
                    agent_id: "a1".into(),
                    pause: Some(Pause::Human),
                },
                r#"{"type":"agentPause","agentId":"a1","pause":"human"}"#,
            ),
            (
                ServerMsg::AgentPause {
                    agent_id: "a1".into(),
                    pause: None,
                },
                r#"{"type":"agentPause","agentId":"a1","pause":null}"#,
            ),
        ] {
            assert_eq!(json(&message), parse(attendu));
        }
    }

    /// Un fil à part se dit partout ; le principal, jamais : un client
    /// d'avant les fils le lit encore.
    #[test]
    fn a_thread_is_named_only_when_it_is_not_the_main_one() {
        let etat = |thread: &str| ServerMsg::AgentState {
            agent_id: "a1".into(),
            thread: thread.into(),
            state: AgentState::Idle,
            detail: None,
        };
        assert_eq!(
            json(&etat("c1")),
            parse(
                r#"{"type":"agentState","agentId":"a1","thread":"c1","state":"idle","detail":null}"#
            )
        );
        assert_eq!(json(&etat(MAIN_THREAD)).get("thread"), None);
        let lu: AgentStatus =
            serde_json::from_str(r#"{"agentId":"a1","state":"idle","detail":null}"#).unwrap();
        assert_eq!(lu.thread, MAIN_THREAD);

        let mut c = channel();
        let absents = |c: &Channel| {
            let c = json(c);
            ["parent", "settings", "closed"].map(|k| c.get(k).is_none())
        };
        assert_eq!(absents(&c), [true; 3]);
        c.parent = Some(MAIN_THREAD.into());
        c.closed = true;
        c.settings.copy = Some(false);
        assert_eq!(json(&c)["parent"], MAIN_THREAD);
        assert_eq!(json(&c)["closed"], true);
        assert_eq!(json(&c)["settings"], parse(r#"{"copy":false}"#));
        let mut m = message();
        assert_eq!(m.author_thread(), m.channel);
        m.thread = Some("c1".into());
        assert_eq!(
            (m.author_thread(), &json(&m)["thread"]),
            ("c1", &"c1".into())
        );
    }
}
