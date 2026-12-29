//! Serveurs MCP que l'humain ajoute aux agents, en plus de celui de Binome :
//! modèle, validation, serveurs reçus par un agent, valeurs de secrets et
//! description ACP. Voir `docs/serveurs-mcp.md`.

use std::collections::HashSet;

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::reseau::normalize_host;

/// Longueur maximale du nom d'un serveur : les harness en font le préfixe des
/// noms d'outils (`mcp__nom__outil`), eux-mêmes limités à 64 caractères.
pub const LONGUEUR_NOM: usize = 32;

/// Le nom du serveur du moteur.
const NOM_DU_MOTEUR: &str = "binome";

/// Une variable d'environnement ou un en-tête HTTP. La valeur peut contenir
/// `${secret:NOM}` : la valeur du secret la remplace au lancement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
}

/// Comment joindre un serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Transport {
    /// Une commande lancée par le harness, là où il tourne (dans son
    /// conteneur, ou sur le PC), qui parle MCP par ses entrées et sorties.
    Command {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: Vec<Variable>,
    },
    /// Une adresse HTTP (« Streamable HTTP »).
    Http {
        url: String,
        #[serde(default)]
        headers: Vec<Variable>,
    },
    /// Une adresse HTTP de l'ancien protocole, par événements (SSE).
    Sse {
        url: String,
        #[serde(default)]
        headers: Vec<Variable>,
    },
    /// Un service relié par sa page de connexion (`docs/services-relies.md`) :
    /// le moteur le joint lui-même, son adresse et son accès sont dans le
    /// trousseau. Seul le moteur en écrit.
    Service {
        /// L'identifiant de la connexion.
        connexion: String,
        /// Les agents peuvent aussi y changer des choses.
        #[serde(default)]
        ecriture: bool,
    },
}

/// Un serveur MCP déclaré par l'humain, dans les réglages ou dans un projet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServeurMcp {
    pub name: String,
    #[serde(flatten)]
    pub transport: Transport,
    /// Donné d'office à chaque agent qui n'a pas sa propre sélection ; sinon
    /// (défaut), seulement aux agents où l'humain le coche.
    #[serde(default)]
    pub everyone: bool,
    /// Les ports du PC (`127.0.0.1`) qu'un conteneur au réseau filtré doit
    /// joindre pour ce serveur, par exemple celui du logiciel qu'il pilote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<u16>,
}

/// L'adresse d'un serveur HTTP, découpée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adresse {
    pub hote: String,
    pub port: u16,
}

impl Adresse {
    /// Le PC lui-même ?
    pub fn est_locale(&self) -> bool {
        self.hote == "localhost"
            || self
                .hote
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    }
}

/// Lit `http(s)://hôte[:port][/…]` ; `None` si ce n'en est pas une.
pub fn adresse(url: &str) -> Option<Adresse> {
    let (schema, reste) = url.split_once("://")?;
    let port_defaut = match schema.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let autorite = reste.split(['/', '?', '#']).next()?;
    if autorite.contains('@') {
        return None;
    }
    let (hote, port) = match autorite.rsplit_once(':') {
        Some((hote, port)) if !port.ends_with(']') => (hote, port.parse().ok()?),
        _ => (autorite, port_defaut),
    };
    Some(Adresse {
        hote: normalize_host(hote)?,
        port,
    })
}

impl ServeurMcp {
    /// L'adresse du serveur, s'il se joint par HTTP.
    pub fn adresse(&self) -> Option<Adresse> {
        match &self.transport {
            Transport::Command { .. } | Transport::Service { .. } => None,
            Transport::Http { url, .. } | Transport::Sse { url, .. } => adresse(url),
        }
    }

    /// Les ports du PC à ouvrir dans un conteneur au réseau filtré : ceux que
    /// l'humain a donnés, et celui d'une adresse locale.
    pub fn ports_locaux(&self) -> Vec<u16> {
        let mut ports = self.ports.clone();
        if let Some(a) = self.adresse().filter(Adresse::est_locale)
            && !ports.contains(&a.port)
        {
            ports.push(a.port);
        }
        ports
    }

    /// L'hôte distant d'un serveur HTTP : l'humain l'autorise en ajoutant le
    /// serveur.
    pub fn hote_distant(&self) -> Option<String> {
        self.adresse().filter(|a| !a.est_locale()).map(|a| a.hote)
    }

    /// La description ACP du serveur (`mcpServers` de `session/new`), secrets
    /// remplacés par `valeurs`. `Err` : les secrets sans valeur.
    pub fn description(&self, valeurs: &[(String, String)]) -> Result<Value, Vec<String>> {
        let mut absents = Vec::new();
        let mut texte = |t: &str| remplacer(t, valeurs, &mut absents);
        let mut liste = |l: &[Variable]| -> Vec<Value> {
            l.iter()
                .map(|v| json!({ "name": v.name, "value": texte(&v.value) }))
                .collect()
        };
        let description = match &self.transport {
            // L'ACP décrit une commande sans champ `type`.
            Transport::Command { command, args, env } => {
                let env = liste(env);
                let args: Vec<String> = args.iter().map(|a| texte(a)).collect();
                json!({ "name": self.name, "command": command, "args": args, "env": env })
            }
            Transport::Http { url, headers } => {
                let headers = liste(headers);
                json!({ "type": "http", "name": self.name, "url": texte(url), "headers": headers })
            }
            Transport::Sse { url, headers } => {
                let headers = liste(headers);
                json!({ "type": "sse", "name": self.name, "url": texte(url), "headers": headers })
            }
            // Le moteur donne son relais à la place : aucun harness ne connaît
            // ce type, et l'écarterait.
            Transport::Service { .. } => json!({ "type": "service", "name": self.name }),
        };
        if absents.is_empty() {
            Ok(description)
        } else {
            Err(absents)
        }
    }
}

const DEBUT: &str = "${secret:";

/// Remplace chaque `${secret:NOM}` de `texte` ; un secret inconnu est noté
/// dans `absents`. Un `${…}` d'une autre forme reste tel quel.
fn remplacer(texte: &str, valeurs: &[(String, String)], absents: &mut Vec<String>) -> String {
    let mut sortie = String::new();
    let mut reste = texte;
    while let Some((avant, suite)) = reste.split_once(DEBUT) {
        sortie.push_str(avant);
        let Some((nom, apres)) = suite.split_once('}') else {
            sortie.push_str(DEBUT);
            reste = suite;
            break;
        };
        match valeurs.iter().find(|(n, _)| n == nom) {
            Some((_, valeur)) => sortie.push_str(valeur),
            None if absents.iter().any(|a| a == nom) => {}
            None => absents.push(nom.to_string()),
        }
        reste = apres;
    }
    sortie.push_str(reste);
    sortie
}

fn cle(nom: &str) -> String {
    nom.trim().to_lowercase()
}

/// Vérifie le nom d'un serveur.
pub fn valider_nom(nom: &str) -> Result<(), String> {
    let permis = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if nom.is_empty() || nom.len() > LONGUEUR_NOM || !nom.chars().all(permis) {
        return Err(tr!(
            "« {nom} » n'est pas un nom de serveur MCP (lettres sans accent, chiffres, - et _, {LONGUEUR_NOM} caractères au plus)"
        ));
    }
    if cle(nom) == NOM_DU_MOTEUR {
        return Err(tr!("« binome » est le serveur MCP de Binome : choisis un autre nom").into());
    }
    Ok(())
}

fn sans_controle(serveur: &str, texte: &str) -> Result<(), String> {
    if texte.chars().any(char::is_control) {
        return Err(tr!(
            "le serveur MCP « {serveur} » contient un caractère de contrôle"
        ));
    }
    Ok(())
}

/// Vérifie des variables ou des en-têtes : noms valides et uniques (casse
/// ignorée pour des en-têtes).
fn valider_variables(serveur: &str, liste: &[Variable], entetes: bool) -> Result<(), String> {
    let mut vus = HashSet::new();
    for v in liste {
        let chiffre = v.name.starts_with(|c: char| c.is_ascii_digit());
        let permis =
            |c: char| c.is_ascii_alphanumeric() || c == '_' || (entetes && "-.".contains(c));
        if v.name.is_empty() || (chiffre && !entetes) || !v.name.chars().all(permis) {
            let quoi = if entetes {
                tr!("d'en-tête")
            } else {
                tr!("de variable")
            };
            return Err(tr!(
                "« {} » n'est pas un nom {quoi} (serveur MCP « {serveur} »)",
                v.name
            ));
        }
        let unique = if entetes {
            v.name.to_ascii_lowercase()
        } else {
            v.name.clone()
        };
        if !vus.insert(unique) {
            return Err(tr!(
                "« {} » est donné deux fois au serveur MCP « {serveur} »",
                v.name
            ));
        }
        sans_controle(serveur, &v.value)?;
    }
    Ok(())
}

fn valider_un(s: &ServeurMcp) -> Result<(), String> {
    valider_nom(&s.name)?;
    if s.ports.contains(&0) {
        return Err(tr!("le port 0 n'existe pas (serveur MCP « {} »)", s.name));
    }
    match &s.transport {
        Transport::Command { command, args, env } => {
            if command.is_empty() {
                return Err(tr!("le serveur MCP « {} » n'a pas de commande", s.name));
            }
            sans_controle(&s.name, command)?;
            // Un argument peut tenir sur plusieurs lignes (un script).
            if args.iter().any(|a| a.contains('\0')) {
                return Err(tr!(
                    "un argument du serveur MCP « {} » contient le caractère nul",
                    s.name
                ));
            }
            valider_variables(&s.name, env, false)
        }
        Transport::Http { url, headers } | Transport::Sse { url, headers } => {
            sans_controle(&s.name, url)?;
            if url.contains(' ') || adresse(url).is_none() {
                return Err(tr!(
                    "« {url} » n'est pas une adresse http:// ou https:// (serveur MCP « {} »)",
                    s.name
                ));
            }
            valider_variables(&s.name, headers, true)
        }
        Transport::Service { .. } => Err(tr!(
            "« {} » est un service relié : il se relie dans Réglages, « Services reliés »",
            s.name
        )),
    }
}

/// Vérifie une liste de serveurs et la rend nettoyée (espaces autour du nom,
/// de la commande et de l'adresse retirés, ports en double retirés).
pub fn valider(liste: &[ServeurMcp]) -> Result<Vec<ServeurMcp>, String> {
    let mut vus = HashSet::new();
    liste
        .iter()
        .map(|s| {
            let mut s = s.clone();
            s.name = s.name.trim().to_string();
            match &mut s.transport {
                Transport::Command { command, .. } => *command = command.trim().to_string(),
                Transport::Http { url, .. } | Transport::Sse { url, .. } => {
                    *url = url.trim().to_string()
                }
                Transport::Service { .. } => {}
            }
            s.ports.sort_unstable();
            s.ports.dedup();
            valider_un(&s)?;
            if !vus.insert(cle(&s.name)) {
                return Err(tr!("deux serveurs MCP s'appellent « {} »", s.name));
            }
            Ok(s)
        })
        .collect()
}

impl ServeurMcp {
    /// La connexion d'un service relié.
    pub fn connexion(&self) -> Option<&str> {
        match &self.transport {
            Transport::Service { connexion, .. } => Some(connexion),
            _ => None,
        }
    }
}

/// Vérifie les serveurs que rend la page des réglages. Les services reliés
/// restent ceux de `gardes`, où qu'en soit la page : elle dit seulement s'ils
/// vont à tous les agents.
pub fn valider_reglages(
    recus: &[ServeurMcp],
    gardes: &[ServeurMcp],
) -> Result<Vec<ServeurMcp>, String> {
    let (services, autres): (Vec<_>, Vec<_>) =
        recus.iter().cloned().partition(|s| s.connexion().is_some());
    let mut sortie = valider(&autres)?;
    for garde in gardes.iter().filter(|g| g.connexion().is_some()) {
        if sortie.iter().any(|s| cle(&s.name) == cle(&garde.name)) {
            return Err(tr!("deux serveurs MCP s'appellent « {} »", garde.name));
        }
        let mut garde = garde.clone();
        if let Some(recu) = services.iter().find(|s| s.name == garde.name) {
            garde.everyone = recu.everyone;
        }
        sortie.push(garde);
    }
    Ok(sortie)
}

/// Les serveurs d'un projet : ceux de l'application, chacun remplacé à sa
/// place par celui du projet du même nom, puis les autres du projet.
pub fn effectifs(app: &[ServeurMcp], projet: &[ServeurMcp]) -> Vec<ServeurMcp> {
    let meme = |a: &ServeurMcp, b: &ServeurMcp| cle(&a.name) == cle(&b.name);
    let mut sortie: Vec<ServeurMcp> = app
        .iter()
        .map(|a| projet.iter().find(|p| meme(p, a)).unwrap_or(a).clone())
        .collect();
    sortie.extend(
        projet
            .iter()
            .filter(|p| !app.iter().any(|a| meme(a, p)))
            .cloned(),
    );
    sortie
}

/// Les serveurs que reçoit un agent : ceux de sa sélection (noms, casse
/// ignorée), ou sans sélection ceux donnés d'office.
pub fn pour_agent(serveurs: Vec<ServeurMcp>, selection: Option<&[String]>) -> Vec<ServeurMcp> {
    serveurs
        .into_iter()
        .filter(|s| match selection {
            None => s.everyone,
            Some(noms) => noms.iter().any(|n| cle(n) == cle(&s.name)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lire(v: Value) -> ServeurMcp {
        serde_json::from_value(v).unwrap()
    }

    fn commande(nom: &str) -> ServeurMcp {
        lire(json!({ "name": nom, "kind": "command", "command": "uvx" }))
    }

    fn http(nom: &str, url: &str) -> ServeurMcp {
        lire(json!({ "name": nom, "kind": "http", "url": url }))
    }

    fn noms(l: &[ServeurMcp]) -> Vec<&str> {
        l.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn un_serveur_se_lit_avec_des_defauts_surs() {
        let s = commande("cao");
        assert!(!s.everyone, "personne ne le reçoit sans choix de l'humain");
        assert!(s.ports.is_empty());
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({ "name": "cao", "kind": "command", "command": "uvx", "args": [], "env": [], "everyone": false })
        );
        let complet = json!({
            "name": "x", "kind": "sse", "url": "https://h/sse",
            "headers": [{ "name": "Authorization", "value": "Bearer ${secret:J}" }],
            "everyone": true, "ports": [9875]
        });
        assert_eq!(
            serde_json::to_value(lire(complet.clone())).unwrap(),
            complet
        );
    }

    #[test]
    fn une_adresse_donne_son_hote_et_son_port() {
        let a = |u: &str| adresse(u).map(|a| (a.hote.clone(), a.port, a.est_locale()));
        assert_eq!(
            a("http://localhost:9876/mcp"),
            Some(("localhost".into(), 9876, true))
        );
        assert_eq!(a("http://127.0.0.1"), Some(("127.0.0.1".into(), 80, true)));
        assert_eq!(a("http://[::1]:81?x"), Some(("::1".into(), 81, true)));
        assert_eq!(a("http://[::1]"), Some(("::1".into(), 80, true)));
        assert_eq!(
            a("HTTPS://Mcp.Exemple.fr/a:b"),
            Some(("mcp.exemple.fr".into(), 443, false))
        );
        assert_eq!(
            a("https://192.168.1.4:8443#z"),
            Some(("192.168.1.4".into(), 8443, false))
        );
        for faux in [
            "ftp://h",
            "h:80",
            "http://",
            "http://h:x",
            "http://h:70000",
            "http://moi:mdp@h/",
            "http://${secret:H}/",
            "",
        ] {
            assert_eq!(a(faux), None, "{faux}");
        }
    }

    #[test]
    fn les_ports_locaux_et_l_hote_distant_ouvrent_le_reseau_filtre() {
        let mut s = commande("cao");
        s.ports = vec![9875];
        assert_eq!(s.ports_locaux(), [9875]);
        assert_eq!(s.hote_distant(), None);
        let mut s = http("cao", "http://localhost:9876/mcp");
        s.ports = vec![9875];
        assert_eq!(s.ports_locaux(), [9875, 9876]);
        s.ports = vec![9876];
        assert_eq!(s.ports_locaux(), [9876]);
        assert_eq!(s.hote_distant(), None);
        let s = http("web", "https://mcp.exemple.fr/mcp");
        assert!(s.ports_locaux().is_empty());
        assert_eq!(s.hote_distant().as_deref(), Some("mcp.exemple.fr"));
    }

    #[test]
    fn les_secrets_remplacent_leur_nom_au_lancement() {
        let valeurs = [
            ("CLE".to_string(), "k1".to_string()),
            ("B".into(), "k2".into()),
        ];
        let s = lire(json!({
            "name": "cao", "kind": "command", "command": "uvx",
            "args": ["mcp", "--cle=${secret:CLE}", "sh ${HOME} ${secret:CLE"],
            "env": [{ "name": "K", "value": "${secret:CLE}-${secret:B}." }]
        }));
        assert_eq!(
            s.description(&valeurs).unwrap(),
            json!({
                "name": "cao", "command": "uvx",
                "args": ["mcp", "--cle=k1", "sh ${HOME} ${secret:CLE"],
                "env": [{ "name": "K", "value": "k1-k2." }]
            })
        );
        for kind in ["http", "sse"] {
            let s = lire(json!({
                "name": "web", "kind": kind, "url": "https://h/${secret:CLE}",
                "headers": [{ "name": "Authorization", "value": "Bearer ${secret:B}" }]
            }));
            assert_eq!(
                s.description(&valeurs).unwrap(),
                json!({
                    "type": kind, "name": "web", "url": "https://h/k1",
                    "headers": [{ "name": "Authorization", "value": "Bearer k2" }]
                })
            );
            assert_eq!(s.description(&[]).unwrap_err(), ["B", "CLE"]);
        }
        let s = lire(json!({
            "name": "x", "kind": "command", "command": "c",
            "args": ["${secret:Z}${secret:Z}"]
        }));
        assert_eq!(
            s.description(&valeurs).unwrap_err(),
            ["Z"],
            "une seule fois"
        );
    }

    #[test]
    fn la_liste_est_nettoyee_puis_verifiee() {
        let mut a = commande(" cao ");
        a.transport = Transport::Command {
            command: " uvx ".into(),
            args: vec!["ligne 1\nligne 2".into()],
            env: vec![Variable {
                name: "_A1".into(),
                value: "v".into(),
            }],
        };
        a.ports = vec![2, 1, 2];
        let b = http("web", " https://h/ ");
        let ok = valider(&[a, b]).unwrap();
        assert_eq!(noms(&ok), ["cao", "web"]);
        assert_eq!(ok[0].ports, [1, 2]);
        assert!(matches!(&ok[0].transport, Transport::Command { command, .. } if command == "uvx"));
        assert!(matches!(&ok[1].transport, Transport::Http { url, .. } if url == "https://h/"));

        assert!(valider_nom(&"a".repeat(LONGUEUR_NOM)).is_ok());
        assert!(valider_nom("A-b_9").is_ok());
        let refus = |v: Value, extrait: &str| {
            let e = valider(&[lire(v.clone())]).unwrap_err();
            assert!(e.contains(extrait), "{v} : {e}");
        };
        let cmd = |nom: &str| json!({ "name": nom, "kind": "command", "command": "c" });
        for nom in ["", "é", "a b", "a/b", &"a".repeat(LONGUEUR_NOM + 1)] {
            refus(cmd(nom), "nom de serveur MCP");
        }
        refus(cmd("Binome"), "serveur MCP de Binome");
        let mut v = cmd("x");
        v["ports"] = json!([0]);
        refus(v, "port 0");
        let mut v = cmd("x");
        v["command"] = json!("  ");
        refus(v, "pas de commande");
        let mut v = cmd("x");
        v["command"] = json!("a\nb");
        refus(v, "caractère de contrôle");
        let mut v = cmd("x");
        v["args"] = json!(["a\0"]);
        refus(v, "caractère nul");
        for (nom, extrait) in [
            ("", "nom de variable"),
            ("1A", "nom de variable"),
            ("A-B", "nom de variable"),
        ] {
            let mut v = cmd("x");
            v["env"] = json!([{ "name": nom, "value": "v" }]);
            refus(v, extrait);
        }
        let mut v = cmd("x");
        v["env"] = json!([{ "name": "A", "value": "1" }, { "name": "A", "value": "2" }]);
        refus(v, "deux fois");
        let mut v = cmd("x");
        v["env"] = json!([{ "name": "A", "value": "1\r\n" }]);
        refus(v, "caractère de contrôle");
        let web = |url: &str| json!({ "name": "x", "kind": "sse", "url": url });
        refus(web("ftp://h"), "adresse");
        refus(web("http://h/a b"), "adresse");
        refus(web("http://h/\tb"), "caractère de contrôle");
        let mut v = web("http://h");
        v["headers"] = json!([{ "name": "a b", "value": "" }]);
        refus(v, "nom d'en-tête");
        let mut v = web("http://h");
        v["headers"] = json!([{ "name": "X-A", "value": "" }, { "name": "x-a", "value": "" }]);
        refus(v, "deux fois");
        let mut v = web("http://h");
        v["headers"] = json!([{ "name": "1.X-a_b", "value": "" }]);
        assert!(valider(&[lire(v)]).is_ok());
        let mut v = cmd("x");
        v["env"] = json!([{ "name": "A", "value": "1" }, { "name": "a", "value": "2" }]);
        assert!(
            valider(&[lire(v)]).is_ok(),
            "la casse compte dans l'environnement"
        );
        assert!(
            valider(&[commande("Cao"), commande("cao")])
                .unwrap_err()
                .contains("deux serveurs MCP")
        );
    }

    #[test]
    fn un_service_relie_ne_vient_que_du_moteur() {
        let service = |nom: &str, connexion: &str, everyone: bool| {
            lire(
                json!({ "name": nom, "kind": "service", "connexion": connexion, "everyone": everyone }),
            )
        };
        let gmail = service("gmail", "google", false);
        assert_eq!(gmail.connexion(), Some("google"));
        assert_eq!(commande("cao").connexion(), None);
        assert_eq!(
            gmail.hote_distant(),
            None,
            "le moteur le joint, pas l'agent"
        );
        assert_eq!(
            gmail.description(&[]).unwrap(),
            json!({ "type": "service", "name": "gmail" })
        );
        assert!(
            valider(std::slice::from_ref(&gmail))
                .unwrap_err()
                .contains("Services reliés")
        );

        // Une page en retard ne le retire pas, une page trafiquée n'en ajoute
        // ni n'en détourne ; elle dit seulement à qui il va.
        let gardes = [commande("ancien"), gmail.clone()];
        let vus = valider_reglages(&[commande("cao")], &gardes).unwrap();
        assert_eq!(noms(&vus), ["cao", "gmail"]);
        assert_eq!(vus[1], gmail);
        let recus = [
            service("faux", "google", false),
            service("gmail", "autre", true),
        ];
        let vus = valider_reglages(&recus, &gardes).unwrap();
        assert_eq!(vus, [service("gmail", "google", true)]);
        assert!(
            valider_reglages(&[commande("GMail")], &gardes)
                .unwrap_err()
                .contains("deux serveurs MCP")
        );
        assert!(valider_reglages(&[commande("é")], &[]).is_err());
    }

    #[test]
    fn le_projet_remplace_et_l_agent_choisit() {
        let mut office = commande("office");
        office.everyone = true;
        let app = [office, commande("cao")];
        let mut cao = http("CAO", "http://localhost:1/");
        cao.everyone = true;
        let tous = effectifs(&app, &[commande("projet"), cao]);
        assert_eq!(noms(&tous), ["office", "CAO", "projet"]);
        assert!(tous[1].adresse().is_some(), "celui du projet");
        assert_eq!(noms(&pour_agent(tous.clone(), None)), ["office", "CAO"]);
        let choix = ["Projet ".to_string(), "disparu".into()];
        assert_eq!(noms(&pour_agent(tous.clone(), Some(&choix))), ["projet"]);
        assert!(pour_agent(tous, Some(&[])).is_empty());
    }
}
